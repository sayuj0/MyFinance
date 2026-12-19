import { invoke } from "@tauri-apps/api/core";
import { Activity } from "lucide-react";
import { useEffect, useState } from "react";
import { unitPrice } from "./wealth-data";
import { displayError } from "./workspace";
import "./intraday.css";

type IntradayTrade = { price: string; tradedAt: string };

export type IntradayStatus = {
  connected: boolean;
  trades: Partial<Record<string, IntradayTrade>>;
  warning: string | null;
};

const tradeTime = new Intl.DateTimeFormat(undefined, {
  month: "short", day: "numeric", year: "numeric", hour: "numeric", minute: "2-digit", second: "2-digit", timeZoneName: "short",
});

export function TradeTimestamp({ tradedAt }: { tradedAt: string }) {
  return <time dateTime={tradedAt}>{tradeTime.format(new Date(tradedAt))}</time>;
}

export function useIntradayTrades(symbolsKey: string) {
  const [status, setStatus] = useState<IntradayStatus>();
  const [error, setError] = useState<string>();

  useEffect(() => {
    if (!symbolsKey) return;
    let active = true;
    let refreshing = false;
    async function refresh() {
      if (refreshing || document.visibilityState === "hidden") return;
      refreshing = true;
      try {
        const next = await invoke<IntradayStatus>("investment_intraday_trades");
        if (active) {
          setStatus(next);
          setError(undefined);
        }
      } catch (failure) {
        if (active) setError(displayError(failure));
      } finally {
        refreshing = false;
      }
    }
    void refresh();
    const timer = window.setInterval(refresh, 20_000);
    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      active = false;
      window.clearInterval(timer);
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [symbolsKey]);

  return { status, error };
}

export function LiveVooPrice() {
  const { status, error } = useIntradayTrades("VOO");
  if (!status) return error ? <p role="status">{error}</p> : null;
  if (!status.connected) return <p className="live-voo-setup">Enable VOO intraday prices in Settings → Market data.</p>;
  const trade = status.trades.VOO;
  return <section className="live-voo" aria-label="VOO intraday price">
    <div className="live-voo-main">
      <span className="dashboard-icon"><Activity size={16} aria-hidden="true" /></span>
      <div><h3>VOO intraday</h3><span>Alpaca · IEX last trade</span></div>
      <strong>{trade ? unitPrice(trade.price, false) : "—"}</strong>
    </div>
    {trade && <p>Traded <TradeTimestamp tradedAt={trade.tradedAt} /></p>}
    {(error || status.warning) && <p role="status">{error ?? status.warning}</p>}
  </section>;
}
