import {
  Bot, CalendarDays, ChartNoAxesCombined, CircleDollarSign, CreditCard, Flag,
  Landmark, LayoutDashboard, ListChecks, PieChart, Plane, Receipt, Scale,
  Settings2, ShoppingBag, SlidersHorizontal, Sprout, Wallet,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";

type Tab = { id: string; label: string; icon: LucideIcon; description: string };

export const pageTabs = {
  finances: [
    { id: "income", label: "Income & Paychecks", icon: Wallet, description: "Manage income profiles, payroll deductions, and paycheck estimates." },
    { id: "expenses", label: "Recurring Expenses", icon: Receipt, description: "Review recurring obligations, payment dates, and amounts." },
    { id: "allocation", label: "Paycheck Allocation", icon: ListChecks, description: "Plan how each paycheck funds obligations, savings, and discretionary income." },
    { id: "accounts", label: "Assets & Accounts", icon: Landmark, description: "Manage local account records and dated valuations." },
  ],
  investments: [
    { id: "portfolio", label: "Portfolio", icon: PieChart, description: "View portfolio value, gains and losses, and allocation." },
    { id: "holdings", label: "Holdings", icon: ChartNoAxesCombined, description: "Review positions, contributions, and sourced market valuations." },
    { id: "performance", label: "Performance", icon: ChartNoAxesCombined, description: "Review historical returns and benchmark comparisons." },
    { id: "retirement", label: "Retirement", icon: Sprout, description: "Review retirement balances, contributions, and projections." },
  ],
  planning: [
    { id: "simulator", label: "What-If Simulator", icon: SlidersHorizontal, description: "Compare scenarios before applying changes to confirmed records." },
    { id: "purchases", label: "Major Purchases", icon: ShoppingBag, description: "Compare planned costs and their effects on future cash flow." },
    { id: "tax", label: "Tax Planner", icon: Scale, description: "Estimate taxes using dated rules for your jurisdiction and year." },
    { id: "calendar", label: "Financial Calendar", icon: CalendarDays, description: "Review paydays, payment due dates, and savings deadlines." },
  ],
} as const satisfies Record<string, readonly Tab[]>;

export const primaryNavigation = [
  { id: "overview", label: "Overview", icon: LayoutDashboard },
  { id: "finances", label: "Finances", icon: Wallet },
  { id: "investments", label: "Investments", icon: ChartNoAxesCombined },
  { id: "debt", label: "Loans & Debt", icon: CreditCard },
  { id: "goals", label: "Savings & Goals", icon: Flag },
  { id: "vacations", label: "Vacations", icon: Plane },
  { id: "planning", label: "Planning", icon: SlidersHorizontal },
] as const;

export const utilityNavigation = [
  { id: "assistant", label: "AI Assistant", icon: Bot },
  { id: "settings", label: "Settings", icon: Settings2 },
] as const;

export const standaloneDescriptions = {
  debt: "Review loan balances, payment schedules, and payoff scenarios.",
  goals: "Track funding, deadlines, and progress toward savings targets.",
  vacations: "Plan trips, estimate costs in the local currency, and save toward departure.",
};

export const navigation = [...primaryNavigation, ...utilityNavigation];
export type Route = typeof navigation[number]["id"];
export type TabRoute = keyof typeof pageTabs;
export type TabId = typeof pageTabs[TabRoute][number]["id"];
export type View = TabId | "net-worth";

export function hasTabs(route: Route): route is TabRoute {
  return route === "finances" || route === "investments" || route === "planning";
}

type Destination = {
  route: Route;
  view?: View;
  label: string;
  group?: string;
  icon: LucideIcon;
};

export const destinations = navigation.flatMap<Destination>((item) => {
  const page = { route: item.id, label: item.label, icon: item.icon };
  if (hasTabs(item.id)) {
    return [page, ...pageTabs[item.id].map(({ id, label, icon }) => ({
      route: item.id,
      view: id,
      label,
      icon,
      group: item.label,
    }))];
  }
  return item.id === "overview"
    ? [page, { route: "overview", view: "net-worth", label: "Net Worth Analysis", icon: CircleDollarSign, group: item.label }]
    : [page];
});
