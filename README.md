# MyFinance

MyFinance is a local Windows desktop application for personal financial planning. Phase 2 adds the Overview dashboard, interactive Net Worth charts, and SQLite-persisted widget layouts to the desktop foundation.

## Install and launch

Run the x64 setup executable under `src-tauri/target/release/bundle/nsis`. Setup installs for the current Windows user and provides Start menu and desktop shortcuts. The installer carries the Evergreen WebView2 offline package. MyFinance launches directly from its own executable.

## Workspace and settings

- Use the sidebar or **Ctrl+K** to navigate. Finances, Investments, and Planning each have internal tabs. The **Net Worth** widget opens its detail view. The toolbar bell opens Notifications.
- Use **Record snapshot** to enter your dated USD asset and liability totals. The history chart supports time filters and keyboard exploration. **Customize** lets you move, resize, hide, or restore dashboard widgets and save the layout.
- The compact sidebar preference, financial privacy switch, and model preference persist across launches.
- **Settings → AI & models** starts with **GPT-6 Luna**. Choose another preferred model or refresh the list from your connected ChatGPT account.
- **Settings → Backup & restore** creates or opens a passphrase-protected `.mfbackup` archive. Restore validates the archive and saves an encrypted recovery copy before replacing current workspace data. Keep your passphrase with your recovery records.
- **Settings → Diagnostics** contains the Phase 0 ChatGPT, synthetic fixture, and VOO checks. Diagnostic records and credentials stay outside workspace archives.

The workspace database and recovery copies use `%LOCALAPPDATA%\com.myfinance.desktop`. The Phase 0 prototype has its own directory and ChatGPT registration. Connect ChatGPT again if you want to run the diagnostics in this installation.

## Build and test

```powershell
. .\scripts\use-toolchain.ps1
npm.cmd ci
npm.cmd run build
cargo fetch --locked --manifest-path .\src-tauri\Cargo.toml
cargo test --locked --offline --release --features tauri/custom-protocol --manifest-path .\src-tauri\Cargo.toml
npm.cmd run tauri -- build --ci --bundles nsis
```

See [TESTING.md](TESTING.md) for test coverage and [PROGRESS.md](PROGRESS.md) for observed results.
