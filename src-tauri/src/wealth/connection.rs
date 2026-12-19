use super::pricing::{
    validated_key, MarketCache, KEY_REJECTED, LOCAL_LIMIT, RATE_LIMITED, REQUEST_LIMIT,
};
use crate::{auth::dpapi, workspace::Workspace};
use chrono::Utc;
use reqwest::Client;
use serde::Serialize;
use std::{
    fs,
    io::{ErrorKind, Write},
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::sync::{watch, Mutex as AsyncMutex};
use zeroize::Zeroizing;

#[derive(Serialize)]
pub struct Status {
    saved: bool,
    warning: Option<String>,
}

#[derive(Clone, Default)]
struct Schedule {
    after: Option<(String, bool)>,
    retry_after: Option<Instant>,
    warning: Option<String>,
}

pub struct MarketConnection {
    path: PathBuf,
    schedule: Mutex<Schedule>,
    refreshing: AsyncMutex<()>,
    credentials_changed: watch::Sender<()>,
}

impl MarketConnection {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            schedule: Mutex::new(Schedule::default()),
            refreshing: AsyncMutex::new(()),
            credentials_changed: watch::channel(()).0,
        }
    }

    pub fn status(&self) -> Status {
        Status {
            saved: self.path.is_file(),
            warning: self
                .schedule
                .try_lock()
                .ok()
                .and_then(|state| state.warning.clone()),
        }
    }

    pub fn key(&self) -> Result<Option<Zeroizing<String>>, String> {
        let protected = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("Could not read the saved Massive key.".into()),
        };
        let decoded = Zeroizing::new(dpapi(&protected, false).map_err(|_| {
            "Windows could not unlock the saved Massive key. Replace it in Settings."
        })?);
        let key = std::str::from_utf8(&decoded).map_err(|_| "The saved Massive key is invalid.")?;
        Ok(Some(Zeroizing::new(validated_key(key)?.to_owned())))
    }

    pub fn configure(&self, key: Option<&str>) -> Result<Status, String> {
        let mut schedule = self
            .schedule
            .lock()
            .map_err(|_| "Could not update the market connection.")?;
        if let Some(key) = key {
            let encrypted = dpapi(validated_key(key)?.as_bytes(), true)
                .map_err(|_| "Windows could not protect the Massive key.")?;
            let folder = self.path.parent().ok_or("Missing app-data folder.")?;
            let mut pending = tempfile::NamedTempFile::new_in(folder)
                .map_err(|_| "Could not stage the protected Massive key.")?;
            pending
                .write_all(&encrypted)
                .and_then(|_| pending.as_file().sync_all())
                .map_err(|_| "Could not write the protected Massive key.")?;
            pending
                .persist(&self.path)
                .map_err(|_| "Could not save the protected Massive key.")?;
        } else if let Err(error) = fs::remove_file(&self.path) {
            if error.kind() != ErrorKind::NotFound {
                return Err("Could not remove the saved Massive key.".into());
            }
        }
        *schedule = Schedule::default();
        self.credentials_changed.send_replace(());
        Ok(Status {
            saved: key.is_some(),
            warning: None,
        })
    }

    pub async fn refresh(
        &self,
        workspace: &Workspace,
        cache: &MarketCache,
        client: &Client,
    ) -> Result<bool, String> {
        let Ok(_refresh) = self.refreshing.try_lock() else {
            return Ok(false);
        };
        let mut credentials = self.credentials_changed.subscribe();
        let (key, mut state) = {
            let mut schedule = self
                .schedule
                .lock()
                .map_err(|_| "The market connection is unavailable.")?;
            let now = Instant::now();
            if schedule.retry_after.is_some_and(|next| now < next) {
                return Ok(false);
            }
            credentials.borrow_and_update();
            let Some(key) = self.key().inspect_err(|error| {
                schedule.warning = Some(error.clone());
                schedule.retry_after = Some(now + Duration::from_secs(900));
            })?
            else {
                return Ok(false);
            };
            (key, schedule.clone())
        };
        let due = cache.due(Utc::now(), super::refresh_targets(workspace)?)?;
        let mut targets: Vec<_> = due.into_iter().collect();
        if !targets.is_empty() {
            state.warning = None;
        }
        let start = state
            .after
            .as_ref()
            .map_or(0, |last| targets.partition_point(|target| target <= last));
        targets.rotate_left(start);
        let mut changed = false;
        for (symbol, adjusted) in targets.into_iter().take(REQUEST_LIMIT) {
            let result = tokio::select! {
                biased;
                _ = credentials.changed() => return Ok(changed),
                result = cache.fetch(client, &key, &symbol, adjusted) => result,
            };
            match result {
                Ok(result) => changed |= !result.used_cache,
                Err(error) if error == LOCAL_LIMIT => break,
                Err(error) if error == KEY_REJECTED || error == RATE_LIMITED => {
                    state.retry_after = Some(
                        Instant::now()
                            + Duration::from_secs(if error == KEY_REJECTED { 900 } else { 65 }),
                    );
                    state.warning = Some(error);
                    break;
                }
                Err(error) => state.warning = Some(error),
            }
            state.after = Some((symbol, adjusted));
        }
        let mut schedule = self
            .schedule
            .lock()
            .map_err(|_| "The market connection is unavailable.")?;
        if !credentials.has_changed().unwrap_or(true) {
            *schedule = state;
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_key_can_be_replaced_reopened_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("massive.dpapi");
        let connection = MarketConnection::new(path.clone());
        assert!(connection.key().unwrap().is_none());
        let key = "Synthetic_Massive_Key_123";
        assert!(connection.configure(Some(key)).unwrap().saved);
        assert!(!fs::read(&path)
            .unwrap()
            .windows(key.len())
            .any(|bytes| bytes == key.as_bytes()));
        assert!(connection.configure(Some("invalid key")).is_err());
        assert_eq!(
            MarketConnection::new(path.clone())
                .key()
                .unwrap()
                .unwrap()
                .as_str(),
            key
        );
        assert!(!connection.configure(None).unwrap().saved);
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn automatic_refresh_skips_both_cached_voo_series_after_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let cache_path = dir.path().join("market.sqlite");
        let workspace = Workspace::open(&dir.path().join("workspace.sqlite")).unwrap();
        let key_path = dir.path().join("massive.dpapi");
        MarketConnection::new(key_path.clone())
            .configure(Some("Synthetic_Massive_Key_123"))
            .unwrap();
        let cache = MarketCache::open(&cache_path).unwrap();
        rusqlite::Connection::open(cache_path)
            .unwrap()
            .execute_batch(
                "INSERT INTO fetched VALUES ('VOO',0,'2099-01-01'), ('VOO',1,'2099-01-01');
                 INSERT INTO bars VALUES ('VOO',0,'2099-01-01',100000000,'2099-01-01T00:00:00+00:00'),
                                         ('VOO',1,'2099-01-01',100000000,'2099-01-01T00:00:00+00:00');",
            )
            .unwrap();
        let client = Client::builder()
            .proxy(reqwest::Proxy::all("http://127.0.0.1:1").unwrap())
            .build()
            .unwrap();
        let connection = MarketConnection::new(key_path);
        assert!(!connection
            .refresh(&workspace, &cache, &client)
            .await
            .unwrap());
        assert!(connection.status().warning.is_none());
    }
}
