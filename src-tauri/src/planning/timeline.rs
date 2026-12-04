use super::{funding::PlanFunding, PlanningRecords};
use crate::{
    finance::{
        self,
        amounts::{name, Date, Recurrence},
    },
    wealth::{
        ledger::{ticker, Price},
        pricing::Prices,
    },
};
use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Milestone {
    pub name: String,
    pub date: Date,
}

impl Milestone {
    pub fn validate(&self) -> Result<(), String> {
        name(&self.name)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    AtOrAbove,
    AtOrBelow,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MarketAlert {
    pub symbol: String,
    pub direction: Direction,
    pub threshold: Price,
}

impl MarketAlert {
    pub fn normalize(&mut self) -> Result<(), String> {
        self.symbol = ticker(&self.symbol)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Paycheck,
    Bill,
    Loan,
    Savings,
    GoalDeadline,
    Vacation,
    VacationDeadline,
    Purchase,
    Milestone,
    Market,
}

impl Kind {
    fn id(self) -> &'static str {
        match self {
            Self::Paycheck => "paycheck",
            Self::Bill => "bill",
            Self::Loan => "loan",
            Self::Savings => "savings",
            Self::GoalDeadline => "goal",
            Self::Vacation => "vacation",
            Self::VacationDeadline => "departure",
            Self::Purchase => "purchase",
            Self::Milestone => "milestone",
            Self::Market => "market",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    pub date: String,
    pub kind: Kind,
    pub name: String,
    pub amount: Option<String>,
}

fn entry(id: &str, date: NaiveDate, kind: Kind, name: &str, amount: Option<String>) -> Event {
    Event {
        id: format!("{}:{id}:{date}", kind.id()),
        date: date.to_string(),
        kind,
        name: name.into(),
        amount,
    }
}

fn scheduled(
    schedule: Recurrence,
    start: NaiveDate,
    end: NaiveDate,
) -> impl Iterator<Item = NaiveDate> {
    let index = schedule.first_index(start);
    (index..)
        .map(move |index| schedule.occurrence(index))
        .take_while(move |date| *date < end)
}

pub fn active_pay(finance: &finance::FinanceData) -> Option<&finance::payroll::Income> {
    finance
        .incomes
        .iter()
        .find(|income| Some(&income.id) == finance.active_income.as_ref())
        .map(|record| &record.data)
}

pub fn calendar(
    records: &PlanningRecords,
    finance: &finance::FinanceData,
    today: NaiveDate,
    first: NaiveDate,
    end: NaiveDate,
) -> Vec<Event> {
    let mut events = Vec::new();
    if let (Some(profile), Some(pay)) = (active_pay(finance), &finance.summary.paycheck) {
        for date in scheduled(profile.schedule, first, end) {
            events.push(entry(
                "active",
                date,
                Kind::Paycheck,
                &profile.name,
                Some(pay.effective_take_home.clone()),
            ));
        }
    }
    for expense in &finance.expenses {
        let record = &expense.data;
        let start = record.start.map_or(first, |start| first.max(start.0));
        let finish = record
            .end
            .map_or(end, |last| end.min(last.0 + Days::new(1)));
        for date in scheduled(record.schedule, start, finish) {
            events.push(entry(
                &expense.id,
                date,
                Kind::Bill,
                &record.name,
                Some(record.amount.into()),
            ));
        }
    }
    for item in finance
        .loans
        .iter()
        .filter(|record| record.data.outstanding())
    {
        for date in scheduled(item.data.schedule, first, end) {
            events.push(entry(
                &item.id,
                date,
                Kind::Loan,
                &item.data.name,
                Some(item.data.payment.into()),
            ));
        }
    }
    let within = |date: Date| (first..end).contains(&date.0);
    let mut contributions =
        |id: &str, name: &str, target: i128, funding: &PlanFunding, due: Date, kind: Kind| {
            if funding.contribution.0 == 0 || target <= i128::from(funding.saved.0) {
                return;
            }
            let start = first.max(today);
            let finish = end.min(due.0 + Days::new(1));
            let before = funding
                .schedule
                .first_index(start)
                .saturating_sub(funding.schedule.first_index(today));
            let mut left = target
                - i128::from(funding.saved.0)
                - i128::from(before) * i128::from(funding.contribution.0);
            for date in scheduled(funding.schedule, start, finish) {
                if left <= 0 {
                    break;
                }
                let amount = left.min(i128::from(funding.contribution.0));
                left -= amount;
                events.push(entry(id, date, kind, name, Some(amount.to_string())));
            }
        };
    for goal in &records.goals {
        let data = &goal.data;
        contributions(
            &goal.id,
            &data.name,
            i128::from(data.target.0),
            &data.funding,
            data.deadline,
            Kind::Savings,
        );
    }
    for trip in &records.trips {
        let data = &trip.data;
        if let Some(target) = data.budget().1 {
            contributions(
                &trip.id,
                &data.name,
                target,
                &data.funding,
                data.leave,
                Kind::Vacation,
            );
        }
    }
    for goal in &records.goals {
        let data = &goal.data;
        if within(data.deadline) && data.funding.saved.0 < data.target.0 {
            events.push(entry(
                &goal.id,
                data.deadline.0,
                Kind::GoalDeadline,
                &data.name,
                Some((data.target.0 - data.funding.saved.0).to_string()),
            ));
        }
    }
    for trip in &records.trips {
        let data = &trip.data;
        if within(data.leave) {
            events.push(entry(
                &trip.id,
                data.leave.0,
                Kind::VacationDeadline,
                &data.name,
                data.budget().1.map(|value| value.to_string()),
            ));
        }
    }
    for purchase in &records.purchases {
        let data = &purchase.data;
        if within(data.date) {
            let upfront = i128::from(data.down.0) + i128::from(data.upfront_fees.0);
            events.push(entry(
                &purchase.id,
                data.date.0,
                Kind::Purchase,
                &data.name,
                Some(upfront.to_string()),
            ));
        }
        if let Ok(estimate) = data.estimate() {
            for payment in estimate.schedule {
                if let Ok(date) = payment.date.parse::<NaiveDate>() {
                    if (first..end).contains(&date) {
                        events.push(entry(
                            &purchase.id,
                            date,
                            Kind::Purchase,
                            &data.name,
                            Some(payment.amount),
                        ));
                    }
                }
            }
        }
    }
    for marker in &records.milestones {
        let data = &marker.data;
        if within(data.date) {
            events.push(entry(
                &marker.id,
                data.date.0,
                Kind::Milestone,
                &data.name,
                None,
            ));
        }
    }
    events
        .sort_by(|a, b| (&a.date, a.kind, &a.name, &a.id).cmp(&(&b.date, b.kind, &b.name, &b.id)));
    events
}

pub fn alerts(
    records: &PlanningRecords,
    finance: &finance::FinanceData,
    prices: &Prices,
    today: NaiveDate,
) -> Vec<Event> {
    let mut events = calendar(records, finance, today, today, today + Days::new(8));
    events.retain(|event| {
        matches!(
            event.kind,
            Kind::Bill
                | Kind::Loan
                | Kind::GoalDeadline
                | Kind::VacationDeadline
                | Kind::Purchase
                | Kind::Milestone
        )
    });
    for alert in &records.market_alerts {
        let data = &alert.data;
        let Some((date, point)) = prices
            .get(&(data.symbol.clone(), false))
            .and_then(|series| series.range(..=today).next_back())
        else {
            continue;
        };
        if point.stale(today) {
            continue;
        }
        let hit = match data.direction {
            Direction::AtOrAbove => point.price.0 >= data.threshold.0,
            Direction::AtOrBelow => point.price.0 <= data.threshold.0,
        };
        if hit {
            events.push(entry(&alert.id, *date, Kind::Market, &data.symbol, None));
        }
    }
    events
}
