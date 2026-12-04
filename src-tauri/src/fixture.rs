use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::path::Path;

const MIN_SALARY_CENTS: i64 = 1;
const MAX_SALARY_CENTS: i64 = 100_000_000;
const FIXTURE_ASSETS_CENTS: i64 = 4_200_000;
const FIXTURE_DEBT_CENTS: i64 = 750_000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub salary_cents: i64,
    pub take_home_cents: i64,
    pub net_worth_cents: i64,
    pub revision: i64,
    pub changes: i64,
    pub can_undo: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub id: i64,
    pub previous_salary_cents: i64,
    pub proposed_salary_cents: i64,
    pub previous_take_home_cents: i64,
    pub proposed_take_home_cents: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SalaryArguments {
    pub annual_salary_cents: i64,
}

pub fn open(path: &Path) -> Result<Connection, String> {
    let db = Connection::open(path).map_err(storage_error)?;
    initialize(&db)?;
    Ok(db)
}

fn initialize(db: &Connection) -> Result<(), String> {
    db.busy_timeout(std::time::Duration::from_secs(2))
        .map_err(storage_error)?;
    db.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS fixture (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            salary INTEGER NOT NULL CHECK (salary BETWEEN 1 AND 100000000),
            revision INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS proposals (
            id INTEGER PRIMARY KEY,
            expected_revision INTEGER NOT NULL,
            old_salary INTEGER NOT NULL,
            new_salary INTEGER NOT NULL CHECK (new_salary BETWEEN 1 AND 100000000),
            applied_revision INTEGER,
            undone INTEGER NOT NULL DEFAULT 0 CHECK (undone IN (0, 1))
         );
         CREATE TABLE IF NOT EXISTS audit (
            id INTEGER PRIMARY KEY,
            proposal_id INTEGER NOT NULL REFERENCES proposals(id),
            action TEXT NOT NULL CHECK (action IN ('approved', 'undone')),
            old_salary INTEGER NOT NULL,
            new_salary INTEGER NOT NULL,
            timestamp TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(proposal_id, action)
         );
         INSERT OR IGNORE INTO fixture VALUES (1, 9600000, 0);",
    )
    .map_err(storage_error)
}

pub fn summary(db: &Connection) -> Result<Summary, String> {
    db.query_row(
        "SELECT salary, revision, (SELECT COUNT(*) FROM audit),
                EXISTS (SELECT 1 FROM proposals
                        WHERE applied_revision = fixture.revision AND undone = 0)
         FROM fixture WHERE id = 1",
        [],
        |row| {
            let salary = row.get(0)?;
            Ok(Summary {
                salary_cents: salary,
                take_home_cents: take_home(salary),
                net_worth_cents: FIXTURE_ASSETS_CENTS - FIXTURE_DEBT_CENTS,
                revision: row.get(1)?,
                changes: row.get(2)?,
                can_undo: row.get(3)?,
            })
        },
    )
    .map_err(storage_error)
}

pub fn propose(db: &mut Connection, args: SalaryArguments) -> Result<Proposal, String> {
    let salary = args.annual_salary_cents;
    if !(MIN_SALARY_CENTS..=MAX_SALARY_CENTS).contains(&salary) {
        return Err("Enter a salary between $0.01 and $1,000,000.".into());
    }
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage_error)?;
    let current = summary(&tx)?;
    if salary == current.salary_cents {
        return Err("The synthetic fixture already has that salary.".into());
    }
    tx.execute(
        "INSERT INTO proposals (expected_revision, old_salary, new_salary) VALUES (?1, ?2, ?3)",
        params![current.revision, current.salary_cents, salary],
    )
    .map_err(storage_error)?;
    let id = tx.last_insert_rowid();
    tx.commit().map_err(storage_error)?;
    Ok(Proposal {
        id,
        previous_salary_cents: current.salary_cents,
        proposed_salary_cents: salary,
        previous_take_home_cents: current.take_home_cents,
        proposed_take_home_cents: take_home(salary),
    })
}

pub fn approve(db: &mut Connection, id: i64) -> Result<Summary, String> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage_error)?;
    let proposal = tx.query_row(
        "SELECT expected_revision, old_salary, new_salary FROM proposals
         WHERE id = ?1 AND applied_revision IS NULL",
        [id],
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        },
    );
    let (revision, old_salary, new_salary) =
        proposal.map_err(|_| "This proposal has expired or was already used.")?;
    let changed = tx
        .execute(
            "UPDATE fixture SET salary = ?1, revision = revision + 1
         WHERE id = 1 AND revision = ?2 AND salary = ?3",
            params![new_salary, revision, old_salary],
        )
        .map_err(storage_error)?;
    if changed != 1 {
        return Err("The fixture changed. Create a new proposal.".into());
    }
    tx.execute(
        "UPDATE proposals SET applied_revision = ?1 WHERE id = ?2",
        params![revision + 1, id],
    )
    .map_err(storage_error)?;
    tx.execute(
        "INSERT INTO audit (proposal_id, action, old_salary, new_salary)
         VALUES (?1, 'approved', ?2, ?3)",
        params![id, old_salary, new_salary],
    )
    .map_err(storage_error)?;
    let updated = summary(&tx)?;
    tx.commit().map_err(storage_error)?;
    Ok(updated)
}

pub fn undo(db: &mut Connection) -> Result<Summary, String> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage_error)?;
    let current = summary(&tx)?;
    let (id, previous) = tx
        .query_row(
            "SELECT id, old_salary FROM proposals
         WHERE applied_revision = ?1 AND new_salary = ?2 AND undone = 0",
            params![current.revision, current.salary_cents],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .map_err(|_| "There is no current approval to undo.")?;
    tx.execute(
        "UPDATE fixture SET salary = ?1, revision = revision + 1 WHERE id = 1",
        [previous],
    )
    .map_err(storage_error)?;
    tx.execute("UPDATE proposals SET undone = 1 WHERE id = ?1", [id])
        .map_err(storage_error)?;
    tx.execute(
        "INSERT INTO audit (proposal_id, action, old_salary, new_salary)
         VALUES (?1, 'undone', ?2, ?3)",
        params![id, current.salary_cents, previous],
    )
    .map_err(storage_error)?;
    let restored = summary(&tx)?;
    tx.commit().map_err(storage_error)?;
    Ok(restored)
}

fn take_home(annual_cents: i64) -> i64 {
    // Phase 0 fixture only: 78% of gross paid across 26 paychecks, rounded to cents.
    (annual_cents * 78 + 1300) / 2600
}

fn storage_error(_: rusqlite::Error) -> String {
    "The synthetic database operation failed.".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        initialize(&db).unwrap();
        db
    }

    fn salary(annual_salary_cents: i64) -> SalaryArguments {
        SalaryArguments {
            annual_salary_cents,
        }
    }

    #[test]
    fn read_propose_approve_and_undo() {
        let mut db = fixture();
        let before = summary(&db).unwrap();
        assert_eq!(before.net_worth_cents, 3_450_000);
        assert_eq!(before.take_home_cents, 288_000);
        let proposal = propose(&mut db, salary(10_500_000)).unwrap();
        assert_eq!(proposal.proposed_take_home_cents, 315_000);
        assert_eq!(summary(&db).unwrap().salary_cents, before.salary_cents);
        let after = approve(&mut db, proposal.id).unwrap();
        assert_eq!((after.salary_cents, after.changes), (10_500_000, 1));
        assert!(after.can_undo);
        assert!(approve(&mut db, proposal.id).is_err());
        let restored = undo(&mut db).unwrap();
        assert_eq!((restored.salary_cents, restored.changes), (9_600_000, 2));
        assert!(!restored.can_undo);
        assert!(undo(&mut db).is_err());
    }

    #[test]
    fn rejects_invalid_and_stale_proposals() {
        let mut db = fixture();
        assert!(propose(&mut db, salary(0)).is_err());
        assert!(propose(&mut db, salary(MAX_SALARY_CENTS + 1)).is_err());
        let first = propose(&mut db, salary(10_500_000)).unwrap();
        let second = propose(&mut db, salary(10_400_000)).unwrap();
        approve(&mut db, first.id).unwrap();
        assert!(approve(&mut db, second.id).is_err());
        assert_eq!(summary(&db).unwrap().changes, 1);
    }

    #[test]
    fn failed_audit_write_rolls_back_salary_and_approval() {
        let mut db = fixture();
        let proposal = propose(&mut db, salary(10_500_000)).unwrap();
        db.execute_batch(
            "CREATE TRIGGER fail_audit BEFORE INSERT ON audit
             BEGIN SELECT RAISE(ABORT, 'synthetic write error'); END;",
        )
        .unwrap();
        assert!(approve(&mut db, proposal.id).is_err());
        assert_eq!(summary(&db).unwrap().salary_cents, 9_600_000);
        db.execute_batch("DROP TRIGGER fail_audit;").unwrap();
        assert_eq!(
            approve(&mut db, proposal.id).unwrap().salary_cents,
            10_500_000
        );
    }
}
