use chrono::{Local, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::workspace::Workspace;

const MAX_AMOUNT: i64 = 9_007_199_254_740_991;
const DEFAULTS: &[(&str, Size)] = &[
    ("net-worth", Size::Wide),
    ("balance-sheet", Size::Small),
    ("portfolio", Size::Medium),
    ("cash-flow", Size::Medium),
    ("income", Size::Small),
    ("debt", Size::Small),
    ("retirement", Size::Small),
    ("goals", Size::Small),
    ("vacations", Size::Small),
    ("commitments", Size::Small),
    ("holdings", Size::Medium),
    ("markets", Size::Medium),
    ("insights", Size::Full),
];

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Size {
    Small,
    Medium,
    Wide,
    Full,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LayoutItem {
    id: String,
    size: Size,
    hidden: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotInput {
    date: String,
    assets_minor: String,
    liabilities_minor: String,
    edit: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    date: String,
    assets_minor: String,
    liabilities_minor: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewData {
    layout: Vec<LayoutItem>,
    defaults: Vec<LayoutItem>,
    snapshots: Vec<Snapshot>,
}

pub fn load(workspace: &Workspace) -> Result<OverviewData, String> {
    let db = workspace.connection.lock().map_err(|_| storage_error())?;
    let defaults = default_layout();
    let saved: Option<String> = db
        .query_row(
            "SELECT layout FROM dashboard_layout WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| storage_error())?;
    let layout = match saved {
        Some(json) => {
            let decoded: Vec<LayoutItem> = serde_json::from_str(&json)
                .map_err(|_| "The saved dashboard layout could not be read.")?;
            validate_layout(&decoded)?;
            decoded
        }
        None => defaults.clone(),
    };
    Ok(OverviewData {
        layout,
        defaults,
        snapshots: snapshots(&db)?,
    })
}

fn default_layout() -> Vec<LayoutItem> {
    DEFAULTS
        .iter()
        .map(|(id, size)| LayoutItem {
            id: (*id).into(),
            size: *size,
            hidden: false,
        })
        .collect()
}

fn validate_layout(layout: &[LayoutItem]) -> Result<(), String> {
    let ids: HashSet<_> = layout.iter().map(|item| item.id.as_str()).collect();
    if layout.len() != DEFAULTS.len() || !DEFAULTS.iter().all(|(id, _)| ids.contains(id)) {
        return Err("The layout must contain each Overview widget exactly once.".into());
    }
    Ok(())
}

pub fn save_layout(
    workspace: &Workspace,
    layout: Vec<LayoutItem>,
) -> Result<Vec<LayoutItem>, String> {
    validate_layout(&layout)?;
    let json = serde_json::to_string(&layout).map_err(|_| storage_error())?;
    let db = workspace.connection.lock().map_err(|_| storage_error())?;
    db.execute(
        "INSERT INTO dashboard_layout VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET layout = excluded.layout",
        [json],
    ).map_err(|_| storage_error())?;
    Ok(layout)
}

fn snapshots(db: &Connection) -> Result<Vec<Snapshot>, String> {
    let mut query = db.prepare(
        "SELECT captured_on, assets_minor, liabilities_minor FROM net_worth_snapshots ORDER BY captured_on",
    ).map_err(|_| storage_error())?;
    let rows = query
        .query_map([], |row| {
            Ok(Snapshot {
                date: row.get(0)?,
                assets_minor: row.get::<_, i64>(1)?.to_string(),
                liabilities_minor: row.get::<_, i64>(2)?.to_string(),
            })
        })
        .map_err(|_| storage_error())?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|_| storage_error())
}

pub fn save_snapshot(workspace: &Workspace, input: SnapshotInput) -> Result<Vec<Snapshot>, String> {
    let date = NaiveDate::parse_from_str(&input.date, "%Y-%m-%d")
        .map_err(|_| "Enter a valid snapshot date.")?;
    if date.format("%Y-%m-%d").to_string() != input.date
        || input.date.len() != 10
        || date > Local::now().date_naive()
    {
        return Err("Enter a valid date on or before today.".into());
    }
    let assets = amount(&input.assets_minor)?;
    let liabilities = amount(&input.liabilities_minor)?;
    let db = workspace.connection.lock().map_err(|_| storage_error())?;
    let sql = if input.edit {
        "UPDATE net_worth_snapshots SET assets_minor = ?2, liabilities_minor = ?3 WHERE captured_on = ?1"
    } else {
        "INSERT INTO net_worth_snapshots VALUES (?1, ?2, ?3) ON CONFLICT(captured_on) DO NOTHING"
    };
    let changed = db
        .execute(sql, params![input.date, assets, liabilities])
        .map_err(|_| storage_error())?;
    if changed != 1 {
        return Err(if input.edit {
            "The snapshot no longer exists."
        } else {
            "There is already a snapshot for that date. Open it to edit the amounts."
        }
        .into());
    }
    snapshots(&db)
}

fn amount(input: &str) -> Result<i64, String> {
    input
        .parse::<i64>()
        .ok()
        .filter(|value| (0..=MAX_AMOUNT).contains(value))
        .ok_or_else(|| "Enter a nonnegative total within the supported USD range.".into())
}

fn storage_error() -> String {
    "The Overview data could not be saved or read.".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_survive_restart_and_reject_missing_or_duplicate_widgets() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("layout.sqlite");
        let workspace = Workspace::open(&file).unwrap();
        let mut layout = load(&workspace).unwrap().layout;
        layout.swap(0, 1);
        layout[0].hidden = true;
        layout[1].size = Size::Full;
        save_layout(&workspace, layout.clone()).unwrap();
        let mut invalid = layout.clone();
        invalid[0] = invalid[1].clone();
        assert!(save_layout(&workspace, invalid).is_err());
        drop(workspace);
        let loaded = load(&Workspace::open(&file).unwrap()).unwrap();
        assert_eq!(loaded.layout, layout);
        assert_eq!(loaded.defaults, default_layout());
    }

    #[test]
    fn overview_starts_empty_and_reads_only_dated_snapshots_in_order() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = Workspace::open(&temp.path().join("data.sqlite")).unwrap();
        assert!(load(&workspace).unwrap().snapshots.is_empty());
        let input = |date: &str, assets: &str, edit| SnapshotInput {
            date: date.into(),
            assets_minor: assets.into(),
            liabilities_minor: "4200".into(),
            edit,
        };
        save_snapshot(&workspace, input("2024-10-03", "12345", false)).unwrap();
        save_snapshot(&workspace, input("2024-01-02", "1100", false)).unwrap();
        assert!(save_snapshot(&workspace, input("2024-01-02", "9999", false)).is_err());
        assert!(save_snapshot(&workspace, input("2024-02-30", "1", false)).is_err());
        assert!(save_snapshot(&workspace, input("2024-01-02", "-1", true)).is_err());
        assert!(save_snapshot(&workspace, input("9999-01-01", "1", false)).is_err());
        let result = save_snapshot(&workspace, input("2024-01-02", "9900", true)).unwrap();
        assert_eq!(result[0].assets_minor, "9900");
        assert_eq!(result[0].date, "2024-01-02");
        assert_eq!(result[1].assets_minor, "12345");
    }
}
