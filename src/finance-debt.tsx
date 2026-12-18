import { invoke } from "@tauri-apps/api/core";
import { Plus } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { frequencies, interestMethods, loanCategories } from "./finance-data";
import type { Account, DebtComparison, FinanceChange, FinanceData, Loan, LoanProjection, Saved } from "./finance-data";
import { formatSnapshotDate, localDate } from "./overview-data";
import { displayError } from "./workspace";
import { ChoiceField, DateField, FinanceDialog, Metrics, MoneyField, ScheduleFields, TextField,
  fieldChoice, fieldMoney, fieldText, moneyDisplay, readSchedule } from "./finance-forms";
import type { Remove } from "./finance-forms";

export function DebtView({ data, privateView, change, remove }: {
  data: FinanceData; privateView: boolean; change: (change: FinanceChange) => Promise<void>; remove: Remove;
}) {
  const [editor, setEditor] = useState<Saved<Loan> | "new">();
  const [projection, setProjection] = useState<Loan>();
  const [comparison, setComparison] = useState(false);
  const { summary } = data;
  const actual = data.loans.filter(({ data }) => !data.planned);
  const planned = data.loans.filter(({ data }) => data.planned);

  function list(records: Saved<Loan>[]) {
    return <ul className="finance-records">{records.map(({ id, data: loan }) => <li key={id}>
      <div><strong>{loan.name}</strong><p>{loanCategories[loan.category]} · {(loan.aprBasisPoints / 100).toFixed(2)}% {loan.variable ? "variable" : "fixed"}
        {loan.lender ? ` · ${loan.lender}` : ""}</p>
        <p>{moneyDisplay(loan.payment, privateView)} {frequencies[loan.schedule.frequency].toLowerCase()} · Balance dated {formatSnapshotDate(loan.balanceDate)}</p>
        {loan.accountId && <p>Associated asset · {data.accounts.find((account) => account.id === loan.accountId)?.name}</p>}</div>
      <strong className="finance-record-amount">{moneyDisplay(loan.balance, privateView)}</strong>
      <div className="actions">
        <button className="action" disabled={privateView} onClick={() => setProjection(loan)}>Payoff schedule</button>
        <button className="action" disabled={privateView} onClick={() => setEditor({ id, data: loan })}>Edit</button>
        <button className="action" disabled={privateView} onClick={() => remove("Remove loan?",
          `Remove ${loan.name} and its scheduled payments from Overview.`, () => change({ kind: "removeLoan", id }))}>Remove</button>
      </div>
    </li>)}</ul>;
  }

  return <div className="finance-stack debt-layout">
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Debt summary</h2>
      <button className="action primary" disabled={privateView} onClick={() => setEditor("new")}><Plus size={16} /> Add loan</button></div>
      <Metrics privateView={privateView} values={[["Recorded outstanding debt", summary.outstandingDebt],
        ["Required payments per average month", summary.outstandingDebt === null ? null : summary.monthlyDebtPayments],
        ["Scheduled within 30 days", summary.upcomingLoanPayments]]} />
    </section>
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Recorded loans</h2>
      <button className="action" disabled={privateView || !actual.some(({ data }) => data.balance !== "0")}
        onClick={() => setComparison(true)}>Compare snowball and avalanche</button></div>
      {actual.length ? list(actual) : <p>No actual loans recorded.</p>}
    </section>
    <section className="surface finance-panel"><h2>Planned loans</h2>
      {planned.length ? list(planned) : <p>No planned loans.</p>}
      {planned.length > 0 && <p>Planned loans are excluded from current net worth and cash flow.</p>}
    </section>
    {editor && <LoanEditor record={editor === "new" ? undefined : editor} accounts={data.accounts} close={() => setEditor(undefined)} change={change} />}
    {projection && <ProjectionDialog loan={projection} close={() => setProjection(undefined)} />}
    {comparison && <ComparisonDialog close={() => setComparison(false)} />}
  </div>;
}

function LoanEditor({ record, accounts, close, change }: {
  record?: Saved<Loan>; accounts: Account[]; close: () => void; change: (change: FinanceChange) => Promise<void>;
}) {
  const loan = record?.data;
  return <FinanceDialog title={loan ? "Edit loan" : "Add loan"} close={close} submit={(values) => {
    const apr = fieldMoney(values, "apr", "APR");
    if (BigInt(apr) > 100000n) throw new Error("APR must be at most 1,000%.");
    return change({ kind: "saveLoan", id: record?.id ?? null, data: {
      name: fieldText(values, "name"), category: fieldChoice(values, "category"),
      original: fieldMoney(values, "original", "Original principal"), balance: fieldMoney(values, "balance", "Outstanding balance"),
      balanceDate: fieldText(values, "balanceDate"), aprBasisPoints: Number(apr), variable: values.has("variable"),
      interestMethod: fieldChoice(values, "interestMethod"), start: fieldText(values, "start"), termMonths: Number(values.get("term")),
      payment: fieldMoney(values, "payment", "Required loan payment"), schedule: readSchedule(values),
      extra: fieldMoney(values, "extra", "Extra principal"), lender: fieldText(values, "lender"),
      accountId: fieldText(values, "account") || null, planned: values.has("planned"),
    } });
  }}>
    <div className="finance-fields">
      <TextField name="name" label="Loan name" value={loan?.name} required autoFocus />
      <ChoiceField name="category" label="Loan type" choices={loanCategories} value={loan?.category} />
      <MoneyField name="original" label="Original principal (USD)" value={loan?.original} required />
      <MoneyField name="balance" label="Outstanding balance (USD)" value={loan?.balance} required />
      <DateField name="start" label="Origination date" value={loan?.start ?? localDate()} required />
      <DateField name="balanceDate" label="Balance as of" value={loan?.balanceDate ?? localDate()} required />
      <MoneyField name="apr" label="Annual percentage rate (%)" value={loan && String(loan.aprBasisPoints)} required />
      <label className="finance-check"><input type="checkbox" name="variable" defaultChecked={loan?.variable} /> Variable rate</label>
      <ChoiceField name="interestMethod" label="Interest calculation" choices={interestMethods} value={loan?.interestMethod} />
      <label className="field">Contract term (months)<input type="number" name="term" min={1} max={720} defaultValue={loan?.termMonths} required /></label>
      <ScheduleFields schedule={loan?.schedule} firstLabel="First due on or after balance date" frequencyLabel="Payment frequency" />
      <MoneyField name="payment" label="Required payment (USD)" value={loan?.payment} required />
      <MoneyField name="extra" label="Planned extra principal per payment (USD)" value={loan?.extra} />
      <TextField name="lender" label="Lender (optional)" value={loan?.lender} />
      <ChoiceField name="account" label="Associated asset" choices={{ "": "None", ...Object.fromEntries(accounts.map(({ id, name }) => [id, name])) }}
        value={loan?.accountId ?? ""} />
      <label className="finance-check"><input type="checkbox" name="planned" defaultChecked={loan?.planned} /> This loan is only planned</label>
    </div>
  </FinanceDialog>;
}

function ProjectionDialog({ loan, close }: { loan: Loan; close: () => void }) {
  const [projection, setProjection] = useState<LoanProjection>();
  const [required, setRequired] = useState(false);
  const [shown, setShown] = useState(24);
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  const requested = useRef(0);

  async function calculate(extra: string) {
    const thisRequest = ++requested.current;
    setError(undefined);
    setPending(true);
    try {
      const result = await invoke<LoanProjection>("debt_project", { loan, extra });
      if (requested.current === thisRequest) { setProjection(result); setShown(24); }
    } catch (failure) {
      if (requested.current === thisRequest) setError(displayError(failure));
    } finally { if (requested.current === thisRequest) setPending(false); }
  }
  useEffect(() => { void calculate(loan.extra); }, [loan]);

  const selected = required ? projection?.requiredOnly : projection?.withExtra;
  return <FinanceDialog title={`${loan.name} payoff projection`} close={close}>
    <p>Payments and payoff dates are projections. The interest rate stays constant and fees are excluded. The schedule starts at the next due date; the balance changes only when you edit the loan.</p>
    <div className="finance-toolbar projection-controls">
      <MoneyField name="scenarioExtra" label="Extra principal per payment (USD)" value={loan.extra} />
      <button type="button" className="action" disabled={pending} onClick={(event) => {
        const form = event.currentTarget.form;
        if (!form) return;
        try { void calculate(fieldMoney(new FormData(form), "scenarioExtra", "Extra principal")); }
        catch (failure) { setError(failure instanceof Error ? failure.message : displayError(failure)); }
      }}>{pending ? "Calculating…" : "Recalculate"}</button>
    </div>
    {error && <p className="feedback dangerous" role="alert">{error}</p>}
    {projection && <section className="finance-preview" aria-live="polite">
      <h3>Estimated payoff</h3>
      <p>Contract term ends {formatSnapshotDate(projection.contractualEnd)}.</p>
      <div className="finance-two">
        {[projection.requiredOnly, projection.withExtra].map((payoff, index) => <div key={index}>
          <h4>{index === 0 ? "Required payments only" : "With extra principal"}</h4>
          <p>{payoff.date ? formatSnapshotDate(payoff.date) : payoff.reason}</p>
          {payoff.interest !== null && <p>{moneyDisplay(payoff.interest, false)} remaining interest</p>}
        </div>)}
      </div>
      {projection.interestSaved !== null && <p>{moneyDisplay(projection.interestSaved, false)} estimated interest saved</p>}
      <label className="finance-check"><input type="checkbox" checked={required} onChange={(event) => {
        setRequired(event.target.checked); setShown(24);
      }} /> Show required-only schedule</label>
      {!!selected?.schedule.length && <div className="finance-table"><table>
        <thead><tr><th>Due date</th><th>Payment</th><th>Principal</th><th>Interest</th><th>Balance after payment</th></tr></thead>
        <tbody>{selected.schedule.slice(0, shown).map((payment) => <tr key={payment.date}>
          <th scope="row">{formatSnapshotDate(payment.date)}</th><td>{moneyDisplay(payment.payment, false)}</td>
          <td>{moneyDisplay(payment.principal, false)}</td><td>{moneyDisplay(payment.interest, false)}</td><td>{moneyDisplay(payment.balance, false)}</td>
        </tr>)}</tbody>
      </table></div>}
      {selected && selected.schedule.length > shown && <button className="action" type="button" onClick={() => setShown(shown + 24)}>Show more payments</button>}
    </section>}
  </FinanceDialog>;
}

function ComparisonDialog({ close }: { close: () => void }) {
  const [result, setResult] = useState<DebtComparison>();
  return <FinanceDialog title="Compare debt payoff strategies" close={close}
    previewLabel="Compare strategies" preview={async (values) => setResult(await invoke<DebtComparison | null>("debt_compare", {
      extra: fieldMoney(values, "extra", "Extra monthly principal"),
    }) ?? undefined)}>
    <MoneyField name="extra" label="Extra monthly principal budget (USD)" />
    <p>This comparison converts required payments to monthly equivalents and uses constant APRs. It redirects freed payments within the same budget. Individual payoff schedules use each loan’s own due dates and interest method.</p>
    {result && <section className="finance-preview" aria-live="polite">
      <h3>{moneyDisplay(result.monthlyBudget, false)} monthly budget</h3>
      <div className="finance-two">
        {(["snowball", "avalanche"] as const).map((method) => <div key={method}>
          <h4>{method === "snowball" ? "Snowball · lowest balance first" : "Avalanche · highest APR first"}</h4>
          <p>{result[method].date ? `Debt-free ${formatSnapshotDate(result[method].date)}` : "No projected payoff within 60 years"}</p>
          {result[method].interest !== null && <p>{moneyDisplay(result[method].interest, false)} remaining interest</p>}
          {!!result[method].order.length && <ol>{result[method].order.map((name, index) => <li key={index}>{name}</li>)}</ol>}
        </div>)}
      </div>
    </section>}
  </FinanceDialog>;
}
