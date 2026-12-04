import { Channel, invoke } from "@tauri-apps/api/core";
import { ArrowUpRight, Bot, Check, ClipboardList, Globe, History, LockKeyhole, Send, Sparkles } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { displayError, modelName } from "./workspace";
import type { Connection } from "./workspace";
import "./assistant.css";

type Data = null | string | number | boolean | Data[] | { [key: string]: Data };
type Change = { label: string; before: Data; after: Data };
type Effect = { label: string; before: string | null; after: string | null };
type Review = { id: string; purpose: string } & (
  | { kind: "read"; scope: string; filter: string | null; data: Data }
  | { kind: "write"; changes: Change[] | null; effects: Effect[] }
);
type Source = { title: string; url: string };
type Reply = { text: string; pending: Review | null; sources?: Source[] };
type Message = { role: "user" | "assistant" | "local"; text: string; sources?: Source[] };
type Audit = { id: string; appliedAt: string; undoneAt: string | null; changes: Change[]; effects: Effect[]; canUndo: boolean };

const setupPrompt = "Let’s set up MyFinance. Ask me the financial questions you need, then help me fill in my workspace.";
const nextSetupPrompt = "Continue my guided setup. Ask me the next questions you need to finish setting up MyFinance.";
export const assistantScopes: Record<string, string> = {
  income: "Income and paycheck", expenses: "Recurring expenses", accounts: "Assets and accounts",
  loans: "Loans and debt", cashFlow: "Cash flow totals", netWorth: "Net worth totals and snapshots",
  portfolio: "Portfolio and holdings", investmentActivity: "Investment activity", investmentSettings: "Investment settings",
  retirement: "Retirement plans", goals: "Savings and goals", vacations: "Vacation plans",
  allocations: "Paycheck allocation", purchases: "Major purchases", scenarios: "What-if scenarios", scenarioForecast: "Saved scenario forecast", taxes: "Tax drafts",
  calendar: "Saved calendar milestones", alerts: "Market alerts", notifications: "Notification inbox", layout: "Overview widgets", preferences: "Workspace preferences",
};

export function useAssistant(onChange: () => void) {
  const [messages, setMessages] = useState<Message[]>([]);
  const [draft, setDraft] = useState("");
  const [review, setReview] = useState<Review | null>(null);
  const [stream, setStream] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const [research, setResearch] = useState(false);
  const [setup, setSetup] = useState(false);
  const [audit, setAudit] = useState<Audit[]>();
  const running = useRef(false);

  function add(message: Message) {
    setMessages((items) => [...items, message]);
  }

  async function run(work: () => Promise<void>) {
    if (running.current) return;
    running.current = true;
    setError(undefined);
    setBusy(true);
    setStream("");
    try {
      await work();
    } catch (failure) {
      setError(displayError(failure));
    } finally {
      setStream("");
      setBusy(false);
      running.current = false;
    }
  }

  function channel() {
    const channel = new Channel<string>();
    channel.onmessage = (delta) => setStream((text) => text + delta);
    return channel;
  }

  function accept(reply: Reply) {
    if (reply.text) add({ role: "assistant", text: reply.text, sources: reply.sources });
    setReview(reply.pending);
  }

  function send(input = draft, startSetup = false) {
    const message = input.trim();
    if (!message || review || running.current) return;
    const publicQuestion = research && !startSetup;
    void run(async () => {
      const original = draft;
      setDraft("");
      setAudit(undefined);
      if (startSetup) { setSetup(true); setResearch(false); }
      add({ role: "user", text: message });
      try {
        const stream = channel();
        accept(publicQuestion
          ? await invoke<Reply>("assistant_research", { question: message, stream })
          : await invoke<Reply>("assistant_send", { message, setup: startSetup, stream }));
      } catch (failure) {
        setDraft(original || message);
        throw failure;
      }
    });
  }

  function openReview(review: Review) {
    const command = review.kind === "read" ? "assistant_review_context" : "assistant_review_changes";
    void run(async () => setReview(await invoke<Review>(command, { id: review.id })));
  }

  function share(id: string) {
    void run(async () => accept(await invoke<Reply>("assistant_share_context", { id, stream: channel() })));
  }

  function apply(id: string) {
    void run(async () => {
      await invoke("assistant_apply", { id });
      setReview(null);
      setAudit(undefined);
      add({ role: "local", text: "Approved changes saved to MyFinance." });
      onChange();
    });
  }

  function decline(id: string) {
    void run(async () => {
      await invoke("assistant_decline", { id });
      setReview(null);
      add({ role: "local", text: "Request declined." });
    });
  }

  function reset() {
    void run(async () => {
      await invoke("assistant_reset");
      setMessages([]);
      setReview(null);
      setDraft("");
      setSetup(false);
      setResearch(false);
      setAudit(undefined);
    });
  }

  function toggleAudit() {
    if (audit) setAudit(undefined);
    else void run(async () => setAudit(await invoke<Audit[]>("assistant_audit")));
  }

  function undo(id: string) {
    void run(async () => {
      await invoke("assistant_undo", { id });
      add({ role: "local", text: "Approved changes undone." });
      onChange();
      setAudit(await invoke<Audit[]>("assistant_audit"));
    });
  }

  function source(url: string) {
    void invoke("assistant_open_source", { url }).catch((failure) => setError(displayError(failure)));
  }

  return { messages, draft, setDraft, review, stream, busy, error, research, setResearch, setup, audit,
    send, openReview, share, apply, decline, reset, toggleAudit, undo, source };
}

export function AssistantPanel({ session, model, connection, privacy, onSettings }: {
  session: ReturnType<typeof useAssistant>;
  model: string;
  connection: Connection;
  privacy: boolean;
  onSettings: () => void;
}) {
  const { messages, draft, setDraft, review, stream, busy, error, research, setResearch, setup, audit } = session;
  const transcript = useRef<HTMLDivElement>(null);
  const [undoId, setUndoId] = useState<string>();
  const canSend = connection.planEnabled && !busy && !review;
  const atEnd = useRef(true);

  useEffect(() => {
    if (atEnd.current && transcript.current) transcript.current.scrollTop = transcript.current.scrollHeight;
  }, [messages, stream, review?.id]);

  return (
    <section className="assistant-panel" aria-label="MyFinance Assistant">
      <div className="assistant-toolbar">
        <button className="action assistant-model" onClick={onSettings} title="Change model in AI & models">
          <Bot size={16} /> <span>{modelName(model)}</span>
        </button>
        <div className="assistant-tools">
          <button className="icon-button" title="Change history" aria-label="Change history" aria-pressed={!!audit}
            disabled={busy || privacy} onClick={() => { setUndoId(undefined); session.toggleAudit(); }}><History size={17} /></button>
          <button className="action" disabled={busy} onClick={() => { setUndoId(undefined); session.reset(); }}>New chat</button>
        </div>
      </div>

      {privacy ? <div className="surface assistant-empty"><LockKeyhole size={20} /><h2>Privacy mode is on</h2>
        <p>Show amounts using the eye icon to open the conversation and review financial details.</p></div> : <>
        {!connection.planEnabled && <div className="assistant-callout">
          <p>{connection.signedIn ? "Approve ChatGPT plan usage to start a conversation." : "Connect ChatGPT to start a conversation."}</p>
          <button className="action" onClick={onSettings}>AI &amp; models <ArrowUpRight size={14} /></button>
        </div>}

        {audit && <section className="surface assistant-audit" aria-label="Assistant change history">
          <h2>Change history</h2>
          {audit.length === 0 && <p>Approved Assistant changes will appear here.</p>}
          {audit.map((entry) => <details key={entry.id}>
            <summary>{new Date(entry.appliedAt).toLocaleString()} · {entry.changes.length} {entry.changes.length === 1 ? "record" : "records"}
              {entry.undoneAt && " · Undone"}</summary>
            <ChangeList changes={entry.changes} effects={entry.effects} />
            {entry.canUndo && (undoId === entry.id
              ? <div className="assistant-review-actions">
                <p>Restore the previous values shown above?</p>
                <button className="action" disabled={busy} onClick={() => setUndoId(undefined)}>Cancel</button>
                <button className="action primary" disabled={busy} onClick={() => { setUndoId(undefined); session.undo(entry.id); }}>Confirm undo</button>
              </div>
              : <button className="action" disabled={busy || !!review} onClick={() => setUndoId(entry.id)}>Undo this change</button>)}
          </details>)}
        </section>}

        <div ref={transcript} className="assistant-transcript" aria-label="Conversation"
          onScroll={(event) => { const element = event.currentTarget; atEnd.current = element.scrollHeight - element.scrollTop - element.clientHeight < 36; }}>
          {!messages.length && !stream && <div className="surface assistant-empty">
            <span className="assistant-mark"><Sparkles size={22} /></span>
            <h2>What would you like to work on?</h2>
            <p>Set up your finances, ask a question, or describe something to update.</p>
            <div className="assistant-starters">
              <button className="action primary" disabled={!canSend} onClick={() => session.send(setupPrompt, true)}>
                <ClipboardList size={16} /> Set up MyFinance
              </button>
              <button className="action" disabled={!canSend} onClick={() => { setResearch(false); setDraft("How much can I save from each paycheck?"); }}>Plan my paycheck</button>
            </div>
          </div>}
          {messages.map((message, index) => <div className={"assistant-message " + message.role} key={index}>
            <span className="assistant-speaker">{message.role === "user" ? "You" : message.role === "assistant" ? "Assistant" : "MyFinance"}</span>
            <p>{message.text}</p>
            {message.sources?.length ? <ul className="assistant-sources">
              {message.sources.map((source) => <li key={source.url}>
                <button className="surface-link" title={source.url} onClick={() => session.source(source.url)}>
                  {source.title || new URL(source.url).hostname} <ArrowUpRight size={13} />
                </button>
              </li>)}
            </ul> : null}
          </div>)}
          {stream && <div className="assistant-message assistant" aria-label="Assistant is writing">
            <span className="assistant-speaker">Assistant</span><p>{stream}</p>
          </div>}
        </div>

        {review && <section className="surface assistant-review" aria-label={review.kind === "read" ? "Review data access" : "Review proposed changes"}>
          <h2>{review.kind === "read" ? <><LockKeyhole size={17} /> Review data access</> : <><ClipboardList size={18} /> Review proposed changes</>}</h2>
          <p>{review.purpose}</p>
          {review.kind === "read" ? <>
            <strong>{assistantScopes[review.scope] ?? review.scope}{review.filter && ` · ${review.filter}`}</strong>
            {review.data === null ? <p>Preview this section locally to see exactly what ChatGPT would receive.</p>
              : <div className="assistant-disclosure">
                <p>Share the values shown below with {modelName(model)} for the current request. Sections already approved in this request may be included again.</p>
                <DataTree data={review.data} />
              </div>}
          </> : review.changes === null ? <p>Preview the exact saved values, proposed updates, and estimated impact locally.</p>
            : <ChangeList changes={review.changes} effects={review.effects} />}
          <div className="assistant-review-actions">
            <button className="action" disabled={busy} onClick={() => session.decline(review.id)}>Decline</button>
            {review.kind === "read"
              ? review.data === null
                ? <button className="action primary" disabled={busy} onClick={() => session.openReview(review)}>Preview data</button>
                : <button className="action primary" disabled={busy || !connection.planEnabled} onClick={() => session.share(review.id)}>Share with ChatGPT</button>
              : review.changes === null
                ? <button className="action primary" disabled={busy} onClick={() => session.openReview(review)}>Preview changes</button>
                : <button className="action primary" disabled={busy} onClick={() => session.apply(review.id)}><Check size={15} /> Approve and save</button>}
          </div>
        </section>}

        {error && <p className="feedback dangerous" role="alert">{error}</p>}
        {busy && !stream && <p className="work-status" role="status">Working…</p>}

        <form className="assistant-composer" onSubmit={(event) => { event.preventDefault(); if (canSend) session.send(); }}>
          <label className="assistant-composer-label">
            <span>{research ? "Public research question" : "Message MyFinance"}</span>
            <textarea rows={3} value={draft} maxLength={6000} onChange={(event) => setDraft(event.target.value)}
              placeholder={research ? "Compare public travel costs for Japan and Nepal" : "Ask a question or describe an update"}
              disabled={!connection.planEnabled} onKeyDown={(event) => {
                if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  if (canSend) session.send();
                }
              }} />
          </label>
          <div className="assistant-composer-actions">
            <div className="assistant-mode-actions">
              <button type="button" className="action" aria-pressed={research} disabled={!canSend} onClick={() => setResearch(!research)}>
                <Globe size={15} /> Public research
              </button>
              {setup && !research && <button type="button" className="action" disabled={!canSend || !!draft.trim()}
                onClick={() => session.send(nextSetupPrompt)}>Continue setup</button>}
            </div>
            <button className="action primary" type="submit" disabled={!canSend || !draft.trim()}>
              <Send size={14} /> {research ? "Search" : "Send"}
            </button>
          </div>
          <p>{research ? "Use public details only. This search sends just this question to ChatGPT."
            : "Chat messages go to ChatGPT. Saved financial records and changes each have a separate approval."}</p>
        </form>
      </>}
    </section>
  );
}

function label(value: string) {
  return value.replaceAll("_", " ").replace(/([a-z0-9])([A-Z])/g, "$1 $2").replace(/^./, (first) => first.toUpperCase());
}

function DataTree({ data }: { data: Data }) {
  if (data === null) return <span className="assistant-null">None</span>;
  if (Array.isArray(data)) {
    return data.length ? <ol className="assistant-data-array">{data.map((value, index) => <li key={index}><DataTree data={value} /></li>)}</ol>
      : <span className="assistant-null">No entries</span>;
  }
  if (typeof data !== "object") return <span className="assistant-data-value">{typeof data === "boolean" ? (data ? "Yes" : "No") : (String(data) || "Empty")}</span>;
  return <dl className="assistant-data-tree">{Object.entries(data).map(([key, value]) => <div key={key}>
    <dt>{label(key)}</dt><dd><DataTree data={value} /></dd>
  </div>)}</dl>;
}

function money(cents: string | null) {
  if (cents === null) return "Unavailable";
  const value = BigInt(cents);
  const magnitude = value < 0n ? -value : value;
  return `${value < 0n ? "−" : ""}$${(magnitude / 100n).toLocaleString() }.${(magnitude % 100n).toString().padStart(2, "0")}`;
}

function ChangeList({ changes, effects }: { changes: Change[]; effects: Effect[] }) {
  return <div className="assistant-change-list">
    {effects.length > 0 && <dl className="assistant-effects">{effects.map((effect) => <div key={effect.label}>
      <dt>{effect.label}</dt><dd>{money(effect.before)} <span aria-label="changes to">→</span> <strong>{money(effect.after)}</strong></dd>
    </div>)}</dl>}
    <p className="assistant-units">Record details use stored units, including cents for USD, basis points for rates, and hundred-millionths for shares and millionths for market prices.</p>
    {changes.map(({ label: title, before, after }, index) => <details className="assistant-change" key={index} open={changes.length <= 2}>
      <summary>{before === null ? "Add" : after === null ? "Remove" : "Update"} {title}</summary>
      <div className="assistant-values">
        <div><h3>Current</h3><DataTree data={before} /></div>
        <div><h3>Proposed</h3><DataTree data={after} /></div>
      </div>
    </details>)}
  </div>;
}
