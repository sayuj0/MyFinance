import { invoke } from "@tauri-apps/api/core";
import { Activity, ArrowDownToLine, Bot, Database, KeyRound, LockKeyhole, RotateCcw, Settings2, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { FormEvent } from "react";
import { assistantScopes } from "./assistant";
import { Diagnostics } from "./diagnostics";
import {
  DEFAULT_MODEL, displayError, modelName, modelPresets,
} from "./workspace";
import type { Connection, Model, PreferenceChange, RestoreResult, WorkspaceStatus } from "./workspace";
import type { MarketConnectionStatus } from "./wealth-data";
import type { IntradayStatus } from "./intraday";

export type SettingsTab = "workspace" | "ai" | "market" | "backup" | "diagnostics";
type ActionResult = { text: string; error?: boolean };
type BackupAction = "create" | "restore";

const settingsTabs: { id: SettingsTab; label: string }[] = [
  { id: "workspace", label: "Workspace" },
  { id: "ai", label: "AI & models" },
  { id: "market", label: "Market data" },
  { id: "backup", label: "Backup & restore" },
  { id: "diagnostics", label: "Diagnostics" },
];

function Result({ result }: { result?: ActionResult }) {
  return <div role="status" aria-live="polite">{result &&
    <p className={"feedback" + (result.error ? " dangerous" : "")}>{result.text}</p>}
  </div>;
}

export function Settings({
  tab, onTab, workspace, update, onRestore, connection, onConnection,
}: {
  tab: SettingsTab;
  onTab: (tab: SettingsTab) => void;
  workspace: WorkspaceStatus;
  update: (change: PreferenceChange) => Promise<void>;
  onRestore: (workspace: WorkspaceStatus) => void;
  connection: Connection;
  onConnection: (connection: Connection) => void;
}) {
  const preferences = workspace.preferences;

  return (
    <>
      <nav className="settings-navigation" aria-label="Settings sections">
        {settingsTabs.map(({ id, label }) =>
          <button key={id} aria-current={id === tab ? "page" : undefined} onClick={() => onTab(id)}>{label}</button>,
        )}
      </nav>
      {tab === "workspace" && (
        <section className="surface settings-surface" aria-label="Workspace preferences">
          <div className="surface-heading">
            <span className="tile-icon"><Settings2 size={19} /></span>
            <div><h2>Workspace preferences</h2><p>Saved on this PC.</p></div>
          </div>
          <label className="setting-row">
            <span><strong>Compact sidebar</strong><small>Show navigation icons when space is limited.</small></span>
            <input type="checkbox" checked={preferences.compactNavigation}
              onChange={(event) => void update({ kind: "compactNavigation", value: event.target.checked })} />
          </label>
          <label className="setting-row">
            <span><strong>Financial privacy</strong><small>Hide monetary amounts on screen.</small></span>
            <input type="checkbox" checked={preferences.privacyMode}
              onChange={(event) => void update({ kind: "privacyMode", value: event.target.checked })} />
          </label>
          <div className="setting-row"><span><strong>Database schema</strong><small>Local SQLite storage</small></span><span className="value">Version {workspace.schemaVersion}</span></div>
        </section>
      )}
      {tab === "ai" && <>
        <AiSettings preferred={preferences.preferredModel} update={update} connection={connection} onConnection={onConnection} />
        <AssistantPermissions />
      </>}
      {tab === "market" && <div className="finance-stack"><IntradaySettings /><MarketSettings /></div>}
      {tab === "backup" && <BackupSettings onRestore={onRestore} />}
      {tab === "diagnostics" && <Diagnostics
        preferredModel={preferences.preferredModel}
        privacyMode={preferences.privacyMode}
        onConnectionChange={onConnection}
      />}
    </>
  );
}

function IntradaySettings() {
  const [status, setStatus] = useState<IntradayStatus>();
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<ActionResult>();

  useEffect(() => {
    void invoke<IntradayStatus>("investment_intraday_status").then(
      setStatus, (error) => setResult({ text: displayError(error), error: true }));
  }, []);

  async function configure(credentials: { keyId: string; secret: string } | null) {
    setBusy(true);
    setResult(undefined);
    try {
      const next = await invoke<IntradayStatus>("investment_configure_intraday", { credentials });
      setStatus(next);
      setResult({
        text: next.warning ?? (next.connected ? "Alpaca credentials saved." : "Alpaca credentials removed."),
        error: !!next.warning,
      });
    } catch (failure) {
      setResult({ text: displayError(failure), error: true });
    } finally {
      setBusy(false);
    }
  }

  return <section className="surface settings-surface" aria-label="Alpaca IEX market data">
    <div className="surface-heading">
      <span className="tile-icon"><Activity size={19} /></span>
      <div><h2>Intraday market prices</h2><p>{status?.connected ? "Alpaca credentials saved" : "Free with an Alpaca Paper Only account"}</p></div>
    </div>
    <p>Market Watch shows the latest IEX trades for your watched U.S. stocks and ETFs. Trade times and prices can differ across exchanges. MyFinance uses the key for market data only.</p>
    <form onSubmit={(event) => {
      event.preventDefault();
      const values = new FormData(event.currentTarget);
      const keyId = String(values.get("keyId") ?? "").trim();
      const secret = String(values.get("secret") ?? "").trim();
      if (!keyId || !secret) return;
      event.currentTarget.reset();
      void configure({ keyId, secret });
    }}>
      <label className="field">Alpaca paper API key ID
        <input type="password" name="keyId" autoComplete="off" maxLength={256} required />
      </label>
      <label className="field">Alpaca paper API secret
        <input type="password" name="secret" autoComplete="off" maxLength={256} required />
      </label>
      <div className="actions">
        <button type="submit" className="action primary" disabled={busy}>{status?.connected ? "Replace Alpaca credentials" : "Save Alpaca connection"}</button>
        {status?.connected && <button type="button" className="action" disabled={busy} onClick={() => void configure(null)}>Remove Alpaca connection</button>}
      </div>
    </form>
    <Result result={result} />
  </section>;
}

function MarketSettings() {
  const [status, setStatus] = useState<MarketConnectionStatus>();
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<ActionResult>();
  const keyInput = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const load = () => void invoke<MarketConnectionStatus>("investment_market_status").then(
      setStatus, (error) => setResult({ text: displayError(error), error: true }));
    load();
    window.addEventListener("market-status-updated", load);
    return () => window.removeEventListener("market-status-updated", load);
  }, []);

  async function configure(apiKey: string | null) {
    setBusy(true);
    setResult(undefined);
    try {
      setStatus(await invoke<MarketConnectionStatus>("investment_configure_market", { apiKey }));
      if (apiKey !== null) window.dispatchEvent(new Event("market-refresh-requested"));
      setResult({ text: apiKey === null ? "Saved key removed." : "Key saved. Automatic refresh is on." });
    } catch (failure) {
      setResult({ text: displayError(failure), error: true });
    } finally {
      setBusy(false);
    }
  }

  return <section className="surface settings-surface" aria-label="Massive market data">
    <div className="surface-heading">
      <span className="tile-icon"><KeyRound size={19} /></span>
      <div><h2>Massive market data</h2><p>{status?.saved ? "Automatic refresh is on" : "Save a key to enable automatic refresh"}</p></div>
    </div>
    <p>While MyFinance is open, it checks for new end-of-day prices for your watchlist, holdings, alerts, and benchmark. Windows protects the saved key on this PC.</p>
    <form onSubmit={(event) => {
      event.preventDefault();
      const key = keyInput.current?.value.trim();
      if (!key) return;
      keyInput.current!.value = "";
      void configure(key);
    }}>
      <label className="field">{status?.saved ? "New Massive Stocks API key" : "Massive Stocks API key"}
        <input ref={keyInput} type="password" autoComplete="off" maxLength={256} required />
      </label>
      <div className="actions">
        <button type="submit" className="action primary" disabled={busy}>{status?.saved ? "Replace saved key" : "Save key and enable updates"}</button>
        {status?.saved && <button type="button" className="action" disabled={busy} onClick={() => void configure(null)}>Remove saved key</button>}
      </div>
    </form>
    {status?.warning && <p className="feedback" role="status">{status.warning}</p>}
    <Result result={result} />
  </section>;
}

function AiSettings({ preferred, update, connection, onConnection }: {
  preferred: string;
  update: (change: PreferenceChange) => Promise<void>;
  connection: Connection;
  onConnection: (value: Connection) => void;
}) {
  const [catalog, setCatalog] = useState<Model[]>();
  const [result, setResult] = useState<ActionResult>();
  const [busy, setBusy] = useState(false);
  const choices = catalog ?? modelPresets;
  const absent = !choices.some(({ slug }) => slug === preferred);

  async function run(action: () => Promise<string>) {
    setBusy(true);
    setResult(undefined);
    try {
      setResult({ text: await action() });
    } catch (error) {
      setResult({ text: displayError(error), error: true });
    } finally {
      setBusy(false);
    }
  }

  async function discover() {
    const values = await invoke<Model[]>("chatgpt_models", { renew: false });
    setCatalog(values);
    return "Model availability refreshed for this connection.";
  }

  return (
    <section className="surface settings-surface" aria-label="ChatGPT models">
      <div className="surface-heading">
        <span className="tile-icon"><Bot size={19} /></span>
        <div><h2>ChatGPT connection</h2><p>{connection.planEnabled ? "ChatGPT plan usage authorized" : "Connect to use your ChatGPT plan."}</p></div>
      </div>
      <div className="setting-row model-setting">
        <label htmlFor="preferred-model"><strong>Default model</strong>
          <small>{catalog ? "Choose from the models available to your account." : "Account availability is checked after connecting."}</small>
        </label>
        <select id="preferred-model" value={preferred} disabled={busy}
          onChange={(event) => void update({ kind: "preferredModel", value: event.target.value })}>
          {absent && <option value={preferred}>{modelName(preferred)}{catalog ? " · Unavailable" : ""}</option>}
          {choices.map(({ slug, display_name }) =>
            <option key={slug} value={slug}>{slug === DEFAULT_MODEL ? "GPT-6 Luna" : display_name}</option>,
          )}
        </select>
      </div>
      <div className="actions">
        <button className="action primary" disabled={busy} onClick={() => void run(async () => {
          const status = await invoke<Connection>("chatgpt_connect");
          onConnection(status);
          if (status.planEnabled) return discover();
          setCatalog(undefined);
          return "ChatGPT connected. Grant plan usage to discover account models.";
        })}>{connection.signedIn ? "Reconnect ChatGPT" : "Continue with ChatGPT"}</button>
        {connection.planEnabled && <button className="action" disabled={busy} onClick={() => void run(discover)}>Refresh models</button>}
        <button className="action" disabled={busy} onClick={() => void run(async () => {
          await invoke("open_usage");
          return "Usage limits are managed in ChatGPT settings.";
        })}>Manage usage</button>
        {connection.signedIn && <button className="action" disabled={busy} onClick={() => void run(async () => {
          const message = await invoke<string>("chatgpt_disconnect");
          onConnection(await invoke<Connection>("chatgpt_status"));
          setCatalog(undefined);
          return message;
        })}>Sign out</button>}
      </div>
      {busy && <p className="work-status" role="status">Working…</p>}
      <Result result={result} />
    </section>
  );
}

function AssistantPermissions() {
  const [denied, setDenied] = useState<string[]>();
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<ActionResult>();

  useEffect(() => {
    void invoke<string[]>("assistant_scope_permissions").then(setDenied, (error) =>
      setResult({ text: displayError(error), error: true }));
  }, []);

  async function setScope(scope: string, enabled: boolean) {
    setBusy(true);
    setResult(undefined);
    try {
      setDenied(await invoke<string[]>("assistant_set_scope", { scope, enabled }));
    } catch (error) {
      setResult({ text: displayError(error), error: true });
    } finally {
      setBusy(false);
    }
  }

  return <details className="surface settings-surface assistant-permissions">
    <summary>Assistant data permissions</summary>
    <p>Choose which categories the Assistant may ask to share. Every share still requires your approval.</p>
    <div className="assistant-permission-grid">
      {Object.entries(assistantScopes).map(([scope, name]) => <label className="setting-row" key={scope}>
        <span>{name}</span>
        <input type="checkbox" disabled={busy || !denied} checked={!!denied && !denied.includes(scope)}
          onChange={(event) => void setScope(scope, event.target.checked)} />
      </label>)}
    </div>
    <Result result={result} />
  </details>;
}

function BackupSettings({ onRestore }: { onRestore: (workspace: WorkspaceStatus) => void }) {
  const [action, setAction] = useState<BackupAction>();
  const [result, setResult] = useState<ActionResult>();
  return (
    <>
      <div className="recovery-grid">
        <section className="surface recovery-card">
          <span className="tile-icon"><LockKeyhole size={19} /></span>
          <h2>Create encrypted backup</h2>
          <p>Save a copy of your workspace data and preferences, protected by a passphrase you choose.</p>
          <button className="action primary" onClick={() => { setResult(undefined); setAction("create"); }}>
            <ArrowDownToLine size={16} /> Create backup
          </button>
        </section>
        <section className="surface recovery-card">
          <span className="tile-icon"><RotateCcw size={19} /></span>
          <h2>Restore workspace</h2>
          <p>Replace workspace data from a verified backup. MyFinance saves an encrypted recovery copy first.</p>
          <button className="action" onClick={() => { setResult(undefined); setAction("restore"); }}>
            <RotateCcw size={16} /> Restore from backup
          </button>
        </section>
      </div>
      <div className="recovery-note"><Database size={17} /><p>Backups include local workspace records and preferences. ChatGPT credentials and diagnostic data stay outside the archive.</p></div>
      <Result result={result} />
      {action && <BackupDialog action={action} close={() => setAction(undefined)} onRestore={onRestore} onResult={setResult} />}
    </>
  );
}

function BackupDialog({ action, close, onRestore, onResult }: {
  action: BackupAction;
  close: () => void;
  onRestore: (workspace: WorkspaceStatus) => void;
  onResult: (result: ActionResult) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const create = action === "create";

  useEffect(() => {
    dialog.current?.showModal();
  }, []);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const values = new FormData(form);
    const passphrase = String(values.get("passphrase") ?? "");
    if ([...passphrase].length < 12) {
      setError("Use a passphrase with at least 12 characters.");
      return;
    }
    if (create && passphrase !== values.get("confirm")) {
      setError("The passphrases differ. Re-enter the confirmation.");
      return;
    }
    setError(undefined);
    setBusy(true);
    form.reset();
    try {
      if (create) {
        const name = await invoke<string | null>("backup_create", { passphrase });
        onResult({ text: name ? "Encrypted backup saved to " + name : "Backup canceled." });
      } else {
        const restored = await invoke<RestoreResult | null>("backup_restore", { passphrase });
        if (restored) onRestore(restored.workspace);
        onResult({ text: restored ? "Workspace restored. Recovery copy saved as " + restored.safetyCopyName + "." : "Restore canceled." });
      }
      close();
    } catch (failure) {
      setError(displayError(failure));
    } finally {
      setBusy(false);
    }
  }

  return (
    <dialog className="modal backup-dialog" ref={dialog} aria-labelledby="backup-title"
      onCancel={(event) => { event.preventDefault(); if (!busy) close(); }}>
      <form onSubmit={(event) => void submit(event)}>
        <div className="modal-title">
          <span className="tile-icon"><KeyRound size={19} /></span>
          <button type="button" className="icon-button" aria-label="Close dialog" onClick={close} disabled={busy}><X size={18} /></button>
        </div>
        <h2 id="backup-title">{create ? "Create encrypted backup" : "Restore from encrypted backup"}</h2>
        <p>{create ? "Keep your passphrase somewhere safe. It is required to restore this archive." :
          "Restoring replaces current workspace data. The selected archive’s passphrase will also protect the recovery copy."}</p>
        <label className="field">Backup passphrase
          <input type="password" name="passphrase" required minLength={12} maxLength={1024}
            autoComplete={create ? "new-password" : "current-password"} disabled={busy} autoFocus />
        </label>
        {create && <label className="field">Confirm passphrase
          <input type="password" name="confirm" required minLength={12} maxLength={1024} autoComplete="new-password" disabled={busy} />
        </label>}
        {error && <p className="feedback dangerous" role="alert">{error}</p>}
        {busy && <p className="work-status" role="status">Waiting for the file dialog or workspace operation…</p>}
        <div className="actions modal-actions">
          <button type="button" className="action" onClick={close} disabled={busy}>Cancel</button>
          <button type="submit" className="action primary" disabled={busy}>{create ? "Choose where to save" : "Choose backup and restore"}</button>
        </div>
      </form>
    </dialog>
  );
}
