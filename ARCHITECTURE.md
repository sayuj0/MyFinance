# Architecture

Tauri embeds the React and TypeScript frontend in the Windows WebView2 window. Typed IPC commands call a Rust application layer. The fixture module owns checked integer-cent calculations and SQLite approval transactions. The authentication module owns the temporary loopback listener, OpenID Connect validation, protected session storage, and serialized token renewal.

The OpenAI service uses the public Models and Responses endpoints with the granted ChatGPT OAuth token. The responses adapter processes SSE through completion, validates namespaced calls, and handles the fixed synthetic read and proposal operations. The Massive adapter fetches only the fixed VOO previous-session endpoint. The app is single-instance to prevent multiple processes from racing a token rotation.

The desktop frontend displays authenticated service status and results. It has no database client, general HTTP bridge, shell access, or AI approval command exposed to the model. The release proof uses a local SQLite database containing synthetic records. SQLCipher and user backup and restore belong to the production storage phase.
