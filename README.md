<p align="center">
  <img src="assets/quant-visualizer-icon.png" alt="QuantInvests Visualizer" width="84" />
</p>

<h1 align="center">QuantInvests Visualizer (<code>quant-visualizer</code>)</h1>

<p align="center">
  <strong>Open-source MIT Rust desktop market visualizer, 5-invariant double-entry paper-trading simulator, and Quant Lab workbench</strong><br/>
  Built with <a href="https://crates.io/crates/eframe"><code>eframe</code></a> &amp; <a href="https://crates.io/crates/egui_plot"><code>egui_plot</code></a> · Offline-first (0 network calls by default) · Optional live EOD Data API
</p>

<p align="center">
  <a href="https://github.com/Buddha23-RGB/quant-visualizer/releases/latest"><img src="https://img.shields.io/badge/release-v0.1.1-00f2c3?style=flat-square" alt="Release v0.1.1" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue?style=flat-square" alt="MIT License" /></a>
  <a href="https://github.com/Buddha23-RGB/quant-visualizer/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Buddha23-RGB/quant-visualizer/ci.yml?branch=main&style=flat-square" alt="CI" /></a>
  <a href="https://app.quantinvests.com/downloads"><img src="https://img.shields.io/badge/Free%20Data%20API%20Key-app.quantinvests.com-10b981?style=flat-square" alt="Free Data API Key" /></a>
</p>

> **Pre-built Windows x86_64 Binary & Free Personal API Key ($0):** Download the verified `v0.1.1` release from [GitHub Releases](https://github.com/Buddha23-RGB/quant-visualizer/releases/latest) or sign in at **[app.quantinvests.com/downloads](https://app.quantinvests.com/downloads)** for a 1-click `.env` with a free personal `qi_...` Data API key (`25` calls/day, `14`-day history, top `5` daily volatility-adjusted risk-parity targets). If this project helps your research, consider giving it a **★ Star**!

![quant-visualizer Demo](assets/quant-visualizer-demo.gif)

## Features

- **Simulator (`Synthetic Tick` & `Historical Replay`)**:
  - View price action as **Candlestick** (default, with OHLC hover tooltips), **Line**, or **Both**.
  - Practice with a live synthetic price feed or step bar-by-bar through historical OHLCV bars (`ReplayStream`, zero lookahead), including **Local CSV / TSV Historical Import** (`Load CSV` or drag & drop onto window — 0 API calls) with structural & accuracy auditing (split/dividend `Adj Close` proportional scaling, OHLC geometry checks, duplicate deduplication, and jump/gap warnings).
  - Visualize **Trend** regimes directly below price with a green (`BULLISH`), yellow (`CONGESTED`), and red (`BEARISH`) area fill, plus a live sidebar `Trend` badge.
  - Inspect rolling **Support / Resistance**, **SMA (20)**, and **ATR (14, 2.0x) Trailing Stop** overlays on `egui_plot`.
  - View linked **CI Value** (with `+20` Bullish and `-20` Bearish horizontal regime lines, `-20..+20` Congested, and explicit Y-axis scale/callouts) and **Multiplier (`-8` to `+8`) & Mult Sig (`±1`)** subplots below the price chart, with explicit Y-axis ticks (`-8, -4, 0, +4, +8`) and `^` (`+1`) / `v` (`-1`) markers.
  - **Verified Multi-Symbol Long/Short Paper Account & Order Ticket** (`src/paper_account.rs`): Trade arbitrary share quantities long or short (`BUY`, `SELL`, `SHORT`, `COVER`, `Close`) with micro-dollar cash precision, short-sale proceeds protection (`Free Cash` vs. reserved short collateral), pre-trade **Confirm Verified Execution** previews (exact cash delta, position transition, realized P&L, and locked price while confirming), continuous **5-invariant Double-Entry Ledger Audit** (`Ledger Audit: Verified ✓ Δ$0.0000`) with atomic rollback protection, quick-size presets (`1% Risk`, `10`, `25%`, `50%`, `Max`), cash **Deposit / Withdraw**, clickable multi-symbol holdings, `.paper_account.json` persistence (gitignored), and optional API order sync.
  - **Automatic Trade Execution Training Log** (`src/trade_logger.rs`): Every executed trade automatically appends an ML/RL-ready record to `.trade_training_log.jsonl` (gitignored) capturing full market & indicator state (`trend`, `ci`, `multiplier`, `sig_mult`, `sma_20`, `atr_14`, `support_30`, `resistance_30`, `rsi`), Companion & API signals, position transitions, and exact `realized_pnl`. Includes live logged stats (`Logged`, `Closed`, `Win %`, `Realized P&L`), one-click **Export CSV** (`.trade_training_log.csv`, gitignored), and **Train Companion** offline replay into the Q-table.
  - **Quick Symbol Jump & Period High/Low**: Type any ticker in the Simulator top bar (e.g., `TSLA`, `MSFT`, `AMZN`) to jump straight into 250-bar Historical Replay + Symbol Intel.
  - **In-Memory API Key, Settings Tab & `?` Quick Help** (`src/settings_tab.rs`, `src/dialogs.rs`): Open the dedicated **Settings** tab (or the quick **API Key / Login** modal) to click all onboarding & BYO provider links directly, edit every `.env.example` field and route override in-app, apply strictly in memory (0 disk writes), or explicitly opt-in to **Save to `.env` & Apply** / **Copy `.env` Snippet** / **Reload from `.env`** (with secrets masked by default). Open `?` Quick Help & Indicator Legend anytime.
  - Request directional **Model Signal / AI Agent** predictions (`BUY` / `SELL` / `HOLD`, confidence/quality, reference price, and AI narrative) alongside live **Symbol Intel** (company fundamentals, P/E, Beta, sentiment pulse, RSI, CI/Idx/Divergence components).
  - Train and race the built-in **Learning Companion Agent** (`src/companion.rs`), a pure-Rust online Q-learning agent that learns from `Trend`, `CI`, `Multiplier`, step returns, manual paper trades, and logged trade outcomes, simulates configurable bid-ask spread / slippage (`spread_bps`), surfaces live contextual coaching, includes a built-in 12-rule **Companion Knowledge** browser (`Execution`, `Ratios`, `Accounting`), and supports JSON save/load (`.companion_memory.json`, gitignored).
- **Screener**: Search and filter symbols by ticker, name, or sector, inspect signals, quality/score, multiplier, RSI, technical levels, and the color-coded **Trend** column, and click any row to load it into Historical Replay.
- **Portfolio & Rebalance**: Inspect your live **Local Multi-Symbol Paper Account (Simulator)** alongside the 5-symbol **Default Guest Portfolio (Offline Mock)** (`NVDA`, `AAPL`, `SPY`, `LLY`, `JPM`) or your **Official API** read-only tearsheet & daily target weights after signing up, with long/short exposure, unrealized P&L (click any row to open in Simulator), time-weighted return (TWR) performance KPIs (CAGR, Sharpe, Sortino, Max DD, VaR/CVaR), and target allocation tables.
- **Quant Lab**: Interactive visualizations for **Macro & Breadth** (NYSE advance/decline counts, sentiment, allocation weights, `1h`/`4h`/`1d` macro waves), **Risk Models** (21-day VaR Monte Carlo fan chart, Markowitz Efficient Frontier, Fama-French 5-Factor decomposition, Kelly Criterion sizing, Multi-Window lookback sweep), and **Microstructure** (L2 Orderbook Depth & Implied Volatility smile across tenors).
- **Market Lessons**: Interactive visual modules covering market sectors, index diversification, long vs. short P&L profiles, the 7-floor **Trading Floor Ladder**, **Risk Parity Hedge Fund** construction, **Options, Greeks & Beta** (`Delta`, `Gamma`, `Theta`, `Vega`, `Rho`, and `Beta`), **Launching a Hedge Fund ($0 → $1B)**, **Financial Ratios** (`P/E`, `PEG`, `EV/EBITDA`, `EBITDA Margin`, and `Net Debt / EBITDA`), and **Execution, CCC & Accounting** (bid-ask implementation shortfall, Almgren–Chriss impact frontier, Cash Conversion Cycle `DIO + DSO - DPO`, and debt-funded buyback ROE distortion).
- **Settings Tab (`src/settings_tab.rs`)**: Visual in-app editor for every `.env.example` option with one-click browser links (QuantInvests Sign Up, API Key Settings, Plans & Quotas, Official API, Tiingo, Massive/Polygon), Backend Profile switcher, masked API/BYO credentials (`Show secrets` toggle), collapsible route/portal overrides, live redacted `.env` preview, clipboard copy, strictly in-memory Apply, and explicit opt-in local `.env` save/reload.
- **Offline-First & API-Key Ready**: Runs out of the box using `OfflineMockProvider` (**0 outbound network calls**), and switches cleanly to the **QuantInvests Official Data API** (`https://quant-api.quantinvests.com`) or a custom REST URL via `.env`, the in-app **Settings** tab, or the top-bar **API Profile Switcher** + **API Key / Login** modal (with local 45-minute EOD caching & quota tracking).

## Prerequisites

- [Rust toolchain](https://www.rust-lang.org/tools/install) (Edition 2024 / Cargo)

## Quick Start (Offline Mock Mode)

Run the offline unit test suite (`52` tests):

```bash
cargo test
```

*(Optional — when connected to a live REST API with `QUANT_API_PROFILE=official` and `QUANT_API_KEY` in `.env`)* Run the live API integration smoke test:

```bash
cargo test test_live_official_api_smoke -- --ignored
```

Launch the desktop application (runs in **Offline Mock** mode by default when `QUANT_API_BASE_URL` and `QUANT_API_PROFILE` are unset):

```bash
cargo run
```

Build an optimized release binary:

```bash
cargo build --release
```

## Optional: Connecting with an API Key (Official Data API or Custom Server)

`quant-visualizer` runs completely offline by default (**0 outbound network calls** in Offline Mock mode). To stream nightly end-of-day (EOD) market history (May/June 2025+ across 44 tracked symbols), daily screener signals, target portfolio weights, and read-only tearsheets from the **QuantInvests Official Data API** (`https://quant-api.quantinvests.com`):

1. **Create a free account** at [https://app.quantinvests.com/welcome](https://app.quantinvests.com/welcome) and copy your `qi_...` key from [https://app.quantinvests.com/settings](https://app.quantinvests.com/settings) (includes **Free Trial: 25 calls/day, 14-day history window, top 5 active targets**; paid plans available at [https://app.quantinvests.com/pricing#data-api](https://app.quantinvests.com/pricing#data-api)).
2. Open the in-app **Settings** tab (every onboarding and BYO provider link is clickable right inside the app) to fill out your settings visually — click **Apply Settings (In-Memory)** for zero disk writes, or **Save to `.env` & Apply** / **Copy `.env` Snippet** if you want to persist them locally in the gitignored `.env` file. Alternatively, copy [`.env.example`](.env.example) to `.env` manually or paste your key in the quick **API Key / Login** modal.
3. Select a profile:
   - **`QUANT_API_PROFILE=offline`** *(Default — Built-in Offline Mock Mode, zero network calls)*
   - **`QUANT_API_PROFILE=official`** *(QuantInvests Official Data API at `https://quant-api.quantinvests.com` with `QUANT_API_KEY`)*
   - **Optional BYO Historical OHLCV Key (`Tiingo` / `Massive`)**: Configure `QUANT_BYO_HISTORY_PROVIDER` + `QUANT_BYO_HISTORY_KEY` (or paste in **API Key / Login**) to stream raw daily OHLCV bars directly with 0 calls to QuantInvests (45-min local EOD cache; proprietary CI & Multiplier require Official API).
   - Override `QUANT_API_BASE_URL` (and `QUANT_PATH_*` if needed) to connect to any custom compatible REST backend.

You can also switch live between **Official API** and **Offline Mock** from the top-right dropdown inside the desktop app. See [`API_CONTRACT.md`](API_CONTRACT.md), [`PRIVACY.md`](PRIVACY.md), [`SECURITY.md`](SECURITY.md), and [`CONTRIBUTING.md`](CONTRIBUTING.md) for full details.

## Project Structure

- `src/main.rs` — `eframe` application shell, top-bar API Profile switcher, Symbol Jump, Simulator, and Screener views
- `src/paper_account.rs` — Persistent multi-symbol Long/Short local `PaperAccount` (short-sale proceeds accounting, cash deposit/withdraw, max-buy/max-short sizing, `.paper_account.json`)
- `src/trade_logger.rs` — Append-only JSONL trade execution logger (`.trade_training_log.jsonl`), CSV exporter (`.trade_training_log.csv`), and win-rate / realized P&L summary stats for ML/RL training
- `src/dialogs.rs` — Quick in-memory API Key / Connection modal (with clickable QuantInvests & BYO key links + Settings tab shortcut), Local CSV Import & Accuracy Audit modal, API Order Confirmation modal, and `?` Quick Help & Indicator Legend modal
- `src/settings_tab.rs` — Full in-app **Settings** tab covering all `.env.example` links, credentials, BYO historical keys, route overrides, live redacted `.env` preview, clipboard copy, in-memory apply, and opt-in local `.env` save/reload
- `src/quant_lab.rs` — **Portfolio & Rebalance** and **Quant Lab** (Macro & Breadth, Risk Models, Microstructure) views
- `src/config.rs` — `ApiProfile` (`OfflineMock`, `Official`), `ByoHistoryProvider` (`Tiingo`, `Massive`), and `.env` loader / safe `.env` serializer & reload helpers
- `src/models.rs` — Serde JSON DTOs with flexible REST schema aliases
- `src/provider.rs` — `MarketDataProvider` trait, `OfflineMockProvider`, `RestApiProvider` (`ureq` v3), and `ByoHistoryClient` (`Tiingo` / `Massive`)
- `src/client.rs` — Non-blocking `ApiWorker` (`std::thread` + `mpsc`) bridging UI and provider commands
- `src/analytics.rs` — SMA, ATR, drawdown, risk sizing, trend regime classification, CI `±20` & multiplier `-8..+8` / `sig_mult` series, and softmax helpers
- `src/replay.rs` — Zero-lookahead `ReplayStream` bar-by-bar cursor
- `src/csv_import.rs` — Structural & accuracy-audited local OHLCV CSV/TSV importer (`Adj Close` split scaling, OHLC bounds validation, deduplication, jump/gap flags)
- `src/companion.rs` — Pure-Rust online Q-learning Companion Agent, spread/slippage cost simulation, 12-rule `Execution`/`Ratios`/`Accounting` knowledge base, contextual coaching, and offline trade-log replay
- `src/lessons.rs` — 9 interactive visual Market Lessons
- `.agents/skills/trading-execution/` — Workspace agent skill (`SKILL.md`, accounting invariants reference, and standalone `scripts/audit_trade_log.py` verifier)

## Lesson Sources & Inspiration

- **Lesson 4 (Trading Floor Ladder)** — inspired by [*Your Life at Every Rank as a Wall Street TRADER (Intern to Partner)*](https://www.youtube.com/watch?v=tJ_QluQXP7Y).
- **Lesson 7 (Launching a Hedge Fund)** — inspired by [*He walked away from a $1.1M salary to build a $1 billion hedge fund*](https://www.youtube.com/watch?v=2eTQZxmB-1M).
- **Lesson 8 (Financial Ratios)** — framework reference from [Corporate Finance Institute (CFI) — Financial Ratios](https://corporatefinanceinstitute.com/resources/accounting/financial-ratios/).

## Disclaimer

`quant-visualizer` is provided strictly for **educational, quantitative research, and paper-trading simulation purposes only**. Nothing displayed by the simulator, screener, indicator signals, Learning Companion, Quant Lab models, Market Lessons, or connected REST APIs constitutes investment, financial, legal, or tax advice, nor a recommendation or solicitation to buy or sell any security.

- **Market Data Scope:** Built-in **Offline Mock** feeds are synthetic and make zero outbound network requests. Official API authoritative signals and target weights run nightly post-close on **publicly available end-of-day (EOD) closing market prices** (May/June 2025+); `/api/v1/live/signal/{symbol}` is a display-only intraday preview backed by a single-exchange (IEX) feed — not real-time execution or consolidated SIP data. Paper trading runs 100% locally with no automated brokerage execution.

## License

Licensed under the [MIT License](LICENSE).
