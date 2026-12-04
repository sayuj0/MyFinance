import { useState } from "react";
import { Plus } from "lucide-react";
import { assetCategories, sources } from "./finance-data";
import type { Account, FinanceChange, FinanceData, Valuation } from "./finance-data";
import { formatSnapshotDate, localDate } from "./overview-data";
import { ChoiceField, DateField, FinanceDialog, MoneyField, TextField, fieldChoice, fieldMoney, fieldText, moneyDisplay } from "./finance-forms";
import type { Remove } from "./finance-forms";

type Editor = { account?: Account; mode: "account" } | { account: Account; mode: "valuation"; value?: Valuation };

export function AccountsView({ data, privateView, change, remove }: {
  data: FinanceData; privateView: boolean; change: (change: FinanceChange) => Promise<void>; remove: Remove;
}) {
  const [editor, setEditor] = useState<Editor>();
  return <div className="finance-stack">
    <div className="finance-toolbar"><p>Record one gross balance per asset or account. Enter related debt in Loans &amp; Debt.</p>
      <button className="action primary" disabled={privateView} onClick={() => setEditor({ mode: "account" })}><Plus size={16} /> Add asset or account</button></div>
    {!data.accounts.length && <section className="surface finance-panel"><h2>Assets &amp; accounts</h2><p>No assets or accounts yet.</p></section>}
    {data.accounts.map((account) => {
      const value = account.currentIndex === null ? undefined : account.valuations[account.currentIndex];
      const display = (amount: string) => {
        const value = moneyDisplay(amount, privateView);
        return account.currency === "USD" || privateView ? value : `${account.currency} ${value.replace("$", "")}`;
      };
      return <section className="surface finance-panel" key={account.id}>
        <div className="finance-toolbar">
          <div><h2>{account.name}</h2><p>{assetCategories[account.category]} · {account.currency}
            {account.currency !== "USD" ? " · Excluded from USD totals" : ""}</p></div>
          <div className="actions">
            <button className="action" disabled={privateView} onClick={() => setEditor({ mode: "valuation", account })}><Plus size={16} /> Record valuation</button>
            <button className="action" disabled={privateView} onClick={() => setEditor({ mode: "account", account })}>Edit account</button>
            <button className="action" disabled={privateView} onClick={() => remove("Remove account?",
              `Remove ${account.name} and all its dated valuations. Linked loans will keep their balances.`,
              () => change({ kind: "removeAccount", id: account.id }))}>Remove</button>
          </div>
        </div>
        <div className="finance-balance"><strong>{value ? display(value.amount) : "—"}</strong>
          <span>{value ? `${sources[value.provenance]} · ${formatSnapshotDate(value.date)}` : "No current valuation"}</span></div>
        {!!account.valuations.length && <details className="finance-details"><summary>Valuation history ({account.valuations.length})</summary>
          <div className="finance-table"><table><thead><tr><th>Date</th><th>Source</th><th>Value</th><th>Actions</th></tr></thead>
            <tbody>{account.valuations.map((entry) => <tr key={entry.date + entry.provenance}>
              <th scope="row">{formatSnapshotDate(entry.date)}</th><td>{sources[entry.provenance]}</td><td>{display(entry.amount)}</td>
              <td><div className="actions">
                <button className="table-action" disabled={privateView} onClick={() => setEditor({ mode: "valuation", account, value: entry })}>Edit</button>
                <button className="table-action" disabled={privateView} onClick={() => remove("Remove valuation?",
                  `Remove the ${sources[entry.provenance].toLowerCase()} valuation for ${formatSnapshotDate(entry.date)}.`,
                  () => change({ kind: "removeValuation", id: account.id, date: entry.date, provenance: entry.provenance }))}>Remove</button>
              </div></td>
            </tr>)}</tbody></table></div>
        </details>}
      </section>;
    })}
    {editor?.mode === "account" && <FinanceDialog title={editor.account ? "Edit asset or account" : "Add asset or account"}
      close={() => setEditor(undefined)} submit={(values) => change({ kind: "saveAccount", id: editor.account?.id ?? null,
        name: fieldText(values, "name"), category: fieldChoice(values, "category") })}>
      <div className="finance-fields">
        <TextField name="name" label="Asset or account name" value={editor.account?.name} required autoFocus />
        <ChoiceField name="category" label="Account type" choices={assetCategories} value={editor.account?.category ?? "checking"} />
      </div>
      <p>Record each account once. A savings goal or investment held in a recorded account should use that account’s balance.</p>
    </FinanceDialog>}
    {editor?.mode === "valuation" && <FinanceDialog title={editor.value ? "Edit valuation" : "Record valuation"}
      close={() => setEditor(undefined)} submit={(values) => change({ kind: "saveValuation", id: editor.account.id, edit: !!editor.value,
        data: { date: fieldText(values, "date"), provenance: editor.value?.provenance ?? fieldChoice(values, "provenance"),
          amount: fieldMoney(values, "amount", "Valuation") } })}>
      <p>{editor.account.name}</p>
      <div className="finance-fields">
        <DateField name="date" label="Valuation date" value={editor.value?.date ?? localDate()} required readOnly={!!editor.value} />
        <MoneyField name="amount" label={`Valuation (${editor.account.currency})`} value={editor.value?.amount} required />
        <ChoiceField name="provenance" label="Valuation source" choices={sources} value={editor.value?.provenance} disabled={!!editor.value} />
      </div>
      <p>Projected valuations are kept in history. Current net worth uses the latest eligible dated balance.</p>
    </FinanceDialog>}
  </div>;
}
