# Folio Pulse

![Rust](https://img.shields.io/badge/Rust-egui%20%2B%20SQLite-CE422B?logo=rust&logoColor=white) ![Storage](https://img.shields.io/badge/storage-SQLite%20%C2%B7%20EUR-003B57?logo=sqlite&logoColor=white) ![Data Sources](https://img.shields.io/badge/data-Eulerpool%20%C2%B7%20CoinGecko%20%C2%B7%20OpenFIGI-6E56CF) ![Tests](https://img.shields.io/badge/tests-57%20passing-brightgreen) ![Coverage](https://img.shields.io/badge/coverage-86.8%25-brightgreen) ![License](https://img.shields.io/badge/license-MIT-blue)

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
```

## Market Data Attribution
- European ETF/ETC market data powered by **Eulerpool**
- Bitcoin (BTC) market data powered by **CoinGecko**
- Security identifier mapping powered by **OpenFIGI**

