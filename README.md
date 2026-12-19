# MyFinance

MyFinance is a local-first Windows desktop app for personal financial planning. It brings paychecks, expenses, assets, loans, savings goals, and investments into one customizable dashboard. The desktop shell uses **Tauri**, the interface uses **React and TypeScript**, and **Rust and SQLite** handle financial calculations and local persistence.

![MyFinance Overview showing a net worth chart, asset and liability breakdown, and summary cards using synthetic data](docs/myfinance-overview.png)

*Overview with synthetic financial data.*

## Highlights

- **Overview and planning.** Inspect net worth history, arrange dashboard widgets, and compare what-if scenarios for debt payoff, major purchases, and savings.
- **Market data.** Follow U.S. stocks and ETFs with intraday trades from Alpaca’s free IEX feed, alongside end-of-day prices and benchmark history from Massive. Each feed uses your own credentials.
- **AI-assisted setup.** Choose your assistant model and work through guided setup. Sharing saved financial data and applying changes each require a separate local approval. Public web research depends on the connected ChatGPT account’s search support. [Verification notes](TESTING.md)
- **Local storage.** Financial records live in SQLite. Windows protects saved provider credentials, and exportable backups are passphrase-encrypted. [Architecture](ARCHITECTURE.md) · [Security](SECURITY.md)

## Screenshots

Each view uses synthetic financial data. Select a screenshot to see it full size.

<table>
  <tr>
    <th width="50%" scope="col">Finances</th>
    <th width="50%" scope="col">Investments</th>
  </tr>
  <tr>
    <td><a href="docs/myfinance-finance-income.png"><img src="docs/myfinance-finance-income.png" width="640" alt="Finances showing income profiles, paycheck estimates, and payroll breakdown"></a></td>
    <td><a href="docs/myfinance-investments-portfolio.png"><img src="docs/myfinance-investments-portfolio.png" width="640" alt="Investments showing portfolio value, gains, and allocation by security"></a></td>
  </tr>
  <tr>
    <th scope="col">Loans &amp; Debt</th>
    <th scope="col">Savings &amp; Goals</th>
  </tr>
  <tr>
    <td><a href="docs/myfinance-loans-debt.png"><img src="docs/myfinance-loans-debt.png" width="640" alt="Loans and Debt showing balances, required payments, and payoff options"></a></td>
    <td><a href="docs/myfinance-savings-goals.png"><img src="docs/myfinance-savings-goals.png" width="640" alt="Savings and Goals showing target funding and monthly cash flow coverage"></a></td>
  </tr>
  <tr>
    <th scope="col">Vacations</th>
    <th scope="col">Planning</th>
  </tr>
  <tr>
    <td><a href="docs/myfinance-vacations.png"><img src="docs/myfinance-vacations.png" width="640" alt="Vacations showing a trip budget, savings progress, and cost estimates"></a></td>
    <td><a href="docs/myfinance-planning-calendar.png"><img src="docs/myfinance-planning-calendar.png" width="640" alt="Planning showing the Financial Calendar with paydays, bills, and milestones"></a></td>
  </tr>
</table>

## Install and launch

Build the Windows installer using the commands below. The x64 setup executable is written to `src-tauri/target/release/bundle/nsis`. Setup installs for the current Windows user and provides Start menu and desktop shortcuts. The installer includes the Evergreen WebView2 offline package.

## Workspace and settings

- Use the sidebar or **Ctrl+K** to navigate. Finances, Investments, and Planning each have internal tabs. The **Net Worth** widget opens its detail view. The toolbar bell opens Notifications.
- Under **Finances**, set up an income profile, recurring expenses, and USD assets. Enter required loan payments under **Loans & Debt** to include them once in cash flow. Mark hypothetical loans as planned and use **Payoff schedule** to compare extra principal payments.
- Under **Net Worth**, use **Save today's snapshot** to add current records to the historical chart. You can also enter historical totals manually. **Customize** lets you move, resize, hide, or restore dashboard widgets and save the layout.
- Under **Investments → Holdings**, use the USD brokerage or retirement accounts you set up in Assets & Accounts. Record actual cash deposits and trades with exact shares and execution prices. Choose the ledger as an account's valuation source if its cash and holdings are complete.
- Save your Massive Stocks API key once under **Settings → Market data**. MyFinance checks for end-of-day prices on launch and while open for watched symbols, holdings, alerts, and the benchmark. **Investments → Portfolio** also supports manual prices and on-demand fetching. **Performance** compares returns against a price benchmark. **Retirement** uses recorded balances and explicit assumptions for hypothetical forecasts.
- Use **Investments → Portfolio → Market Watch** to add or remove tickers. The watchlist is saved in the workspace. Connect a free Alpaca Paper Only account under **Settings → Market data** once to see each ticker’s latest IEX trade and its timestamp. MyFinance checks for new trades about every 20 seconds while Market Watch is open and visible. Portfolio valuations and performance charts use the daily price series. [Alpaca Paper Trading](https://docs.alpaca.markets/us/docs/paper-trading) · [Alpaca latest trades](https://docs.alpaca.markets/us/reference/stocklatesttrades-1)
- **Savings & Goals** and **Vacations** let you set targets, track amounts saved, compare travel budgets, and see the effect of the funding plans on monthly cash flow. **Finances → Paycheck Allocation** plans how to use each regular paycheck after baseline reserves.
- **Planning** compares what-if scenarios, finances major purchases, estimates tax balances, and displays the Financial Calendar. The toolbar bell opens the reminder inbox. Optional Windows notifications are available from the Calendar while the app is open.
- The compact sidebar preference, financial privacy switch, and model preference persist across launches.
- Under **Settings → AI & models**, choose a preferred assistant model or refresh the list from your connected ChatGPT account.
- Open **AI Assistant** near the bottom of the sidebar to type a message or choose **Set up MyFinance**. Each request to share saved financial data or apply proposed changes has a local review.
- **Settings → Backup & restore** creates or opens a passphrase-protected `.mfbackup` archive. Restore validates the archive and saves an encrypted recovery copy before replacing current workspace data. Keep your passphrase with your recovery records.
- **Settings → Diagnostics** contains the Phase 0 ChatGPT, synthetic fixture, and VOO checks. Diagnostic records and credentials stay outside workspace archives.

The workspace database and recovery copies use `%LOCALAPPDATA%\com.myfinance.desktop`. The Phase 0 prototype has its own directory and ChatGPT registration. Connect ChatGPT again if you want to run the diagnostics in this installation.

## Build and test

On Windows, install Node.js 24, stable Rust with the MSVC target, Visual Studio C++ Build Tools with the Windows SDK, and WebView2. Run the following commands from the repository root. If you already have this project's workspace-local toolchain, load it first with `. .\scripts\use-toolchain.ps1`.

```powershell
npm.cmd ci
npm.cmd run build
cargo fetch --locked --manifest-path .\src-tauri\Cargo.toml
cargo test --locked --offline --release --features tauri/custom-protocol --manifest-path .\src-tauri\Cargo.toml
npm.cmd run tauri -- build --ci --bundles nsis
```

See [TESTING.md](TESTING.md) for test coverage and [PROGRESS.md](PROGRESS.md) for observed results.
