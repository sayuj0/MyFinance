# MyFinance Phase 0

A standalone Windows desktop proof of concept for MyFinance. It uses a disposable synthetic fixture to verify the local calculation and approval workflow, Sign in with ChatGPT, and the Massive VOO endpoint.

## Build and launch

From the repository root, load the workspace-local Node 24 and MSVC Rust toolchain, build the embedded frontend, and compile the executable.

```powershell
. .\scripts\use-toolchain.ps1
npm.cmd ci
npm.cmd run build
cargo build --locked --offline --release --features tauri/custom-protocol --manifest-path .\src-tauri\Cargo.toml
```

For a clean checkout, run `cargo fetch --locked --manifest-path .\src-tauri\Cargo.toml` once with network access before using the offline build command. The build output is `src-tauri/target/release/myfinance-phase0.exe`. Launch the executable directly. Windows WebView2 provides the rendering runtime. The prototype is a portable executable.

## Live checks

1. Select **Continue with ChatGPT** and approve plan usage in your default browser. Use **Manage usage** to check that the app cannot use credits after the plan limit.
2. From the model list, run **Test inference**, **Test read-only tool**, **Test salary proposal**, and **Test web research**. The read-only test sends the synthetic net worth. Review the salary proposal, approve it in the fixture panel, then undo it.
3. To verify persistence, close and reopen the app. Discover models using the saved connection, select **Test renewal**, and sign out after testing. The app reports whether remote revocation was confirmed.
4. Enter your own Massive Stocks Basic API key in the app and select **Fetch VOO close**. The key is used for the current request. A successful response reports the close, session date, and retrieval time.

The fixture database and redacted check results are stored under `%LOCALAPPDATA%\com.myfinance.phasezero`. Credentials use a separate Windows-protected record. Use only synthetic data with this prototype.

See [TESTING.md](TESTING.md) for expected results and [PROGRESS.md](PROGRESS.md) for observed results.
