export const frequencies = {
  weekly: "Weekly", biweekly: "Every two weeks", semimonthly: "Twice a month",
  monthly: "Monthly", quarterly: "Quarterly", annual: "Annually",
};
export const assetCategories = {
  cash: "Cash", checking: "Checking", savings: "Savings", highYieldSavings: "High-yield savings",
  brokerage: "Brokerage", retirement: "Retirement", vehicle: "Vehicle", realEstate: "Real estate", other: "Other asset",
};
export const loanCategories = {
  student: "Student", auto: "Auto", mortgage: "Mortgage", personal: "Personal", family: "Family",
  creditCard: "Credit card", other: "Other debt",
};
export const expenseCategories = {
  housing: "Housing", internet: "Internet", phone: "Phone", insurance: "Insurance", utilities: "Utilities",
  subscription: "Subscription", other: "Other expense",
};
export const filingStatuses = {
  single: "Single", joint: "Married filing jointly", separate: "Married filing separately",
  headOfHousehold: "Head of household", survivingSpouse: "Qualifying surviving spouse",
};
export const interestMethods = { periodic: "APR divided by payment frequency", daily365: "Daily simple interest (actual days / 365)" };
export const sources = { confirmed: "Confirmed", market: "Market-derived", estimated: "Estimated", projected: "Projected" };
export const deductionFields = {
  traditional: "Traditional 401(k)", roth: "Roth 401(k)", health: "Pre-tax health insurance",
  dentalVision: "Pre-tax dental and vision", hsa: "Payroll HSA (pre-tax)",
  otherCafeteria: "Other deductions exempt from income tax and FICA",
  otherPretax: "Other deductions exempt from income tax only", otherPosttax: "Other post-tax deductions",
};

export type Money = string;
export type Schedule = { firstDue: string; frequency: keyof typeof frequencies; secondDay: number | null };
export type IncomeSource = { name: string; annual: Money; employeeWages: boolean };
export type Income = {
  name: string; salary: Money; bonus: Money; additional: IncomeSource[]; schedule: Schedule;
  state: string; filing: keyof typeof filingStatuses; taxYear: number;
  stateWithholdingAnnual: Money | null; federalWithholdingAnnual: Money | null; actualTakeHome: Money | null;
} & Record<keyof typeof deductionFields, Money>;
export type Paycheck = {
  annualGross: Money; grossPerCheck: Money; federalLiability: Money; socialSecurity: Money; medicare: Money;
  federalWithholdingAnnual: Money | null; stateWithholdingAnnual: Money | null;
  additionalMedicare: Money; deductions: Money; estimatedTakeHome: Money; effectiveTakeHome: Money;
  monthlyTakeHome: Money; annualTakeHome: Money; nextPayday: string; stateAmountMissing: boolean; usedActualTakeHome: boolean;
};
export type Expense = {
  name: string; amount: Money; category: keyof typeof expenseCategories; schedule: Schedule; start: string | null; end: string | null;
};
export type Valuation = { date: string; amount: Money; provenance: keyof typeof sources };
export type Account = {
  id: string; name: string; category: keyof typeof assetCategories; currency: string;
  valuations: Valuation[]; currentIndex: number | null;
};
export type Loan = {
  name: string; category: keyof typeof loanCategories; original: Money; balance: Money; balanceDate: string;
  aprBasisPoints: number; variable: boolean; interestMethod: keyof typeof interestMethods;
  start: string; termMonths: number; payment: Money; schedule: Schedule; extra: Money;
  lender: string; accountId: string | null; planned: boolean;
};
export type Payment = { date: string; payment: Money; principal: Money; interest: Money; balance: Money };
type Payoff = { date: string | null; interest: Money | null; reason: string | null; schedule: Payment[] };
export type LoanProjection = { requiredOnly: Payoff; withExtra: Payoff; interestSaved: Money | null; contractualEnd: string };
type PayoffStrategy = { date: string | null; interest: Money | null; order: string[] };
export type DebtComparison = { snowball: PayoffStrategy; avalanche: PayoffStrategy; monthlyBudget: Money };

export type Commitment = { name: string; date: string; amount: Money; loan: boolean };
export type BalanceLine = { name: string; date: string; amount: Money; provenance: Valuation["provenance"] };
export type RecordedBalance = {
  date: string; assetsMinor: Money; liabilitiesMinor: Money; estimated: boolean;
  assets: BalanceLine[]; liabilities: BalanceLine[]; excludedAccounts: number;
};
export type CoreSummary = {
  balance: RecordedBalance | null; annualSalary: Money | null; paycheck: Paycheck | null; monthlyExpenses: Money;
  monthlyDebtPayments: Money; monthlyDiscretionary: Money; monthlyObligations: Money;
  cashFlow: Money | null; outstandingDebt: Money | null; upcomingLoanPayments: Money | null;
  retirementBalance: Money | null; commitments: Commitment[];
};
export type Saved<T> = { id: string; data: T };
export type FinanceData = {
  incomes: Saved<Income>[]; activeIncome: string | null;
  expenses: (Saved<Expense> & { nextDue: string | null; active: boolean })[];
  accounts: Account[]; loans: Saved<Loan>[]; summary: CoreSummary;
};

export type FinanceChange =
  | { kind: "saveIncome"; id: string | null; data: Income }
  | { kind: "selectIncome" | "removeIncome" | "removeExpense" | "removeAccount" | "removeLoan"; id: string }
  | { kind: "saveExpense"; id: string | null; data: Expense }
  | { kind: "setDiscretionary"; amount: Money }
  | { kind: "saveAccount"; id: string | null; name: string; category: Account["category"] }
  | { kind: "saveValuation"; id: string; data: Valuation; edit: boolean }
  | { kind: "removeValuation"; id: string; date: string; provenance: Valuation["provenance"] }
  | { kind: "saveLoan"; id: string | null; data: Loan };
