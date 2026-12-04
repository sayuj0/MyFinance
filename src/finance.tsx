import { invoke } from "@tauri-apps/api/core";
import { Plus } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { AccountsView } from "./finance-accounts";
import { DebtView } from "./finance-debt";
import { IncomeView } from "./finance-income";
import { expenseCategories, frequencies } from "./finance-data";
import type { Expense, FinanceChange, FinanceData, Saved } from "./finance-data";
import { ChoiceField, DateField, FinanceDialog, Metrics, MoneyField, ScheduleFields, TextField,
  fieldChoice, fieldMoney, fieldText, moneyDisplay, readSchedule } from "./finance-forms";
import type { Remove } from "./finance-forms";
import { formatSnapshotDate } from "./overview-data";
import { displayError } from "./workspace";
import "./finance.css";

export function FinanceWorkspace({ view, privateView }: { view: "income" | "expenses" | "accounts" | "debt"; privateView: boolean }) {
  const [data, setData] = useState<FinanceData>();
  const [error, setError] = useState<string>();
  const [confirmation, setConfirmation] = useState<{ title: string; description: string; action: () => Promise<void> }>();
  const changing = useRef(false);

  function load() {
    setError(undefined);
    void invoke<FinanceData>("finance_load").then(setData, (failure) => setError(displayError(failure)));
  }
  useEffect(load, []);

  async function change(change: FinanceChange) {
    if (changing.current) throw new Error("A workspace change is already saving.");
    changing.current = true;
    setError(undefined);
    try {
      setData(await invoke<FinanceData>("finance_change", { change }));
      window.dispatchEvent(new Event("planning-updated"));
    }
    finally { changing.current = false; }
  }

  if (!data) return <section className="surface finance-panel" role="status"><p>{error ?? "Loading financial records…"}</p>
    {error && <button className="action" onClick={load}>Try again</button>}</section>;

  const remove: Remove = (title, description, action) => setConfirmation({ title, description, action });
  const props = { data, privateView, change, remove };
  return <>
    {privateView && <p className="finance-privacy">Amounts are hidden. Use Show amounts in the toolbar to edit financial records.</p>}
    {error && <p className="feedback dangerous" role="alert">{error}</p>}
    {view === "income" && <IncomeView {...props} direct={(command) => void change(command).catch((failure) => setError(displayError(failure)))} />}
    {view === "expenses" && <ExpensesView {...props} />}
    {view === "accounts" && <AccountsView {...props} />}
    {view === "debt" && <DebtView {...props} />}
    {confirmation && <FinanceDialog title={confirmation.title} close={() => setConfirmation(undefined)} submit={confirmation.action}
      confirmLabel="Remove" danger><p>{confirmation.description}</p></FinanceDialog>}
  </>;
}

function ExpensesView({ data, privateView, change, remove }: {
  data: FinanceData; privateView: boolean; change: (change: FinanceChange) => Promise<void>; remove: Remove;
}) {
  const [editor, setEditor] = useState<Saved<Expense> | "new" | "allowance">();
  const { summary } = data;
  const existing = typeof editor === "object" ? editor : undefined;
  const expense = existing?.data;
  return <div className="finance-stack">
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Average monthly obligations</h2>
      <button className="action" disabled={privateView} onClick={() => setEditor("allowance")}>Set discretionary allowance</button></div>
      <Metrics privateView={privateView} values={[["Recurring expenses", summary.monthlyExpenses], ["Required loan payments", summary.monthlyDebtPayments],
        ["Discretionary allowance", summary.monthlyDiscretionary], ["Total obligations", summary.monthlyObligations]]} />
      <p>Monthly averages use active expenses and required payments from Loans &amp; Debt. Add loan payments there once. Planned extra principal payments are excluded from required obligations.</p>
    </section>
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Recurring expenses</h2>
      <button className="action primary" disabled={privateView} onClick={() => setEditor("new")}><Plus size={16} /> Add expense</button></div>
      {!data.expenses.length ? <p>No recurring expenses recorded.</p> : <ul className="finance-records">
        {data.expenses.map(({ id, data: entry, nextDue, active }) => <li key={id}>
          <div><strong>{entry.name}</strong><p>{expenseCategories[entry.category]} · {frequencies[entry.schedule.frequency]}
            {nextDue ? ` · ${active ? "Next" : "Scheduled for"} ${formatSnapshotDate(nextDue)}` : " · Ended"}</p></div>
          <strong className="finance-record-amount">{moneyDisplay(entry.amount, privateView)}</strong>
          <div className="actions">
            <button className="action" disabled={privateView} onClick={() => setEditor({ id, data: entry })}>Edit</button>
            <button className="action" disabled={privateView} onClick={() => remove("Remove recurring expense?",
              `Remove ${entry.name} from future cash-flow estimates.`, () => change({ kind: "removeExpense", id }))}>Remove</button>
          </div>
        </li>)}
      </ul>}
    </section>
    {editor === "allowance" && <FinanceDialog title="Set monthly discretionary allowance" close={() => setEditor(undefined)}
      submit={(values) => change({ kind: "setDiscretionary", amount: fieldMoney(values, "amount", "Allowance") })}>
      <MoneyField name="amount" label="Monthly amount (USD)" value={summary.monthlyDiscretionary} />
      <p>Enter zero to clear the allowance.</p>
    </FinanceDialog>}
    {(editor === "new" || existing) && <FinanceDialog title={existing ? "Edit recurring expense" : "Add recurring expense"}
      close={() => setEditor(undefined)} submit={(values) => change({ kind: "saveExpense", id: existing?.id ?? null,
        data: { name: fieldText(values, "name"), amount: fieldMoney(values, "amount", "Expense amount"),
          category: fieldChoice(values, "category"), schedule: readSchedule(values),
          start: fieldText(values, "start") || null, end: fieldText(values, "end") || null } })}>
      <div className="finance-fields">
        <TextField name="name" label="Expense name" value={expense?.name} required autoFocus />
        <MoneyField name="amount" label="Amount per payment (USD)" value={expense?.amount} required />
        <ChoiceField name="category" label="Expense type" choices={expenseCategories} value={expense?.category} />
        <ScheduleFields schedule={expense?.schedule} firstLabel="First due date" />
        <DateField name="start" label="Active from (optional)" value={expense?.start} />
        <DateField name="end" label="Active through (optional)" value={expense?.end} />
      </div>
    </FinanceDialog>}
  </div>;
}
