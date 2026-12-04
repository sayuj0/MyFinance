import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ChoiceField, FinanceDialog, Metrics, MoneyField, fieldChoice, fieldMoney, fieldText, moneyDisplay } from "./finance-forms";
import type { Remove } from "./finance-forms";
import { frequencies, sources } from "./finance-data";
import { formatSnapshotDate } from "./overview-data";
import { displayError } from "./workspace";
import { InvestmentChart } from "./wealth-charts";
import { DecimalField } from "./wealth-holdings";
import { decimalInput, exactDecimal, readWeights, retirementTypes, writeWeights } from "./wealth-data";
import type { HistoryPoint, InvestmentChange, InvestmentData, Plan, Projection, RetirementAccount } from "./wealth-data";

const scenarioLabels = { conservative: "Conservative", moderate: "Moderate", optimistic: "Optimistic" };

export function RetirementView({ data, privateView, change, remove, openAccounts }: {
  data: InvestmentData; privateView: boolean; change: (change: InvestmentChange) => Promise<void>; remove: Remove; openAccounts: () => void;
}) {
  const [editing, setEditing] = useState<RetirementAccount>();
  const [history, setHistory] = useState<{ account: RetirementAccount; series?: HistoryPoint[]; error?: string }>();

  function showHistory(account: RetirementAccount) {
    setHistory({ account });
    if (!account.ledgerEnabled) {
      const unique = new Map<string, HistoryPoint>();
      for (const valuation of account.manualHistory) if (!unique.has(valuation.date)) unique.set(valuation.date, {
        date: valuation.date, equity: valuation.amount, netContributions: "0", returnBase: null, returnIndex: null, benchmarkPrice: null,
      });
      setHistory({ account, series: [...unique.values()].sort((a, b) => a.date.localeCompare(b.date)) });
      return;
    }
    void invoke<HistoryPoint[]>("investment_account_history", { accountId: account.id }).then(
      (series) => setHistory((old) => old?.account.id === account.id ? { account, series } : old),
      (failure) => setHistory((old) => old?.account.id === account.id ? { account, error: displayError(failure) } : old),
    );
  }

  return <div className="finance-stack">
    {!data.retirement.length && <section className="surface finance-panel"><h2>Add a retirement account</h2>
      <p>Choose Retirement as the account type. Enter a manual balance or keep a ledger of its public securities and investment cash.</p>
      <button className="surface-link" onClick={openAccounts}>Open Assets &amp; Accounts</button>
    </section>}
    {data.retirement.map((account) => <section className="surface finance-panel" key={account.id}>
      <div className="finance-toolbar"><div><h2>{account.name}</h2><p>{account.plan ? retirementTypes[account.plan.accountType] : "Retirement account"}
        {account.date && account.provenance ? ` · ${sources[account.provenance]} · ${formatSnapshotDate(account.date)}` : ""}</p></div>
        <div className="actions"><button className="action" onClick={() => showHistory(account)}>Balance history</button>
          <button className="action primary" disabled={privateView} onClick={() => setEditing(account)}>{account.plan ? "Edit retirement plan" : "Create retirement plan"}</button>
          {account.plan && <button className="action" disabled={privateView} onClick={() => remove("Remove retirement plan?",
            `Remove the forecast assumptions for ${account.name}. The account and its recorded activity will stay in the workspace.`,
            () => change({ kind: "removePlan", accountId: account.id }))}>Remove plan</button>}
        </div></div>
      <Metrics privateView={privateView} values={[["Current balance", account.value],
        ["Employee contributions recorded", account.employeeContributions], ["Employer contributions recorded", account.employerContributions]]} />
      {!privateView && !!account.plan?.targetAllocation.length && <p>Target allocation · {account.plan.targetAllocation.map(({ label, bps }) =>
        `${label} ${decimalInput(String(bps), 2)}%`).join(" · ")}</p>}
      {account.projectionStatus && <p>{account.projectionStatus}</p>}
      {account.projection && <Forecast projection={account.projection} privateView={privateView} />}
    </section>)}
    {editing && <PlanEditor account={editing} activeSalary={data.activeSalary} change={change} close={() => setEditing(undefined)} />}
    {history && <FinanceDialog title={`${history.account.name} balance history`} close={() => setHistory(undefined)}>
      {history.error ? <p role="alert">{history.error}</p> : history.series ? <InvestmentChart history={history.series} privateView={privateView} compactView /> : <p role="status">Loading history…</p>}
    </FinanceDialog>}
  </div>;
}

function Forecast({ projection, privateView }: { projection: Projection; privateView: boolean }) {
  const [scenario, setScenario] = useState<keyof typeof scenarioLabels>("moderate");
  return <section className="finance-preview"><h3>Hypothetical retirement projection</h3>
    <Metrics privateView={privateView} values={[["Starting balance", projection.startingBalance], ["Salary assumed", projection.salaryUsed],
      ["First-year employee contributions", projection.firstYearEmployee], ["First-year employer contributions", projection.firstYearEmployer]]} />
    <div className="finance-table"><table>
      <thead><tr><th>Scenario</th><th>Ending nominal balance</th><th>In today’s dollars</th><th>Vested nominal balance</th></tr></thead>
      <tbody>{(Object.keys(scenarioLabels) as (keyof typeof scenarioLabels)[]).map((choice) => {
        const point = projection[choice].at(-1);
        return <tr key={choice}><th scope="row">{scenarioLabels[choice]}</th><td>{moneyDisplay(point?.balance, privateView)}</td>
          <td>{moneyDisplay(point?.realBalance, privateView)}</td><td>{moneyDisplay(point?.vestedBalance, privateView)}</td></tr>;
      })}</tbody>
    </table></div>
    <details className="finance-details"><summary>Year-by-year projection</summary>
      <div className="chart-ranges" role="group" aria-label="Retirement scenario">
        {(Object.keys(scenarioLabels) as (keyof typeof scenarioLabels)[]).map((choice) => <button type="button" key={choice}
          aria-pressed={choice === scenario} onClick={() => setScenario(choice)}>{scenarioLabels[choice]}</button>)}
      </div>
      <div className="finance-table projection-rows"><table>
        <thead><tr><th>Age</th><th>Nominal balance</th><th>In today’s dollars</th><th>Vested balance</th></tr></thead>
        <tbody>{projection[scenario].map((point) => <tr key={point.age}>
          <th scope="row">{point.age}</th><td>{moneyDisplay(point.balance, privateView)}</td>
          <td>{moneyDisplay(point.realBalance, privateView)}</td><td>{moneyDisplay(point.vestedBalance, privateView)}</td>
        </tr>)}</tbody></table></div>
    </details>
  </section>;
}

function PlanEditor({ account, activeSalary, change, close }: {
  account: RetirementAccount; activeSalary: string | null; change: (change: InvestmentChange) => Promise<void>; close: () => void;
}) {
  const plan = account.plan;
  const [preview, setPreview] = useState<Projection>();

  function read(values: FormData): Plan {
    const amount = (name: string) => fieldMoney(values, name, "Amount");
    const optional = (name: string) => fieldText(values, name) ? amount(name) : null;
    const bps = (name: string, signed = false) => Number(exactDecimal(fieldText(values, name) || "0", 2, "Rate", signed));
    return { accountType: fieldChoice(values, "accountType"), currentAge: Number(values.get("currentAge")),
      retirementAge: Number(values.get("retirementAge")), salary: optional("salary"), salaryGrowthBps: bps("salaryGrowth"),
      employeeBps: bps("employee"), employeeFixed: amount("employeeFixed"), employeeLimit: optional("employeeLimit"), combinedLimit: optional("combinedLimit"),
      matchFirstBps: bps("matchFirst"), matchFirstCapBps: bps("matchFirstCap"), matchSecondBps: bps("matchSecond"), matchSecondCapBps: bps("matchSecondCap"),
      employerCash: amount("employerCash"), employerStock: amount("employerStock"), frequency: fieldChoice(values, "frequency"),
      conservativeBps: bps("conservative", true), moderateBps: bps("moderate", true), optimisticBps: bps("optimistic", true), inflationBps: bps("inflation"),
      initialBalance: optional("initialBalance"), employerBalance: amount("employerBalance"), vestedBps: bps("vested"),
      vestAfterYears: Number(values.get("vestAfter")), gradedVesting: values.has("gradedVesting"),
      targetAllocation: readWeights(fieldText(values, "allocation")),
    };
  }
  const rate = (name: string, label: string, value?: number, fallback?: number) => <DecimalField name={name} label={label}
    places={2} amount={value == null && fallback == null ? undefined : String(value ?? fallback)} hint="0" />;

  return <FinanceDialog title={`${plan ? "Edit" : "Create"} retirement plan for ${account.name}`} close={close}
    submit={(values) => change({ kind: "savePlan", accountId: account.id, plan: read(values) })}
    previewLabel="Preview scenario" preview={async (values) => {
      const result = await invoke<Projection | null>("retirement_preview", { accountId: account.id, plan: read(values) });
      if (!result) throw new Error("Enter a starting balance and salary or record them in Finances.");
      setPreview(result);
    }}>
    <div className="finance-fields">
      <ChoiceField name="accountType" label="Retirement account type" choices={retirementTypes} value={plan?.accountType} />
      <ChoiceField name="frequency" label="Contribution frequency" choices={frequencies} value={plan?.frequency ?? "biweekly"} />
      <label className="field">Current age<input name="currentAge" required type="number" min="16" max="95" defaultValue={plan?.currentAge} /></label>
      <label className="field">Retirement age<input name="retirementAge" required type="number" min="17" max="100" defaultValue={plan?.retirementAge ?? 65} /></label>
      <MoneyField name="initialBalance" label="Starting balance override (USD)" value={plan?.initialBalance} />
      <MoneyField name="salary" label="Annual salary override (USD)" value={plan?.salary} />
      {rate("salaryGrowth", "Annual salary growth (%)", plan?.salaryGrowthBps)}
      {rate("employee", "Employee contribution (% of salary)", plan?.employeeBps)}
      <MoneyField name="employeeFixed" label="Additional employee contribution per year (USD)" value={plan?.employeeFixed} />
      <MoneyField name="employeeLimit" label="Annual employee cap (optional, USD)" value={plan?.employeeLimit} />
      <MoneyField name="combinedLimit" label="Annual combined cap (optional, USD)" value={plan?.combinedLimit} />
    </div>
    <p>Blank overrides use {account.value === null ? "a recorded retirement balance" : "the recorded retirement balance"} and {activeSalary === null ? "an active income profile" : "the active income profile’s salary"}. Enter 0 for a scenario without either amount. Contribution caps are user assumptions.</p>
    <details className="finance-details"><summary>Employer matching and vesting</summary>
      <div className="finance-fields">
        {rate("matchFirst", "First tier match rate (%)", plan?.matchFirstBps)}{rate("matchFirstCap", "First tier limit (% of salary)", plan?.matchFirstCapBps)}
        {rate("matchSecond", "Second tier match rate (%)", plan?.matchSecondBps)}{rate("matchSecondCap", "Second tier additional limit (%)", plan?.matchSecondCapBps)}
        <MoneyField name="employerCash" label="Annual employer cash (USD)" value={plan?.employerCash} />
        <MoneyField name="employerStock" label="Annual employer stock (USD)" value={plan?.employerStock} />
        <MoneyField name="employerBalance" label="Employer portion of starting balance (USD)" value={plan?.employerBalance} />
        {rate("vested", "Employer portion vested today (%)", plan?.vestedBps, 10000)}
        <label className="field">Years until fully vested<input name="vestAfter" type="number" min="0" max="30" defaultValue={plan?.vestAfterYears ?? 0} /></label>
        <label className="finance-check"><input name="gradedVesting" type="checkbox" defaultChecked={plan?.gradedVesting} /> Vest gradually until fully vested</label>
      </div>
      <p>One vesting schedule applies to the projected employer-funded balance. Enter brokerage records separately for actual contributions.</p>
    </details>
    <details className="finance-details" open><summary>Growth and inflation assumptions</summary>
      <div className="finance-fields">
        {rate("conservative", "Conservative annual return (%)", plan?.conservativeBps, 300)}
        {rate("moderate", "Moderate annual return (%)", plan?.moderateBps, 600)}
        {rate("optimistic", "Optimistic annual return (%)", plan?.optimisticBps, 800)}
        {rate("inflation", "Annual inflation (%)", plan?.inflationBps, 250)}
      </div>
      <p>Change retirement age or contributions and preview a comparison without saving. Growth is based on your input rates.</p>
    </details>
    <details className="finance-details"><summary>Target allocation</summary>
      <div className="finance-fields"><label className="field">Optional percentage weights
        <textarea name="allocation" rows={4} defaultValue={writeWeights(plan?.targetAllocation)} /></label></div>
      <p>Enter one target per line, for example <code>US equity | 70</code>. Weights must total 100%. The projection uses the portfolio-level returns entered above.</p>
    </details>
    {preview && <Forecast projection={preview} privateView={false} />}
  </FinanceDialog>;
}
