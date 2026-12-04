use super::analytics::{validate_bands, Band};
use crate::finance::amounts::{round, Frequency, Money};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AccountType {
    Traditional401k,
    Roth401k,
    TraditionalIra,
    RothIra,
    Hsa,
    Other,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Plan {
    pub account_type: AccountType,
    pub current_age: u32,
    pub retirement_age: u32,
    pub salary: Option<Money>,
    pub salary_growth_bps: i32,
    pub employee_bps: u32,
    pub employee_fixed: Money,
    pub employee_limit: Option<Money>,
    pub combined_limit: Option<Money>,
    pub match_first_bps: u32,
    pub match_first_cap_bps: u32,
    pub match_second_bps: u32,
    pub match_second_cap_bps: u32,
    pub employer_cash: Money,
    pub employer_stock: Money,
    pub frequency: Frequency,
    pub conservative_bps: i32,
    pub moderate_bps: i32,
    pub optimistic_bps: i32,
    pub inflation_bps: u32,
    pub initial_balance: Option<Money>,
    pub employer_balance: Money,
    pub vested_bps: u32,
    pub vest_after_years: u32,
    pub graded_vesting: bool,
    #[serde(default)]
    pub target_allocation: Vec<Band>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Projection {
    pub starting_balance: String,
    pub salary_used: String,
    pub first_year_employee: String,
    pub first_year_employer: String,
    pub conservative: Vec<ProjectionPoint>,
    pub moderate: Vec<ProjectionPoint>,
    pub optimistic: Vec<ProjectionPoint>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionPoint {
    pub age: u32,
    pub balance: String,
    pub real_balance: String,
    pub vested_balance: String,
}

impl Plan {
    pub fn validate(&self) -> Result<(), String> {
        validate_bands(&self.target_allocation)?;
        if !(16..=95).contains(&self.current_age)
            || !(self.current_age + 1..=100).contains(&self.retirement_age)
        {
            return Err(
                "Set a current age from 16 to 95 and a later retirement age up to 100.".into(),
            );
        }
        if !(0..=2000).contains(&self.salary_growth_bps)
            || self.inflation_bps > 2000
            || ![
                self.conservative_bps,
                self.moderate_bps,
                self.optimistic_bps,
            ]
            .iter()
            .all(|v| (-5000..=3000).contains(v))
            || self.conservative_bps > self.moderate_bps
            || self.moderate_bps > self.optimistic_bps
        {
            return Err("Use ordered annual returns from −50% to 30%, and salary growth and inflation from 0% to 20%.".into());
        }
        if self.employee_bps > 10_000
            || self.match_first_cap_bps > 10_000
            || self.match_second_cap_bps > 10_000
            || self.match_first_cap_bps + self.match_second_cap_bps > 10_000
            || self.match_first_bps > 100_000
            || self.match_second_bps > 100_000
            || self.vested_bps > 10_000
            || self.vest_after_years > 30
        {
            return Err(
                "Check the employee rate, match thresholds, match rates, and vesting assumptions."
                    .into(),
            );
        }
        Ok(())
    }

    fn contributions(&self, salary: i128, employee_delta: i128) -> (i128, i128) {
        let employee = (round(salary * i128::from(self.employee_bps), 10_000)
            + i128::from(self.employee_fixed.0)
            + employee_delta)
            .max(0);
        let employee = self
            .employee_limit
            .map_or(employee, |cap| employee.min(i128::from(cap.0)));
        let employee = self
            .combined_limit
            .map_or(employee, |cap| employee.min(i128::from(cap.0)));
        let first = employee.min(round(salary * i128::from(self.match_first_cap_bps), 10_000));
        let second = (employee - first).min(round(
            salary * i128::from(self.match_second_cap_bps),
            10_000,
        ));
        let matched = round(
            first * i128::from(self.match_first_bps) + second * i128::from(self.match_second_bps),
            10_000,
        );
        let employer =
            matched + i128::from(self.employer_cash.0) + i128::from(self.employer_stock.0);
        let employer = self
            .combined_limit
            .map_or(employer, |cap| employer.min(i128::from(cap.0) - employee));
        (employee, employer)
    }

    pub fn project(
        &self,
        current: Option<i128>,
        salary: Option<i128>,
    ) -> Result<Option<Projection>, String> {
        self.project_with_change(current, salary, 0)
    }

    pub(crate) fn project_with_change(
        &self,
        current: Option<i128>,
        salary: Option<i128>,
        employee_delta: i128,
    ) -> Result<Option<Projection>, String> {
        self.validate()?;
        let Some(start) = self
            .initial_balance
            .map(|value| i128::from(value.0))
            .or(current)
        else {
            return Ok(None);
        };
        let Some(salary) = self.salary.map(|value| i128::from(value.0)).or(salary) else {
            return Ok(None);
        };
        let employer_balance = i128::from(self.employer_balance.0);
        if employer_balance > start {
            return Err(
                "The current employer-funded portion cannot be greater than the starting balance."
                    .into(),
            );
        }
        let (employee, employer) = self.contributions(salary, employee_delta);
        Ok(Some(Projection {
            starting_balance: start.to_string(),
            salary_used: salary.to_string(),
            first_year_employee: employee.to_string(),
            first_year_employer: employer.to_string(),
            conservative: self.run(start, salary, self.conservative_bps, employee_delta)?,
            moderate: self.run(start, salary, self.moderate_bps, employee_delta)?,
            optimistic: self.run(start, salary, self.optimistic_bps, employee_delta)?,
        }))
    }

    fn run(
        &self,
        opening_balance: i128,
        opening_salary: i128,
        annual_bps: i32,
        employee_delta: i128,
    ) -> Result<Vec<ProjectionPoint>, String> {
        let mut employer_balance = i128::from(self.employer_balance.0);
        let mut employee_balance = opening_balance - employer_balance;
        let mut salary = opening_salary;
        let mut inflation = 100_000_000i128;
        let periods = self.frequency.annual_count();
        let mut result = Vec::new();
        for year in 1..=self.retirement_age - self.current_age {
            let (employee, employer) = self.contributions(salary, employee_delta);
            for period in 1..=periods {
                let grow = |balance: i128| -> Result<i128, String> {
                    Ok(balance
                        + round(
                            balance
                                .checked_mul(i128::from(annual_bps))
                                .ok_or("The retirement forecast exceeds the supported amount.")?,
                            10_000 * periods,
                        ))
                };
                let part =
                    |total| round(total * period, periods) - round(total * (period - 1), periods);
                employee_balance = grow(employee_balance)? + part(employee);
                employer_balance = grow(employer_balance)? + part(employer);
            }
            salary = round(salary * i128::from(10_000 + self.salary_growth_bps), 10_000);
            inflation = round(inflation * i128::from(10_000 + self.inflation_bps), 10_000);
            let initial_vest = i128::from(self.vested_bps);
            let vested_share = if self.vest_after_years == 0 || year >= self.vest_after_years {
                10_000
            } else if self.graded_vesting {
                initial_vest
                    + round(
                        (10_000 - initial_vest) * i128::from(year),
                        i128::from(self.vest_after_years),
                    )
            } else {
                initial_vest
            };
            let balance = employee_balance + employer_balance;
            let real = round(
                balance
                    .checked_mul(100_000_000)
                    .ok_or("The retirement forecast exceeds the supported amount.")?,
                inflation,
            );
            let vested = employee_balance + round(employer_balance * vested_share, 10_000);
            result.push(ProjectionPoint {
                age: self.current_age + year,
                balance: balance.to_string(),
                real_balance: real.to_string(),
                vested_balance: vested.to_string(),
            });
        }
        Ok(result)
    }
}
