use std::collections::BTreeMap;

use rusqlite::{params, params_from_iter, types::ValueRef, Connection, ToSql};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const TABLES: &[(&str, &[&str], &str)] = &[
    ("preferences", &["id"], "Workspace preferences"),
    ("income_profiles", &["id"], "Income profile"),
    (
        "finance_preferences",
        &["id"],
        "Income and discretionary settings",
    ),
    ("recurring_expenses", &["id"], "Recurring expense"),
    ("accounts", &["id"], "Asset or account"),
    (
        "account_valuations",
        &["account_id", "as_of", "provenance"],
        "Account valuation",
    ),
    ("loans", &["id"], "Loan"),
    ("dashboard_layout", &["id"], "Overview layout"),
    (
        "net_worth_snapshots",
        &["captured_on"],
        "Net worth snapshot",
    ),
    (
        "net_worth_recorded_sources",
        &["captured_on"],
        "Net worth source",
    ),
    ("investment_entries", &["id"], "Investment activity"),
    (
        "investment_account_modes",
        &["account_id"],
        "Account valuation mode",
    ),
    (
        "investment_manual_prices",
        &["symbol", "session_date"],
        "Recorded price",
    ),
    ("investment_watchlist", &["symbol"], "Watchlist"),
    ("investment_exposure", &["symbol"], "Investment exposure"),
    ("investment_preferences", &["id"], "Investment settings"),
    ("retirement_plans", &["account_id"], "Retirement plan"),
    ("planning_records", &["id"], "Planning record"),
    ("planning_preferences", &["id"], "Notification preferences"),
    ("planning_seen", &["id"], "Dismissed notification"),
];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
enum Cell {
    Null,
    Integer(i64),
    Text(String),
}

impl ToSql for Cell {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        use rusqlite::types::ToSqlOutput::Borrowed;
        Ok(Borrowed(match self {
            Self::Null => ValueRef::Null,
            Self::Integer(value) => ValueRef::Integer(*value),
            Self::Text(value) => ValueRef::Text(value.as_bytes()),
        }))
    }
}

type Key = Vec<Cell>;
type Row = (i64, Vec<Cell>);

pub(super) struct Snapshot {
    tables: Vec<Table>,
}

struct Table {
    columns: Vec<String>,
    rows: BTreeMap<Key, Row>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Change {
    table: String,
    key: Key,
    before: Option<Row>,
    after: Option<Row>,
}

impl Snapshot {
    pub(super) fn load(db: &Connection) -> Result<Self, String> {
        Ok(Self {
            tables: TABLES
                .iter()
                .map(|(table, keys, _)| Table::load(db, table, keys))
                .collect::<Result<_, _>>()?,
        })
    }

    pub(super) fn fingerprint(&self) -> Result<String, String> {
        let mut hasher = Sha256::new();
        for table in &self.tables {
            // Table order and row order are fixed, and each update is a complete JSON array.
            for row in table.rows.values() {
                hasher.update(serde_json::to_vec(row).map_err(|_| error())?);
            }
            hasher.update(b"\n");
        }
        Ok(format!("{:x}", hasher.finalize()))
    }

    pub(super) fn changes(&self, next: &Self) -> Vec<Change> {
        let mut changes = Vec::new();
        for ((name, _, _), (before, after)) in
            TABLES.iter().zip(self.tables.iter().zip(&next.tables))
        {
            for (key, row) in &before.rows {
                let changed = after.rows.get(key);
                if changed != Some(row) {
                    changes.push(Change {
                        table: (*name).into(),
                        key: key.clone(),
                        before: Some(row.clone()),
                        after: changed.cloned(),
                    });
                }
            }
            for (key, row) in &after.rows {
                if !before.rows.contains_key(key) {
                    changes.push(Change {
                        table: (*name).into(),
                        key: key.clone(),
                        before: None,
                        after: Some(row.clone()),
                    });
                }
            }
        }
        changes
    }

    pub(super) fn preview(&self, changes: &[Change], undo: bool) -> Result<Vec<Value>, String> {
        changes.iter().map(|change| {
            let (index, (_, _, label)) = table(&change.table)?;
            let columns = &self.tables[index].columns;
            let (before, after) = change.direction(undo);
            let fields = |row: &Row| -> BTreeMap<&str, Value> {
                columns.iter().zip(&row.1).map(|(column, cell)| {
                    let value = match cell {
                        Cell::Null => Value::Null,
                        Cell::Integer(value) => json!(value.to_string()),
                        Cell::Text(value) if matches!(column.as_str(), "details" | "layout") =>
                            serde_json::from_str(value).unwrap_or_else(|_| json!(value)),
                        Cell::Text(value) => json!(value),
                    };
                    (column.as_str(), value)
                }).collect()
            };
            Ok(json!({ "label": label, "before": before.map(fields), "after": after.map(fields) }))
        }).collect()
    }

    pub(super) fn apply(
        &self,
        db: &Connection,
        changes: &[Change],
        undo: bool,
    ) -> Result<(), String> {
        // Use only known tables and SQLite column metadata. All data goes through parameters.
        db.pragma_update(None, "defer_foreign_keys", 1)
            .map_err(storage)?;
        for change in changes.iter().rev() {
            let (index, _) = table(&change.table)?;
            let (before, after) = change.direction(undo);
            if self.tables[index].rows.get(&change.key) != before {
                return Err("A reviewed record changed. Open a fresh proposal.".into());
            }
            if let (Some((rowid, _)), None) = (before, after) {
                db.execute(
                    &format!("DELETE FROM {} WHERE rowid=?1", change.table),
                    [rowid],
                )
                .map_err(storage)?;
            }
        }
        for change in changes {
            let (index, _) = table(&change.table)?;
            let columns = &self.tables[index].columns;
            let (before, after) = change.direction(undo);
            let Some((rowid, values)) = after else {
                continue;
            };
            if values.len() != columns.len() {
                return Err(error());
            }
            if let Some((old_rowid, _)) = before {
                let assignments = columns
                    .iter()
                    .map(|column| format!("{column}=?"))
                    .collect::<Vec<_>>()
                    .join(",");
                db.execute(
                    &format!(
                        "UPDATE {} SET rowid=?,{assignments} WHERE rowid=?",
                        change.table
                    ),
                    params_from_iter(
                        std::iter::once(rowid as &dyn ToSql)
                            .chain(values.iter().map(|cell| cell as &dyn ToSql))
                            .chain(std::iter::once(old_rowid as &dyn ToSql)),
                    ),
                )
                .map_err(storage)?;
            } else {
                let placeholders = vec!["?"; values.len() + 1].join(",");
                db.execute(
                    &format!(
                        "INSERT INTO {}(rowid,{}) VALUES ({placeholders})",
                        change.table,
                        columns.join(",")
                    ),
                    params_from_iter(
                        std::iter::once(rowid as &dyn ToSql)
                            .chain(values.iter().map(|cell| cell as &dyn ToSql)),
                    ),
                )
                .map_err(storage)?;
            }
        }
        Ok(())
    }
}

impl Change {
    fn direction(&self, undo: bool) -> (Option<&Row>, Option<&Row>) {
        if undo {
            (self.after.as_ref(), self.before.as_ref())
        } else {
            (self.before.as_ref(), self.after.as_ref())
        }
    }
}

type TableSpec = (&'static str, &'static [&'static str], &'static str);

fn table(name: &str) -> Result<(usize, &TableSpec), String> {
    TABLES
        .iter()
        .enumerate()
        .find(|(_, (table, _, _))| *table == name)
        .ok_or_else(error)
}

impl Table {
    fn load(db: &Connection, name: &str, keys: &[&str]) -> Result<Self, String> {
        let mut query = db
            .prepare(&format!("SELECT rowid, * FROM {name}"))
            .map_err(storage)?;
        let columns: Vec<String> = query
            .column_names()
            .into_iter()
            .skip(1)
            .map(str::to_owned)
            .collect();
        let indexes: Vec<_> = keys
            .iter()
            .map(|key| {
                columns
                    .iter()
                    .position(|column| column == key)
                    .ok_or_else(error)
            })
            .collect::<Result<_, _>>()?;
        let mut results = query.query(params![]).map_err(storage)?;
        let mut rows = BTreeMap::new();
        while let Some(row) = results.next().map_err(storage)? {
            let values = (1..=columns.len())
                .map(|index| match row.get_ref(index).map_err(storage)? {
                    ValueRef::Null => Ok(Cell::Null),
                    ValueRef::Integer(value) => Ok(Cell::Integer(value)),
                    ValueRef::Text(value) => String::from_utf8(value.to_vec())
                        .map(Cell::Text)
                        .map_err(|_| error()),
                    _ => Err(error()),
                })
                .collect::<Result<Vec<_>, _>>()?;
            let key = indexes.iter().map(|&index| values[index].clone()).collect();
            rows.insert(key, (row.get(0).map_err(storage)?, values));
        }
        Ok(Self { columns, rows })
    }
}

pub(super) fn storage(_: rusqlite::Error) -> String {
    error()
}
pub(super) fn error() -> String {
    "Assistant workspace changes could not be prepared or saved.".into()
}
