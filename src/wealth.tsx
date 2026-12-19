import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Plus, RefreshCw } from "lucide-react";
import { ChoiceField, DateField, FinanceDialog, Metrics, TextField, fieldText } from "./finance-forms";
import type { Remove } from "./finance-forms";
import { formatSnapshotDate, localDate } from "./overview-data";
import { displayError } from "./workspace";
import { TradeTimestamp, useIntradayTrades } from "./intraday";
import type { IntradayStatus } from "./intraday";
import { AllocationChart, InvestmentChart } from "./wealth-charts";
import { DecimalField, HoldingsView } from "./wealth-holdings";
import { RetirementView } from "./wealth-retirement";
import { exactDecimal, readWeights, unitPrice, writeWeights } from "./wealth-data";
import type { Exposure, InvestmentChange, InvestmentData, MarketConnectionStatus, Security } from "./wealth-data";
import "./wealth.css";

export function WealthWorkspace({ view, privateView, openAccounts }: {
  view: "portfolio" | "holdings" | "performance" | "retirement"; privateView: boolean; openAccounts: () => void;
}) {
  const [data, setData] = useState<InvestmentData>();
  const [error, setError] = useState<string>();
  const [confirmation, setConfirmation] = useState<{ title: string; description: string; action: () => Promise<void> }>();
  const changing = useRef(false);

  async function refresh() { setData(await invoke<InvestmentData>("investment_load")); }
  function load() {
    setError(undefined);
    void refresh().catch((failure) => setError(displayError(failure)));
  }
  useEffect(() => {
    load();
    const update = () => { if (!changing.current) load(); };
    window.addEventListener("market-prices-updated", update);
    return () => window.removeEventListener("market-prices-updated", update);
  }, []);

  async function change(change: InvestmentChange) {
    if (changing.current) throw new Error("An investment change is already saving.");
    changing.current = true;
    setError(undefined);
    try { setData(await invoke<InvestmentData>("investment_change", { change })); }
    finally { changing.current = false; }
  }
  if (!data) return <section className="surface finance-panel" role="status"><p>{error ?? "Loading investments…"}</p>
    {error && <button className="action" onClick={load}>Try again</button>}</section>;

  const remove: Remove = (title, description, action) => setConfirmation({ title, description, action });
  return <>
    {privateView && <p className="finance-privacy">Use Show amounts in the toolbar to edit investment records or see market values.</p>}
    {error && <p role="alert" className="feedback dangerous">{error}</p>}
    {view === "portfolio" && <PortfolioView data={data} privateView={privateView} change={change} remove={remove} refresh={refresh} />}
    {view === "holdings" && <HoldingsView data={data} privateView={privateView} change={change} remove={remove} openAccounts={openAccounts} />}
    {view === "performance" && <PerformanceView data={data} privateView={privateView} change={change} refresh={refresh} />}
    {view === "retirement" && <RetirementView data={data} privateView={privateView} change={change} remove={remove} openAccounts={openAccounts} />}
    {confirmation && <FinanceDialog title={confirmation.title} close={() => setConfirmation(undefined)} submit={confirmation.action}
      confirmLabel="Remove" danger><p>{confirmation.description}</p></FinanceDialog>}
  </>;
}

function PortfolioView({ data, privateView, change, remove, refresh }: {
  data: InvestmentData; privateView: boolean; change: (change: InvestmentChange) => Promise<void>; remove: Remove; refresh: () => Promise<void>;
}) {
  const p = data.market.portfolio;
  const empty = !data.entries.some(({ data }) => data.accountId !== null);
  const watched = data.market.watch;
  const otherSecurities = data.securities.filter((security) => !security.tracked);
  const { status: intraday, error: intradayError } = useIntradayTrades(privateView ? "" : watched.map(({ symbol }) => symbol).join(","));
  const [editor, setEditor] = useState<"manual" | "watch" | "exposure">();
  const [pricing, setPricing] = useState(false);
  const [preset, setPreset] = useState<{ symbol: string; date: string; price: string }>();
  const [exposure, setExposure] = useState<{ symbol: string; data: Exposure }>();

  return <div className="finance-stack portfolio-layout">
    <section className="surface finance-panel"><h2>Portfolio summary</h2>
      <Metrics privateView={privateView} values={[
        ["Portfolio value", p.value], ["Last comparable session move", p.sessionMove], ["Total gain since recorded opening", p.totalGain],
        ["Investment cash", empty ? null : p.cash], ["Contributions", empty ? null : p.deposits], ["Withdrawals", empty ? null : p.withdrawals],
        ["Open cost basis", empty ? null : p.costBasis], ["Realized gain", empty ? null : p.realized],
        ["Unrealized gain", p.unrealized], ["Dividends received", empty ? null : p.dividends],
      ]} />
      {empty && <p>Record account activity under Holdings to see portfolio totals.</p>}
      {p.unpriced > 0 && <p>{p.unpriced} open {p.unpriced === 1 ? "position needs a price" : "positions need prices"}. Allocation includes the priced portion and recorded cash.</p>}
      {p.stale > 0 && <p>{p.stale} open {p.stale === 1 ? "position uses a stale price" : "positions use stale prices"}.</p>}
    </section>
    <section className="surface finance-panel"><h2>Allocation by security</h2>
      <AllocationChart values={p.allocation} privateView={privateView} />
    </section>
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Exposure</h2>
      <button className="action" disabled={privateView} onClick={() => { setExposure(undefined); setEditor("exposure"); }}>Record exposure weights</button></div>
      <div className="finance-two"><div><h3>Asset class</h3><AllocationChart values={data.assetClasses} privateView={privateView} /></div>
        <div><h3>Sector</h3><AllocationChart values={data.sectors} privateView={privateView} /></div></div>
      {Object.entries(data.exposures).map(([symbol, value]) => <div className="finance-toolbar wealth-exposure-source" key={symbol}>
        <p>{symbol} · {value.source}</p><div className="actions">
          <button className="table-action" disabled={privateView} onClick={() => { setExposure({ symbol, data: value }); setEditor("exposure"); }}>Edit</button>
          <button className="table-action" disabled={privateView} onClick={() => remove("Remove exposure weights?", `Remove the source-backed weights for ${symbol}.`,
            () => change({ kind: "removeExposure", symbol }))}>Remove</button>
        </div></div>)}
      <p>Priced securities without supplied holdings weights appear as Unclassified.</p>
    </section>
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Market Watch</h2>
      <div className="actions">
        <button className="action" disabled={privateView} onClick={() => { setPreset(undefined); setEditor("manual"); }}><Plus size={16} /> Record manual price</button>
        <button className="action primary" onClick={() => setEditor("watch")}><Plus size={16} /> Add ticker</button>
        <button className="action" onClick={() => setPricing(true)}><RefreshCw size={15} /> Fetch daily prices</button>
      </div></div>
      {!privateView && watched.length > 0 && <p className="market-watch-feed">
        {intraday?.connected === false ? "Connect Alpaca in Settings → Market data for intraday prices." :
          intraday?.connected ? "Alpaca IEX · Refreshes about every 20 seconds while visible" : "Checking Alpaca connection…"}
      </p>}
      {!privateView && watched.length > 0 && (intradayError || intraday?.warning) &&
        <p className="feedback" role="status">{intradayError ?? intraday?.warning}</p>}
      <PriceTable securities={watched} privateView={privateView} intraday={intraday} untrack={(security) => remove("Remove ticker from Market Watch?",
        `Remove ${security.symbol} from Market Watch. Its ledger activity and prices can still be used.`,
        () => change({ kind: "track", symbol: security.symbol, enabled: false }))} />
      {otherSecurities.length > 0 && <details className="finance-details"><summary>Other security prices</summary>
        <PriceTable securities={otherSecurities} privateView={privateView} />
      </details>}
      {data.securities.some((symbol) => symbol.manual.length) && <details className="finance-details"><summary>Manual price history</summary>
        <div className="finance-table"><table><thead><tr><th>Symbol</th><th>Date</th><th>Unit price</th><th>Actions</th></tr></thead>
          <tbody>{data.securities.flatMap((security) => security.manual.map((value) => <tr key={security.symbol + value.date}>
            <th scope="row">{security.symbol}</th><td>{formatSnapshotDate(value.date)}</td><td>{unitPrice(value.price, privateView)}</td>
            <td><div className="actions"><button className="table-action" disabled={privateView} onClick={() => {
              setPreset({ symbol: security.symbol, date: value.date, price: value.price }); setEditor("manual");
            }}>Edit</button><button className="table-action" disabled={privateView} onClick={() => remove("Remove manual price?",
              `Remove the entered ${security.symbol} price for ${formatSnapshotDate(value.date)}.`,
              () => change({ kind: "removePrice", symbol: security.symbol, date: value.date }))}>Remove</button></div></td>
          </tr>))}</tbody></table></div>
      </details>}
      <button className="table-action wealth-clear" onClick={() => remove("Clear the Massive price cache?",
        "Remove downloaded market bars and fetch timestamps. If automatic refresh is enabled, MyFinance will fetch new copies on its next check.",
        async () => { await invoke("investment_clear_cache"); await refresh(); })}>Clear Massive cache</button>
    </section>
    {pricing && <MarketFetch choices={data.securities} benchmark={data.benchmark}
      batch={[...new Set([...data.market.watch.map((item) => item.symbol),
        ...data.market.positions.filter((row) => row.shares !== "0").map((row) => row.symbol)])]}
      refresh={refresh} close={() => setPricing(false)} />}
    {editor === "watch" && <FinanceDialog title="Add ticker to Market Watch" close={() => setEditor(undefined)}
      confirmLabel="Add ticker" submit={(form) => change({ kind: "track", symbol: fieldText(form, "symbol"), enabled: true })}>
      <TextField name="symbol" label="Ticker symbol" required autoFocus />
    </FinanceDialog>}
    {editor === "manual" && <FinanceDialog title={preset ? "Edit manual unit price" : "Record manual unit price"} close={() => setEditor(undefined)}
      submit={(form) => change({ kind: "savePrice", symbol: preset?.symbol ?? fieldText(form, "symbol"), date: preset?.date ?? fieldText(form, "date"),
        price: exactDecimal(fieldText(form, "price"), 6, "Unit price") })}>
      <div className="finance-fields">
        {preset ? <p>{preset.symbol} · {formatSnapshotDate(preset.date)}</p> : <>
          <TextField name="symbol" label="Ticker or private fund symbol" required autoFocus />
          <DateField name="date" label="Valuation date" value={localDate()} required />
        </>}
        <DecimalField name="price" label="Unit price (USD)" places={6} amount={preset?.price} required />
      </div>
      <p>Use the provider’s or plan’s actual unit price. A saved manual price takes priority on its date.</p>
    </FinanceDialog>}
    {editor === "exposure" && <ExposureEditor initial={exposure} submit={change} close={() => setEditor(undefined)} />}
  </div>;
}

function PriceTable({ securities, privateView, intraday, untrack }: {
  securities: Security[]; privateView: boolean; intraday?: IntradayStatus; untrack?: (security: Security) => void;
}) {
  if (!securities.length) return <p>No tickers on your watchlist.</p>;
  const showIntraday = !!untrack && !privateView;
  return <div className="finance-table"><table>
    <thead><tr><th scope="col">Symbol</th>{showIntraday && <th scope="col">Latest IEX trade</th>}
      <th scope="col">Daily or manual price</th>{untrack && <th scope="col">Watchlist</th>}</tr></thead>
    <tbody>{securities.map((security) => {
      const trade = intraday?.trades[security.symbol];
      const quote = security.quote;
      return <tr key={security.symbol}>
        <th scope="row">{security.symbol}</th>
        {showIntraday && <td>{trade ? <><strong className="market-watch-price">{unitPrice(trade.price, false)}</strong>
          <small><TradeTimestamp tradedAt={trade.tradedAt} /></small></> : <small>{intraday?.connected ? "No IEX trade yet" : "—"}</small>}</td>}
        <td>{quote ? <>{unitPrice(quote.price, privateView)}
          <small>{formatSnapshotDate(quote.date)} · {quote.retrievedAt ? "Massive end-of-day" : "Manual"}{quote.stale ? " · Stale" : ""}</small>
          {quote.retrievedAt && <small>Retrieved {new Date(quote.retrievedAt).toLocaleString()}</small>}</> : <small>No daily price</small>}</td>
        {untrack && <td><button className="table-action" aria-label={`Remove ${security.symbol} from Market Watch`} onClick={() => untrack(security)}>Remove</button></td>}
      </tr>;
    })}</tbody>
  </table></div>;
}

function MarketFetch({ choices, benchmark, refresh, close, batch = [], benchmarkOnly = false }: {
  choices: Security[]; benchmark: string; refresh: () => Promise<void>; close: () => void; batch?: string[]; benchmarkOnly?: boolean;
}) {
  const [message, setMessage] = useState<string>();
  const [savedKey, setSavedKey] = useState(false);
  const [scope, setScope] = useState("single");
  const keyInput = useRef<HTMLInputElement>(null);
  useEffect(() => {
    void invoke<MarketConnectionStatus>("investment_market_status").then(({ saved }) => setSavedKey(saved), () => {});
  }, []);
  const symbols = Object.fromEntries(choices.map(({ symbol }) => [symbol, symbol]));
  return <FinanceDialog title={benchmarkOnly ? `Fetch benchmark prices for ${benchmark}` : "Fetch end-of-day market prices"} close={close}
    previewLabel="Fetch prices" preview={async (values) => {
      const key = fieldText(values, "apiKey");
      if (keyInput.current) keyInput.current.value = "";
      const selected = benchmarkOnly ? [benchmark] : scope === "batch" ? batch : [fieldText(values, "override") || fieldText(values, "symbol")];
      setMessage(undefined);
      const prices: string[] = [];
      try {
        for (const symbol of selected) {
          const result = await invoke<{ symbol: string; latestSession: string; usedCache: boolean }>("investment_fetch_prices",
            { apiKey: key || null, symbol, benchmark: benchmarkOnly });
          prices.push(`${result.symbol} · Latest ${formatSnapshotDate(result.latestSession)} session${result.usedCache ? " (cached)" : ""}`);
        }
      } finally {
        if (prices.length) {
          await refresh();
          window.dispatchEvent(new Event("planning-updated"));
          setMessage(prices.join(" | "));
        }
      }
    }}>
    {savedKey ? <p>Using the Massive key saved in Settings → Market data.</p>
      : <label className="field">Massive Stocks API key<input ref={keyInput} name="apiKey" type="password" maxLength={256} autoComplete="off" required /></label>}
    {!benchmarkOnly && batch.length > 1 && <ChoiceField name="scope" label="Prices to fetch"
      choices={{ single: "One symbol", batch: "Tracked symbols and open holdings" }} value={scope} onChange={setScope} />}
    {!benchmarkOnly && scope === "single" && <div className="finance-fields">
      <ChoiceField name="symbol" label="Saved symbol" choices={symbols} value={choices.find((choice) => choice.symbol === "VOO")?.symbol} />
      <TextField name="override" label="Or enter another public symbol" />
    </div>}
    {!savedKey && <p>To enter your key once and get automatic updates, save it under Settings → Market data.</p>}
    {message && <p className="feedback" role="status">{message}</p>}
  </FinanceDialog>;
}

function PerformanceView({ data, privateView, change, refresh }: {
  data: InvestmentData; privateView: boolean; change: (change: InvestmentChange) => Promise<void>; refresh: () => Promise<void>;
}) {
  const [benchmark, setBenchmark] = useState(false);
  const [fetch, setFetch] = useState(false);
  return <div className="finance-stack">
    <section className="surface finance-panel"><div className="finance-toolbar"><h2>Portfolio performance</h2>
      <div className="actions"><button className="action" onClick={() => setBenchmark(true)}>Change benchmark</button>
        <button className="action primary" onClick={() => setFetch(true)}><RefreshCw size={15} /> Fetch {data.benchmark} benchmark</button></div></div>
      <InvestmentChart history={data.market.history} benchmark={data.benchmark} privateView={privateView} />
      <p>Flow-adjusted return links periods using the size and timing of contributions and withdrawals. {data.benchmark} is a split-adjusted price benchmark and excludes dividends. Only dated account values with usable prices are plotted.</p>
    </section>
    {benchmark && <FinanceDialog title="Change benchmark symbol" close={() => setBenchmark(false)}
      submit={(form) => change({ kind: "setBenchmark", symbol: fieldText(form, "symbol") })}>
      <TextField name="symbol" label="Public benchmark ticker" value={data.benchmark} required autoFocus />
    </FinanceDialog>}
    {fetch && <MarketFetch choices={[]} benchmark={data.benchmark} benchmarkOnly refresh={refresh} close={() => setFetch(false)} />}
  </div>;
}

function ExposureEditor({ initial, submit, close }: {
  initial?: { symbol: string; data: Exposure }; submit: (change: InvestmentChange) => Promise<void>; close: () => void;
}) {
  return <FinanceDialog title="Record source-backed exposure weights" close={close} submit={(form) => submit({
    kind: "saveExposure", symbol: initial?.symbol ?? fieldText(form, "symbol"), data: {
      source: fieldText(form, "source"), assets: readWeights(fieldText(form, "assets")), sectors: readWeights(fieldText(form, "sectors")),
    },
  })}>
    {initial ? <p>{initial.symbol}</p> : <TextField name="symbol" label="Ticker symbol" required autoFocus />}
    <label className="field">Data source and holdings date<input name="source" required maxLength={400} defaultValue={initial?.data.source} /></label>
    <p>Use published portfolio weights. Enter each category on a line like <code>US Equity | 75</code>. Each populated group must total 100%.</p>
    <div className="finance-fields"><label className="field">Asset class weights<textarea name="assets" rows={4} defaultValue={writeWeights(initial?.data.assets)} /></label>
      <label className="field">Sector weights<textarea name="sectors" rows={4} defaultValue={writeWeights(initial?.data.sectors)} /></label></div>
  </FinanceDialog>;
}
