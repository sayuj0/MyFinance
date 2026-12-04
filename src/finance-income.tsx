import { invoke } from "@tauri-apps/api/core";
import { Plus } from "lucide-react";
import { useRef, useState } from "react";
import { formatSnapshotDate } from "./overview-data";
import { deductionFields, filingStatuses, frequencies } from "./finance-data";
import type { FinanceChange, FinanceData, Income, Paycheck, Saved } from "./finance-data";
import {
  ChoiceField, FinanceDialog, Metrics, MoneyField, ScheduleFields, TextField,
  fieldChoice, fieldMoney, fieldText, readSchedule,
} from "./finance-forms";
import type { Remove } from "./finance-forms";

const stateCodes = "AL AK AZ AR CA CO CT DE DC FL GA HI ID IL IN IA KS KY LA ME MD MA MI MN MS MO MT NE NV NH NJ NM NY NC ND OH OK OR PA RI SC SD TN TX UT VT VA WA WV WI WY".split(" ");
const states = { "": "Choose a state", ...Object.fromEntries(stateCodes.map((state) => [state, state])) };
const taxYears = { 2025: "2025", 2026: "2026", 2027: "2027" };

export function IncomeView({ data, privateView, change, remove, direct }: {
  data: FinanceData; privateView: boolean; change: (change: FinanceChange) => Promise<void>;
  direct: (change: FinanceChange) => void; remove: Remove;
}) {
  const [editor, setEditor] = useState<Saved<Income> | "new">();
  const pay = data.summary.paycheck;
  return <div className="finance-stack">
    <div className="finance-toolbar"><p>The active profile supplies the paycheck and cash-flow estimates on Overview.</p>
      <button className="action primary" disabled={privateView} onClick={() => setEditor("new")}><Plus size={16} /> Add income profile</button></div>
    {pay && <section className="surface finance-panel"><h2>Active paycheck estimate</h2>
      <PaycheckDetails pay={pay} privateView={privateView} />
    </section>}
    <section className="surface finance-panel"><h2>Income profiles</h2>
      {!data.incomes.length ? <p>No income profiles yet.</p> : <ul className="finance-records">
        {data.incomes.map(({ id, data: profile }) => <li key={id}>
          <div><strong>{profile.name}</strong><p>{frequencies[profile.schedule.frequency]} · {profile.state} · {profile.taxYear}
            {id === data.activeIncome ? " · Active" : ""}</p></div>
          <div className="actions">
            {id !== data.activeIncome && <button className="action" disabled={privateView}
              onClick={() => direct({ kind: "selectIncome", id })}>Use for Overview</button>}
            <button className="action" disabled={privateView}
              onClick={() => setEditor({ id, data: profile })}>Edit</button>
            <button className="action" disabled={privateView} onClick={() => remove("Remove income profile?",
              `Remove ${profile.name} and its paycheck settings. If it is active, the next saved profile will take its place.`,
              () => change({ kind: "removeIncome", id }))}>Remove</button>
          </div>
        </li>)}
      </ul>}
    </section>
    {editor && <IncomeEditor record={editor === "new" ? undefined : editor} close={() => setEditor(undefined)} change={change} />}
  </div>;
}

function PaycheckDetails({ pay, privateView }: { pay: Paycheck; privateView: boolean }) {
  const monthlyLabel = pay.stateAmountMissing ? "Estimated monthly net before state withholding" : "Estimated monthly net";
  return <>
    <Metrics privateView={privateView} values={[
      [pay.usedActualTakeHome ? "Entered take-home per regular check" : "Estimated take-home per regular check", pay.effectiveTakeHome],
      [monthlyLabel, pay.monthlyTakeHome], ["Estimated annual net", pay.annualTakeHome],
      ["Annual gross income", pay.annualGross], ["Gross per regular check", pay.grossPerCheck], ["Annual payroll deductions", pay.deductions],
    ]} />
    <p>Next scheduled payday {formatSnapshotDate(pay.nextPayday)}. Annual estimates include bonuses and additional income. Regular checks use salary only.</p>
    <details className="finance-details"><summary>Estimated annual federal taxes and payroll taxes</summary>
      <Metrics privateView={privateView} values={[
        ["Federal income tax liability estimate", pay.federalLiability], ["Social Security", pay.socialSecurity],
        ["Medicare", pay.medicare], ["Additional Medicare liability", pay.additionalMedicare],
        ["Entered federal withholding", pay.federalWithholdingAnnual], ["Entered state withholding", pay.stateWithholdingAnnual],
      ]} />
      {pay.usedActualTakeHome && <p>Annual net uses your entered take-home for regular checks and estimates net income from the bonus and additional sources.</p>}
      <p>Federal liability uses the standard deduction and ordinary income rates. Your withholding entries affect cash flow.</p>
    </details>
  </>;
}

function IncomeEditor({ record, close, change }: {
  record?: Saved<Income>; close: () => void; change: (change: FinanceChange) => Promise<void>;
}) {
  const profile = record?.data;
  const [extraRows, setExtraRows] = useState(() => (profile?.additional ?? []).map((source, id) => ({ id, source })));
  const next = useRef(extraRows.length);
  const [preview, setPreview] = useState<Paycheck>();

  function read(values: FormData, simulate = false): Income {
    const deductions = Object.fromEntries(Object.entries(deductionFields).map(([key, label]) => [key, fieldMoney(values, key, label)])) as
      Pick<Income, keyof typeof deductionFields>;
    return {
      ...deductions, name: fieldText(values, "name"), salary: fieldMoney(values, "salary", "Salary"),
      bonus: fieldMoney(values, "bonus", "Bonus"), state: fieldText(values, "state"), taxYear: Number(values.get("taxYear")),
      filing: fieldChoice(values, "filing"), schedule: readSchedule(values),
      stateWithholdingAnnual: fieldText(values, "stateAmount") ? fieldMoney(values, "stateAmount", "Annual state withholding") : null,
      federalWithholdingAnnual: fieldText(values, "federalAmount") ? fieldMoney(values, "federalAmount", "Annual federal withholding") : null,
      actualTakeHome: !simulate && fieldText(values, "actualTakeHome") ? fieldMoney(values, "actualTakeHome", "Actual regular take-home") : null,
      additional: extraRows.map(({ id }) => ({ name: fieldText(values, `source-name-${id}`),
        annual: fieldMoney(values, `source-amount-${id}`, "Additional income"), employeeWages: values.has(`source-wages-${id}`) })),
    };
  }

  return <FinanceDialog title={record ? "Edit income profile" : "Add income profile"} close={close}
    submit={(values) => change({ kind: "saveIncome", id: record?.id ?? null, data: read(values) })}
    preview={async (values) => setPreview(await invoke<Paycheck>("paycheck_estimate", { profile: read(values, true) }))}>
    <div className="finance-fields">
      <TextField name="name" label="Profile name" value={profile?.name} required autoFocus />
      <MoneyField name="salary" label="Annual salary (USD)" value={profile?.salary} required />
      <MoneyField name="bonus" label="Annual bonus (USD)" value={profile?.bonus} />
      <ScheduleFields schedule={profile?.schedule} firstLabel="Payday schedule begins" frequencyLabel="Pay frequency" />
      <ChoiceField name="state" label="State of residence" choices={states} value={profile?.state} />
      <ChoiceField name="filing" label="Tax filing status" choices={filingStatuses} value={profile?.filing} />
      <ChoiceField name="taxYear" label="Tax year" choices={taxYears} value={String(profile?.taxYear ?? Math.min(2027, Math.max(2025, new Date().getFullYear())))} />
      <MoneyField name="federalAmount" label="Annual federal withholding (optional)" value={profile?.federalWithholdingAnnual} />
      <MoneyField name="stateAmount" label="Annual state withholding (USD)" value={profile?.stateWithholdingAnnual} />
      <MoneyField name="actualTakeHome" label="Actual regular take-home per check (optional)" value={profile?.actualTakeHome} />
    </div>
    <p>Enter 0 for zero state withholding or leave it blank for a before-state estimate. Preview a salary or deduction change using the estimate button. Preview excludes the actual take-home override.</p>
    <details className="finance-details">
      <summary>Annual payroll deductions (USD)</summary>
      <div className="finance-fields">{Object.entries(deductionFields).map(([key, label]) => <MoneyField key={key}
        name={key} label={label} value={profile?.[key as keyof typeof deductionFields]} />)}</div>
    </details>
    <details className="finance-details" open={extraRows.length > 0 || undefined}>
      <summary>Additional annual income</summary>
      <p>Check employee wages for payroll-taxable wages. Other sources are treated as ordinary taxable income. Self-employment taxes are outside this estimate.</p>
      {extraRows.map(({ id, source }) => <div className="finance-fields finance-source" key={id}>
        <TextField name={`source-name-${id}`} label="Income source name" value={source.name} required />
        <MoneyField name={`source-amount-${id}`} label="Annual amount (USD)" value={source.annual} required />
        <label className="finance-check"><input type="checkbox" name={`source-wages-${id}`} defaultChecked={source.employeeWages} /> Employee wages</label>
        <button className="action" type="button" onClick={() => setExtraRows((rows) => rows.filter((row) => row.id !== id))}>Remove source</button>
      </div>)}
      <button type="button" className="action" disabled={extraRows.length >= 100} onClick={() => {
        const id = next.current++;
        setExtraRows((rows) => [...rows, { id, source: { name: "", annual: "0", employeeWages: false } }]);
      }}>Add source</button>
    </details>
    {preview && <section className="finance-preview" aria-live="polite"><h3>Unsaved paycheck estimate</h3>
      <PaycheckDetails pay={preview} privateView={false} />
    </section>}
  </FinanceDialog>;
}
