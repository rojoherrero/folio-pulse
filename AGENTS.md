# `folio-pulse` Agent Guidelines

Pure-Rust Cargo workspace for tracking a **EUR-denominated** investment portfolio of **European UCITS ETFs / ETCs** and **Bitcoin (BTC)**, backed by local **SQLite** storage, **Eulerpool / CoinGecko / OpenFIGI** market data APIs, and a **strictly LAN-only mTLS 1.3 bidirectional sync engine**.

## Workspace Layout

- `crates/folio-pulse-core/` — Cross-platform pure-Rust core library (**zero** `egui`, `eframe`, `rfd`, or `dirs` dependencies):
  - `src/domain/` — Pure domain models and calculations (zero I/O, zero SQLite/HTTP):
    - `asset.rs`, `money.rs`, `quote.rs`, `transaction.rs` — Core EUR types and formatting helpers.
    - `portfolio/` (`mod.rs`, `types.rs`, `valuation.rs`, `history.rs`, `tests.rs`) — Weighted-average cost basis, P&L, allocations, and historical value curve.
    - `dca/` (`mod.rs`, `calendar.rs`, `plan.rs`, `schedule.rs`, `markers.rs`, `tests.rs`) — Per-asset DCA schedules, European holiday / weekend next-business-day rolling, due/upcoming evaluation, and chart buy markers.
    - `csv_import/` (`mod.rs`, `parser.rs`, `evaluator.rs`, `exporter.rs`, `tests.rs`) — Delimiter/BOM detection, column auto-mapping, European date/decimal parsing, duplicate detection, and canonical CSV export/template.
  - `src/ports/` — Segregated outbound traits (ISP / DIP):
    - `repository.rs` — `AssetRepository`, `TransactionRepository`, `PriceCacheRepository`, `DcaPlanRepository`, `SettingsRepository`.
    - `market_data.rs` — `IsinResolver`, `MarketDataProvider`.
  - `src/infra/` — Concrete adapters:
    - `sqlite/` (`db.rs`, `migrations.rs`, `asset_repo.rs`, `transaction_repo.rs`, `price_cache_repo.rs`, `dca_repo.rs`, `settings_repo.rs`, `sync_repo/{mod,extract,apply,apply_prices}.rs`) — Bundled SQLite repositories with additive sync migrations, HLC stamping, soft-delete tombstones, and delta sync store.
    - `providers/` (`http.rs`, `eulerpool.rs`, `coingecko.rs`, `openfigi.rs`, `composite.rs`) — Pure-Rustls HTTP market data adapters routed by `AssetType`.
  - `src/sync/` — Strictly LAN-only bidirectional sync engine:
    - `hlc.rs` — Fixed-width sortable Hybrid Logical Clock & RFC 9562 UUIDv4/UUIDv7 generators.
    - `lan_guard.rs` — `LanPolicy` & `LanEndpoint` enforcing private LAN subnets (RFC 1918 / link-local / IPv6 ULA) with zero DNS resolution.
    - `cert.rs`, `tls.rs` — Persistent Ed25519 X.509 v3 self-signed device identity and TLS 1.3-only pinned mTLS (`rustls` + `ring`, zero WebPKI CAs).
    - `protocol.rs`, `pairing.rs`, `merge.rs` — Length-prefixed JSON wire framing, ephemeral single-use 120s QR pairing session (with opt-in API key transfer), and deterministic LWW + purchase-preserving asset resurrection merge rules.
    - `transport/` (`mod.rs`, `client.rs`, `server.rs`, `server_handlers.rs`) — Symmetrical two-phase mTLS 1.3 pairing & delta sync server/client.
  - `src/services/` — Application use-cases:
    - `portfolio_service/` (`mod.rs`, `market_refresh.rs`, `csv_ops.rs`, `dca_ops.rs`, `tests.rs`) — Orchestration across repositories and market providers.
  - `src/bootstrap.rs` — Shared SQLite + market-provider composition helper (`open_sqlite_portfolio_service`).
  - `tests/` — Separated integration & unit test suites (`bootstrap_tests.rs`, `domain_service_coverage_tests.rs`, `money_tests.rs`, `providers_tests.rs`, `sqlite_repos_tests.rs`, `sync_hlc_lan_tests.rs`, `sync_merge_tests.rs`, `sync_transport_tests.rs`).
- `crates/folio-pulse-uniffi/` — Coarse-grained UniFFI FFI facade (`FolioPulseCore`) over `folio-pulse-core` for Android (`cdylib` + `rlib`, workspace-pinned `uniffi-bindgen` binary behind `--features bindgen-cli`), with separated Rust tests in `tests/`, end-to-end JVM Kotlin FFI tests in `tests/kotlin/`, and offline fixture seeder in `examples/seed_ffi_fixture.rs`.
- `scripts/` — Android cross-compilation & verification pipeline:
  - `build-android-uniffi.sh` — `cargo-ndk` + workspace `uniffi-bindgen` (`--no-format`) + `llvm-strip` orchestrator producing `jniLibs/{arm64-v8a,x86_64}/libfolio_pulse_uniffi.so` and `kotlin/uniffi/folio_pulse_uniffi/folio_pulse_uniffi.kt`.
  - `verify-android-uniffi.sh` — Standalone ELF `DT_NEEDED` (zero OpenSSL/system SQLite), 16 KB alignment, exported symbol, and Kotlin binding verifier.
  - `test-kotlin-uniffi.sh` — End-to-end JVM Kotlin FFI test runner (`-Werror` compilation, Android bindings parity diff, offline SQLite seeding, JNA execution).
  - `lib/android-toolchain.sh` — Shared ABI mappings, NDK discovery/validation, and LLVM tool lookup helpers.
  - `lib/kotlin-toolchain.sh` — Shared JVM, `kotlinc` (`PATH` / SDKMAN / pinned `2.5.0` cache), and pinned `JNA 5.18.1` resolution helpers.
- `crates/folio-pulse-desktop/` — Linux desktop application (`eframe` / `egui`, binary `folio-pulse`):
  - `src/main.rs` — Desktop composition root using `~/.local/share/folio-pulse/folio_pulse.db`.
  - `src/worker.rs` — Non-blocking background thread command/event loop with `egui::Context` repaint wakeups.
  - `src/sync_runtime/` (`mod.rs`, `coordinator.rs`, `listener.rs`, `client_ops.rs`, `mdns.rs`, `network.rs`) — Dedicated Desktop LAN sync runtime (`mdns-sd`, `if-addrs`, `LanSyncServer` + `SyncServerEvent` wakeups).
  - `src/ui/` — Desktop UI (`egui` / `eframe`, including `views/sync_modal/` with `qrcode` texture rendering) + separated `src/ui/tests.rs`.

## Local Rules

- **SOLID & File Size Ceiling**: Keep non-test source files cohesive, single-responsibility, and **≤ 350 LOC**. Split growing modules into directory submodules (`mod.rs` + focused submodules + `tests.rs`) before they become monolithic.
- **Separated Tests**: Keep tests in dedicated test files (`tests/*.rs` for public/integration tests, or sibling `tests.rs` modules for internal unit tests) rather than inline `#[cfg(test)] mod tests { ... }` blocks inside production source files.
- **Test & Mutation Coverage**: Maintain **≥ 85% line coverage** (`cargo llvm-cov`) and **~85% mutation test score** (`cargo mutants`, configured in `.cargo/mutants.toml`) on `folio-pulse-core`.
- **Crate & Layer Boundaries**:
  - Keep `folio-pulse-core` strictly free of `egui`, `eframe`, `rfd`, and `dirs` dependencies so it stays cross-compilable to Android (UniFFI).
  - Keep `src/domain/` and `src/ports/` free of `rusqlite`, `ureq`, and `rustls` imports. High-level `services/` must depend only on `ports/` traits for testability; wire concrete adapters only in `bootstrap.rs`.
- **LAN-Only Sync Invariant**: Never connect sync sockets to public/WAN IPs or hostnames. Always enforce `LanPolicy::StrictLanOnly` in production (`AllowLoopbackForTests` is exclusively for automated local tests).
- **EUR-Only & Privacy**: All portfolio values are denominated in **EUR (€)**. Never commit API keys, personal ISINs, or personal portfolio data into source code, tests, or docs; store API keys only in local SQLite settings or environment variables (`EULERPOOL_API_KEY`, `COINGECKO_API_KEY`).
- **Non-Blocking Native Dialogs & Network**: Never run HTTP calls or `rfd::AsyncFileDialog` synchronously on the `egui` UI thread. File dialogs must run inside `crates/folio-pulse-desktop/src/ui/file_dialog.rs`'s Tokio runtime on a background thread.
- **Non-Destructive SQLite Evolution**: Keep schema migrations in `crates/folio-pulse-core/src/infra/sqlite/migrations.rs` additive (`CREATE TABLE IF NOT EXISTS` / guarded `ALTER TABLE ... ADD COLUMN` / transactional backfill) so existing user databases at `~/.local/share/folio-pulse/folio_pulse.db` upgrade without data loss.
- **Plans & Changelog**: Save active repo-specific implementation plans in gitignored `plan/` (removed once reviewed), and record completed milestones/slices in root `CHANGELOG.md`.

## Verification

Before finishing any change, verify:

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace
cargo llvm-cov -p folio-pulse-core --summary-only --fail-under-lines 85
cargo mutants -p folio-pulse-core   # mutation testing (configured in .cargo/mutants.toml)
./scripts/build-android-uniffi.sh   # when modifying folio-pulse-uniffi or Android build tooling
./scripts/test-kotlin-uniffi.sh     # end-to-end Rust-to-Kotlin JVM FFI invocation check
```
