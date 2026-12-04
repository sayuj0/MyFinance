import { invoke } from "@tauri-apps/api/core";
import { ChevronLeft, ChevronRight, Plus } from "lucide-react";
import { useEffect, useState } from "react";
import { ChoiceField, DateField, FinanceDialog, TextField, fieldChoice, fieldText, moneyDisplay } from "./finance-forms";
import type { Remove } from "./finance-forms";
import { formatSnapshotDate, localDate } from "./overview-data";
import { alertDirections, eventLabels } from "./planning-data";
import type { ChangePlan, MarketAlert, Milestone, PlanningData, PlanningEvent, SavedPlan } from "./planning-data";
import { displayError } from "./workspace";
import { DecimalField } from "./wealth-holdings";
import { exactDecimal, unitPrice } from "./wealth-data";

function monthOffset(date: string, offset: number) {
  const [year, month] = date.split("-").map(Number);
  return new Date(Date.UTC(year, month - 1 + offset, 1)).toISOString().slice(0, 10);
}

const monthLabel = new Intl.DateTimeFormat("en-US", { month: "long", year: "numeric", timeZone: "UTC" });
const dayLabels = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

export function CalendarView({ data, privateView, change, remove }: {
  data: PlanningData; privateView: boolean; change: ChangePlan; remove: Remove;
}) {
  const [month, setMonth] = useState(() => monthOffset(localDate(), 0));
  const [day, setDay] = useState(localDate);
  const [events, setEvents] = useState<PlanningEvent[]>([]);
  const [filtered, setFiltered] = useState<PlanningEvent["kind"] | "all">("all");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const [milestone, setMilestone] = useState<SavedPlan<Milestone> | "new">();
  const [alert, setAlert] = useState<SavedPlan<MarketAlert> | "new">();
  const [changing, setChanging] = useState(false);
  const ordered = data.milestones.slice().sort((a, b) => a.data.date.localeCompare(b.data.date));

  useEffect(() => {
    let current = true;
    setBusy(true);
    setError(undefined);
    setEvents([]);
    void invoke<PlanningEvent[]>("planning_calendar", { month }).then((result) => {
      if (current) setEvents(result);
    }, (failure) => { if (current) setError(displayError(failure)); }).finally(() => { if (current) setBusy(false); });
    return () => { current = false; };
  }, [month, data]);

  const start = new Date(month + "T00:00:00Z");
  const days = (Date.parse(monthOffset(month, 1)) - start.valueOf()) / 86_400_000;
  const displayEvents = events.filter((event) => filtered === "all" || event.kind === filtered);
  const grouped = new Map<string, PlanningEvent[]>();
  for (const event of displayEvents) grouped.set(event.date, [...(grouped.get(event.date) ?? []), event]);
  const selected = grouped.get(day) ?? [];
  const chooseMonth = (value: string, focus = value) => { setMonth(value); setDay(focus); };

  async function toggle(enabled: boolean) {
    if (changing) return;
    setChanging(true);
    setError(undefined);
    try { await change({ kind: "setDesktopAlerts", enabled }); }
    catch (failure) { setError(displayError(failure)); }
    finally { setChanging(false); }
  }

  return <div className="finance-stack">
    <section className="surface finance-panel"><div className="finance-toolbar">
      <div className="actions" aria-label="Calendar month controls">
        <button className="icon-button" aria-label="Previous month" disabled={month <= "1900-01-01"} onClick={() => chooseMonth(monthOffset(month, -1))}><ChevronLeft size={18} /></button>
        <h2>{monthLabel.format(start)}</h2>
        <button className="icon-button" aria-label="Next month" disabled={month >= "2199-12-01"} onClick={() => chooseMonth(monthOffset(month, 1))}><ChevronRight size={18} /></button>
        <button className="action" onClick={() => chooseMonth(monthOffset(localDate(), 0), localDate())}>Today</button>
      </div>
      <div className="actions"><label className="field plan-calendar-filter">Show<select value={filtered} onChange={(event) => setFiltered(event.target.value as typeof filtered)}>
        <option value="all">All events</option>{Object.entries(eventLabels).filter(([kind]) => kind !== "market").map(([kind, label]) => <option key={kind} value={kind}>{label}</option>)}</select></label>
        <button className="action primary" onClick={() => setMilestone("new")}><Plus size={16} /> Add milestone</button></div>
    </div>
      {error && <p className="feedback dangerous" role="alert">{error}</p>}
      <div className="plan-calendar" aria-label={`Financial calendar for ${monthLabel.format(start)}`} aria-busy={busy}>
        {dayLabels.map((weekday) => <div className="plan-weekday" key={weekday}>{weekday}</div>)}
        {Array.from({ length: start.getUTCDay() }, (_, index) => <div className="plan-blank-day" key={`blank-${index}`} />)}
        {Array.from({ length: days }, (_, index) => {
          const date = `${month.slice(0, 7)}-${String(index + 1).padStart(2, "0")}`;
          const list = grouped.get(date) ?? [];
          return <button className="plan-day" type="button" key={date} aria-current={date === localDate() ? "date" : undefined}
            aria-pressed={date === day} aria-label={`${formatSnapshotDate(date)}, ${list.length} scheduled ${list.length === 1 ? "event" : "events"}`}
            onClick={() => setDay(date)}>
            <span>{index + 1}</span>{list.slice(0, 2).map((item) => <small key={item.id} className={`calendar-event event-${item.kind}`}>{item.name}</small>)}
            {list.length > 2 && <small>+{list.length - 2} more</small>}
          </button>;
        })}
      </div>
    </section>
    <section className="surface finance-panel"><h2>{formatSnapshotDate(day)}</h2>
      {!selected.length ? <p>{busy ? "Loading calendar…" : "No scheduled events for this day."}</p> : <ul className="finance-records">
        {selected.map((event) => <li key={event.id}>
          <div><strong>{event.name}</strong><p>{eventLabels[event.kind]} · {event.kind === "purchase" || event.kind === "milestone" || event.kind === "vacationDeadline" ? "Planned" : "Scheduled"}</p></div>
          {event.amount !== null && <strong>{moneyDisplay(event.amount, privateView)}</strong>}
        </li>)}
      </ul>}
    </section>
    {!!ordered.length && <section className="surface finance-panel"><h2>Saved milestones</h2><ul className="finance-records">
      {ordered.map((item) => <li key={item.id}><div><strong>{item.data.name}</strong><p>{formatSnapshotDate(item.data.date)}</p></div>
        <button className="action" onClick={() => setMilestone(item)}>Edit</button>
        <button className="table-action" onClick={() => remove("Remove financial milestone?", `Remove ${item.data.name} from the calendar.`,
          () => change({ kind: "remove", record: "milestone", id: item.id }))}>Remove</button></li>)}
    </ul></section>}
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Reminders</h2>
      <button className="action" disabled={privateView} onClick={() => setAlert("new")}><Plus size={16} /> Add market alert</button></div>
      <label className="finance-check"><input type="checkbox" checked={data.desktopAlerts} disabled={changing}
        onChange={(event) => void toggle(event.target.checked)} /> Show Windows notifications while MyFinance is open</label>
      <p>The bell shows upcoming commitments and triggered market alerts. Windows notifications show a generic reminder. Market alerts use recently cached end-of-day prices.</p>
      {!!data.alerts.length && <ul className="finance-records">{data.alerts.map((item) => <li key={item.id}>
        <div><strong>{item.data.symbol}</strong><p>{alertDirections[item.data.direction]} {unitPrice(item.data.threshold, privateView)}</p></div>
        <button className="action" disabled={privateView} onClick={() => setAlert(item)}>Edit</button>
        <button className="table-action" disabled={privateView} onClick={() => remove("Remove market alert?", `Remove the ${item.data.symbol} end-of-day price alert.`,
          () => change({ kind: "remove", record: "marketAlert", id: item.id }))}>Remove</button>
      </li>)}</ul>}
    </section>
    {milestone && <FinanceDialog title={milestone === "new" ? "Add financial milestone" : "Edit financial milestone"}
      close={() => setMilestone(undefined)} submit={(form) => change({ kind: "milestone", id: milestone === "new" ? null : milestone.id,
        data: { name: fieldText(form, "name"), date: fieldText(form, "date") } })}>
      <div className="finance-fields"><TextField name="name" label="Milestone name" value={milestone === "new" ? undefined : milestone.data.name} required autoFocus />
        <DateField name="date" label="Milestone date" value={milestone === "new" ? day : milestone.data.date} required /></div>
    </FinanceDialog>}
    {alert && <FinanceDialog title={alert === "new" ? "Add end-of-day price alert" : "Edit price alert"} close={() => setAlert(undefined)}
      submit={(form) => change({ kind: "marketAlert", id: alert === "new" ? null : alert.id, data: {
        symbol: fieldText(form, "symbol"), direction: fieldChoice(form, "direction"), threshold: exactDecimal(fieldText(form, "threshold"), 6, "Price threshold"),
      } })}>
      <div className="finance-fields"><TextField name="symbol" label="Ticker symbol" value={alert === "new" ? "VOO" : alert.data.symbol} required autoFocus />
        <ChoiceField name="direction" label="Trigger when price is" choices={alertDirections} value={alert === "new" ? undefined : alert.data.direction} />
        <DecimalField name="threshold" label="Price threshold (USD)" places={6} amount={alert === "new" ? undefined : alert.data.threshold} required /></div>
      <p>Fetch end-of-day prices in Investments to update this alert.</p>
    </FinanceDialog>}
  </div>;
}
