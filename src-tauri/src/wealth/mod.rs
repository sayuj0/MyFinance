pub mod analytics;
pub mod connection;
pub mod intraday;
pub mod ledger;
pub mod pricing;
pub mod retirement;
#[cfg(test)]
pub(crate) mod tests;

use crate::{
    finance::{
        self,
        amounts::{Date, Money, MAX_MINOR},
        Account, AssetCategory, Provenance, Valuation,
    },
    workspace::Workspace,
};
use analytics::{Allocation, Exposure, HistoryPoint, Holding, Marks, Portfolio};
use chrono::{Local, NaiveDate};
use ledger::{ticker, Book, Entry, EntryInput, Price};
use pricing::{Mark, PriceView, Prices};
use retirement::{Plan, Projection};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub type DerivedValues = BTreeMap<String, Option<Valuation>>;

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Change {
    SaveEntry {
        id: Option<String>,
        data: EntryInput,
    },
    RemoveEntry {
        id: String,
    },
    SetLedgerValuation {
        account_id: String,
        enabled: bool,
    },
    SavePrice {
        symbol: String,
        date: Date,
        price: Price,
    },
    RemovePrice {
        symbol: String,
        date: Date,
    },
    Track {
        symbol: String,
        enabled: bool,
    },
    SetBenchmark {
        symbol: String,
    },
    SaveExposure {
        symbol: String,
        data: Exposure,
    },
    RemoveExposure {
        symbol: String,
    },
    SavePlan {
        account_id: String,
        plan: Plan,
    },
    RemovePlan {
        account_id: String,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Security {
    pub symbol: String,
    pub tracked: bool,
    pub quote: Option<PriceView>,
    pub manual: Vec<PriceView>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvestmentAccount {
    pub id: String,
    pub name: String,
    pub category: AssetCategory,
    pub ledger_enabled: bool,
    pub ledger_value: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetirementAccount {
    pub id: String,
    pub name: String,
    pub ledger_enabled: bool,
    pub value: Option<String>,
    pub date: Option<String>,
    pub provenance: Option<Provenance>,
    pub employee_contributions: String,
    pub employer_contributions: String,
    pub manual_history: Vec<Valuation>,
    pub plan: Option<Plan>,
    pub projection: Option<Projection>,
    pub projection_status: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketSummary {
    pub portfolio: Portfolio,
    pub positions: Vec<Holding>,
    pub watch: Vec<Security>,
    pub history: Vec<HistoryPoint>,
    pub retirement_projection: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvestmentData {
    pub market: MarketSummary,
    pub accounts: Vec<InvestmentAccount>,
    pub entries: Vec<Entry>,
    pub securities: Vec<Security>,
    pub benchmark: String,
    pub sectors: Vec<Allocation>,
    pub asset_classes: Vec<Allocation>,
    pub exposures: BTreeMap<String, Exposure>,
    pub retirement: Vec<RetirementAccount>,
    pub active_salary: Option<String>,
}

struct Data {
    entries: Vec<Entry>,
    prices: Prices,
    managed: BTreeSet<String>,
    book: Book,
}

impl Data {
    fn read(db: &Connection, mut prices: Prices) -> Result<Self, String> {
        let entries = read_entries(db)?;
        let mut book = Book::default();
        for entry in &entries {
            book.apply(entry)?;
        }
        let managed = strings(db, "SELECT account_id FROM investment_account_modes")?;
        let mut query = db
            .prepare("SELECT symbol, session_date, dollar_micros FROM investment_manual_prices")
            .map_err(storage)?;
        let rows = query
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .map_err(storage)?;
        for row in rows {
            let (symbol, day, price) = row.map_err(storage)?;
            let date = day.parse().map_err(|_| error())?;
            prices.entry((symbol, false)).or_default().insert(
                date,
                Mark {
                    date,
                    price: Price(price),
                    retrieved_at: None,
                },
            );
        }
        Ok(Self {
            entries,
            prices,
            managed,
            book,
        })
    }

    fn balances(&self, marks: &Marks, day: NaiveDate) -> DerivedValues {
        let totals = analytics::accounts(&self.book, marks, day);
        self.managed
            .iter()
            .map(|id| {
                let value =
                    totals
                        .get(id)
                        .and_then(|value| *value)
                        .and_then(|(amount, day, estimate)| {
                            (0..=i128::from(MAX_MINOR))
                                .contains(&amount)
                                .then_some(Valuation {
                                    date: Date(day),
                                    amount: Money(amount as i64),
                                    provenance: if estimate {
                                        Provenance::Estimated
                                    } else {
                                        Provenance::Market
                                    },
                                })
                        });
                (id.clone(), value)
            })
            .collect()
    }
}

pub fn load(workspace: &Workspace, prices: Prices) -> Result<InvestmentData, String> {
    let db = workspace.connection.lock().map_err(|_| error())?;
    load_at(&db, prices, Local::now().date_naive())
}

fn read_watchlist(db: &Connection) -> Result<BTreeSet<String>, String> {
    strings(db, "SELECT symbol FROM investment_watchlist")
}

pub fn watched_symbols(workspace: &Workspace) -> Result<BTreeSet<String>, String> {
    let db = workspace.connection.lock().map_err(|_| error())?;
    read_watchlist(&db)
}

pub fn refresh_targets(workspace: &Workspace) -> Result<BTreeSet<(String, bool)>, String> {
    let db = workspace.connection.lock().map_err(|_| error())?;
    let mut book = Book::default();
    for entry in read_entries(&db)? {
        book.apply(&entry)?;
    }
    let mut symbols = read_watchlist(&db)?;
    symbols.extend(strings(
        &db,
        "SELECT DISTINCT json_extract(details, '$.symbol') FROM planning_records WHERE kind = 'marketAlert'",
    )?);
    symbols.extend(book.accounts.into_values().flat_map(|account| {
        account
            .positions
            .into_iter()
            .filter(|(_, position)| position.shares > 0)
            .map(|(symbol, _)| symbol)
    }));
    let mut targets: BTreeSet<_> = symbols.into_iter().map(|symbol| (symbol, false)).collect();
    targets.insert((benchmark(&db)?, true));
    Ok(targets)
}

pub fn overview(
    db: &Connection,
    prices: Prices,
    day: NaiveDate,
) -> Result<(MarketSummary, DerivedValues), String> {
    let data = Data::read(db, prices)?;
    let marks = Marks::new(&data.prices, &data.entries);
    let balances = data.balances(&marks, day);
    let benchmark = benchmark(db)?;
    let (portfolio, positions) = analytics::portfolio(&data.book, &marks, day);
    let (_, watch) = securities(db, &data, &marks, day)?;
    let history = analytics::history(&data.entries, &marks, &benchmark, day, None)?;
    let accounts = finance::accounts(db, day)?;
    let retirement = retirement(
        db,
        accounts.iter(),
        &data,
        &balances,
        finance::active_salary(db)?,
    )?;
    let retirement_projection = retirement_total(&retirement);
    Ok((
        MarketSummary {
            portfolio,
            positions,
            watch,
            history,
            retirement_projection,
        },
        balances,
    ))
}

pub(crate) fn load_at(
    db: &Connection,
    prices: Prices,
    day: NaiveDate,
) -> Result<InvestmentData, String> {
    let data = Data::read(db, prices)?;
    let marks = Marks::new(&data.prices, &data.entries);
    let balances = data.balances(&marks, day);
    let benchmark = benchmark(db)?;
    let (portfolio, positions) = analytics::portfolio(&data.book, &marks, day);
    let (securities, watch) = securities(db, &data, &marks, day)?;
    let history = analytics::history(&data.entries, &marks, &benchmark, day, None)?;
    let profiles: BTreeMap<String, Exposure> =
        json_map(db, "SELECT symbol, details FROM investment_exposure")?;
    let sectors = analytics::exposure(&positions, &profiles, &portfolio.cash, true);
    let asset_classes = analytics::exposure(&positions, &profiles, &portfolio.cash, false);
    let assets = finance::accounts(db, day)?;
    let active_salary = finance::active_salary(db)?;
    let retirement = retirement(db, assets.iter(), &data, &balances, active_salary)?;
    let retirement_projection = retirement_total(&retirement);
    let ledger_values = analytics::accounts(&data.book, &marks, day);
    let accounts = assets
        .into_iter()
        .filter(eligible)
        .map(|account| InvestmentAccount {
            ledger_enabled: data.managed.contains(&account.id),
            ledger_value: ledger_values
                .get(&account.id)
                .and_then(|value| *value)
                .map(|(value, _, _)| value.to_string()),
            id: account.id,
            name: account.name,
            category: account.category,
        })
        .collect();
    let market = MarketSummary {
        portfolio,
        positions,
        watch,
        history,
        retirement_projection,
    };
    Ok(InvestmentData {
        market,
        accounts,
        entries: data.entries,
        securities,
        benchmark,
        sectors,
        asset_classes,
        exposures: profiles,
        retirement,
        active_salary: active_salary.map(|money| money.to_string()),
    })
}

fn retirement<'a>(
    db: &Connection,
    accounts: impl Iterator<Item = &'a Account>,
    data: &Data,
    balances: &DerivedValues,
    salary: Option<i128>,
) -> Result<Vec<RetirementAccount>, String> {
    let mut plans: BTreeMap<String, Plan> =
        json_map(db, "SELECT account_id, details FROM retirement_plans")?;
    let mut result = Vec::new();
    for account in accounts
        .filter(|account| eligible(account) && account.category == AssetCategory::Retirement)
    {
        let valuation = current(account, balances);
        let value = valuation.map(|value| i128::from(value.amount.0));
        let plan = plans.remove(&account.id);
        let (projection, projection_status) = match plan
            .as_ref()
            .map(|plan| plan.project(value, salary))
        {
            Some(Ok(Some(projection))) => (Some(projection), None),
            Some(Ok(None)) => (
                None,
                Some(
                    "Record a starting balance and salary, or enter starting values in the plan."
                        .into(),
                ),
            ),
            Some(Err(error)) => (None, Some(error)),
            None => (None, None),
        };
        let employee = data
            .book
            .accounts
            .get(&account.id)
            .map_or(0, |entry| entry.employee);
        let employer = data
            .book
            .accounts
            .get(&account.id)
            .map_or(0, |entry| entry.employer);
        let managed = balances.contains_key(&account.id);
        let manual_history = if managed {
            Vec::new()
        } else {
            account
                .valuations
                .iter()
                .filter(|v| v.provenance != Provenance::Projected)
                .cloned()
                .collect()
        };
        result.push(RetirementAccount {
            id: account.id.clone(),
            name: account.name.clone(),
            ledger_enabled: managed,
            value: value.map(|amount| amount.to_string()),
            date: valuation.map(|val| val.date.0.to_string()),
            provenance: valuation.map(|val| val.provenance),
            employee_contributions: employee.to_string(),
            employer_contributions: employer.to_string(),
            manual_history,
            plan,
            projection,
            projection_status,
        });
    }
    Ok(result)
}

fn retirement_total(accounts: &[RetirementAccount]) -> Option<String> {
    let planned: Vec<_> = accounts
        .iter()
        .filter(|account| account.plan.is_some())
        .collect();
    let first = planned.first()?.plan.as_ref()?.retirement_age;
    let same_horizon = planned.iter().all(|account| {
        account.plan.as_ref().is_some_and(|plan| {
            plan.retirement_age == first
                && Some(plan.current_age) == planned[0].plan.as_ref().map(|first| first.current_age)
        })
    });
    if !same_horizon {
        return None;
    }
    planned
        .into_iter()
        .try_fold(0i128, |sum, account| {
            Some(
                sum + account
                    .projection
                    .as_ref()?
                    .moderate
                    .last()?
                    .balance
                    .parse::<i128>()
                    .ok()?,
            )
        })
        .map(|sum| sum.to_string())
}

fn current<'a>(account: &'a Account, balances: &'a DerivedValues) -> Option<&'a Valuation> {
    match balances.get(&account.id) {
        Some(value) => value.as_ref(),
        None => account
            .current_index
            .map(|index| &account.valuations[index]),
    }
}

fn securities(
    db: &Connection,
    data: &Data,
    marks: &Marks,
    day: NaiveDate,
) -> Result<(Vec<Security>, Vec<Security>), String> {
    let watched = read_watchlist(db)?;
    let mut symbols = watched.clone();
    symbols.extend(
        data.entries
            .iter()
            .filter_map(|entry| entry.data.activity.symbol().map(str::to_owned)),
    );
    symbols.extend(
        data.prices
            .keys()
            .filter(|(_, adjusted)| !adjusted)
            .map(|(symbol, _)| symbol.clone()),
    );
    let security = |symbol: &String, include_manual: bool| Security {
        symbol: symbol.clone(),
        tracked: watched.contains(symbol),
        quote: marks.latest(symbol, day).map(|mark| mark.view(day)),
        manual: if include_manual {
            data.prices
                .get(&(symbol.clone(), false))
                .into_iter()
                .flat_map(|series| series.values().rev())
                .filter(|mark| mark.retrieved_at.is_none())
                .map(|mark| mark.view(day))
                .collect()
        } else {
            Vec::new()
        },
    };
    Ok((
        symbols
            .iter()
            .map(|symbol| security(symbol, true))
            .collect(),
        watched
            .iter()
            .map(|symbol| security(symbol, false))
            .collect(),
    ))
}

pub fn history_for_account(
    workspace: &Workspace,
    prices: Prices,
    id: &str,
) -> Result<Vec<HistoryPoint>, String> {
    let db = workspace.connection.lock().map_err(|_| error())?;
    let day = Local::now().date_naive();
    let data = Data::read(&db, prices)?;
    analytics::history(
        &data.entries,
        &Marks::new(&data.prices, &data.entries),
        &benchmark(&db)?,
        day,
        Some(id),
    )
}

pub fn preview_plan(
    workspace: &Workspace,
    prices: Prices,
    id: &str,
    plan: &Plan,
) -> Result<Option<Projection>, String> {
    let db = workspace.connection.lock().map_err(|_| error())?;
    let day = Local::now().date_naive();
    let accounts = finance::accounts(&db, day)?;
    let account = accounts
        .iter()
        .find(|account| {
            account.id == id && eligible(account) && account.category == AssetCategory::Retirement
        })
        .ok_or("Choose a USD retirement account first.")?;
    let data = Data::read(&db, prices)?;
    let balances = data.balances(&Marks::new(&data.prices, &data.entries), day);
    plan.project(
        current(account, &balances).map(|value| i128::from(value.amount.0)),
        finance::active_salary(&db)?,
    )
}

pub(crate) fn planning_balances(
    db: &Connection,
    prices: Prices,
    today: NaiveDate,
) -> Result<DerivedValues, String> {
    let data = Data::read(db, prices)?;
    Ok(data.balances(&Marks::new(&data.prices, &data.entries), today))
}

pub(crate) fn scenario_retirement(
    db: &Connection,
    today: NaiveDate,
    balances: &DerivedValues,
    id: &str,
    salary: Option<i128>,
    employee_delta: i128,
) -> Result<Option<(String, String)>, String> {
    let accounts = finance::accounts(db, today)?;
    let account = accounts
        .iter()
        .find(|account| {
            account.id == id && eligible(account) && account.category == AssetCategory::Retirement
        })
        .ok_or("The selected retirement account no longer exists. Update the scenario choices.")?;
    let raw: Option<String> = db
        .query_row(
            "SELECT details FROM retirement_plans WHERE account_id=?1",
            [id],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    let Some(raw) = raw else {
        return Ok(None);
    };
    let mut plan: Plan = decode(&raw)?;
    if salary.is_some() {
        plan.salary = None;
    }
    let balance = current(account, balances).map(|value| i128::from(value.amount.0));
    let salary = salary.or(finance::active_salary(db)?);
    let result = plan.project_with_change(balance, salary, employee_delta)?;
    Ok(result.and_then(|forecast| {
        forecast
            .moderate
            .last()
            .map(|year| (account.name.clone(), year.balance.clone()))
    }))
}

pub fn change(
    workspace: &Workspace,
    prices: Prices,
    change: Change,
) -> Result<InvestmentData, String> {
    let today = Local::now().date_naive();
    let mut db = workspace.connection.lock().map_err(|_| error())?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage)?;
    apply(&tx, change, today)?;
    let result = load_at(&tx, prices, today)?;
    tx.commit().map_err(storage)?;
    Ok(result)
}

pub(crate) fn apply(db: &Connection, change: Change, today: NaiveDate) -> Result<(), String> {
    match change {
        Change::SaveEntry { id, mut data } => {
            if data.date.0 > today {
                return Err("Recorded investment activity cannot be dated in the future.".into());
            }
            data.activity.normalize()?;
            if !data.activity.is_split() {
                ensure_account(db, data.account_id.as_deref().unwrap_or(""), false)?;
            }
            let details = encode(&data.activity)?;
            if let Some(id) = id {
                affected(db.execute("UPDATE investment_entries SET account_id=?2, occurred_on=?3, details=?4 WHERE id=?1",
                    params![id, data.account_id, data.date.0.to_string(), details]))?;
            } else {
                db.execute("INSERT INTO investment_entries(id, account_id, occurred_on, details) VALUES (?1,?2,?3,?4)",
                    params![Uuid::new_v4().to_string(), data.account_id, data.date.0.to_string(), details]).map_err(storage)?;
            }
        }
        Change::RemoveEntry { id } => {
            affected(db.execute("DELETE FROM investment_entries WHERE id=?1", [id]))?
        }
        Change::SetLedgerValuation {
            account_id,
            enabled,
        } => {
            ensure_account(db, &account_id, false)?;
            if enabled {
                db.execute(
                    "INSERT OR IGNORE INTO investment_account_modes VALUES (?1)",
                    [account_id],
                )
                .map_err(storage)?;
            } else {
                db.execute(
                    "DELETE FROM investment_account_modes WHERE account_id=?1",
                    [account_id],
                )
                .map_err(storage)?;
            }
        }
        Change::SavePrice {
            symbol,
            date,
            price,
        } => {
            if date.0 > today {
                return Err("Use a date on or before today for a recorded price.".into());
            }
            db.execute("INSERT INTO investment_manual_prices VALUES (?1,?2,?3) ON CONFLICT(symbol,session_date) DO UPDATE SET dollar_micros=excluded.dollar_micros",
                params![ticker(&symbol)?, date.0.to_string(), price.0]).map_err(storage)?;
        }
        Change::RemovePrice { symbol, date } => affected(db.execute(
            "DELETE FROM investment_manual_prices WHERE symbol=?1 AND session_date=?2",
            params![ticker(&symbol)?, date.0.to_string()],
        ))?,
        Change::Track { symbol, enabled } => {
            let symbol = ticker(&symbol)?;
            if enabled {
                db.execute(
                    "INSERT OR IGNORE INTO investment_watchlist VALUES (?1)",
                    [symbol],
                )
                .map_err(storage)?;
            } else {
                db.execute("DELETE FROM investment_watchlist WHERE symbol=?1", [symbol])
                    .map_err(storage)?;
            }
        }
        Change::SetBenchmark { symbol } => {
            db.execute(
                "UPDATE investment_preferences SET benchmark=?1 WHERE id=1",
                [ticker(&symbol)?],
            )
            .map_err(storage)?;
        }
        Change::SaveExposure { symbol, data } => {
            data.validate()?;
            db.execute("INSERT INTO investment_exposure VALUES (?1,?2) ON CONFLICT(symbol) DO UPDATE SET details=excluded.details",
                params![ticker(&symbol)?, encode(&data)?]).map_err(storage)?;
        }
        Change::RemoveExposure { symbol } => affected(db.execute(
            "DELETE FROM investment_exposure WHERE symbol=?1",
            [ticker(&symbol)?],
        ))?,
        Change::SavePlan { account_id, plan } => {
            ensure_account(db, &account_id, true)?;
            plan.validate()?;
            db.execute("INSERT INTO retirement_plans VALUES (?1,?2) ON CONFLICT(account_id) DO UPDATE SET details=excluded.details",
                params![account_id, encode(&plan)?]).map_err(storage)?;
        }
        Change::RemovePlan { account_id } => affected(db.execute(
            "DELETE FROM retirement_plans WHERE account_id=?1",
            [account_id],
        ))?,
    }
    Ok(())
}

fn ensure_account(db: &Connection, id: &str, pension: bool) -> Result<(), String> {
    let valid = db.query_row("SELECT 1 FROM accounts WHERE id=?1 AND currency='USD' AND (category='retirement' OR (?2=0 AND category='brokerage'))",
        params![id, pension], |_| Ok(())).optional().map_err(storage)?;
    if valid.is_some() {
        Ok(())
    } else if pension {
        Err("Choose a USD retirement account first.".into())
    } else {
        Err("Choose a USD brokerage or retirement account first.".into())
    }
}

fn eligible(account: &Account) -> bool {
    account.currency == "USD"
        && matches!(
            account.category,
            AssetCategory::Brokerage | AssetCategory::Retirement
        )
}

fn read_entries(db: &Connection) -> Result<Vec<Entry>, String> {
    let mut query = db.prepare("SELECT id, account_id, occurred_on, details FROM investment_entries ORDER BY occurred_on, sequence").map_err(storage)?;
    let rows = query
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(storage)?;
    let mut entries = Vec::new();
    let mut splits = BTreeSet::new();
    for row in rows {
        let (id, account_id, day, details) = row.map_err(storage)?;
        let date = Date(day.parse().map_err(|_| error())?);
        let activity: ledger::Activity = decode(&details)?;
        if activity.is_split()
            && !splits.insert((date, activity.symbol().unwrap_or_default().to_owned()))
        {
            return Err(
                "A split for that symbol and date already exists. Edit the existing split.".into(),
            );
        }
        entries.push(Entry {
            id,
            data: EntryInput {
                date,
                account_id,
                activity,
            },
        });
    }
    entries.sort_by_key(|entry| (entry.data.date, !entry.data.activity.is_split()));
    Ok(entries)
}

fn benchmark(db: &Connection) -> Result<String, String> {
    db.query_row(
        "SELECT benchmark FROM investment_preferences WHERE id=1",
        [],
        |row| row.get(0),
    )
    .map_err(storage)
}
fn strings(db: &Connection, sql: &str) -> Result<BTreeSet<String>, String> {
    let mut query = db.prepare(sql).map_err(storage)?;
    let rows = query.query_map([], |row| row.get(0)).map_err(storage)?;
    rows.collect::<rusqlite::Result<_>>().map_err(storage)
}
fn json_map<T: DeserializeOwned>(
    db: &Connection,
    sql: &str,
) -> Result<BTreeMap<String, T>, String> {
    let mut query = db.prepare(sql).map_err(storage)?;
    let rows = query
        .query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))
        .map_err(storage)?;
    rows.map(|row| {
        let (id, content) = row.map_err(storage)?;
        Ok((id, decode(&content)?))
    })
    .collect()
}
fn affected(result: rusqlite::Result<usize>) -> Result<(), String> {
    if result.map_err(storage)? == 1 {
        Ok(())
    } else {
        Err("The investment record no longer exists.".into())
    }
}
fn encode(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|_| error())
}
fn decode<T: DeserializeOwned>(raw: &str) -> Result<T, String> {
    serde_json::from_str(raw).map_err(|_| error())
}
fn storage(_: rusqlite::Error) -> String {
    error()
}
fn error() -> String {
    "The local investment workspace could not complete the operation.".into()
}
