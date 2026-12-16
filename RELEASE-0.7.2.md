# MyFinance 0.7.2 for Windows

The desktop refresh introduces a charcoal and pine color palette, engraved linework on Net Worth and the assistant, larger financial figures, and clearer keyboard and navigation states. The balance ring displays the selected category's percentage. Select the date on Overview to open the Financial Calendar.

Both history charts reuse their plotted geometry as you inspect dates. In a local comparison with 3,650 synthetic daily snapshots and 240 pointer samples per build, median Net Worth readout latency fell from 4.3 ms to 2.5 ms. The 95th percentile fell from 5.1 ms to 3.0 ms. These figures measure pointer event to DOM update in the production frontend running in headless Edge.

## Install

Close MyFinance and run `MyFinance_0.7.2_x64-setup.exe`. The installer is an unsigned, per-user x64 Windows package and includes the offline WebView2 installer. Its SHA-256 is `69CB452977E62E3DDADC18FA48D3E5D5F47BCE15D30716ECAFDC5105C5018AD1`.

## Verification

The production frontend, optimized Rust suite (49 passed), and Clippy passed. A clean Windows verification install opened with 13 Overview widgets, an empty balance, and Luna selected. The desktop rehearsal used a separate app identity and synthetic records. Upgrading from 0.6.0 preserved all 34 original rows across 21 tables. An encrypted export and restore through the installed UI removed a test snapshot added after export. SQLite integrity and foreign-key checks passed.

Live public web research remains unverified on the tested ChatGPT connection. The workspace uses standard SQLite. Portable backup archives are encrypted.
