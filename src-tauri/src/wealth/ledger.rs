use crate::finance::amounts::{round, Date, Money, MAX_MINOR};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

pub const SHARE_SCALE: i128 = 100_000_000;
pub const PRICE_SCALE: i128 = 1_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Shares(pub i64);

impl TryFrom<String> for Shares {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        let amount = Money::try_from(value)?.0;
        (amount > 0)
            .then_some(Self(amount))
            .ok_or("Enter a positive, exact share quantity.")
    }
}
impl From<Shares> for String {
    fn from(value: Shares) -> Self {
        value.0.to_string()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Price(pub i64);

impl TryFrom<String> for Price {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        let amount = Money::try_from(value)?.0;
        (amount > 0)
            .then_some(Self(amount))
            .ok_or("Enter a positive USD unit price.")
    }
}
impl From<Price> for String {
    fn from(value: Price) -> Self {
        value.0.to_string()
    }
}

pub fn ticker(value: &str) -> Result<String, String> {
    let symbol = value.trim().to_ascii_uppercase();
    if symbol.is_empty()
        || symbol.len() > 16
        || !symbol.as_bytes()[0].is_ascii_alphanumeric()
        || !symbol
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
    {
        return Err("Use a symbol of 1 to 16 letters, numbers, periods, or hyphens starting with a letter or number.".into());
    }
    Ok(symbol)
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Funding {
    General,
    Employee,
    EmployerCash,
    EmployerStock,
    Transfer,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Trade {
    pub shares: Shares,
    pub price: Price,
    pub fees: Money,
    pub gross: Option<Money>,
}

impl Trade {
    fn gross(&self) -> Result<i128, String> {
        let calculated = market_value(i128::from(self.shares.0), self.price);
        if let Some(reported) = self.gross {
            if (i128::from(reported.0) - calculated).abs() > 1 {
                return Err("The entered gross amount differs from shares × execution price by more than one cent.".into());
            }
            return Ok(i128::from(reported.0));
        }
        Ok(calculated)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Activity {
    Deposit {
        amount: Money,
        funding: Funding,
    },
    Withdrawal {
        amount: Money,
    },
    Buy {
        symbol: String,
        trade: Trade,
    },
    Sell {
        symbol: String,
        trade: Trade,
    },
    Dividend {
        symbol: String,
        amount: Money,
    },
    Reinvest {
        symbol: String,
        dividend: Money,
        trade: Trade,
    },
    StockContribution {
        symbol: String,
        shares: Shares,
        price: Price,
    },
    Split {
        symbol: String,
        new_shares: u32,
        old_shares: u32,
    },
}

impl Activity {
    pub fn symbol(&self) -> Option<&str> {
        match self {
            Self::Buy { symbol, .. }
            | Self::Sell { symbol, .. }
            | Self::Dividend { symbol, .. }
            | Self::Reinvest { symbol, .. }
            | Self::StockContribution { symbol, .. }
            | Self::Split { symbol, .. } => Some(symbol),
            _ => None,
        }
    }

    pub fn normalize(&mut self) -> Result<(), String> {
        match self {
            Self::Buy { symbol, .. }
            | Self::Sell { symbol, .. }
            | Self::Dividend { symbol, .. }
            | Self::Reinvest { symbol, .. }
            | Self::StockContribution { symbol, .. }
            | Self::Split { symbol, .. } => {
                *symbol = ticker(symbol)?;
            }
            _ => {}
        }
        Ok(())
    }

    pub fn is_split(&self) -> bool {
        matches!(self, Self::Split { .. })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EntryInput {
    pub account_id: Option<String>,
    pub date: Date,
    pub activity: Activity,
}

#[derive(Debug, Serialize)]
pub struct Entry {
    pub id: String,
    pub data: EntryInput,
}

#[derive(Default)]
pub struct Book {
    pub accounts: BTreeMap<String, AccountBook>,
}

#[derive(Default)]
pub struct AccountBook {
    pub cash: i128,
    pub deposits: i128,
    pub withdrawals: i128,
    pub employee: i128,
    pub employer: i128,
    pub positions: BTreeMap<String, Position>,
}

struct Lot {
    shares: i128,
    cost: i128,
}

#[derive(Default)]
pub struct Position {
    lots: VecDeque<Lot>,
    pub realized: i128,
    pub dividends: i128,
    pub shares: i128,
    pub basis: i128,
}

pub fn market_value(shares: i128, price: Price) -> i128 {
    round(
        shares * i128::from(price.0),
        SHARE_SCALE * (PRICE_SCALE / 100),
    )
}

pub fn average_price(shares: i128, basis: i128) -> Option<String> {
    (shares > 0).then(|| round(basis * SHARE_SCALE * (PRICE_SCALE / 100), shares).to_string())
}

impl Position {
    fn buy(&mut self, shares: Shares, cost: i128) -> Result<(), String> {
        let shares = i128::from(shares.0);
        if self.shares + shares > i128::from(MAX_MINOR) {
            return Err("This position exceeds the supported share quantity.".into());
        }
        self.lots.push_back(Lot { shares, cost });
        self.shares += shares;
        self.basis += cost;
        Ok(())
    }

    fn sell(&mut self, shares: Shares, proceeds: i128) -> Result<(), String> {
        let sold = i128::from(shares.0);
        if sold > self.shares {
            return Err("This sale exceeds the shares held in the account on that date.".into());
        }
        let mut remaining = sold;
        let mut released_basis = 0;
        while remaining > 0 {
            let lot = self
                .lots
                .front_mut()
                .ok_or("There is no open lot for this sale.")?;
            let take = lot.shares.min(remaining);
            let cost = round(lot.cost * take, lot.shares);
            lot.cost -= cost;
            lot.shares -= take;
            released_basis += cost;
            remaining -= take;
            if lot.shares == 0 {
                self.lots.pop_front();
            }
        }
        self.realized += proceeds - released_basis;
        self.shares -= sold;
        self.basis -= released_basis;
        Ok(())
    }
}

impl Book {
    pub fn apply(&mut self, entry: &Entry) -> Result<(), String> {
        let activity = &entry.data.activity;
        if let Activity::Split {
            symbol,
            new_shares,
            old_shares,
        } = activity
        {
            if entry.data.account_id.is_some()
                || !(1..=10000).contains(new_shares)
                || !(1..=10000).contains(old_shares)
                || new_shares == old_shares
            {
                return Err("Enter a nontrivial split ratio from 1 to 10,000. Splits apply across accounts.".into());
            }
            for positions in self
                .accounts
                .values_mut()
                .map(|account| &mut account.positions)
            {
                if let Some(position) = positions.get_mut(symbol) {
                    position.shares = 0;
                    for lot in &mut position.lots {
                        let scaled = lot.shares * i128::from(*new_shares);
                        let denominator = i128::from(*old_shares);
                        if scaled % denominator != 0 {
                            return Err("The split requires more than eight share decimals for an open lot. Reconcile fractional lots against broker records first.".into());
                        }
                        lot.shares = scaled / denominator;
                        position.shares += lot.shares;
                    }
                    if position.shares > i128::from(MAX_MINOR) {
                        return Err("The split exceeds the supported share quantity.".into());
                    }
                }
            }
            return Ok(());
        }
        let id = entry
            .data
            .account_id
            .as_ref()
            .ok_or("Choose a USD brokerage or retirement account.")?;
        let account = self.accounts.entry(id.clone()).or_default();
        match activity {
            Activity::Deposit { amount, funding } => {
                let amount = positive(*amount)?;
                account.deposits += amount;
                account.cash += amount;
                match funding {
                    Funding::Employee => account.employee += amount,
                    Funding::EmployerCash | Funding::EmployerStock => account.employer += amount,
                    _ => {}
                }
            }
            Activity::Withdrawal { amount } => {
                let amount = positive(*amount)?;
                account.withdrawals += amount;
                account.cash -= amount;
            }
            Activity::Buy { symbol, trade } => {
                let cost = trade.gross()? + i128::from(trade.fees.0);
                account
                    .positions
                    .entry(symbol.clone())
                    .or_default()
                    .buy(trade.shares, cost)?;
                account.cash -= cost;
            }
            Activity::Sell { symbol, trade } => {
                let proceeds = trade.gross()? - i128::from(trade.fees.0);
                if proceeds < 0 {
                    return Err("Sale fees cannot exceed the gross proceeds.".into());
                }
                account
                    .positions
                    .entry(symbol.clone())
                    .or_default()
                    .sell(trade.shares, proceeds)?;
                account.cash += proceeds;
            }
            Activity::Dividend { symbol, amount } => {
                let amount = positive(*amount)?;
                account
                    .positions
                    .entry(symbol.clone())
                    .or_default()
                    .dividends += amount;
                account.cash += amount;
            }
            Activity::Reinvest {
                symbol,
                dividend,
                trade,
            } => {
                let dividend = positive(*dividend)?;
                let cost = trade.gross()? + i128::from(trade.fees.0);
                let position = account.positions.entry(symbol.clone()).or_default();
                position.dividends += dividend;
                position.buy(trade.shares, cost)?;
                account.cash += dividend - cost;
            }
            Activity::StockContribution {
                symbol,
                shares,
                price,
            } => {
                let value = market_value(i128::from(shares.0), *price);
                account.deposits += value;
                account.employer += value;
                account
                    .positions
                    .entry(symbol.clone())
                    .or_default()
                    .buy(*shares, value)?;
            }
            Activity::Split { .. } => unreachable!(),
        }
        if account.cash < 0 {
            return Err("This activity would leave negative investment cash. Record the actual deposit or correct earlier entries first.".into());
        }
        Ok(())
    }

    pub fn net_deposits(&self) -> i128 {
        self.accounts
            .values()
            .map(|account| account.deposits - account.withdrawals)
            .sum()
    }
}

fn positive(value: Money) -> Result<i128, String> {
    (value.0 > 0)
        .then_some(i128::from(value.0))
        .ok_or_else(|| "Enter a positive cash amount.".into())
}
