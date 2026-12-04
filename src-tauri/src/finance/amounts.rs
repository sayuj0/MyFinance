use chrono::{Datelike, Days, NaiveDate};
use serde::{Deserialize, Serialize};

pub const MAX_MINOR: i64 = 9_007_199_254_740_991;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(try_from = "String", into = "String")]
pub struct Money(pub i64);

impl TryFrom<String> for Money {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty() || !value.bytes().all(|c| c.is_ascii_digit()) {
            return Err("Enter a nonnegative USD amount in cents.");
        }
        value
            .parse::<i64>()
            .ok()
            .filter(|n| *n <= MAX_MINOR)
            .map(Self)
            .ok_or("The USD amount exceeds the supported range.")
    }
}

impl From<Money> for String {
    fn from(value: Money) -> Self {
        value.0.to_string()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(try_from = "String", into = "String")]
pub struct Date(pub NaiveDate);

impl TryFrom<String> for Date {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let date =
            NaiveDate::parse_from_str(&value, "%Y-%m-%d").map_err(|_| "Enter a valid date.")?;
        if !(1900..=2199).contains(&date.year()) || date.to_string() != value {
            return Err("Use a date from 1900 through 2199.");
        }
        Ok(Self(date))
    }
}

impl From<Date> for String {
    fn from(value: Date) -> Self {
        value.0.to_string()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Frequency {
    Weekly,
    Biweekly,
    Semimonthly,
    Monthly,
    Quarterly,
    Annual,
}

impl Frequency {
    pub fn annual_count(self) -> i128 {
        match self {
            Self::Weekly => 52,
            Self::Biweekly => 26,
            Self::Semimonthly => 24,
            Self::Monthly => 12,
            Self::Quarterly => 4,
            Self::Annual => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Recurrence {
    pub first_due: Date,
    pub frequency: Frequency,
    pub second_day: Option<u32>,
}

impl Recurrence {
    pub fn validate(&self) -> Result<(), String> {
        if self.frequency == Frequency::Semimonthly
            && !self
                .second_day
                .is_some_and(|day| (self.first_due.0.day() + 1..=31).contains(&day))
        {
            return Err("For twice-monthly payments, enter a later second day from 2 to 31 (31 means month end).".into());
        }
        Ok(())
    }

    pub fn occurrence(&self, index: u32) -> NaiveDate {
        let first = self.first_due.0;
        match self.frequency {
            Frequency::Weekly => first + Days::new(u64::from(index) * 7),
            Frequency::Biweekly => first + Days::new(u64::from(index) * 14),
            Frequency::Semimonthly => {
                let second_day = self.second_day.unwrap_or(31);
                let index = index + u32::from(month_day(first, 0, second_day) == first);
                let second = month_day(first, index / 2, second_day);
                if index.is_multiple_of(2) {
                    month_day(first, index / 2, first.day()).min(second - Days::new(1))
                } else {
                    second
                }
            }
            Frequency::Monthly => month_day(first, index, first.day()),
            Frequency::Quarterly => month_day(first, index * 3, first.day()),
            Frequency::Annual => month_day(first, index * 12, first.day()),
        }
    }

    pub fn first_index(&self, from: NaiveDate) -> u32 {
        if from <= self.first_due.0 {
            return 0;
        }
        let first = self.first_due.0;
        let days = (from - first).num_days() as u32;
        let months =
            ((from.year() - first.year()) * 12 + from.month() as i32 - first.month() as i32) as u32;
        let mut index = match self.frequency {
            Frequency::Weekly => days / 7,
            Frequency::Biweekly => days / 14,
            Frequency::Semimonthly => months.saturating_sub(1) * 2,
            Frequency::Monthly => months,
            Frequency::Quarterly => months / 3,
            Frequency::Annual => months / 12,
        };
        while self.occurrence(index) < from {
            index += 1;
        }
        index
    }

    pub fn next(&self, from: NaiveDate) -> NaiveDate {
        self.occurrence(self.first_index(from))
    }
}

fn month_day(first: NaiveDate, months: u32, day: u32) -> NaiveDate {
    let offset = first.year() * 12 + first.month0() as i32 + months as i32;
    let year = offset / 12;
    let month = (offset % 12 + 1) as u32;
    (28..=day)
        .rev()
        .find_map(|d| NaiveDate::from_ymd_opt(year, month, d))
        .or_else(|| NaiveDate::from_ymd_opt(year, month, day))
        .expect("supported calendar")
}

pub fn round(numerator: i128, denominator: i128) -> i128 {
    let remainder = (numerator % denominator).abs();
    let midpoint = denominator / 2 + denominator % 2;
    numerator / denominator + i128::from(remainder >= midpoint) * numerator.signum()
}

pub fn name(value: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.chars().count() > 120 || value.chars().any(char::is_control)
    {
        return Err("Enter a name with 1 to 120 characters.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_end_leap_year_and_schedule_search() {
        let schedule = Recurrence {
            first_due: Date("2028-01-31".parse().unwrap()),
            frequency: Frequency::Monthly,
            second_day: None,
        };
        assert_eq!(schedule.occurrence(1).to_string(), "2028-02-29");
        assert_eq!(schedule.occurrence(2).to_string(), "2028-03-31");
        assert_eq!(
            schedule.next("2028-03-01".parse().unwrap()).to_string(),
            "2028-03-31"
        );
        let twice = Recurrence {
            first_due: Date("2028-01-15".parse().unwrap()),
            frequency: Frequency::Semimonthly,
            second_day: Some(31),
        };
        assert_eq!(twice.occurrence(3).to_string(), "2028-02-29");
        assert_eq!(
            twice.next("2028-02-16".parse().unwrap()).to_string(),
            "2028-02-29"
        );
        let abbreviated = Recurrence {
            first_due: Date("2027-02-28".parse().unwrap()),
            frequency: Frequency::Semimonthly,
            second_day: Some(31),
        };
        assert_eq!(abbreviated.occurrence(0).to_string(), "2027-02-28");
        assert_eq!(abbreviated.occurrence(1).to_string(), "2027-03-28");
    }
}
