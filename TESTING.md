# Phase 0 testing

Build the frontend, then run the Rust tests against the embedded Windows frontend.

```powershell
. .\scripts\use-toolchain.ps1
npm.cmd run build
cargo test --locked --offline --features tauri/custom-protocol --manifest-path .\src-tauri\Cargo.toml
```

The automated tests cover the fixture read, salary preview, approval, undo, duplicate or stale approvals, rollback after a failed audit write, DPAPI protection, callback state and replay validation, stream completion, tool validation, and quote and citation parsing.

The native smoke check opens the standalone executable and exercises the fixture controls in WebView2. The expected sequence is $96,000 and zero audit entries, a preview with $3,150 illustrative take-home, $105,000 with one audit entry after approval, then $96,000 with two audit entries after undo.

The credentialed checks require authorization of the user’s ChatGPT plan and a Massive Stocks Basic API key. A successful DNS, TLS, or unauthenticated HTTP check can establish connectivity. Count a live feature as verified only after it completes with the required credentials and returns the expected result.
