pub mod amounts;
pub mod debt;
pub mod payroll;
#[cfg(test)]
pub mod tests;

use crate::workspace::Workspace;
use amounts::{name, round, Date, Money, Recurrence};
use chrono::{Days, Local, NaiveDate};
use debt::Loan;
use payroll::{Income, Paycheck};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct Record<T> {
    pub id: String,
    pub data: T,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AssetCategory {
    Cash,
    Checking,
    Savings,
    HighYieldSavings,
    Brokerage,
    Retirement,
    Vehicle,
    RealEstate,
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Provenance {
    Confirmed,
    Market,
    Estimated,
    Projected,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Valuation {
    pub date: Date,
    pub amount: Money,
    pub provenance: Provenance,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub name: String,
    pub category: AssetCategory,
    pub currency: String,
    pub valuations: Vec<Valuation>,
    pub current_index: Option<usize>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Expense {
    pub name: String,
    pub amount: Money,
    pub category: ExpenseCategory,
    pub schedule: Recurrence,
    pub start: Option<Date>,
    pub end: Option<Date>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ExpenseCategory {
    Housing,
    Internet,
    Phone,
    Insurance,
    Utilities,
    Subscription,
    Other,
}

impl Expense {
    fn validate(&self) -> Result<(), String> {
        name(&self.name)?;
        self.schedule.validate()?;
        if self.amount.0 == 0 {
            return Err("Enter an expense amount greater than zero.".into());
        }
        if self.end.is_some_and(|end| {
            end < self.schedule.first_due || self.start.is_some_and(|start| start > end)
        }) {
            return Err(
                "The expense end date must be on or after its start and first due dates.".into(),
            );
        }
        Ok(())
    }

    fn next(&self, today: NaiveDate) -> Option<NaiveDate> {
        let due = self
            .schedule
            .next(self.start.map_or(today, |start| start.0.max(today)));
        self.end.is_none_or(|end| due <= end.0).then_some(due)
    }

    fn active(&self, today: NaiveDate) -> bool {
        today >= self.start.unwrap_or(self.schedule.first_due).0 && self.next(today).is_some()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseRecord {
    pub id: String,
    pub data: Expense,
    next_due: Option<String>,
    pub(crate) active: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Commitment {
    pub name: String,
    pub date: String,
    pub amount: String,
    pub loan: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceLine {
    pub name: String,
    pub date: String,
    pub amount: String,
    pub provenance: Provenance,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordedBalance {
    pub date: String,
    pub assets_minor: String,
    pub liabilities_minor: String,
    pub estimated: bool,
    pub assets: Vec<BalanceLine>,
    pub liabilities: Vec<BalanceLine>,
    pub excluded_accounts: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreSummary {
    pub balance: Option<RecordedBalance>,
    pub annual_salary: Option<String>,
    pub paycheck: Option<Paycheck>,
    pub monthly_expenses: String,
    pub monthly_debt_payments: String,
    pub monthly_discretionary: Money,
    pub monthly_obligations: String,
    pub cash_flow: Option<String>,
    pub outstanding_debt: Option<String>,
    pub upcoming_loan_payments: Option<String>,
    pub retirement_balance: Option<String>,
    pub commitments: Vec<Commitment>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinanceData {
    pub incomes: Vec<Record<Income>>,
    pub active_income: Option<String>,
    pub expenses: Vec<ExpenseRecord>,
    pub accounts: Vec<Account>,
    pub loans: Vec<Record<Loan>>,
    pub summary: CoreSummary,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Change {
    SaveIncome {
        id: Option<String>,
        data: Income,
    },
    SelectIncome {
        id: String,
    },
    RemoveIncome {
        id: String,
    },
    SaveExpense {
        id: Option<String>,
        data: Expense,
    },
    RemoveExpense {
        id: String,
    },
    SetDiscretionary {
        amount: Money,
    },
    SaveAccount {
        id: Option<String>,
        name: String,
        category: AssetCategory,
    },
    RemoveAccount {
        id: String,
    },
    SaveValuation {
        id: String,
        data: Valuation,
        edit: bool,
    },
    RemoveValuation {
        id: String,
        date: Date,
        provenance: Provenance,
    },
    SaveLoan {
        id: Option<String>,
        data: Loan,
    },
    RemoveLoan {
        id: String,
    },
}

pub fn load(workspace: &Workspace) -> Result<FinanceData, String> {
    let db = workspace.connection.lock().map_err(|_| unavailable())?;
    load_at(&db, Local::now().date_naive())
}

pub fn change(workspace: &Workspace, change: Change) -> Result<FinanceData, String> {
    apply_at(workspace, change, Local::now().date_naive())
}

pub(crate) fn load_at(db: &Connection, today: NaiveDate) -> Result<FinanceData, String> {
    load_at_with_values(db, today, &Default::default())
}

fn load_at_with_values(
    db: &Connection,
    today: NaiveDate,
    investments: &crate::wealth::DerivedValues,
) -> Result<FinanceData, String> {
    let (active_income, discretionary): (Option<String>, i64) = db
        .query_row(
            "SELECT active_income, discretionary_minor FROM finance_preferences WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(storage)?;
    let incomes = records::<Income>(db, "income_profiles")?;
    let active = incomes
        .iter()
        .find(|entry| Some(&entry.id) == active_income.as_ref());
    let expenses = records::<Expense>(db, "recurring_expenses")?
        .into_iter()
        .map(|record| ExpenseRecord {
            next_due: record.data.next(today).map(|date| date.to_string()),
            active: record.data.active(today),
            id: record.id,
            data: record.data,
        })
        .collect::<Vec<_>>();
    let accounts = accounts(db, today)?;
    let loans = load_loans(db)?;
    let summary = summarize(
        active.map(|entry| &entry.data),
        &expenses,
        &accounts,
        &loans,
        Money(discretionary),
        today,
        investments,
    )?;
    Ok(FinanceData {
        incomes,
        active_income,
        expenses,
        accounts,
        loans,
        summary,
    })
}

pub fn summary(
    db: &Connection,
    today: NaiveDate,
    investments: &crate::wealth::DerivedValues,
) -> Result<CoreSummary, String> {
    Ok(load_at_with_values(db, today, investments)?.summary)
}

pub(crate) fn accounts(db: &Connection, today: NaiveDate) -> Result<Vec<Account>, String> {
    let mut query = db
        .prepare(
            "SELECT id, name, category, currency FROM accounts ORDER BY name COLLATE NOCASE, id",
        )
        .map_err(storage)?;
    let mut valuations = db.prepare("SELECT as_of, amount_minor, provenance FROM account_valuations WHERE account_id = ?1
        ORDER BY as_of DESC, CASE provenance WHEN 'confirmed' THEN 1 WHEN 'market' THEN 2 WHEN 'estimated' THEN 3 ELSE 4 END")
        .map_err(storage)?;
    let data = query
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get::<_, String>(2)?,
                row.get(3)?,
            ))
        })
        .map_err(storage)?;
    let mut result = Vec::new();
    for account in data {
        let (id, name, raw_category, currency): (String, String, String, String) =
            account.map_err(storage)?;
        let values = valuations
            .query_map([&id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(storage)?;
        let mut entries = Vec::new();
        for value in values {
            let (date, amount, provenance) = value.map_err(storage)?;
            entries.push(Valuation {
                date: Date(date.parse().map_err(|_| unavailable())?),
                amount: Money(amount),
                provenance: enum_value(provenance)?,
            });
        }
        let current_index = entries
            .iter()
            .position(|value| value.date.0 <= today && value.provenance != Provenance::Projected);
        result.push(Account {
            id,
            name,
            currency,
            category: enum_value(raw_category)?,
            valuations: entries,
            current_index,
        });
    }
    Ok(result)
}

pub(crate) fn active_salary(db: &Connection) -> Result<Option<i128>, String> {
    let profile = db.query_row(
        "SELECT p.details FROM income_profiles p JOIN finance_preferences f ON f.active_income=p.id WHERE f.id=1",
        [], |row| row.get::<_, String>(0),
    ).optional().map_err(storage)?;
    profile
        .map(|raw| decode::<Income>(&raw).map(|profile| i128::from(profile.salary.0)))
        .transpose()
}

fn load_loans(db: &Connection) -> Result<Vec<Record<Loan>>, String> {
    let mut query = db
        .prepare("SELECT id, details, account_id FROM loans ORDER BY rowid")
        .map_err(storage)?;
    let rows = query
        .query_map([], |row| {
            Ok((row.get(0)?, row.get::<_, String>(1)?, row.get(2)?))
        })
        .map_err(storage)?;
    rows.map(|row| {
        let (id, raw, account_id) = row.map_err(storage)?;
        let mut data: Loan = decode(&raw)?;
        data.account_id = account_id;
        Ok(Record { id, data })
    })
    .collect()
}

fn summarize(
    active: Option<&Income>,
    expenses: &[ExpenseRecord],
    accounts: &[Account],
    loans: &[Record<Loan>],
    discretionary: Money,
    today: NaiveDate,
    investments: &crate::wealth::DerivedValues,
) -> Result<CoreSummary, String> {
    let mut assets = Vec::new();
    let mut liabilities = Vec::new();
    let mut assets_minor = 0i128;
    let mut retirement_balance = None;
    let mut liabilities_minor = 0i128;
    let mut estimated = false;
    for account in accounts {
        if account.currency != "USD" {
            continue;
        }
        let value = match investments.get(&account.id) {
            Some(derived) => derived.as_ref(),
            None => account
                .current_index
                .map(|index| &account.valuations[index]),
        };
        if let Some(value) = value.filter(|item| item.amount.0 >= 0) {
            assets_minor += i128::from(value.amount.0);
            if account.category == AssetCategory::Retirement {
                *retirement_balance.get_or_insert(0i128) += i128::from(value.amount.0);
            }
            estimated |= value.provenance == Provenance::Estimated;
            assets.push(BalanceLine {
                name: account.name.clone(),
                date: value.date.0.to_string(),
                amount: value.amount.into(),
                provenance: value.provenance,
            });
        }
    }
    let mut required_annual = 0;
    let mut upcoming_loan_payments = 0i128;
    let mut commitments = Vec::new();
    let through = today + Days::new(30);
    for loan in loans
        .iter()
        .map(|record| &record.data)
        .filter(|loan| !loan.planned)
    {
        liabilities_minor += i128::from(loan.balance.0);
        liabilities.push(BalanceLine {
            name: loan.name.clone(),
            date: loan.balance_date.0.to_string(),
            amount: loan.balance.into(),
            provenance: Provenance::Confirmed,
        });
        if loan.outstanding() {
            required_annual += loan.required_annual();
            if let Some(first) = debt::due_within(loan, today, 30) {
                let first_index = loan.schedule.first_index(first);
                for date in (first_index..)
                    .map(|index| loan.schedule.occurrence(index))
                    .take_while(|date| *date < through)
                {
                    upcoming_loan_payments += i128::from(loan.payment.0);
                    commitments.push(Commitment {
                        name: loan.name.clone(),
                        date: date.to_string(),
                        amount: loan.payment.into(),
                        loan: true,
                    });
                }
            }
        }
    }
    let mut recurring_annual = 0;
    for record in expenses {
        let expense = &record.data;
        if record.active {
            recurring_annual +=
                i128::from(expense.amount.0) * expense.schedule.frequency.annual_count();
        }
        if let Some(first) = expense.next(today) {
            let end = expense
                .end
                .map_or(through, |date| through.min(date.0 + Days::new(1)));
            let first_index = expense.schedule.first_index(first);
            for date in (first_index..)
                .map(|index| expense.schedule.occurrence(index))
                .take_while(|date| *date < end)
            {
                commitments.push(Commitment {
                    name: expense.name.clone(),
                    date: date.to_string(),
                    amount: expense.amount.into(),
                    loan: false,
                });
            }
        }
    }
    commitments.sort_by(|a, b| (&a.date, &a.name).cmp(&(&b.date, &b.name)));
    let monthly_obligations =
        round(recurring_annual + required_annual, 12) + i128::from(discretionary.0);
    let paycheck = active.map(|profile| profile.estimate(today)).transpose()?;
    let cash_flow = paycheck
        .as_ref()
        .and_then(|estimate| estimate.monthly_take_home.parse::<i128>().ok())
        .map(|net| (net - monthly_obligations).to_string());
    let outstanding_debt = (!liabilities.is_empty()).then(|| liabilities_minor.to_string());
    let excluded_accounts = accounts.len() - assets.len();
    let balance = (!assets.is_empty() || !liabilities.is_empty()).then(|| RecordedBalance {
        date: today.to_string(),
        assets_minor: assets_minor.to_string(),
        liabilities_minor: liabilities_minor.to_string(),
        estimated,
        assets,
        liabilities,
        excluded_accounts,
    });
    Ok(CoreSummary {
        balance,
        annual_salary: active.map(|profile| profile.salary.into()),
        paycheck,
        monthly_expenses: round(recurring_annual, 12).to_string(),
        monthly_debt_payments: round(required_annual, 12).to_string(),
        monthly_discretionary: discretionary,
        monthly_obligations: monthly_obligations.to_string(),
        cash_flow,
        upcoming_loan_payments: outstanding_debt
            .as_ref()
            .map(|_| upcoming_loan_payments.to_string()),
        outstanding_debt,
        retirement_balance: retirement_balance.map(|balance| balance.to_string()),
        commitments,
    })
}

fn apply_at(
    workspace: &Workspace,
    change: Change,
    today: NaiveDate,
) -> Result<FinanceData, String> {
    let mut db = workspace.connection.lock().map_err(|_| unavailable())?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage)?;
    apply(&tx, change, today)?;
    let loaded = load_at(&tx, today)?;
    tx.commit().map_err(storage)?;
    Ok(loaded)
}

pub(crate) fn apply(db: &Connection, change: Change, today: NaiveDate) -> Result<(), String> {
    match change {
        Change::SaveIncome { id, data } => {
            data.estimate(today)?;
            let id = save(db, "income_profiles", id, &data)?;
            db.execute("UPDATE finance_preferences SET active_income = ?1 WHERE active_income IS NULL", [&id]).map_err(storage)?;
        }
        Change::SelectIncome { id } => {
            affected(db.execute("UPDATE finance_preferences SET active_income = ?1 WHERE EXISTS (SELECT 1 FROM income_profiles WHERE id = ?1)", [&id]))?;
        }
        Change::RemoveIncome { id } => {
            remove(db, "income_profiles", &id)?;
            db.execute("UPDATE finance_preferences SET active_income = (SELECT id FROM income_profiles ORDER BY rowid LIMIT 1) WHERE active_income IS NULL", []).map_err(storage)?;
        }
        Change::SaveExpense { id, data } => { data.validate()?; save(db, "recurring_expenses", id, &data)?; }
        Change::RemoveExpense { id } => remove(db, "recurring_expenses", &id)?,
        Change::SetDiscretionary { amount } => { db.execute("UPDATE finance_preferences SET discretionary_minor = ?1", [amount.0]).map_err(storage)?; }
        Change::SaveAccount { id, name: label, category } => {
            name(&label)?;
            if let Some(id) = id {
                let (invested, planned): (bool, bool) = db.query_row("SELECT EXISTS(SELECT 1 FROM investment_entries WHERE account_id=?1)
                    OR EXISTS(SELECT 1 FROM investment_account_modes WHERE account_id=?1),
                    EXISTS(SELECT 1 FROM retirement_plans WHERE account_id=?1)", [&id], |row| Ok((row.get(0)?, row.get(1)?))).map_err(storage)?;
                if (invested && !matches!(category, AssetCategory::Brokerage | AssetCategory::Retirement))
                    || (planned && category != AssetCategory::Retirement) {
                    return Err("This account has investment activity or a retirement plan. Keep a compatible account type.".into());
                }
                let category = enum_text(category)?;
                affected(db.execute("UPDATE accounts SET name = ?2, category = ?3 WHERE id = ?1", params![id, label.trim(), category]))?;
            } else {
                db.execute("INSERT INTO accounts (id, name, currency, category) VALUES (?1, ?2, 'USD', ?3)",
                    params![Uuid::new_v4().to_string(), label.trim(), enum_text(category)?]).map_err(storage)?;
            }
        }
        Change::RemoveAccount { id } => {
            let has_entries: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM investment_entries WHERE account_id=?1)", [&id], |row| row.get(0)).map_err(storage)?;
            if has_entries { return Err("This account has recorded investment activity. Remove that activity before removing the account.".into()); }
            db.execute("DELETE FROM account_valuations WHERE account_id = ?1", [&id]).map_err(storage)?;
            remove(db, "accounts", &id)?;
        }
        Change::SaveValuation { id, data, edit } => {
            if data.date.0 > today && data.provenance != Provenance::Projected {
                return Err("Only projected valuations can be dated in the future.".into());
            }
            let date = data.date.0.to_string();
            let provenance = enum_text(data.provenance)?;
            let sql = if edit {
                "UPDATE account_valuations SET amount_minor = ?4 WHERE account_id = ?1 AND as_of = ?2 AND provenance = ?3"
            } else {
                "INSERT INTO account_valuations (account_id, currency, as_of, provenance, amount_minor)
                 SELECT id, currency, ?2, ?3, ?4 FROM accounts WHERE id = ?1 ON CONFLICT DO NOTHING"
            };
            let changed = db.execute(sql, params![id, date, provenance, data.amount.0]).map_err(storage)?;
            if changed == 0 { return Err(if edit { "The valuation no longer exists." } else { "The account is missing or this date and source already exist. Open the valuation to edit it." }.into()); }
        }
        Change::RemoveValuation { id, date, provenance } => affected(db.execute("DELETE FROM account_valuations WHERE account_id = ?1 AND as_of = ?2 AND provenance = ?3",
            params![id, date.0.to_string(), enum_text(provenance)?]))?,
        Change::SaveLoan { id, data } => {
            data.validate(today)?;
            if let Some(account) = &data.account_id {
                let exists = db.query_row("SELECT 1 FROM accounts WHERE id = ?1", [account], |_| Ok(())).optional().map_err(storage)?;
                if exists.is_none() { return Err("Choose an existing associated asset or leave it blank.".into()); }
            }
            let id = save(db, "loans", id, &data)?;
            db.execute("UPDATE loans SET account_id = ?2 WHERE id = ?1", params![id, data.account_id]).map_err(storage)?;
        }
        Change::RemoveLoan { id } => remove(db, "loans", &id)?,
    }
    Ok(())
}

pub fn compare(
    workspace: &Workspace,
    extra: Money,
) -> Result<Option<debt::DebtComparison>, String> {
    let db = workspace.connection.lock().map_err(|_| unavailable())?;
    let records = load_loans(&db)?;
    let loans = records
        .iter()
        .map(|record| &record.data)
        .filter(|loan| loan.outstanding())
        .collect::<Vec<_>>();
    Ok(debt::compare(&loans, Local::now().date_naive(), extra))
}

fn records<T: DeserializeOwned>(db: &Connection, table: &str) -> Result<Vec<Record<T>>, String> {
    let mut query = db
        .prepare(&format!("SELECT id, details FROM {table} ORDER BY rowid"))
        .map_err(storage)?;
    let rows = query
        .query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))
        .map_err(storage)?;
    rows.map(|record| {
        let (id, raw) = record.map_err(storage)?;
        Ok(Record {
            id,
            data: decode(&raw)?,
        })
    })
    .collect()
}

fn save(
    db: &Connection,
    table: &str,
    id: Option<String>,
    data: &impl Serialize,
) -> Result<String, String> {
    let raw = serde_json::to_string(data).map_err(|_| unavailable())?;
    if let Some(id) = id {
        affected(db.execute(
            &format!("UPDATE {table} SET details = ?2 WHERE id = ?1"),
            params![id, raw],
        ))?;
        Ok(id)
    } else {
        let id = Uuid::new_v4().to_string();
        db.execute(
            &format!("INSERT INTO {table} (id, details) VALUES (?1, ?2)"),
            params![id, raw],
        )
        .map_err(storage)?;
        Ok(id)
    }
}

fn remove(db: &Connection, table: &str, id: &str) -> Result<(), String> {
    affected(db.execute(&format!("DELETE FROM {table} WHERE id = ?1"), [id]))
}

fn affected(result: rusqlite::Result<usize>) -> Result<(), String> {
    if result.map_err(storage)? == 1 {
        Ok(())
    } else {
        Err("The record no longer exists.".into())
    }
}

fn enum_value<T: DeserializeOwned>(value: String) -> Result<T, String> {
    serde_json::from_value(serde_json::Value::String(value)).map_err(|_| unavailable())
}

fn enum_text(value: impl Serialize) -> Result<String, String> {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .ok_or_else(unavailable)
}

fn decode<T: DeserializeOwned>(raw: &str) -> Result<T, String> {
    serde_json::from_str(raw).map_err(|_| unavailable())
}

fn storage(_: rusqlite::Error) -> String {
    unavailable()
}

fn unavailable() -> String {
    "The financial workspace could not complete the operation.".into()
}
