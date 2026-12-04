use super::amounts::{name, round, Money, Recurrence};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub const STATES: &str = "AL AK AZ AR CA CO CT DE DC FL GA HI ID IL IN IA KS KY LA ME MD MA MI MN MS MO MT NE NV NH NJ NM NY NC ND OH OK OR PA RI SC SD TN TX UT VT VA WA WV WI WY";

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Filing {
    Single,
    Joint,
    Separate,
    HeadOfHousehold,
    SurvivingSpouse,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IncomeSource {
    pub name: String,
    pub annual: Money,
    pub employee_wages: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Income {
    pub name: String,
    pub salary: Money,
    pub bonus: Money,
    pub additional: Vec<IncomeSource>,
    pub schedule: Recurrence,
    pub state: String,
    pub filing: Filing,
    pub tax_year: u16,
    pub state_withholding_annual: Option<Money>,
    pub federal_withholding_annual: Option<Money>,
    pub actual_take_home: Option<Money>,
    pub traditional: Money,
    pub roth: Money,
    pub health: Money,
    pub dental_vision: Money,
    pub hsa: Money,
    pub other_cafeteria: Money,
    pub other_pretax: Money,
    pub other_posttax: Money,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Paycheck {
    annual_gross: String,
    gross_per_check: String,
    federal_liability: String,
    federal_withholding_annual: Option<Money>,
    state_withholding_annual: Option<Money>,
    social_security: String,
    medicare: String,
    additional_medicare: String,
    deductions: String,
    pub estimated_take_home: String,
    pub effective_take_home: String,
    pub monthly_take_home: String,
    annual_take_home: String,
    next_payday: String,
    pub state_amount_missing: bool,
    used_actual_take_home: bool,
}

struct TaxRules {
    deduction: i128,
    thresholds: [i128; 6],
    wage_base: i128,
}

fn tax_rules(year: u16, filing: Filing) -> Result<TaxRules, String> {
    let (single, head, joint, separate_top, standard, wage_base) = match year {
        2025 => (
            [11_925, 48_475, 103_350, 197_300, 250_525, 626_350],
            [17_000, 64_850, 103_350, 197_300, 250_500, 626_350],
            [23_850, 96_950, 206_700, 394_600, 501_050, 751_600],
            375_800,
            [15_750, 23_625, 31_500],
            176_100,
        ),
        2026 => (
            [12_400, 50_400, 105_700, 201_775, 256_225, 640_600],
            [17_700, 67_450, 105_700, 201_750, 256_200, 640_600],
            [24_800, 100_800, 211_400, 403_550, 512_450, 768_700],
            384_350,
            [16_100, 24_150, 32_200],
            184_500,
        ),
        2027 => (
            [12_800, 52_025, 109_125, 208_325, 264_550, 661_375],
            [18_250, 69_650, 109_100, 208_300, 264_550, 661_350],
            [25_600, 104_050, 218_250, 416_650, 529_100, 793_650],
            396_825,
            [16_600, 24_925, 33_200],
            192_300,
        ),
        _ => return Err("Choose a supported tax year from 2025 through 2027.".into()),
    };
    let (thresholds, deduction) = match filing {
        Filing::Single => (single, standard[0]),
        Filing::Separate => {
            let mut brackets = single;
            brackets[5] = separate_top;
            (brackets, standard[0])
        }
        Filing::HeadOfHousehold => (head, standard[1]),
        Filing::Joint | Filing::SurvivingSpouse => (joint, standard[2]),
    };
    Ok(TaxRules {
        deduction: deduction * 100,
        thresholds: thresholds.map(|v| v * 100),
        wage_base: wage_base * 100,
    })
}

fn federal(taxable: i128, rules: &TaxRules) -> i128 {
    let mut floor = 0;
    let mut numerator = 0;
    for (ceiling, rate) in rules
        .thresholds
        .into_iter()
        .chain([i128::MAX])
        .zip([10, 12, 22, 24, 32, 35, 37])
    {
        numerator += (taxable.min(ceiling) - floor).max(0) * rate;
        floor = ceiling;
    }
    round(numerator, 100)
}

pub(crate) fn federal_income_estimate(
    year: u16,
    filing: Filing,
    ordinary: i128,
    adjustment: i128,
    deduction: Option<Money>,
) -> Result<(i128, i128, i128), String> {
    let rules = tax_rules(year, filing)?;
    let selected = deduction.map_or(rules.deduction, |amount| i128::from(amount.0));
    let taxable = (ordinary - adjustment - selected).max(0);
    Ok((selected, taxable, federal(taxable, &rules)))
}

struct Tax {
    federal: i128,
    social: i128,
    medicare: i128,
    additional: i128,
}

impl Tax {
    fn payroll_total(&self) -> i128 {
        self.social + self.medicare + self.additional
    }
}

impl Income {
    pub fn estimate(&self, today: NaiveDate) -> Result<Paycheck, String> {
        name(&self.name)?;
        self.schedule.validate()?;
        if !STATES
            .split_ascii_whitespace()
            .any(|state| state == self.state)
        {
            return Err("Choose a US state or the District of Columbia.".into());
        }
        if self.additional.len() > 100 {
            return Err("Use up to 100 additional income sources per profile.".into());
        }
        let mut wages = i128::from(self.salary.0) + i128::from(self.bonus.0);
        let mut other = 0;
        for source in &self.additional {
            name(&source.name)?;
            if source.employee_wages {
                wages += i128::from(source.annual.0);
            } else {
                other += i128::from(source.annual.0);
            }
        }
        let rules = tax_rules(self.tax_year, self.filing)?;
        let salary = i128::from(self.salary.0);
        let cafeteria = [
            self.health,
            self.dental_vision,
            self.hsa,
            self.other_cafeteria,
        ]
        .iter()
        .map(|v| i128::from(v.0))
        .sum::<i128>();
        let income_only = i128::from(self.traditional.0) + i128::from(self.other_pretax.0);
        let deductions =
            cafeteria + income_only + i128::from(self.roth.0) + i128::from(self.other_posttax.0);
        if deductions > salary + i128::from(self.bonus.0) {
            return Err("Annual payroll deductions cannot exceed salary plus bonus.".into());
        }
        let threshold = match self.filing {
            Filing::Joint => 25_000_000,
            Filing::Separate => 12_500_000,
            _ => 20_000_000,
        };
        let tax = |employee_wages: i128, other_income: i128| {
            let fica_wages = (employee_wages - cafeteria).max(0);
            Tax {
                federal: federal(
                    ((employee_wages - cafeteria - income_only).max(0) + other_income
                        - rules.deduction)
                        .max(0),
                    &rules,
                ),
                social: round(fica_wages.min(rules.wage_base) * 620, 10_000),
                medicare: round(fica_wages * 145, 10_000),
                additional: round((fica_wages - threshold).max(0) * 90, 10_000),
            }
        };
        let gross = wages + other;
        let annual_tax = tax(wages, other);
        let state = i128::from(self.state_withholding_annual.unwrap_or_default().0);
        let regular_share = |amount| {
            if gross > 0 {
                round(amount * salary, gross)
            } else {
                amount
            }
        };
        let regular_tax = tax(salary, 0);
        let annual_federal = self
            .federal_withholding_annual
            .map_or(annual_tax.federal, |amount| i128::from(amount.0));
        let regular_federal = self
            .federal_withholding_annual
            .map_or(regular_tax.federal, |amount| {
                regular_share(i128::from(amount.0))
            });
        let annual_estimate =
            gross - deductions - annual_tax.payroll_total() - annual_federal - state;
        let regular_net = salary
            - deductions
            - regular_tax.payroll_total()
            - regular_federal
            - regular_share(state);
        let count = self.schedule.frequency.annual_count();
        let gross_check = round(salary, count);
        let estimated_check = round(regular_net, count);
        if self
            .actual_take_home
            .is_some_and(|net| i128::from(net.0) > gross_check)
        {
            return Err(
                "Actual regular take-home cannot exceed gross regular pay per check.".into(),
            );
        }
        let annual_net = self.actual_take_home.map_or(annual_estimate, |actual| {
            annual_estimate - regular_net + i128::from(actual.0) * count
        });
        Ok(Paycheck {
            annual_gross: gross.to_string(),
            gross_per_check: gross_check.to_string(),
            federal_liability: annual_tax.federal.to_string(),
            federal_withholding_annual: self.federal_withholding_annual,
            state_withholding_annual: self.state_withholding_annual,
            social_security: annual_tax.social.to_string(),
            medicare: annual_tax.medicare.to_string(),
            additional_medicare: annual_tax.additional.to_string(),
            deductions: deductions.to_string(),
            estimated_take_home: estimated_check.to_string(),
            effective_take_home: self
                .actual_take_home
                .map_or(estimated_check, |amount| i128::from(amount.0))
                .to_string(),
            monthly_take_home: round(annual_net, 12).to_string(),
            annual_take_home: annual_net.to_string(),
            next_payday: self.schedule.next(today).to_string(),
            state_amount_missing: self.state_withholding_annual.is_none(),
            used_actual_take_home: self.actual_take_home.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verified_bracket_boundaries_and_filing_statuses() {
        for (year, filing, taxable, expected) in [
            (2025, Filing::Single, 4_847_500, 557_850),
            (2026, Filing::HeadOfHousehold, 10_570_000, 1_615_500),
            (2026, Filing::Separate, 38_435_000, 10_329_175),
            (2027, Filing::SurvivingSpouse, 21_825_000, 3_709_800),
            (2027, Filing::Separate, 39_682_601, 10_664_562),
        ] {
            assert_eq!(
                federal(taxable, &tax_rules(year, filing).unwrap()),
                expected
            );
        }
        assert!(tax_rules(2028, Filing::Single).is_err());
    }
}
