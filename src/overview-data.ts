import type { CoreSummary } from "./finance-data";
import type { PlanningSummary } from "./planning-data";
import type { MarketSummary } from "./wealth-data";

export type Size = "small" | "medium" | "wide" | "full";

export type LayoutItem = { id: string; size: Size; hidden: boolean };

export type Snapshot = { date: string; assetsMinor: string; liabilitiesMinor: string; fromRecords?: boolean; estimated?: boolean };

export type OverviewData = { layout: LayoutItem[]; defaults: LayoutItem[]; snapshots: Snapshot[]; finances: CoreSummary;
  market: MarketSummary; planning: PlanningSummary };

export const ranges = ["1W", "1M", "3M", "YTD", "1Y", "ALL"] as const;
export type Range = typeof ranges[number];
const utcDate = (date: string) => new Date(date + "T00:00:00Z");
const displayDate = new Intl.DateTimeFormat("en-US", { month: "short", day: "numeric", year: "numeric", timeZone: "UTC" });
const dollars = new Intl.NumberFormat("en-US");

export const formatSnapshotDate = (date: string) => displayDate.format(utcDate(date));

export function localDate(value = new Date()) {
  const two = (n: number) => String(n).padStart(2, "0");
  return value.getFullYear() + "-" + two(value.getMonth() + 1) + "-" + two(value.getDate());
}

export function formatAmount(value: bigint | string) {
  const amount = BigInt(value);
  const magnitude = amount < 0n ? -amount : amount;
  return (amount < 0n ? "−" : "") + "$" + dollars.format(magnitude / 100n) + "." +
    String(magnitude % 100n).padStart(2, "0");
}

export function amountInput(minor: string) {
  const value = BigInt(minor);
  const magnitude = value < 0n ? -value : value;
  return (value < 0n ? "-" : "") + String(magnitude / 100n) + "." + String(magnitude % 100n).padStart(2, "0");
}

export function parseAmount(value: string): string | undefined {
  const match = /^(\d+)(?:\.(\d{1,2}))?$/.exec(value.trim());
  if (!match) return;
  const cents = BigInt(match[1]) * 100n + BigInt((match[2] ?? "").padEnd(2, "0"));
  if (cents <= 9007199254740991n) return cents.toString();
}

export const netAmount = (snapshot: Snapshot) => BigInt(snapshot.assetsMinor) - BigInt(snapshot.liabilitiesMinor);

export function rangeStart(range: Exclude<Range, "ALL">, today: string) {
  const end = utcDate(today);
  const start = new Date(end);
  if (range === "YTD") {
    start.setUTCMonth(0, 1);
  } else if (range === "1W") {
    start.setUTCDate(start.getUTCDate() - 7);
  } else {
    const months = range === "1M" ? 1 : range === "3M" ? 3 : 12;
    start.setUTCMonth(start.getUTCMonth() - months, 1);
    const lastDay = new Date(Date.UTC(start.getUTCFullYear(), start.getUTCMonth() + 1, 0)).getUTCDate();
    start.setUTCDate(Math.min(end.getUTCDate(), lastDay));
  }
  return start.toISOString().slice(0, 10);
}

export function snapshotsInRange(snapshots: Snapshot[], range: Range, today = localDate()) {
  if (range === "ALL") return snapshots;
  const threshold = rangeStart(range, today);
  return snapshots.filter(({ date }) => date >= threshold && date <= today);
}

export function moveWidget(layout: LayoutItem[], id: string, nextIndex: number) {
  const previous = layout.findIndex((item) => item.id === id);
  if (previous === -1 || nextIndex < 0 || nextIndex >= layout.length || nextIndex === previous) return layout;
  const next = [...layout];
  const [item] = next.splice(previous, 1);
  next.splice(nextIndex, 0, item);
  return next;
}
