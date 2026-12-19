import { invoke } from "@tauri-apps/api/core";
import {
  ArrowRight, Bell, Bot, CalendarDays, Eye,
  EyeOff, PanelLeftClose, PanelLeftOpen, Search, X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { KeyboardEvent as ReactKeyboardEvent } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/inter";
import {
  destinations, hasTabs, navigation, pageTabs, primaryNavigation,
  utilityNavigation,
} from "./navigation";
import type { Route, TabId, TabRoute, View } from "./navigation";
import { AssistantPanel, useAssistant } from "./assistant";
import { FinanceWorkspace } from "./finance";
import { WealthWorkspace } from "./wealth";
import { PlanningWorkspace } from "./planning";
import { eventLabels } from "./planning-data";
import type { Inbox, PlanningEvent } from "./planning-data";
import { formatSnapshotDate } from "./overview-data";
import { Overview } from "./overview";
import { Settings } from "./settings";
import type { SettingsTab } from "./settings";
import { DEFAULT_MODEL, displayError } from "./workspace";
import type { Connection, PreferenceChange, WorkspaceStatus } from "./workspace";
import myFinanceMark from "./myfinance-mark.png";
import "./style.css";
import "./midnight.css";

type NavigationOptions = { view?: View; settings?: SettingsTab };
type Navigate = (route: Route, options?: NavigationOptions) => void;
const calendarDate = new Intl.DateTimeFormat("en-US", { weekday: "short", month: "short", day: "numeric" });

function App() {
  const [route, setRoute] = useState<Route>("overview");
  const [view, setView] = useState<View>();
  const [tab, setTab] = useState<SettingsTab>("workspace");
  const [status, setStatus] = useState<WorkspaceStatus>();
  const [connection, setConnection] = useState<Connection>({ planEnabled: false, signedIn: false });
  const [assistant, setAssistant] = useState(false);
  const [workspaceRevision, setWorkspaceRevision] = useState(0);
  const conversation = useAssistant(workspaceChanged);
  const [palette, setPalette] = useState(false);
  const [error, setError] = useState<string>();
  const saving = useRef(false);
  const main = useRef<HTMLElement>(null);

  useEffect(() => {
    void invoke<WorkspaceStatus>("workspace_status").then(setStatus, (failure) => setError(displayError(failure)));
    void invoke<Connection>("chatgpt_status").then(setConnection, () => {});
  }, []);

  useEffect(() => {
    let active = true;
    let refreshing = false;
    let restartRequested = false;
    async function refreshMarket() {
      if (refreshing) return;
      refreshing = true;
      try {
        if (await invoke<boolean>("investment_auto_refresh") && active) {
          window.dispatchEvent(new Event("market-prices-updated"));
          window.dispatchEvent(new Event("planning-updated"));
        }
      } catch {
        // The cache remains available. Credential issues are shown in Market data settings.
      } finally {
        if (active) window.dispatchEvent(new Event("market-status-updated"));
        refreshing = false;
        if (active && restartRequested) {
          restartRequested = false;
          void refreshMarket();
        }
      }
    }
    function requestRefresh() {
      if (refreshing) restartRequested = true;
      else void refreshMarket();
    }
    void refreshMarket();
    const timer = window.setInterval(refreshMarket, 65_000);
    window.addEventListener("focus", refreshMarket);
    window.addEventListener("market-refresh-requested", requestRefresh);
    return () => {
      active = false;
      window.clearInterval(timer);
      window.removeEventListener("focus", refreshMarket);
      window.removeEventListener("market-refresh-requested", requestRefresh);
    };
  }, []);

  useEffect(() => {
    const onShortcut = (event: KeyboardEvent) => {
      if (event.ctrlKey && event.key.toLowerCase() === "k") {
        event.preventDefault();
        if (!document.querySelector("dialog[open]")) setPalette(true);
      }
    };
    window.addEventListener("keydown", onShortcut);
    return () => window.removeEventListener("keydown", onShortcut);
  }, []);

  function workspaceChanged() {
    setWorkspaceRevision((value) => value + 1);
    window.dispatchEvent(new Event("planning-updated"));
    void invoke<WorkspaceStatus>("workspace_status").then(setStatus, (failure) => setError(displayError(failure)));
  }

  function navigate(next: Route, options?: NavigationOptions) {
    if (next === "assistant") setAssistant(false);
    setRoute(next);
    setView(options?.view);
    if (options?.settings) setTab(options.settings);
    main.current?.scrollTo({ top: 0 });
  }

  async function update(change: PreferenceChange) {
    if (saving.current) return;
    saving.current = true;
    setError(undefined);
    try {
      const changed = await invoke<WorkspaceStatus>("update_preference", { change });
      setStatus(changed);
    } catch (failure) {
      setError(displayError(failure));
    } finally {
      saving.current = false;
    }
  }

  const selected = navigation.find((item) => item.id === route) ?? navigation[0];
  const netWorthDetail = route === "overview" && view === "net-worth";
  const activeTab = hasTabs(route) ? pageTabs[route].find(({ id }) => id === view) ?? pageTabs[route][0] : undefined;
  const detailLabel = netWorthDetail ? "Net Worth Analysis" : activeTab?.label;
  const preferences = status?.preferences;
  const compact = preferences?.compactNavigation ?? false;
  const privacy = preferences?.privacyMode ?? false;
  const model = preferences?.preferredModel ?? DEFAULT_MODEL;
  const assistantPanel = <AssistantPanel session={conversation} model={model} connection={connection} privacy={privacy}
    onSettings={() => navigate("settings", { settings: "ai" })} />;

  return (
    <div className={"desktop" + (compact ? " compact" : "")}>
      <aside className="sidebar" aria-label="MyFinance navigation">
        <div className="brand-row">
          <button className="brand" onClick={() => navigate("overview")} aria-label="MyFinance overview">
            <img className="brand-icon" src={myFinanceMark} alt="" width={35} height={35} />
            <span className="brand-text">MyFinance</span>
          </button>
          <button className="icon-button sidebar-collapse" title={compact ? "Expand sidebar" : "Collapse sidebar"}
            aria-label={compact ? "Expand sidebar" : "Collapse sidebar"} disabled={!status}
            onClick={() => void update({ kind: "compactNavigation", value: !compact })}>
            {compact ? <PanelLeftOpen size={17} /> : <PanelLeftClose size={17} />}
          </button>
        </div>
        <SidebarLinks items={primaryNavigation} route={route} navigate={navigate} label="Workspace" />
        <SidebarLinks items={utilityNavigation} route={route} navigate={navigate} label="Tools" bottom />
      </aside>

      <div className="desk-content">
        <header className="topbar">
          <div className="crumb">
            <selected.icon size={15} aria-hidden="true" />
            {detailLabel && <><span>{selected.label}</span><span aria-hidden="true">/</span></>}
            <strong>{detailLabel ?? selected.label}</strong>
          </div>
          <div className="top-actions">
            <button className="command-launch" onClick={() => setPalette(true)} aria-label="Open command palette">
              <Search size={16} /><span>Find a page</span><kbd>Ctrl K</kbd>
            </button>
            <button className="icon-button privacy-toggle" title={privacy ? "Show amounts" : "Hide amounts"}
              aria-label={privacy ? "Show amounts" : "Hide amounts"} aria-pressed={privacy} disabled={!status}
              onClick={() => void update({ kind: "privacyMode", value: !privacy })}>
              {privacy ? <EyeOff size={18} /> : <Eye size={18} />}
            </button>
            {route !== "assistant" && <button className="icon-button" aria-label="Toggle assistant drawer" title="Assistant drawer"
              aria-pressed={assistant} onClick={() => setAssistant((open) => !open)}>
              <Bot size={18} />
            </button>}
            <NotificationCenter enabled={!!status} openCalendar={() => navigate("planning", { view: "calendar" })} />
          </div>
        </header>

        <div className="body-frame">
          <main className="page" ref={main} data-page={route} data-view={activeTab?.id}>
            <header className="page-heading" key={route + (netWorthDetail ? "-detail" : "")}>
              <div className="page-title">
                <span className="page-mark" aria-hidden="true"><selected.icon size={24} strokeWidth={1.55} /></span>
                <div><h1>{netWorthDetail ? "Net Worth Analysis" : selected.label}</h1>
                  {route === "settings" && <p>Manage your workspace, model preference, and backups.</p>}
                </div>
              </div>
              {route === "overview" && !netWorthDetail && <button className="calendar-shortcut"
                title="Open Financial Calendar" onClick={() => navigate("planning", { view: "calendar" })}>
                <CalendarDays size={15} />{calendarDate.format(new Date())}
              </button>}
            </header>
            {error && <p className="feedback dangerous" role="alert">{error}</p>}
            {!status && !error && <p className="work-status" role="status">Opening workspace…</p>}
            {route === "overview" && status && <Overview key={workspaceRevision} detail={netWorthDetail} privateView={privacy}
              navigate={({ page, view, settings }) => navigate(page, { view, settings })} />}
            {hasTabs(route) && activeTab && (
              <PageTabs key={workspaceRevision} route={route} label={selected.label} active={activeTab.id}
                select={(id) => navigate(route, { view: id })} privateView={privacy}
                openAccounts={() => navigate("finances", { view: "accounts" })} />
            )}
            {route === "settings" && status &&
              <Settings tab={tab} onTab={setTab} workspace={status} update={update} onRestore={(restored) => { setStatus(restored); conversation.reset(); workspaceChanged(); }}
                connection={connection} onConnection={setConnection} />}
            {route === "assistant" && assistantPanel}
            {route === "debt" && status && <FinanceWorkspace key={workspaceRevision} view="debt" privateView={privacy} />}
            {(route === "goals" || route === "vacations") && status && <PlanningWorkspace key={route + workspaceRevision} view={route} privateView={privacy} />}
          </main>

          {assistant && (
            <aside className="assistant-drawer" aria-labelledby="drawer-title">
              <div className="drawer-heading">
                <h2 id="drawer-title"><Bot size={19} /> Assistant</h2>
                <button className="icon-button" aria-label="Close assistant" onClick={() => setAssistant(false)}><X size={18} /></button>
              </div>
              {assistantPanel}
            </aside>
          )}
        </div>
      </div>
      {palette && <CommandPalette close={() => setPalette(false)} navigate={navigate} />}
    </div>
  );
}

function SidebarLinks({ items, route, navigate, label, bottom = false }: {
  items: readonly typeof navigation[number][];
  route: Route;
  navigate: Navigate;
  label: string;
  bottom?: boolean;
}) {
  return (
    <nav className={"nav-list" + (bottom ? " nav-bottom" : "")} aria-label={label}>
      {items.map(({ id, label, icon: Icon }) => (
        <button key={id} className="nav-button" title={label} aria-label={label}
          aria-current={route === id ? "page" : undefined} onClick={() => navigate(id)}>
          <Icon size={18} strokeWidth={1.8} /><span>{label}</span>
        </button>
      ))}
    </nav>
  );
}

function PageTabs({ route, label, active, select, privateView, openAccounts }: {
  route: TabRoute;
  label: string;
  active: TabId;
  select: (tab: TabId) => void;
  privateView: boolean;
  openAccounts: () => void;
}) {
  const tabs = pageTabs[route];
  const panel = tabs.find(({ id }) => id === active) ?? tabs[0];
  const coreView = panel.id === "income" || panel.id === "expenses" || panel.id === "accounts" ? panel.id : undefined;
  const wealthView = panel.id === "portfolio" || panel.id === "holdings" || panel.id === "performance" || panel.id === "retirement" ? panel.id : undefined;
  const planningView = panel.id === "allocation" || panel.id === "simulator" || panel.id === "purchases" || panel.id === "tax" || panel.id === "calendar" ? panel.id : undefined;
  function move(event: ReactKeyboardEvent<HTMLButtonElement>, index: number) {
    let next: number;
    switch (event.key) {
      case "ArrowRight": next = (index + 1) % tabs.length; break;
      case "ArrowLeft": next = (index - 1 + tabs.length) % tabs.length; break;
      case "Home": next = 0; break;
      case "End": next = tabs.length - 1; break;
      default: return;
    }
    event.preventDefault();
    select(tabs[next].id);
    (event.currentTarget.parentElement?.children[next] as HTMLButtonElement | undefined)?.focus();
  }
  return (
    <>
      <div className="settings-navigation page-tabs" role="tablist" aria-label={label + " views"}>
        {tabs.map(({ id, label, icon: Icon }, index) =>
          <button key={id} id={"view-" + id} role="tab" aria-selected={panel.id === id}
            aria-controls={route + "-panel"} tabIndex={panel.id === id ? 0 : -1}
            onClick={() => select(id)} onKeyDown={(event) => move(event, index)}>
            <Icon size={15} aria-hidden="true" />{label}
          </button>,
        )}
      </div>
      <section className="finance-tab" id={route + "-panel"} role="tabpanel"
        aria-labelledby={"view-" + panel.id} tabIndex={0}>
        {coreView ? <FinanceWorkspace key={coreView} view={coreView} privateView={privateView} />
          : wealthView ? <WealthWorkspace view={wealthView} privateView={privateView} openAccounts={openAccounts} />
          : planningView && <PlanningWorkspace view={planningView} privateView={privateView} />}
      </section>
    </>
  );
}

function NotificationCenter({ enabled, openCalendar }: { enabled: boolean; openCalendar: () => void }) {
  const [open, setOpen] = useState(false);
  const [events, setEvents] = useState<PlanningEvent[]>([]);
  const [error, setError] = useState<string>();
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const loading = useRef(false);
  const dismissing = useRef(false);

  async function refresh() {
    if (!enabled || loading.current || dismissing.current) return;
    loading.current = true;
    try { const inbox = await invoke<Inbox>("planning_inbox"); setEvents(inbox.events); setError(undefined); }
    catch (failure) { setError(displayError(failure)); }
    finally { loading.current = false; }
  }

  useEffect(() => {
    if (!enabled) return;
    const update = () => void refresh();
    update();
    const timer = window.setInterval(update, 60_000);
    window.addEventListener("planning-updated", update);
    window.addEventListener("focus", update);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("planning-updated", update);
      window.removeEventListener("focus", update);
    };
  }, [enabled]);

  async function dismiss(id: string) {
    if (dismissing.current || loading.current) return;
    dismissing.current = true;
    try {
      await invoke("planning_dismiss_alerts", { ids: [id] });
      setEvents((items) => items.filter((event) => event.id !== id));
      setError(undefined);
    } catch (failure) { setError(displayError(failure)); }
    finally { dismissing.current = false; }
  }
  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (event.target instanceof Node && !root.current?.contains(event.target)) setOpen(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !document.querySelector("dialog[open]")) {
        setOpen(false);
        trigger.current?.focus();
      }
    };
    window.addEventListener("pointerdown", outside);
    window.addEventListener("keydown", escape);
    return () => {
      window.removeEventListener("pointerdown", outside);
      window.removeEventListener("keydown", escape);
    };
  }, [open]);

  return (
    <div className="notification-center" ref={root}>
      <button ref={trigger} className="icon-button" aria-label={events.length ? `Notifications, ${events.length} unread` : "Notifications"} title="Notifications"
        aria-expanded={open} aria-controls={open ? "notification-inbox" : undefined} onClick={() => { setOpen(!open); if (!open) void refresh(); }}>
        <Bell size={18} />{events.length > 0 && <span className="plan-alert-badge" aria-hidden="true" />}
      </button>
      {open && <section className="surface notification-inbox" id="notification-inbox" aria-labelledby="notification-heading">
        <h2 id="notification-heading">Notifications</h2>
        {error && <p role="alert">{error}</p>}
        {events.length ? <ul className="plan-alert-items">{events.map((event) => <li key={event.id}>
          <div><strong>{event.name}</strong><p>{eventLabels[event.kind]} · {formatSnapshotDate(event.date)}</p></div>
          <button className="table-action" aria-label={`Dismiss ${event.name} reminder`} onClick={() => void dismiss(event.id)}>Dismiss</button>
        </li>)}</ul> : <p>No unread reminders.</p>}
        <button className="surface-link" onClick={() => { setOpen(false); openCalendar(); }}>Open Financial Calendar <ArrowRight size={15} /></button>
      </section>}
    </div>
  );
}

function CommandPalette({ close, navigate }: { close: () => void; navigate: Navigate }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const entries = [
    ...destinations.map(({ route, label, icon, group, view }) => ({ route, label, icon, group, options: { view } as NavigationOptions })),
    { route: "settings" as const, label: "AI & models", icon: Bot, group: "Settings", options: { settings: "ai" } as NavigationOptions },
    { route: "settings" as const, label: "Market data", icon: CalendarDays, group: "Settings", options: { settings: "market" } as NavigationOptions },
  ].filter(({ label, group }) => (label + " " + (group ?? "")).toLowerCase().includes(query.trim().toLowerCase()));

  useEffect(() => { dialog.current?.showModal(); }, []);

  function choose(index: number) {
    const entry = entries[index];
    if (entry) { navigate(entry.route, entry.options); close(); }
  }

  return (
    <dialog className="modal palette" ref={dialog} aria-label="Command palette"
      onCancel={(event) => { event.preventDefault(); close(); }}>
      <div className="palette-search"><Search size={20} />
        <input value={query} autoFocus aria-label="Find a page or setting" placeholder="Find a page or setting…"
          onChange={(event) => { setQuery(event.target.value); setActive(0); }}
          onKeyDown={(event) => {
            if (event.key === "ArrowDown" || event.key === "ArrowUp") {
              event.preventDefault();
              const next = Math.min(Math.max(0, active + (event.key === "ArrowDown" ? 1 : -1)), entries.length - 1);
              if (next >= 0) {
                setActive(next);
                document.getElementById("palette-" + next)?.scrollIntoView({ block: "nearest" });
              }
            } else if (event.key === "Enter") {
              event.preventDefault();
              choose(active);
            }
          }} />
        <button className="icon-button" aria-label="Close command palette" onClick={close}><X size={17} /></button>
      </div>
      <div className="palette-matches">
        {entries.map(({ label, group, icon: Icon }, index) => (
          <button id={"palette-" + index} key={label} className={active === index ? "active" : ""} onClick={() => choose(index)}>
            <Icon size={17} /><span>{label}</span>{group && <small>{group}</small>}
          </button>
        ))}
        {!entries.length && <p className="palette-empty">No matching pages or settings.</p>}
      </div>
    </dialog>
  );
}

const root = document.getElementById("root");
if (!root) throw new Error("Missing app root.");
createRoot(root).render(<App />);
