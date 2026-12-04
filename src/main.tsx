import { invoke } from "@tauri-apps/api/core";
import {
  ArrowLeft, ArrowRight, Bell, Bot, ChartNoAxesCombined, CircleDollarSign, Eye,
  EyeOff, PanelLeftClose, PanelLeftOpen, Search, X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { KeyboardEvent as ReactKeyboardEvent } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/inter";
import {
  destinations, hasTabs, navigation, pageTabs, primaryNavigation,
  standaloneDescriptions, utilityNavigation,
} from "./navigation";
import type { Route, TabId, TabRoute, View } from "./navigation";
import { Settings } from "./settings";
import type { SettingsTab } from "./settings";
import { DEFAULT_MODEL, displayError, modelName } from "./workspace";
import type { Connection, PreferenceChange, WorkspaceStatus } from "./workspace";
import "./style.css";

type NavigationOptions = { view?: View; settings?: SettingsTab };
type Navigate = (route: Route, options?: NavigationOptions) => void;

function App() {
  const [route, setRoute] = useState<Route>("overview");
  const [view, setView] = useState<View>();
  const [tab, setTab] = useState<SettingsTab>("workspace");
  const [status, setStatus] = useState<WorkspaceStatus>();
  const [connection, setConnection] = useState<Connection>({ planEnabled: false, signedIn: false });
  const [assistant, setAssistant] = useState(false);
  const [palette, setPalette] = useState(false);
  const [error, setError] = useState<string>();
  const saving = useRef(false);
  const main = useRef<HTMLElement>(null);

  useEffect(() => {
    void invoke<WorkspaceStatus>("workspace_status").then(setStatus, (failure) => setError(displayError(failure)));
    void invoke<Connection>("chatgpt_status").then(setConnection, () => {});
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

  function navigate(next: Route, options?: NavigationOptions) {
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
  const model = modelName(preferences?.preferredModel ?? DEFAULT_MODEL);

  return (
    <div className={"desktop" + (compact ? " compact" : "")}>
      <aside className="sidebar" aria-label="MyFinance navigation">
        <div className="brand-row">
          <button className="brand" onClick={() => navigate("overview")} aria-label="MyFinance overview">
            <span className="brand-icon"><ChartNoAxesCombined size={19} strokeWidth={2.25} /></span>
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
            <button className="icon-button" aria-label="Toggle assistant drawer" title="Assistant drawer"
              aria-pressed={assistant} onClick={() => setAssistant((open) => !open)}>
              <Bot size={18} />
            </button>
            <NotificationCenter />
          </div>
        </header>

        <div className="body-frame">
          <main className="page" ref={main}>
            <header className="page-heading">
              <h1>{netWorthDetail ? "Net Worth Analysis" : selected.label}</h1>
              {route === "settings" && <p>Manage your workspace, model preference, and backups.</p>}
            </header>
            {error && <p className="feedback dangerous" role="alert">{error}</p>}
            {!status && !error && <p className="work-status" role="status">Opening workspace…</p>}
            {route === "overview" && status && (netWorthDetail
              ? <NetWorthAnalysis back={() => navigate("overview")} />
              : <Overview openNetWorth={() => navigate("overview", { view: "net-worth" })} />)}
            {hasTabs(route) && activeTab && (
              <PageTabs route={route} label={selected.label} active={activeTab.id}
                select={(id) => navigate(route, { view: id })} />
            )}
            {route === "settings" && status &&
              <Settings tab={tab} onTab={setTab} workspace={status} update={update} onRestore={setStatus}
                connection={connection} onConnection={setConnection} />}
            {route === "assistant" && <AssistantCard model={model} connected={connection.planEnabled} navigate={navigate} />}
            {(route === "debt" || route === "goals" || route === "vacations") && (
              <section className="surface empty-view" aria-label={selected.label + " status"}>
                <span className="tile-icon"><selected.icon size={20} /></span>
                <h2>Section in development</h2>
                <p>{standaloneDescriptions[route]}</p>
              </section>
            )}
          </main>

          {assistant && (
            <aside className="assistant-drawer" aria-labelledby="drawer-title">
              <div className="drawer-heading">
                <h2 id="drawer-title"><Bot size={19} /> Assistant</h2>
                <button className="icon-button" aria-label="Close assistant" onClick={() => setAssistant(false)}><X size={18} /></button>
              </div>
              <AssistantCard model={model} connected={connection.planEnabled} navigate={navigate} />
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

function PageTabs({ route, label, active, select }: {
  route: TabRoute;
  label: string;
  active: TabId;
  select: (tab: TabId) => void;
}) {
  const tabs = pageTabs[route];
  const panel = tabs.find(({ id }) => id === active) ?? tabs[0];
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
        {tabs.map(({ id, label }, index) =>
          <button key={id} id={"view-" + id} role="tab" aria-selected={panel.id === id}
            aria-controls={route + "-panel"} tabIndex={panel.id === id ? 0 : -1}
            onClick={() => select(id)} onKeyDown={(event) => move(event, index)}>
            {label}
          </button>,
        )}
      </div>
      <section className="surface empty-view" id={route + "-panel"} role="tabpanel"
        aria-labelledby={"view-" + panel.id} tabIndex={0}>
        <span className="tile-icon"><panel.icon size={20} /></span>
        <h2>Section in development</h2>
        <p>{panel.description}</p>
      </section>
    </>
  );
}

function NotificationCenter() {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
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
      <button ref={trigger} className="icon-button" aria-label="Notifications" title="Notifications"
        aria-expanded={open} aria-controls={open ? "notification-inbox" : undefined} onClick={() => setOpen(!open)}>
        <Bell size={18} />
      </button>
      {open && <section className="surface notification-inbox" id="notification-inbox" aria-labelledby="notification-heading">
        <h2 id="notification-heading">Notifications</h2>
        <p>No notifications yet.</p>
      </section>}
    </div>
  );
}

function Overview({ openNetWorth }: { openNetWorth: () => void }) {
  return (
    <div className="overview-grid">
      <button className="surface primary-surface net-worth-widget" onClick={openNetWorth}
        aria-label="Net Worth, open detailed analysis">
        <span className="net-worth-label"><span className="tile-icon"><CircleDollarSign size={19} /></span>Net Worth</span>
        <span className="net-worth-value" aria-label="Net worth unavailable">—</span>
        <span className="muted">No recorded valuations yet.</span>
        <span className="net-worth-link">View analysis <ArrowRight size={16} /></span>
      </button>
      <section className="surface overview-totals" aria-label="Assets and liabilities">
        <dl>
          <div><dt>Total assets</dt><dd aria-label="Assets unavailable">—</dd></div>
          <div><dt>Total liabilities</dt><dd aria-label="Liabilities unavailable">—</dd></div>
        </dl>
      </section>
    </div>
  );
}

function NetWorthAnalysis({ back }: { back: () => void }) {
  return (
    <div className="net-worth-analysis">
      <button className="surface-link back-link" onClick={back}><ArrowLeft size={16} /> Back to Overview</button>
      <div className="overview-grid">
        <section className="surface">
          <h2>Asset and liability breakdown</h2>
          <p>Dated assets and liabilities will appear here as balances are recorded.</p>
        </section>
        <section className="surface">
          <h2>Net worth history</h2>
          <p>No historical snapshots available.</p>
        </section>
      </div>
    </div>
  );
}

function AssistantCard({ model, connected, navigate }: { model: string; connected: boolean; navigate: Navigate }) {
  return (
    <section className="surface assistant-card">
      <span className="tile-icon"><Bot size={19} /></span>
      <div><h2>ChatGPT</h2><p>{connected ? "Plan usage authorized" : "ChatGPT connection is optional."}</p></div>
      <dl className="assistant-detail"><dt>Default model</dt><dd>{model}</dd></dl>
      <button className="surface-link" onClick={() => navigate("settings", { settings: "ai" })}>
        AI & model settings <ArrowRight size={16} />
      </button>
    </section>
  );
}

function CommandPalette({ close, navigate }: { close: () => void; navigate: Navigate }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const entries = [
    ...destinations.map(({ route, label, icon, group, view }) => ({ route, label, icon, group, options: { view } as NavigationOptions })),
    { route: "settings" as const, label: "AI & models", icon: Bot, group: "Settings", options: { settings: "ai" } as NavigationOptions },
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
