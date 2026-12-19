import { invoke } from "@tauri-apps/api/core";
import {
  ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Bot, CalendarDays, ChartNoAxesCombined,
  CircleDollarSign, CreditCard, Flag, GripVertical, Landmark, List, Plane, Plus,
  Maximize2, Receipt, RotateCcw, ScanLine, Settings2, Sprout, Wallet, X,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { FormEvent, PointerEvent as ReactPointerEvent, ReactNode } from "react";
import { BalanceChart, ChartEmpty, HistoryChart } from "./overview-charts";
import { sources } from "./finance-data";
import type { BalanceLine, CoreSummary } from "./finance-data";
import { moneyDisplay } from "./finance-forms";
import { AllocationChart, InvestmentChart } from "./wealth-charts";
import { unitPrice } from "./wealth-data";
import type { MarketSummary } from "./wealth-data";
import { eventLabels } from "./planning-data";
import type { PlanningSummary } from "./planning-data";
import {
  amountInput, formatAmount, formatSnapshotDate, localDate, moveWidget, netAmount, parseAmount, rangeStart,
} from "./overview-data";
import type { LayoutItem, OverviewData, Size, Snapshot } from "./overview-data";
import type { Route, View } from "./navigation";
import type { SettingsTab } from "./settings";
import { displayError } from "./workspace";
import { LiveVooPrice } from "./intraday";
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
    metrics: ["Portfolio value", "Last comparable session move", "Total gain since recorded opening"],
  },
  "cash-flow": {
    title: "Cash Flow", icon: Receipt, destination: { page: "finances", view: "expenses" },
    metrics: ["Monthly net income", "Recurring obligations", "Available cash flow"],
  },
  income: {
    title: "Income & Paychecks", icon: Wallet, destination: { page: "finances", view: "income" },
    metrics: ["Annual salary", "Take-home per regular paycheck"],
  },
  debt: {
    title: "Loans & Debt", icon: CreditCard, destination: { page: "debt" },
    metrics: ["Outstanding balance", "Due in the next 30 days"],
  },
  retirement: {
    title: "Retirement", icon: Sprout, destination: { page: "investments", view: "retirement" },
    metrics: ["Recorded balances", "Projected retirement value"],
  },
  goals: {
    title: "Savings & Goals", icon: Flag, destination: { page: "goals" },
    metrics: ["Saved toward goals", "Goal targets"],
  },
  vacations: {
    title: "Vacation Savings", icon: Plane, destination: { page: "vacations" },
    metrics: ["Trip savings", "Estimated trip budgets"],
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
    title: "Market Watch", icon: ScanLine, destination: { page: "investments", view: "portfolio" },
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
  const [capturing, setCapturing] = useState(false);
  const [recorded, setRecorded] = useState(false);
  const [snapshotEditor, setSnapshotEditor] = useState<Snapshot | "new">();
  const layoutBusy = useRef(false);

  function refresh() {
    setError(undefined);
    void invoke<OverviewData>("overview_load").then(setData, (failure) => setError(displayError(failure)));
  }
  useEffect(() => {
    refresh();
    window.addEventListener("market-prices-updated", refresh);
    return () => window.removeEventListener("market-prices-updated", refresh);
  }, []);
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

  const core = data.finances;
  const latest = core.balance ?? data.snapshots.at(-1);
  const layout = draft ?? data.layout;
  const visible = layout.filter(({ hidden }) => !hidden);
  const rendered = draft ? layout : visible;
  const manualAction = <button className="action" disabled={privateView || capturing} onClick={() => setSnapshotEditor("new")}>
    <Plus size={16} /> {core.balance ? "Enter manual snapshot" : "Record snapshot"}
  </button>;
  async function capture() {
    setCapturing(true);
    setRecorded(false);
    setError(undefined);
    try { setData(await invoke<OverviewData>("overview_record_balances")); setRecorded(true); }
    catch (failure) { setError(displayError(failure)); }
    finally { setCapturing(false); }
  }
  const recordAction = core.balance ? <button className="action" disabled={capturing || privateView || recorded}
    onClick={() => void capture()}><Plus size={16} /> {capturing ? "Saving…" : recorded ? "Today's snapshot saved" : "Save today's snapshot"}</button> : manualAction;

  return (
    <div className="overview-content">
      {error && <p className="feedback dangerous" role="alert">{error}</p>}
      {detail ? (
        <>
          <div className="overview-toolbar">
            <button className="surface-link" onClick={() => navigate({ page: "overview" })}>
              <ArrowLeft size={16} /> Back to Overview
            </button>
            <div className="actions"><button className="action" onClick={() => navigate({ page: "planning", view: "simulator" })}>Project net worth</button>
              {core.balance && manualAction}{recordAction}</div>
          </div>
          <div className="dashboard-grid">
            <WidgetCard item={{ id: "net-worth", size: "wide", hidden: false }} headingLink={false}
              navigate={navigate}>
              <NetWorthHeadline latest={latest} fromRecords={!!core.balance} privateView={privateView} />
              <NetWorthChanges current={latest} history={data.snapshots} privateView={privateView} />
              <HistoryChart snapshots={data.snapshots} privateView={privateView} />
            </WidgetCard>
            <WidgetCard item={{ id: "balance-sheet", size: "small", hidden: false }} headingLink={false}
              navigate={navigate}>
              <BalanceChart snapshot={latest} privateView={privateView} />
            </WidgetCard>
            {core.balance && <>
              <BalanceList title="Recorded assets" rows={core.balance.assets} privateView={privateView}
                edit={() => navigate({ page: "finances", view: "accounts" })} link="Manage assets" />
              <BalanceList title="Recorded liabilities" rows={core.balance.liabilities} privateView={privateView}
                edit={() => navigate({ page: "debt" })} link="Manage loans" />
              {core.balance.excludedAccounts > 0 && <p className="widget-full">{core.balance.excludedAccounts} {core.balance.excludedAccounts === 1 ? "account is" : "accounts are"} excluded from the USD total because a current USD valuation is unavailable.</p>}
            </>}
            <section className="surface dashboard-card widget-full">
              <h2>Recorded snapshots</h2>
              {data.snapshots.length === 0 ? <p>No dated balances have been recorded.</p> : (
                <div className="snapshot-table" tabIndex={0} aria-label="Snapshot table">
                  <table>
                    <thead><tr><th scope="col">Date</th><th scope="col">Assets</th><th scope="col">Liabilities</th>
                      <th scope="col">Net worth</th><th scope="col">Source</th><th scope="col"><span className="sr-only">Actions</span></th></tr></thead>
                    <tbody>{[...data.snapshots].reverse().map((item) => (
                      <tr key={item.date}>
                        <th scope="row">{formatSnapshotDate(item.date)}</th>
                        <td>{privateView ? "••••" : formatAmount(item.assetsMinor)}</td>
                        <td>{privateView ? "••••" : formatAmount(item.liabilitiesMinor)}</td>
                        <td>{privateView ? "••••" : formatAmount(netAmount(item))}</td>
                        <td>{item.fromRecords ? (item.estimated ? "Includes estimates" : "Recorded balances") : "Manual snapshot"}</td>
                        <td>{!privateView && !item.fromRecords && <button className="table-action"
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
              {draft ? "Reorder, resize, or hide widgets." : latest ? null : "No financial snapshots recorded"}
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
                {!item.hidden && <WidgetBody id={item.id} snapshot={latest} snapshots={data.snapshots} core={core} market={data.market} planning={data.planning}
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
  const dialog = useRef<HTMLDialogElement>(null);
  const [expanded, setExpanded] = useState(false);
  useEffect(() => {
    if (expanded) dialog.current?.showModal();
  }, [expanded]);
  const canExpand = ["net-worth", "balance-sheet", "portfolio", "holdings"].includes(item.id);
  const icon = <span className="dashboard-icon"><widget.icon size={16} strokeWidth={1.9} /></span>;
  return (
    <section data-widget-id={item.id} className={"surface dashboard-card widget-" + item.size +
      (item.id === "net-worth" ? " net-worth-card" : "") + (item.hidden ? " widget-hidden" : "") +
      (dropTarget ? " widget-drop-target" : "")}
      onPointerMove={item.id === "net-worth" ? moveSpotlight : undefined}>
      {item.id === "net-worth" && <span className="widget-spotlight" aria-hidden="true" />}
      <header className="dashboard-card-heading">
        {headingLink ? <button className="widget-open" onClick={() => navigate(widget.destination)}
          aria-label={item.id === "net-worth" ? "Net Worth, open detailed analysis" : "Open " + widget.title}>
          {icon}<h2>{widget.title}</h2><ArrowRight size={15} className="widget-arrow" />
        </button> : <div className="widget-title">{icon}<h2>{widget.title}</h2></div>}
        {headingLink && canExpand && <button className="icon-button widget-expand" type="button"
          aria-label={"Expand " + widget.title} title="Expand widget" onClick={() => setExpanded(true)}><Maximize2 size={15} /></button>}
      </header>
      {editor}
      {children}
      {expanded && <dialog className="modal widget-dialog" ref={dialog} aria-label={widget.title}
        onCancel={(event) => { event.preventDefault(); dialog.current?.close(); }}
        onClose={() => setExpanded(false)}>
        <div className="modal-title"><h2>{widget.title}</h2>
          <button type="button" className="icon-button" aria-label="Close expanded widget"
            onClick={() => dialog.current?.close()}><X size={18} /></button>
        </div>
        {children}
        <button type="button" className="surface-link" onClick={() => { dialog.current?.close(); navigate(widget.destination); }}>
          {item.id === "net-worth" || item.id === "balance-sheet" ? "Open Net Worth Analysis" : "Open Investments"} <ArrowRight size={15} />
        </button>
      </dialog>}
    </section>
  );
}

function moveSpotlight(event: ReactPointerEvent<HTMLElement>) {
  if (event.pointerType !== "mouse" || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const bounds = event.currentTarget.getBoundingClientRect();
  event.currentTarget.style.setProperty("--spot-x", (event.clientX - bounds.left) + "px");
  event.currentTarget.style.setProperty("--spot-y", (event.clientY - bounds.top) + "px");
}

function AnimatedAmount({ amount }: { amount: bigint }) {
  const output = useRef<HTMLSpanElement>(null);
  const previous = useRef<bigint>(undefined);
  const exact = formatAmount(amount);
  useLayoutEffect(() => {
    const start = previous.current ?? (amount * 9n / 10n);
    previous.current = amount;
    const element = output.current;
    if (!element || start === amount || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    element.textContent = formatAmount(start);
    const since = performance.now();
    let frame: number;
    function animate(now: number) {
      const progress = Math.min(1, (now - since) / 440);
      const eased = BigInt(Math.round((1 - (1 - progress) ** 3) * 1000));
      element!.textContent = formatAmount(start + (amount - start) * eased / 1000n);
      if (progress < 1) frame = requestAnimationFrame(animate);
    }
    frame = requestAnimationFrame(animate);
    return () => cancelAnimationFrame(frame);
  }, [amount]);
  return <><span ref={output} aria-hidden="true">{exact}</span><span className="sr-only">{exact}</span></>;
}

function NetWorthHeadline({ latest, privateView, fromRecords }: { latest?: Snapshot; privateView: boolean; fromRecords: boolean }) {
  return <div className="net-worth-headline">
    <strong>{privateView ? "••••" : latest ? <AnimatedAmount amount={netAmount(latest)} /> : "—"}</strong>
    {latest ? <span>{fromRecords ? "Recorded balances" : "Last snapshot"} · {formatSnapshotDate(latest.date)}
      {latest.estimated ? " · Includes estimates" : ""}</span> : <span>Assets minus liabilities</span>}
  </div>;
}

function WidgetBody({ id, snapshot, snapshots, privateView, core, market, planning }: {
  id: string;
  snapshot?: Snapshot;
  snapshots: Snapshot[];
  privateView: boolean;
  core: CoreSummary;
  market: MarketSummary;
  planning: PlanningSummary;
}) {
  const widget = widgets[id];
  if (id === "net-worth") return <>
    <NetWorthHeadline latest={snapshot} privateView={privateView} fromRecords={!!core.balance} />
    <HistoryChart snapshots={snapshots} privateView={privateView} />
    <NetWorthChanges current={snapshot} history={snapshots} privateView={privateView} />
  </>;
  if (id === "balance-sheet") return <>
    <BalanceChart snapshot={snapshot} privateView={privateView} />
    {!snapshot && <dl className="widget-metrics"><div><dt>Total assets</dt><dd>—</dd></div>
      <div><dt>Total liabilities</dt><dd>—</dd></div></dl>}
  </>;
  const pay = core.paycheck;
  const values = id === "income" ? [core.annualSalary, pay?.effectiveTakeHome]
    : id === "debt" ? [core.outstandingDebt, core.upcomingLoanPayments]
    : id === "cash-flow" ? [pay?.monthlyTakeHome, pay || core.monthlyObligations !== "0" ? core.monthlyObligations : null, core.cashFlow]
    : id === "retirement" ? [core.retirementBalance, market.retirementProjection]
    : id === "goals" ? [planning.goalSaved, planning.goalTarget]
    : id === "vacations" ? [planning.tripSaved, planning.tripBudget]
    : id === "portfolio" ? [market.portfolio.value, market.portfolio.sessionMove, market.portfolio.totalGain] : [];
  if (id === "commitments") {
    const commitments = planning.upcoming.filter((event) => event.kind !== "paycheck");
    return commitments.length ? <ul className="dashboard-commitments">
      {commitments.slice(0, 4).map(({ id, name, kind, date, amount }) => <li key={id}>
        <span>{name}<small>{formatSnapshotDate(date)} · {eventLabels[kind]}</small></span>
        {amount !== null && <strong>{moneyDisplay(amount, privateView)}</strong>}
      </li>)}
    </ul> : <p>No commitments in the next 30 days.</p>;
  }
  if (id === "holdings" && market.portfolio.allocation.length) return <>
    <AllocationChart values={market.portfolio.allocation} privateView={privateView} />
    {market.portfolio.unpriced > 0 && <p>Allocation uses priced holdings and cash.</p>}
  </>;
  if (id === "markets") return market.watch.length ? <>
    {!privateView && market.watch.some(({ symbol }) => symbol === "VOO") && <LiveVooPrice />}
    <ul className="dashboard-commitments">
    {market.watch.slice(0, 5).map(({ symbol, quote }) => <li key={symbol}>
      <span>{symbol}<small>{quote ? `${formatSnapshotDate(quote.date)} · ${quote.retrievedAt ? "EOD" : "Manual"}${quote.stale ? " · Stale" : ""}` : "No price"}</small></span>
      <strong>{unitPrice(quote?.price, privateView)}</strong>
    </li>)}
    </ul></> : <p>No symbols on the watchlist.</p>;
  return <>
    {widget.metrics && <dl className="widget-metrics">{widget.metrics.map((metric, index) =>
      <div key={metric}><dt>{metric}</dt><dd className={!privateView && (id === "portfolio" && index > 0 || id === "cash-flow" && index === 2) ? amountTone(values[index]) : undefined}
        aria-label={values[index] == null ? "Unavailable" : undefined}>{moneyDisplay(values[index], privateView)}</dd></div>)}</dl>}
    {!privateView && (id === "goals" || id === "vacations") && <FundingProgress saved={values[0]} target={values[1]} />}
    {id === "income" && pay && <p>{pay.usedActualTakeHome ? "Take-home override in use" : "Estimated paycheck"}</p>}
    {id === "cash-flow" && pay?.stateAmountMissing && <p>Estimate before state withholding.</p>}
    {id === "cash-flow" && planning.plannedMonthly !== "0" && <p>After planned goal and trip funding: {moneyDisplay(planning.cashAfterFunding, privateView)} per month.</p>}
    {id === "goals" && planning.goalCount === 0 && <p>No savings goals yet.</p>}
    {id === "vacations" && planning.tripCount === 0 && <p>No vacation plans yet.</p>}
    {id === "vacations" && planning.unfundedTrips > 0 && <p>Some trips need a dated USD exchange rate.</p>}
    {id === "portfolio" && (market.history.length ? <InvestmentChart history={market.history} privateView={privateView} compactView />
      : <ChartEmpty>Record activity and dated prices to view portfolio history</ChartEmpty>)}
    {id === "portfolio" && market.portfolio.unpriced > 0 && <p>Some holdings need a price to calculate the portfolio total.</p>}
    {id === "retirement" && market.retirementProjection !== null && <p>Hypothetical moderate scenario for saved plans with a common retirement timeline.</p>}
    {widget.description && <p className="widget-description">{widget.description}</p>}
  </>;
}

function amountTone(value: string | bigint | null | undefined) {
  const amount = BigInt(value ?? 0);
  return amount > 0n ? "amount-gain" : amount < 0n ? "amount-loss" : undefined;
}

function FundingProgress({ saved, target }: { saved?: string | null; target?: string | null }) {
  const total = BigInt(target ?? 0);
  if (total <= 0n) return null;
  const percent = Number(BigInt(saved ?? 0) * 10000n / total) / 100;
  return <div className="widget-funding">
    <progress className="plan-progress" aria-label="Funding progress" value={Math.min(100, percent)} max={100} />
    <span>{Math.round(percent)}% funded</span>
  </div>;
}

function NetWorthChanges({ current, history, privateView }: { current?: Snapshot; history: Snapshot[]; privateView: boolean }) {
  if (!current || privateView) return null;
  return <div className="net-worth-changes">{(["1M", "1Y"] as const).map((range) => {
    const date = rangeStart(range, current.date);
    const previous = history.filter((point) => point.date <= date).at(-1);
    const change = previous && netAmount(current) - netAmount(previous);
    return <span key={range}>{range === "1M" ? "One-month change" : "One-year change"} <strong className={amountTone(change)}>
      {change === undefined ? "—" : `${change > 0n ? "+" : ""}${formatAmount(change)}`}</strong></span>;
  })}</div>;
}

function BalanceList({ title, rows, privateView, edit, link }: {
  title: string; rows: BalanceLine[]; privateView: boolean; edit: () => void; link: string;
}) {
  return <section className="surface dashboard-card widget-medium">
    <div className="finance-toolbar"><h2>{title}</h2><button className="surface-link" onClick={edit}>{link}</button></div>
    {rows.length ? <ul className="dashboard-commitments">{rows.map((row, index) => <li key={`${row.name}-${index}`}>
      <span>{row.name}<small>{sources[row.provenance]} · {formatSnapshotDate(row.date)}</small></span>
      <strong>{moneyDisplay(row.amount, privateView)}</strong></li>)}</ul> : <p>No balances recorded.</p>}
  </section>;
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
