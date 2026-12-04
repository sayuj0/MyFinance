import { invoke } from "@tauri-apps/api/core";
import { Plus } from "lucide-react";
import { useState } from "react";
import { ChoiceField, DateField, FinanceDialog, Metrics, MoneyField, ScheduleFields, TextField,
  fieldChoice, fieldMoney, fieldText, moneyDisplay, readSchedule } from "./finance-forms";
import type { Remove } from "./finance-forms";
import { amountInCurrency, buckets, currencies, currencyDecimals, localPlusDays, priorities, progressLabels, tripCosts } from "./planning-data";
import type { Allocation, ChangePlan, FundingProgress, Goal, PlanFunding, PlanningData, PlanRow, Trip, TripResult } from "./planning-data";
import { formatSnapshotDate, localDate } from "./overview-data";
import { displayError } from "./workspace";
import { DecimalField } from "./wealth-holdings";
import { decimalInput, exactDecimal } from "./wealth-data";

type Props = { data: PlanningData; privateView: boolean; change: ChangePlan; remove: Remove };
type EmergencyResult = { monthly: string; target: string };

export function GoalsView({ data, privateView, change, remove }: Props) {
  const [editing, setEditing] = useState<PlanRow<Goal, FundingProgress> | "new">();
  const [emergency, setEmergency] = useState(false);
  const [prefill, setPrefill] = useState<string>();
  return <div className="finance-stack">
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Savings progress</h2>
      <div className="actions"><button className="action" disabled={privateView} onClick={() => setEmergency(true)}>Emergency fund calculator</button>
        <button className="action primary" disabled={privateView} onClick={() => { setPrefill(undefined); setEditing("new"); }}><Plus size={16} /> Add savings goal</button></div>
    </div>
      <Metrics privateView={privateView} values={[["Saved toward goals", data.summary.goalSaved], ["Total targets", data.summary.goalTarget],
        ["Monthly room after goal and vacation plans", data.summary.cashAfterFunding]]} />
      {data.goals.length === 0 && <p>No savings goals yet.</p>}
    </section>
    {!!data.goals.length && <div className="plan-cards">{data.goals.map((item) => <section className="surface finance-panel" key={item.id}>
      <div className="finance-toolbar"><div><h2>{item.data.name}</h2><p>{priorities[item.data.funding.priority]} · Target {formatSnapshotDate(item.data.deadline)}</p></div>
        <div className="actions"><button className="action" disabled={privateView} onClick={() => setEditing(item)}>Edit goal</button>
          <button className="table-action" disabled={privateView} onClick={() => remove("Remove savings goal?", `Remove the plan for ${item.data.name}.`,
            () => change({ kind: "remove", record: "goal", id: item.id }))}>Remove</button></div></div>
      <ProgressView result={item.result} saved={item.data.funding.saved} target={item.data.target} privateView={privateView} />
      {item.data.accountId && <p>Linked to {data.accounts.find((account) => account.id === item.data.accountId)?.name}.</p>}
    </section>)}</div>}
    <FundingImpacts data={data} privateView={privateView} />
    {editing && <GoalEditor row={editing === "new" ? undefined : editing} emergencyTarget={editing === "new" ? prefill : undefined}
      accounts={data.accounts} change={change} close={() => setEditing(undefined)} />}
    {emergency && <EmergencyCalculator data={data} close={() => setEmergency(false)} target={(value) => {
      setEmergency(false); setPrefill(value); setEditing("new");
    }} />}
  </div>;
}

export function VacationsView({ data, privateView, change, remove }: Props) {
  const [editing, setEditing] = useState<PlanRow<Trip, TripResult> | "new">();
  const [selection, setSelection] = useState<string[]>([]);
  const [sourceError, setSourceError] = useState<string>();
  const comparison = selection.map((id) => data.trips.find((item) => item.id === id)).filter((item) => item !== undefined);
  function toggle(id: string) {
    setSelection((current) => current.includes(id) ? current.filter((item) => item !== id) : [...current, id].slice(-3));
  }
  function source(url: string) {
    setSourceError(undefined);
    void invoke("planning_open_source", { url }).catch((error) => setSourceError(displayError(error)));
  }
  return <div className="finance-stack">
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Vacation savings</h2>
      <button className="action primary" disabled={privateView} onClick={() => setEditing("new")}><Plus size={16} /> Plan a vacation</button></div>
      <Metrics privateView={privateView} values={[["Saved for vacations", data.summary.tripSaved], ["Estimated trip budgets in USD", data.summary.tripBudget],
        ["Monthly room after goal and vacation plans", data.summary.cashAfterFunding]]} />
      {data.trips.length === 0 && <p>No vacation plans yet.</p>}
      {data.summary.unfundedTrips > 0 && <p>Add exchange rates to calculate the USD budgets for {data.summary.unfundedTrips} {data.summary.unfundedTrips === 1 ? "trip" : "trips"}.</p>}
    </section>
    {sourceError && <p className="feedback dangerous" role="alert">{sourceError}</p>}
    {!!data.trips.length && <div className="plan-cards">{data.trips.map((item) => {
      const trip = item.data;
      const code = trip.currency === "OTHER" ? trip.otherCurrency ?? "" : trip.currency;
      const decimals = currencyDecimals(trip.currency, trip.otherDecimals ?? 2);
      return <section className="surface finance-panel" key={item.id}>
        <div className="finance-toolbar"><div><h2>{trip.name}</h2><p>{trip.departure} → {trip.destination} · {trip.travelers} {trip.travelers === 1 ? "traveler" : "travelers"} · {item.result.days} days</p></div>
          <div className="actions"><button className="action" aria-pressed={selection.includes(item.id)} onClick={() => toggle(item.id)}>Compare</button>
            <button className="action" disabled={privateView} onClick={() => setEditing(item)}>Edit trip</button>
            <button className="table-action" disabled={privateView} onClick={() => remove("Remove vacation plan?", `Remove the plan for ${trip.name}.`,
              () => change({ kind: "remove", record: "trip", id: item.id }))}>Remove</button></div></div>
        <p>{formatSnapshotDate(trip.leave)} to {formatSnapshotDate(trip.returnOn)}</p>
        <p>Estimated trip budget <strong>{privateView ? "••••" : amountInCurrency(item.result.localTotal, code, decimals)}</strong>
          {trip.exchange && ` · Exchange rate dated ${formatSnapshotDate(trip.exchange.asOf)}`}</p>
        {item.result.progress && item.result.totalUsd !== null ? <ProgressView result={item.result.progress}
          saved={trip.funding.saved} target={item.result.totalUsd} privateView={privateView} /> : <p>Add a dated exchange rate to calculate savings in USD.</p>}
        <details className="finance-details"><summary>Cost breakdown and assumptions</summary>
          <dl className="widget-metrics">{Object.entries(tripCosts).map(([key, label]) => <div key={key}><dt>{label}</dt><dd>
            {privateView ? "••••" : amountInCurrency(trip.costs[key as keyof typeof tripCosts], code, decimals)}</dd></div>)}</dl>
          {trip.familyLodging && <p>Family provides accommodation.</p>}
          {trip.assumptions && <p>{trip.assumptions}</p>}
          {trip.sourceUrl && trip.sourceDate && <button className="table-action" onClick={() => source(trip.sourceUrl!)}>Open cost source · {formatSnapshotDate(trip.sourceDate!)}</button>}
          {trip.exchange && <button className="table-action" onClick={() => source(trip.exchange!.source)}>Open exchange-rate source</button>}
        </details>
      </section>;
    })}</div>}
    {comparison.length > 0 && <section className="surface finance-panel"><h2>Vacation comparison</h2>
      <div className="finance-table"><table><thead><tr><th>Trip</th><th>Days</th><th>Estimated USD budget</th><th>Per traveler</th><th>Still needed</th><th>Per paycheck</th></tr></thead>
        <tbody>{comparison.map((item) => <tr key={item.id}><th scope="row">{item.data.name}</th><td>{item.result.days}</td>
          <td>{moneyDisplay(item.result.totalUsd, privateView)}</td><td>{moneyDisplay(item.result.perPersonUsd, privateView)}</td>
          <td>{moneyDisplay(item.result.progress?.remaining, privateView)}</td><td>{moneyDisplay(item.result.progress?.requiredPerPaycheck, privateView)}</td></tr>)}</tbody>
      </table></div>
    </section>}
    <FundingImpacts data={data} privateView={privateView} />
    {editing && <TripEditor row={editing === "new" ? undefined : editing} change={change} close={() => setEditing(undefined)} />}
  </div>;
}

function ProgressView({ result, saved, target, privateView }: { result: FundingProgress; saved: string; target: string; privateView: boolean }) {
  return <>
    <div className="finance-toolbar"><p className={`plan-status status-${result.status}`}>{progressLabels[result.status]}</p>
      {!privateView && <><progress className="plan-progress" aria-label="Funding progress" max={10000} value={result.percentBps} />
        <strong>{decimalInput(String(result.percentBps), 2)}%</strong></>}</div>
    <Metrics privateView={privateView} values={[["Saved", saved], ["Target", target], ["Remaining", result.remaining],
      ["Required per scheduled paycheck", result.requiredPerPaycheck], ["Average planned monthly contribution", result.plannedMonthly]]} />
    {result.completion && <p>Projected completion {formatSnapshotDate(result.completion)}.</p>}
  </>;
}

function FundingImpacts({ data, privateView }: { data: PlanningData; privateView: boolean }) {
  if (!data.impacts.length) return null;
  return <section className="surface finance-panel"><h2>How plans share monthly cash flow</h2>
    <p>Estimated cash after required expenses, debt payments, and discretionary allowance is assigned by priority, then target date. This preview gives an estimate of coverage.</p>
    <div className="finance-table"><table><thead><tr><th>Plan</th><th>Priority</th><th>Planned monthly</th><th>Covered by cash flow</th><th>Shortfall</th></tr></thead>
      <tbody>{data.impacts.map((row) => <tr key={row.id}><th scope="row">{row.name}</th><td>{priorities[row.priority]}</td>
        <td>{moneyDisplay(row.plannedMonthly, privateView)}</td><td>{moneyDisplay(row.coveredMonthly, privateView)}</td>
        <td>{moneyDisplay(row.coveredMonthly === null ? null : String(BigInt(row.plannedMonthly) - BigInt(row.coveredMonthly)), privateView)}</td>
      </tr>)}</tbody></table></div>
  </section>;
}

function FundingFields({ funding }: { funding?: PlanFunding }) {
  return <div className="finance-fields">
    <MoneyField name="saved" label="Amount already saved (USD)" value={funding?.saved} />
    <ChoiceField name="priority" label="Priority" choices={priorities} value={funding?.priority ?? "normal"} />
    <MoneyField name="contribution" label="Planned contribution (USD)" value={funding?.contribution} />
    <ScheduleFields schedule={funding?.schedule} firstLabel="Contribution schedule starts" frequencyLabel="Contribution frequency" />
  </div>;
}

function readFunding(values: FormData): PlanFunding {
  return { saved: fieldMoney(values, "saved", "Amount saved"), contribution: fieldMoney(values, "contribution", "Planned contribution"),
    priority: fieldChoice(values, "priority"), schedule: readSchedule(values) };
}

function GoalEditor({ row, emergencyTarget, accounts, change, close }: {
  row?: PlanRow<Goal, FundingProgress>; emergencyTarget?: string; accounts: PlanningData["accounts"]; change: ChangePlan; close: () => void;
}) {
  const goal = row?.data;
  return <FinanceDialog title={goal ? "Edit savings goal" : "Add savings goal"} close={close} submit={(values) => change({ kind: "goal", id: row?.id ?? null,
    data: { name: fieldText(values, "name"), target: fieldMoney(values, "target", "Target"), deadline: fieldText(values, "deadline"),
      accountId: fieldText(values, "accountId") || null, funding: readFunding(values) } })}>
    <div className="finance-fields">
      <TextField name="name" label="Goal name" value={goal?.name ?? (emergencyTarget ? "Emergency fund" : undefined)} required autoFocus />
      <MoneyField name="target" label="Target amount (USD)" value={goal?.target ?? emergencyTarget} required />
      <DateField name="deadline" label="Target date" value={goal?.deadline ?? localPlusDays(90)} required />
      <ChoiceField name="accountId" label="Associated account" choices={{ "": "None", ...Object.fromEntries(accounts.map(({ id, name }) => [id, name])) }} value={goal?.accountId ?? ""} />
    </div>
    <FundingFields funding={goal?.funding} />
    <p>Update the saved amount when money has actually been set aside. Linking an account leaves its balance and net worth records intact.</p>
  </FinanceDialog>;
}

function EmergencyCalculator({ data, close, target }: { data: PlanningData; close: () => void; target: (value: string) => void }) {
  const [result, setResult] = useState<EmergencyResult>();
  return <FinanceDialog title="Emergency fund calculator" close={close} previewLabel="Calculate reserve" preview={async (values) => {
    setResult(await invoke<EmergencyResult>("planning_emergency", { months: Number(values.get("months")),
      expenseIds: values.getAll("expenses").map(String), includeLoans: values.has("includeLoans"),
      additional: fieldMoney(values, "additional", "Additional essentials") }));
  }}>
    <div className="finance-fields"><label className="field">Months of essential spending<input name="months" type="number" min="1" max="36" defaultValue="6" required /></label>
      <MoneyField name="additional" label="Other monthly essentials (USD)" /></div>
    <p>Choose which active bills your reserve needs to cover.</p>
    <div className="plan-checks">{data.emergencyExpenses.map((expense) => <label key={expense.id} className="finance-check">
      <input type="checkbox" name="expenses" value={expense.id} defaultChecked={expense.suggestedEssential} /> {expense.name} · {moneyDisplay(expense.monthly, false)} per month
    </label>)}</div>
    <label className="finance-check"><input type="checkbox" name="includeLoans" /> Include required loan payments</label>
    {result && <section className="finance-preview" aria-live="polite"><Metrics privateView={false}
      values={[["Essential monthly spending", result.monthly], ["Reserve target", result.target]]} />
      <button type="button" className="action" disabled={result.target === "0" || BigInt(result.target) > 9_007_199_254_740_991n}
        onClick={() => target(result.target)}>Use as a savings target</button></section>}
  </FinanceDialog>;
}

function TripEditor({ row, close, change }: { row?: PlanRow<Trip, TripResult>; close: () => void; change: ChangePlan }) {
  const initial = row?.data;
  const [currency, setCurrency] = useState<Trip["currency"]>(initial?.currency ?? "USD");
  const [otherPlaces, setOtherPlaces] = useState(initial?.otherDecimals ?? 2);
  const [family, setFamily] = useState(initial?.familyLodging ?? false);
  const places = currencyDecimals(currency, otherPlaces);
  return <FinanceDialog title={initial ? "Edit vacation" : "Plan a vacation"} close={close}
    submit={(values) => change({ kind: "trip", id: row?.id ?? null, data: {
      name: fieldText(values, "name"), destination: fieldText(values, "destination"), departure: fieldText(values, "departure"),
      leave: fieldText(values, "leave"), returnOn: fieldText(values, "returnOn"), travelers: Number(values.get("travelers")), currency,
      otherCurrency: currency === "OTHER" ? fieldText(values, "otherCurrency").toUpperCase() : null, otherDecimals: currency === "OTHER" ? otherPlaces : null,
      exchange: currency !== "USD" && fieldText(values, "exchangeRate") ? { usdRateUnits: exactDecimal(fieldText(values, "exchangeRate"), 8, "USD exchange rate"),
        asOf: fieldText(values, "exchangeDate"), source: fieldText(values, "exchangeSource") } : null,
      familyLodging: family, costs: Object.fromEntries(Object.entries(tripCosts).map(([key, label]) =>
        [key, key === "lodging" && family ? "0" : exactDecimal(fieldText(values, key) || "0", places, label)])) as Trip["costs"],
      funding: readFunding(values), assumptions: fieldText(values, "assumptions"), sourceUrl: fieldText(values, "sourceUrl") || null,
      sourceDate: fieldText(values, "sourceDate") || null,
    } })}>
    <div className="finance-fields">
      <TextField name="name" label="Trip or scenario name" value={initial?.name} required autoFocus />
      <TextField name="destination" label="Destination" value={initial?.destination} required />
      <TextField name="departure" label="Departure location" value={initial?.departure} required />
      <label className="field">Travelers<input type="number" name="travelers" min="1" max="500" defaultValue={initial?.travelers ?? 1} required /></label>
      <DateField name="leave" label="Departure date" value={initial?.leave ?? localPlusDays(90)} required />
      <DateField name="returnOn" label="Return date" value={initial?.returnOn ?? localPlusDays(97)} required />
      <ChoiceField name="currency" label="Budget currency" choices={currencies} value={currency} onChange={(value) => setCurrency(value as Trip["currency"])} />
      <label className="finance-check"><input name="family" type="checkbox" checked={family} onChange={(event) => setFamily(event.target.checked)} /> Family provides accommodation</label>
      {currency === "OTHER" && <><TextField name="otherCurrency" label="Three-letter currency code" value={initial?.otherCurrency ?? undefined} required />
        <label className="field">Currency decimal places<select value={otherPlaces} onChange={(event) => setOtherPlaces(Number(event.target.value))}>
          {[0, 1, 2, 3].map((places) => <option key={places}>{places}</option>)}</select></label></>}
    </div>
    <details className="finance-details" open><summary>Estimated costs for the whole group</summary>
      <div className="finance-fields">{Object.entries(tripCosts).filter(([key]) => key !== "lodging" || !family).map(([key, label]) =>
        <DecimalField key={`${currency}-${places}-${key}`} name={key} label={label} places={places} hint="0"
          amount={initial?.currency === currency && places === currencyDecimals(initial.currency, initial.otherDecimals ?? 2) ? initial.costs[key as keyof typeof tripCosts] : undefined} />)}</div>
    </details>
    {currency !== "USD" && <div className="finance-fields" key={currency}>
      <DecimalField name="exchangeRate" label="USD per 1 budget currency unit (optional)" places={8} amount={initial?.currency === currency ? initial.exchange?.usdRateUnits : undefined} />
      <DateField name="exchangeDate" label="Exchange rate date" value={initial?.currency === currency ? initial.exchange?.asOf ?? localDate() : localDate()} />
      <label className="field">Exchange rate source URL<input name="exchangeSource" maxLength={500}
        defaultValue={initial?.currency === currency ? initial.exchange?.source : undefined} /></label>
    </div>}
    <FundingFields funding={initial?.funding} />
    <div className="finance-fields"><label className="field">Cost source URL<input name="sourceUrl" maxLength={500} defaultValue={initial?.sourceUrl ?? ""} /></label>
      <DateField name="sourceDate" label="Cost source date" value={initial?.sourceDate} /></div>
    <label className="field">Budget assumptions<textarea name="assumptions" rows={3} maxLength={2000}
      defaultValue={initial?.assumptions} placeholder="Season, lodging style, rates, or family accommodation" /></label>
    <p>Trip prices are estimates. USD savings projections use the dated exchange rate you enter.</p>
  </FinanceDialog>;
}

export function AllocationView({ data, privateView, change, remove }: Props) {
  const [editing, setEditing] = useState<PlanRow<Allocation, string | null> | "new">();
  const allocation = data.allocation;
  return <div className="finance-stack">
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Regular paycheck plan</h2>
      <button className="action primary" disabled={privateView} onClick={() => setEditing("new")}><Plus size={16} /> Add allocation</button></div>
      <Metrics privateView={privateView} values={[["Regular take-home", allocation.takeHome], ["Recurring bill reserve", allocation.billReserve],
        ["Required loan reserve", allocation.loanReserve], ["Discretionary allowance reserve", allocation.discretionaryReserve],
        ["Available for allocations", allocation.available], ["Allocated per check", allocation.assigned], ["Unallocated per check", allocation.unallocated]]} />
      {allocation.overBudget && <p role="status" className="feedback dangerous">Planned amounts exceed the available regular paycheck.</p>}
      {!data.hasIncome && <p>Set an active income profile to calculate available pay and percentage allocations.</p>}
      {allocation.stateAmountMissing && <p>The estimated paycheck excludes unentered state withholding.</p>}
      <p>Required bills and loan payments are reserved automatically. Percentage allocations use the amount available after those reserves. Use the goal and trip plans as a reference for these separate paycheck earmarks.</p>
    </section>
    <section className="surface finance-panel"><h2>Saved allocations</h2>
      {allocation.lines.length ? <ul className="finance-records">{allocation.lines.map((row) => <li key={row.id}>
        <div><strong>{row.data.name}</strong><p>{buckets[row.data.bucket]} · {row.data.amount.mode === "fixed" ? "Fixed per check" :
          privateView ? "Percentage" : `${decimalInput(String(row.data.amount.bps), 2)}% of available pay`}</p></div>
        <strong className="finance-record-amount">{moneyDisplay(row.result, privateView)}</strong>
        <div className="actions"><button className="action" disabled={privateView} onClick={() => setEditing(row)}>Edit</button>
          <button className="table-action" disabled={privateView} onClick={() => remove("Remove allocation?", `Remove ${row.data.name} from the paycheck plan.`,
            () => change({ kind: "remove", record: "allocation", id: row.id }))}>Remove</button></div>
      </li>)}</ul> : <p>No paycheck allocations yet.</p>}
    </section>
    {editing && <AllocationEditor row={editing === "new" ? undefined : editing} close={() => setEditing(undefined)} change={change} />}
  </div>;
}

function AllocationEditor({ row, close, change }: { row?: PlanRow<Allocation, string | null>; close: () => void; change: ChangePlan }) {
  const allocation = row?.data;
  const [mode, setMode] = useState(allocation?.amount.mode ?? "fixed");
  return <FinanceDialog title={row ? "Edit paycheck allocation" : "Add paycheck allocation"} close={close}
    submit={(form) => change({ kind: "allocation", id: row?.id ?? null, data: { name: fieldText(form, "name"), bucket: fieldChoice(form, "bucket"),
      amount: mode === "fixed" ? { mode, amount: fieldMoney(form, "amount", "Amount") } : { mode, bps: Number(exactDecimal(fieldText(form, "percent"), 2, "Percentage")) } } })}>
    <div className="finance-fields">
      <TextField name="name" label="Allocation name" value={allocation?.name} required autoFocus />
      <ChoiceField name="bucket" label="Category" choices={buckets} value={allocation?.bucket} />
      <ChoiceField name="mode" label="Allocation method" choices={{ fixed: "Fixed dollar amount", percent: "Percentage of available pay" }}
        value={mode} onChange={(value) => setMode(value as typeof mode)} />
      {mode === "fixed" ? <MoneyField name="amount" label="Fixed per check (USD)" value={allocation?.amount.mode === "fixed" ? allocation.amount.amount : undefined} required />
        : <DecimalField name="percent" label="Percent of available pay" places={2} amount={allocation?.amount.mode === "percent" ? String(allocation.amount.bps) : undefined} required />}
    </div>
  </FinanceDialog>;
}
