# Guide to REST APIs for Investment Tracking

Summary of services and technical considerations for checking the price of a European EUR-denominated portfolio roughly **3–4 times a day** from a desktop application.

## 1. Supported Asset Classes

Typical assets tracked in a European portfolio (European UCITS ETFs/ETCs traded in EUR, plus cryptocurrencies):

* **European Equity UCITS ETFs** — identified by ISIN (e.g., `IE00B4L5Y983`, traded in EUR on Xetra / Euronext).
* **European Money Market / Overnight UCITS ETFs** — identified by ISIN (traded in EUR on Xetra / Euronext Paris).
* **Physical Commodity ETCs** — e.g., physical gold ETCs traded in EUR on European exchanges.
* **Cryptocurrencies** — e.g., `BTC` (24/7 market, priced in EUR).

> **Note on newly launched ETFs:** For recently launched UCITS ETFs, verify which European exchange the chosen data provider indexes before automating requests.

## 2. General Comparison of Services / REST APIs

| Service | Fit for European ETFs & Crypto | Free tier / quota | Key points for a desktop app |
| :--- | :--- | :--- | :--- |
| **CoinGecko** | Crypto (e.g. `BTC` in EUR) | Free Demo plan (up to 10,000 calls/month; allows keyless use on basic public endpoints) | Very convenient and reliable for the crypto block; more than enough for 3–4 daily requests. |
| **Twelve Data** | ETFs/ETCs, forex, and crypto (by *ticker* + exchange) | Free Basic plan (8 credits/min, 800/day, internal use) | The free plan focuses mainly on the US, forex, and crypto; add-ons for European data or ISIN lookup are usually separate. |
| **EODHD** | Stocks, ETFs, funds, and global markets | Free plan with 20 calls/day (no fundamentals) | Useful for testing integration, but checking European ETFs in real time or fuller plans usually requires a paid tier (~€29.99/month). |
| **Marketstack** | Global stock market quotes | Free plan with API key (100 requests/month, non-commercial) | Basic plan starting at $9.99/month; very tight if you make 3–4 daily queries for several assets (100/month ≈ 3/day). |
| **Yahoo Finance** (`v8/finance/chart`) | European ETFs/ETCs (e.g., `.DE`, `.PA` EUR tickers) and `BTC-EUR` | No registration / no API key | Quick option for personal use from a single source, but **it is not an official documented API** (may require a `User-Agent` header and change without notice). |

### Example Public Endpoint for `BTC` (CoinGecko)

```text
GET https://api.coingecko.com/api/v3/simple/price?ids=bitcoin&vs_currencies=eur
```

## 3. European Providers (UCITS) and Twelve Data Details

In Europe, regulated exchanges charge redistribution licensing fees, so it is important to distinguish between the **basic free plan** and what requires *add-ons* or paid tiers.

### Twelve Data (in detail)

* **What is included in the free plan (*Basic*):** 800 credits/day (non-commercial use) with access to real-time US prices, currencies (*forex*), cryptocurrencies, and a wide list of international stocks/ETFs.
* **European coverage and exchanges:** Supports venues such as **Euronext Paris (`XPAR`)** and **Xetra (`XETR`)**, but the access level depends on the plan. For real-time or delayed pan-European data with a regulated feed, it offers **Cboe Europe** as an additional *add-on* (where non-professional users must self-certify).
* **ISIN lookup:** Also managed as a paid *add-on*, so on the free plan you will have to query directly by **ticker + exchange** (`symbol` and `exchange`).
* **Integration:** In addition to REST JSON and WebSocket, it includes official add-ons for Excel and Google Sheets for quick testing before coding an app.

### Comparison of Alternatives for European Assets (UCITS)

| Provider | ISIN Input | European / UCITS Coverage | Free Plan | Practical Notes |
| :--- | :--- | :--- | :--- | :--- |
| **Eulerpool** | Yes (ISIN or *ticker*) | UCITS universe + US ETFs | **100,000 calls/month** (non-commercial use, requires attribution) | Includes prices and historical quotes in EUR; a great option to avoid manually mapping ISINs to *tickers*. |
| **EODHD** | Yes | Over 10,000 global ETFs (partial/mixed coverage) | 20 calls/day (no fundamentals) | Real-time prices and fuller plans starting at ~€29.99/month. |
| **Financial Modeling Prep (FMP)** | Partial (ISIN → symbol lookup) | Broad coverage, including Euronext | 250 calls/day | Useful for daily/historical prices; advanced fund data and real-time quotes are paid. |
| **Marketstack** | No | Global exchanges (including Europe depending on plan) | 100 requests/month (non-commercial) | Basic plan starting at $9.99/month; enough for 3–4 daily queries of a few assets only with tight caching. |
| **OpenFIGI** | Yes (mapping only) | Universal | Free (rate-limited) | **Does not return prices**, but it is the free standard for translating ISINs (`IE...`, `LU...`, `DE...`) to the exact *ticker* and exchange before querying another API. |

## 4. Recommended Approaches

1. **Zero friction with European ISINs (free personal use):** Use **Eulerpool** for European ETFs/ETCs (direct ISIN support and a generous monthly limit with attribution) and **CoinGecko** (keyless) for crypto.
2. **Stability and scalability (official REST):** Use **Twelve Data** by mapping ETFs to their *ticker* and European exchange, keeping **CoinGecko** separate or requesting `BTC/EUR` from the same API.
3. **Maximum simplicity in a single source:** A single client against **Yahoo Finance** (`v8/finance/chart`) using EUR tickers from Xetra/Euronext and `BTC-EUR`, accepting the maintenance burden if the endpoint changes.
4. **Automatic ISIN mapping:** Integrate **OpenFIGI** as a preliminary step to automatically resolve the *ticker* and exchange from any ISIN.

## 5. Architecture Considerations (Desktop App)

* **ISIN → *ticker* + exchange mapping:** Almost no budget REST API resolves all European ISINs directly; it is more robust to store the resolved symbol and venue (`exchange` or `MIC`) locally or rely on OpenFIGI.
* **Close vs. intraday:** For wealth tracking (not *trading*), one update after the European market close along with the current crypto price is usually sufficient and avoids paying for intraday feeds.
* **Local cache:** Save the last response in SQLite with a timestamp so that opening the application multiple times does not trigger unnecessary API calls.
* **API key vs. commercial use:** Store API keys locally (environment variables or local app settings outside version control); in general, free plans do not allow commercial redistribution of quotes.
