# Specification

Phase 0 proves the Windows packaging architecture, deterministic local financial functions, supported ChatGPT plan usage, and an authorized market data feed. The prototype has three panels for the synthetic fixture, ChatGPT checks, and the VOO previous-session check.

The fixture has an initial annual salary of $96,000 and net worth of $34,500. It illustrates biweekly pay as 78% of gross over 26 payments. The fixed salary proposal is $105,000. A proposal previews the salary and paycheck impact, and an explicit local approval creates one audited write. Undo restores the previous salary and appends an audit entry.

Phase 1 provides the navigation shell, keyboard command palette, privacy switch, assistant drawer, and Settings. It uses GPT-6 Luna as the initial model preference and lets users choose another model. The workspace opens without synthetic financial records.

Phase 1 owns a versioned SQLite workspace in the Windows per-user data directory. The backup format is portable and passphrase-protected. Restore replaces workspace data only after authentication, schema and integrity validation, and a successful encrypted recovery copy. The synthetic diagnostic fixture and OAuth credentials are stored separately.

The original project brief governs later work on the Overview dashboard, financial records and calculations, planning, and conversational assistance.

## Navigation

The primary sidebar is ordered **Overview**, **Finances**, **Investments**, **Loans & Debt**, **Savings & Goals**, **Vacations**, and **Planning**. **AI Assistant** and **Settings** sit at the bottom. The sidebar uses spacing and a divider to group controls at a glance. It has room for every item at the minimum supported window height.

| Workspace | Internal views |
| --- | --- |
| Overview | Net Worth widget opens a detail view for breakdown, history, and later projections. Display unavailable values until recorded data supports them. |
| Finances | Income & Paychecks, Recurring Expenses, Paycheck Allocation, Assets & Accounts |
| Investments | Portfolio, Holdings, Performance, Retirement |
| Loans & Debt | Dedicated debt workspace with loan records and payoff analysis |
| Savings & Goals | Dedicated savings and goals workspace |
| Vacations | Dedicated vacation planning workspace |
| Planning | What-If Simulator, Major Purchases, Tax Planner, Financial Calendar |

Notifications open from the bell in the top-right toolbar. The command palette can open individual tabs and Net Worth Analysis. Backup and restore remains available in Settings as an optional workspace operation. Existing financial and planning requirements continue to apply in their new locations.
