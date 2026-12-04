import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import type { FormEvent, ReactNode } from "react";
import "./diagnostics.css";
import { BalanceChart, HistoryChart } from "./overview-charts";
import type { Snapshot } from "./overview-data";

type Summary = {
  salaryCents: number;
  takeHomeCents: number;
  netWorthCents: number;
  revision: number;
  changes: number;
  canUndo: boolean;
};
type Proposal = {
  id: number;
  previousSalaryCents: number;
  proposedSalaryCents: number;
  previousTakeHomeCents: number;
  proposedTakeHomeCents: number;
};
type Connection = { signedIn: boolean; planEnabled: boolean };
type Model = { slug: string; display_name: string };
type Citation = { title: string; url: string };
type Quote = { ticker: string; close: string; sessionDate: string; retrievedAt: string };
type Result = { kind: "success" | "error" | "progress"; message: string };
type Panel = "fixture" | "chat" | "market";

const money = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" });
const reportTime = new Intl.DateTimeFormat("en-US", { dateStyle: "medium", timeStyle: "short" });
const errorText = (error: unknown) =>
  typeof error === "string" ? error : "The operation failed. Try again.";

const chartFixture: Snapshot[] = [
  { date: "2026-06-30", assetsMinor: "4185000", liabilitiesMinor: "1297500" },
  { date: "2026-08-31", assetsMinor: "4324000", liabilitiesMinor: "1267000" },
  { date: "2026-09-30", assetsMinor: "4278000", liabilitiesMinor: "1249000" },
  { date: "2026-10-31", assetsMinor: "4540000", liabilitiesMinor: "1220000" },
  { date: "2026-11-27", assetsMinor: "4692300", liabilitiesMinor: "1205400" },
  { date: "2026-12-02", assetsMinor: "4782100", liabilitiesMinor: "1204800" },
];

function Status({ result }: { result?: Result }) {
  return (
    <div aria-live="polite" role="status">
      {result && <p className={"status " + result.kind}>{result.message}</p>}
    </div>
  );
}

function Stat({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="stat">
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

export function Diagnostics({ preferredModel, privacyMode, onConnectionChange }: {
  preferredModel: string;
  privacyMode: boolean;
  onConnectionChange: (connection: Connection) => void;
}) {
  const [summary, setSummary] = useState<Summary>();
  const [proposal, setProposal] = useState<Proposal>();
  const [connection, setConnection] = useState<Connection>();
  const [models, setModels] = useState<Model[]>([]);
  const [model, setModel] = useState("");
  const [planOnly, setPlanOnly] = useState(false);
  const [citations, setCitations] = useState<Citation[]>([]);
  const [quote, setQuote] = useState<Quote>();
  const [pending, setPending] = useState(false);
  const [results, setResults] = useState<Partial<Record<Panel, Result>>>({});
  const marketKey = useRef<HTMLInputElement>(null);
  const formatMoney = (cents: number) => privacyMode ? "••••" : money.format(cents / 100);

  function status(panel: Panel, result: Result) {
    setResults((previous) => ({ ...previous, [panel]: result }));
  }

  useEffect(() => {
    void invoke<Summary>("fixture_summary").then(setSummary, (error) =>
      status("fixture", { kind: "error", message: errorText(error) }),
    );
    void invoke<Connection>("chatgpt_status").then(setConnection, (error) =>
      status("chat", { kind: "error", message: errorText(error) }),
    );
  }, []);

  async function run(panel: Panel, message: string, operation: () => Promise<string>) {
    setPending(true);
    status(panel, { kind: "progress", message });
    try {
      status(panel, { kind: "success", message: await operation() });
    } catch (error) {
      status(panel, { kind: "error", message: errorText(error) });
    } finally {
      setPending(false);
    }
  }

  async function discover(renew: boolean) {
    const discovered = await invoke<Model[]>("chatgpt_models", { renew });
    setModels(discovered);
    setModel((current) => discovered.some(({ slug }) => slug === current) ? current :
      discovered.find(({ slug }) => slug === preferredModel)?.slug ?? "");
    return discovered.length;
  }

  function connect() {
    setPlanOnly(false);
    void run("chat", "Complete ChatGPT authorization in your default browser.", async () => {
      const connected = await invoke<Connection>("chatgpt_connect");
      setConnection(connected);
      onConnectionChange(connected);
      if (!connected.planEnabled) return "Signed in. Enable ChatGPT plan usage to run the AI checks.";
      const count = await discover(false);
      return "ChatGPT plan usage is connected. Discovered " + count + " selectable models.";
    });
  }

  function refresh(renew: boolean) {
    void run("chat", renew ? "Testing token renewal…" : "Loading account models…", async () => {
      const count = await discover(renew);
      return (renew ? "Renewal succeeded. " : "") + "Discovered " + count + " selectable models.";
    });
  }

  function disconnect() {
    void run("chat", "Signing out…", async () => {
      const message = await invoke<string>("chatgpt_disconnect");
      const signedOut = await invoke<Connection>("chatgpt_status");
      setConnection(signedOut);
      onConnectionChange(signedOut);
      setModels([]);
      setModel("");
      setPlanOnly(false);
      setCitations([]);
      return message;
    });
  }

  function propose(command: "fixture_propose" | "chatgpt_propose_salary") {
    const remote = command === "chatgpt_propose_salary";
    void run(remote ? "chat" : "fixture", "Preparing a synthetic salary proposal…", async () => {
      setProposal(await invoke<Proposal>(command, remote ? { model } : undefined));
      return "Proposal ready. Review the change in Synthetic fixture.";
    });
  }

  function approve() {
    if (!proposal) return;
    const proposalId = proposal.id;
    void run("fixture", "Applying the approved synthetic change…", async () => {
      setSummary(await invoke<Summary>("fixture_approve", { proposalId }));
      setProposal(undefined);
      return "Salary updated and recorded in the audit log.";
    });
  }

  function undo() {
    void run("fixture", "Reversing the last approval…", async () => {
      setSummary(await invoke<Summary>("fixture_undo"));
      setProposal(undefined);
      return "Previous salary restored. The audit log records the reversal.";
    });
  }

  function fetchQuote(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const apiKey = marketKey.current?.value ?? "";
    if (marketKey.current) marketKey.current.value = "";
    setQuote(undefined);
    void run("market", "Requesting VOO’s previous trading session…", async () => {
      setQuote(await invoke<Quote>("market_voo", { apiKey }));
      return "Massive returned a valid previous-session bar.";
    });
  }

  const canRun = Boolean(model && connection?.planEnabled && planOnly && !pending);
  return (
    <div className="diagnostics" aria-busy={pending}>
      <section className="surface chart-diagnostics" aria-label="Synthetic chart preview">
        <h2>Synthetic chart preview</h2>
        <p>Explore the Overview charts with sample balances.</p>
        <div className="dashboard-grid">
          <div className="widget-wide"><HistoryChart snapshots={chartFixture} privateView={privacyMode} /></div>
          <div className="widget-small"><BalanceChart snapshot={chartFixture.at(-1)} privateView={privacyMode} /></div>
        </div>
      </section>

      <section className="card fixture" aria-labelledby="fixture-title">
        <div className="section-title">
          <h2 id="fixture-title">Synthetic fixture</h2>
          <p>Paycheck example uses 78% of gross over 26 payments.</p>
        </div>
        {summary && (
          <dl className="stats">
            <Stat label="Annual salary">{formatMoney(summary.salaryCents)}</Stat>
            <Stat label="Illustrative take-home">{formatMoney(summary.takeHomeCents)}</Stat>
            <Stat label="Net worth">{formatMoney(summary.netWorthCents)}</Stat>
            <Stat label="Audit entries">{summary.changes}</Stat>
          </dl>
        )}
        <div className="actions">
          <button onClick={() => propose("fixture_propose")} disabled={pending || !summary}>
            {privacyMode ? "Propose salary locally" : "Propose $105,000 locally"}
          </button>
          <button onClick={undo} disabled={pending || !summary?.canUndo}>Undo last approval</button>
        </div>
        {proposal && (
          <div className="proposal">
            <h3>Review salary proposal</h3>
            <dl>
              <div><dt>Annual salary</dt><dd>{formatMoney(proposal.previousSalaryCents)} → {formatMoney(proposal.proposedSalaryCents)}</dd></div>
              <div><dt>Illustrative take-home</dt><dd>{formatMoney(proposal.previousTakeHomeCents)} → {formatMoney(proposal.proposedTakeHomeCents)}</dd></div>
            </dl>
            <div className="actions">
              <button className="primary" disabled={pending} onClick={approve}>Approve synthetic change</button>
              <button disabled={pending} onClick={() => setProposal(undefined)}>Dismiss</button>
            </div>
          </div>
        )}
        <Status result={results.fixture} />
      </section>

      <div className="integrations">
        <section className="card" aria-labelledby="ai-title">
          <div className="section-title">
            <h2 id="ai-title">ChatGPT plan</h2>
            <p>
              {connection?.planEnabled ? "Plan usage authorized" :
                connection?.signedIn ? "Signed in · Plan usage needs consent" : "Disconnected"}
            </p>
          </div>
          <div className="actions">
            <button className="primary" disabled={pending} onClick={connect}>
              {connection?.signedIn ? "Reconnect ChatGPT" : "Continue with ChatGPT"}
            </button>
            <button disabled={pending} onClick={() => void run("chat", "Opening usage settings…", async () => {
              await invoke("open_usage");
              return "Manage app limits and credit use in ChatGPT settings.";
            })}>Manage usage</button>
            <button disabled={pending || !connection?.signedIn} onClick={disconnect}>Sign out</button>
          </div>
          {connection?.planEnabled && (
            <>
              <div className="actions model-actions">
                <button disabled={pending} onClick={() => refresh(false)}>Discover models</button>
                <button disabled={pending} onClick={() => refresh(true)}>Test renewal</button>
              </div>
              <label className="field">
                Model
                <select disabled={pending || !models.length} value={model} onChange={(event) => setModel(event.target.value)}>
                  <option value="" disabled>{models.length ? "Choose an available model" : "Discover available models"}</option>
                  {models.map(({ slug, display_name }) => <option key={slug} value={slug}>{display_name}</option>)}
                </select>
              </label>
              <label className="check">
                <input type="checkbox" checked={planOnly} disabled={pending} onChange={(event) => setPlanOnly(event.target.checked)} />
                I confirmed credit use after the plan limit is off in Manage usage.
              </label>
              <p className="help">AI checks send a test prompt. The read-only check also sends the fixture’s synthetic net worth.</p>
              <div className="actions">
                <button disabled={!canRun} onClick={() => void run("chat", "Streaming the inference test…", async () =>
                  "Received: " + await invoke<string>("chatgpt_inference", { model }),
                )}>Test inference</button>
                <button disabled={!canRun} onClick={() => void run("chat", "Testing the read-only function…", async () =>
                  "Read-only round trip returned " + formatMoney(await invoke<number>("chatgpt_read_fixture", { model })),
                )}>Test read-only tool</button>
                <button disabled={!canRun} onClick={() => propose("chatgpt_propose_salary")}>Test salary proposal</button>
                <button disabled={!canRun} onClick={() => void run("chat", "Searching for the public Vanguard fund profile…", async () => {
                  setCitations([]);
                  setCitations(await invoke<Citation[]>("chatgpt_research", { model }));
                  return "Web search returned a cited Vanguard source.";
                })}>Test web research</button>
              </div>
              {citations.length > 0 && (
                <ul className="citations">
                  {citations.map(({ url, title }) => <li key={url}><button disabled={pending} onClick={() =>
                    void run("chat", "Opening the cited page…", async () => {
                      await invoke("open_vanguard_source", { url });
                      return "Opened the cited Vanguard page in your browser.";
                    })
                  }>{title} ↗</button></li>)}
                </ul>
              )}
            </>
          )}
          <Status result={results.chat} />
        </section>

        <section className="card market" aria-labelledby="market-title">
          <div className="section-title">
            <h2 id="market-title">VOO market data</h2>
            <p>Massive · Previous trading session</p>
          </div>
          <form onSubmit={fetchQuote}>
            <label className="field">Massive API key
              <input ref={marketKey} type="password" autoComplete="off" spellCheck={false} maxLength={256} disabled={pending} />
            </label>
            <p className="help">The key is used for this request and cleared from the form.</p>
            <button className="primary" disabled={pending} type="submit">Fetch VOO close</button>
          </form>
          {quote && (
            <dl className="stats quote">
              <Stat label={quote.ticker + " close"}>{privacyMode ? "••••" : "USD " + quote.close}</Stat>
              <Stat label="Trading session">{quote.sessionDate}</Stat>
              <Stat label="Retrieved">{reportTime.format(new Date(quote.retrievedAt))}</Stat>
            </dl>
          )}
          <Status result={results.market} />
        </section>
      </div>
    </div>
  );
}
