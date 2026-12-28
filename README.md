# Folio Pulse

![Rust](https://img.shields.io/badge/Rust-egui%20%2B%20SQLite-CE422B?logo=rust&logoColor=white) ![Storage](https://img.shields.io/badge/storage-SQLite%20%C2%B7%20EUR-003B57?logo=sqlite&logoColor=white) ![Data Sources](https://img.shields.io/badge/data-Eulerpool%20%C2%B7%20CoinGecko%20%C2%B7%20OpenFIGI-6E56CF) ![Tests](https://img.shields.io/badge/tests-68%20passing-brightgreen) ![Coverage](https://img.shields.io/badge/coverage-86.8%25-brightgreen) ![License](https://img.shields.io/badge/license-MIT-blue)

> [!WARNING]
> **Work in Progress:** Folio Pulse is currently under heavy development. Features, UI, data-provider integrations, and the local SQLite schema may change frequently. Export your transactions to CSV regularly as a backup.

A lightweight, pure-Rust desktop application (`egui` / `eframe`) for tracking a **EUR-denominated** investment portfolio of **European UCITS ETFs / ETCs** and **Bitcoin (BTC)**.

## Features
- **EUR-first portfolio tracking**: Net Worth, Total Invested, Unrealized P&L (€ and %), Daily Change (€ and %), Portfolio Value vs. Cost Basis chart (`1M`, `3M`, `6M`, `YTD`, `1Y`, `ALL`), interactive Allocation donut (By Asset, Type, Category), and sortable Holdings table.
- **Simple purchase entry & CSV import/export**:
  - Enter purchases manually by **date** and **EUR amount** (or unit quantity) with historical EUR price lookup, quick **`+ Buy`** from any holding row, and **Save & Add Another**.
  - Bulk-load transactions via **Import CSV** (native file picker or **drag & drop** `.csv` onto the window) with European `,`/`;` & `DD/MM/YYYY` support, custom column mapping, duplicate detection preview, automatic ISIN resolution & offline Bitcoin (`BTC`/`XBT`) normalization, downloadable **CSV Template**, and **Export CSV** backup.
- **Per-asset DCA schedules & buy markers**: Configure Monthly (1–28 or end of month), Biweekly, or Weekly DCA dates with optional default EUR amounts, automatic next-labour-day rolling for weekends & European market holidays, a Dashboard **Due / Upcoming DCA** banner with 1-click **Log DCA**, and toggleable buy markers on the performance chart.
- **ISIN resolution**: Look up European ETFs/ETCs by ISIN via **OpenFIGI** and **Eulerpool** (with full manual override).
- **Multi-provider market data**:
  - **Eulerpool** for European ETF/ETC EUR prices and profiles (free API key, stored locally).
  - **CoinGecko** for Bitcoin (BTC) EUR prices and history (works keyless, optional Demo API key).
  - **OpenFIGI** for free ISIN → ticker/exchange mapping.
- **Local SQLite storage & smart caching**: Stored in `~/.local/share/folio-pulse/folio_pulse.db` with configurable cache TTL (default 180 minutes) so reopening the app avoids redundant API calls.
- **Strictly LAN-only bidirectional sync & QR pairing**: Built-in mDNS discovery (`_foliopulse._tcp.local.`), pinned mTLS 1.3 Ed25519 transport (`LanGuard` enforcing private LAN subnets only), one-time 120s QR pairing (with opt-in API key sharing), peer revocation, and live SQLite UI updates.

## Getting Started

```bash
cargo run --release
```

### API Key Configuration
1. Open **Settings** inside the app and enter your **Eulerpool API key** (stored locally in SQLite, never in Git).
2. Alternatively, set environment variables before launching:
   ```bash
   export EULERPOOL_API_KEY="your_key_here"
   # Optional (CoinGecko works keyless):
   export COINGECKO_API_KEY="your_demo_key_here"
   ```

## Development

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo llvm-cov -p folio-pulse-core --summary-only --fail-under-lines 85
cargo mutants -p folio-pulse-core
./scripts/test-kotlin-uniffi.sh
```

## Android Cross-Compilation (UniFFI)

Build the Android shared libraries (`libfolio_pulse_uniffi.so`) and matching Kotlin bindings (`folio_pulse_uniffi.kt`) from `crates/folio-pulse-uniffi` with a reproducible 3-script pipeline:

- `scripts/build-android-uniffi.sh` — CLI orchestrator (`cargo-ndk` build, `uniffi-bindgen --no-format`, NDK `llvm-strip`, optional verification)
- `scripts/verify-android-uniffi.sh` — Standalone ELF (`DT_NEEDED`, 16 KB alignment, exported UniFFI symbols) and Kotlin bindings verifier
- `scripts/lib/android-toolchain.sh` — Shared ABI mapping, NDK discovery/validation, and LLVM tool lookup helpers

### Prerequisites (Verified Versions)

| Component | Verified Version | Setup |
|---|---|---|
| Rust toolchain | `rustc 1.100.1` | `rustup` |
| Rust Android targets | `aarch64-linux-android`, `x86_64-linux-android` | `rustup target add aarch64-linux-android x86_64-linux-android` |
| Android NDK (LTS) | `r27c` (`27.2.12479018`, 16 KB page-size support) | Install via Android Studio / `sdkmanager "ndk;27.2.12479018"` and set `ANDROID_NDK_HOME` (or install under `$ANDROID_HOME/ndk/<version>`) |
| `cargo-ndk` | `4.1.2` | `cargo install --locked cargo-ndk` |
| `uniffi-bindgen` | `0.33` (workspace-pinned) | Built automatically from `folio-pulse-uniffi --features bindgen-cli` (no global install needed) |

### Building & Verifying Artifacts

```bash
# Optional: check toolchain & NDK without building
./scripts/build-android-uniffi.sh --check

# Build arm64-v8a + x86_64 release .so files and Kotlin bindings
./scripts/build-android-uniffi.sh

# Optional: re-run artifact verification standalone (e.g., in CI)
./scripts/verify-android-uniffi.sh
```

Useful flags for `build-android-uniffi.sh`:
- `--out-dir <path>` — Output directory (default: `target/android-uniffi`)
- `--profile <release|debug>` — Cargo profile (default: `release`)
- `--platform <api>` — Android API level / `minSdk` (default: `$ANDROID_MIN_SDK` or `26`)
- `--targets <csv>` — Comma-separated ABIs (default: `arm64-v8a,x86_64`)
- `--ndk-home <path>` — Override NDK location
- `--locked` / `--offline` — Forward flags to Cargo
- `--skip-verify` — Skip post-build ELF and Kotlin binding checks

Expected outputs:

```text
target/android-uniffi/
├── jniLibs/
│   ├── arm64-v8a/libfolio_pulse_uniffi.so
│   └── x86_64/libfolio_pulse_uniffi.so
└── kotlin/uniffi/folio_pulse_uniffi/folio_pulse_uniffi.kt
```

The pipeline scopes `-Wl,-z,max-page-size=16384` exclusively to the Android Rust targets (Android 15+ 16 KB page alignment) and automatically verifies:
- ELF target architecture (`AArch64` / `Advanced Micro Devices X86-64`)
- Only Android Bionic/NDK `DT_NEEDED` libraries are linked (zero OpenSSL `libssl`/`libcrypto` and zero system `libsqlite` — `rusqlite` is bundled and TLS uses `rustls` + `ring`)
- `LOAD` segment alignment is at least `0x4000` (16 KB)
- Exported `uniffi_folio_pulse_uniffi_` dynamic symbols and expected Kotlin facade symbols exist

### End-to-End Kotlin/JVM FFI Verification

Verify that the generated Kotlin bindings compile cleanly with `-Werror` and execute end-to-end against the compiled `libfolio_pulse_uniffi.so` library on the host JVM (including byte-for-byte parity diff against Android-generated bindings when present):

```bash
# Optional: check JVM, Kotlin, and JNA prerequisites only
./scripts/test-kotlin-uniffi.sh --check

# Build host cdylib, diff bindings vs target/android-uniffi, compile, and run JVM FFI tests
./scripts/test-kotlin-uniffi.sh
```

Verified toolchain: `OpenJDK 25`, `Kotlin 2.5.0` (auto-discovered via `PATH`, SDKMAN `sdk install kotlin`, or cached pinned zip), and `JNA 5.18.1` (auto-cached with SHA-256 verification). Useful flags: `--profile <debug|release>`, `--out-dir <path>`, `--android-out-dir <path>`, `--tools-dir <path>`, `--kotlinc <path>`, `--jna-jar <path>`, `--locked`, `--offline`, `--check`.

## Market Data Attribution
- European ETF/ETC market data powered by **Eulerpool**
- Bitcoin (BTC) market data powered by **CoinGecko**
- Security identifier mapping powered by **OpenFIGI**

