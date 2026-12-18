import { ChartNoAxesCombined, EyeOff, PieChart } from "lucide-react";
import { useId, useMemo, useState } from "react";
import type { CSSProperties, ReactNode } from "react";
import {
  formatAmount, formatSnapshotDate, localDate, netAmount, ranges, snapshotsInRange,
} from "./overview-data";
import type { Range, Snapshot } from "./overview-data";

const compactMoney = new Intl.NumberFormat("en-US", {
  style: "currency", currency: "USD", notation: "compact", maximumFractionDigits: 1,
});
const exactAxisMoney = new Intl.NumberFormat("en-US", {
  style: "currency", currency: "USD", minimumFractionDigits: 0, maximumFractionDigits: 2,
});
const shortDate = new Intl.DateTimeFormat("en-US", { month: "short", day: "numeric", timeZone: "UTC" });
const dateValue = (date: string) => Date.parse(date + "T00:00:00Z");
const width = 620;
const height = 148;
const inset = 7;

export function moneyAxisLabels(values: number[]) {
  const compact = values.map((value) => compactMoney.format(value));
  return new Set(compact).size < new Set(values).size ? values.map((value) => exactAxisMoney.format(value)) : compact;
}

export function ChartEmpty({ children, privateView = false }: { children: ReactNode; privateView?: boolean }) {
  return (
    <div className="chart-empty">
      {privateView ? <EyeOff size={18} aria-hidden="true" /> : <ChartNoAxesCombined size={19} aria-hidden="true" />}
      <span>{children}</span>
    </div>
  );
}

export function ChartTooltip({ position, date, children }: { position: number; date: string; children: ReactNode }) {
  return <div className="chart-tooltip" style={{ "--chart-position": position + "cqw" } as CSSProperties} aria-hidden="true">
    <span>{formatSnapshotDate(date)}</span>{children}
  </div>;
}

function historyPlot(snapshots: Snapshot[], range: Range, today: string) {
  const visible = snapshotsInRange(snapshots, range, today);
  const times = visible.map(({ date }) => dateValue(date));
  const amounts = visible.map((item) => Number(netAmount(item)));
  const first = times[0];
  const last = times[times.length - 1];
  const low = amounts.reduce((limit, value) => Math.min(limit, value), Infinity);
  const high = amounts.reduce((limit, value) => Math.max(limit, value), -Infinity);
  const spacing = Math.max(100, (high - low) * 0.16);
  const bottom = low - spacing;
  const top = high + spacing;
  const points = visible.map((item, index) => ({
    item,
    x: first === last ? width / 2 : inset + (times[index] - first) / (last - first) * (width - 2 * inset),
    y: inset + (top - amounts[index]) / (top - bottom) * (height - 2 * inset),
  }));
  const path = points.map(({ x, y }, i) => (i === 0 ? "M " : "L ") + x.toFixed(2) + " " + y.toFixed(2)).join(" ");
  const area = points.length > 1 ? path + " L " + points.at(-1)!.x + " " + height + " L " + points[0].x + " " + height + " Z" : "";
  const labels = points.length ? moneyAxisLabels([top / 100, (top + bottom) / 200, bottom / 100]) : [];
  return { points, path, area, labels, low, high, first, last };
}

export function HistoryChart({ snapshots, privateView }: { snapshots: Snapshot[]; privateView: boolean }) {
  const [range, setRange] = useState<Range>("ALL");
  const [focusedIndex, setFocusedIndex] = useState<number>();
  const fill = useId();
  const axis = useId();
  const today = localDate();
  const { points, path, area, labels, low, high, first, last } = useMemo(
    () => historyPlot(snapshots, range, today), [snapshots, range, today]);
  const current = Math.min(focusedIndex ?? points.length - 1, points.length - 1);
  const active = points[current];
  const activeAmount = active && formatAmount(netAmount(active.item));

  return (
    <div className="trend">
      <div className="trend-toolbar">
        <span className="trend-caption">Net worth history</span>
        <div className="chart-ranges" role="group" aria-label="Net worth time range">
          {ranges.map((next) => <button key={next} aria-pressed={next === range}
            disabled={privateView} onClick={() => { setRange(next); setFocusedIndex(undefined); }}>{next}</button>)}
        </div>
      </div>
      {privateView ? <ChartEmpty privateView>Chart hidden by financial privacy</ChartEmpty> : !active ? (
        <ChartEmpty>{snapshots.length ? "No snapshots in this range" : "No net worth snapshots yet"}</ChartEmpty>
      ) : (
        <>
          <div className="chart-plot">
            <div className="chart-axis" aria-hidden="true">
              {labels.map((label, index) =>
                <span key={index}>{low !== high || index === 1 ? label : ""}</span>)}
            </div>
            <div className="chart-stage"><svg viewBox={"0 0 " + width + " " + height} preserveAspectRatio="none"
              tabIndex={0} role="group" aria-label="Interactive net worth history" aria-describedby={axis}
              onKeyDown={(event) => {
                let next: number;
                if (event.key === "ArrowLeft") next = Math.max(0, current - 1);
                else if (event.key === "ArrowRight") next = Math.min(points.length - 1, current + 1);
                else if (event.key === "Home") next = 0;
                else if (event.key === "End") next = points.length - 1;
                else return;
                event.preventDefault();
                setFocusedIndex(next);
              }}
              onPointerMove={(event) => {
                const rect = event.currentTarget.getBoundingClientRect();
                const x = (event.clientX - rect.left) / rect.width * width;
                // Dates can be unevenly spaced. Search the plotted coordinates.
                let left = 0;
                let right = points.length - 1;
                while (left < right) {
                  const mid = Math.floor((left + right) / 2);
                  if (points[mid].x < x) left = mid + 1;
                  else right = mid;
                }
                setFocusedIndex(left > 0 && x - points[left - 1].x <= points[left].x - x ? left - 1 : left);
              }}
              onPointerLeave={() => setFocusedIndex(undefined)}>
              <defs><linearGradient id={fill} x1="0" x2="0" y1="0" y2="1" gradientUnits="objectBoundingBox">
                <stop offset="0%" stopColor="#a855f7" stopOpacity=".33" />
                <stop offset="100%" stopColor="#a855f7" stopOpacity=".02" />
              </linearGradient></defs>
              {[inset, height / 2, height - inset].map((y) =>
                <line key={y} x1="0" x2={width} y1={y} y2={y} className="chart-gridline" />)}
              <g className="chart-series" key={range}>
                {area && <path d={area} fill={"url(#" + fill + ")"} />}
                <path d={path} className="chart-halo" vectorEffect="non-scaling-stroke" />
                <path d={path} className="chart-stroke" vectorEffect="non-scaling-stroke" />
              </g>
              <line x1={active.x} x2={active.x} y1={inset} y2={height - inset} className="chart-crosshair" />
              <circle cx={active.x} cy={active.y} r="4.5" className="chart-point" vectorEffect="non-scaling-stroke" />
            </svg><ChartTooltip position={active.x / width * 100} date={active.item.date}><strong>{activeAmount}</strong></ChartTooltip></div>
          </div>
          <div className="chart-dates" aria-hidden="true">
            <span>{shortDate.format(first)}</span>{first !== last && <span>{shortDate.format(last)}</span>}
          </div>
          <div className="trend-readout" id={axis} aria-live="polite">
            <span>{formatSnapshotDate(active.item.date)}{active.item.estimated ? " · Includes estimates" : ""}</span>
            <strong>{activeAmount}</strong>
            <span className="chart-keyboard">Arrow keys to explore</span>
          </div>
        </>
      )}
    </div>
  );
}

export function BalanceChart({ snapshot, privateView }: { snapshot?: Snapshot; privateView: boolean }) {
  const [active, setActive] = useState<"assets" | "liabilities">("assets");
  if (privateView) return <ChartEmpty privateView>Chart hidden by financial privacy</ChartEmpty>;
  if (!snapshot) return <div className="balance-chart balance-empty">
    <div className="balance-ring empty" aria-hidden="true"><PieChart size={21} className="ring-icon" /></div>
    <p>Record a snapshot to see this breakdown.</p>
  </div>;

  const assets = BigInt(snapshot.assetsMinor);
  const liabilities = BigInt(snapshot.liabilitiesMinor);
  const combined = Number(assets + liabilities);
  const assetsRatio = combined === 0 ? 0 : Number(assets) / combined * 100;
  const liabilitiesRatio = combined === 0 ? 0 : 100 - assetsRatio;
  const totals = [{ id: "assets", label: "Assets", value: assets }, { id: "liabilities", label: "Liabilities", value: liabilities }] as const;
  return (
    <div className="balance-chart">
      <div className="balance-ring">
        <svg viewBox="0 0 112 112" aria-hidden="true">
          <circle cx="56" cy="56" r="46" className="ring-track" />
          {assetsRatio > 0 && <circle cx="56" cy="56" r="46" pathLength="100"
            transform="rotate(-90 56 56)" strokeDasharray={assetsRatio + " 100"}
            className={"ring-assets" + (active === "assets" ? " active" : "")}
            onPointerEnter={() => setActive("assets")} />}
          {liabilitiesRatio > 0 && <circle cx="56" cy="56" r="46" pathLength="100"
            transform="rotate(-90 56 56)" strokeDasharray={liabilitiesRatio + " 100"}
            strokeDashoffset={-assetsRatio}
            className={"ring-liabilities" + (active === "liabilities" ? " active" : "")}
            onPointerEnter={() => setActive("liabilities")} />}
        </svg>
        {combined > 0 ? <span className="balance-center" aria-hidden="true">
          <strong>{Math.round(active === "assets" ? assetsRatio : liabilitiesRatio)}%</strong>
          <small>{active === "assets" ? "Assets" : "Liabilities"}</small>
        </span> : <PieChart size={22} className="ring-icon" aria-hidden="true" />}
      </div>
      <div className="balance-legend" role="group" aria-label="Balance chart categories">
        {totals.map(({ id, label, value }) =>
          <button key={id} className={"balance-key key-" + id} aria-pressed={active === id}
            onClick={() => setActive(id)}>
            <span><i aria-hidden="true" />{label}</span><strong>{formatAmount(value)}</strong>
          </button>,
        )}
      </div>
      <p className="balance-date">As of {formatSnapshotDate(snapshot.date)}</p>
    </div>
  );
}
