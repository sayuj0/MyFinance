# Testing

## Market Watch intraday updates in 0.7.9

All 59 release tests passed. The new tests cover batched IEX requests, exact price and timestamp parsing, incomplete quote responses, refresh scheduling, and reopening a saved watchlist.

The Windows rehearsal used synthetic records and mocked Alpaca trades to verify adding and removing tickers, including VOO, retaining existing security prices, and updating multiple rows on a 20-second refresh. It also checked privacy mode and the protected Alpaca connection controls.

## Free VOO intraday feed in 0.7.8

All 57 release tests and ten native Windows workflow groups passed. The Alpaca tests verify the read-only IEX request, exact price parsing, trade timestamps, and protected credential storage and removal. A local production-frontend check displayed a synthetic intraday quote and the separate end-of-day price, then hid the intraday card when privacy mode was enabled. A live check requires the user's Alpaca paper API credentials.

## Massive session dates in 0.7.7

All 54 release tests and nine native workflow groups passed. Coverage includes the December 2026 overnight timestamp change, the legacy cache migration, and retrying when a request returns only older bars. Historical test cases cover both standard and daylight time in New York. [Massive daily bar format](https://massive.com/docs/rest/stocks/aggregates/custom-bars)

The installed update reused the saved Massive connection and automatically populated both VOO series through the December 17, 2026 session. The previous build had displayed that session as December 16. The verification occurred before Massive released the December 18 daily bar. [Massive release timing](https://massive.com/knowledge-base/article/on-the-free-basic-plan-when-can-i-pull-the-previous-trading-days-data)

## Automatic market refresh in 0.7.6

All 52 release tests and nine native workflow groups passed. The new checks exercise Windows-protected key storage across reopen, replacing and removing the key, session cutoff and weekend handling, and skipping current cached series. The native check uses a synthetic key and disables provider access. It verifies the one-time Settings setup, a fetch dialog that uses the saved credential, and removal during an automatic refresh.

## Final Windows regression for 0.7.5

- The TypeScript production build and release Clippy passed. All 49 automated tests passed, including SQLite migration, financial calculations, investment history, assistant approval and undo, and encrypted archive rejection and recovery.
- Eight native Windows checks passed using a fresh synthetic workspace. The checks covered Overview, chart inspection, saved widget layouts, keyboard navigation, finances, debt, investments and retirement, savings and vacations, planning and the calendar, the notification inbox, model selection, privacy, and encrypted backup and restore. Manual investment price and cash activity saves were verified against the backend. Windows acknowledged three synthetic reminders through the notification plugin. Visual system toast display was outside the check.
- Live ChatGPT returned Luna in the model catalog and passed guided setup, scoped data sharing, and local save approval with synthetic records. Public research failed because the connected service returned no completed web search. A second diagnostic received the same outcome with automatic selection and HTTP 400 with preview search.
- The Investments page fetched 500 live VOO daily bars from Massive into the isolated test cache. The approved key was entered directly in the app.

## Phase 5

The optimized Rust suite checks schema 6 migration, dated currency conversion, cent-rounded financing, scenario isolation, funding deadlines, emergency reserves, paycheck allocations, tax estimates, and persisted inbox dismissal. The synthetic Windows rehearsal checks the savings pages, emergency reserve preview, vacation estimates, scenario comparison, tax planner, paycheck allocation, calendar, and notification inbox.

The separately identified verification installer checks Windows setup and launch against a synthetic SQLite database. The reminder check confirms that the Windows notification plugin accepts the request and SQLite stores the delivery IDs. Visual display in the system toast area requires a separate check.

## Phase 4

The optimized Rust suite checks migration from schema 4, fractional FIFO cost, split handling, equity marks, external flows, retirement matching and vesting, provider response validation, rate limiting, and cache clearing. The synthetic Windows rehearsal checks Overview totals, Portfolio, Holdings, flow-adjusted Performance, and Retirement. Live Massive retrieval still needs an authorized API key. The market tests use fixture data and a local cache.

## Phase 3

The optimized Rust suite uses deterministic synthetic workspaces and dates to verify payroll estimates, deduction and actual paycheck rules, recurrence, loan amortization, validation, net worth, cash flow, schema migration, and reopening SQLite. Test data includes a planned loan and projected account value that must be excluded from current totals.

On Windows, run the isolated native rehearsal after building the frontend. It seeds synthetic records for Phases 3–5. Close the synthetic verification window to finish the run. To prepare a fixture for a separately identified installer, set `MYFINANCE_SYNTHETIC_EXPORT` to a new SQLite filename and run `export_synthetic_workspace` with `--ignored`. Launch the verification app with its own application data directory and WebView profile.

```powershell
. .\scripts\use-toolchain.ps1
npm.cmd run build
cargo test --locked --offline --release --features tauri/custom-protocol --manifest-path .\src-tauri\Cargo.toml
cargo test --locked --offline --release --features tauri/custom-protocol --manifest-path .\src-tauri\Cargo.toml native_synthetic_rehearsal -- --ignored --nocapture
```

Federal tables were checked against the IRS publications for [2025 brackets](https://www.irs.gov/irb/2024-45_IRB), [2025 standard deductions and 2026 brackets and deductions](https://www.irs.gov/irb/2025-45_IRB), and [2027 brackets and deductions](https://www.irs.gov/irb/2026-48_irb). Payroll taxes use the [SSA employee rates and 2025–2026 wage bases](https://www.ssa.gov/cola/factsheets/2026.html), [2027 wage base](https://www.ssa.gov/news/en/cola/factsheets/2027.html), and [IRS Additional Medicare thresholds](https://www.irs.gov/taxtopics/tc560).

## Phase 2

The optimized Rust tests exercise the schema 3 migration, snapshot input validation and chronology, and persistence of a reordered, resized, hidden layout across reopen. Frontend checks cover time-range boundaries, exact cent formatting and parsing, and widget moves.

For the native smoke check, open Overview on the updated installation, verify that widgets show empty states without financial records, exercise Customize and reopen the app to confirm the layout persists. Use the synthetic chart preview under **Settings → Diagnostics** to check history range filtering, keyboard inspection, and the balance ring without adding sample data to the workspace.

## Phase 1

Run the optimized test suite with `cargo test --locked --offline --release --features tauri/custom-protocol --manifest-path .\src-tauri\Cargo.toml` after building the frontend. Phase 1 tests exercise schema migration, a persisted Luna default and model changes, and encrypted round trips with synthetic accounts and integer-cent valuations. They also check wrong passphrases, tampering, unsupported database versions, unexpected schema objects, and failed recovery-copy writes.

The Windows packaging check covers the per-user setup executable, native launch, Start menu and desktop targets, uninstall registration, and workspace preservation during upgrade. The installed app backup rehearsal was stopped at the user’s request. Synthetic archive recovery is covered by the automated SQLite tests.

Navigation verification checks the exact sidebar order, all 12 tab destinations, access to Net Worth Analysis from Overview, and Notifications from the toolbar bell.

## Phase 0

Build the frontend, then run the Rust tests against the embedded Windows frontend.

```powershell
. .\scripts\use-toolchain.ps1
npm.cmd run build
cargo test --locked --offline --features tauri/custom-protocol --manifest-path .\src-tauri\Cargo.toml
```

The automated tests cover the fixture read, salary preview, approval, undo, duplicate or stale approvals, rollback after a failed audit write, DPAPI protection, callback state and replay validation, stream completion, tool validation, and quote and citation parsing.

The native smoke check opens the standalone executable and exercises the fixture controls in WebView2. The expected sequence is $96,000 and zero audit entries, a preview with $3,150 illustrative take-home, $105,000 with one audit entry after approval, then $96,000 with two audit entries after undo.

The credentialed checks require authorization of the user’s ChatGPT plan and a Massive Stocks Basic API key. A successful DNS, TLS, or unauthenticated HTTP check can establish connectivity. Count a live feature as verified only after it completes with the required credentials and returns the expected result.
