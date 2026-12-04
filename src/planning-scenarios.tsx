import { invoke } from "@tauri-apps/api/core";
import { Plus } from "lucide-react";
import { useState } from "react";
import { filingStatuses } from "./finance-data";
import { ChoiceField, DateField, FinanceDialog, Metrics, MoneyField, TextField,
  fieldChoice, fieldMoney, fieldText, moneyDisplay } from "./finance-forms";
import type { Remove } from "./finance-forms";
import { formatSnapshotDate } from "./overview-data";
import { localPlusDays } from "./planning-data";
import type { ChangePlan, Choice, PlanningData, PlanRow, Purchase, PurchaseEstimate, SavedPlan,
  Scenario, ScenarioEstimate, TaxDraft, TaxEstimate } from "./planning-data";
import { displayError } from "./workspace";
import { InvestmentChart } from "./wealth-charts";
import { DecimalField } from "./wealth-holdings";
import { exactDecimal } from "./wealth-data";

type Props = { data: PlanningData; privateView: boolean; change: ChangePlan; remove: Remove };

export function PurchasesView({ data, privateView, change, remove }: Props) {
  const [editing, setEditing] = useState<PlanRow<Purchase, PurchaseEstimate> | "new">();
  return <div className="finance-stack">
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Major purchases</h2>
      <button className="action primary" disabled={privateView} onClick={() => setEditing("new")}><Plus size={16} /> Plan a purchase</button></div>
      <p>Compare cash and financing costs. Saved purchases appear as planned commitments in the calendar and can be included in a what-if scenario.</p>
      {!data.purchases.length && <p>No planned purchases yet.</p>}
    </section>
    {data.purchases.map((item) => <section className="surface finance-panel" key={item.id}>
      <div className="finance-toolbar"><div><h2>{item.data.name}</h2><p>Planned for {formatSnapshotDate(item.data.date)}</p></div>
        <div className="actions"><button className="action" disabled={privateView} onClick={() => setEditing(item)}>Edit purchase</button>
          <button className="table-action" disabled={privateView} onClick={() => remove("Remove planned purchase?", `Remove ${item.data.name} from the purchase list and calendar.`,
            () => change({ kind: "remove", record: "purchase", id: item.id }))}>Remove</button></div></div>
      <Financing result={item.result} purchase={item.data} privateView={privateView} />
    </section>)}
    {editing && <PurchaseEditor row={editing === "new" ? undefined : editing} close={() => setEditing(undefined)} change={change} />}
  </div>;
}

function Financing({ result, purchase, privateView }: { result: PurchaseEstimate; purchase: Purchase; privateView: boolean }) {
  return <>
    <Metrics privateView={privateView} values={[["Upfront cash", result.upfront], ["Amount financed", result.amountFinanced],
      ["Monthly loan payment", result.monthlyPayment], ["Additional monthly costs", purchase.runningMonthly],
      ["Estimated financing interest", result.interest], ["Purchase, fees and interest", result.totalSpend], ["Asset value added in the scenario", purchase.retainedValue]]} />
    {result.firstDue && <details className="finance-details"><summary>Projected payment schedule</summary>
      <div className="finance-table projection-rows"><table><thead><tr><th>Due date</th><th>Payment</th><th>Principal</th><th>Interest</th></tr></thead>
        <tbody>{result.schedule.map((entry) => <tr key={entry.date}><th scope="row">{formatSnapshotDate(entry.date)}</th>
          <td>{moneyDisplay(entry.amount, privateView)}</td><td>{moneyDisplay(entry.principal, privateView)}</td><td>{moneyDisplay(entry.interest, privateView)}</td>
        </tr>)}</tbody></table></div>
    </details>}
  </>;
}

function PurchaseEditor({ row, close, change }: { row?: PlanRow<Purchase, PurchaseEstimate>; close: () => void; change: ChangePlan }) {
  const initial = row?.data;
  const [method, setMethod] = useState(initial && BigInt(initial.down) < BigInt(initial.price) ? "finance" : "cash");
  const [preview, setPreview] = useState<{ input: Purchase; result: PurchaseEstimate }>();
  function read(form: FormData): Purchase {
    const price = fieldMoney(form, "price", "Purchase price");
    return { name: fieldText(form, "name"), date: fieldText(form, "date"), price,
      down: method === "cash" ? price : fieldMoney(form, "down", "Down payment"),
      aprBps: method === "cash" ? 0 : Number(exactDecimal(fieldText(form, "apr") || "0", 2, "APR")),
      termMonths: method === "cash" ? 0 : Number(form.get("term")), upfrontFees: fieldMoney(form, "fees", "Upfront costs"),
      runningMonthly: fieldMoney(form, "running", "Monthly costs"), retainedValue: fieldMoney(form, "retained", "Asset value") };
  }
  return <FinanceDialog title={row ? "Edit planned purchase" : "Plan a major purchase"} close={close}
    submit={(form) => change({ kind: "purchase", id: row?.id ?? null, data: read(form) })}
    previewLabel="Preview purchase" preview={async (form) => {
      const input = read(form);
      setPreview({ input, result: await invoke<PurchaseEstimate>("planning_estimate_purchase", { purchase: input }) });
    }}>
    <div className="finance-fields">
      <TextField name="name" label="Purchase name" value={initial?.name} required autoFocus />
      <DateField name="date" label="Planned purchase date" value={initial?.date ?? localPlusDays(30)} required />
      <MoneyField name="price" label="Purchase price (USD)" value={initial?.price} required />
      <ChoiceField name="method" label="Payment method" choices={{ cash: "Pay in cash", finance: "Finance with fixed monthly payments" }} value={method} onChange={setMethod} />
      {method === "finance" && <>
        <MoneyField name="down" label="Down payment (USD)" value={initial?.down} />
        <DecimalField name="apr" label="Annual interest rate (%)" places={2} amount={initial ? String(initial.aprBps) : undefined} />
        <label className="field">Loan term (months)<input name="term" type="number" min="1" max="480" required defaultValue={initial?.termMonths || 60} /></label>
      </>}
      <MoneyField name="fees" label="Upfront fees and closing costs (USD)" value={initial?.upfrontFees} />
      <MoneyField name="running" label="Additional recurring costs per month (USD)" value={initial?.runningMonthly} />
      <MoneyField name="retained" label="Asset value after purchase (USD)" value={initial?.retainedValue} />
    </div>
    <p>Set asset value to the amount you would count in net worth. For an expense like tuition, leave it blank. Financing uses a fixed rate and estimates cent-rounded monthly payments.</p>
    {preview && <section className="finance-preview" aria-live="polite"><h3>Purchase preview</h3>
      <Financing result={preview.result} purchase={preview.input} privateView={false} /></section>}
  </FinanceDialog>;
}

const baseline: Scenario = { name: "Current assumptions", salary: null, traditional401k: null, monthlyChange: "0", immediateSpend: "0",
  purchaseIds: [], tripIds: [], payoffLoanIds: [], retirementAccount: null, years: 10, annualGrowthBps: 0 };

export function SimulatorView({ data, privateView, change, remove }: Props) {
  const [editing, setEditing] = useState<SavedPlan<Scenario> | "new">();
  const [selection, setSelection] = useState<[string, string]>(["", data.scenarios[0]?.id ?? ""]);
  const [compare, setCompare] = useState<{ left: Scenario; right: Scenario; results: [ScenarioEstimate, ScenarioEstimate] }>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const choices = { "": "Current assumptions", ...Object.fromEntries(data.scenarios.map(({ id, data }) => [id, data.name])) };

  function choose(which: number, id: string) {
    setCompare(undefined);
    setSelection((current) => which === 0 ? [id, current[1]] : [current[0], id]);
  }

  async function calculate() {
    const existingLeft = data.scenarios.find((item) => item.id === selection[0])?.data;
    const existingRight = data.scenarios.find((item) => item.id === selection[1])?.data;
    const left = existingLeft ?? { ...baseline, years: existingRight?.years ?? 10, retirementAccount: existingRight?.retirementAccount ?? null };
    const right = existingRight ?? { ...baseline, years: existingLeft?.years ?? 10, retirementAccount: existingLeft?.retirementAccount ?? null };
    setBusy(true); setCompare(undefined); setError(undefined);
    try {
      const results = await Promise.all([left, right].map((scenario) => invoke<ScenarioEstimate>("planning_estimate_scenario", { scenario })));
      setCompare({ left, right, results: [results[0], results[1]] });
    } catch (failure) { setError(displayError(failure)); }
    finally { setBusy(false); }
  }

  return <div className="finance-stack">
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Compare financial scenarios</h2>
      <button className="action primary" disabled={privateView} onClick={() => setEditing("new")}><Plus size={16} /> Create scenario</button></div>
      <div className="finance-fields" key={data.scenarios.map((scenario) => scenario.id).join("/")}>
        <ChoiceField name="left" label="Scenario A" choices={choices} value={Object.hasOwn(choices, selection[0]) ? selection[0] : ""} onChange={(id) => choose(0, id)} disabled={busy} />
        <ChoiceField name="right" label="Scenario B" choices={choices} value={Object.hasOwn(choices, selection[1]) ? selection[1] : ""} onChange={(id) => choose(1, id)} disabled={busy} />
      </div>
      <button className="action" disabled={busy} onClick={() => void calculate()}>{busy ? "Calculating…" : "Compare scenarios"}</button>
      {error && <p role="alert" className="feedback dangerous">{error}</p>}
      {!compare && <p>Forecasts use recorded balances and the selected assumptions. They leave your income profile, accounts, and loans intact.</p>}
      {compare && <ScenarioComparison names={[compare.left.name, compare.right.name]} results={compare.results} privateView={privateView} />}
    </section>
    {!!data.scenarios.length && <section className="surface finance-panel"><h2>Saved scenarios</h2><ul className="finance-records">
      {data.scenarios.map((row) => <li key={row.id}><div><strong>{row.data.name}</strong><p>{row.data.years}-year household forecast</p></div>
        <button className="action" disabled={privateView} onClick={() => setEditing(row)}>Edit</button>
        <button className="table-action" disabled={privateView} onClick={() => remove("Remove saved scenario?", `Remove the ${row.data.name} scenario.`,
          async () => { await change({ kind: "remove", record: "scenario", id: row.id }); setCompare(undefined); })}>Remove</button></li>)}
    </ul></section>}
    {editing && <ScenarioEditor row={editing === "new" ? undefined : editing} data={data} close={() => setEditing(undefined)}
      change={async (command) => { await change(command); setCompare(undefined); }} />}
  </div>;
}

function ScenarioComparison({ names, results, privateView }: { names: string[]; results: ScenarioEstimate[]; privateView: boolean }) {
  const rows = [
    ["Regular estimated take-home", "takeHome"], ["Monthly cash flow after fully applied choices", "recurringMonthlyCash"],
    ["Monthly room after planned goal and trip funding", "fundingRoom"], ["Upfront costs and loan payoffs", "expectedOneTime"],
    ["Change in monthly commitments", "newMonthlyCommitments"], ["Assets after upfront choices", "assetsAfter"],
    ["Debt after upfront choices", "debtAfter"], ["Net worth after upfront choices", "netWorthAfter"], ["Moderate retirement forecast", "retirement"],
  ] as const;
  return <div className="finance-preview">
    <div className="finance-table"><table><thead><tr><th>Projected result</th>{names.map((name, index) => <th key={index}>{name}</th>)}</tr></thead>
      <tbody>{rows.map(([label, key]) => <tr key={key}><th scope="row">{label}</th>{results.map((result, index) => <td key={index}>
        {moneyDisplay(result[key], privateView)}{key === "retirement" && result.retirementAccount && <small>{result.retirementAccount}</small>}
      </td>)}</tr>)}</tbody></table></div>
    {results.some((result) => result.missingConversions.length) && <p className="feedback">Enter exchange rates for {results.flatMap((result) => result.missingConversions).filter((item, index, values) => values.indexOf(item) === index).join(", ")} to complete the comparison.</p>}
    {results.some((result) => result.stateAmountMissing) && <p>Take-home estimates exclude unentered state withholding.</p>}
    <p>The upfront comparison assumes the selected choices happen together. The forecast uses their scheduled dates, recorded loan terms, a constant income and expense baseline, payroll retirement savings, and the asset growth assumption.</p>
    <div className="finance-two">{results.map((result, index) => <div className="finance-preview" key={index}>
      <h3>{names[index]} · Household net worth forecast</h3>
      {result.balanceBasis && <p>Starting point · {result.balanceBasis}</p>}
      {result.history.length ? <InvestmentChart history={result.history.map((point) => ({ date: point.date, equity: point.netWorth,
        netContributions: "0", returnIndex: null, returnBase: null, benchmarkPrice: null }))} compactView privateView={privateView} />
        : <p>A complete forecast needs income, current balances, and converted budgets for all selected vacations.</p>}
    </div>)}</div>
  </div>;
}

function ScenarioEditor({ row, data, close, change }: { row?: SavedPlan<Scenario>; data: PlanningData; close: () => void; change: ChangePlan }) {
  const initial = row?.data;
  const [preview, setPreview] = useState<{ name: string; result: ScenarioEstimate }>();
  function read(form: FormData): Scenario {
    return { name: fieldText(form, "name"), salary: optionalMoney(form, "salary", "Annual salary"),
      traditional401k: optionalMoney(form, "traditional", "Traditional 401(k) contribution"),
      monthlyChange: exactDecimal(fieldText(form, "monthly") || "0", 2, "Monthly change", true),
      immediateSpend: fieldMoney(form, "immediate", "Immediate spending"), purchaseIds: form.getAll("purchases").map(String),
      tripIds: form.getAll("trips").map(String), payoffLoanIds: form.getAll("loans").map(String), retirementAccount: fieldText(form, "retirement") || null,
      years: Number(form.get("years")), annualGrowthBps: Number(exactDecimal(fieldText(form, "growth") || "0", 2, "Asset growth", true)) };
  }
  return <FinanceDialog title={initial ? "Edit what-if scenario" : "Create what-if scenario"} close={close}
    submit={(form) => change({ kind: "scenario", id: row?.id ?? null, data: read(form) })}
    previewLabel="Preview scenario" preview={async (form) => {
      const scenario = read(form);
      setPreview({ name: scenario.name, result: await invoke<ScenarioEstimate>("planning_estimate_scenario", { scenario }) });
    }}>
    <div className="finance-fields">
      <TextField name="name" label="Scenario name" value={initial?.name} required autoFocus />
      <MoneyField name="salary" label="Annual salary override (USD)" value={initial?.salary} />
      <MoneyField name="traditional" label="Annual traditional 401(k) contribution override (USD)" value={initial?.traditional401k} />
      <DecimalField name="monthly" label="Change in monthly expenses (USD, can be negative)" places={2} amount={initial?.monthlyChange} />
      <MoneyField name="immediate" label="Immediate spending (USD)" value={initial?.immediateSpend} />
      <ChoiceField name="retirement" label="Retirement account to project" choices={{ "": "None", ...Object.fromEntries(data.retirement.map(({ id, name }) => [id, name])) }}
        value={initial?.retirementAccount ?? ""} />
      <label className="field">Years to forecast<input name="years" type="number" min="1" max="40" defaultValue={initial?.years ?? 10} required /></label>
      <DecimalField name="growth" label="Annual household asset growth (%)" places={2} amount={initial ? String(initial.annualGrowthBps) : "0"} />
    </div>
    <div className="finance-two">
      <ScenarioChoices field="purchases" label="Include planned purchases" entries={data.purchases.map(({ id, data }) => ({ id, name: data.name }))} selected={initial?.purchaseIds} />
      <ScenarioChoices field="trips" label="Include vacations" entries={data.trips.map(({ id, data }) => ({ id, name: data.name }))} selected={initial?.tripIds} />
      <ScenarioChoices field="loans" label="Pay off these loans now" entries={data.loans} selected={initial?.payoffLoanIds} />
    </div>
    <p>Salary and 401(k) overrides recalculate payroll estimates using the active profile. An actual take-home override applies only when salary and deductions stay at their recorded levels.</p>
    {preview && <ScenarioComparison names={[preview.name]} results={[preview.result]} privateView={false} />}
  </FinanceDialog>;
}

function ScenarioChoices({ field, label, entries, selected }: { field: string; label: string; entries: Choice[]; selected?: string[] }) {
  return <fieldset className="plan-choice-group"><legend>{label}</legend>
    {entries.length ? <div className="plan-checks">{entries.map(({ id, name }) => <label className="finance-check" key={id}>
      <input type="checkbox" name={field} value={id} defaultChecked={selected?.includes(id)} /> {name}
    </label>)}</div> : <p>No eligible records.</p>}
  </fieldset>;
}

const stateCodes = "AL AK AZ AR CA CO CT DE DC FL GA HI ID IL IN IA KS KY LA ME MD MA MI MN MS MO MT NE NV NH NJ NM NY NC ND OH OK OR PA RI SC SD TN TX UT VT VA WA WV WI WY".split(" ");
const states = { "": "Choose a state (optional)", ...Object.fromEntries(stateCodes.map((state) => [state, state])) };
const years = { 2025: "2025", 2026: "2026", 2027: "2027" };

export function TaxView({ data, privateView, change, remove }: Props) {
  const [editing, setEditing] = useState<PlanRow<TaxDraft, TaxEstimate> | "new" | "income">();
  return <div className="finance-stack">
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Tax estimates</h2><div className="actions">
      <button className="action" disabled={privateView || !data.defaultTax} onClick={() => setEditing("income")}>Start from active income</button>
      <button className="action primary" disabled={privateView} onClick={() => setEditing("new")}><Plus size={16} /> Add tax estimate</button>
    </div></div>
      <p>Estimate US federal ordinary income tax for 2025–2027. Enter your own state liability and payments if you want a state balance. Use federal withholding and estimated payments separately from income tax.</p>
      <button className="surface-link" onClick={() => void invoke("planning_open_source", { url: "https://www.irs.gov/publications/p505" })}>IRS withholding and estimated tax guidance</button>
    </section>
    {data.taxes.map((row) => <section className="surface finance-panel" key={row.id}>
      <div className="finance-toolbar"><div><h2>{row.data.name}</h2><p>{row.data.year} · {filingStatuses[row.data.filing]}{row.data.jurisdiction ? ` · ${row.data.jurisdiction}` : ""}</p></div>
        <div className="actions"><button className="action" disabled={privateView} onClick={() => setEditing(row)}>Edit tax estimate</button>
          <button className="table-action" disabled={privateView} onClick={() => remove("Remove tax estimate?", `Remove the estimate for ${row.data.name}.`,
            () => change({ kind: "remove", record: "tax", id: row.id }))}>Remove</button></div></div>
      <TaxFigures estimate={row.result} privateView={privateView} />
    </section>)}
    {editing && <TaxEditor row={typeof editing === "object" ? editing : undefined} prefill={editing === "income" ? data.defaultTax ?? undefined : undefined}
      close={() => setEditing(undefined)} change={change} />}
  </div>;
}

function TaxFigures({ estimate, privateView }: { estimate: TaxEstimate; privateView: boolean }) {
  const settlement = (value: string | null, level: string): [string, string | null] => value !== null && BigInt(value) < 0n
    ? [`${level} estimated overpayment`, (-BigInt(value)).toString()] : [`${level} estimated balance due`, value];
  return <Metrics privateView={privateView} values={[["Deduction used", estimate.deduction], ["Taxable ordinary income", estimate.taxableIncome],
    ["Federal income tax before credits", estimate.incomeTaxBeforeCredits], ["Estimated federal liability", estimate.federalLiability],
    ["Federal paid and withheld", estimate.federalPaid], settlement(estimate.federalBalance, "Federal"), settlement(estimate.stateBalance, "State")]} />;
}

function optionalMoney(values: FormData, key: string, label: string) {
  return fieldText(values, key) ? fieldMoney(values, key, label) : null;
}

function TaxEditor({ row, prefill, close, change }: { row?: PlanRow<TaxDraft, TaxEstimate>; prefill?: TaxDraft; close: () => void; change: ChangePlan }) {
  const draft = row?.data ?? prefill;
  const [preview, setPreview] = useState<TaxEstimate>();
  function read(form: FormData): TaxDraft {
    return { name: fieldText(form, "name"), year: Number(form.get("year")), filing: fieldChoice(form, "filing"), jurisdiction: fieldText(form, "state"),
      ordinaryIncome: fieldMoney(form, "income", "Ordinary income"), pretaxAdjustments: fieldMoney(form, "adjustments", "Pre-tax adjustments"),
      deductionOverride: optionalMoney(form, "deduction", "Deduction override"), nonrefundableCredits: fieldMoney(form, "credits", "Credits"),
      otherFederalTax: fieldMoney(form, "other", "Other federal tax"), federalWithheld: fieldMoney(form, "withheld", "Federal withholding"),
      estimatedPayments: fieldMoney(form, "paid", "Estimated federal payments"), stateLiability: optionalMoney(form, "stateTax", "State liability"),
      statePaid: optionalMoney(form, "statePaid", "State payments") };
  }
  return <FinanceDialog title={row ? "Edit tax estimate" : "Add tax estimate"} close={close} submit={(form) => change({ kind: "tax", id: row?.id ?? null, data: read(form) })}
    previewLabel="Preview tax estimate" preview={async (form) => setPreview(await invoke<TaxEstimate>("planning_estimate_tax", { draft: read(form) }))}>
    <div className="finance-fields">
      <TextField name="name" label="Estimate name" value={draft?.name} required autoFocus />
      <ChoiceField name="year" label="Tax year" choices={years} value={String(draft?.year ?? Math.min(2027, Math.max(2025, new Date().getFullYear())))} />
      <ChoiceField name="filing" label="Filing status" choices={filingStatuses} value={draft?.filing} />
      <ChoiceField name="state" label="State jurisdiction" choices={states} value={draft?.jurisdiction ?? ""} />
      <MoneyField name="income" label="Annual ordinary income (USD)" value={draft?.ordinaryIncome} required />
      <MoneyField name="adjustments" label="Pre-tax reductions and adjustments (USD)" value={draft?.pretaxAdjustments} />
      <MoneyField name="deduction" label="Deduction override (optional, USD)" value={draft?.deductionOverride} />
      <MoneyField name="credits" label="Eligible nonrefundable federal credits (USD)" value={draft?.nonrefundableCredits} />
      <MoneyField name="other" label="Other federal tax you calculated (USD)" value={draft?.otherFederalTax} />
      <MoneyField name="withheld" label="Federal withholding (USD)" value={draft?.federalWithheld} />
      <MoneyField name="paid" label="Federal estimated payments (USD)" value={draft?.estimatedPayments} />
      <MoneyField name="stateTax" label="Estimated state liability (USD, optional)" value={draft?.stateLiability} />
      <MoneyField name="statePaid" label="State withholding and payments (USD, optional)" value={draft?.statePaid} />
    </div>
    <p>A blank deduction uses the basic standard deduction. Enter an eligible total to model itemized or additional deductions. Payroll taxes, special income rules, refundable credits, and penalty calculations are outside this ordinary-income estimate.</p>
    {preview && <section className="finance-preview" aria-live="polite"><h3>Tax estimate preview</h3><TaxFigures estimate={preview} privateView={false} /></section>}
  </FinanceDialog>;
}
