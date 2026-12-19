use super::{ledger::Price, pricing::market_price, watched_symbols};
use crate::{auth::dpapi, workspace::Workspace};
use chrono::{DateTime, TimeDelta, Utc};
use reqwest::{header::HeaderValue, Client, Request, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{ErrorKind, Write},
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};

const POLL_INTERVAL: Duration = Duration::from_secs(15);
const RETRY_INTERVAL: Duration = Duration::from_secs(60);
const SYMBOLS_PER_REQUEST: usize = 50;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Credentials {
    key_id: String,
    secret: String,
}

impl Credentials {
    fn validate(&self) -> Result<(), String> {
        if [&self.key_id, &self.secret].into_iter().all(|value| {
            (1..=256).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_graphic())
        }) {
            Ok(())
        } else {
            Err("Enter both the Alpaca paper API key ID and secret.".into())
        }
    }
}

impl Drop for Credentials {
    fn drop(&mut self) {
        self.key_id.zeroize();
        self.secret.zeroize();
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trade {
    price: Price,
    traded_at: DateTime<Utc>,
}

type Trades = BTreeMap<String, Trade>;

#[derive(Default, Clone, Serialize)]
pub struct Status {
    connected: bool,
    trades: Trades,
    warning: Option<String>,
}

#[derive(Default)]
struct Cache {
    status: Status,
    retry_at: Option<Instant>,
    requested_symbols: BTreeSet<String>,
    generation: u64,
}

impl Cache {
    fn should_refresh(&mut self, symbols: &BTreeSet<String>, now: Instant) -> bool {
        self.status
            .trades
            .retain(|symbol, _| symbols.contains(symbol));
        self.requested_symbols
            .retain(|symbol| symbols.contains(symbol));
        self.status.connected
            && !symbols.is_empty()
            && (self.retry_at.is_none_or(|next| now >= next)
                || (self.status.warning.is_none() && !symbols.is_subset(&self.requested_symbols)))
    }

    fn save_refresh(&mut self, symbols: BTreeSet<String>, trades: Trades, warning: Option<String>) {
        for (symbol, trade) in trades {
            if self
                .status
                .trades
                .get(&symbol)
                .is_none_or(|old| trade.traded_at >= old.traded_at)
            {
                self.status.trades.insert(symbol, trade);
            }
        }
        let delay = if warning.is_some() {
            RETRY_INTERVAL
        } else {
            POLL_INTERVAL
        };
        self.status.warning = warning;
        self.retry_at = Some(Instant::now() + delay);
        self.requested_symbols = symbols;
    }
}

pub struct IntradayFeed {
    path: PathBuf,
    cache: Mutex<Cache>,
    network: tokio::sync::Mutex<()>,
}

impl IntradayFeed {
    pub fn new(path: PathBuf) -> Self {
        let cache = Cache {
            status: Status {
                connected: path.is_file(),
                ..Status::default()
            },
            ..Cache::default()
        };
        Self {
            path,
            cache: Mutex::new(cache),
            network: tokio::sync::Mutex::new(()),
        }
    }

    pub fn status(&self) -> Result<Status, String> {
        Ok(self
            .cache
            .lock()
            .map_err(|_| "The Alpaca connection is unavailable.")?
            .status
            .clone())
    }

    pub fn configure(&self, credentials: Option<Credentials>) -> Result<Status, String> {
        let mut cache = self
            .cache
            .lock()
            .map_err(|_| "The Alpaca connection is unavailable.")?;
        if let Some(value) = &credentials {
            value.validate()?;
            let bytes = Zeroizing::new(
                serde_json::to_vec(value).map_err(|_| "Could not encode the Alpaca connection.")?,
            );
            let sealed = dpapi(&bytes, true)
                .map_err(|_| "Windows could not protect the Alpaca credentials.")?;
            let directory = self.path.parent().ok_or("Missing app-data folder.")?;
            let mut file = tempfile::NamedTempFile::new_in(directory)
                .map_err(|_| "Could not stage the Alpaca connection.")?;
            file.write_all(&sealed)
                .and_then(|_| file.as_file().sync_all())
                .map_err(|_| "Could not write the protected Alpaca connection.")?;
            file.persist(&self.path)
                .map_err(|_| "Could not save the Alpaca connection.")?;
        } else if let Err(error) = fs::remove_file(&self.path) {
            if error.kind() != ErrorKind::NotFound {
                return Err("Could not remove the Alpaca connection.".into());
            }
        }
        *cache = Cache {
            status: Status {
                connected: credentials.is_some(),
                ..Status::default()
            },
            generation: cache.generation.wrapping_add(1),
            ..Cache::default()
        };
        Ok(cache.status.clone())
    }

    fn credentials(&self) -> Result<Credentials, String> {
        let bytes = fs::read(&self.path)
            .map_err(|_| "Could not read the Alpaca connection. Reconnect in Settings.")?;
        let opened = Zeroizing::new(dpapi(&bytes, false).map_err(|_| {
            "Windows could not unlock the Alpaca connection. Reconnect in Settings."
        })?);
        let value: Credentials = serde_json::from_slice(&opened)
            .map_err(|_| "The saved Alpaca connection is invalid.")?;
        value.validate()?;
        Ok(value)
    }

    pub async fn refresh(&self, workspace: &Workspace, client: &Client) -> Result<Status, String> {
        let _request = self.network.lock().await;
        let symbols = watched_symbols(workspace)?;
        let lock_error = "The Alpaca connection is unavailable.";
        let (generation, credentials) = {
            let mut cache = self.cache.lock().map_err(|_| lock_error)?;
            if !cache.should_refresh(&symbols, Instant::now()) {
                return Ok(cache.status.clone());
            }
            (cache.generation, self.credentials())
        };
        let (mut trades, mut warning) = (Trades::new(), None);
        match credentials {
            Ok(credentials) => {
                let tickers: Vec<_> = symbols.iter().map(String::as_str).collect();
                for batch in tickers.chunks(SYMBOLS_PER_REQUEST) {
                    match load_trades(client, &credentials, batch).await {
                        Ok(batch) => trades.extend(batch),
                        Err(error) => {
                            warning = Some(error);
                            break;
                        }
                    }
                }
            }
            Err(error) => warning = Some(error),
        };
        let mut cache = self.cache.lock().map_err(|_| lock_error)?;
        if cache.generation == generation {
            cache.save_refresh(symbols, trades, warning);
        }
        Ok(cache.status.clone())
    }
}

fn build_request(
    client: &Client,
    credentials: &Credentials,
    symbols: &[&str],
) -> Result<Request, String> {
    let sensitive = |value: &str| {
        let mut header =
            HeaderValue::from_str(value).map_err(|_| "Invalid Alpaca API credentials.")?;
        header.set_sensitive(true);
        Ok::<_, &str>(header)
    };
    client
        .get("https://data.alpaca.markets/v2/stocks/trades/latest")
        .query(&[("feed", "iex"), ("symbols", &symbols.join(","))])
        .header("APCA-API-KEY-ID", sensitive(&credentials.key_id)?)
        .header("APCA-API-SECRET-KEY", sensitive(&credentials.secret)?)
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| "Could not prepare the Alpaca watchlist request.".into())
}

async fn load_trades(
    client: &Client,
    credentials: &Credentials,
    symbols: &[&str],
) -> Result<Trades, String> {
    let response = client
        .execute(build_request(client, credentials, symbols)?)
        .await
        .map_err(|_| "Alpaca is unavailable. The last IEX trade is shown when available.")?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(
            "Alpaca did not authorize the IEX feed. Check your paper API credentials in Settings."
                .into(),
        ),
        StatusCode::TOO_MANY_REQUESTS => {
            return Err("Alpaca is limiting requests. MyFinance will retry shortly.".into())
        }
        _ => {
            return Err(
                "Alpaca could not return the latest trades. MyFinance will retry shortly.".into(),
            )
        }
    }
    let payload = response
        .json()
        .await
        .map_err(|_| "Alpaca returned unreadable trade data.")?;
    Ok(parse_trades(payload, symbols, Utc::now()))
}

#[derive(Deserialize)]
struct Latest {
    trades: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct ProviderTrade {
    p: Number,
    t: String,
}

fn parse_trades(mut payload: Latest, symbols: &[&str], now: DateTime<Utc>) -> Trades {
    symbols
        .iter()
        .filter_map(|&symbol| {
            let record: ProviderTrade =
                serde_json::from_value(payload.trades.remove(symbol)?).ok()?;
            let traded_at = record.t.parse::<DateTime<Utc>>().ok()?;
            if traded_at > now + TimeDelta::minutes(1) {
                return None;
            }
            let price = market_price(&record.p).ok()?;
            Some((symbol.to_owned(), Trade { price, traded_at }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn request_is_read_only_and_uses_the_free_iex_feed() {
        let key = Credentials {
            key_id: "fixture-id".into(),
            secret: "fixture-secret".into(),
        };
        let request = build_request(&Client::new(), &key, &["AAPL", "QQQ", "VOO"]).unwrap();
        assert_eq!(request.method(), reqwest::Method::GET);
        assert_eq!(request.url().host_str(), Some("data.alpaca.markets"));
        assert_eq!(request.url().path(), "/v2/stocks/trades/latest");
        let query: BTreeMap<_, _> = request.url().query_pairs().collect();
        assert_eq!(query["feed"], "iex");
        assert_eq!(query["symbols"], "AAPL,QQQ,VOO");
        assert!(request.headers()["apca-api-key-id"].is_sensitive());
        assert!(request.headers()["apca-api-secret-key"].is_sensitive());
    }

    #[test]
    fn parses_valid_trades_when_other_tickers_have_missing_or_invalid_data() {
        let now = "2026-12-18T17:00:00Z".parse().unwrap();
        let trade = |time: &str, amount: &str| {
            let price: Number = amount.parse().unwrap();
            json!({"p":price,"t":time})
        };
        let time = "2026-12-18T16:59:58.320001Z";
        let latest = serde_json::from_value(json!({"trades": {
            "AAPL": trade(time, "240.105"),
            "VOO": trade(time, "670.012345"),
            "SPY": trade(time, "680"),
            "QQQ": trade("2026-12-20T16:59:58Z", "700"),
            "VTI": trade(time, "-1"),
            "MSFT": null,
            "TSLA": {"p": "invalid", "t": time},
        }}))
        .unwrap();
        let trades = parse_trades(
            latest,
            &["AAPL", "VOO", "QQQ", "VTI", "MSFT", "TSLA", "XYZ"],
            now,
        );
        assert_eq!(trades.len(), 2);
        assert_eq!(trades["AAPL"].price, Price(240_105_000));
        assert_eq!(trades["VOO"].price, Price(670_012_345));
        assert_eq!(
            trades["VOO"].traded_at,
            time.parse::<DateTime<Utc>>().unwrap()
        );
    }

    #[test]
    fn refreshes_added_tickers_and_retires_removed_quotes_without_losing_newer_trades() {
        let voo = BTreeSet::from(["VOO".to_owned()]);
        let aapl = BTreeSet::from(["AAPL".to_owned()]);
        let both = voo.union(&aapl).cloned().collect();
        let mut cache = Cache::default();
        cache.status.connected = true;
        assert!(!cache.should_refresh(&BTreeSet::new(), Instant::now()));
        assert!(cache.should_refresh(&voo, Instant::now()));
        let trade = Trade {
            price: Price(670_012_345),
            traded_at: "2026-12-18T16:59:58Z".parse().unwrap(),
        };
        cache.save_refresh(voo, BTreeMap::from([("VOO".into(), trade.clone())]), None);
        assert!(cache.should_refresh(&both, Instant::now()));
        let older = Trade {
            price: Price(660_000_000),
            traded_at: trade.traded_at - TimeDelta::seconds(20),
        };
        cache.save_refresh(
            both.clone(),
            BTreeMap::from([("VOO".into(), older), ("AAPL".into(), trade)]),
            None,
        );
        assert_eq!(cache.status.trades["VOO"].price, Price(670_012_345));
        assert!(!cache.should_refresh(&aapl, Instant::now()));
        assert!(!cache.status.trades.contains_key("VOO"));
        cache.save_refresh(aapl.clone(), Trades::new(), Some("Test throttling".into()));
        assert!(!cache.should_refresh(&both, Instant::now()));
        assert!(cache.should_refresh(&aapl, Instant::now() + RETRY_INTERVAL));
        assert!(cache.status.trades.contains_key("AAPL"));
    }

    #[test]
    fn market_watch_changes_survive_reopening_the_workspace() {
        use super::super::{change, pricing::Prices, Change};
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("workspace.sqlite");
        let workspace = Workspace::open(&path).unwrap();
        assert_eq!(
            watched_symbols(&workspace).unwrap(),
            BTreeSet::from(["VOO".into()])
        );
        for (symbol, enabled) in [
            (" qqq ", true),
            ("QQQ", true),
            ("AAPL", true),
            ("VOO", false),
        ] {
            change(
                &workspace,
                Prices::new(),
                Change::Track {
                    symbol: symbol.into(),
                    enabled,
                },
            )
            .unwrap();
        }
        drop(workspace);
        let reopened = Workspace::open(&path).unwrap();
        assert_eq!(
            watched_symbols(&reopened).unwrap(),
            BTreeSet::from(["AAPL".into(), "QQQ".into()])
        );
    }

    #[test]
    fn saves_and_removes_credentials_without_putting_them_in_status() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("alpaca.dpapi");
        let feed = IntradayFeed::new(path.clone());
        let key = Credentials {
            key_id: "fixture-id".into(),
            secret: "fixture-secret".into(),
        };
        let status = feed.configure(Some(key)).unwrap();
        assert!(status.connected);
        assert!(!serde_json::to_string(&status).unwrap().contains("fixture-"));
        let reopened = IntradayFeed::new(path.clone());
        assert!(reopened.status().unwrap().connected);
        assert_eq!(reopened.credentials().unwrap().secret, "fixture-secret");
        assert!(!reopened.configure(None).unwrap().connected);
        assert!(!path.exists());
    }
}
