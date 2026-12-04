use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Mutex, time::Duration};

pub const DEFAULT_MODEL: &str = "gpt-6-luna";
pub const CURRENT_SCHEMA: i64 = 7;
const APPLICATION_ID: i64 = 0x4D59464E;

const INITIAL_SCHEMA: &str = "
CREATE TABLE preferences (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    preferred_model TEXT NOT NULL CHECK (
        length(preferred_model) BETWEEN 1 AND 120
        AND preferred_model NOT GLOB '*[^a-zA-Z0-9._:-]*'
    )
) STRICT;
CREATE TABLE accounts (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 120),
    currency TEXT NOT NULL CHECK (currency GLOB '[A-Z][A-Z][A-Z]'),
    UNIQUE (id, currency)
) STRICT;
CREATE TABLE account_valuations (
    account_id TEXT NOT NULL,
    currency TEXT NOT NULL,
    as_of TEXT NOT NULL CHECK (length(as_of) = 10 AND date(as_of) IS as_of),
    amount_minor INTEGER NOT NULL,
    provenance TEXT NOT NULL CHECK (provenance IN ('confirmed','market','estimated','projected')),
    PRIMARY KEY (account_id, as_of, provenance),
    FOREIGN KEY (account_id, currency) REFERENCES accounts(id, currency)
) STRICT;";

const VIEW_PREFERENCES: &str = "
ALTER TABLE preferences ADD COLUMN compact_navigation INTEGER NOT NULL DEFAULT 0
    CHECK (compact_navigation IN (0, 1));
ALTER TABLE preferences ADD COLUMN privacy_mode INTEGER NOT NULL DEFAULT 0
    CHECK (privacy_mode IN (0, 1));";

const OVERVIEW_SCHEMA: &str = "
CREATE TABLE net_worth_snapshots (
    captured_on TEXT PRIMARY KEY NOT NULL CHECK (length(captured_on) = 10 AND date(captured_on) IS captured_on),
    assets_minor INTEGER NOT NULL CHECK (assets_minor BETWEEN 0 AND 9007199254740991),
    liabilities_minor INTEGER NOT NULL CHECK (liabilities_minor BETWEEN 0 AND 9007199254740991)
) STRICT;
CREATE TABLE dashboard_layout (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    layout TEXT NOT NULL
) STRICT;";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub preferred_model: String,
    pub compact_navigation: bool,
    pub privacy_mode: bool,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum PreferenceChange {
    PreferredModel(String),
    CompactNavigation(bool),
    PrivacyMode(bool),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStatus {
    pub schema_version: i64,
    pub preferences: Preferences,
}

pub struct Workspace {
    pub connection: Mutex<Connection>,
}

impl Workspace {
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut db = Connection::open(path).map_err(storage_error)?;
        configure(&db).map_err(storage_error)?;
        migrate(&mut db, CURRENT_SCHEMA)?;
        Ok(Self {
            connection: Mutex::new(db),
        })
    }

    pub fn status(&self) -> Result<WorkspaceStatus, String> {
        let db = self
            .connection
            .lock()
            .map_err(|_| "Workspace storage is unavailable.")?;
        status(&db)
    }

    pub fn update(&self, change: PreferenceChange) -> Result<WorkspaceStatus, String> {
        let db = self
            .connection
            .lock()
            .map_err(|_| "Workspace storage is unavailable.")?;
        apply_preference(&db, change)?;
        status(&db)
    }
}

pub(crate) fn apply_preference(db: &Connection, change: PreferenceChange) -> Result<(), String> {
    match change {
        PreferenceChange::PreferredModel(value) => {
            if !crate::services::valid_slug(&value) {
                return Err("Choose a valid ChatGPT model.".into());
            }
            db.execute(
                "UPDATE preferences SET preferred_model = ?1 WHERE id = 1",
                [value],
            )
        }
        PreferenceChange::CompactNavigation(value) => db.execute(
            "UPDATE preferences SET compact_navigation = ?1 WHERE id = 1",
            [value],
        ),
        PreferenceChange::PrivacyMode(value) => db.execute(
            "UPDATE preferences SET privacy_mode = ?1 WHERE id = 1",
            [value],
        ),
    }
    .map_err(storage_error)?;
    Ok(())
}

pub fn status(db: &Connection) -> Result<WorkspaceStatus, String> {
    let preferences = db.query_row(
        "SELECT preferred_model, compact_navigation, privacy_mode FROM preferences WHERE id = 1",
        [],
        |row| Ok(Preferences {
            preferred_model: row.get(0)?,
            compact_navigation: row.get(1)?,
            privacy_mode: row.get(2)?,
        }),
    ).map_err(storage_error)?;
    Ok(WorkspaceStatus {
        schema_version: schema_version(db)?,
        preferences,
    })
}

pub fn configure(db: &Connection) -> rusqlite::Result<()> {
    db.busy_timeout(Duration::from_secs(3))?;
    db.execute_batch(
        "PRAGMA foreign_keys = ON; PRAGMA trusted_schema = OFF; PRAGMA synchronous = FULL;",
    )
}

pub fn migrate(db: &mut Connection, target: i64) -> Result<(), String> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage_error)?;
    let mut current = schema_version(&tx)?;
    let application = tx
        .pragma_query_value(None, "application_id", |row| row.get::<_, i64>(0))
        .map_err(storage_error)?;
    if current == 0 {
        let empty: bool = tx
            .query_row(
                "SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema)",
                [],
                |row| row.get(0),
            )
            .map_err(storage_error)?;
        if application != 0 || !empty {
            return Err("An unrecognized database occupies the MyFinance workspace path.".into());
        }
    } else if application != APPLICATION_ID || !(1..=target).contains(&current) {
        return Err(
            "This database belongs to another application or needs a newer MyFinance version."
                .into(),
        );
    }
    if current < 1 {
        tx.execute_batch(INITIAL_SCHEMA).map_err(storage_error)?;
        tx.execute(
            "INSERT INTO preferences VALUES (1, ?1)",
            params![DEFAULT_MODEL],
        )
        .map_err(storage_error)?;
        tx.pragma_update(None, "application_id", APPLICATION_ID)
            .map_err(storage_error)?;
        current = 1;
    }
    if current < 2 && target >= 2 {
        tx.execute_batch(VIEW_PREFERENCES).map_err(storage_error)?;
        current = 2;
    }
    if current < 3 && target >= 3 {
        tx.execute_batch(OVERVIEW_SCHEMA).map_err(storage_error)?;
        current = 3;
    }
    if current < 4 && target >= 4 {
        tx.execute_batch(include_str!("finance/schema.sql"))
            .map_err(storage_error)?;
        current = 4;
    }
    if current < 5 && target >= 5 {
        tx.execute_batch(include_str!("wealth/schema.sql"))
            .map_err(storage_error)?;
        current = 5;
    }
    if current < 6 && target >= 6 {
        tx.execute_batch(include_str!("planning/schema.sql"))
            .map_err(storage_error)?;
        current = 6;
    }
    if current < 7 && target >= 7 {
        tx.execute_batch(include_str!("assistant/schema.sql")).map_err(storage_error)?;
        current = 7;
    }
    tx.pragma_update(None, "user_version", current)
        .map_err(storage_error)?;
    tx.commit().map_err(storage_error)
}

fn schema_version(db: &Connection) -> Result<i64, String> {
    db.pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(storage_error)
}

pub fn validate_snapshot(db: &Connection) -> Result<(), String> {
    let application = db
        .pragma_query_value(None, "application_id", |row| row.get::<_, i64>(0))
        .map_err(storage_error)?;
    let version = schema_version(db)?;
    if application != APPLICATION_ID || !(1..=CURRENT_SCHEMA).contains(&version) {
        return Err("The archive contains an unsupported MyFinance database version.".into());
    }
    let mut reference = Connection::open_in_memory().map_err(storage_error)?;
    migrate(&mut reference, version)?;
    if schema_objects(db)? != schema_objects(&reference)? {
        return Err("The archive database schema does not match MyFinance.".into());
    }
    let integrity: String = db
        .query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))
        .map_err(storage_error)?;
    let broken_keys: bool = db
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |row| row.get(0),
        )
        .map_err(storage_error)?;
    let preference_count: i64 = db
        .query_row("SELECT count(*) FROM preferences", [], |row| row.get(0))
        .map_err(storage_error)?;
    if integrity != "ok" || broken_keys || preference_count != 1 {
        return Err("The archive database failed its integrity checks.".into());
    }
    Ok(())
}

type SchemaObject = (String, String, String, Option<String>);

fn schema_objects(db: &Connection) -> Result<Vec<SchemaObject>, String> {
    let mut statement = db
        .prepare("SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name")
        .map_err(storage_error)?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .map_err(storage_error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(storage_error)
}

fn storage_error(_: rusqlite::Error) -> String {
    "The MyFinance database could not complete the operation.".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_v1_and_preserves_a_model_preference_and_records() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("workspace.sqlite");
        {
            let mut v1 = Connection::open(&path).unwrap();
            migrate(&mut v1, 1).unwrap();
            v1.execute("UPDATE preferences SET preferred_model = 'gpt-6.2-sol'", [])
                .unwrap();
            v1.execute(
                "INSERT INTO accounts VALUES ('fixture','Synthetic checking','USD')",
                [],
            )
            .unwrap();
        }
        let workspace = Workspace::open(&path).unwrap();
        let preferences = workspace.status().unwrap().preferences;
        assert_eq!(preferences.preferred_model, "gpt-6.2-sol");
        assert!(!preferences.compact_navigation);
        let conn = workspace.connection.lock().unwrap();
        assert_eq!(schema_version(&conn).unwrap(), CURRENT_SCHEMA);
        assert_eq!(
            conn.query_row("SELECT name FROM accounts", [], |row| row
                .get::<_, String>(0))
                .unwrap(),
            "Synthetic checking"
        );
        validate_snapshot(&conn).unwrap();
    }

    #[test]
    fn defaults_to_luna_and_persists_a_choice_and_shell_preferences() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("workspace.sqlite");
        let workspace = Workspace::open(&path).unwrap();
        assert_eq!(
            workspace.status().unwrap().preferences.preferred_model,
            DEFAULT_MODEL
        );
        assert!(workspace
            .update(PreferenceChange::PreferredModel("bad model".into()))
            .is_err());
        workspace
            .update(PreferenceChange::PreferredModel("gpt-6.2-sol".into()))
            .unwrap();
        workspace
            .update(PreferenceChange::CompactNavigation(true))
            .unwrap();
        workspace
            .update(PreferenceChange::PrivacyMode(true))
            .unwrap();
        drop(workspace);
        let prefs = Workspace::open(&path)
            .unwrap()
            .status()
            .unwrap()
            .preferences;
        assert_eq!(
            prefs,
            Preferences {
                preferred_model: "gpt-6.2-sol".into(),
                compact_navigation: true,
                privacy_mode: true,
            }
        );
    }

    #[test]
    fn rejects_an_unrelated_database_without_rewriting_it() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE unrelated (item TEXT); INSERT INTO unrelated VALUES ('preserve');",
        )
        .unwrap();
        assert!(migrate(&mut db, CURRENT_SCHEMA).is_err());
        let item: String = db
            .query_row("SELECT item FROM unrelated", [], |row| row.get(0))
            .unwrap();
        assert_eq!(item, "preserve");
        assert!(validate_snapshot(&db).is_err());
    }

    #[test]
    fn refuses_backup_schemas_with_additional_triggers() {
        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db, CURRENT_SCHEMA).unwrap();
        db.execute_batch("CREATE TRIGGER unrecognized AFTER INSERT ON accounts BEGIN DELETE FROM preferences; END;").unwrap();
        assert!(validate_snapshot(&db).unwrap_err().contains("schema"));
    }
}
