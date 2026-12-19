use super::{ledger::Price, pricing::market_price};
use crate::auth::dpapi;
use chrono::{DateTime, TimeDelta, Utc};
use reqwest::{header::HeaderValue, Client, Request, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Number;
use std::{
    fs,
    io::{ErrorKind, Write},
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};

const POLL_INTERVAL: Duration = Duration::from_secs(15);
const RETRY_INTERVAL: Duration = Duration::from_secs(60);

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
    traded_at: String,
}

#[derive(Default, Clone, Serialize)]
pub struct Status {
    connected: bool,
    trade: Option<Trade>,
    warning: Option<String>,
}

#[derive(Default)]
struct Cache {
    status: Status,
    retry_at: Option<Instant>,
    generation: u64,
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

    pub async fn refresh(&self, client: &Client) -> Result<Status, String> {
        let Ok(_request) = self.network.try_lock() else {
            return self.status();
        };
        let lock_error = "The Alpaca connection is unavailable.";
        let (generation, credentials) = {
            let cache = self.cache.lock().map_err(|_| lock_error)?;
            if !cache.status.connected || cache.retry_at.is_some_and(|next| Instant::now() < next) {
                return Ok(cache.status.clone());
            }
            (cache.generation, self.credentials())
        };
        let outcome = match credentials {
            Ok(credentials) => load_trade(client, &credentials).await,
            Err(error) => Err(error),
        };
        let mut cache = self.cache.lock().map_err(|_| lock_error)?;
        if cache.generation == generation {
            let delay = match outcome {
                Ok(trade) => {
                    cache.status.trade = Some(trade);
                    cache.status.warning = None;
                    POLL_INTERVAL
                }
                Err(error) => {
                    cache.status.warning = Some(error);
                    RETRY_INTERVAL
                }
            };
            cache.retry_at = Some(Instant::now() + delay);
        }
        Ok(cache.status.clone())
    }
}

fn build_request(client: &Client, credentials: &Credentials) -> Result<Request, String> {
    let sensitive = |value: &str| {
        let mut header =
            HeaderValue::from_str(value).map_err(|_| "Invalid Alpaca API credentials.")?;
        header.set_sensitive(true);
        Ok::<_, &str>(header)
    };
    client
        .get("https://data.alpaca.markets/v2/stocks/VOO/trades/latest")
        .query(&[("feed", "iex")])
        .header("APCA-API-KEY-ID", sensitive(&credentials.key_id)?)
        .header("APCA-API-SECRET-KEY", sensitive(&credentials.secret)?)
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| "Could not prepare the Alpaca VOO request.".into())
}

async fn load_trade(client: &Client, credentials: &Credentials) -> Result<Trade, String> {
    let response = client
        .execute(build_request(client, credentials)?)
        .await
        .map_err(|_| "Alpaca is unavailable. The last IEX trade is shown when available.")?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(
            "Alpaca did not authorize the IEX feed. Check your paper API credentials in Settings."
                .into(),
        ),
        StatusCode::NOT_FOUND => return Err("Alpaca returned no IEX trade for VOO.".into()),
        StatusCode::TOO_MANY_REQUESTS => {
            return Err("Alpaca is limiting requests. MyFinance will retry shortly.".into())
        }
        _ => {
            return Err(
                "Alpaca could not return the latest VOO trade. MyFinance will retry shortly."
                    .into(),
            )
        }
    }
    let payload = response
        .json()
        .await
        .map_err(|_| "Alpaca returned unreadable trade data.")?;
    parse_trade(payload, Utc::now())
}

#[derive(Deserialize)]
struct Latest {
    symbol: String,
    trade: Option<ProviderTrade>,
}

#[derive(Deserialize)]
struct ProviderTrade {
    p: Number,
    t: String,
}

fn parse_trade(payload: Latest, now: DateTime<Utc>) -> Result<Trade, String> {
    if payload.symbol != "VOO" {
        return Err("Alpaca returned a different symbol.".into());
    }
    let record = payload
        .trade
        .ok_or("Alpaca returned no IEX trade for VOO.")?;
    let time = record
        .t
        .parse::<DateTime<Utc>>()
        .map_err(|_| "Alpaca returned an invalid trade time.")?;
    if time > now + TimeDelta::minutes(1) {
        return Err("Alpaca returned a trade time in the future.".into());
    }
    Ok(Trade {
        price: market_price(&record.p).map_err(|_| "Alpaca returned an invalid VOO price.")?,
        traded_at: time.to_rfc3339(),
    })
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
        let request = build_request(&Client::new(), &key).unwrap();
        assert_eq!(request.method(), reqwest::Method::GET);
        assert_eq!(
            request.url().as_str(),
            "https://data.alpaca.markets/v2/stocks/VOO/trades/latest?feed=iex"
        );
        assert!(request.headers()["apca-api-key-id"].is_sensitive());
        assert!(request.headers()["apca-api-secret-key"].is_sensitive());
    }

    #[test]
    fn checks_symbol_time_and_exact_price() {
        let now = "2026-12-18T17:00:00Z".parse().unwrap();
        let trade = |symbol: &str, time: &str, amount: &str| {
            let price: Number = amount.parse().unwrap();
            serde_json::from_value(json!({"symbol":symbol,"trade":{"p":price,"t":time}})).unwrap()
        };
        let valid = trade("VOO", "2026-12-18T16:59:58.320001Z", "670.012345");
        assert_eq!(parse_trade(valid, now).unwrap().price, Price(670_012_345));
        assert!(parse_trade(trade("SPY", "2026-12-18T16:59:58Z", "670"), now).is_err());
        assert!(parse_trade(trade("VOO", "2026-12-20T16:59:58Z", "670"), now).is_err());
        assert!(parse_trade(trade("VOO", "2026-12-18T16:59:58Z", "-1"), now).is_err());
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
