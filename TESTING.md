# Testing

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
