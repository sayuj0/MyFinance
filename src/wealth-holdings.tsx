import { useState } from "react";
import { Plus } from "lucide-react";
import { ChoiceField, DateField, FinanceDialog, MoneyField, TextField, fieldChoice, fieldMoney, fieldText, moneyDisplay } from "./finance-forms";
import type { Remove } from "./finance-forms";
import { formatSnapshotDate, localDate } from "./overview-data";
import { activities, decimalInput, exactDecimal, fundingSources, unitPrice } from "./wealth-data";
import type { Activity, Entry, InvestmentAccount, InvestmentChange, InvestmentData, Trade } from "./wealth-data";

export function HoldingsView({ data, privateView, change, remove, openAccounts }: {
  data: InvestmentData; privateView: boolean; change: (change: InvestmentChange) => Promise<void>; remove: Remove; openAccounts: () => void;
}) {
  const [entry, setEntry] = useState<Entry | "new">();
  const [mode, setMode] = useState<InvestmentAccount>();
  const [shown, setShown] = useState(35);
  const accounts = new Map(data.accounts.map((account) => [account.id, account.name]));
  return <div className="finance-stack">
    {!data.accounts.length && <section className="surface finance-panel">
      <h2>Add a brokerage or retirement account</h2>
      <p>Choose the account type in Assets &amp; Accounts to link activity to a USD account.</p>
      <button className="surface-link" onClick={openAccounts}>Open Assets &amp; Accounts</button>
    </section>}
    <section className="surface finance-panel"><div className="finance-toolbar">
      <h2>Positions</h2><button className="action primary" disabled={privateView || !data.accounts.length} onClick={() => setEntry("new")}><Plus size={16} /> Record activity</button>
    </div>
      {!data.market.positions.length ? <p>No security positions recorded.</p> : <div className="finance-table"><table>
        <thead><tr><th>Security and account</th><th>Shares</th><th>Unit price</th><th>Value</th><th>FIFO cost</th>
          <th>Average cost</th><th>Realized</th><th>Unrealized</th><th>Dividends</th><th>Session move</th></tr></thead>
        <tbody>{data.market.positions.map((position) => <tr key={position.accountId + position.symbol}>
          <th scope="row">{position.symbol}<small>{accounts.get(position.accountId)}</small></th>
          <td>{privateView ? "••••" : decimalInput(position.shares, 8)}</td>
          <td>{unitPrice(position.quote?.price, privateView)}{position.quote && <small>
            {position.quote.retrievedAt ? "EOD" : "Manual"} · {formatSnapshotDate(position.quote.date)}{position.quote.stale ? " · Stale" : ""}</small>}</td>
          <td>{moneyDisplay(position.value, privateView)}</td><td>{moneyDisplay(position.costBasis, privateView)}</td>
          <td>{unitPrice(position.averagePrice, privateView)}</td><td>{moneyDisplay(position.realized, privateView)}</td>
          <td>{moneyDisplay(position.unrealized, privateView)}</td><td>{moneyDisplay(position.dividends, privateView)}</td>
          <td>{moneyDisplay(position.sessionMove, privateView)}</td>
        </tr>)}</tbody>
      </table></div>}
    </section>
    <section className="surface finance-panel"><h2>Account valuation source</h2>
      <p>Choose which balance Overview uses for each account. Ledger balances include securities and investment cash. Manual balance history stays in Assets &amp; Accounts.</p>
      {data.accounts.length ? <ul className="finance-records">{data.accounts.map((account) => <li key={account.id}>
        <div><strong>{account.name}</strong><p>{account.ledgerEnabled ? "Overview uses the investment ledger" : "Overview uses dated manual valuations"}</p></div>
        <strong className="finance-record-amount">{moneyDisplay(account.ledgerValue, privateView)}</strong>
        <button className="action" disabled={privateView} onClick={() => setMode(account)}>{account.ledgerEnabled ? "Use manual valuations" : "Use ledger value"}</button>
      </li>)}</ul> : <p>No USD investment accounts.</p>}
    </section>
    <section className="surface finance-panel"><h2>Activity ledger</h2>
      {!data.entries.length ? <p>Record deposits before spending investment cash and enter brokerage activity in date order.</p> : <div className="finance-table"><table>
        <thead><tr><th>Date</th><th>Account</th><th>Activity</th><th>Security</th><th>Recorded details</th><th>Actions</th></tr></thead>
        <tbody>{[...data.entries].reverse().slice(0, shown).map(({ id, data }) => <tr key={id}>
          <td>{formatSnapshotDate(data.date)}</td><td>{data.accountId ? accounts.get(data.accountId) ?? "—" : "All accounts"}</td>
          <th scope="row">{activities[data.activity.kind]}</th><td>{"symbol" in data.activity ? data.activity.symbol : "—"}</td>
          <td>{activityDisplay(data.activity, privateView)}</td><td><div className="actions">
            <button className="table-action" disabled={privateView} onClick={() => setEntry({ id, data })}>Edit</button>
            <button className="table-action" disabled={privateView} onClick={() => remove("Remove investment activity?",
              `Remove the ${activities[data.activity.kind].toLowerCase()} entry dated ${formatSnapshotDate(data.date)}. The ledger will recalculate dependent balances and gains.`,
              () => change({ kind: "removeEntry", id }))}>Remove</button>
          </div></td>
        </tr>)}</tbody>
      </table></div>}
      {data.entries.length > shown && <button className="action" onClick={() => setShown(shown + 35)}>Show more activity</button>}
    </section>
    {entry && <EntryEditor record={entry === "new" ? undefined : entry} accounts={data.accounts}
      close={() => setEntry(undefined)} change={change} />}
    {mode && <FinanceDialog title={`Change valuation source for ${mode.name}`} close={() => setMode(undefined)}
      submit={() => change({ kind: "setLedgerValuation", accountId: mode.id, enabled: !mode.ledgerEnabled })}>
      <p>{mode.ledgerEnabled ? "Overview will use the latest eligible manual account valuation." :
        "Overview will use the ledger’s cash and holdings. The account is excluded from net worth whenever any open position lacks a usable price."}</p>
    </FinanceDialog>}
  </div>;
}

function activityDisplay(activity: Activity, privateView: boolean) {
  if (privateView) return "••••";
  if ("amount" in activity) return moneyDisplay(activity.amount, false);
  if ("trade" in activity) return `${decimalInput(activity.trade.shares, 8)} @ ${unitPrice(activity.trade.price, false)}`;
  if (activity.kind === "stockContribution") return `${decimalInput(activity.shares, 8)} @ ${unitPrice(activity.price, false)}`;
  return `${activity.newShares} for ${activity.oldShares}`;
}

function EntryEditor({ record, accounts, change, close }: {
  record?: Entry; accounts: InvestmentAccount[]; change: (change: InvestmentChange) => Promise<void>; close: () => void;
}) {
  const original = record?.data.activity;
  const [kind, setKind] = useState<Activity["kind"]>(original?.kind ?? "deposit");
  const initial = original?.kind === kind ? original : undefined;
  const trade = initial && "trade" in initial ? initial.trade : undefined;
  const gift = initial?.kind === "stockContribution" ? initial : undefined;
  const symbol = kind !== "deposit" && kind !== "withdrawal";
  const traded = kind === "buy" || kind === "sell" || kind === "reinvest";

  function read(values: FormData): Activity {
    const symbol = fieldText(values, "symbol");
    const amount = () => fieldMoney(values, "amount", "Amount");
    const shares = () => exactDecimal(fieldText(values, "shares"), 8, "Share quantity");
    const price = () => exactDecimal(fieldText(values, "price"), 6, "Execution price");
    const trade = (): Trade => ({ shares: shares(), price: price(), fees: fieldMoney(values, "fees", "Fees"),
      gross: fieldText(values, "gross") ? fieldMoney(values, "gross", "Gross trade amount") : null });
    switch (kind) {
      case "deposit": return { kind, amount: amount(), funding: fieldChoice(values, "funding") };
      case "withdrawal": return { kind, amount: amount() };
      case "dividend": return { kind, symbol, amount: amount() };
      case "buy": case "sell": return { kind, symbol, trade: trade() };
      case "reinvest": return { kind, symbol, trade: trade(), dividend: fieldMoney(values, "dividend", "Dividend received") };
      case "stockContribution": return { kind, symbol, shares: shares(), price: price() };
      case "split": return { kind, symbol, newShares: Number(values.get("newShares")), oldShares: Number(values.get("oldShares")) };
    }
  }

  return <FinanceDialog title={record ? "Edit investment activity" : "Record investment activity"} close={close}
    submit={(values) => change({ kind: "saveEntry", id: record?.id ?? null, data: {
      accountId: kind === "split" ? null : fieldText(values, "accountId"), date: fieldText(values, "date"), activity: read(values),
    } })}>
    <div className="finance-fields">
      <ChoiceField name="kind" label="Activity type" choices={activities} value={kind} onChange={(value) => setKind(value as Activity["kind"])} />
      <DateField name="date" label="Activity date" value={record?.data.date ?? localDate()} required />
      {kind !== "split" && <ChoiceField name="accountId" label="Account" choices={Object.fromEntries(accounts.map(({ id, name }) => [id, name]))}
        value={record?.data.accountId ?? accounts[0]?.id} />}
      {symbol && <TextField key={kind + "symbol"} name="symbol" label="Ticker or fund symbol" value={initial && "symbol" in initial ? initial.symbol : undefined} required />}
      {(kind === "deposit" || kind === "withdrawal" || kind === "dividend") && <MoneyField key={kind} name="amount"
        label={kind === "dividend" ? "Cash dividend (USD)" : "Cash amount (USD)"} value={initial && "amount" in initial ? initial.amount : undefined} required />}
      {kind === "deposit" && <ChoiceField name="funding" label="Funding source" choices={fundingSources} value={initial?.kind === "deposit" ? initial.funding : "general"} />}
      {(traded || kind === "stockContribution") && <>
        <DecimalField key={kind + "shares"} name="shares" label="Exact shares (up to 8 decimals)" amount={trade?.shares ?? gift?.shares} places={8} required />
        <DecimalField key={kind + "price"} name="price" label="Execution price per share (USD)" amount={trade?.price ?? gift?.price} places={6} required />
      </>}
      {traded && <><MoneyField key={kind + "gross"} name="gross" label="Broker gross before fees (optional)" value={trade?.gross} />
        <MoneyField key={kind + "fees"} name="fees" label="Fees (USD)" value={trade?.fees} /></>}
      {kind === "reinvest" && <MoneyField name="dividend" label="Dividend received (USD)" required value={initial?.kind === "reinvest" ? initial.dividend : undefined} />}
      {kind === "split" && <>
        <label className="field">New shares<input name="newShares" type="number" min="1" max="10000" defaultValue={initial?.kind === "split" ? initial.newShares : undefined} required /></label>
        <label className="field">Old shares<input name="oldShares" type="number" min="1" max="10000" defaultValue={initial?.kind === "split" ? initial.oldShares : undefined} required /></label>
      </>}
    </div>
    {traded && <p>Use the exact executed quantity and unit price. The optional broker gross can reflect cent rounding. Fees affect cost basis or proceeds.</p>}
    {kind === "split" && <p>This split changes all open lots for the symbol at the start of the selected date.</p>}
  </FinanceDialog>;
}

export function DecimalField({ name, label, amount, places, required, hint }: {
  name: string; label: string; amount?: string | null; places: number; required?: boolean; hint?: string;
}) {
  return <label className="field">{label}<input name={name} inputMode="decimal" maxLength={32} required={required}
    placeholder={hint} defaultValue={amount == null ? undefined : decimalInput(amount, places)} /></label>;
}
