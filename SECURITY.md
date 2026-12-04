# Phase 0 security

- MyFinance uses the Windows app-data directory for its synthetic database and redacted test checks. Git contains source code, lockfiles, and synthetic test fixtures.
- OAuth authorization uses the default browser, PKCE, state, nonce, a temporary IPv4 loopback listener, and validation against OpenAI’s JWKS. DPAPI and atomic replacement protect the persisted token record. Auth tokens never cross Tauri IPC.
- The Massive key is entered into a local password field, passed to Rust for a single request, and cleared from the form. The key is not persisted or included in diagnostics. The request sends the key in the authorization header to the fixed Massive host.
- The assistant can read the fixed synthetic summary or return a typed proposal. Approval and undo are local controls, and their database updates share a transaction with their audit entries.
- The release frontend uses a content security policy. Tauri IPC capabilities are restricted to the application, with dedicated outbound functions for the cited Vanguard domain and ChatGPT usage settings.
- Production database encryption, backup and restore, and installer signing are future-phase work. Keep actual financial data out of this prototype.
