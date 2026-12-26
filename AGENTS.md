# `folio-pulse` Agent Guidelines

Pure-Rust Cargo workspace for tracking a **EUR-denominated** investment portfolio of **European UCITS ETFs / ETCs** and **Cryptocurrencies**, backed by local **SQLite** storage and **Eulerpool**, **CoinGecko**, and **OpenFIGI** market data APIs.

## Workspace Layout

- `crates/folio-pulse-core/` — Cross-platform pure-Rust core library (**zero** `egui`, `eframe`, `rfd`, or `dirs` dependencies):
  - `src/domain/` — Pure domain models and calculations (zero I/O, zero SQLite/HTTP):
    - `asset.rs`, `money.rs`, `quote.rs`, `transaction.rs` — Core EUR types and formatting helpers.
    - `portfolio/` (`mod.rs`, `types.rs`, `valuation.rs`, `history.rs`, `tests.rs`) — Weighted-average cost basis, P&L, allocations, and historical value curve.
    - `dca/` (`mod.rs`, `calendar.rs`, `plan.rs`, `schedule.rs`, `markers.rs`, `tests.rs`) — Per-asset DCA schedules, European holiday / weekend next-business-day rolling, due/upcoming evaluation, and chart buy markers.
    - `csv_import/` (`mod.rs`, `parser.rs`, `evaluator.rs`, `exporter.rs`, `tests.rs`) — Delimiter/BOM detection, column auto-mapping, European date/decimal parsing, duplicate detection, and canonical CSV export/template.
  - `src/ports/` — Segregated outbound traits (ISP / DIP):
    - `repository.rs` — `AssetRepository`, `TransactionRepository`, `PriceCacheRepository`, `DcaPlanRepository`, `SettingsRepository`.
    - `market_data.rs` — `IsinResolver`, `CryptoSearchProvider`, `MarketDataProvider`.
  - `src/infra/` — Concrete adapters:
    - `sqlite/` (`db.rs`, `asset_repo.rs`, `transaction_repo.rs`, `price_cache_repo.rs`, `dca_repo.rs`, `settings_repo.rs`) — Bundled SQLite repositories.
    - `providers/` (`http.rs`, `eulerpool.rs`, `coingecko.rs`, `openfigi.rs`, `composite.rs`) — Pure-Rustls HTTP market data adapters routed by `AssetType`.
  - `src/services/` — Application use-cases:
    - `portfolio_service/` (`mod.rs`, `market_refresh.rs`, `csv_ops.rs`, `dca_ops.rs`, `tests.rs`) — Orchestration across repositories and market providers.
  - `src/bootstrap.rs` — Shared SQLite + market-provider composition helper (`open_sqlite_portfolio_service`).
- `crates/folio-pulse-desktop/` — Linux desktop application (`eframe` / `egui`, binary `folio-pulse`):
  - `src/main.rs` — Desktop composition root using `~/.local/share/folio-pulse/folio_pulse.db`.
  - `src/worker.rs` — Non-blocking background thread command/event loop with `egui::Context` repaint wakeups.
  - `src/ui/` — Desktop UI (`egui` / `eframe`):
    - `theme.rs`, `file_dialog.rs` — Dark theme and Tokio-backed XDG Desktop Portal native file dialogs.
    - `app/` (`mod.rs`, `events.rs`, `chrome.rs`) — Root `FolioPulseApp`, event polling, CSV drag-and-drop, navigation chrome.
    - `components/` (`kpi_cards.rs`, `dca_banner.rs`, `performance_chart.rs`, `donut_chart.rs`, `holdings_table.rs`) — Reusable dashboard widgets.
    - `views/` (`dashboard.rs`, `transactions.rs`, `dca_modal.rs`, `settings_modal.rs`, `purchase_modal/{mod,state,validation,asset_picker,tx_form}.rs`, `csv_import_modal/{mod,state,mapping_bar,preview_table}.rs`).

## Local Rules

- **SOLID & File Size Ceiling**: Keep non-test source files cohesive, single-responsibility, and **≤ 350 LOC**. Split growing modules into directory submodules (`mod.rs` + focused submodules + `tests.rs`) before they become monolithic.
- **Separated Tests**: Keep tests in dedicated test files (`tests/*.rs` for public/integration tests, or sibling `tests.rs` modules for internal unit tests) rather than inline `#[cfg(test)] mod tests { ... }` blocks inside production source files.
- **Crate & Layer Boundaries**:
  - Keep `folio-pulse-core` strictly free of `egui`, `eframe`, `rfd`, and `dirs` dependencies so it stays cross-compilable to Android (UniFFI).
  - Keep `src/domain/` and `src/ports/` free of `rusqlite` and `ureq` imports. High-level `services/` must depend only on `ports/` traits for testability; wire concrete adapters only in `bootstrap.rs`.
- **EUR-Only & Privacy**: All portfolio values are denominated in **EUR (€)**. Never commit API keys, personal ISINs, or personal portfolio data into source code, tests, or `dev/` docs; store API keys only in local SQLite settings or environment variables (`EULERPOOL_API_KEY`, `COINGECKO_API_KEY`).
- **Non-Blocking Native Dialogs & Network**: Never run HTTP calls or `rfd::AsyncFileDialog` synchronously on the `egui` UI thread. File dialogs must run inside `crates/folio-pulse-desktop/src/ui/file_dialog.rs`'s Tokio runtime on a background thread (required by `rfd`'s `xdg-portal` + `tokio` backend on Linux).
- **Non-Destructive SQLite Evolution**: Keep schema migrations in `crates/folio-pulse-core/src/infra/sqlite/db.rs` additive (`CREATE TABLE IF NOT EXISTS` / guarded `ALTER TABLE ... ADD COLUMN` / backward-compatible defaults) so existing user databases at `~/.local/share/folio-pulse/folio_pulse.db` upgrade without data loss.
- **Working Docs (`dev/`)**: Save temporary implementation plans in `dev/`, keep `dev/work-log.md` updated as slices finish, and remove completed plan files before committing.

## Verification

Before finishing any change, verify:

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace
```
