use crate::finance::amounts::{name, round, Date, Money, Recurrence};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Priority {
    Essential,
    High,
    Normal,
    Flexible,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanFunding {
    pub saved: Money,
    pub priority: Priority,
    pub contribution: Money,
    pub schedule: Recurrence,
}

impl PlanFunding {
    fn validate(&self) -> Result<(), String> {
        self.schedule.validate()
    }

    pub fn monthly_units(&self, target: i128) -> i128 {
        if i128::from(self.saved.0) >= target {
            0
        } else {
            i128::from(self.contribution.0) * self.schedule.frequency.annual_count()
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Goal {
    pub name: String,
    pub target: Money,
    pub deadline: Date,
    pub funding: PlanFunding,
    pub account_id: Option<String>,
}

impl Goal {
    pub fn validate(&self) -> Result<(), String> {
        name(&self.name)?;
        self.funding.validate()?;
        if self.target.0 == 0 {
            return Err("Enter a savings target greater than zero.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Currency {
    Usd,
    Jpy,
    Npr,
    Eur,
    Gbp,
    Cad,
    Aud,
    Inr,
    Thb,
    Mxn,
    Krw,
    Chf,
    Nzd,
    Sgd,
    Cny,
    Php,
    Vnd,
    Idr,
    Aed,
    Nok,
    Sek,
    Zar,
    Other,
}

impl Currency {
    pub fn scale(self, other_scale: u32) -> u32 {
        match self {
            Self::Jpy | Self::Krw | Self::Vnd => 0,
            Self::Other => other_scale,
            _ => 2,
        }
    }
}

// Travel rates are USD per whole unit of destination currency, scaled to eight decimals.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExchangeRate {
    pub usd_rate_units: Money,
    pub as_of: Date,
    pub source: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripCosts {
    pub flights: Money,
    pub lodging: Money,
    pub food: Money,
    pub transportation: Money,
    pub activities: Money,
    pub insurance: Money,
    pub miscellaneous: Money,
    pub emergency: Money,
}

impl TripCosts {
    fn total(&self) -> i128 {
        [
            self.flights,
            self.lodging,
            self.food,
            self.transportation,
            self.activities,
            self.insurance,
            self.miscellaneous,
            self.emergency,
        ]
        .iter()
        .map(|amount| i128::from(amount.0))
        .sum()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Trip {
    pub name: String,
    pub destination: String,
    pub departure: String,
    pub leave: Date,
    pub return_on: Date,
    pub travelers: u32,
    pub currency: Currency,
    pub other_currency: Option<String>,
    pub other_decimals: Option<u32>,
    pub exchange: Option<ExchangeRate>,
    pub family_lodging: bool,
    pub costs: TripCosts,
    pub funding: PlanFunding,
    pub assumptions: String,
    pub source_url: Option<String>,
    pub source_date: Option<Date>,
}

impl Trip {
    pub fn validate(&self, today: NaiveDate) -> Result<(), String> {
        name(&self.name)?;
        name(&self.destination)?;
        name(&self.departure)?;
        self.funding.validate()?;
        if self.leave > self.return_on
            || !(1..=366).contains(&self.days())
            || !(1..=500).contains(&self.travelers)
        {
            return Err(
                "Enter ordered travel dates up to 366 days apart and 1 to 500 travelers.".into(),
            );
        }
        if self.currency == Currency::Other
            && (self.other_decimals.is_none_or(|scale| scale > 3)
                || self.other_currency.as_ref().is_none_or(|code| {
                    code.len() != 3
                        || !code.bytes().all(|v| v.is_ascii_uppercase())
                        || code == "USD"
                }))
        {
            return Err(
                "For another currency, enter its three-letter code and 0 to 3 decimal places."
                    .into(),
            );
        }
        if self.family_lodging && self.costs.lodging.0 != 0 {
            return Err("Enter zero lodging costs when family provides accommodation, or clear that setting.".into());
        }
        if let Some(rate) = &self.exchange {
            validate_url(&rate.source)?;
            if rate.usd_rate_units.0 == 0 || rate.as_of.0 > today {
                return Err(
                    "Use a positive exchange rate with a source date on or before today.".into(),
                );
            }
        }
        if self.source_url.is_some() != self.source_date.is_some()
            || self.source_date.is_some_and(|date| date.0 > today)
            || self.assumptions.chars().count() > 2000
        {
            return Err("Enter a source link with its date on or before today. Keep assumptions under 2,000 characters.".into());
        }
        if let Some(source) = &self.source_url {
            validate_url(source)?;
            if self.assumptions.trim().is_empty() {
                return Err("Enter the assumptions that go with the sourced prices.".into());
            }
        }
        Ok(())
    }

    pub fn days(&self) -> i64 {
        (self.return_on.0 - self.leave.0).num_days() + 1
    }

    pub fn budget(&self) -> (i128, Option<i128>) {
        let total = self.costs.total();
        if self.currency == Currency::Usd {
            return (total, Some(total));
        }
        let scale = self.currency.scale(self.other_decimals.unwrap_or(2));
        let usd = self.exchange.as_ref().map(|rate| {
            round(
                total * i128::from(rate.usd_rate_units.0) * 100,
                10_i128.pow(scale) * 100_000_000,
            )
        });
        (total, usd)
    }
}

pub(crate) fn validate_url(url: &str) -> Result<(), String> {
    if url.len() > 500 {
        return Err("Use a source link of up to 500 characters.".into());
    }
    let parsed = reqwest::Url::parse(url).map_err(|_| "Enter a valid HTTPS source link.")?;
    if parsed.scheme() != "https"
        || !parsed.has_host()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("Enter an HTTPS source link without credentials.".into());
    }
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub remaining: String,
    pub required_per_paycheck: Option<String>,
    pub completion: Option<String>,
    pub percent_bps: u32,
    pub status: &'static str,
    pub planned_monthly: String,
}

pub fn progress(
    funding: &PlanFunding,
    amount: i128,
    due: Date,
    pay: Option<Recurrence>,
    now: NaiveDate,
) -> Progress {
    let saved = i128::from(funding.saved.0);
    let remaining = (amount - saved).max(0);
    let payment = i128::from(funding.contribution.0);
    let needed = if payment > 0 {
        (remaining + payment - 1) / payment
    } else {
        0
    };
    let completion = (remaining > 0 && needed > 0 && needed <= 100_000)
        .then(|| {
            let index = funding.schedule.first_index(now) + (needed as u32) - 1;
            funding.schedule.occurrence(index)
        })
        .filter(|date| date.year() <= 2199);
    let required_per_paycheck = if remaining == 0 {
        Some("0".into())
    } else {
        pay.and_then(|schedule| {
            if now > due.0 {
                return None;
            }
            let first = schedule.first_index(now);
            let paychecks = (first..)
                .map(|index| schedule.occurrence(index))
                .take_while(|date| *date <= due.0)
                .count() as i128;
            (paychecks > 0).then(|| ((remaining + paychecks - 1) / paychecks).to_string())
        })
    };
    let status = if remaining == 0 {
        "funded"
    } else if now > due.0 {
        "overdue"
    } else if completion.is_some_and(|date| date <= due.0) {
        "onTrack"
    } else if payment == 0 {
        "noPlan"
    } else {
        "short"
    };
    let percent_bps = if amount > 0 {
        round(saved.min(amount) * 10_000, amount) as u32
    } else {
        10_000
    };
    Progress {
        remaining: remaining.to_string(),
        required_per_paycheck,
        completion: completion.map(|date| date.to_string()),
        percent_bps,
        status,
        planned_monthly: round(funding.monthly_units(amount), 12).to_string(),
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Bucket {
    Emergency,
    Goals,
    Vacation,
    Investments,
    ExtraDebt,
    ExpenseReserve,
    Discretionary,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "mode", rename_all = "camelCase", deny_unknown_fields)]
pub enum AllocationAmount {
    Fixed { amount: Money },
    Percent { bps: u32 },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Allocation {
    pub name: String,
    pub bucket: Bucket,
    pub amount: AllocationAmount,
}

impl Allocation {
    pub fn validate(&self) -> Result<(), String> {
        name(&self.name)?;
        match self.amount {
            AllocationAmount::Fixed { amount } if amount.0 == 0 => {
                Err("Enter a fixed allocation greater than zero.".into())
            }
            AllocationAmount::Percent { bps } if !(1..=10_000).contains(&bps) => {
                Err("Enter a percentage greater than zero and at most 100%.".into())
            }
            _ => Ok(()),
        }
    }

    pub fn per_check(&self, available: Option<i128>) -> Option<i128> {
        match self.amount {
            AllocationAmount::Fixed { amount } => Some(i128::from(amount.0)),
            AllocationAmount::Percent { bps } => {
                available.map(|available| round(available.max(0) * i128::from(bps), 10_000))
            }
        }
    }
}
