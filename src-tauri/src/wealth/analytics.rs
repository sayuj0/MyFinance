use super::{
    ledger::{self, Book, Entry, Price},
    pricing::{Mark, PriceView, Prices},
};
use crate::finance::amounts::round;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Holding {
    pub account_id: String,
    pub symbol: String,
    pub shares: String,
    pub cost_basis: String,
    pub average_price: Option<String>,
    pub quote: Option<PriceView>,
    pub value: Option<String>,
    pub realized: String,
    pub unrealized: Option<String>,
    pub dividends: String,
    pub session_move: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Portfolio {
    pub value: Option<String>,
    pub cash: String,
    pub deposits: String,
    pub withdrawals: String,
    pub cost_basis: String,
    pub realized: String,
    pub unrealized: Option<String>,
    pub dividends: String,
    pub total_gain: Option<String>,
    pub session_move: Option<String>,
    pub unpriced: usize,
    pub stale: usize,
    pub active_positions: usize,
    pub allocation: Vec<Allocation>,
}

#[derive(Debug, Serialize)]
pub struct Allocation {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Band {
    pub label: String,
    pub bps: u32,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Exposure {
    pub source: String,
    pub sectors: Vec<Band>,
    pub assets: Vec<Band>,
}

impl Exposure {
    pub fn validate(&self) -> Result<(), String> {
        if self.source.trim().is_empty()
            || self.source.len() > 400
            || self.source.chars().any(char::is_control)
        {
            return Err("Enter the source and date for these exposure weights.".into());
        }
        validate_bands(&self.sectors)?;
        validate_bands(&self.assets)
    }
}

pub fn validate_bands(bands: &[Band]) -> Result<(), String> {
    let labels: BTreeSet<_> = bands
        .iter()
        .map(|band| band.label.trim().to_ascii_lowercase())
        .collect();
    if bands.len() > 50
        || labels.len() != bands.len()
        || bands.iter().any(|item| {
            item.bps == 0
                || item.bps > 10_000
                || item.label.trim().is_empty()
                || item.label.len() > 100
                || item.label.chars().any(char::is_control)
        })
    {
        return Err("Use up to 50 distinct categories with positive weights in each group.".into());
    }
    if !bands.is_empty() && bands.iter().map(|band| band.bps).sum::<u32>() != 10_000 {
        return Err("Each supplied group of weights must add up to 100%.".into());
    }
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPoint {
    pub date: String,
    pub equity: String,
    pub net_contributions: String,
    pub return_index: Option<String>,
    pub return_base: Option<String>,
    pub benchmark_price: Option<Price>,
}

pub struct Marks<'a> {
    pub prices: &'a Prices,
    pub splits: BTreeMap<&'a str, Vec<NaiveDate>>,
}

impl<'a> Marks<'a> {
    pub fn new(prices: &'a Prices, entries: &'a [Entry]) -> Self {
        let mut splits = BTreeMap::<_, Vec<_>>::new();
        for entry in entries
            .iter()
            .filter(|entry| entry.data.activity.is_split())
        {
            if let Some(symbol) = entry.data.activity.symbol() {
                splits.entry(symbol).or_default().push(entry.data.date.0);
            }
        }
        Self { prices, splits }
    }

    pub fn latest(&self, symbol: &str, date: NaiveDate) -> Option<&Mark> {
        let (_, mark) = self
            .prices
            .get(&(symbol.into(), false))?
            .range(..=date)
            .next_back()?;
        let underlying_changed = self
            .splits
            .get(symbol)
            .is_some_and(|dates| dates.iter().any(|d| *d > mark.date && *d <= date));
        (!underlying_changed).then_some(mark)
    }

    fn comparison(&self, symbol: &str, latest: &Mark) -> Option<&Mark> {
        let (_, mark) = self
            .prices
            .get(&(symbol.into(), false))?
            .range(..latest.date)
            .next_back()?;
        let separated = (latest.date - mark.date).num_days() > 4
            || self.splits.get(symbol).is_some_and(|dates| {
                dates
                    .iter()
                    .any(|day| *day > mark.date && *day <= latest.date)
            });
        (!separated).then_some(mark)
    }
}

pub fn accounts(
    book: &Book,
    marks: &Marks,
    day: NaiveDate,
) -> BTreeMap<String, Option<(i128, NaiveDate, bool)>> {
    book.accounts
        .iter()
        .map(|(id, account)| {
            let mut value = account.cash;
            let mut oldest = day;
            let mut estimated = false;
            for (symbol, position) in account
                .positions
                .iter()
                .filter(|(_, position)| position.shares > 0)
            {
                let Some(mark) = marks.latest(symbol, day) else {
                    return (id.clone(), None);
                };
                oldest = oldest.min(mark.date);
                estimated |= mark.stale(day) || mark.retrieved_at.is_none();
                value += ledger::market_value(position.shares, mark.price);
            }
            (id.clone(), Some((value, oldest, estimated)))
        })
        .collect()
}

pub fn portfolio(book: &Book, marks: &Marks, day: NaiveDate) -> (Portfolio, Vec<Holding>) {
    let mut holdings = Vec::new();
    let mut allocation = BTreeMap::<String, i128>::new();
    let mut cash = 0;
    let mut deposits = 0;
    let mut withdrawals = 0;
    let mut basis = 0;
    let mut realized = 0;
    let mut dividends = 0;
    let mut security_value = 0;
    let mut session_move = 0;
    let mut session_dates = BTreeSet::new();
    let mut unpriced = 0;
    let mut stale = 0;
    let mut missing_session = 0;
    let mut active_positions = 0;
    for (id, account) in &book.accounts {
        cash += account.cash;
        deposits += account.deposits;
        withdrawals += account.withdrawals;
        for (symbol, position) in &account.positions {
            basis += position.basis;
            realized += position.realized;
            dividends += position.dividends;
            let latest = marks.latest(symbol, day);
            let mut move_minor = None;
            let value = if position.shares == 0 {
                Some(0)
            } else {
                active_positions += 1;
                if let Some(mark) = latest {
                    stale += usize::from(mark.stale(day));
                    let value = ledger::market_value(position.shares, mark.price);
                    security_value += value;
                    *allocation.entry(symbol.clone()).or_default() += value;
                    if let Some(prior) = marks.comparison(symbol, mark) {
                        session_dates.insert((mark.date, prior.date));
                        let change = value - ledger::market_value(position.shares, prior.price);
                        session_move += change;
                        move_minor = Some(change.to_string());
                    } else {
                        missing_session += 1;
                    }
                    Some(value)
                } else {
                    unpriced += 1;
                    None
                }
            };
            holdings.push(Holding {
                account_id: id.clone(),
                symbol: symbol.clone(),
                shares: position.shares.to_string(),
                cost_basis: position.basis.to_string(),
                average_price: ledger::average_price(position.shares, position.basis),
                quote: latest.map(|mark| mark.view(day)),
                value: value.map(|value| value.to_string()),
                realized: position.realized.to_string(),
                unrealized: value.map(|value| (value - position.basis).to_string()),
                dividends: position.dividends.to_string(),
                session_move: move_minor,
            });
        }
    }
    if cash > 0 {
        allocation.insert("Cash".into(), cash);
    }
    holdings.sort_by(|a, b| (&a.symbol, &a.account_id).cmp(&(&b.symbol, &b.account_id)));
    let complete = !book.accounts.is_empty() && unpriced == 0;
    let equity = security_value + cash;
    let portfolio = Portfolio {
        value: complete.then(|| equity.to_string()),
        cash: cash.to_string(),
        deposits: deposits.to_string(),
        withdrawals: withdrawals.to_string(),
        cost_basis: basis.to_string(),
        realized: realized.to_string(),
        unrealized: complete.then(|| (security_value - basis).to_string()),
        dividends: dividends.to_string(),
        total_gain: complete.then(|| (equity - deposits + withdrawals).to_string()),
        session_move: (complete && stale == 0 && missing_session == 0 && session_dates.len() == 1)
            .then(|| session_move.to_string()),
        unpriced,
        stale,
        active_positions,
        allocation: allocations(allocation),
    };
    (portfolio, holdings)
}

pub fn exposure(
    holdings: &[Holding],
    profiles: &BTreeMap<String, Exposure>,
    cash: &str,
    sector: bool,
) -> Vec<Allocation> {
    let mut totals = BTreeMap::<String, i128>::new();
    for holding in holdings {
        let Some(value) = holding
            .value
            .as_ref()
            .and_then(|amount| amount.parse::<i128>().ok())
            .filter(|amount| *amount > 0)
        else {
            continue;
        };
        let weights = profiles.get(&holding.symbol).map(|profile| {
            if sector {
                &profile.sectors
            } else {
                &profile.assets
            }
        });
        if let Some(weights) = weights.filter(|weights| !weights.is_empty()) {
            let mut cumulative = 0i128;
            let mut allocated = 0i128;
            for band in weights {
                cumulative += i128::from(band.bps);
                let next = round(value * cumulative, 10_000);
                *totals.entry(band.label.trim().into()).or_default() += next - allocated;
                allocated = next;
            }
        } else {
            *totals.entry("Unclassified".into()).or_default() += value;
        }
    }
    if let Ok(cash) = cash.parse::<i128>() {
        if cash > 0 {
            *totals.entry("Cash".into()).or_default() += cash;
        }
    }
    allocations(totals)
}

fn allocations(values: BTreeMap<String, i128>) -> Vec<Allocation> {
    let mut values: Vec<_> = values.into_iter().filter(|(_, value)| *value > 0).collect();
    values.sort_by(|(an, a), (bn, b)| b.cmp(a).then_with(|| an.cmp(bn)));
    values
        .into_iter()
        .map(|(label, value)| Allocation {
            label,
            value: value.to_string(),
        })
        .collect()
}

pub fn history(
    entries: &[Entry],
    marks: &Marks,
    benchmark: &str,
    today: NaiveDate,
    scope: Option<&str>,
) -> Result<Vec<HistoryPoint>, String> {
    let changes: Vec<_> = entries
        .iter()
        .filter(|entry| {
            scope.is_none_or(|id| entry.data.account_id.as_deref() == Some(id))
                || entry.data.activity.is_split()
        })
        .collect();
    let Some(first) = changes
        .iter()
        .find(|entry| !entry.data.activity.is_split())
        .map(|entry| entry.data.date.0)
    else {
        return Ok(Vec::new());
    };
    let symbols: BTreeSet<_> = changes
        .iter()
        .filter_map(|entry| entry.data.activity.symbol())
        .collect();
    let mut dates: BTreeSet<_> = changes
        .iter()
        .filter(|entry| entry.data.date.0 >= first)
        .map(|entry| entry.data.date.0)
        .collect();
    for symbol in symbols {
        if let Some(series) = marks.prices.get(&(symbol.into(), false)) {
            dates.extend(series.range(first..=today).map(|(date, _)| *date));
        }
    }
    let bench = marks.prices.get(&(benchmark.into(), true));
    let mut book = Book::default();
    let mut previous: Option<(NaiveDate, i128)> = None;
    let mut base = None;
    let scale = 100_000_000i128;
    let mut index = scale;
    let mut flows = Vec::new();
    let mut result = Vec::new();
    let mut changes = changes.into_iter().peekable();
    for date in dates.into_iter().take_while(|date| *date <= today) {
        let before = book.net_deposits();
        while changes
            .peek()
            .is_some_and(|entry| entry.data.date.0 <= date)
        {
            book.apply(changes.next().expect("peeked entry"))?;
        }
        let net = book.net_deposits();
        if net != before {
            flows.push((date, net - before));
        }
        let mut equity = 0;
        let mut complete = !book.accounts.is_empty();
        for account in book.accounts.values() {
            equity += account.cash;
            for (symbol, position) in account
                .positions
                .iter()
                .filter(|(_, position)| position.shares > 0)
            {
                if let Some(mark) = marks.latest(symbol, date).filter(|mark| !mark.stale(date)) {
                    equity += ledger::market_value(position.shares, mark.price);
                } else {
                    complete = false;
                }
            }
        }
        if !complete {
            continue;
        }
        if let Some((started, value)) = previous {
            let days = i128::from((date - started).num_days());
            let flow_total = flows.iter().map(|(_, amount)| amount).sum::<i128>();
            let capital = value * days
                + flows
                    .iter()
                    .map(|(day, amount)| amount * i128::from((date - *day).num_days()))
                    .sum::<i128>();
            let profit = (equity - value - flow_total) * days;
            let linked = (capital > 0 && capital + profit > 0)
                .then(|| {
                    index
                        .checked_mul(capital + profit)
                        .map(|n| round(n, capital))
                })
                .flatten();
            if let Some(next) = linked.filter(|n| *n > 0) {
                index = next;
            } else {
                index = scale;
                base = (equity > 0).then_some(date);
            }
        } else if equity > 0 {
            base = Some(date);
        }
        result.push(HistoryPoint {
            date: date.to_string(),
            equity: equity.to_string(),
            net_contributions: net.to_string(),
            return_index: base.map(|_| index.to_string()),
            return_base: base.map(|day| day.to_string()),
            benchmark_price: bench
                .and_then(|series| series.get(&date))
                .map(|mark| mark.price),
        });
        previous = Some((date, equity));
        flows.clear();
    }
    Ok(result)
}
