# Architecture

Tauri embeds the React and TypeScript frontend in the Windows WebView2 window. Typed IPC commands call a Rust application layer. The fixture module owns checked integer-cent calculations and SQLite approval transactions. The authentication module owns the temporary loopback listener, OpenID Connect validation, protected session storage, and serialized token renewal.

The OpenAI service uses the public Models and Responses endpoints with the granted ChatGPT OAuth token. The responses adapter processes SSE through completion, validates namespaced calls, and handles the fixed synthetic read and proposal operations. The Massive adapter fetches only the fixed VOO previous-session endpoint. The app is single-instance to prevent multiple processes from racing a token rotation.

The frontend reaches the workspace only through typed commands. A serialized SQLite connection manages the application ID, schema versions, preferences, accounts, and dated valuations. Phase 1 starts with no financial records. Diagnostics retain a separate synthetic SQLite file.

The native backup commands use Windows file dialogs and a background worker. SQLite’s Backup API takes a consistent in-memory image. Rust encrypts it before writing an archive to disk. A restore stages and checks the incoming image in memory, migrates recognized older schemas, saves an encrypted snapshot of the current workspace, and copies the validated image using SQLite’s destination transaction.

The NSIS installer uses a per-user installation path and bundles Evergreen WebView2 for offline setup. The installation and app-data directories are distinct.
