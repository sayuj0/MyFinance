import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { FinanceDialog } from "./finance-forms";
import type { Remove } from "./finance-forms";
import { CalendarView } from "./planning-calendar";
import type { PlanningChange, PlanningData, PlanningView } from "./planning-data";
import { AllocationView, GoalsView, VacationsView } from "./planning-funding";
import { PurchasesView, SimulatorView, TaxView } from "./planning-scenarios";
import { displayError } from "./workspace";
import "./planning.css";

export function PlanningWorkspace({ view, privateView }: { view: PlanningView; privateView: boolean }) {
  const [data, setData] = useState<PlanningData>();
  const [error, setError] = useState<string>();
  const [confirmation, setConfirmation] = useState<{ title: string; description: string; action: () => Promise<void> }>();
  const changing = useRef(false);
  function load() {
    setError(undefined);
    void invoke<PlanningData>("planning_load").then(setData, (failure) => setError(displayError(failure)));
  }
  useEffect(load, []);

  async function change(command: PlanningChange) {
    if (changing.current) throw new Error("A planning change is already saving.");
    changing.current = true;
    try {
      setData(await invoke<PlanningData>("planning_change", { change: command }));
      window.dispatchEvent(new Event("planning-updated"));
    } finally { changing.current = false; }
  }

  if (!data) return <section className="surface finance-panel" role="status"><p>{error ?? "Loading plans…"}</p>
    {error && <button className="action" onClick={load}>Try again</button>}</section>;

  const remove: Remove = (title, description, action) => setConfirmation({ title, description, action });
  const props = { data, privateView, change, remove };
  return <>
    {privateView && <p className="finance-privacy">Use Show amounts in the toolbar to edit financial plans.</p>}
    {view === "goals" && <GoalsView {...props} />}
    {view === "vacations" && <VacationsView {...props} />}
    {view === "allocation" && <AllocationView {...props} />}
    {view === "simulator" && <SimulatorView {...props} />}
    {view === "purchases" && <PurchasesView {...props} />}
    {view === "tax" && <TaxView {...props} />}
    {view === "calendar" && <CalendarView {...props} />}
    {confirmation && <FinanceDialog title={confirmation.title} close={() => setConfirmation(undefined)} submit={confirmation.action}
      confirmLabel="Remove" danger><p>{confirmation.description}</p></FinanceDialog>}
  </>;
}
