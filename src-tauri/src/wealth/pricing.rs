use super::ledger::{ticker, Price};
use crate::finance::amounts::{round, MAX_MINOR};
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, NaiveDateTime, Timelike, Utc, Weekday};
use reqwest::Client;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Number;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

const OVERNIGHT_EPOCH: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();

#[derive(Clone, Debug)]
pub struct Mark {
    pub date: NaiveDate,
    pub price: Price,
    pub retrieved_at: Option<String>,
}

impl Mark {
    pub fn stale(&self, day: NaiveDate) -> bool {
        (day - self.date).num_days() > 4
    }
    pub fn view(&self, day: NaiveDate) -> PriceView {
        PriceView {
            date: self.date.to_string(),
            price: self.price,
            retrieved_at: self.retrieved_at.clone(),
            stale: self.stale(day),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceView {
    date: String,
    price: Price,
    retrieved_at: Option<String>,
    stale: bool,
}

pub type Series = BTreeMap<NaiveDate, Mark>;
pub type Prices = BTreeMap<(String, bool), Series>;
pub const REQUEST_LIMIT: usize = 5;
pub const KEY_REJECTED: &str =
    "Massive did not authorize this price request. Check your key and Stocks plan.";
pub const RATE_LIMITED: &str = "Massive's rate limit was reached. Wait before trying again.";
pub const LOCAL_LIMIT: &str =
    "The five-request market limit has been reached. Try again in a minute.";

pub fn validated_key(key: &str) -> Result<&str, String> {
    let key = key.trim();
    if key.is_empty()
        || key.len() > 256
        || !key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err("Enter a valid Massive Stocks API key in the app.".into());
    }
    Ok(key)
}

fn db_error(_: rusqlite::Error) -> String {
    "The local market price cache could not complete the operation.".into()
}

pub struct MarketCache {
    db: Mutex<Connection>,
    calls: Mutex<VecDeque<Instant>>,
    network: tokio::sync::Mutex<()>,
}

impl MarketCache {
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut conn = Connection::open(path).map_err(db_error)?;
        conn.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA secure_delete = ON;
            CREATE TABLE IF NOT EXISTS bars (
                symbol TEXT NOT NULL, split_adjusted INTEGER NOT NULL CHECK(split_adjusted IN (0, 1)),
                session TEXT NOT NULL, micros INTEGER NOT NULL CHECK(micros > 0), retrieved TEXT NOT NULL,
                PRIMARY KEY(symbol, split_adjusted, session)
            ) STRICT;
            CREATE TABLE IF NOT EXISTS fetched (
                symbol TEXT NOT NULL, split_adjusted INTEGER NOT NULL, through_date TEXT NOT NULL,
                PRIMARY KEY(symbol, split_adjusted)
            ) STRICT;").map_err(db_error)?;
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(db_error)?;
        if version == 0 {
            let start = (OVERNIGHT_EPOCH - Days::new(1)).to_string();
            let tx = conn.transaction().map_err(db_error)?;
            // Old cache entries have no original timestamp, so refetch only the affected period.
            tx.execute("DELETE FROM bars WHERE session >= ?1", [&start])
                .map_err(db_error)?;
            tx.execute("DELETE FROM fetched WHERE through_date >= ?1", [&start])
                .map_err(db_error)?;
            tx.pragma_update(None, "user_version", 1)
                .map_err(db_error)?;
            tx.commit().map_err(db_error)?;
        }
        Ok(Self {
            db: Mutex::new(conn),
            calls: Mutex::new(VecDeque::new()),
            network: tokio::sync::Mutex::new(()),
        })
    }

    pub fn reserve(&self) -> Result<(), String> {
        let mut recent = self
            .calls
            .lock()
            .map_err(|_| "The market request limit is unavailable.")?;
        let now = Instant::now();
        while recent
            .front()
            .is_some_and(|call| now.duration_since(*call) >= Duration::from_secs(60))
        {
            recent.pop_front();
        }
        if recent.len() >= REQUEST_LIMIT {
            return Err(LOCAL_LIMIT.into());
        }
        recent.push_back(now);
        Ok(())
    }

    pub fn due(
        &self,
        now: DateTime<Utc>,
        mut targets: BTreeSet<(String, bool)>,
    ) -> Result<BTreeSet<(String, bool)>, String> {
        let db = self.db.lock().map_err(|_| "The market cache is busy.")?;
        let mut query = db.prepare(
            "SELECT f.symbol, f.split_adjusted FROM fetched f WHERE f.through_date >= ?1
             AND EXISTS (SELECT 1 FROM bars b WHERE b.symbol = f.symbol AND b.split_adjusted = f.split_adjusted
                         AND (b.session >= ?1 OR b.retrieved >= ?2))",
        ).map_err(db_error)?;
        // A provider lag, holiday, or thinly traded symbol may produce no bar for the requested date.
        let retry_cutoff = now - chrono::TimeDelta::minutes(15);
        let fresh = query
            .query_map(
                params![
                    available_through(now).to_string(),
                    retry_cutoff.to_rfc3339()
                ],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(db_error)?;
        for item in fresh {
            targets.remove(&item.map_err(db_error)?);
        }
        Ok(targets)
    }

    pub fn read(&self) -> Result<Prices, String> {
        let db = self.db.lock().map_err(|_| "The market cache is busy.")?;
        let mut query = db.prepare("SELECT symbol, split_adjusted, session, micros, retrieved FROM bars ORDER BY session").map_err(db_error)?;
        let rows = query
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .map_err(db_error)?;
        let mut result: Prices = BTreeMap::new();
        for row in rows {
            let (symbol, adjusted, day, price, retrieved) = row.map_err(db_error)?;
            let date = day
                .parse()
                .map_err(|_| "A cached market date is invalid.")?;
            result.entry((symbol, adjusted)).or_default().insert(
                date,
                Mark {
                    date,
                    price: Price(price),
                    retrieved_at: Some(retrieved),
                },
            );
        }
        Ok(result)
    }

    pub async fn clear(&self) -> Result<(), String> {
        let _guard = self.network.lock().await;
        let mut db = self.db.lock().map_err(|_| "The market cache is busy.")?;
        let tx = db.transaction().map_err(db_error)?;
        tx.execute_batch("DELETE FROM bars; DELETE FROM fetched;")
            .map_err(db_error)?;
        tx.commit().map_err(db_error)
    }

    pub async fn fetch(
        &self,
        client: &Client,
        key: &str,
        symbol: &str,
        benchmark: bool,
    ) -> Result<FetchResult, String> {
        let symbol = ticker(symbol)?;
        let key = validated_key(key)?;
        let _guard = self.network.lock().await;
        let now = Utc::now();
        let last = available_through(now);
        let through = last.to_string();
        let start = last
            .checked_sub_months(Months::new(24))
            .ok_or("Invalid market history window.")?
            + Days::new(2);
        {
            let db = self.db.lock().map_err(|_| "The market cache is busy.")?;
            let latest: Option<String> = db
                .query_row(
                    "SELECT session FROM bars WHERE symbol=?1 AND split_adjusted=?2 ORDER BY session DESC LIMIT 1",
                    params![symbol, benchmark],
                    |row| row.get(0),
                )
                .optional()
                .map_err(db_error)?;
            if let Some(latest_session) = latest.filter(|date| date >= &through) {
                return Ok(FetchResult {
                    symbol,
                    downloaded: 0,
                    used_cache: true,
                    latest_session,
                });
            }
        }
        self.reserve()?;
        let url =
            format!("https://api.massive.com/v2/aggs/ticker/{symbol}/range/1/day/{start}/{last}");
        let response = client
            .get(url)
            .query(&[
                ("adjusted", if benchmark { "true" } else { "false" }),
                ("sort", "asc"),
                ("limit", "50000"),
            ])
            .bearer_auth(key)
            .send()
            .await
            .map_err(|_| "Massive is unavailable. Saved prices remain available.")?;
        match response.status().as_u16() {
            200 => {}
            401 | 403 => return Err(KEY_REJECTED.into()),
            429 => return Err(RATE_LIMITED.into()),
            status => {
                return Err(format!(
                    "Massive returned HTTP {status}. Saved prices remain available."
                ))
            }
        }
        let bars: Bars = response
            .json()
            .await
            .map_err(|_| "Massive returned unreadable daily price data.")?;
        let parsed = daily_sessions(bars, &symbol, benchmark, start, last)?;
        let latest_session = parsed
            .last_key_value()
            .ok_or("Massive returned no trading sessions.")?
            .0
            .to_string();
        let fetched = Utc::now().to_rfc3339();
        let mut db = self.db.lock().map_err(|_| "The market cache is busy.")?;
        let tx = db.transaction().map_err(db_error)?;
        if benchmark {
            tx.execute(
                "DELETE FROM bars WHERE symbol=?1 AND split_adjusted=1",
                [&symbol],
            )
            .map_err(db_error)?;
        }
        for (date, price) in &parsed {
            tx.execute("INSERT INTO bars VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(symbol,split_adjusted,session)
                DO UPDATE SET micros=excluded.micros, retrieved=excluded.retrieved", params![symbol, benchmark, date.to_string(), price.0, fetched]).map_err(db_error)?;
        }
        tx.execute("INSERT INTO fetched VALUES (?1, ?2, ?3) ON CONFLICT(symbol,split_adjusted) DO UPDATE SET through_date=excluded.through_date",
            params![symbol, benchmark, through]).map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(FetchResult {
            symbol,
            downloaded: parsed.len(),
            used_cache: false,
            latest_session,
        })
    }
}

#[derive(Deserialize)]
struct Bars {
    ticker: String,
    adjusted: bool,
    status: String,
    next_url: Option<String>,
    #[serde(default)]
    results: Vec<Bar>,
}

#[derive(Deserialize)]
struct Bar {
    #[serde(rename = "t")]
    time: i64,
    #[serde(rename = "c")]
    close: Number,
}

fn daily_sessions(
    bars: Bars,
    symbol: &str,
    benchmark: bool,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<BTreeMap<NaiveDate, Price>, String> {
    if bars.ticker != symbol
        || bars.adjusted != benchmark
        || !matches!(bars.status.as_str(), "OK" | "DELAYED")
        || bars.next_url.is_some()
        || bars.results.len() > 735
    {
        return Err("Massive returned unexpected history. The previous cache is intact.".into());
    }
    let mut sessions = BTreeMap::new();
    for bar in bars.results {
        let instant = DateTime::from_timestamp_millis(bar.time)
            .ok_or("The market bar timestamp is invalid.")?;
        let date = daily_trade_date(instant);
        if !(start..=end).contains(&date)
            || sessions.insert(date, market_price(&bar.close)?).is_some()
        {
            return Err("Massive returned a duplicate or out-of-range trading session.".into());
        }
    }
    if sessions.is_empty() {
        return Err("Massive returned no trading sessions. Check the symbol and plan.".into());
    }
    Ok(sessions)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchResult {
    symbol: String,
    downloaded: usize,
    pub used_cache: bool,
    latest_session: String,
}

pub(super) fn market_price(value: &Number) -> Result<Price, String> {
    let invalid = "Massive returned a price outside the supported USD precision or range.";
    let repr = value.to_string();
    let (mantissa, exponent) = repr
        .split_once(['e', 'E'])
        .map_or(Ok((repr.as_str(), 0)), |(s, e)| {
            e.parse::<i32>().map(|e| (s, e)).map_err(|_| invalid)
        })?;
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits: i128 = format!("{whole}{fraction}").parse().map_err(|_| invalid)?;
    let shift = exponent
        .checked_add(6)
        .and_then(|exp| exp.checked_sub(fraction.len() as i32))
        .ok_or(invalid)?;
    let scale = 10_i128.checked_pow(shift.unsigned_abs()).ok_or(invalid)?;
    let scaled = if shift >= 0 {
        digits.checked_mul(scale).ok_or(invalid)?
    } else {
        round(digits, scale)
    };
    if !(1..=i128::from(MAX_MINOR)).contains(&scaled) {
        return Err(invalid.into());
    }
    Ok(Price(scaled as i64))
}

fn eastern_time(instant: DateTime<Utc>) -> NaiveDateTime {
    let year = instant.year();
    let sunday = |month, hour| {
        let first = NaiveDate::from_ymd_opt(year, month, 1).expect("valid month");
        let offset =
            (7 + Weekday::Sun.num_days_from_monday() - first.weekday().num_days_from_monday()) % 7;
        let day = first + Days::new(u64::from(offset + if month == 3 { 7 } else { 0 }));
        day.and_hms_opt(hour, 0, 0).expect("valid time").and_utc()
    };
    let daylight = instant >= sunday(3, 7) && instant < sunday(11, 6);
    (instant - chrono::TimeDelta::hours(if daylight { 4 } else { 5 })).naive_utc()
}

fn daily_trade_date(instant: DateTime<Utc>) -> NaiveDate {
    let eastern = eastern_time(instant);
    let date = eastern.date();
    // Daily bars beginning at 9 PM ET belong to the session ending the next day.
    if date >= OVERNIGHT_EPOCH - Days::new(1) && eastern.hour() == 21 {
        date + Days::new(1)
    } else {
        date
    }
}

fn available_through(now: DateTime<Utc>) -> NaiveDate {
    let time = eastern_time(now);
    let mut date = time.date();
    // Massive publishes Basic daily bars at 8:15 PM Eastern. Allow a short delivery buffer.
    if time.hour() * 60 + time.minute() < 20 * 60 + 30 {
        date -= chrono::TimeDelta::days(1);
    }
    while matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
        date -= chrono::TimeDelta::days(1);
    }
    date
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_uses_published_eastern_sessions_and_skips_fresh_targets() {
        let time = |value: &str| value.parse::<DateTime<Utc>>().unwrap();
        let before = time("2026-07-14T00:20:00Z");
        let after = time("2026-07-14T00:31:00Z");
        assert_eq!(available_through(before).to_string(), "2026-07-10");
        assert_eq!(available_through(after).to_string(), "2026-07-13");
        assert_eq!(
            available_through(time("2026-12-20T02:00:00Z")).to_string(),
            "2026-12-18"
        );

        let dir = tempfile::tempdir().unwrap();
        let cache = MarketCache::open(&dir.path().join("market.sqlite")).unwrap();
        cache
            .db
            .lock()
            .unwrap()
            .execute_batch("INSERT INTO fetched VALUES ('VOO',0,'2026-07-13');
                INSERT INTO bars VALUES ('VOO',0,'2026-07-13',123000000,'2026-07-14T00:30:00+00:00');")
            .unwrap();
        let targets = BTreeSet::from([("VOO".into(), false), ("VOO".into(), true)]);
        assert_eq!(
            cache.due(after, targets).unwrap(),
            BTreeSet::from([("VOO".into(), true)])
        );
    }

    #[test]
    fn overnight_bars_are_labeled_with_the_date_the_session_ends() {
        let timestamp = |value: &str| value.parse::<DateTime<Utc>>().unwrap();
        let rows = [
            ("2026-12-04T05:00:00Z", "2026-12-04"),
            ("2026-12-07T02:00:00Z", "2026-12-07"),
            ("2026-12-17T02:00:00Z", "2026-12-17"),
            ("2027-07-07T01:00:00Z", "2027-07-07"),
        ];
        for (value, session) in rows {
            let instant = timestamp(value);
            let date = session.parse().unwrap();
            let provider = Bars {
                ticker: "VOO".into(),
                adjusted: false,
                status: "OK".into(),
                next_url: None,
                results: vec![Bar {
                    time: instant.timestamp_millis(),
                    close: Number::from(661),
                }],
            };
            let parsed = daily_sessions(provider, "VOO", false, date, date).unwrap();
            assert_eq!(parsed[&date], Price(661_000_000));
        }
    }

    #[test]
    fn reopens_legacy_cache_and_refetches_only_affected_bars() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("market.sqlite");
        let cache = MarketCache::open(&path).unwrap();
        cache
            .db
            .lock()
            .unwrap()
            .execute_batch(
                "PRAGMA user_version=0;
             INSERT INTO fetched VALUES ('VOO',0,'2026-12-17');
             INSERT INTO bars VALUES ('VOO',0,'2026-12-04',123000000,'2026-12-19T00:34:00+00:00'),
                                     ('VOO',0,'2026-12-16',124000000,'2026-12-19T00:34:00+00:00');",
            )
            .unwrap();
        drop(cache);
        let cache = MarketCache::open(&path).unwrap();
        assert_eq!(cache.read().unwrap()[&("VOO".into(), false)].len(), 1);
        let now: DateTime<Utc> = "2026-12-19T00:50:00Z".parse().unwrap();
        let targets = BTreeSet::from([("VOO".into(), false)]);
        assert_eq!(cache.due(now, targets.clone()).unwrap(), targets);
        cache
            .db
            .lock()
            .unwrap()
            .execute_batch(
                "INSERT INTO fetched VALUES ('VOO',0,'2026-12-17');
             INSERT INTO bars VALUES ('VOO',0,'2026-12-16',124000000,'2026-12-19T00:34:00+00:00');",
            )
            .unwrap();
        assert!(cache
            .due(now - chrono::TimeDelta::minutes(5), targets.clone())
            .unwrap()
            .is_empty());
        assert_eq!(cache.due(now, targets.clone()).unwrap(), targets);
    }

    #[test]
    fn daily_bars_use_eastern_sessions_and_exact_price_micros() {
        let bar = |timestamp: &str| {
            format!(
                r#"{{"t":{},"c":123.4567895}}"#,
                timestamp
                    .parse::<DateTime<Utc>>()
                    .unwrap()
                    .timestamp_millis()
            )
        };
        let response = |results: &str| {
            serde_json::from_str::<Bars>(&format!(
                r#"{{"ticker":"SYNTH","adjusted":false,"status":"OK","results":[{results}]}}"#
            ))
            .unwrap()
        };
        let start: NaiveDate = "2026-03-06".parse().unwrap();
        let end: NaiveDate = "2026-03-09".parse().unwrap();
        let winter = bar("2026-03-06T05:00:00Z");
        let summer = bar("2026-03-09T04:00:00Z");
        let sessions = daily_sessions(
            response(&format!("{winter},{summer}")),
            "SYNTH",
            false,
            start,
            end,
        )
        .unwrap();
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[&start], Price(123_456_790));
        assert_eq!(sessions[&end], Price(123_456_790));
        assert!(daily_sessions(response(&summer), "OTHER", false, start, end).is_err());
        assert!(daily_sessions(response(&summer), "SYNTH", true, start, end).is_err());
        assert!(daily_sessions(
            response(&format!("{winter},{winter}")),
            "SYNTH",
            false,
            start,
            end
        )
        .is_err());
        assert!(daily_sessions(
            response(&bar("2026-03-10T04:00:00Z")),
            "SYNTH",
            false,
            start,
            end
        )
        .is_err());
    }

    #[tokio::test]
    async fn market_request_limit_and_cache_purge_use_local_state() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("market_cache.sqlite");
        let cache = MarketCache::open(&path).unwrap();
        for _ in 0..5 {
            cache.reserve().unwrap();
        }
        assert!(cache.reserve().unwrap_err().contains("five-request"));
        let last = available_through(Utc::now());
        {
            let db = cache.db.lock().unwrap();
            db.execute(
                "INSERT INTO bars VALUES ('SYNTH',0,?1,123000000,'2026-01-01T20:00:00Z')",
                [last.to_string()],
            )
            .unwrap();
            db.execute(
                "INSERT INTO fetched VALUES ('SYNTH',0,?1)",
                [last.to_string()],
            )
            .unwrap();
        }
        let cached = cache
            .fetch(&Client::new(), "fixture-key", "SYNTH", false)
            .await
            .unwrap();
        assert!(cached.used_cache);
        assert!(cache
            .fetch(&Client::new(), "fixture-key", "SYNTH", true)
            .await
            .unwrap_err()
            .contains("five-request"));
        assert_eq!(cache.read().unwrap().len(), 1);
        cache.clear().await.unwrap();
        assert!(MarketCache::open(&path).unwrap().read().unwrap().is_empty());
        assert!(cache
            .fetch(&Client::new(), "fixture-key", "SYNTH", false)
            .await
            .unwrap_err()
            .contains("five-request"));
    }
}
