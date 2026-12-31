# Folio Pulse — Changelog

## 2026-12-25 — MVP Desktop Application (EUR / European ETFs & Crypto)

### Summary of Changes
- **Sanitized API reference doc**: Removed personal ISINs and personal holdings references from `dev/api_summary_for_investment_tracking.md`.
- **Domain & Valuation Engine (`src/domain/`)**: Implemented EUR formatting, ISIN format validation, `Asset` / `AssetType` (`ETF`, `ETC`, `Crypto`), `Transaction` (`Buy` / `Sell`, by EUR amount or unit quantity), `Quote` / `PricePoint`, and pure `PortfolioValuationEngine` (weighted-average cost basis, unrealized P&L, daily change, allocations by asset/type/category, and daily historical portfolio value vs. cost basis curve).
- **Ports (`src/ports/`)**: Defined segregated traits for repositories (`AssetRepository`, `TransactionRepository`, `PriceCacheRepository`, `SettingsRepository`) and market providers (`IsinResolver`, `CryptoSearchProvider`, `MarketDataProvider`).
- **SQLite Persistence (`src/infra/sqlite/`)**: Implemented local SQLite storage (`~/.local/share/folio-pulse/folio_pulse.db`) with bundled SQLite, WAL mode, foreign keys, timestamped quote/history cache, and local settings (with `EULERPOOL_API_KEY` / `COINGECKO_API_KEY` env var fallback).
- **Market Data Providers (`src/infra/providers/`)**:
  - **Eulerpool**: European ETF/ETC daily EUR prices (`/api/1/funds/etf-prices-eu` with `/api/1/etf/quotes/{id}` fallback) and ETF profiles (`/api/1/etf/profile/{isin}`).
  - **CoinGecko**: Crypto live EUR prices (`/simple/price`), historical ranges (`/market_chart/range`), exact date snapshots (`/history`), and search (`/search`).
  - **OpenFIGI**: Free keyless ISIN → ticker & European exchange mapping (`POST /v3/mapping`, preferring Xetra/Euronext EUR listings).
  - **Composite Router**: Routes ETF/ETC assets to Eulerpool and Crypto assets to CoinGecko.
- **Application Service & Background Worker (`src/services/`)**: Non-blocking worker thread for API lookups, cache-TTL-aware refreshes (default 180 min), and historical price lookup on purchase dates.
- **Desktop UI (`src/ui/`)**: Dark-theme `eframe`/`egui` app with KPI cards, interactive Portfolio Value vs. Cost Basis plot (`1M`, `3M`, `6M`, `YTD`, `1Y`, `ALL`), interactive custom-painted Allocation donut (`Asset`, `Type`, `Category`), sortable Holdings table, Transaction Ledger, Add Purchase/Sale modal (ISIN lookup, CoinGecko search, date → historical EUR price fetch, EUR amount or quantity input), and Settings modal.

### Verification
- `cargo test --offline`: **14 passed**, 0 failed
- `cargo clippy --offline --all-targets -- -D warnings`: **0 warnings, 0 errors**
- `cargo build --offline`: **Success**

## 2026-12-25 — UI/UX Polish: Dashboard Charts & Repeat Purchases

### Summary of Changes
- **Fixed Performance Chart & Allocation Donut layout** (`src/ui/views/dashboard.rs`, `src/ui/components/performance_chart.rs`, `src/ui/components/donut_chart.rs`): Replaced `allocate_ui` (which inherited horizontal layout inside `horizontal_top`) with explicit `Layout::top_down` columns, explicit `Plot::width(...)` / `Plot::height(...)`, responsive vertical stacking on narrow windows, and a scrollable legend inside the Allocation card.
- **Streamlined repeat purchases for existing assets** (`src/ui/components/holdings_table.rs`, `src/ui/views/purchase_modal.rs`, `src/ui/app.rs`):
  - Added a quick **`+ Buy`** button directly on every row in the Holdings table (opens the modal pre-selected to that asset).
  - Collapsed ETF/Crypto metadata into a compact banner when an existing asset is selected (with an optional **"Edit details"** button and **`+ New Asset`** switcher).
  - Added **"Save & Add Another"** (keeps the modal open with the same asset selected, clears amount/price/notes, tracks session count) plus **`-1m` / `+1m`** date stepping buttons for rapid monthly DCA entry.

### Verification
- `cargo test --offline`: **14 passed**, 0 failed
- `cargo clippy --offline --all-targets -- -D warnings`: **0 warnings, 0 errors**
- `cargo build --offline`: **Success**

## 2026-12-25 — CSV Import, Preview, Drag-and-Drop & Export

### Summary of Changes
- **CSV Domain Engine (`src/domain/csv_import.rs`)**: Auto-detects `,` vs `;` delimiters and UTF-8 BOM, auto-maps English & Spanish headers (`date`/`fecha`, `asset`/`isin`, `quantity`/`cantidad`/`participaciones`, `unit_price_eur`/`precio`, `fee_eur`/`comision`, `notes`/`concepto`), parses European & ISO dates (`YYYY-MM-DD`, `DD/MM/YYYY`, `DD-MM-YYYY`, `DD.MM.YYYY`) and decimals (`1.234,56`, `104,25`, `1234.56`), detects duplicates against existing SQLite transactions, flags row errors cleanly, and supports canonical CSV export + starter template.
- **Batch Asset Resolution & Import (`src/services/portfolio_service.rs`, `src/services/worker.rs`)**: Automatically resolves unknown ISINs (via OpenFIGI/Eulerpool) and crypto symbols (via CoinGecko) in the background with offline placeholder fallback, imports selected rows in batch, seeds purchase-date prices, and triggers an automatic post-import market price refresh.
- **Desktop UI (`src/ui/file_dialog.rs`, `src/ui/views/csv_import_modal.rs`, `src/ui/app.rs`, `src/ui/views/transactions.rs`, `src/ui/views/dashboard.rs`)**:
  - Native OS file picker (`rfd` via XDG Desktop Portal) for **Import CSV**, **Export CSV**, and **CSV Template**.
  - Window-wide **drag-and-drop `.csv`** with translucent drop overlay.
  - Interactive **CSV Import Preview Modal** with collapsible column-mapping dropdowns, status badges (`Ready` / `Duplicate` / `Error`), per-row selection checkboxes (duplicates unchecked by default), and batch import confirmation.

### Verification
- `cargo test --offline`: **19 passed**, 0 failed
- `cargo clippy --offline --all-targets -- -D warnings`: **0 warnings, 0 errors**
- `cargo build --offline`: **Success**

## 2026-12-25 — Fix Linux File Dialog Crash (`rfd` + `xdg-portal` + `tokio`)

### Summary of Changes
- **Root cause**: `rfd`'s synchronous `FileDialog::pick_file()` / `save_file()` uses `pollster::block_on` over `ashpd`/`zbus`, which panicked with no Tokio reactor when compiled with `features = ["xdg-portal", "tokio"]`.
- **Fix** (`Cargo.toml`, `src/ui/file_dialog.rs`, `src/ui/app.rs`): Switched to `rfd::AsyncFileDialog` executed inside a dedicated current-thread Tokio runtime (`tokio::runtime::Builder::new_current_thread().enable_all()`) on a background thread so file dialogs never panic and never freeze the `egui` UI thread.

### Verification
- `cargo test --offline`: **20 passed**, 0 failed
- `cargo clippy --offline --all-targets -- -D warnings`: **0 warnings, 0 errors**
- `cargo build --offline`: **Success**

## 2026-12-25 — Per-Asset DCA Schedules, Business-Day Rolling & Chart Buy Markers

### Summary of Changes
- **DCA Domain & Business-Day Calendar (`src/domain/dca.rs`)**: Implemented `DcaPlan` (`Monthly` 1–28 / end-of-month, `Biweekly`, `Weekly`, optional default EUR amount, enabled toggle, `roll_to_next_business_day`), European exchange / TARGET2 holiday calendar (New Year's Day, Good Friday, Easter Monday via Gregorian Easter calculation, Labour Day May 1, Christmas Eve/Day/Boxing Day, New Year's Eve) + weekend next-labour-day rolling, cycle-aware Due/Overdue/Upcoming evaluation, and buy-marker aggregation (`build_buy_markers`).
- **SQLite Persistence (`src/infra/sqlite/db.rs`, `src/infra/sqlite/dca_repo.rs`, `src/ports/repository.rs`)**: Added `DcaPlanRepository` port and additive `dca_plans` SQLite table (`ON DELETE CASCADE` on `assets`).
- **Services & Worker (`src/services/portfolio_service.rs`, `src/services/worker.rs`)**: Added `save_dca_plan`, `delete_dca_plan`, and 1-click `log_dca_occurrence` (fetches EUR price on the effective DCA date and records the buy automatically).
- **Desktop UI (`src/ui/views/dca_modal.rs`, `src/ui/components/dca_banner.rs`, `src/ui/components/holdings_table.rs`, `src/ui/components/performance_chart.rs`, `src/ui/views/dashboard.rs`, `src/ui/app.rs`)**:
  - Added per-holding **`DCA`** schedule pill / **`Set DCA`** button opening the DCA configuration modal (with live next-date & rolled-date preview).
  - Added Dashboard **DCA Schedule** banner displaying Due/Overdue & Upcoming buys with 1-click **`Log €X`** (or pre-filled modal when amount is unset) and **`Edit`** controls.
  - Added toggleable **DCA / Buy Markers** on the Portfolio Performance chart with per-date purchase tooltips.

### Verification
- `cargo test --offline`: **27 passed**, 0 failed
- `cargo clippy --offline --all-targets -- -D warnings`: **0 warnings, 0 errors**
- `cargo build --offline`: **Success**

## 2026-12-25 — SOLID / SRP Modular Refactoring & `AGENTS.md`

### Summary of Changes
- **Decomposed all 7 oversized (`500–893 LOC`) files into focused submodules** (preserving public re-exports and keeping every `.rs` file in `src/` strictly **≤ 332 LOC**):
  - `src/domain/dca.rs` (642 LOC) → `src/domain/dca/{mod,calendar,plan,schedule,markers,tests}.rs`
  - `src/domain/csv_import.rs` (601 LOC) → `src/domain/csv_import/{mod,parser,evaluator,exporter,tests}.rs`
  - `src/domain/portfolio.rs` (511 LOC) → `src/domain/portfolio/{mod,types,valuation,history,tests}.rs`
  - `src/services/portfolio_service.rs` (714 LOC) → `src/services/portfolio_service/{mod,market_refresh,csv_ops,dca_ops,tests}.rs`
  - `src/ui/views/purchase_modal.rs` (893 LOC) → `src/ui/views/purchase_modal/{mod,state,validation,asset_picker,tx_form}.rs`
  - `src/ui/views/csv_import_modal.rs` (546 LOC) → `src/ui/views/csv_import_modal/{mod,state,mapping_bar,preview_table}.rs`
  - `src/ui/app.rs` (646 LOC) → `src/ui/app/{mod,events,chrome}.rs`
- **Added `AGENTS.md`**: Documented module layout, SOLID/SRP ≤ 350 LOC ceiling, layer boundaries, EUR/privacy rules, non-blocking dialog/network rules, additive SQLite migrations, and verification commands.

### Verification
- Max `.rs` file size across `src/`: **332 LOC** (down from 893 LOC)
- `cargo test --offline`: **27 passed**, 0 failed
- `cargo clippy --offline --all-targets -- -D warnings`: **0 warnings, 0 errors**
- `cargo build --offline`: **Success**

## 2026-12-25 — Horizontal Scroll Slider for Holdings & Transactions Tables

### Summary of Changes
- **Solid scrollbars** (`src/ui/theme.rs`): Enabled `ScrollStyle::solid()` so scrollbars remain clearly visible and easy to drag.
- **Horizontal table scrolling** (`src/ui/components/holdings_table.rs`, `src/ui/views/transactions.rs`): Wrapped both `TableBuilder` widgets in `ScrollArea::horizontal()` with `.vscroll(false)` and minimum comfortable table widths (`1220px` for Holdings, `960px` for Transactions) so all columns (`DCA`, `+ Buy`, `Delete`, etc.) stay cleanly readable and reachable via a left/right slider on narrower windows.

### Verification
- `cargo test --offline`: **27 passed**, 0 failed
- `cargo clippy --offline --all-targets -- -D warnings`: **0 warnings, 0 errors**
- `cargo build --offline`: **Success**
- **Fixed DCA Schedule & KPI card row alignment** (`src/ui/components/dca_banner.rs`, `src/ui/components/kpi_cards.rs`): Replaced `horizontal_wrapped` (which stair-steps multi-line `Frame`s in `egui`) with explicit chunked `horizontal_top` + `Layout::top_down` grids so all cards align cleanly on level rows.

## 2026-12-26 — Milestone 1: Cargo Workspace & Shared Core Extraction

### Summary of Changes
- **Workspace conversion (`Cargo.toml`)**: Converted `folio-pulse` into a Cargo workspace (`resolver = "2"`) with `[workspace.dependencies]` and two crates:
  - `crates/folio-pulse-core` — Pure, cross-platform Rust library containing `domain/`, `ports/`, `infra/` (bundled SQLite + Eulerpool/CoinGecko/OpenFIGI providers), `services/portfolio_service/`, and a shared `bootstrap.rs` composition helper (`open_sqlite_portfolio_service` / `build_sqlite_portfolio_service`), with **zero** `egui`, `eframe`, `rfd`, or `dirs` dependencies.
  - `crates/folio-pulse-desktop` — Linux desktop binary (`[[bin]] name = "folio-pulse"`) containing `ui/`, `worker.rs` (holds `egui::Context`), and `main.rs` (preserves `~/.local/share/folio-pulse/folio_pulse.db` via `default_db_path()`).
- **Cleaned unused desktop worker items**: Removed dead `WorkerCommand::UpdateAsset` variant and unused `asset_id` field on `WorkerEvent::HistoricalPriceFound` surfaced by binary-crate dead-code analysis.
- **Separated all inline unit tests**: Extracted all inline `#[cfg(test)] mod tests { ... }` blocks out of production files (`bootstrap.rs`, `money.rs`, `settings_repo.rs`, `dca_repo.rs`, `openfigi.rs`, `eulerpool.rs`, `coingecko.rs`, `file_dialog.rs`) into dedicated test files (`crates/folio-pulse-core/tests/{bootstrap,money,sqlite_repos,providers}_tests.rs` and `crates/folio-pulse-desktop/src/ui/tests.rs`), and codified the **Separated Tests** rule in `AGENTS.md`.
- **Updated docs**: Refreshed `AGENTS.md` and `README.md` for the workspace layout and `--workspace` verification commands.

### Verification
- `cargo test --workspace --offline`: **28 passed** (`folio-pulse-core`: 27, `folio-pulse-desktop`: 1), 0 failed
- `cargo clippy --workspace --all-targets --offline -- -D warnings`: **0 warnings, 0 errors**
- `cargo build --workspace --offline`: **Success** (`target/debug/folio-pulse`)
- Core boundary check: **0** `egui`/`eframe`/`rfd`/`dirs` occurrences in `crates/folio-pulse-core/src`
- Max non-test `.rs` file size: **332 LOC** (≤ 350 LOC ceiling)

## 2026-12-26 — Milestone 2: Sync-Ready SQLite Schema & LAN-Only mTLS 1.3 Sync Engine

### Summary of Changes
- **Non-destructive additive SQLite sync schema (`infra/sqlite/migrations.rs`, `db.rs`, `asset_repo.rs`, `transaction_repo.rs`, `dca_repo.rs`)**:
  - Added guarded `ALTER TABLE` columns (`updated_hlc`, `deleted_hlc`, `origin_device_id` on `assets`/`transactions`/`dca_plans`; unique UUIDv7 `sync_id` on `transactions`) plus `sync_identity` and `sync_peers` tables with transactional legacy-row backfill (zero data loss on existing `~/.local/share/folio-pulse/folio_pulse.db`).
  - Updated SQLite repositories to stamp monotonic HLCs, filter `WHERE deleted_hlc IS NULL`, and emit soft-delete tombstones (including cascading tombstones when deleting an asset).
- **Strictly LAN-only mTLS 1.3 bidirectional sync engine (`crates/folio-pulse-core/src/sync/`)**:
  - `hlc.rs`: Fixed-width lexicographically sortable Hybrid Logical Clock (`MAX_CLOCK_DRIFT_MS = 300_000`) and RFC 9562 UUIDv4/UUIDv7 generators (`ring::rand::SystemRandom`).
  - `lan_guard.rs`: `LanPolicy` & `LanEndpoint` (accepts `IpAddr` only — zero DNS lookups) enforcing private RFC 1918, IPv4 link-local, and IPv6 ULA/link-local subnets.
  - `cert.rs` & `tls.rs`: Persistent Ed25519 self-signed X.509 v3 device identity (`ring`) and TLS 1.3-only `rustls` mutual auth with exact SHA-256 certificate pinning (zero WebPKI CAs).
  - `protocol.rs`, `pairing.rs`, `merge.rs`: Length-prefixed JSON wire frames (4 MiB cap), ephemeral single-use 120s QR pairing session (`foliopulse://pair?v=1&...`, constant-time `subtle` token check, opt-in API key transfer), and deterministic LWW + purchase-preserving asset resurrection + freshest-`fetched_at` price cache merge.
  - `infra/sqlite/sync_repo/{mod,extract,apply,apply_prices}.rs` & `sync/transport/{mod,client,server,server_handlers}.rs`: Chunked FK-safe delta extraction, `BEGIN IMMEDIATE` transactional delta apply, and symmetrical two-phase mTLS 1.3 LAN server & client with peer revocation and cursor persistence.
- **Testability, coverage & mutation testing (`.cargo/mutants.toml`, `tests/`)**:
  - Added `with_base_url` / `with_url` test hooks on `EulerpoolClient`, `CoinGeckoClient`, and `OpenFigiClient` for deterministic offline mock HTTP testing.
  - Added separated test suites (`sync_hlc_lan_tests.rs`, `sync_merge_tests.rs`, `sync_transport_tests.rs`, `domain_service_coverage_tests.rs`, expanded `providers_tests.rs`).
  - Added `.cargo/mutants.toml` and added `/mutants.out`, `/mutants.out.old` to `.gitignore`.

### Verification
- `cargo test --workspace --offline`: **45 passed**, 0 failed (11 test suites)
- `cargo clippy --workspace --all-targets --offline -- -D warnings`: **0 warnings, 0 errors**
- `cargo build --workspace --offline`: **Success**
- `cargo llvm-cov -p folio-pulse-core --offline --summary-only --fail-under-lines 85`: **85.82% line coverage** (PASS)
- `cargo mutants -p folio-pulse-core --cargo-arg=--offline` (Milestone 2 sync modules: 509 mutants, 50 unviable): **405 / 459 viable mutants killed = 88.24% mutation score**
- Core boundary & separated-tests audit: **0** UI/desktop deps in `folio-pulse-core`; **0** inline `mod tests {` blocks; max non-test file **327 LOC** (≤ 350 LOC)

## 2026-12-27 — Milestone 3: Desktop LAN Sync & QR Pairing UI

### Summary of Changes
- **Minimal `folio-pulse-core` extensions**:
  - `bootstrap.rs`: Added `SqliteRuntime` / `open_sqlite_runtime` / `build_sqlite_runtime` sharing a single `SqliteDatabase` handle across `PortfolioService` and `SqliteSyncStore`.
  - `ports/repository.rs` & `infra/sqlite/settings_repo.rs`: Added local-only (never synced) LAN sync settings (`lan_sync_enabled`, `lan_sync_port`, `lan_sync_bind_ip`) with additive defaults and port-0 guard.
  - `infra/sqlite/sync_repo/mod.rs`: Added `delete_peer` for forgetting revoked peers.
  - `sync/transport/{mod,server,server_handlers}.rs`: Added `SyncServerEvent` (`PeerPaired`, `SyncCompleted(SyncReport)`, `ConnectionRejected`), `SyncEventCallback`, and `LanSyncServer::start_with_observer`.
- **Desktop LAN Sync & mDNS Runtime (`crates/folio-pulse-desktop/src/sync_runtime/`)**:
  - Added desktop-only crates (`mdns-sd`, `qrcode`, `if-addrs`) while keeping `folio-pulse-core` strictly free of desktop/UI/mDNS/QR dependencies.
  - `network.rs`: `StrictLanOnly` Linux interface discovery via `if-addrs` + `/proc/net/route` default-route detection (zero external packets), virtual/container bridge filtering (`docker*`, `br-*`, `virbr*`, `veth*`, etc.), bind IP override selection, and OS hostname seeding.
  - `mdns.rs`: `_foliopulse._tcp.local.` advertisement (`v=1`, `id=<12 hex>`, `name=<=32 chars`) and peer browsing filtered through `LanPolicy::StrictLanOnly`.
  - `{mod,coordinator,listener,client_ops}.rs`: Dedicated background sync coordinator (decoupled from market-data worker) managing mTLS listener (`47832` with ephemeral `0` fallback on `AddrInUse`), mDNS lifecycle, ephemeral `PairingSession`, outbound manual sync & URI pairing threads, and `egui::Context` repaint wakeups.
- **Desktop "LAN Sync & Devices" UI (`crates/folio-pulse-desktop/src/ui/views/sync_modal/` & `ui/app/`)**:
  - Top-bar compact **LAN Sync** status pill opening the **LAN Sync & Devices** modal (`Devices & Status` | `Pair Device`).
  - **Devices & Status** (`devices_tab.rs`, `peers_list.rs`): Live listener status + **Enable LAN Sync** toggle + **Retry / Refresh**, editable Device Name, SHA-256 fingerprint tooltip/copy, LAN Interface selector, Preferred Port, Active Paired Devices with mDNS online status, **Sync Now** (+ **IP…** manual LAN override), two-step **Revoke** confirmation, and collapsible **Revoked Devices** with **Forget**.
  - **Pair Device** (`pair_tab.rs`, `qr_render.rs`): Explicit **Generate Pairing QR** button, unchecked-by-default *"Include Eulerpool / CoinGecko API keys during pairing"* checkbox (rotates token if toggled while armed), sharp nearest-neighbor QR texture with 4-module white quiet zone, live 120s countdown, **Copy Pairing URI**, automatic disarm on tab switch/window close, and collapsible **Connect to another Desktop (Paste Pairing URI)** foldout.
  - **Live SQLite Refresh (`ui/app/sync_events.rs`)**: Incoming and manual LAN sync completions immediately reload `DashboardData` from SQLite and display a status banner with pulled/pushed counts (zero unexpected internet market API calls).
- **Separated Tests**: Expanded `folio-pulse-core/tests/` (`bootstrap_tests.rs`, `sqlite_repos_tests.rs`, `sync_transport_tests.rs`) and `folio-pulse-desktop/src/ui/tests.rs`.

### Verification
- `cargo test --workspace --offline`: **52 passed**, 0 failed (11 test suites)
- `cargo clippy --workspace --all-targets --offline -- -D warnings`: **0 warnings, 0 errors**
- `cargo build --workspace --offline`: **Success**
- `cargo llvm-cov -p folio-pulse-core --offline --summary-only --fail-under-lines 85`: **85.87% line coverage** (PASS)
- `cargo mutants -p folio-pulse-core --cargo-arg=--offline` on modified core files (`settings_repo.rs`, `bootstrap.rs`, `server_handlers.rs`): **100% of Milestone 3 core additions killed** (0 missed in `settings_repo.rs` & `bootstrap.rs`; 19/23 viable killed overall on those 3 files)
- Core boundary, separated-tests & LOC audit: **0** desktop/UI/mDNS/QR/if-addrs deps in `folio-pulse-core`; **0** inline `mod tests {` blocks; max non-test file **327 LOC** (≤ 350 LOC)

## 2026-12-27 — Bitcoin-Only Scope Refactor (Remove General Altcoin Support)

### Summary of Changes
- **Domain (`crates/folio-pulse-core/src/domain/asset.rs`, `money.rs`)**:
  - Renamed `AssetType::Crypto` → `AssetType::Bitcoin` with `#[serde(alias = "Crypto")]` and `AssetType::from_db_str` mapping `"BITCOIN" | "BTC" | "CRYPTO"` → `AssetType::Bitcoin` for 100% backwards compatibility with existing SQLite databases and sync peers.
  - Renamed `is_crypto()` → `is_bitcoin()`, added `BITCOIN_ASSET_ID` (`"BTC"`), `BITCOIN_COINGECKO_ID` (`"bitcoin"`), `is_bitcoin_symbol` (`BTC`/`XBT`/`BITCOIN`, case-insensitive), and `Asset::bitcoin()`, and removed `CryptoCandidate`.
- **Market Data Ports & Providers (`ports/market_data.rs`, `infra/providers/{coingecko,composite}.rs`)**:
  - Removed `CryptoSearchProvider`, `default_crypto_candidates`, `parse_search_results`, and altcoin symbol mapping.
  - Added `bitcoin_coin_id(asset)` enforcing that `CoinGeckoClient` strictly queries `bitcoin` in EUR for `AssetType::Bitcoin` and returns `ProviderError::NotFound` for non-Bitcoin assets.
- **CSV Import & Services (`domain/csv_import/evaluator.rs`, `services/portfolio_service/{mod,csv_ops}.rs`, `bootstrap.rs`)**:
  - Normalized Bitcoin CSV symbols (`BTC`/`XBT`/`Bitcoin`) to `"BTC"` and resolved them offline to `Asset::bitcoin()` without network calls.
  - Flagged unsupported non-ISIN, non-BTC symbols (such as altcoins `ETH`, `SOL`) as `CsvRowStatus::Error` in CSV evaluation and skipped them in `resolve_csv_assets` (while still accepting existing DB asset IDs).
  - Removed `crypto_search` dependency and `search_crypto()` from `PortfolioService` and `bootstrap.rs`.
- **Desktop UI & Worker (`crates/folio-pulse-desktop/`)**:
  - Removed `WorkerCommand::SearchCrypto`, `WorkerEvent::CryptoSearched`, and `PurchaseModalAction::SearchCrypto`.
  - Replaced the Cryptocurrency search tab in `purchase_modal` with a clean **Bitcoin (BTC)** tab (`BTC · CoinGecko (EUR)` with editable Display Name and Category, zero altcoin search or CoinGecko ID field).
  - Updated Holdings badge color for `AssetType::Bitcoin` to Bitcoin orange (`rgb(247, 147, 26)`), and updated copy across Dashboard, Settings, CSV Import modal, `README.md`, and `AGENTS.md`.
- **Non-destructive compatibility**: Preserved SQLite columns (`coingecko_id`, `coingecko_api_key`) and sync v1 wire structs (`SyncAsset.coingecko_id`, `OptionalApiKeys.coingecko_api_key`).

### Verification
- `cargo test --workspace --offline`: **57 passed**, 0 failed (11 test suites)
- `cargo clippy --workspace --all-targets --offline -- -D warnings`: **0 warnings, 0 errors**
- `cargo build --workspace --offline`: **Success**
- `cargo llvm-cov -p folio-pulse-core --offline --summary-only --fail-under-lines 85`: **86.78% line coverage** (PASS)
- `cargo mutants -p folio-pulse-core --cargo-arg=--offline` on modified core files (`asset.rs`, `evaluator.rs`, `coingecko.rs`, `composite.rs`, `csv_ops.rs`): **96 / 102 viable mutants killed = 94.12% mutation score** (0 missed in `asset.rs`, `composite.rs`, and `csv_ops.rs`)
- Audit: max non-test `.rs` file **327 LOC** (≤ 350 LOC ceiling); **0** desktop/UI deps in `folio-pulse-core`; **0** inline `mod tests {` blocks; **0** remaining altcoin/non-TLS crypto references outside legacy DB/serde compatibility aliases and tests

## 2026-12-28 — Milestone 4: UniFFI Bridge, Android Cross-Compilation & Kotlin FFI Verification

### Summary of Changes
- **UniFFI Facade (`crates/folio-pulse-uniffi/`, issue `#2`)**:
  - Added `FolioPulseCore` coarse-grained facade (`lib.rs`, `portfolio_ffi.rs`, `sync_ffi.rs`, `dto.rs`, `error.rs`, `mappers/{mod,portfolio,sync}.rs`) over `folio-pulse-core` with `LanPolicy::StrictLanOnly` hard-enforced in production, `FfiSyncEventListener` callback interface, and workspace-pinned `uniffi-bindgen` (`--features bindgen-cli`).
  - Added separated Rust integration & unit test suites (`tests/{facade_portfolio_tests,facade_sync_tests,mappers_error_tests}.rs`).
- **Android Cross-Compilation Pipeline (`scripts/`, issue `#3`)**:
  - Added `build-android-uniffi.sh`, `verify-android-uniffi.sh`, and `lib/android-toolchain.sh` producing 16 KB-aligned `arm64-v8a` & `x86_64` `libfolio_pulse_uniffi.so` artifacts and `folio_pulse_uniffi.kt`, verifying zero OpenSSL / system SQLite dynamic dependencies.
- **End-to-End Kotlin/JVM FFI Verification & Codegen Fix (issue `#4`)**:
  - **Fixed Kotlin `Throwable.message` collision in `FolioPulseError`**: Compiling the generated UniFFI 0.33 Kotlin bindings with `kotlinc 2.5.0` caught a real collision where struct variants with a `message: String` field generated both `val message: String` and `override val message`. Renamed `message` → `detail` across `crates/folio-pulse-uniffi/src/{error,lib,portfolio_ffi,sync_ffi,mappers/mod}.rs` while preserving typed `LanPolicy { ip, reason }` and unchanged `Display` formatting.
  - Added offline fixture seeder example (`crates/folio-pulse-uniffi/examples/seed_ffi_fixture.rs`, excluded in `.cargo/mutants.toml`).
  - Added dependency-free Kotlin FFI test suite (`crates/folio-pulse-uniffi/tests/kotlin/FolioPulseCoreFfiTest.kt`) exercising `open`, `getDashboardSnapshot`, `lookupPriceOnDate`, `recordPurchase`, `listTransactions`, `logDcaOccurrence`, `refreshMarketData`, `saveSettings`, `getSyncStatus`, `setDeviceName`, `FolioPulseException` propagation (`Validation`, `NotFound`, `LanPolicy` strict enforcement), and `FfiSyncEventListener` callback marshaling.
  - Added reproducible runner `scripts/test-kotlin-uniffi.sh` and `scripts/lib/kotlin-toolchain.sh` (auto-discovers `kotlinc` via `PATH`, SDKMAN, or SHA-256-verified Kotlin `2.5.0` cache + JNA `5.18.1`, enforces byte-for-byte parity diff against Android-generated bindings, compiles with `-Werror`, and runs on `OpenJDK 25`).
  - Updated `README.md` and `AGENTS.md` with Kotlin FFI verification documentation and updated badges.

### Verification
- `./scripts/build-android-uniffi.sh --offline`: **PASS**
  - `arm64-v8a`: `4.7M`, `DT_NEEDED=[libdl.so libm.so libc.so]`, 16 KB `LOAD` align OK
  - `x86_64`: `5.2M`, `DT_NEEDED=[libdl.so libm.so libc.so]`, 16 KB `LOAD` align OK
  - Kotlin bindings: `148K`
- `./scripts/test-kotlin-uniffi.sh --offline` (`OpenJDK 25`, SDKMAN `kotlinc 2.5.0`, `JNA 5.18.1`): **4 passed, 0 failed**, zero-diff parity vs Android bindings, `-Werror` clean
- `cargo test --workspace --offline`: **68 passed** (16 suites, 0 failed)
- `cargo clippy --workspace --all-targets --offline -- -D warnings` & `-p folio-pulse-uniffi --all-targets --features bindgen-cli`: **0 warnings, 0 errors**
- `cargo build --workspace --offline`: **Success**
- `cargo llvm-cov -p folio-pulse-core --offline --summary-only --fail-under-lines 85`: **86.82% line coverage** (PASS)
- `cargo llvm-cov -p folio-pulse-uniffi --offline --summary-only`: **91.93% line coverage**
- `cargo mutants -p folio-pulse-uniffi -j 8 --cargo-arg=--offline`: **37 / 39 viable killed = 94.87%** (`37 caught`, `2 missed`, `0 timeout`, `64 unviable`)
- `cargo mutants -p folio-pulse-core -j 8 --cargo-arg=--offline` (full-crate sweep, 1,347 mutants): **867 caught**, `13 timeouts`, `301 missed`, `166 unviable` (`880 / 1,181 = 74.51%` caught+timeout / `73.41%` strictly caught)
- Audits: **0** forbidden UI/desktop/UniFFI imports in `folio-pulse-core/src`; **0** inline `mod tests {` blocks; max non-test `.rs`/`.sh` file **327 LOC** (≤ 350 LOC)

## 2026-12-31 — AES-256-GCM Envelope Secret Sealing for Android KeyStore Integration

### Summary of Changes
- **Envelope Cipher (`crates/folio-pulse-core/src/sync/secret_cipher.rs`)**: Added `SecretCipher` (`ring::aead::AES_256_GCM` with random 12-byte nonces and field-scoped AAD) to seal `sync_identity.key_pkcs8_der` (`FPENC1` binary header) and optional market-data API keys (`fpenc1:<base64url>` prefix) at rest in SQLite with zero schema changes and zero new Cargo dependencies.
- **Additive SQLite & Bootstrap Support (`db.rs`, `migrations.rs`, `sync_repo/mod.rs`, `settings_repo.rs`, `bootstrap.rs`)**: Added `open_sqlite_runtime_with_secret_key` while keeping Desktop's unsealed `open_sqlite_runtime` 100% backwards-compatible. Opening an existing unsealed DB with a key transparently migrates and seals existing secrets in place; opening a sealed DB without a key or with a mismatched key fails closed.
- **Additive UniFFI Constructor (`crates/folio-pulse-uniffi/src/lib.rs`)**: Exposed `FolioPulseCore::open_with_secret_key(db_path, key_storage_dir, secret_key)` validating exact 32-byte key length (`FolioPulseError::Validation`) and eagerly verifying identity & settings decryption on open.
- **Separated Tests**: Added `crates/folio-pulse-core/tests/secret_cipher_tests.rs`, `crates/folio-pulse-uniffi/tests/facade_secret_key_tests.rs`, and `open_with_secret_key_sealing_and_fail_closed` in `FolioPulseCoreFfiTest.kt`.

### Verification
- `cargo test --workspace --offline`: **72 passed** (18 suites, 0 failed)
- `cargo clippy --workspace --all-targets --offline -- -D warnings`: **0 warnings, 0 errors**
- `cargo llvm-cov -p folio-pulse-core --offline --summary-only --fail-under-lines 85`: **87.23% line coverage** (PASS)
- `cargo mutants -p folio-pulse-core -f crates/folio-pulse-core/src/sync/secret_cipher.rs --cargo-arg=--offline`: **20 / 20 viable mutants killed (100%)**
- `./scripts/build-android-uniffi.sh --locked --offline` & `./scripts/test-kotlin-uniffi.sh --offline`: **PASS**
