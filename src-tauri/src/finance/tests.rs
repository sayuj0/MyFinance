use super::*;
use amounts::Frequency;
use debt::{InterestMethod, LoanCategory};
use payroll::Filing;

fn date(value: &str) -> NaiveDate {
    value.parse().unwrap()
}

fn recurring(first_due: NaiveDate, frequency: Frequency) -> Recurrence {
    Recurrence {
        first_due: Date(first_due),
        frequency,
        second_day: None,
    }
}

fn income(day: NaiveDate) -> Income {
    Income {
        name: "Synthetic salary".into(),
        salary: Money(9_600_000),
        bonus: Money(0),
        additional: vec![],
        schedule: recurring(day, Frequency::Biweekly),
        state: "CO".into(),
        filing: Filing::Single,
        tax_year: 2026,
        state_withholding_annual: Some(Money(360_000)),
        federal_withholding_annual: None,
        actual_take_home: None,
        traditional: Money(0),
        roth: Money(0),
        health: Money(0),
        dental_vision: Money(0),
        hsa: Money(0),
        other_cafeteria: Money(0),
        other_pretax: Money(0),
        other_posttax: Money(0),
    }
}

fn loan(day: NaiveDate) -> Loan {
    Loan {
        name: "Synthetic auto loan".into(),
        category: LoanCategory::Auto,
        original: Money(1_500_000),
        balance: Money(1_200_000),
        balance_date: Date(day),
        apr_basis_points: 500,
        variable: false,
        interest_method: InterestMethod::Periodic,
        start: Date(day),
        term_months: 60,
        payment: Money(30_000),
        schedule: recurring(day, Frequency::Monthly),
        extra: Money(10_000),
        lender: String::new(),
        account_id: None,
        planned: false,
    }
}

pub fn seed(workspace: &Workspace, day: NaiveDate) -> FinanceData {
    let change = |change| apply_at(workspace, change, day).unwrap();
    change(Change::SaveIncome {
        id: None,
        data: income(day),
    });
    change(Change::SaveExpense {
        id: None,
        data: Expense {
            name: "Synthetic rent".into(),
            amount: Money(150_000),
            category: ExpenseCategory::Housing,
            schedule: recurring(day, Frequency::Monthly),
            start: None,
            end: None,
        },
    });
    change(Change::SetDiscretionary {
        amount: Money(20_000),
    });
    for (label, category, amount, provenance) in [
        (
            "Synthetic cash",
            AssetCategory::Checking,
            7_000_000,
            Provenance::Confirmed,
        ),
        (
            "Synthetic retirement",
            AssetCategory::Retirement,
            3_000_000,
            Provenance::Estimated,
        ),
    ] {
        let accounts = change(Change::SaveAccount {
            id: None,
            name: label.into(),
            category,
        })
        .accounts;
        let id = accounts
            .iter()
            .find(|account| account.name == label)
            .unwrap()
            .id
            .clone();
        change(Change::SaveValuation {
            id: id.clone(),
            data: Valuation {
                date: Date(day),
                amount: Money(amount),
                provenance,
            },
            edit: false,
        });
        if category == AssetCategory::Checking {
            change(Change::SaveValuation {
                id,
                data: Valuation {
                    date: Date(day + Days::new(1)),
                    amount: Money(9_900_000),
                    provenance: Provenance::Projected,
                },
                edit: false,
            });
        }
    }
    let mut planned = loan(day);
    planned.planned = true;
    planned.name = "Synthetic planned loan".into();
    planned.balance = Money(4_000_000);
    change(Change::SaveLoan {
        id: None,
        data: planned,
    });
    change(Change::SaveLoan {
        id: None,
        data: loan(day),
    })
}

#[test]
fn synthetic_finances_roll_up_and_survive_reopen_without_double_counting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    let day = date("2026-12-04");
    let workspace = Workspace::open(&path).unwrap();
    let initial = load_at(&workspace.connection.lock().unwrap(), day).unwrap();
    assert!(initial.summary.balance.is_none());
    assert!(initial.summary.cash_flow.is_none());
    let data = seed(&workspace, day);
    let summary = data.summary;
    let balance = summary.balance.unwrap();
    assert_eq!(balance.assets_minor, "10000000");
    assert_eq!(balance.liabilities_minor, "1200000");
    assert!(balance.estimated);
    assert_eq!(summary.retirement_balance.as_deref(), Some("3000000"));
    assert_eq!(summary.paycheck.unwrap().estimated_take_home, "279869");
    assert_eq!(summary.monthly_obligations, "200000");
    assert_eq!(summary.cash_flow.as_deref(), Some("406383"));
    assert_eq!(summary.upcoming_loan_payments.as_deref(), Some("30000"));
    assert_eq!(summary.commitments.len(), 2);
    let captured =
        serde_json::to_value(crate::dashboard::record_balances(&workspace, day).unwrap()).unwrap();
    assert_eq!(captured["snapshots"][0]["fromRecords"], true);
    assert_eq!(captured["snapshots"][0]["estimated"], true);
    let retired = data
        .accounts
        .iter()
        .find(|a| a.category == AssetCategory::Retirement)
        .unwrap();
    let revised = apply_at(
        &workspace,
        Change::SaveValuation {
            id: retired.id.clone(),
            data: Valuation {
                date: Date(day),
                amount: Money(3_010_000),
                provenance: Provenance::Estimated,
            },
            edit: true,
        },
        day,
    )
    .unwrap();
    assert_eq!(revised.summary.balance.unwrap().assets_minor, "10010000");
    let refreshed =
        serde_json::to_value(crate::dashboard::record_balances(&workspace, day).unwrap()).unwrap();
    assert_eq!(refreshed["snapshots"].as_array().unwrap().len(), 1);
    assert_eq!(refreshed["snapshots"][0]["assetsMinor"], "10010000");
    drop(workspace);
    let reopened = Workspace::open(&path).unwrap();
    let db = reopened.connection.lock().unwrap();
    let data = load_at(&db, day).unwrap();
    assert_eq!(data.summary.balance.unwrap().assets_minor, "10010000");
    assert_eq!(data.loans.len(), 2);
    assert_eq!(data.accounts.len(), 2);
    assert!(crate::workspace::validate_snapshot(&db).is_ok());
}

#[test]
fn payroll_uses_actual_override_and_keeps_preview_out_of_storage() {
    let today = date("2026-12-04");
    let mut profile = income(today);
    let pay = serde_json::to_value(profile.estimate(today).unwrap()).unwrap();
    assert_eq!(pay["federalLiability"], "1229000");
    assert_eq!(pay["socialSecurity"], "595200");
    assert_eq!(pay["medicare"], "139200");
    assert_eq!(pay["annualTakeHome"], "7276600");
    profile.federal_withholding_annual = Some(Money(1_000_000));
    let withheld = serde_json::to_value(profile.estimate(today).unwrap()).unwrap();
    assert_eq!(withheld["federalLiability"], "1229000");
    assert_eq!(withheld["annualTakeHome"], "7505600");
    assert_eq!(withheld["federalWithholdingAnnual"], "1000000");
    profile.federal_withholding_annual = None;
    profile.actual_take_home = Some(Money(270_000));
    let overridden = profile.estimate(today).unwrap();
    assert_eq!(overridden.effective_take_home, "270000");
    assert_eq!(overridden.monthly_take_home, "585000");
    profile.salary = Money(0);
    assert!(profile.estimate(today).is_err());
    profile.actual_take_home = None;
    assert_eq!(
        profile.estimate(today).unwrap().estimated_take_home,
        "-13846"
    );
    profile.state_withholding_annual = None;
    assert_eq!(profile.estimate(today).unwrap().estimated_take_home, "0");
    profile.salary = Money(30_000_000);
    profile.traditional = Money(1_000_000);
    profile.health = Money(200_000);
    let tax = serde_json::to_value(profile.estimate(today).unwrap()).unwrap();
    assert_eq!(tax["socialSecurity"], "1143900");
    assert_eq!(tax["medicare"], "432100");
    assert_eq!(tax["additionalMedicare"], "88200");
    assert_eq!(tax["deductions"], "1200000");
}

#[test]
fn loan_projections_roll_down_principal_and_keep_planned_payments_out_of_storage() {
    let day = date("2027-01-01");
    let mut loan = loan(day);
    loan.balance = Money(100_000);
    loan.apr_basis_points = 1200;
    loan.payment = Money(20_000);
    loan.schedule.first_due = Date(date("2027-01-31"));
    let projection =
        serde_json::to_value(debt::project(&loan, day, Money(10_000)).unwrap()).unwrap();
    assert_eq!(
        projection["requiredOnly"]["schedule"][0]["interest"],
        "1000"
    );
    assert_eq!(
        projection["requiredOnly"]["schedule"][0]["principal"],
        "19000"
    );
    assert_eq!(projection["withExtra"]["schedule"][0]["balance"], "71000");
    assert_eq!(projection["requiredOnly"]["date"], "2027-06-30");
    assert_eq!(projection["withExtra"]["date"], "2027-04-30");
    loan.interest_method = InterestMethod::Daily365;
    loan.apr_basis_points = 3650;
    loan.schedule.first_due = Date(date("2027-01-11"));
    let daily = serde_json::to_value(debt::project(&loan, day, Money(0)).unwrap()).unwrap();
    assert_eq!(daily["requiredOnly"]["schedule"][0]["interest"], "1000");
    loan.payment = Money(500);
    let insufficient = serde_json::to_value(debt::project(&loan, day, Money(0)).unwrap()).unwrap();
    assert!(insufficient["requiredOnly"]["date"].is_null());
    assert_eq!(loan.balance, Money(100_000));
}

#[test]
fn invalid_writes_roll_back_and_archived_obligations_do_not_count() {
    let dir = tempfile::tempdir().unwrap();
    let day = date("2026-12-04");
    let workspace = Workspace::open(&dir.path().join("workspace.sqlite")).unwrap();
    let data = seed(&workspace, day);
    let id = data.accounts[0].id.clone();
    let bad = apply_at(
        &workspace,
        Change::SaveValuation {
            id,
            data: Valuation {
                date: Date(day + Days::new(1)),
                amount: Money(10),
                provenance: Provenance::Confirmed,
            },
            edit: false,
        },
        day,
    );
    assert!(bad.unwrap_err().contains("projected"));
    let stopped = apply_at(
        &workspace,
        Change::SaveExpense {
            id: None,
            data: Expense {
                name: "Synthetic expired expense".into(),
                amount: Money(100_000),
                category: ExpenseCategory::Other,
                schedule: recurring(date("2026-09-30"), Frequency::Monthly),
                start: None,
                end: Some(Date(date("2026-11-30"))),
            },
        },
        day,
    )
    .unwrap();
    assert_eq!(stopped.summary.monthly_expenses, "150000");
    assert_eq!(stopped.summary.commitments.len(), 2);
    let negative = apply_at(
        &workspace,
        Change::SetDiscretionary {
            amount: Money(500_000),
        },
        day,
    )
    .unwrap();
    assert_eq!(negative.summary.cash_flow.as_deref(), Some("-73617"));
    let comparison =
        serde_json::to_value(debt::compare(&[&loan(day)], day, Money(10_000)).unwrap()).unwrap();
    assert_eq!(comparison["monthlyBudget"], "40000");
    assert_eq!(
        comparison["snowball"]["date"],
        comparison["avalanche"]["date"]
    );
}

#[test]
fn bonus_and_other_income_change_only_the_annual_payroll_forecast() {
    let day = date("2026-12-04");
    let mut profile = income(day);
    profile.salary = Money(6_000_000);
    profile.bonus = Money(500_000);
    profile.state_withholding_annual = Some(Money(0));
    profile.additional = vec![
        payroll::IncomeSource {
            name: "Synthetic secondary job".into(),
            annual: Money(500_000),
            employee_wages: true,
        },
        payroll::IncomeSource {
            name: "Synthetic ordinary income".into(),
            annual: Money(1_000_000),
            employee_wages: false,
        },
    ];
    let result = serde_json::to_value(profile.estimate(day).unwrap()).unwrap();
    assert_eq!(result["annualGross"], "8000000");
    assert_eq!(result["grossPerCheck"], "230769");
    assert_eq!(result["federalLiability"], "877000");
    assert_eq!(result["socialSecurity"], "434000");
    assert_eq!(result["medicare"], "101500");
    assert_eq!(result["annualTakeHome"], "6587500");
    assert_eq!(result["estimatedTakeHome"], "193808");
}

#[test]
fn avalanche_and_snowball_use_the_same_budget_and_different_payoff_order() {
    let day = date("2026-12-04");
    let mut high = loan(day);
    high.name = "Synthetic high APR".into();
    high.balance = Money(20_000);
    high.apr_basis_points = 1200;
    high.payment = Money(0);
    let mut low = high.clone();
    low.name = "Synthetic low balance".into();
    low.balance = Money(10_000);
    low.apr_basis_points = 0;
    let projected =
        serde_json::to_value(debt::compare(&[&high, &low], day, Money(10_000)).unwrap()).unwrap();
    assert_eq!(projected["snowball"]["order"][0], low.name);
    assert_eq!(projected["avalanche"]["order"][0], high.name);
    assert_eq!(projected["snowball"]["interest"], "511");
    assert_eq!(projected["avalanche"]["interest"], "305");
    assert_eq!(projected["avalanche"]["date"], "2027-04-04");
}

#[test]
fn schema_three_upgrade_preserves_legacy_snapshots_and_valuations() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("workspace.sqlite");
    {
        let mut old = Connection::open(&path).unwrap();
        crate::workspace::migrate(&mut old, 3).unwrap();
        old.execute(
            "INSERT INTO accounts VALUES ('legacy','Synthetic legacy cash','USD')",
            [],
        )
        .unwrap();
        old.execute(
            "INSERT INTO account_valuations VALUES ('legacy','USD','2025-01-01',10000,'confirmed')",
            [],
        )
        .unwrap();
        old.execute(
            "INSERT INTO net_worth_snapshots VALUES ('2025-01-01', 10000, 900)",
            [],
        )
        .unwrap();
    }
    let workspace = Workspace::open(&path).unwrap();
    let loaded = serde_json::to_value(crate::dashboard::load(&workspace).unwrap()).unwrap();
    assert_eq!(loaded["snapshots"][0]["assetsMinor"], "10000");
    assert_eq!(loaded["snapshots"][0]["liabilitiesMinor"], "900");
    assert_eq!(loaded["snapshots"][0]["fromRecords"], false);
    assert_eq!(loaded["finances"]["balance"]["assetsMinor"], "10000");
    assert_eq!(
        workspace.status().unwrap().schema_version,
        crate::workspace::CURRENT_SCHEMA
    );
}
