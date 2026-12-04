import type { Money, Schedule } from "./finance-data";
import { filingStatuses } from "./finance-data";
import { localDate } from "./overview-data";

export const priorities = { essential: "Essential", high: "High", normal: "Normal", flexible: "Flexible" };
export const currencies = { USD: "USD · US dollar", JPY: "JPY · Japanese yen", NPR: "NPR · Nepalese rupee", EUR: "EUR · Euro",
  GBP: "GBP · British pound", CAD: "CAD · Canadian dollar", AUD: "AUD · Australian dollar", INR: "INR · Indian rupee", THB: "THB · Thai baht",
  MXN: "MXN · Mexican peso", KRW: "KRW · South Korean won", CHF: "CHF · Swiss franc", NZD: "NZD · New Zealand dollar",
  SGD: "SGD · Singapore dollar", CNY: "CNY · Chinese yuan", PHP: "PHP · Philippine peso", VND: "VND · Vietnamese dong",
  IDR: "IDR · Indonesian rupiah", AED: "AED · UAE dirham", NOK: "NOK · Norwegian krone", SEK: "SEK · Swedish krona", ZAR: "ZAR · South African rand",
  OTHER: "Other currency" };
export const tripCosts = { flights: "Flights", lodging: "Accommodation", food: "Food and drinks", transportation: "Local transport",
  activities: "Activities", insurance: "Travel insurance", miscellaneous: "Miscellaneous", emergency: "Emergency buffer" };
export const buckets = { emergency: "Emergency savings", goals: "Savings goals", vacation: "Vacation savings", investments: "Investments",
  extraDebt: "Extra debt payments", expenseReserve: "Extra bill reserve", discretionary: "Discretionary spending" };
export const eventLabels = { paycheck: "Paycheck", bill: "Recurring bill", loan: "Loan payment", savings: "Goal contribution",
  goalDeadline: "Goal deadline", vacation: "Vacation contribution", vacationDeadline: "Departure", purchase: "Planned purchase",
  milestone: "Milestone", market: "Market alert" };
export const progressLabels = { funded: "Funded", overdue: "Past target date", onTrack: "On track", noPlan: "No planned contribution", short: "Projected shortfall" };
export const alertDirections = { atOrAbove: "At or above", atOrBelow: "At or below" };

export type PlanFunding = { saved: Money; priority: keyof typeof priorities; contribution: Money; schedule: Schedule };
export type Goal = { name: string; target: Money; deadline: string; accountId: string | null; funding: PlanFunding };
export type Fx = { usdRateUnits: string; asOf: string; source: string };
export type Trip = { name: string; destination: string; departure: string; leave: string; returnOn: string; travelers: number;
  currency: keyof typeof currencies; otherCurrency: string | null; otherDecimals: number | null; exchange: Fx | null;
  familyLodging: boolean; costs: Record<keyof typeof tripCosts, string>; funding: PlanFunding;
  assumptions: string; sourceUrl: string | null; sourceDate: string | null };
export type FundingProgress = { remaining: Money; requiredPerPaycheck: Money | null; completion: string | null; percentBps: number;
  status: keyof typeof progressLabels; plannedMonthly: Money };
export type TripResult = { localTotal: string; totalUsd: Money | null; perPersonUsd: Money | null; days: number; progress: FundingProgress | null };
export type Allocation = { name: string; bucket: keyof typeof buckets; amount: { mode: "fixed"; amount: Money } | { mode: "percent"; bps: number } };
export type AllocationSummary = { takeHome: Money | null; billReserve: Money | null; loanReserve: Money | null; discretionaryReserve: Money | null;
  available: Money | null; assigned: Money; unallocated: Money | null; overBudget: boolean; stateAmountMissing: boolean;
  lines: PlanRow<Allocation, Money | null>[] };
export type FundingImpact = { id: string; name: string; kind: "goal" | "trip"; priority: keyof typeof priorities; plannedMonthly: Money; coveredMonthly: Money | null };

export type Purchase = { name: string; date: string; price: Money; down: Money; aprBps: number; termMonths: number;
  upfrontFees: Money; runningMonthly: Money; retainedValue: Money };
export type PurchaseEstimate = { amountFinanced: Money; upfront: Money; monthlyPayment: Money; interest: Money; totalSpend: Money; firstDue: string | null;
  schedule: { date: string; amount: Money; principal: Money; interest: Money }[] };
export type Scenario = { name: string; salary: Money | null; traditional401k: Money | null; monthlyChange: Money; immediateSpend: Money; purchaseIds: string[];
  tripIds: string[]; payoffLoanIds: string[]; retirementAccount: string | null; years: number; annualGrowthBps: number };
export type ForecastPoint = { date: string; assets: Money; debt: Money; netWorth: Money };
export type ScenarioEstimate = { takeHome: Money | null; recurringMonthlyCash: Money | null; fundingRoom: Money | null;
  assetsAfter: Money | null; debtAfter: Money | null; netWorthAfter: Money | null; retirement: Money | null; retirementAccount: string | null;
  expectedOneTime: Money; newMonthlyCommitments: Money; missingConversions: string[]; history: ForecastPoint[];
  balanceBasis: string | null; stateAmountMissing: boolean };
export type TaxDraft = { name: string; year: number; filing: keyof typeof filingStatuses; jurisdiction: string;
  ordinaryIncome: Money; pretaxAdjustments: Money; deductionOverride: Money | null; nonrefundableCredits: Money;
  otherFederalTax: Money; federalWithheld: Money; estimatedPayments: Money; stateLiability: Money | null; statePaid: Money | null };
export type TaxEstimate = { deduction: Money; taxableIncome: Money; incomeTaxBeforeCredits: Money; federalLiability: Money;
  federalPaid: Money; federalBalance: Money; stateBalance: Money | null };
export type Milestone = { name: string; date: string };
export type MarketAlert = { symbol: string; direction: keyof typeof alertDirections; threshold: string };
export type PlanningEvent = { id: string; date: string; kind: keyof typeof eventLabels; name: string; amount: Money | null };
export type Inbox = { events: PlanningEvent[]; desktopAlerts: boolean };
export type SavedPlan<T> = { id: string; data: T };
export type PlanRow<T, U> = SavedPlan<T> & { result: U };
export type Choice = { id: string; name: string };
export type PlanningSummary = { goalCount: number; goalSaved: Money | null; goalTarget: Money | null; tripCount: number;
  tripSaved: Money | null; tripBudget: Money | null; unfundedTrips: number; plannedMonthly: Money;
  cashAfterFunding: Money | null; upcoming: PlanningEvent[] };
export type PlanningData = { goals: PlanRow<Goal, FundingProgress>[]; trips: PlanRow<Trip, TripResult>[];
  purchases: PlanRow<Purchase, PurchaseEstimate>[]; scenarios: SavedPlan<Scenario>[]; taxes: PlanRow<TaxDraft, TaxEstimate>[];
  milestones: SavedPlan<Milestone>[]; alerts: SavedPlan<MarketAlert>[]; accounts: Choice[]; loans: Choice[]; retirement: Choice[];
  emergencyExpenses: (Choice & { monthly: Money; suggestedEssential: boolean })[]; allocation: AllocationSummary; impacts: FundingImpact[];
  summary: PlanningSummary; defaultTax: TaxDraft | null; desktopAlerts: boolean; hasIncome: boolean };
type Payloads = { goal: Goal; trip: Trip; allocation: Allocation; purchase: Purchase; scenario: Scenario; tax: TaxDraft;
  milestone: Milestone; marketAlert: MarketAlert };
export type RecordKind = keyof Payloads;
export type PlanningChange = { [K in RecordKind]: { kind: K; id: string | null; data: Payloads[K] } }[RecordKind]
  | { kind: "remove"; id: string; record: RecordKind } | { kind: "setDesktopAlerts"; enabled: boolean };
export type ChangePlan = (change: PlanningChange) => Promise<void>;
export type PlanningView = "goals" | "vacations" | "allocation" | "simulator" | "purchases" | "tax" | "calendar";

export function localPlusDays(days: number) {
  const today = new Date();
  today.setDate(today.getDate() + days);
  return localDate(today);
}

export function currencyDecimals(currency: Trip["currency"], custom = 2) {
  return currency === "OTHER" ? custom : ["JPY", "KRW", "VND"].includes(currency) ? 0 : 2;
}

export function amountInCurrency(minor: string, currency: string, decimals: number) {
  const magnitude = BigInt(minor);
  const scale = 10n ** BigInt(decimals);
  const whole = new Intl.NumberFormat("en-US").format(magnitude / scale);
  const fraction = decimals ? "." + (magnitude % scale).toString().padStart(decimals, "0") : "";
  return `${currency} ${whole}${fraction}`;
}
