use super::PlanningRecords;
use crate::{
    finance::{
        self,
        amounts::{name, round, Date, Money},
        payroll,
    },
    wealth::{self, pricing::Prices},
};
use chrono::{Days, Months, NaiveDate};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Purchase {
    pub name: String,
    pub date: Date,
    pub price: Money,
    pub down: Money,
    pub apr_bps: u32,
    pub term_months: u32,
    pub upfront_fees: Money,
    pub running_monthly: Money,
    pub retained_value: Money,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseEstimate {
    pub amount_financed: String,
    pub upfront: String,
    pub monthly_payment: String,
    pub interest: String,
    pub total_spend: String,
    pub first_due: Option<String>,
    pub schedule: Vec<Installment>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installment {
    pub date: String,
    pub amount: String,
    pub principal: String,
    pub interest: String,
}

impl Purchase {
    pub fn estimate(&self) -> Result<PurchaseEstimate, String> {
        name(&self.name)?;
        if self.price.0 == 0 || self.down.0 > self.price.0 || self.apr_bps > 50_000 {
            return Err("Enter a positive price, a down payment no greater than the price, and an APR of 0% to 500%.".into());
        }
        let financed = i128::from(self.price.0 - self.down.0);
        if financed > 0 && !(1..=480).contains(&self.term_months) {
            return Err("Enter a term between 1 and 480 months for financing, or enter the full price as the cash payment.".into());
        }
        let charge = |balance| round(balance * i128::from(self.apr_bps), 120_000);
        let mut monthly = 0;
        let mut interest = 0;
        let mut schedule = Vec::new();
        if financed > 0 {
            let mut low = 1;
            let mut high = financed + charge(financed);
            while low < high {
                let mid = (low + high) / 2;
                let mut balance = financed;
                for _ in 0..self.term_months {
                    balance = (balance + charge(balance) - mid).max(0);
                    if balance == 0 || balance >= financed && mid <= charge(financed) {
                        break;
                    }
                }
                if balance == 0 {
                    high = mid;
                } else {
                    low = mid + 1;
                }
            }
            monthly = low;
            let mut balance = financed;
            for index in 1..=self.term_months {
                if balance == 0 {
                    break;
                }
                let charged = charge(balance);
                let amount = monthly.min(balance + charged);
                let principal = amount - charged;
                balance -= principal;
                interest += charged;
                let due = self
                    .date
                    .0
                    .checked_add_months(Months::new(index))
                    .ok_or("Purchase payments exceed the supported calendar.")?;
                schedule.push(Installment {
                    date: due.to_string(),
                    amount: amount.to_string(),
                    principal: principal.to_string(),
                    interest: charged.to_string(),
                });
            }
        }
        let upfront = i128::from(self.down.0) + i128::from(self.upfront_fees.0);
        let total = upfront + financed + interest;
        Ok(PurchaseEstimate {
            amount_financed: financed.to_string(),
            upfront: upfront.to_string(),
            monthly_payment: monthly.to_string(),
            interest: interest.to_string(),
            total_spend: total.to_string(),
            first_due: schedule.first().map(|entry| entry.date.clone()),
            schedule,
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct SignedMoney(pub i64);

impl TryFrom<String> for SignedMoney {
    type Error = &'static str;
    fn try_from(input: String) -> Result<Self, Self::Error> {
        let digits = input.strip_prefix('-').unwrap_or(&input);
        let cents = Money::try_from(digits.to_owned())?.0;
        Ok(Self(if input.starts_with('-') {
            -cents
        } else {
            cents
        }))
    }
}
impl From<SignedMoney> for String {
    fn from(value: SignedMoney) -> Self {
        value.0.to_string()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Scenario {
    pub name: String,
    pub salary: Option<Money>,
    pub traditional_401k: Option<Money>,
    pub monthly_change: SignedMoney,
    pub immediate_spend: Money,
    pub purchase_ids: Vec<String>,
    pub trip_ids: Vec<String>,
    pub payoff_loan_ids: Vec<String>,
    pub retirement_account: Option<String>,
    pub years: u32,
    pub annual_growth_bps: i32,
}

impl Scenario {
    pub fn validate(&self) -> Result<(), String> {
        name(&self.name)?;
        if !(1..=40).contains(&self.years) || !(-5000..=3000).contains(&self.annual_growth_bps) {
            return Err("Use a forecast horizon of 1 to 40 years and an asset growth assumption from −50% to 30%.".into());
        }
        for list in [&self.purchase_ids, &self.trip_ids, &self.payoff_loan_ids] {
            let distinct = list.iter().collect::<std::collections::BTreeSet<_>>();
            if distinct.len() != list.len() || list.len() > 100 {
                return Err("Choose each plan only once, up to 100 per group.".into());
            }
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioEstimate {
    pub take_home: Option<String>,
    pub recurring_monthly_cash: Option<String>,
    pub funding_room: Option<String>,
    pub assets_after: Option<String>,
    pub balance_basis: Option<String>,
    pub debt_after: Option<String>,
    pub net_worth_after: Option<String>,
    pub retirement: Option<String>,
    pub retirement_account: Option<String>,
    pub expected_one_time: String,
    pub new_monthly_commitments: String,
    pub missing_conversions: Vec<String>,
    pub state_amount_missing: bool,
    pub history: Vec<ForecastPoint>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForecastPoint {
    pub date: String,
    pub assets: String,
    pub debt: String,
    pub net_worth: String,
}

#[derive(Default)]
struct Future {
    assets: i128,
    new_debt: i128,
    principal: i128,
    payments: i128,
    added_costs: i128,
}

pub fn estimate(
    db: &Connection,
    prices: &Prices,
    scenario: &Scenario,
    day: NaiveDate,
    finance: &finance::FinanceData,
    plans: &PlanningRecords,
) -> Result<ScenarioEstimate, String> {
    scenario.validate()?;
    let derived = wealth::planning_balances(db, prices.clone(), day)?;
    let baseline = finance::summary(db, day, &derived)?;
    let original_profile = finance
        .incomes
        .iter()
        .find(|record| Some(&record.id) == finance.active_income.as_ref());
    let mut retirement_delta = 0i128;
    let mut new_salary = None;
    let mut payroll_retirement_savings = 0i128;
    let paycheck = if let Some(record) = original_profile {
        let mut edited = record.data.clone();
        if let Some(salary) = scenario.salary {
            edited.salary = salary;
            new_salary = Some(i128::from(salary.0));
        }
        if let Some(amount) = scenario.traditional_401k {
            retirement_delta = i128::from(amount.0) - i128::from(edited.traditional.0);
            edited.traditional = amount;
        }
        if scenario.salary.is_some() || scenario.traditional_401k.is_some() {
            edited.actual_take_home = None;
        }
        payroll_retirement_savings = round(
            i128::from(edited.traditional.0) + i128::from(edited.roth.0),
            12,
        );
        Some(edited.estimate(day)?)
    } else {
        if scenario.salary.is_some() || scenario.traditional_401k.is_some() {
            return Err("Set an active income profile before previewing salary or payroll deduction changes.".into());
        }
        None
    };
    let mut future = BTreeMap::<(i32, u32), Future>::new();
    use chrono::Datelike;
    let month_key = |date: NaiveDate| {
        let date = date.max(day);
        (date.year(), date.month())
    };
    let mut upfront = i128::from(scenario.immediate_spend.0);
    let mut retained = 0i128;
    let mut new_debt = 0i128;
    let mut payments = 0i128;
    let mut carrying = 0i128;
    let mut known_payoff = 0i128;
    let mut released = 0i128;
    let mut fallback_payments = 0i128;
    let mut missing_conversions = Vec::new();
    for id in &scenario.purchase_ids {
        let purchase = &plans
            .purchases
            .iter()
            .find(|record| &record.id == id)
            .ok_or(
                "A selected purchase no longer exists. Edit the scenario to update its choices.",
            )?
            .data;
        let plan = purchase.estimate()?;
        let amount = minor(&plan.upfront)?;
        let principal = minor(&plan.amount_financed)?;
        upfront += amount;
        new_debt += principal;
        retained += i128::from(purchase.retained_value.0);
        payments += minor(&plan.monthly_payment)?;
        carrying += i128::from(purchase.running_monthly.0);
        let event = future.entry(month_key(purchase.date.0)).or_default();
        event.assets += i128::from(purchase.retained_value.0) - amount;
        event.new_debt += principal;
        event.added_costs += i128::from(purchase.running_monthly.0);
        for payment in &plan.schedule {
            let due = payment
                .date
                .parse::<NaiveDate>()
                .map_err(|_| "Invalid purchase payment date.")?;
            // A plan whose start has passed is modeled as starting today, with its installments still spread out.
            let from = purchase.date.0;
            let offset = i64::from((due.year() - from.year()) * 12) + i64::from(due.month())
                - i64::from(from.month());
            let due = from
                .max(day)
                .checked_add_months(Months::new(offset.max(1) as u32))
                .ok_or("Invalid simulated payment date.")?;
            let event = future.entry(month_key(due)).or_default();
            event.payments += minor(&payment.amount)?;
            event.principal += minor(&payment.principal)?;
        }
    }
    for id in &scenario.trip_ids {
        let trip = &plans
            .trips
            .iter()
            .find(|record| &record.id == id)
            .ok_or(
                "A selected vacation no longer exists. Edit the scenario to update its choices.",
            )?
            .data;
        if let Some(amount) = trip.budget().1 {
            upfront += amount;
            future.entry(month_key(trip.leave.0)).or_default().assets -= amount;
        } else {
            missing_conversions.push(trip.name.clone());
        }
    }
    for id in &scenario.payoff_loan_ids {
        if !finance
            .loans
            .iter()
            .any(|loan| &loan.id == id && loan.data.outstanding())
        {
            return Err("A selected payoff loan is no longer outstanding. Edit the scenario to update its choices.".into());
        }
    }
    for loan in finance.loans.iter().filter(|item| item.data.outstanding()) {
        let monthly = round(loan.data.required_annual(), 12);
        if scenario.payoff_loan_ids.contains(&loan.id) {
            let amount = i128::from(loan.data.balance.0);
            known_payoff += amount;
            upfront += amount;
            released += monthly;
        } else {
            let projection = finance::debt::project(&loan.data, day, Money(0))?;
            if projection.required_only.date.is_some() {
                for payment in projection.required_only.schedule {
                    let due = payment
                        .date
                        .parse::<NaiveDate>()
                        .map_err(|_| "Invalid existing loan payment date.")?;
                    let event = future.entry(month_key(due)).or_default();
                    event.payments += minor(&payment.payment)?;
                    event.principal += minor(&payment.principal)?;
                }
            } else {
                fallback_payments += monthly;
            }
        }
    }
    let retirement = if let Some(id) = &scenario.retirement_account {
        wealth::scenario_retirement(db, day, &derived, id, new_salary, retirement_delta)?
    } else {
        None
    };
    let obligations = minor(&baseline.monthly_obligations)?;
    let required_debt = minor(&baseline.monthly_debt_payments)?;
    let change = i128::from(scenario.monthly_change.0);
    let monthly_income = paycheck
        .as_ref()
        .map(|pay| minor(&pay.monthly_take_home))
        .transpose()?;
    let monthly_cash =
        monthly_income.map(|income| income - obligations - change - payments - carrying + released);
    let (assets, debt, balance_basis) = if let Some(balance) = baseline.balance.as_ref() {
        (
            Some(minor(&balance.assets_minor)?),
            Some(minor(&balance.liabilities_minor)?),
            Some("Current recorded balances".to_owned()),
        )
    } else {
        let saved = db
            .query_row(
                "SELECT captured_on, assets_minor, liabilities_minor FROM net_worth_snapshots
            WHERE captured_on <= ?1 ORDER BY captured_on DESC LIMIT 1",
                [day.to_string()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(|_| "The saved net worth snapshot could not be read.")?;
        saved.map_or((None, None, None), |(date, assets, debt)| {
            (
                Some(i128::from(assets)),
                Some(i128::from(debt)),
                Some(format!("Saved snapshot from {date}")),
            )
        })
    };
    let complete = missing_conversions.is_empty();
    let after_assets = assets
        .filter(|_| complete)
        .map(|value| value + retained - upfront);
    let after_debt = debt.map(|value| value + new_debt - known_payoff);
    let after_net = after_assets
        .zip(after_debt)
        .map(|(assets, debt)| assets - debt);
    let mut history = Vec::new();
    if let (Some(balance), Some(debt), Some(income)) =
        (assets.filter(|_| complete), debt, monthly_income)
    {
        let mut assets = balance - known_payoff - i128::from(scenario.immediate_spend.0);
        let mut debt = debt - known_payoff;
        let mut ongoing = 0i128;
        let per_month = income - obligations + required_debt - change - fallback_payments
            + payroll_retirement_savings;
        let start = day.with_day(1).ok_or("Invalid scenario month.")?;
        for month in 0..scenario.years * 12 {
            let date = start
                .checked_add_months(Months::new(month))
                .ok_or("The forecast extends beyond the supported calendar.")?;
            if let Some(event) = future.get(&month_key(date)) {
                assets += event.assets - event.payments;
                debt = (debt + event.new_debt - event.principal).max(0);
                ongoing += event.added_costs;
            }
            let growth = round(
                assets.max(0) * i128::from(scenario.annual_growth_bps),
                120_000,
            );
            assets += per_month - ongoing + growth;
            if month % 12 == 11 || month == 0 {
                let end = date
                    .checked_add_months(Months::new(1))
                    .ok_or("Invalid month end.")?
                    - Days::new(1);
                history.push(ForecastPoint {
                    date: end.to_string(),
                    assets: assets.to_string(),
                    debt: debt.to_string(),
                    net_worth: (assets - debt).to_string(),
                });
            }
        }
    }
    let state_amount_missing = paycheck
        .as_ref()
        .is_some_and(|paycheck| paycheck.state_amount_missing);
    Ok(ScenarioEstimate {
        take_home: paycheck.map(|pay| pay.effective_take_home),
        recurring_monthly_cash: monthly_cash.map(|value| value.to_string()),
        funding_room: monthly_cash.map(|value| (value - plans.monthly_funding(day)).to_string()),
        assets_after: after_assets.map(|v| v.to_string()),
        balance_basis,
        debt_after: after_debt.map(|v| v.to_string()),
        net_worth_after: after_net.map(|v| v.to_string()),
        retirement: retirement.as_ref().map(|(_, balance)| balance.clone()),
        retirement_account: retirement.map(|(name, _)| name),
        expected_one_time: upfront.to_string(),
        new_monthly_commitments: (payments + carrying + change).to_string(),
        missing_conversions,
        state_amount_missing,
        history,
    })
}

fn minor(amount: &str) -> Result<i128, String> {
    amount
        .parse()
        .map_err(|_| "The scenario could not read a financial total.".into())
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaxDraft {
    pub name: String,
    pub year: u16,
    pub filing: payroll::Filing,
    pub jurisdiction: String,
    pub ordinary_income: Money,
    pub pretax_adjustments: Money,
    pub deduction_override: Option<Money>,
    pub nonrefundable_credits: Money,
    pub other_federal_tax: Money,
    pub federal_withheld: Money,
    pub estimated_payments: Money,
    pub state_liability: Option<Money>,
    pub state_paid: Option<Money>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaxEstimate {
    deduction: String,
    taxable_income: String,
    income_tax_before_credits: String,
    federal_liability: String,
    federal_paid: String,
    federal_balance: String,
    state_balance: Option<String>,
}

impl TaxDraft {
    pub fn estimate(&self) -> Result<TaxEstimate, String> {
        name(&self.name)?;
        if !self.jurisdiction.is_empty()
            && !payroll::STATES
                .split_ascii_whitespace()
                .any(|state| state == self.jurisdiction)
        {
            return Err("Choose a US state or leave the jurisdiction blank.".into());
        }
        let (deduction, taxable, base) = payroll::federal_income_estimate(
            self.year,
            self.filing,
            i128::from(self.ordinary_income.0),
            i128::from(self.pretax_adjustments.0),
            self.deduction_override,
        )?;
        let liability = (base - i128::from(self.nonrefundable_credits.0)).max(0)
            + i128::from(self.other_federal_tax.0);
        let paid = i128::from(self.federal_withheld.0) + i128::from(self.estimated_payments.0);
        let state_balance = self
            .state_liability
            .zip(self.state_paid)
            .map(|(tax, paid)| (tax.0 - paid.0).to_string());
        Ok(TaxEstimate {
            deduction: deduction.to_string(),
            taxable_income: taxable.to_string(),
            income_tax_before_credits: base.to_string(),
            federal_liability: liability.to_string(),
            federal_paid: paid.to_string(),
            federal_balance: (liability - paid).to_string(),
            state_balance,
        })
    }
}
