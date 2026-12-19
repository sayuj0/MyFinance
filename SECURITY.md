# Phase 0 security

- MyFinance uses the Windows app-data directory for its synthetic database and redacted test checks. Git contains source code, lockfiles, and synthetic test fixtures.
- OAuth authorization uses the default browser, PKCE, state, nonce, a temporary IPv4 loopback listener, and validation against OpenAI’s JWKS. DPAPI and atomic replacement protect the persisted token record. Auth tokens never cross Tauri IPC.
- Massive keys are entered in local password fields and cleared from the forms. The optional remembered key is protected by Windows DPAPI in a separate app-data file. Requests send the key in the authorization header to the fixed Massive host. Workspace archives and diagnostics exclude the saved key.
- Alpaca credentials use a separate Windows-protected file. MyFinance sends them only to Alpaca’s market-data host for read-only IEX trade lookups. Requests include the watched ticker symbols. Workspace archives and diagnostics exclude the credentials. Intraday values stay in memory for display.
- The assistant can read the fixed synthetic summary or return a typed proposal. Approval and undo are local controls, and their database updates share a transaction with their audit entries.
- The release frontend uses a content security policy. Tauri IPC capabilities are restricted to the application, with dedicated outbound functions for the cited Vanguard domain and ChatGPT usage settings.

## Phase 1 workspace

- The workspace lives under `%LOCALAPPDATA%\com.myfinance.desktop`. The Phase 0 app directory remains separate.
- A `.mfbackup` archive uses Argon2id with 64 MiB of memory, three passes, and four lanes, and XChaCha20-Poly1305 with independent random salt and nonce per archive. The format header is authenticated. Archives contain neither OAuth credentials nor diagnostic records.
- Restore verifies the archive, SQLite application ID, supported version, schema, integrity, and foreign keys. It first writes a recovery archive in the workspace’s `recovery` folder. The passphrase supplied for restore also protects that recovery copy.
- The live Phase 1 database uses standard SQLite. SQLCipher remains the candidate for application-level encryption at rest. Validating its Windows crypto build, key handling, and recovery is separate from testing portable archive encryption.

## Desktop assistant

The production assistant uses category permissions and a local review of the requested records before sharing saved data. A proposed write requires its own review and local approval. Rust validates the pending proposal and checks for stale data before applying changes. The release tests cover disclosure scope, rejected proposals, transactional writes, and undo.

The production research action accepts a separate public question. Citation links are checked for HTTPS, domain format, credentials, and port before opening in the system browser. Account authorization records use Windows DPAPI. The live workspace database uses standard SQLite and does not have application-level encryption at rest.
