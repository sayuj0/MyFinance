use super::amounts::{name, round, Date, Frequency, Money, Recurrence};
use chrono::{Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LoanCategory {
    Student,
    Auto,
    Mortgage,
    Personal,
    Family,
    CreditCard,
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InterestMethod {
    Periodic,
    Daily365,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Loan {
    pub name: String,
    pub category: LoanCategory,
    pub original: Money,
    pub balance: Money,
    pub balance_date: Date,
    pub apr_basis_points: u32,
    pub variable: bool,
    pub interest_method: InterestMethod,
    pub start: Date,
    pub term_months: u32,
    pub payment: Money,
    pub schedule: Recurrence,
    pub extra: Money,
    pub lender: String,
    pub account_id: Option<String>,
    pub planned: bool,
}

impl Loan {
    pub fn validate(&self, today: NaiveDate) -> Result<(), String> {
        name(&self.name)?;
        self.schedule.validate()?;
        if self.original.0 == 0
            || self.apr_basis_points > 100_000
            || !(1..=720).contains(&self.term_months)
        {
            return Err("Enter a positive principal, a term of 1 to 720 months, and an APR from 0% to 1,000%.".into());
        }
        if self.start > self.balance_date
            || self.balance_date > self.schedule.first_due
            || (!self.planned && self.balance_date.0 > today)
        {
            return Err("Use a balance date on or after origination and on or before the first scheduled payment. Actual balances cannot be dated in the future.".into());
        }
        if self.lender.chars().count() > 120 || self.lender.chars().any(char::is_control) {
            return Err("Use up to 120 characters for the lender.".into());
        }
        Ok(())
    }

    pub fn outstanding(&self) -> bool {
        !self.planned && self.balance.0 > 0
    }

    pub fn required_annual(&self) -> i128 {
        i128::from(self.payment.0) * self.schedule.frequency.annual_count()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payment {
    pub(crate) date: String,
    pub(crate) payment: String,
    pub(crate) principal: String,
    interest: String,
    balance: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payoff {
    pub date: Option<String>,
    pub interest: Option<String>,
    reason: Option<&'static str>,
    pub(crate) schedule: Vec<Payment>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoanProjection {
    pub(crate) required_only: Payoff,
    with_extra: Payoff,
    interest_saved: Option<String>,
    contractual_end: String,
}

fn loan_interest(balance: i128, apr: u32, numerator: i128, denominator: i128) -> i128 {
    round(balance * i128::from(apr) * numerator, 10_000 * denominator)
}

fn payoff(loan: &Loan, today: NaiveDate, extra: Money) -> Payoff {
    let mut balance = i128::from(loan.balance.0);
    let mut previous = loan.balance_date.0;
    let mut interest_total = 0;
    let mut schedule = Vec::new();
    let due = loan.schedule.first_index(today.max(previous));
    let frequency = loan.schedule.frequency.annual_count();
    let budget = i128::from(loan.payment.0) + i128::from(extra.0);
    let mut reason = "The projected balance extends beyond 60 years.";
    for index in due..due + (60 * frequency) as u32 {
        if balance == 0 {
            break;
        }
        let date = loan.schedule.occurrence(index);
        let interest = match loan.interest_method {
            InterestMethod::Periodic => loan_interest(balance, loan.apr_basis_points, 1, frequency),
            InterestMethod::Daily365 => loan_interest(
                balance,
                loan.apr_basis_points,
                i128::from((date - previous).num_days()),
                365,
            ),
        };
        let payment = (balance + interest).min(budget);
        if payment <= interest {
            reason = "This payment does not cover interest and reduce principal on every projected due date.";
            break;
        }
        let principal = payment - interest;
        balance -= principal;
        interest_total += interest;
        previous = date;
        schedule.push(Payment {
            date: date.to_string(),
            payment: payment.to_string(),
            principal: principal.to_string(),
            interest: interest.to_string(),
            balance: balance.to_string(),
        });
    }
    Payoff {
        date: (balance == 0).then(|| previous.to_string()),
        interest: (balance == 0).then(|| interest_total.to_string()),
        reason: (balance > 0).then_some(reason),
        schedule,
    }
}

pub fn project(loan: &Loan, today: NaiveDate, extra: Money) -> Result<LoanProjection, String> {
    loan.validate(today)?;
    let required_only = payoff(loan, today, Money(0));
    let with_extra = payoff(loan, today, extra);
    let interest_saved = required_only
        .interest
        .as_ref()
        .zip(with_extra.interest.as_ref())
        .and_then(|(required, extra)| {
            Some((required.parse::<i128>().ok()? - extra.parse::<i128>().ok()?).to_string())
        });
    let contractual_end = loan
        .start
        .0
        .checked_add_months(Months::new(loan.term_months))
        .ok_or("The loan term falls outside the supported calendar.")?
        .to_string();
    Ok(LoanProjection {
        required_only,
        with_extra,
        interest_saved,
        contractual_end,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebtComparison {
    snowball: PayoffStrategy,
    avalanche: PayoffStrategy,
    monthly_budget: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PayoffStrategy {
    date: Option<String>,
    interest: Option<String>,
    order: Vec<String>,
}

struct StrategyLoan<'a> {
    loan: &'a Loan,
    balance: i128,
    minimum: i128,
}

fn strategy(loans: &[&Loan], today: NaiveDate, budget: i128, avalanche: bool) -> PayoffStrategy {
    let mut entries: Vec<_> = loans
        .iter()
        .map(|loan| StrategyLoan {
            loan,
            balance: i128::from(loan.balance.0),
            minimum: round(loan.required_annual(), 12),
        })
        .collect();
    let calendar = Recurrence {
        first_due: Date(today),
        frequency: Frequency::Monthly,
        second_day: None,
    };
    let mut total_interest = 0;
    let mut order = Vec::new();
    for month in 1..=720 {
        let mut available = budget;
        for entry in entries.iter_mut().filter(|entry| entry.balance > 0) {
            let interest = loan_interest(entry.balance, entry.loan.apr_basis_points, 1, 12);
            entry.balance += interest;
            total_interest += interest;
            let payment = entry.balance.min(entry.minimum);
            available -= payment;
            entry.balance -= payment;
            if entry.balance == 0 {
                order.push(entry.loan.name.clone());
            }
        }
        entries.sort_by_key(|entry| {
            let rate = -(i64::from(entry.loan.apr_basis_points));
            if avalanche {
                (i128::from(rate), entry.balance)
            } else {
                (entry.balance, i128::from(rate))
            }
        });
        for entry in entries.iter_mut().filter(|entry| entry.balance > 0) {
            let payment = entry.balance.min(available);
            entry.balance -= payment;
            available -= payment;
            if entry.balance == 0 {
                order.push(entry.loan.name.clone());
            }
        }
        if entries.iter().all(|entry| entry.balance == 0) {
            return PayoffStrategy {
                date: Some(calendar.occurrence(month).to_string()),
                interest: Some(total_interest.to_string()),
                order,
            };
        }
        // Balances that have grown past the entire 60-year payment budget cannot be repaid in the model.
        if entries.iter().any(|entry| entry.balance > budget * 720) {
            break;
        }
    }
    PayoffStrategy {
        date: None,
        interest: None,
        order,
    }
}

pub fn compare(loans: &[&Loan], today: NaiveDate, extra: Money) -> Option<DebtComparison> {
    if loans.is_empty() {
        return None;
    }
    let budget = i128::from(extra.0)
        + loans
            .iter()
            .map(|loan| round(loan.required_annual(), 12))
            .sum::<i128>();
    Some(DebtComparison {
        snowball: strategy(loans, today, budget, false),
        avalanche: strategy(loans, today, budget, true),
        monthly_budget: budget.to_string(),
    })
}

pub fn due_within(loan: &Loan, today: NaiveDate, days: u64) -> Option<NaiveDate> {
    let next = loan.schedule.next(today);
    (loan.outstanding() && next < today + Days::new(days)).then_some(next)
}
