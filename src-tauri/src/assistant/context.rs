use chrono::NaiveDate;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{dashboard, finance, planning, wealth, workspace};
use wealth::pricing::Prices;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Scope {
    Income,
    Expenses,
    Accounts,
    Loans,
    CashFlow,
    NetWorth,
    Portfolio,
    InvestmentActivity,
    InvestmentSettings,
    Retirement,
    Goals,
    Vacations,
    Allocations,
    Purchases,
    Scenarios,
    ScenarioForecast,
    Taxes,
    Calendar,
    Alerts,
    Notifications,
    Layout,
    Preferences,
}

impl Scope {
    pub(super) const NAMES: &'static [&'static str] = &[
        "income",
        "expenses",
        "accounts",
        "loans",
        "cashFlow",
        "netWorth",
        "portfolio",
        "investmentActivity",
        "investmentSettings",
        "retirement",
        "goals",
        "vacations",
        "allocations",
        "purchases",
        "scenarios",
        "scenarioForecast",
        "taxes",
        "calendar",
        "alerts",
        "notifications",
        "layout",
        "preferences",
    ];
}

pub(super) fn read(
    db: &Connection,
    scope: Scope,
    filter: Option<&str>,
    prices: Prices,
    today: NaiveDate,
) -> Result<Value, String> {
    use Scope::*;
    let data = match scope {
        Income | Expenses | Accounts | Loans | CashFlow => {
            let data = finance::load_at(db, today)?;
            match scope {
                Income => json!({
                    "profiles": select(json!(data.incomes), filter),
                    "activeIncome": data.active_income,
                    "currentPaycheck": filter.is_none().then_some(data.summary.paycheck).flatten(),
                }),
                Expenses => json!({
                    "expenses": select(json!(data.expenses), filter),
                    "monthlyDiscretionary": filter.is_none().then_some(data.summary.monthly_discretionary),
                }),
                Accounts => select(json!(data.accounts), filter),
                Loans => {
                    let matching = data.loans.iter().filter(|loan| {
                        filter.is_none_or(|key| {
                            loan.id == key || loan.data.name.eq_ignore_ascii_case(key)
                        })
                    });
                    let mut loans = Vec::new();
                    for record in matching {
                        let payoff = serde_json::to_value(finance::debt::project(
                            &record.data,
                            today,
                            record.data.extra,
                        )?)
                        .map_err(|_| "The loan estimate could not be formatted.")?;
                        loans.push(json!({
                            "id": record.id, "data": record.data,
                            "payoff": {
                                "requiredOnlyDate": payoff["requiredOnly"]["date"],
                                "withExtraDate": payoff["withExtra"]["date"],
                                "interestSaved": payoff["interestSaved"],
                            }
                        }));
                    }
                    json!(loans)
                }
                CashFlow => {
                    require_section(filter)?;
                    json!({
                        "monthlyTakeHome": data.summary.paycheck.map(|paycheck| paycheck.monthly_take_home),
                        "monthlyExpenses": data.summary.monthly_expenses,
                        "monthlyDebtPayments": data.summary.monthly_debt_payments,
                        "monthlyDiscretionary": data.summary.monthly_discretionary,
                        "monthlyCashFlow": data.summary.cash_flow,
                    })
                }
                _ => unreachable!(),
            }
        }
        NetWorth => {
            require_section(filter)?;
            let (_, balances) = wealth::overview(db, prices, today)?;
            let summary = finance::summary(db, today, &balances)?;
            let balance = summary.balance.map(|balance| json!({
                "date": balance.date, "assetsMinor": balance.assets_minor, "liabilitiesMinor": balance.liabilities_minor,
                "estimated": balance.estimated, "excludedAccounts": balance.excluded_accounts,
            }));
            json!({"recordedBalance": balance, "snapshots": dashboard::snapshots(db)?})
        }
        Portfolio | InvestmentActivity | InvestmentSettings | Retirement => {
            let data = wealth::load_at(db, prices, today)?;
            match scope {
                Portfolio => json!({
                    "summary": filter.is_none().then_some(data.market.portfolio),
                    "accounts": select(json!(data.accounts), filter),
                    "positions": select(json!(data.market.positions), filter),
                }),
                InvestmentActivity => select(json!(data.entries), filter),
                InvestmentSettings => json!({
                    "securities": select(json!(data.securities), filter),
                    "exposures": data.exposures.into_iter().filter(|(symbol, _)| filter.is_none_or(|key|
                        symbol.eq_ignore_ascii_case(key))).collect::<std::collections::BTreeMap<_, _>>(),
                    "benchmark": data.benchmark,
                }),
                Retirement => select(json!(data.retirement), filter),
                _ => unreachable!(),
            }
        }
        Goals | Vacations | Allocations | Purchases | Scenarios | Taxes | Calendar | Alerts => {
            let data = planning::load_at(db, today)?;
            match scope {
                Goals => select(json!(data.goals), filter),
                Vacations => select(json!(data.trips), filter),
                Allocations if filter.is_none() => json!(data.allocation),
                Allocations => select(json!(data.allocation)["lines"].clone(), filter),
                Purchases => select(json!(data.purchases), filter),
                Scenarios => select(json!(data.scenarios), filter),
                Taxes => select(json!(data.taxes), filter),
                Calendar => select(json!(data.milestones), filter),
                Alerts => {
                    json!({ "rules": select(json!(data.alerts), filter), "desktopAlerts": data.desktop_alerts })
                }
                _ => unreachable!(),
            }
        }
        ScenarioForecast => {
            let key =
                filter.ok_or("Select a saved scenario by name or ID to preview its forecast.")?;
            let data = planning::load_at(db, today)?;
            let mut matching = data
                .scenarios
                .iter()
                .filter(|record| record.id == key || record.data.name.eq_ignore_ascii_case(key));
            let selected = matching
                .next()
                .ok_or("No saved scenario matches that name or ID.")?;
            if matching.next().is_some() {
                return Err("More than one scenario has that name. Choose its unique ID.".into());
            }
            json!({"id": selected.id, "name": selected.data.name,
                "forecast": planning::scenario_at(db, &prices, &selected.data, today)?})
        }
        Notifications => select(
            json!(planning::inbox_at(db, &prices, today)?.events),
            filter,
        ),
        Layout => select(json!(dashboard::layout(db)?), filter),
        Preferences => {
            require_section(filter)?;
            json!(workspace::status(db)?.preferences)
        }
    };
    Ok(json!({"scope": scope, "asOf": today.to_string(), "data": data}))
}

fn require_section(filter: Option<&str>) -> Result<(), String> {
    if filter.is_some() {
        return Err("This section contains totals rather than individual records. Request it without a name or ID.".into());
    }
    Ok(())
}

fn select(mut rows: Value, filter: Option<&str>) -> Value {
    if let (Some(filter), Some(rows)) = (filter, rows.as_array_mut()) {
        rows.retain(|row| {
            [
                "/id",
                "/accountId",
                "/name",
                "/symbol",
                "/data/name",
                "/data/accountId",
                "/data/symbol",
                "/data/activity/symbol",
            ]
            .iter()
            .any(|path| {
                row.pointer(path)
                    .and_then(Value::as_str)
                    .is_some_and(|value| value.eq_ignore_ascii_case(filter))
            })
        });
    }
    rows
}

pub(super) fn denied(db: &Connection) -> Result<Vec<String>, String> {
    let mut select = db
        .prepare("SELECT scope FROM assistant_denied_scopes ORDER BY scope")
        .map_err(super::storage)?;
    let rows = select
        .query_map([], |row| row.get(0))
        .map_err(super::storage)?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(super::storage)
}

pub(super) fn set_allowed(
    db: &Connection,
    scope: Scope,
    allowed: bool,
) -> Result<Vec<String>, String> {
    let value = serde_json::to_value(scope).map_err(|_| super::error())?;
    let key = value.as_str().ok_or_else(super::error)?;
    db.execute(
        if allowed {
            "DELETE FROM assistant_denied_scopes WHERE scope=?1"
        } else {
            "INSERT OR IGNORE INTO assistant_denied_scopes VALUES (?1)"
        },
        [key],
    )
    .map_err(super::storage)?;
    denied(db)
}

pub(super) fn ensure_allowed(db: &Connection, scope: Scope) -> Result<(), String> {
    let value = serde_json::to_value(scope).map_err(|_| super::error())?;
    let key = value.as_str().ok_or_else(super::error)?;
    let blocked: bool = db
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM assistant_denied_scopes WHERE scope=?1)",
            [key],
            |row| row.get(0),
        )
        .map_err(super::storage)?;
    if blocked {
        return Err("This data category is blocked in AI & models settings.".into());
    }
    Ok(())
}
