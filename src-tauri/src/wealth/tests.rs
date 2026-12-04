use super::*;
use crate::finance::amounts::Frequency;
use chrono::Days;
use ledger::{Activity, Funding, Shares, Trade};
use retirement::AccountType;

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn account(workspace: &Workspace, label: &str, category: AssetCategory) -> String {
    finance::change(
        workspace,
        finance::Change::SaveAccount {
            id: None,
            name: label.into(),
            category,
        },
    )
    .unwrap()
    .accounts
    .into_iter()
    .find(|item| item.name == label)
    .unwrap()
    .id
}

fn save_entry(
    workspace: &Workspace,
    id: Option<&str>,
    date: NaiveDate,
    activity: Activity,
) -> Result<InvestmentData, String> {
    change(
        workspace,
        Prices::new(),
        Change::SaveEntry {
            id: None,
            data: EntryInput {
                account_id: id.map(str::to_owned),
                date: Date(date),
                activity,
            },
        },
    )
}

fn price(workspace: &Workspace, date: NaiveDate, micros: i64) {
    change(
        workspace,
        Prices::new(),
        Change::SavePrice {
            symbol: "SYNTH".into(),
            date: Date(date),
            price: Price(micros),
        },
    )
    .unwrap();
}

fn trade(shares: i64, price: i64, fees: i64) -> Trade {
    Trade {
        shares: Shares(shares),
        price: Price(price),
        fees: Money(fees),
        gross: None,
    }
}

fn plan() -> Plan {
    Plan {
        account_type: AccountType::Traditional401k,
        current_age: 40,
        retirement_age: 43,
        salary: Some(Money(6_000_000)),
        salary_growth_bps: 0,
        employee_bps: 600,
        employee_fixed: Money(0),
        employee_limit: None,
        combined_limit: Some(Money(600_000)),
        match_first_bps: 10_000,
        match_first_cap_bps: 300,
        match_second_bps: 5000,
        match_second_cap_bps: 200,
        employer_cash: Money(30_000),
        employer_stock: Money(20_000),
        frequency: Frequency::Biweekly,
        conservative_bps: 0,
        moderate_bps: 0,
        optimistic_bps: 0,
        inflation_bps: 200,
        initial_balance: Some(Money(1_000_000)),
        employer_balance: Money(400_000),
        vested_bps: 2500,
        vest_after_years: 3,
        graded_vesting: false,
        target_allocation: Vec::new(),
    }
}

pub fn seed(workspace: &Workspace, current: NaiveDate) {
    let id = account(workspace, "Synthetic brokerage", AssetCategory::Brokerage);
    let first = current - Days::new(3);
    save_entry(
        workspace,
        Some(&id),
        first,
        Activity::Deposit {
            amount: Money(100_000),
            funding: Funding::General,
        },
    )
    .unwrap();
    save_entry(
        workspace,
        Some(&id),
        first,
        Activity::Buy {
            symbol: "SYNTH".into(),
            trade: trade(50_000_000, 100_000_000, 100),
        },
    )
    .unwrap();
    save_entry(
        workspace,
        Some(&id),
        first,
        Activity::Buy {
            symbol: "SYNTH".into(),
            trade: trade(125_000_000, 120_000_000, 50),
        },
    )
    .unwrap();
    price(workspace, first, 120_000_000);
    save_entry(
        workspace,
        Some(&id),
        current - Days::new(1),
        Activity::Sell {
            symbol: "SYNTH".into(),
            trade: trade(75_000_000, 140_000_000, 100),
        },
    )
    .unwrap();
    save_entry(
        workspace,
        Some(&id),
        current,
        Activity::Dividend {
            symbol: "SYNTH".into(),
            amount: Money(201),
        },
    )
    .unwrap();
    price(workspace, current - Days::new(1), 140_000_000);
    price(workspace, current, 130_000_000);
    change(
        workspace,
        Prices::new(),
        Change::Track {
            symbol: "SYNTH".into(),
            enabled: true,
        },
    )
    .unwrap();
    change(
        workspace,
        Prices::new(),
        Change::SetLedgerValuation {
            account_id: id,
            enabled: true,
        },
    )
    .unwrap();
    let retirement = finance::load(workspace)
        .unwrap()
        .accounts
        .into_iter()
        .find(|account| account.category == AssetCategory::Retirement);
    if let Some(retirement) = retirement {
        change(
            workspace,
            Prices::new(),
            Change::SavePlan {
                account_id: retirement.id,
                plan: plan(),
            },
        )
        .unwrap();
    }
}

#[test]
fn fractional_fifo_costs_dividends_and_rollback_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("workspace.sqlite");
    let workspace = Workspace::open(&file).unwrap();
    let today = Local::now().date_naive();
    seed(&workspace, today);
    let loaded = load(&workspace, Prices::new()).unwrap();
    let holding = &loaded.market.positions[0];
    assert_eq!(holding.shares, "100000000");
    assert_eq!(holding.cost_basis, "12040");
    assert_eq!(holding.realized, "2290");
    assert_eq!(holding.unrealized.as_deref(), Some("960"));
    assert_eq!(holding.dividends, "201");
    assert_eq!(loaded.market.portfolio.value.as_deref(), Some("103451"));
    assert_eq!(loaded.market.portfolio.total_gain.as_deref(), Some("3451"));
    let id = &loaded.accounts[0].id;
    let invalid = save_entry(
        &workspace,
        Some(id),
        today,
        Activity::Sell {
            symbol: "SYNTH".into(),
            trade: trade(100_000_001, 130_000_000, 0),
        },
    );
    assert!(invalid.unwrap_err().contains("exceeds the shares"));
    drop(workspace);
    let reopened = Workspace::open(&file).unwrap();
    let loaded = load(&reopened, Prices::new()).unwrap();
    assert_eq!(loaded.entries.len(), 5);
    assert!(loaded.accounts[0].ledger_enabled);
    assert_eq!(loaded.market.portfolio.value.as_deref(), Some("103451"));
}

#[test]
fn splits_hold_cost_basis_and_exclude_a_pre_split_mark() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(&dir.path().join("workspace.sqlite")).unwrap();
    let id = account(
        &workspace,
        "Synthetic fractional account",
        AssetCategory::Brokerage,
    );
    let first = day("2025-03-07");
    let split_day = day("2025-03-10");
    let priced = day("2025-03-11");
    save_entry(
        &workspace,
        Some(&id),
        first,
        Activity::Deposit {
            amount: Money(10_000),
            funding: Funding::General,
        },
    )
    .unwrap();
    save_entry(
        &workspace,
        Some(&id),
        first,
        Activity::Buy {
            symbol: "SYNTH".into(),
            trade: trade(75_000_000, 100_000_000, 0),
        },
    )
    .unwrap();
    price(&workspace, first, 100_000_000);
    let split = Activity::Split {
        symbol: "SYNTH".into(),
        new_shares: 2,
        old_shares: 1,
    };
    let unpriced = save_entry(&workspace, None, split_day, split.clone()).unwrap();
    assert_eq!(unpriced.market.positions[0].shares, "150000000");
    assert_eq!(unpriced.market.positions[0].cost_basis, "7500");
    assert_eq!(unpriced.market.portfolio.unpriced, 1);
    assert!(save_entry(&workspace, None, split_day, split).is_err());
    price(&workspace, priced, 50_000_000);
    let db = workspace.connection.lock().unwrap();
    let corrected = load_at(&db, Prices::new(), priced).unwrap();
    assert_eq!(corrected.market.portfolio.value.as_deref(), Some("10000"));
    assert!(corrected.market.portfolio.session_move.is_none());
}

#[test]
fn chained_returns_exclude_end_of_day_external_flows() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(&dir.path().join("workspace.sqlite")).unwrap();
    let id = account(
        &workspace,
        "Synthetic flow account",
        AssetCategory::Brokerage,
    );
    let days = [day("2025-05-12"), day("2025-05-13"), day("2025-05-14")];
    save_entry(
        &workspace,
        Some(&id),
        days[0],
        Activity::Deposit {
            amount: Money(100_000),
            funding: Funding::Transfer,
        },
    )
    .unwrap();
    save_entry(
        &workspace,
        Some(&id),
        days[0],
        Activity::Buy {
            symbol: "SYNTH".into(),
            trade: trade(1_000_000_000, 100_000_000, 0),
        },
    )
    .unwrap();
    save_entry(
        &workspace,
        Some(&id),
        days[1],
        Activity::Deposit {
            amount: Money(50_000),
            funding: Funding::General,
        },
    )
    .unwrap();
    save_entry(
        &workspace,
        Some(&id),
        days[2],
        Activity::Withdrawal {
            amount: Money(20_000),
        },
    )
    .unwrap();
    for (date, micros) in days
        .into_iter()
        .zip([100_000_000, 110_000_000, 120_000_000])
    {
        price(&workspace, date, micros);
    }
    let db = workspace.connection.lock().unwrap();
    let loaded = load_at(&db, Prices::new(), days[2]).unwrap();
    let trend = &loaded.market.history;
    assert_eq!(
        trend
            .iter()
            .map(|point| point.equity.as_str())
            .collect::<Vec<_>>(),
        ["100000", "160000", "150000"]
    );
    assert_eq!(
        trend
            .iter()
            .map(|point| point.return_index.as_deref())
            .collect::<Vec<_>>(),
        [Some("100000000"), Some("110000000"), Some("116875000")]
    );
    assert_eq!(trend[2].net_contributions, "130000");
}

#[test]
fn retirement_matches_in_tiers_applies_caps_and_discounts_vesting() {
    let plan = plan();
    let projection = plan.project(None, None).unwrap().unwrap();
    assert_eq!(projection.first_year_employee, "360000");
    assert_eq!(projection.first_year_employer, "240000");
    assert_eq!(projection.moderate[0].balance, "1600000");
    assert_eq!(projection.moderate[0].real_balance, "1568627");
    assert_eq!(projection.moderate[0].vested_balance, "1120000");
    assert_eq!(projection.moderate[2].balance, "2800000");
    assert_eq!(projection.moderate[2].vested_balance, "2800000");
    let changed = plan
        .project_with_change(None, None, -360_000)
        .unwrap()
        .unwrap();
    assert_eq!(changed.first_year_employee, "0");
    assert_eq!(changed.first_year_employer, "50000");
}

#[test]
fn a_ledger_selected_for_net_worth_replaces_the_manual_account_balance() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("workspace.sqlite");
    let today = Local::now().date_naive();
    {
        let mut old = Connection::open(&file).unwrap();
        crate::workspace::migrate(&mut old, 4).unwrap();
        old.execute("INSERT INTO accounts(id,name,currency,category) VALUES ('existing','Synthetic legacy account','USD','brokerage')", []).unwrap();
        old.execute(
            "INSERT INTO account_valuations VALUES ('existing','USD',?1,555000,'confirmed')",
            [today.to_string()],
        )
        .unwrap();
    }
    let workspace = Workspace::open(&file).unwrap();
    let before = serde_json::to_value(crate::dashboard::load(&workspace).unwrap()).unwrap();
    assert_eq!(before["finances"]["balance"]["assetsMinor"], "555000");
    save_entry(
        &workspace,
        Some("existing"),
        today,
        Activity::Deposit {
            amount: Money(25_000),
            funding: Funding::General,
        },
    )
    .unwrap();
    change(
        &workspace,
        Prices::new(),
        Change::SetLedgerValuation {
            account_id: "existing".into(),
            enabled: true,
        },
    )
    .unwrap();
    let after = serde_json::to_value(crate::dashboard::load(&workspace).unwrap()).unwrap();
    assert_eq!(after["finances"]["balance"]["assetsMinor"], "25000");
    assert_eq!(after["market"]["portfolio"]["value"], "25000");
    let conn = workspace.connection.lock().unwrap();
    crate::workspace::validate_snapshot(&conn).unwrap();
    assert_eq!(
        conn.query_row(
            "SELECT amount_minor FROM account_valuations WHERE account_id='existing'",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        555_000
    );
}
