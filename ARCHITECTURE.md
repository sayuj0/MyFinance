# Architecture

Tauri embeds the React and TypeScript frontend in the Windows WebView2 window. Typed IPC commands call a Rust application layer. The fixture module owns checked integer-cent calculations and SQLite approval transactions. The authentication module owns the temporary loopback listener, OpenID Connect validation, protected session storage, and serialized token renewal.

The OpenAI service uses the public Models and Responses endpoints with the granted ChatGPT OAuth token. The responses adapter processes SSE through completion, validates namespaced calls, and handles the fixed synthetic read and proposal operations. The Massive adapter fetches only the fixed VOO previous-session endpoint. The app is single-instance to prevent multiple processes from racing a token rotation.

The frontend reaches the workspace only through typed commands. A serialized SQLite connection manages the application ID, schema versions, preferences, accounts, and dated valuations. Phase 1 starts with no financial records. Diagnostics retain a separate synthetic SQLite file.

Schema 4 adds typed income profiles, recurring expenses, loans, and finance preferences and extends the existing account and snapshot tables. Rust uses integer cents and basis points, with widened integer arithmetic for calculations and totals. IPC carries monetary amounts as decimal strings in minor units. Mutations and the refreshed summary execute in a single SQLite transaction. Overview reads the same summary as Finances and Loans & Debt. Paycheck and payoff previews are calculation-only commands. The synthetic Windows rehearsal uses a temporary workspace created by the test binary.

Schema 5 adds investment activity, ledger valuation flags, manual unit prices, exposure weights, watchlist and benchmark preferences, and retirement plans. The Rust ledger replays typed events in date and entry order and validates the resulting cash and lots before committing. It uses fixed-scale share and unit-price integers plus integer cents for cash. Overview and Investments share the price and ledger calculations. The independent `market_cache.sqlite` stores Massive bars and fetch timestamps. The provider request receives the ticker and authorization key, with no workspace records attached. The market cache is cleared separately from workspace records.

Schema 6 adds typed planning records, notification preferences, and local dismissal and delivery history. Planning previews reuse payroll, loan, retirement, and account calculations through read-only commands. Scenario results and scheduled events are derived from those inputs. Reminder refreshes run while MyFinance is open. Native notifications originate in Rust and omit transaction names and amounts.

The native backup commands use Windows file dialogs and a background worker. SQLite’s Backup API takes a consistent in-memory image. Rust encrypts it before writing an archive to disk. A restore stages and checks the incoming image in memory, migrates recognized older schemas, saves an encrypted snapshot of the current workspace, and copies the validated image using SQLite’s destination transaction.

The NSIS installer uses a per-user installation path and bundles Evergreen WebView2 for offline setup. The installation and app-data directories are distinct.
