import { invoke } from "@tauri-apps/api/core";
import {
  ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Bot, CalendarDays, ChartNoAxesCombined,
  CircleDollarSign, CreditCard, Flag, GripVertical, Landmark, List, Plane, Plus,
  Receipt, RotateCcw, ScanLine, Settings2, Sprout, Wallet, X,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { FormEvent, PointerEvent as ReactPointerEvent, ReactNode } from "react";
import { BalanceChart, ChartEmpty, HistoryChart } from "./overview-charts";
import {
  amountInput, formatAmount, formatSnapshotDate, localDate, moveWidget, netAmount, parseAmount,
} from "./overview-data";
import type { LayoutItem, OverviewData, Size, Snapshot } from "./overview-data";
import type { Route, View } from "./navigation";
import type { SettingsTab } from "./settings";
import { displayError } from "./workspace";
import "./overview.css";

type Destination = { page: Route; view?: View; settings?: SettingsTab };
type Widget = {
  title: string;
  icon: LucideIcon;
  destination: Destination;
  description?: string;
  metrics?: string[];
};

const widgets: Record<string, Widget> = {
  "net-worth": { title: "Net Worth", icon: CircleDollarSign, destination: { page: "overview", view: "net-worth" } },
  "balance-sheet": { title: "Assets & Liabilities", icon: Landmark, destination: { page: "overview", view: "net-worth" } },
  portfolio: {
    title: "Investment Portfolio", icon: ChartNoAxesCombined, destination: { page: "investments", view: "portfolio" },
    metrics: ["Portfolio value", "Last session", "All-time gains"],
  },
  "cash-flow": {
    title: "Cash Flow", icon: Receipt, destination: { page: "finances", view: "allocation" },
    metrics: ["Monthly net income", "Recurring obligations", "Available cash flow"],
  },
  income: {
    title: "Income & Paychecks", icon: Wallet, destination: { page: "finances", view: "income" },
    metrics: ["Estimated annual salary", "Estimated take-home paycheck"],
  },
  debt: {
    title: "Loans & Debt", icon: CreditCard, destination: { page: "debt" },
    metrics: ["Outstanding balance", "Upcoming payments"],
  },
  retirement: {
    title: "Retirement", icon: Sprout, destination: { page: "investments", view: "retirement" },
    metrics: ["Recorded balances", "Projected retirement value"],
  },
  goals: {
    title: "Savings & Goals", icon: Flag, destination: { page: "goals" },
    description: "Savings progress will appear when a goal has recorded funding.",
  },
  vacations: {
    title: "Vacation Savings", icon: Plane, destination: { page: "vacations" },
    description: "Trip savings and funding targets will appear here.",
  },
  commitments: {
    title: "Upcoming Commitments", icon: CalendarDays, destination: { page: "planning", view: "calendar" },
    description: "Scheduled financial commitments will appear here.",
  },
  holdings: {
    title: "Holdings & Allocation", icon: List, destination: { page: "investments", view: "holdings" },
    description: "Recorded positions and allocation will appear here.",
  },
  markets: {
    title: "Market Watch", icon: ScanLine, destination: { page: "settings", settings: "diagnostics" },
    description: "VOO · Quotes available through the market check.",
  },
  insights: {
    title: "AI Insights", icon: Bot, destination: { page: "assistant" },
    description: "Insights appear when requested and authorized.",
  },
};

const sizeLabels: Record<Size, string> = { small: "Small", medium: "Medium", wide: "Wide", full: "Full width" };

export function Overview({ detail, privateView, navigate }: {
  detail: boolean;
  privateView: boolean;
  navigate: (destination: Destination) => void;
}) {
  const [data, setData] = useState<OverviewData>();
  const [error, setError] = useState<string>();
  const [draft, setDraft] = useState<LayoutItem[]>();
  const dragOrigin = useRef<{ x: number; y: number } | undefined>(undefined);
  const [dropTarget, setDropTarget] = useState<string>();
  const [saving, setSaving] = useState(false);
  const [snapshotEditor, setSnapshotEditor] = useState<Snapshot | "new">();
  const layoutBusy = useRef(false);

  function refresh() {
    setError(undefined);
    void invoke<OverviewData>("overview_load").then(setData, (failure) => setError(displayError(failure)));
  }
  useEffect(refresh, []);
  useEffect(() => { setDraft(undefined); }, [detail]);

  function change(id: string, fields: Partial<Pick<LayoutItem, "hidden" | "size">>) {
    setDraft((items) => items?.map((item) => item.id === id ? { ...item, ...fields } : item));
  }

  function move(id: string, index: number) {
    setDraft((items) => items ? moveWidget(items, id, index) : items);
  }

  function widgetUnderPointer(event: ReactPointerEvent<HTMLElement>, source: string) {
    const origin = dragOrigin.current;
    if (!origin || Math.hypot(event.clientX - origin.x, event.clientY - origin.y) < 6) return;
    const target = document.elementFromPoint(event.clientX, event.clientY)
      ?.closest<HTMLElement>("[data-widget-id]")?.dataset.widgetId;
    return target === source ? undefined : target;
  }

  function clearDrag() {
    dragOrigin.current = undefined;
    setDropTarget(undefined);
  }

  async function save() {
    if (!draft || layoutBusy.current) return;
    layoutBusy.current = true;
    setSaving(true);
    setError(undefined);
    try {
      const layout = await invoke<LayoutItem[]>("overview_save_layout", { layout: draft });
      setData((previous) => previous && { ...previous, layout });
      setDraft(undefined);
    } catch (failure) {
      setError(displayError(failure));
    } finally {
      setSaving(false);
      layoutBusy.current = false;
    }
  }

  if (!data) return <div className="surface overview-status" role="status">
    <p>{error ?? "Loading Overview…"}</p>
    {error && <button className="action" onClick={refresh}>Try again</button>}
  </div>;

  const latest = data.snapshots.at(-1);
  const layout = draft ?? data.layout;
  const visible = layout.filter(({ hidden }) => !hidden);
  const rendered = draft ? layout : visible;
  const recordAction = <button className="action" onClick={() => setSnapshotEditor("new")}>
    <Plus size={16} /> Record snapshot
  </button>;

  return (
    <div className="overview-content">
      {error && <p className="feedback dangerous" role="alert">{error}</p>}
      {detail ? (
        <>
          <div className="overview-toolbar">
            <button className="surface-link" onClick={() => navigate({ page: "overview" })}>
              <ArrowLeft size={16} /> Back to Overview
            </button>
            {recordAction}
          </div>
          <div className="dashboard-grid">
            <WidgetCard item={{ id: "net-worth", size: "wide", hidden: false }} headingLink={false}
              navigate={navigate}>
              <NetWorthHeadline latest={latest} privateView={privateView} />
              <HistoryChart snapshots={data.snapshots} privateView={privateView} />
            </WidgetCard>
            <WidgetCard item={{ id: "balance-sheet", size: "small", hidden: false }} headingLink={false}
              navigate={navigate}>
              <BalanceChart snapshot={latest} privateView={privateView} />
            </WidgetCard>
            <section className="surface dashboard-card widget-full">
              <h2>Recorded snapshots</h2>
              {data.snapshots.length === 0 ? <p>No dated balances have been recorded.</p> : (
                <div className="snapshot-table" tabIndex={0} aria-label="Snapshot table">
                  <table>
                    <thead><tr><th scope="col">Date</th><th scope="col">Assets</th><th scope="col">Liabilities</th>
                      <th scope="col">Net worth</th><th scope="col"><span className="sr-only">Actions</span></th></tr></thead>
                    <tbody>{[...data.snapshots].reverse().map((item) => (
                      <tr key={item.date}>
                        <th scope="row">{formatSnapshotDate(item.date)}</th>
                        <td>{privateView ? "••••" : formatAmount(item.assetsMinor)}</td>
                        <td>{privateView ? "••••" : formatAmount(item.liabilitiesMinor)}</td>
                        <td>{privateView ? "••••" : formatAmount(netAmount(item))}</td>
                        <td>{!privateView && <button className="table-action"
                          aria-label={"Edit snapshot for " + formatSnapshotDate(item.date)}
                          onClick={() => setSnapshotEditor(item)}>Edit</button>}</td>
                      </tr>
                    ))}</tbody>
                  </table>
                </div>
              )}
            </section>
          </div>
        </>
      ) : (
        <>
          <div className="overview-toolbar">
            <div className="overview-context">
              {draft ? "Reorder, resize, or hide widgets." : latest
                ? "Last snapshot · " + formatSnapshotDate(latest.date)
                : "No financial snapshots recorded"}
            </div>
            <div className="actions">
              {draft ? <>
                <button className="action" disabled={saving} onClick={() => setDraft(data.defaults)}><RotateCcw size={15} /> Reset layout</button>
                <button className="action" disabled={saving} onClick={() => setDraft(undefined)}>Cancel</button>
                <button className="action primary" disabled={saving} onClick={() => void save()}>{saving ? "Saving…" : "Save layout"}</button>
              </> : <>
                {recordAction}
                <button className="action" onClick={() => setDraft(data.layout)}><Settings2 size={16} /> Customize</button>
              </>}
            </div>
          </div>
          {!draft && !visible.length && <section className="surface">
            <h2>All widgets are hidden</h2><p>Use Customize to show widgets or restore the default layout.</p>
          </section>}
          <div className="dashboard-grid">
            {rendered.map((item, index) => {
              const widget = widgets[item.id];
              if (!widget) return null;
              const editor = draft && <div className="widget-editor">
                <span className="drag-handle" title="Drag to reorder"
                  onPointerDown={(event) => {
                    if (saving || event.button !== 0) return;
                    event.preventDefault();
                    dragOrigin.current = { x: event.clientX, y: event.clientY };
                    event.currentTarget.setPointerCapture(event.pointerId);
                  }}
                  onPointerMove={(event) => {
                    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
                      setDropTarget(widgetUnderPointer(event, item.id));
                    }
                  }}
                  onPointerUp={(event) => {
                    if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
                    const target = widgetUnderPointer(event, item.id);
                    clearDrag();
                    if (target) move(item.id, layout.findIndex((entry) => entry.id === target));
                  }}
                  onLostPointerCapture={clearDrag}><GripVertical size={17} /></span>
                <button className="icon-button" aria-label={"Move " + widget.title + " earlier"}
                  disabled={saving || index === 0} onClick={() => move(item.id, index - 1)}><ArrowUp size={16} /></button>
                <button className="icon-button" aria-label={"Move " + widget.title + " later"}
                  disabled={saving || index === layout.length - 1} onClick={() => move(item.id, index + 1)}><ArrowDown size={16} /></button>
                <select aria-label={widget.title + " size"} value={item.size} disabled={saving}
                  onChange={(event) => change(item.id, { size: event.target.value as Size })}>
                  {Object.entries(sizeLabels).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
                </select>
                <label><input type="checkbox" checked={!item.hidden} disabled={saving}
                  onChange={(event) => change(item.id, { hidden: !event.target.checked })} /> Show</label>
              </div>;
              return <WidgetCard item={item} key={item.id} headingLink={!draft} navigate={navigate} editor={editor}
                dropTarget={!!draft && dropTarget === item.id}>
                {!item.hidden && <WidgetBody id={item.id} snapshot={latest} snapshots={data.snapshots}
                  privateView={privateView} />}
              </WidgetCard>;
            })}
          </div>
        </>
      )}
      {snapshotEditor && <SnapshotEditor snapshot={snapshotEditor === "new" ? undefined : snapshotEditor}
        close={() => setSnapshotEditor(undefined)}
        onSaved={(snapshots) => setData((previous) => previous && { ...previous, snapshots })} />}
    </div>
  );
}

function WidgetCard({ item, headingLink, navigate, editor, dropTarget = false, children }: {
  item: LayoutItem;
  headingLink: boolean;
  navigate: (destination: Destination) => void;
  editor?: ReactNode;
  dropTarget?: boolean;
  children?: ReactNode;
}) {
  const widget = widgets[item.id];
  const icon = <span className="dashboard-icon"><widget.icon size={16} strokeWidth={1.9} /></span>;
  return (
    <section data-widget-id={item.id} className={"surface dashboard-card widget-" + item.size +
      (item.id === "net-worth" ? " net-worth-card" : "") + (item.hidden ? " widget-hidden" : "") +
      (dropTarget ? " widget-drop-target" : "")}>
      <header className="dashboard-card-heading">
        {headingLink ? <button className="widget-open" onClick={() => navigate(widget.destination)}
          aria-label={item.id === "net-worth" ? "Net Worth, open detailed analysis" : "Open " + widget.title}>
          {icon}<h2>{widget.title}</h2><ArrowRight size={15} className="widget-arrow" />
        </button> : <div className="widget-title">{icon}<h2>{widget.title}</h2></div>}
      </header>
      {editor}
      {children}
    </section>
  );
}

function NetWorthHeadline({ latest, privateView }: { latest?: Snapshot; privateView: boolean }) {
  return <div className="net-worth-headline">
    <strong>{privateView ? "••••" : latest ? formatAmount(netAmount(latest)) : "—"}</strong>
    {latest ? <span>As of {formatSnapshotDate(latest.date)}</span> : <span>Assets minus liabilities</span>}
  </div>;
}

function WidgetBody({ id, snapshot, snapshots, privateView }: {
  id: string;
  snapshot?: Snapshot;
  snapshots: Snapshot[];
  privateView: boolean;
}) {
  const widget = widgets[id];
  if (id === "net-worth") return <>
    <NetWorthHeadline latest={snapshot} privateView={privateView} />
    <HistoryChart snapshots={snapshots} privateView={privateView} />
  </>;
  if (id === "balance-sheet") return <>
    <BalanceChart snapshot={snapshot} privateView={privateView} />
    {!snapshot && <dl className="widget-metrics"><div><dt>Total assets</dt><dd>—</dd></div>
      <div><dt>Total liabilities</dt><dd>—</dd></div></dl>}
  </>;
  return <>
    {widget.metrics && <dl className="widget-metrics">{widget.metrics.map((metric) =>
      <div key={metric}><dt>{metric}</dt><dd aria-label="Unavailable">—</dd></div>)}</dl>}
    {id === "portfolio" && <ChartEmpty>Performance history will follow recorded holdings</ChartEmpty>}
    {widget.description && <p className="widget-description">{widget.description}</p>}
  </>;
}

function SnapshotEditor({ snapshot, close, onSaved }: {
  snapshot?: Snapshot;
  close: () => void;
  onSaved: (values: Snapshot[]) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const pending = useRef(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string>();
  useEffect(() => { dialog.current?.showModal(); }, []);

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (pending.current) return;
    const values = new FormData(event.currentTarget);
    const assetsMinor = parseAmount(String(values.get("assets") ?? ""));
    const liabilitiesMinor = parseAmount(String(values.get("liabilities") ?? ""));
    if (assetsMinor === undefined || liabilitiesMinor === undefined) {
      setError("Use nonnegative USD amounts with up to two decimal places.");
      return;
    }
    pending.current = true;
    setSaving(true);
    setError(undefined);
    try {
      onSaved(await invoke<Snapshot[]>("overview_save_snapshot", { input: {
        date: snapshot?.date ?? String(values.get("date")),
        assetsMinor, liabilitiesMinor, edit: !!snapshot,
      } }));
      close();
    } catch (failure) {
      setError(displayError(failure));
    } finally {
      pending.current = false;
      setSaving(false);
    }
  }

  return (
    <dialog className="modal snapshot-dialog" ref={dialog} aria-labelledby="snapshot-title"
      onCancel={(event) => { event.preventDefault(); if (!saving) close(); }}>
      <div className="modal-title">
        <span className="tile-icon"><CircleDollarSign size={20} /></span>
        <button className="icon-button" aria-label="Close snapshot" disabled={saving} onClick={close}><X size={18} /></button>
      </div>
      <h2 id="snapshot-title">{snapshot ? "Edit net worth snapshot" : "Record net worth snapshot"}</h2>
      <p>Enter the total assets and liabilities you recorded for this date in USD.</p>
      <form onSubmit={(event) => void save(event)}>
        <label className="field">Valuation date
          <input type="date" name="date" required readOnly={!!snapshot} disabled={saving}
            max={localDate()} defaultValue={snapshot?.date ?? localDate()} autoFocus />
        </label>
        <div className="snapshot-fields">
          <label className="field">Total assets (USD)
            <input name="assets" inputMode="decimal" required maxLength={18} disabled={saving}
              defaultValue={snapshot ? amountInput(snapshot.assetsMinor) : ""} />
          </label>
          <label className="field">Total liabilities (USD)
            <input name="liabilities" inputMode="decimal" required maxLength={18} disabled={saving}
              defaultValue={snapshot ? amountInput(snapshot.liabilitiesMinor) : ""} />
          </label>
        </div>
        {error && <p className="feedback dangerous" role="alert">{error}</p>}
        <div className="actions modal-actions">
          <button type="button" className="action" disabled={saving} onClick={close}>Cancel</button>
          <button type="submit" className="action primary" disabled={saving}>{saving ? "Saving…" : "Save snapshot"}</button>
        </div>
      </form>
    </dialog>
  );
}
