import { useId, useMemo, useState } from "react";
import { ChartEmpty, ChartTooltip, moneyAxisLabels } from "./overview-charts";
import { formatAmount, formatSnapshotDate, ranges, rangeStart } from "./overview-data";
import type { Range } from "./overview-data";
import type { Allocation, HistoryPoint } from "./wealth-data";

const colors = ["#ad73f7", "#e2c9ff", "#8986e5", "#c189c5", "#7653ad", "#bdb3d7", "#636491"];

export function AllocationChart({ values, privateView }: { values: Allocation[]; privateView: boolean }) {
  const [selected, setSelected] = useState<string>();
  if (privateView) return <ChartEmpty privateView>Allocation hidden by financial privacy</ChartEmpty>;
  if (!values.length) return <ChartEmpty>No priced holdings or cash to allocate</ChartEmpty>;
  const total = values.reduce((sum, item) => sum + BigInt(item.value), 0n);
  const active = values.find(({ label }) => label === selected) ?? values[0];
  let offset = 0;
  const slices = values.map((item, index) => {
    const percent = Number(BigInt(item.value) * 1_000_000n / total) / 10_000;
    const start = offset;
    offset += percent;
    return { ...item, percent, start, color: colors[index % colors.length] };
  });
  return <div className="investment-allocation">
    <div className="allocation-ring"><svg viewBox="0 0 128 128" aria-hidden="true">
      <circle cx="64" cy="64" r="51" className="ring-track" />
      {slices.map((slice) => <circle key={slice.label} cx="64" cy="64" r="51" pathLength="100" fill="none"
        stroke={slice.color} strokeWidth={slice.label === active.label ? 14 : 10}
        transform="rotate(-90 64 64)" strokeDasharray={`${slice.percent} 100`} strokeDashoffset={-slice.start}
        onPointerEnter={() => setSelected(slice.label)} />)}
    </svg><span>{active.label}</span></div>
    <ul className="allocation-legend">{slices.map((slice) => <li key={slice.label}>
      <button type="button" aria-pressed={slice.label === active.label} onClick={() => setSelected(slice.label)}>
        <i style={{ backgroundColor: slice.color }} aria-hidden="true" /><span>{slice.label}</span>
        <strong>{slice.percent.toFixed(1)}%</strong><small>{formatAmount(slice.value)}</small>
      </button></li>)}</ul>
  </div>;
}

export function InvestmentChart({ history, privateView, benchmark, initialMode = "value", compactView = false }: {
  history: HistoryPoint[]; privateView: boolean; benchmark?: string;
  initialMode?: "value" | "return"; compactView?: boolean;
}) {
  const [mode, setMode] = useState(initialMode);
  const [range, setRange] = useState<Range>("ALL");
  const [focus, setFocus] = useState<number>();
  const readout = useId();
  const fill = useId();
  const plot = useMemo(() => privateView || !history.length ? undefined : investmentPlot(history, range, mode, benchmark),
    [history, range, mode, benchmark, privateView]);
  if (privateView) return <ChartEmpty privateView>History hidden by financial privacy</ChartEmpty>;
  if (!plot) return <ChartEmpty>Record activity and dated prices to see history</ChartEmpty>;
  const { data, hasAnchors, ceiling, floor, x, y, labels, valuePath, benchmarkPath } = plot;
  const current = Math.min(focus ?? data.length - 1, data.length - 1);
  const inspected = data[current];
  const inspectedValue = mode === "value" ? formatAmount(inspected.equity) : inspected.value === null ? "—" : `${inspected.value.toFixed(2)}%`;
  return <div className="investment-chart">
    <div className="finance-toolbar">
      {!compactView && <div className="chart-ranges" role="group" aria-label="Chart metric">
        <button type="button" aria-pressed={mode === "value"} onClick={() => setMode("value")}>Value</button>
        <button type="button" aria-pressed={mode === "return"} onClick={() => setMode("return")}>Flow-adjusted return</button>
      </div>}
      <div className="chart-ranges" role="group" aria-label="History range">
        {ranges.map((item) => <button type="button" key={item} aria-pressed={item === range}
          onClick={() => { setRange(item); setFocus(undefined); }}>{item}</button>)}
      </div>
    </div>
    {hasAnchors ? <>
      <div className="chart-plot">
        <div className="chart-axis" aria-hidden="true">{labels.map((label, index) => <span key={index}>
          {(ceiling !== floor || index === 1) && label}</span>)}</div>
        <div className="chart-stage"><svg viewBox="0 0 630 152" preserveAspectRatio="none" tabIndex={0} role="group" aria-label="Interactive investment history"
          aria-describedby={readout} onPointerMove={(event) => {
            const rect = event.currentTarget.getBoundingClientRect();
            const index = Math.round((event.clientX - rect.left) / rect.width * (data.length - 1));
            setFocus(Math.max(0, Math.min(data.length - 1, index)));
          }} onKeyDown={(event) => {
            const next = event.key === "ArrowLeft" ? Math.max(0, current - 1)
              : event.key === "ArrowRight" ? Math.min(data.length - 1, current + 1)
              : event.key === "Home" ? 0 : event.key === "End" ? data.length - 1 : null;
            if (next !== null) { event.preventDefault(); setFocus(next); }
          }}>
          {[8, 76, 144].map((height) => <line className="chart-gridline" key={height} x1="0" x2="630" y1={height} y2={height} />)}
          <defs><linearGradient id={fill} x2="0" y2="1">
            <stop offset="0%" stopColor="#a855f7" stopOpacity=".25" />
            <stop offset="100%" stopColor="#a855f7" stopOpacity=".015" />
          </linearGradient></defs>
          <g className="chart-series" key={mode + range}>
            {mode === "value" && data.length > 1 && <path d={`${valuePath} L${x(data.length - 1)} 152 L${x(0)} 152 Z`} fill={`url(#${fill})`} />}
            <path className="chart-stroke" d={valuePath} vectorEffect="non-scaling-stroke" />
            <path className="benchmark-line" d={benchmarkPath} vectorEffect="non-scaling-stroke" />
          </g>
          <line className="chart-crosshair" x1={x(current)} x2={x(current)} y1="8" y2="144" />
          {inspected.value !== null && <circle className="chart-point" cx={x(current)} cy={y(inspected.value)} r="4.5" />}
          {inspected.benchmark !== null && <circle className="benchmark-point" cx={x(current)} cy={y(inspected.benchmark)} r="3.5" />}
        </svg><ChartTooltip position={x(current) / 630 * 100} date={inspected.date}><strong>{inspectedValue}</strong></ChartTooltip></div>
      </div>
      <div className="trend-readout" id={readout} aria-live="polite">
        <span>{formatSnapshotDate(inspected.date)}</span>
        <strong>{inspectedValue}</strong>
        {mode === "return" && benchmark && <span>{benchmark} {inspected.benchmark === null ? "—" : `${inspected.benchmark.toFixed(2)}%`}</span>}
        {mode === "value" && !compactView && <span>Net contributions {formatAmount(inspected.netContributions)}</span>}
        <span className="chart-keyboard">Arrow keys to explore</span>
      </div>
    </> : <ChartEmpty>No complete return in this range</ChartEmpty>}
  </div>;
}

function investmentPlot(history: HistoryPoint[], range: Range, mode: "value" | "return", benchmark?: string) {
  const last = history.at(-1)!.date;
  const firstDate = range === "ALL" ? undefined : rangeStart(range, last);
  const visible = firstDate ? history.filter((point) => point.date >= firstDate) : history;
  const currentSegment = visible.filter((point) => point.returnBase !== null).at(-1)?.returnBase;
  const matching = visible.filter((point) => point.returnBase === currentSegment && point.returnIndex !== null);
  const commonStart = benchmark ? matching.find((point) => point.benchmarkPrice !== null) : undefined;
  const start = commonStart ?? matching[0];
  const rebased = (current: string | null, base: string | null | undefined) => {
    if (current === null || base == null || BigInt(base) <= 0n) return null;
    return Number((BigInt(current) - BigInt(base)) * 1_000_000n / BigInt(base)) / 10_000;
  };
  const data = visible.map((point) => {
    const inComparison = start !== undefined && point.date >= start.date && point.returnBase === start.returnBase;
    const performance = inComparison ? rebased(point.returnIndex, start?.returnIndex) : null;
    return { date: point.date, equity: point.equity, value: mode === "value" ? Number(BigInt(point.equity)) / 100 : performance,
      benchmark: mode === "return" && inComparison ? rebased(point.benchmarkPrice, commonStart?.benchmarkPrice) : null, netContributions: point.netContributions };
  });
  const anchors = data.flatMap(({ value, benchmark }) => [value, benchmark].filter((amount): amount is number => amount !== null));
  const ceiling = anchors.reduce((top, value) => Math.max(top, value), -Infinity);
  const floor = anchors.reduce((bottom, value) => Math.min(bottom, value), Infinity);
  const pad = Math.max(mode === "value" ? 1 : 0.5, (ceiling - floor) * 0.12);
  const x = (index: number) => data.length === 1 ? 315 : 8 + index * 614 / (data.length - 1);
  const y = (value: number) => 8 + (ceiling + pad - value) / (ceiling - floor + 2 * pad) * 136;
  function path(key: "value" | "benchmark") {
    let drawing = false;
    return data.map((point, index) => {
      const value = point[key];
      if (value === null) { drawing = false; return ""; }
      const command = `${drawing ? "L" : "M"}${x(index)} ${y(value)}`;
      drawing = true;
      return command;
    }).join(" ");
  }
  const values = [ceiling, (ceiling + floor) / 2, floor];
  const labels = mode === "value" ? moneyAxisLabels(values) : values.map((value) => `${value.toFixed(2)}%`);
  return { data, hasAnchors: anchors.length > 0, ceiling, floor, x, y, labels, valuePath: path("value"), benchmarkPath: path("benchmark") };
}
