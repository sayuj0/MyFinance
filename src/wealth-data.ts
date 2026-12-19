import type { Money, Schedule, Valuation } from "./finance-data";

export type Quote = { date: string; price: string; retrievedAt: string | null; stale: boolean };
export type Security = { symbol: string; tracked: boolean; quote: Quote | null; manual: Quote[] };
export type Allocation = { label: string; value: Money };
export type Holding = { accountId: string; symbol: string; shares: string; costBasis: Money; averagePrice: string | null;
  quote: Quote | null; value: Money | null; realized: Money; unrealized: Money | null; dividends: Money; sessionMove: Money | null };
export type Portfolio = { value: Money | null; cash: Money; deposits: Money; withdrawals: Money; costBasis: Money;
  realized: Money; unrealized: Money | null; dividends: Money; totalGain: Money | null; sessionMove: Money | null;
  unpriced: number; stale: number; activePositions: number; allocation: Allocation[] };
export type HistoryPoint = { date: string; equity: Money; netContributions: Money;
  returnIndex: string | null; returnBase: string | null; benchmarkPrice: string | null };
export type MarketSummary = { portfolio: Portfolio; positions: Holding[]; watch: Security[];
  history: HistoryPoint[]; retirementProjection: Money | null };

export const activities = { deposit: "Deposit cash", withdrawal: "Withdraw cash", buy: "Buy shares", sell: "Sell shares", dividend: "Cash dividend",
  reinvest: "Reinvest dividend", stockContribution: "Employer stock contribution", split: "Stock split" };
export const fundingSources = { general: "General deposit", employee: "Employee contribution", employerCash: "Employer cash contribution",
  transfer: "Transfer" };
export type Trade = { shares: string; price: string; gross: Money | null; fees: Money };
export type Activity =
  | { kind: "deposit"; amount: Money; funding: keyof typeof fundingSources }
  | { kind: "withdrawal"; amount: Money }
  | { kind: "buy" | "sell"; symbol: string; trade: Trade }
  | { kind: "dividend"; symbol: string; amount: Money }
  | { kind: "reinvest"; symbol: string; dividend: Money; trade: Trade }
  | { kind: "stockContribution"; symbol: string; shares: string; price: string }
  | { kind: "split"; symbol: string; newShares: number; oldShares: number };
export type EntryInput = { accountId: string | null; date: string; activity: Activity };
export type Entry = { id: string; data: EntryInput };
export type InvestmentAccount = { id: string; name: string; category: "brokerage" | "retirement";
  ledgerEnabled: boolean; ledgerValue: Money | null };
export type Band = { label: string; bps: number };
export type Exposure = { source: string; sectors: Band[]; assets: Band[] };
export const retirementTypes = { traditional401k: "Traditional 401(k)", roth401k: "Roth 401(k)", traditionalIra: "Traditional IRA",
  rothIra: "Roth IRA", hsa: "HSA", other: "Other retirement account" };
export type Plan = {
  accountType: keyof typeof retirementTypes; currentAge: number; retirementAge: number; salary: Money | null;
  salaryGrowthBps: number; employeeBps: number; employeeFixed: Money; employeeLimit: Money | null; combinedLimit: Money | null;
  matchFirstBps: number; matchFirstCapBps: number; matchSecondBps: number; matchSecondCapBps: number;
  employerCash: Money; employerStock: Money; frequency: Schedule["frequency"];
  conservativeBps: number; moderateBps: number; optimisticBps: number; inflationBps: number;
  initialBalance: Money | null; employerBalance: Money; vestedBps: number; vestAfterYears: number; gradedVesting: boolean;
  targetAllocation: Band[];
};
export type ProjectionPoint = { age: number; balance: Money; realBalance: Money; vestedBalance: Money };
export type Projection = { startingBalance: Money; salaryUsed: Money; firstYearEmployee: Money; firstYearEmployer: Money;
  conservative: ProjectionPoint[]; moderate: ProjectionPoint[]; optimistic: ProjectionPoint[] };
export type RetirementAccount = { id: string; name: string; ledgerEnabled: boolean; value: Money | null; date: string | null;
  provenance: Valuation["provenance"] | null; employeeContributions: Money; employerContributions: Money;
  manualHistory: Valuation[]; plan: Plan | null; projection: Projection | null; projectionStatus: string | null };
export type InvestmentData = { market: MarketSummary; accounts: InvestmentAccount[]; entries: Entry[]; securities: Security[];
  benchmark: string; sectors: Allocation[]; assetClasses: Allocation[]; exposures: Record<string, Exposure>;
  retirement: RetirementAccount[]; activeSalary: Money | null };

export type InvestmentChange =
  | { kind: "saveEntry"; id: string | null; data: EntryInput }
  | { kind: "removeEntry"; id: string }
  | { kind: "setLedgerValuation"; accountId: string; enabled: boolean }
  | { kind: "savePrice"; symbol: string; date: string; price: string }
  | { kind: "removePrice"; symbol: string; date: string }
  | { kind: "track"; symbol: string; enabled: boolean }
  | { kind: "setBenchmark" | "removeExposure"; symbol: string }
  | { kind: "saveExposure"; symbol: string; data: Exposure }
  | { kind: "savePlan"; accountId: string; plan: Plan }
  | { kind: "removePlan"; accountId: string };

const max = 9_007_199_254_740_991n;

export function decimalInput(amount: string, places: number) {
  const value = BigInt(amount);
  const magnitude = (value < 0n ? -value : value).toString().padStart(places + 1, "0");
  const whole = places > 0 ? magnitude.slice(0, -places) : magnitude;
  const fraction = places > 0 ? magnitude.slice(-places).replace(/0+$/, "") : "";
  return (value < 0n ? "-" : "") + whole + (fraction ? "." + fraction : "");
}

export function exactDecimal(input: string, places: number, label: string, signed = false): string {
  const match = /^(-?)(\d+)(?:\.(\d+))?$/.exec(input.trim());
  if (!match || (!signed && match[1]) || (match[3]?.length ?? 0) > places || input.length > 32) {
    throw new Error(`${label} requires ${places === 0 ? "a whole number" : `up to ${places} decimals`}.`);
  }
  const amount = BigInt(match[2] + (match[3] ?? "").padEnd(places, "0"));
  if (amount > max) throw new Error(`${label} exceeds the supported range.`);
  return (match[1] ? -amount : amount).toString();
}

export function unitPrice(amount: string | null | undefined, privateView: boolean) {
  return amount == null ? "—" : privateView ? "••••" : "$" + decimalInput(amount, 6);
}

export function writeWeights(bands?: Band[]) {
  return bands?.map((band) => `${band.label} | ${decimalInput(String(band.bps), 2)}`).join("\n");
}

export function readWeights(text: string): Band[] {
  return text.split("\n").filter((line) => line.trim()).map((line) => {
    const [label, weight, extra] = line.split("|");
    if (!label?.trim() || !weight?.trim() || extra !== undefined) throw new Error("Use one category and weight per line, separated by a vertical bar.");
    return { label: label.trim(), bps: Number(exactDecimal(weight, 2, "Allocation percentage")) };
  });
}
export type MarketConnectionStatus = { saved: boolean; warning: string | null };
