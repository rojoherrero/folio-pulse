# Folio Pulse — Work Log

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
