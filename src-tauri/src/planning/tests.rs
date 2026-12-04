use super::*;
use crate::finance::amounts::{Frequency, Recurrence};
use crate::finance::payroll::Filing;
use crate::wealth::{ledger::Price, pricing::Mark};
use funding::{AllocationAmount, Bucket, Currency, ExchangeRate, PlanFunding, TripCosts};
use scenarios::SignedMoney;
use serde_json::json;
use timeline::{Direction, Kind};

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn schedule(start: NaiveDate) -> Recurrence {
    Recurrence {
        first_due: Date(start),
        frequency: Frequency::Biweekly,
        second_day: None,
    }
}

fn goal(today: NaiveDate) -> Goal {
    Goal {
        name: "Synthetic emergency fund".into(),
        target: Money(200_000),
        deadline: Date(today + Days::new(28)),
        account_id: None,
        funding: PlanFunding {
            saved: Money(50_000),
            priority: Priority::Essential,
            contribution: Money(50_000),
            schedule: schedule(today),
        },
    }
}

fn trip(today: NaiveDate) -> Trip {
    Trip {
        name: "Synthetic Tokyo trip".into(),
        destination: "Tokyo".into(),
        departure: "Denver".into(),
        leave: Date(today + Days::new(28)),
        return_on: Date(today + Days::new(33)),
        travelers: 2,
        currency: Currency::Jpy,
        other_currency: None,
        other_decimals: None,
        exchange: Some(ExchangeRate {
            usd_rate_units: Money(650_000),
            as_of: Date(today),
            source: "https://example.com/synthetic-rate".into(),
        }),
        family_lodging: true,
        costs: TripCosts {
            flights: Money(110_000),
            lodging: Money(0),
            food: Money(20_000),
            transportation: Money(5000),
            activities: Money(4000),
            insurance: Money(2000),
            miscellaneous: Money(4000),
            emergency: Money(5000),
        },
        funding: PlanFunding {
            saved: Money(25_000),
            priority: Priority::Normal,
            contribution: Money(10_000),
            schedule: schedule(today),
        },
        assumptions: "Synthetic test fixture for a six-day trip.".into(),
        source_url: Some("https://example.com/synthetic-costs".into()),
        source_date: Some(Date(today)),
    }
}

fn purchase(today: NaiveDate) -> Purchase {
    Purchase {
        name: "Synthetic laptop".into(),
        date: Date(today),
        price: Money(150_000),
        down: Money(50_000),
        apr_bps: 1200,
        term_months: 2,
        upfront_fees: Money(2000),
        running_monthly: Money(1000),
        retained_value: Money(100_000),
    }
}

fn tax() -> TaxDraft {
    TaxDraft {
        name: "Synthetic 2026 tax estimate".into(),
        year: 2026,
        filing: Filing::Single,
        jurisdiction: "CO".into(),
        ordinary_income: Money(9_600_000),
        pretax_adjustments: Money(0),
        deduction_override: None,
        nonrefundable_credits: Money(50_000),
        other_federal_tax: Money(13_000),
        federal_withheld: Money(1_100_000),
        estimated_payments: Money(50_000),
        state_liability: Some(Money(200_000)),
        state_paid: Some(Money(210_000)),
    }
}

fn scenario() -> Scenario {
    Scenario {
        name: "Synthetic purchase and payoff".into(),
        salary: None,
        traditional_401k: None,
        monthly_change: SignedMoney(10_000),
        immediate_spend: Money(0),
        purchase_ids: Vec::new(),
        trip_ids: Vec::new(),
        payoff_loan_ids: Vec::new(),
        retirement_account: None,
        years: 1,
        annual_growth_bps: 0,
    }
}

pub fn seed(workspace: &Workspace, today: NaiveDate) {
    change(
        workspace,
        Change::Goal {
            id: None,
            data: goal(today),
        },
    )
    .unwrap();
    change(
        workspace,
        Change::Trip {
            id: None,
            data: trip(today),
        },
    )
    .unwrap();
    change(
        workspace,
        Change::Allocation {
            id: None,
            data: Allocation {
                name: "Synthetic savings allocation".into(),
                bucket: Bucket::Goals,
                amount: AllocationAmount::Percent { bps: 2500 },
            },
        },
    )
    .unwrap();
    let loaded = change(
        workspace,
        Change::Purchase {
            id: None,
            data: purchase(today + Days::new(3)),
        },
    )
    .unwrap();
    let mut input = scenario();
    input.purchase_ids.push(loaded.purchases[0].id.clone());
    change(
        workspace,
        Change::Scenario {
            id: None,
            data: input,
        },
    )
    .unwrap();
    change(
        workspace,
        Change::Tax {
            id: None,
            data: tax(),
        },
    )
    .unwrap();
    change(
        workspace,
        Change::Milestone {
            id: None,
            data: Milestone {
                name: "Synthetic review date".into(),
                date: Date(today + Days::new(1)),
            },
        },
    )
    .unwrap();
    change(
        workspace,
        Change::MarketAlert {
            id: None,
            data: MarketAlert {
                symbol: "SYNTH".into(),
                direction: Direction::AtOrAbove,
                threshold: Price(125_000_000),
            },
        },
    )
    .unwrap();
}

#[test]
fn goal_deadlines_count_actual_paychecks_and_leave_saved_amounts_alone() {
    let today = day("2026-12-04");
    let goal = goal(today);
    let result = funding::progress(
        &goal.funding,
        i128::from(goal.target.0),
        goal.deadline,
        Some(schedule(today)),
        today,
    );
    assert_eq!(result.remaining, "150000");
    assert_eq!(result.required_per_paycheck.as_deref(), Some("50000"));
    assert_eq!(result.completion.as_deref(), Some("2027-01-01"));
    assert_eq!(result.status, "onTrack");
    assert_eq!(result.percent_bps, 2500);
    let later = funding::progress(
        &goal.funding,
        i128::from(goal.target.0),
        goal.deadline,
        Some(schedule(today)),
        today + Days::new(15),
    );
    assert_eq!(later.remaining, "150000");
    assert_eq!(later.required_per_paycheck.as_deref(), Some("150000"));
    assert_eq!(later.status, "short");
}

#[test]
fn vacation_budget_converts_minor_units_and_preserves_unknown_fx() {
    let today = day("2026-12-04");
    let mut test = trip(today);
    assert!(test.validate(today).is_ok());
    assert_eq!(test.days(), 6);
    assert_eq!(test.budget(), (150_000, Some(97_500)));
    test.exchange = None;
    assert_eq!(test.budget(), (150_000, None));
    test.currency = Currency::Eur;
    test.exchange = Some(ExchangeRate {
        usd_rate_units: Money(110_050_000),
        as_of: Date(today),
        source: "https://example.com/rate".into(),
    });
    assert_eq!(test.budget(), (150_000, Some(165_075)));
    test.costs.lodging = Money(1);
    assert!(test.validate(today).unwrap_err().contains("zero lodging"));
}

#[test]
fn purchase_financing_pays_rounding_remainder_and_preserves_month_end() {
    let mut plan = purchase(day("2027-01-31"));
    let result = plan.estimate().unwrap();
    assert_eq!(result.amount_financed, "100000");
    assert_eq!(result.monthly_payment, "50751");
    assert_eq!(result.interest, "1502");
    assert_eq!(result.total_spend, "153502");
    assert_eq!(result.schedule[0].date, "2027-02-28");
    assert_eq!(result.schedule[1].date, "2027-03-31");
    assert_eq!(result.schedule[0].principal, "49751");
    assert_eq!(result.schedule[1].principal, "50249");
    plan.price = Money(10_000);
    plan.down = Money(0);
    plan.apr_bps = 0;
    plan.term_months = 3;
    let zero = plan.estimate().unwrap();
    assert_eq!(
        zero.schedule
            .iter()
            .map(|item| item.amount.as_str())
            .collect::<Vec<_>>(),
        ["3334", "3334", "3332"]
    );
}

#[test]
fn tax_liability_withholding_and_state_overpayment_are_separate() {
    let result = serde_json::to_value(tax().estimate().unwrap()).unwrap();
    assert_eq!(
        result,
        json!({ "deduction": "1610000", "taxableIncome": "7990000", "incomeTaxBeforeCredits": "1229000",
        "federalLiability": "1192000", "federalPaid": "1150000", "federalBalance": "42000", "stateBalance": "-10000" })
    );
    let mut invalid = tax();
    invalid.year = 2028;
    assert!(invalid.estimate().is_err());
}

#[test]
fn scenario_combines_purchase_and_payoff_without_changing_confirmed_balances() {
    let directory = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(&directory.path().join("workspace.sqlite")).unwrap();
    let today = Local::now().date_naive();
    let finance = finance::tests::seed(&workspace, today);
    let result = change(
        &workspace,
        Change::Purchase {
            id: None,
            data: purchase(today),
        },
    )
    .unwrap();
    let mut plan = scenario();
    plan.purchase_ids.push(result.purchases[0].id.clone());
    plan.payoff_loan_ids.push(
        finance
            .loans
            .iter()
            .find(|record| record.data.outstanding())
            .unwrap()
            .id
            .clone(),
    );
    let before = serde_json::to_value(finance::load(&workspace).unwrap()).unwrap();
    let result = super::scenario(&workspace, &Prices::new(), &plan).unwrap();
    assert_eq!(result.recurring_monthly_cash.as_deref(), Some("374632"));
    assert_eq!(result.assets_after.as_deref(), Some("8848000"));
    assert_eq!(result.debt_after.as_deref(), Some("100000"));
    assert_eq!(result.net_worth_after.as_deref(), Some("8748000"));
    assert_eq!(result.expected_one_time, "1252000");
    assert_eq!(result.history.last().unwrap().debt, "0");
    assert_eq!(
        serde_json::to_value(finance::load(&workspace).unwrap()).unwrap(),
        before
    );
}

#[test]
fn planning_roundtrip_populates_overview_calendar_and_inbox_from_synthetic_records() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("workspace.sqlite");
    let workspace = Workspace::open(&path).unwrap();
    let today = Local::now().date_naive();
    finance::tests::seed(&workspace, today);
    seed(&workspace, today);
    let loaded = load(&workspace).unwrap();
    assert_eq!(loaded.summary.goal_saved.as_deref(), Some("50000"));
    assert_eq!(loaded.summary.trip_budget.as_deref(), Some("97500"));
    assert_eq!(loaded.summary.planned_monthly, "130000");
    assert_eq!(loaded.summary.cash_after_funding.as_deref(), Some("276383"));
    assert_eq!(loaded.allocation.available.as_deref(), Some("187561"));
    assert_eq!(loaded.allocation.assigned, "46890");
    let expected_expense = loaded.emergency_expenses[0].id.clone();
    let reserve =
        super::emergency(&workspace, 6, vec![expected_expense], true, Money(20_000)).unwrap();
    assert_eq!(reserve.monthly, "200000");
    assert_eq!(reserve.target, "1200000");
    let events = calendar(&workspace, Date(today)).unwrap();
    assert!(events
        .iter()
        .any(|event| event.kind == Kind::Paycheck && event.date == today.to_string()));
    assert!(events
        .iter()
        .any(|event| event.kind == Kind::Savings && event.date == today.to_string()));
    let mut prices = Prices::new();
    prices
        .entry(("SYNTH".to_owned(), false))
        .or_default()
        .insert(
            today,
            Mark {
                date: today,
                price: Price(130_000_000),
                retrieved_at: Some(format!("{today}T22:00:00Z")),
            },
        );
    let inbox = inbox(&workspace, &prices).unwrap();
    assert!(!inbox.desktop_alerts);
    assert!(inbox.pending.is_empty());
    let event_id = inbox
        .events
        .iter()
        .find(|event| event.kind == Kind::Market)
        .unwrap()
        .id
        .clone();
    acknowledge(&workspace, vec![event_id.clone()], false).unwrap();
    drop(workspace);
    let reopened = Workspace::open(&path).unwrap();
    let after = super::inbox(&reopened, &prices).unwrap();
    assert!(!after.events.iter().any(|event| event.id == event_id));
    let overview = serde_json::to_value(crate::dashboard::load(&reopened).unwrap()).unwrap();
    assert_eq!(overview["planning"]["goalCount"], 1);
    assert_eq!(overview["planning"]["tripBudget"], "97500");
    assert_eq!(overview["finances"]["balance"]["assetsMinor"], "10000000");
}

#[test]
fn migrating_schema_five_keeps_existing_investment_rows() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("workspace.sqlite");
    {
        let mut legacy = Connection::open(&path).unwrap();
        crate::workspace::migrate(&mut legacy, 5).unwrap();
        legacy
            .execute("INSERT INTO investment_watchlist VALUES ('SYNTH')", [])
            .unwrap();
        legacy
            .execute(
                "INSERT INTO investment_manual_prices VALUES ('SYNTH','2025-05-12',123000000)",
                [],
            )
            .unwrap();
    }
    let workspace = Workspace::open(&path).unwrap();
    change(
        &workspace,
        Change::Milestone {
            id: None,
            data: Milestone {
                name: "Synthetic new milestone".into(),
                date: Date(day("2027-01-05")),
            },
        },
    )
    .unwrap();
    let loaded = crate::wealth::load(&workspace, Prices::new()).unwrap();
    let record = loaded
        .securities
        .iter()
        .find(|record| record.symbol == "SYNTH")
        .unwrap();
    assert!(record.tracked);
    assert_eq!(
        serde_json::to_value(record.quote.as_ref().unwrap()).unwrap()["price"],
        "123000000"
    );
    let conn = workspace.connection.lock().unwrap();
    crate::workspace::validate_snapshot(&conn).unwrap();
}
