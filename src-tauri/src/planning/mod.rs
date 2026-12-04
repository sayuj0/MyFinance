pub mod funding;
pub mod scenarios;
#[cfg(test)]
pub(crate) mod tests;
pub mod timeline;

use crate::{
    finance::{
        self,
        amounts::{round, Date, Money, MAX_MINOR},
    },
    wealth::pricing::Prices,
    workspace::Workspace,
};
use chrono::{Datelike, Days, Local, Months, NaiveDate};
use funding::{Allocation, Goal, Priority, Progress, Trip};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use scenarios::{Purchase, PurchaseEstimate, Scenario, ScenarioEstimate, TaxDraft, TaxEstimate};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::HashSet;
use timeline::{Event, MarketAlert, Milestone};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RecordKind {
    Goal,
    Trip,
    Allocation,
    Purchase,
    Scenario,
    Tax,
    Milestone,
    MarketAlert,
}

impl RecordKind {
    fn db(self) -> &'static str {
        match self {
            Self::Goal => "goal",
            Self::Trip => "trip",
            Self::Allocation => "allocation",
            Self::Purchase => "purchase",
            Self::Scenario => "scenario",
            Self::Tax => "tax",
            Self::Milestone => "milestone",
            Self::MarketAlert => "marketAlert",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Record<T> {
    pub id: String,
    pub data: T,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Change {
    Goal {
        id: Option<String>,
        data: Goal,
    },
    Trip {
        id: Option<String>,
        data: Trip,
    },
    Allocation {
        id: Option<String>,
        data: Allocation,
    },
    Purchase {
        id: Option<String>,
        data: Purchase,
    },
    Scenario {
        id: Option<String>,
        data: Scenario,
    },
    Tax {
        id: Option<String>,
        data: TaxDraft,
    },
    Milestone {
        id: Option<String>,
        data: Milestone,
    },
    MarketAlert {
        id: Option<String>,
        data: MarketAlert,
    },
    Remove {
        id: String,
        record: RecordKind,
    },
    SetDesktopAlerts {
        enabled: bool,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanRow<T, U> {
    pub id: String,
    pub data: T,
    pub result: U,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TripResult {
    local_total: String,
    total_usd: Option<String>,
    per_person_usd: Option<String>,
    days: i64,
    progress: Option<Progress>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    id: String,
    name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExpenseChoice {
    id: String,
    name: String,
    monthly: String,
    suggested_essential: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FundingImpact {
    id: String,
    name: String,
    kind: RecordKind,
    priority: Priority,
    planned_monthly: String,
    covered_monthly: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanningSummary {
    pub goal_count: usize,
    pub goal_saved: Option<String>,
    pub goal_target: Option<String>,
    pub trip_count: usize,
    pub trip_saved: Option<String>,
    pub trip_budget: Option<String>,
    pub unfunded_trips: usize,
    pub planned_monthly: String,
    pub cash_after_funding: Option<String>,
    pub upcoming: Vec<Event>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllocationSummary {
    take_home: Option<String>,
    bill_reserve: Option<String>,
    loan_reserve: Option<String>,
    discretionary_reserve: Option<String>,
    available: Option<String>,
    assigned: String,
    unallocated: Option<String>,
    over_budget: bool,
    state_amount_missing: bool,
    lines: Vec<PlanRow<Allocation, Option<String>>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanningData {
    pub goals: Vec<PlanRow<Goal, Progress>>,
    pub trips: Vec<PlanRow<Trip, TripResult>>,
    pub purchases: Vec<PlanRow<Purchase, PurchaseEstimate>>,
    pub scenarios: Vec<Record<Scenario>>,
    pub taxes: Vec<PlanRow<TaxDraft, TaxEstimate>>,
    pub milestones: Vec<Record<Milestone>>,
    pub alerts: Vec<Record<MarketAlert>>,
    pub accounts: Vec<Choice>,
    pub loans: Vec<Choice>,
    pub retirement: Vec<Choice>,
    emergency_expenses: Vec<ExpenseChoice>,
    pub allocation: AllocationSummary,
    pub impacts: Vec<FundingImpact>,
    pub summary: PlanningSummary,
    pub default_tax: Option<TaxDraft>,
    pub desktop_alerts: bool,
    pub has_income: bool,
}

#[derive(Default)]
pub struct PlanningRecords {
    goals: Vec<Record<Goal>>,
    trips: Vec<Record<Trip>>,
    allocations: Vec<Record<Allocation>>,
    purchases: Vec<Record<Purchase>>,
    scenarios: Vec<Record<Scenario>>,
    taxes: Vec<Record<TaxDraft>>,
    milestones: Vec<Record<Milestone>>,
    market_alerts: Vec<Record<MarketAlert>>,
}

impl PlanningRecords {
    fn read(db: &Connection) -> Result<Self, String> {
        Ok(Self {
            goals: records(db, RecordKind::Goal)?,
            trips: records(db, RecordKind::Trip)?,
            allocations: records(db, RecordKind::Allocation)?,
            purchases: records(db, RecordKind::Purchase)?,
            scenarios: records(db, RecordKind::Scenario)?,
            taxes: records(db, RecordKind::Tax)?,
            milestones: records(db, RecordKind::Milestone)?,
            market_alerts: records(db, RecordKind::MarketAlert)?,
        })
    }

    fn monthly_funding(&self, day: NaiveDate) -> i128 {
        let goals = self
            .goals
            .iter()
            .filter(|record| record.data.deadline.0 >= day)
            .map(|record| {
                record
                    .data
                    .funding
                    .monthly_units(i128::from(record.data.target.0))
            });
        let trips = self
            .trips
            .iter()
            .filter(|record| record.data.leave.0 >= day)
            .filter_map(|record| {
                record
                    .data
                    .budget()
                    .1
                    .map(|target| record.data.funding.monthly_units(target))
            });
        round(goals.chain(trips).sum(), 12)
    }

    fn summary(&self, finance: &finance::FinanceData, today: NaiveDate) -> PlanningSummary {
        let goals = !self.goals.is_empty();
        let trips = !self.trips.is_empty();
        let known: Vec<_> = self
            .trips
            .iter()
            .filter_map(|record| record.data.budget().1)
            .collect();
        let missing = self.trips.len() - known.len();
        let funding = self.monthly_funding(today);
        let cash = finance
            .summary
            .cash_flow
            .as_deref()
            .and_then(|amount| amount.parse::<i128>().ok());
        let goal_saved = self
            .goals
            .iter()
            .map(|record| i128::from(record.data.funding.saved.0))
            .sum::<i128>();
        let goal_target = self
            .goals
            .iter()
            .map(|record| i128::from(record.data.target.0))
            .sum::<i128>();
        let trip_saved = self
            .trips
            .iter()
            .map(|record| i128::from(record.data.funding.saved.0))
            .sum::<i128>();
        PlanningSummary {
            goal_count: self.goals.len(),
            goal_saved: goals.then(|| goal_saved.to_string()),
            goal_target: goals.then(|| goal_target.to_string()),
            trip_count: self.trips.len(),
            trip_saved: trips.then(|| trip_saved.to_string()),
            trip_budget: (trips && missing == 0).then(|| known.iter().sum::<i128>().to_string()),
            unfunded_trips: missing,
            planned_monthly: funding.to_string(),
            cash_after_funding: cash.map(|value| (value - funding).to_string()),
            upcoming: timeline::calendar(self, finance, today, today, today + Days::new(30))
                .into_iter()
                .take(20)
                .collect(),
        }
    }

    fn impacts(&self, finance: &finance::FinanceData, today: NaiveDate) -> Vec<FundingImpact> {
        let mut items: Vec<_> = self
            .goals
            .iter()
            .filter(|record| record.data.deadline.0 >= today)
            .map(|record| {
                let data = &record.data;
                (
                    &record.id,
                    &data.name,
                    RecordKind::Goal,
                    data.funding.priority,
                    data.deadline,
                    data.funding.monthly_units(i128::from(data.target.0)),
                )
            })
            .chain(
                self.trips
                    .iter()
                    .filter(|record| record.data.leave.0 >= today)
                    .filter_map(|record| {
                        let data = &record.data;
                        data.budget().1.map(|target| {
                            (
                                &record.id,
                                &data.name,
                                RecordKind::Trip,
                                data.funding.priority,
                                data.leave,
                                data.funding.monthly_units(target),
                            )
                        })
                    }),
            )
            .filter(|item| item.5 > 0)
            .collect();
        items.sort_by_key(|item| (item.3, item.4, item.1));
        let mut budget = finance
            .summary
            .cash_flow
            .as_deref()
            .and_then(|amount| amount.parse::<i128>().ok())
            .map(|value| value.max(0));
        let mut total_annual = 0;
        let mut total_monthly = 0;
        items
            .into_iter()
            .map(|(id, label, kind, priority, _, annual)| {
                total_annual += annual;
                let rounded = round(total_annual, 12);
                let monthly = rounded - total_monthly;
                total_monthly = rounded;
                let covered = budget.as_mut().map(|remaining| {
                    let amount = monthly.min(*remaining);
                    *remaining -= amount;
                    amount.to_string()
                });
                FundingImpact {
                    id: id.clone(),
                    name: label.clone(),
                    kind,
                    priority,
                    planned_monthly: monthly.to_string(),
                    covered_monthly: covered,
                }
            })
            .collect()
    }
}

pub fn summary(db: &Connection, today: NaiveDate) -> Result<PlanningSummary, String> {
    Ok(PlanningRecords::read(db)?.summary(&finance::load_at(db, today)?, today))
}

pub fn load(workspace: &Workspace) -> Result<PlanningData, String> {
    let db = workspace.connection.lock().map_err(|_| error())?;
    load_at(&db, Local::now().date_naive())
}

pub(crate) fn load_at(db: &Connection, day: NaiveDate) -> Result<PlanningData, String> {
    let plans = PlanningRecords::read(db)?;
    let finances = finance::load_at(db, day)?;
    let active = timeline::active_pay(&finances);
    let pay = active.map(|profile| profile.schedule);
    let summary = plans.summary(&finances, day);
    let impacts = plans.impacts(&finances, day);
    let retirement = finances
        .accounts
        .iter()
        .filter(|account| {
            account.currency == "USD" && account.category == finance::AssetCategory::Retirement
        })
        .map(|account| Choice {
            id: account.id.clone(),
            name: account.name.clone(),
        })
        .collect();
    let accounts: Vec<_> = finances
        .accounts
        .iter()
        .filter(|account| account.currency == "USD")
        .map(|account| Choice {
            id: account.id.clone(),
            name: account.name.clone(),
        })
        .collect();
    let loans = finances
        .loans
        .iter()
        .filter(|loan| loan.data.outstanding())
        .map(|loan| Choice {
            id: loan.id.clone(),
            name: loan.data.name.clone(),
        })
        .collect();
    let emergency_expenses = finances
        .expenses
        .iter()
        .filter(|expense| expense.active)
        .map(|expense| {
            let data = &expense.data;
            let essential = matches!(
                data.category,
                finance::ExpenseCategory::Housing
                    | finance::ExpenseCategory::Utilities
                    | finance::ExpenseCategory::Insurance
            );
            ExpenseChoice {
                id: expense.id.clone(),
                name: data.name.clone(),
                monthly: round(
                    i128::from(data.amount.0) * data.schedule.frequency.annual_count(),
                    12,
                )
                .to_string(),
                suggested_essential: essential,
            }
        })
        .collect();
    let allocation = allocate(plans.allocations, &finances, pay);
    let goals = plans
        .goals
        .into_iter()
        .map(|record| {
            let mut data = record.data;
            if data
                .account_id
                .as_ref()
                .is_some_and(|id| !accounts.iter().any(|account| &account.id == id))
            {
                data.account_id = None;
            }
            let result = funding::progress(
                &data.funding,
                i128::from(data.target.0),
                data.deadline,
                pay,
                day,
            );
            PlanRow {
                id: record.id,
                data,
                result,
            }
        })
        .collect();
    let trips = plans
        .trips
        .into_iter()
        .map(|record| {
            let data = record.data;
            let (local, usd) = data.budget();
            let result = TripResult {
                local_total: local.to_string(),
                total_usd: usd.map(|total| total.to_string()),
                per_person_usd: usd
                    .map(|total| round(total, i128::from(data.travelers)).to_string()),
                days: data.days(),
                progress: usd
                    .map(|target| funding::progress(&data.funding, target, data.leave, pay, day)),
            };
            PlanRow {
                id: record.id,
                data,
                result,
            }
        })
        .collect();
    let purchases = plans
        .purchases
        .into_iter()
        .map(|record| {
            let result = record.data.estimate()?;
            Ok(PlanRow {
                id: record.id,
                data: record.data,
                result,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let taxes = plans
        .taxes
        .into_iter()
        .map(|record| {
            let result = record.data.estimate()?;
            Ok(PlanRow {
                id: record.id,
                data: record.data,
                result,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let default_tax = active.and_then(|profile| {
        let gross = i128::from(profile.salary.0)
            + i128::from(profile.bonus.0)
            + profile
                .additional
                .iter()
                .map(|item| i128::from(item.annual.0))
                .sum::<i128>();
        let pretax = [
            profile.traditional,
            profile.health,
            profile.dental_vision,
            profile.hsa,
            profile.other_cafeteria,
            profile.other_pretax,
        ]
        .iter()
        .map(|amount| i128::from(amount.0))
        .sum::<i128>();
        if gross > i128::from(MAX_MINOR) || pretax > i128::from(MAX_MINOR) {
            return None;
        }
        Some(TaxDraft {
            name: format!("{} estimate", profile.tax_year),
            year: profile.tax_year,
            filing: profile.filing,
            jurisdiction: profile.state.clone(),
            ordinary_income: Money(gross as i64),
            pretax_adjustments: Money(pretax as i64),
            deduction_override: None,
            nonrefundable_credits: Money(0),
            other_federal_tax: Money(0),
            federal_withheld: profile.federal_withholding_annual.unwrap_or_default(),
            estimated_payments: Money(0),
            state_liability: None,
            state_paid: profile.state_withholding_annual,
        })
    });
    Ok(PlanningData {
        goals,
        trips,
        purchases,
        scenarios: plans.scenarios,
        taxes,
        milestones: plans.milestones,
        alerts: plans.market_alerts,
        accounts,
        loans,
        retirement,
        emergency_expenses,
        allocation,
        impacts,
        summary,
        default_tax,
        desktop_alerts: desktop_enabled(db)?,
        has_income: active.is_some(),
    })
}

fn allocate(
    lines: Vec<Record<Allocation>>,
    finance: &finance::FinanceData,
    pay: Option<finance::amounts::Recurrence>,
) -> AllocationSummary {
    let amount = |value: &str| value.parse::<i128>().ok();
    let paycheck = finance.summary.paycheck.as_ref();
    let take_home = paycheck.and_then(|pay| amount(&pay.effective_take_home));
    let per_check =
        |annual: i128| pay.map(|schedule| round(annual, schedule.frequency.annual_count()));
    let annual_bills = finance
        .expenses
        .iter()
        .filter(|expense| expense.active)
        .map(|expense| {
            i128::from(expense.data.amount.0) * expense.data.schedule.frequency.annual_count()
        })
        .sum();
    let annual_debt = finance
        .loans
        .iter()
        .filter(|loan| loan.data.outstanding())
        .map(|loan| loan.data.required_annual())
        .sum();
    let bills = per_check(annual_bills);
    let loan = per_check(annual_debt);
    let discretionary = per_check(i128::from(finance.summary.monthly_discretionary.0) * 12);
    let available = take_home
        .map(|pay| pay - bills.unwrap_or(0) - loan.unwrap_or(0) - discretionary.unwrap_or(0));
    let mut assigned = 0;
    let lines = lines
        .into_iter()
        .map(|row| {
            let per_check = row.data.per_check(available);
            assigned += per_check.unwrap_or(0);
            PlanRow {
                id: row.id,
                data: row.data,
                result: per_check.map(|value| value.to_string()),
            }
        })
        .collect();
    AllocationSummary {
        take_home: take_home.map(|v| v.to_string()),
        bill_reserve: bills.map(|v| v.to_string()),
        loan_reserve: loan.map(|v| v.to_string()),
        discretionary_reserve: discretionary.map(|v| v.to_string()),
        available: available.map(|v| v.to_string()),
        assigned: assigned.to_string(),
        unallocated: available.map(|v| (v - assigned).to_string()),
        over_budget: available.is_some_and(|v| v < assigned),
        state_amount_missing: paycheck.is_some_and(|v| v.state_amount_missing),
        lines,
    }
}

pub fn change(workspace: &Workspace, command: Change) -> Result<PlanningData, String> {
    let mut db = workspace.connection.lock().map_err(|_| error())?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage)?;
    let day = Local::now().date_naive();
    apply(&tx, command, day)?;
    let result = load_at(&tx, day)?;
    tx.commit().map_err(storage)?;
    Ok(result)
}

pub(crate) fn apply(db: &Connection, command: Change, day: NaiveDate) -> Result<(), String> {
    match command {
        Change::Goal { id, data } => {
            data.validate()?;
            if let Some(account_id) = &data.account_id {
                let has_account = db
                    .query_row(
                        "SELECT 1 FROM accounts WHERE id=?1 AND currency='USD'",
                        [account_id],
                        |_| Ok(()),
                    )
                    .optional()
                    .map_err(storage)?
                    .is_some();
                if !has_account {
                    return Err("Choose an existing USD account or leave the goal unlinked.".into());
                }
            }
            save(db, RecordKind::Goal, id, &data)?;
        }
        Change::Trip { id, data } => {
            data.validate(day)?;
            save(db, RecordKind::Trip, id, &data)?;
        }
        Change::Allocation { id, data } => {
            data.validate()?;
            save(db, RecordKind::Allocation, id, &data)?;
        }
        Change::Purchase { id, data } => {
            data.estimate()?;
            save(db, RecordKind::Purchase, id, &data)?;
        }
        Change::Scenario { id, data } => {
            data.validate()?;
            save(db, RecordKind::Scenario, id, &data)?;
        }
        Change::Tax { id, data } => {
            data.estimate()?;
            save(db, RecordKind::Tax, id, &data)?;
        }
        Change::Milestone { id, data } => {
            data.validate()?;
            save(db, RecordKind::Milestone, id, &data)?;
        }
        Change::MarketAlert { id, mut data } => {
            data.normalize()?;
            save(db, RecordKind::MarketAlert, id, &data)?;
        }
        Change::Remove { id, record } => affected(db.execute(
            "DELETE FROM planning_records WHERE id=?1 AND kind=?2",
            params![id, record.db()],
        ))?,
        Change::SetDesktopAlerts { enabled } => {
            db.execute(
                "UPDATE planning_preferences SET desktop_alerts=?1 WHERE id=1",
                [enabled],
            )
            .map_err(storage)?;
        }
    }
    Ok(())
}

pub fn calendar(workspace: &Workspace, month: Date) -> Result<Vec<Event>, String> {
    let db = workspace.connection.lock().map_err(|_| error())?;
    let today = Local::now().date_naive();
    let first = month.0.with_day(1).ok_or("Invalid calendar month.")?;
    let end = first
        .checked_add_months(Months::new(1))
        .ok_or("Invalid calendar month.")?;
    Ok(timeline::calendar(
        &PlanningRecords::read(&db)?,
        &finance::load_at(&db, today)?,
        today,
        first,
        end,
    ))
}

pub fn scenario(
    workspace: &Workspace,
    prices: &Prices,
    scenario: &Scenario,
) -> Result<ScenarioEstimate, String> {
    let db = workspace.connection.lock().map_err(|_| error())?;
    scenario_at(&db, prices, scenario, Local::now().date_naive())
}

pub(crate) fn scenario_at(
    db: &Connection, prices: &Prices, scenario: &Scenario, day: NaiveDate,
) -> Result<ScenarioEstimate, String> {
    let records = PlanningRecords::read(db)?;
    let finance = finance::load_at(db, day)?;
    scenarios::estimate(db, prices, scenario, day, &finance, &records)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmergencyResult {
    monthly: String,
    target: String,
}

pub fn emergency(
    workspace: &Workspace,
    count: u32,
    ids: Vec<String>,
    loans: bool,
    additional: Money,
) -> Result<EmergencyResult, String> {
    if !(1..=36).contains(&count) {
        return Err("Choose an emergency reserve of 1 to 36 months.".into());
    }
    let db = workspace.connection.lock().map_err(|_| error())?;
    let finance = finance::load_at(&db, Local::now().date_naive())?;
    let ids: HashSet<_> = ids.iter().collect();
    let bills = finance
        .expenses
        .iter()
        .filter(|expense| expense.active && ids.contains(&expense.id))
        .map(|expense| {
            i128::from(expense.data.amount.0) * expense.data.schedule.frequency.annual_count()
        })
        .sum::<i128>();
    let debt = if loans {
        finance
            .loans
            .iter()
            .filter(|loan| loan.data.outstanding())
            .map(|loan| loan.data.required_annual())
            .sum()
    } else {
        0
    };
    let monthly = round(bills + debt, 12) + i128::from(additional.0);
    let reserve = monthly * i128::from(count);
    Ok(EmergencyResult {
        monthly: monthly.to_string(),
        target: reserve.to_string(),
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inbox {
    pub events: Vec<Event>,
    pub desktop_alerts: bool,
    #[serde(skip)]
    pub pending: Vec<String>,
}

pub fn inbox(workspace: &Workspace, prices: &Prices) -> Result<Inbox, String> {
    let db = workspace.connection.lock().map_err(|_| error())?;
    inbox_at(&db, prices, Local::now().date_naive())
}

pub(crate) fn inbox_at(db: &Connection, prices: &Prices, now: NaiveDate) -> Result<Inbox, String> {
    let cutoff = (now - Days::new(45)).to_string();
    let (seen, delivered) = (
        ids_after(
            db,
            "SELECT id FROM planning_seen WHERE seen_on>=?1",
            &cutoff,
        )?,
        ids_after(
            db,
            "SELECT id FROM planning_delivered WHERE delivered_on>=?1",
            &cutoff,
        )?,
    );
    let records = PlanningRecords::read(db)?;
    let finance = finance::load_at(db, now)?;
    let events: Vec<_> = timeline::alerts(&records, &finance, prices, now)
        .into_iter()
        .filter(|event| !seen.contains(&event.id))
        .collect();
    let desktop_alerts = desktop_enabled(db)?;
    let pending = if desktop_alerts {
        events
            .iter()
            .filter(|event| !delivered.contains(&event.id))
            .take(1000)
            .map(|event| event.id.clone())
            .collect()
    } else {
        Vec::new()
    };
    Ok(Inbox {
        events,
        desktop_alerts,
        pending,
    })
}

pub fn acknowledge(workspace: &Workspace, ids: Vec<String>, delivered: bool) -> Result<(), String> {
    let mut db = workspace.connection.lock().map_err(|_| error())?;
    let tx = db.transaction().map_err(storage)?;
    apply_acknowledgement(&tx, ids, delivered, Local::now().date_naive())?;
    tx.commit().map_err(storage)
}

pub(crate) fn apply_acknowledgement(db: &Connection, ids: Vec<String>, delivered: bool, day: NaiveDate) -> Result<(), String> {
    if ids.len() > 1000
        || ids
            .iter()
            .any(|id| id.len() > 120 || id.chars().any(char::is_control))
    {
        return Err("Invalid alert selection.".into());
    }
    let day_text = day.to_string();
    let cutoff = (day - Days::new(45)).to_string();
    let (prune, save) = if delivered {
        (
            "DELETE FROM planning_delivered WHERE delivered_on<?1",
            "INSERT OR REPLACE INTO planning_delivered VALUES (?1, ?2)",
        )
    } else {
        (
            "DELETE FROM planning_seen WHERE seen_on<?1",
            "INSERT OR REPLACE INTO planning_seen VALUES (?1, ?2)",
        )
    };
    db.execute(prune, [&cutoff]).map_err(storage)?;
    for id in ids {
        db.execute(save, params![id, day_text]).map_err(storage)?;
    }
    Ok(())
}

fn ids_after(db: &Connection, sql: &str, cutoff: &str) -> Result<HashSet<String>, String> {
    let mut query = db.prepare(sql).map_err(storage)?;
    let rows = query
        .query_map([cutoff], |row| row.get(0))
        .map_err(storage)?;
    rows.collect::<rusqlite::Result<_>>().map_err(storage)
}

fn desktop_enabled(db: &Connection) -> Result<bool, String> {
    db.query_row(
        "SELECT desktop_alerts FROM planning_preferences WHERE id=1",
        [],
        |row| row.get(0),
    )
    .map_err(storage)
}
fn records<T: DeserializeOwned>(
    db: &Connection,
    kind: RecordKind,
) -> Result<Vec<Record<T>>, String> {
    let mut query = db
        .prepare("SELECT id, details FROM planning_records WHERE kind=?1 ORDER BY rowid")
        .map_err(storage)?;
    let rows = query
        .query_map([kind.db()], |row| {
            Ok((row.get(0)?, row.get::<_, String>(1)?))
        })
        .map_err(storage)?;
    rows.map(|row| {
        let (id, raw) = row.map_err(storage)?;
        Ok(Record {
            id,
            data: serde_json::from_str(&raw).map_err(|_| error())?,
        })
    })
    .collect()
}
fn save(
    db: &Connection,
    kind: RecordKind,
    id: Option<String>,
    data: &impl Serialize,
) -> Result<(), String> {
    let raw = serde_json::to_string(data).map_err(|_| error())?;
    if let Some(id) = id {
        affected(db.execute(
            "UPDATE planning_records SET details=?3 WHERE id=?1 AND kind=?2",
            params![id, kind.db(), raw],
        ))
    } else {
        db.execute(
            "INSERT INTO planning_records VALUES (?1, ?2, ?3)",
            params![Uuid::new_v4().to_string(), kind.db(), raw],
        )
        .map_err(storage)?;
        Ok(())
    }
}
fn affected(result: rusqlite::Result<usize>) -> Result<(), String> {
    if result.map_err(storage)? == 1 {
        Ok(())
    } else {
        Err("The planning record no longer exists.".into())
    }
}
fn storage(_: rusqlite::Error) -> String {
    error()
}
fn error() -> String {
    "The local planning workspace could not complete the operation.".into()
}
