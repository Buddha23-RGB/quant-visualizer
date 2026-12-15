## [0.1.7] - 2026-12-15

### Fixed & Improved
- **Windows-Safe `.env` Auto-Discovery (`src/config.rs`):**
  - Automatically discovers your downloaded QuantInvests `.env` across: (1) current working directory `./.env`, (2) executable directory `<exe_dir>/.env` (fixes Desktop shortcut launches), (3) browser-renamed Windows downloads (`_env`, `.env.txt`, `env.txt`, `env` — only loaded when validated to contain `QUANT_API_KEY` / `QUANT_API_PROFILE` / `QUANT_OFFICIAL_API_BASE_URL`), and (4) parent folder `<exe_dir>/../.env` or `_env` (fixes extracting the release zip into `Downloads\quant-visualizer-windows-x86_64\` while `.env` sits in `Downloads\`, strictly validated for `QUANT_` keys so unrelated parent `.env` files are never touched).
  - **Save / Reload alignment (`src/main.rs`, `src/settings_tab.rs`):** **Save to `.env` & Apply** writes directly beside `quant-visualizer.exe` (`AppConfig::resolve_default_env_path()`), and **Reload from `.env`** detects discovered `.env` paths cleanly.
  - Shows a clear startup status hint whenever Official API mode is active without an API key so users know immediately where to paste their `qi_...` key.

## [0.1.6] - 2026-12-14

### Added
- **In-App Release Checker & 1-Click Verified Auto-Updater (`src/updater.rs`):**
  - Connects to the public, zero-quota server-side release manifest (`GET /api/v1/releases/quant-visualizer/latest`) automatically at startup in Official API mode, or on-demand via the sidebar **Check for Updates** button in Offline mode (strict offline-first: zero background calls in Offline mode).
  - Displays a **Sidebar Update Banner** (plus a top-bar `Update vX.Y.Z` indicator) with collapsible release notes whenever a newer version is published.
  - **Hardened 1-Click Update & Relaunch (Windows `x86_64`):** enforces pinned HTTPS host allowlisting across every redirect hop (`github.com/Buddha23-RGB/quant-visualizer/releases/`, GitHub asset CDN, and `quantinvests.com`), 50 MiB download ceiling, pure-Rust FIPS-180-4 SHA-256 verification against the server manifest, and a rollback-safe PowerShell swap script that replaces only `quant-visualizer.exe` and helper files while preserving `.env`, `.paper_account.json`, `.trade_training_log.jsonl`, `.learning_graph.json`, and `.companion_memory.json`.

## [0.1.5] - 2026-12-14

### Added
- **Lesson 10: Quant Desk & Career Paths (`LessonTopic::QuantDeskAndCareers`):**
  - Interactive 3-tab workbench inside `Market Lessons`:
    1. **Roles & Feedback Loop:** Explore `Quant Researcher`, `Quant Trader`, `Quant Developer (Strategy Team)`, `Quant Developer (Core Tech/Infra)`, and `Risk Analyst`, and trace the `Research -> Engineering -> Execution -> Reconciliation` loop.
    2. **Desk Horizon Comparator:** Compare `Prop / HFT Desk`, `Systematic Equity / Hedge Fund (EOD — QuantInvests)`, and `Bank Front Office` priorities across latency, signal research, risk/ledger integrity, and compliance.
    3. **Career Roadmap & GitHub Portfolio Scorer:** 5-step ordered learning path plus an interactive deterministic portfolio readiness evaluator (unit-tested) contrasting verifiable engineering proof against cherry-picked in-sample backtests.
- **Expanded 4-Stage Learning Harness (`src/learning_harness.rs`):**
  - Expanded curriculum from `27` to **`32` chained propositions** (+5 propositions for Lesson 10 with cross-lesson prerequisite edges into `TradingDeskLadder`, `RiskParityFund`, and `ExecutionAndAccounting`).
  - Expanded Unlabeled Cross-Topic Practice from `6` to **`8` scenarios** (`prac_desk_feedback_loop` and `prac_career_lane_proof`).

## [0.1.4] - 2026-12-13

### Added — Structured 4-Stage Learning Harness & Persistent Knowledge Graph (`Market Lessons`)
- **Clean-room 4-stage mastery loop (`src/learning_harness.rs` + `src/lessons.rs`):** Upgraded all 9 interactive quantitative Market Lessons with a structured `Measure -> Plan -> Teach (Step + Live Lab) -> Unlabeled Practice` workflow and persistent Knowledge Graph:
  - **1. Measure (Diagnostic Probe):** Brackets where understanding ends with answer choice, epistemic confidence (`Guessing / Unsure / Fairly Sure / Obviously True`), and a **Think-Out-Loud** reasoning box; automatically prunes already-held propositions from the minimal lesson path.
  - **2. Dependency Plan (Minimal Prerequisite Tree):** Maps 27 chained propositions (`Foundation -> Derivation -> Goal`) with cross-lesson prerequisite edges (`Sectors -> Index Stocks -> Risk Parity`, `Long vs Short -> Trading Desk -> Options & Greeks -> Hedge Fund Economics`, `Financial Ratios -> Execution & Accounting`).
  - **3. Teach (Step + Live Interactive Lab):** Pairs each single atomic proposition with a live lab prompt right above the interactive charts/calculators, ending every step with an immediate check and targeted misconception repair before building on top of it.
  - **4. Unlabeled Cross-Topic Practice:** Poses 6 real-world market scenarios without naming which lesson or formula applies first, prioritizing `Needs Repair` and `Unprobed` concepts automatically.
  - **Persistent Local Knowledge Graph (`.learning_graph.json`):** Stores held propositions, prerequisite chains, confidence, and learner reasoning notes strictly locally (5 MiB safety ceiling, atomic save, gitignored, 0 PII / 0 cloud calls), plus `Free Explore` mode anytime.

## [0.1.3] - 2026-12-13

### Fixed — Official Data API End-to-End Wiring & UX
- **No more fractional-ratio `$1.02` equity or `$0.00` portfolio card:** `RestApiProvider` no longer copies normalized `equity_curve` wealth ratios (`~1.02`) into dollar `total_equity`. Live `/api/v1/portfolio/tearsheet` balances (`total_equity`, `cash_balance`, `invested_value`, `gross_exposure_pct`, `net_exposure_pct`, `unrealized_pnl`, and open `positions`) now populate the Portfolio tab directly, while normalized `equity_curve`, `benchmark_curve` (SPY), and `drawdown_curve` render as a **Cumulative Return (%) vs SPY** chart with Long/Short closed-trade breakdown.
- **Immediate real bars on Official API connect:** Connecting with an `X-API-KEY` now automatically switches the Simulator from `Synthetic Tick` into `Historical Replay` and preloads a readable initial window (all loaded bars for short windows like the 14-day Free Trial, or an initial warm-up window for 90d+ histories) instead of displaying a single dot (`Bar 1 / 10`).
- **Full 44-instrument live Screener at 0 quota cost:** Official API Screener now loads all 44 tracked QuantInvests instruments from `/api/v1/public/portfolio-page` + `/api/v1/public/pipeline-map` (with real post-close prices, multipliers, trends, quality scores, sectors, and support/resistance) instead of returning only 1 high-conviction row.
- **Zero wasted 404 calls on Symbol Intel, Quant Lab, & Microstructure:**
  - `Symbol Intel` derives live company, sector, signal, multiplier, quality score, S/R, RSI, and CI directly from real QuantInvests endpoints without calling nonexistent `/market/{symbol}/context|signals`.
  - `Check Model Signal` enriches after-hours `{available: false}` intraday responses with the latest post-close EOD signal and date instead of empty `HOLD 0%`.
  - `Quant Lab -> Macro & Breadth` wires NYSE `/api/v1/data/breadth` (normalized relative A/D wave defaulting to `1d`) + live `pipeline-map` sentiment & Long/Short/Flat split without 404s.
  - `Quant Lab -> Risk & Portfolio Models` computes client-side 10-day VaR/CVaR, SPY OLS Beta/Alpha/R², Kelly Criterion, and multi-window lookback sweeps directly from the authenticated Tearsheet at 0 extra API calls.
  - `Quant Lab -> Orderbook & Vol Surface` cleanly notes that L2 Orderbook & IV Surface are Offline Simulation labs when using the EOD Data API instead of firing 404 errors.
- **UI Polish & Quota Hygiene:** Connecting Official API uses just **1 metered call** (validating the key, loading live `NVDA` bars, and showing `API: rem/lim left`), and `LONG` targets in Daily Target Weights now render green instead of red.

## [0.1.2] - 2026-12-10
### Security & Robustness
- **HTTPS-by-Default & URL/Route Validation:** Plaintext `http://` is blocked by default for credential-bearing endpoints (requires explicit opt-in via `QUANT_ALLOW_INSECURE_HTTP=true` or the UI local-dev checkbox). Base URLs, route overrides, and `{symbol}` path segments are structurally validated and percent-encoded.
- **HTTP Transport Hardening (`src/provider.rs`):** Enforced bounded timeouts (`8s` connect / `20s` global), disabled HTTP redirects (`max_redirects(0)`), and capped HTTP responses at `10 MiB`.
- **CSV Formula Injection Guard:** `csv_escape()` neutralizes cells beginning with `=`, `+`, `-`, `@`, `\t`, or `\r` during trade-log export.
- **Local Input Size Caps & Invalid-Line Reporting:** Added file-size & row/record limits across CSV imports (`25 MiB` / `250k` rows), JSONL trade logs (`50 MiB` / `200k` records), and persisted paper accounts (`10 MiB` / `100k` trades). Malformed JSONL lines are counted and surfaced on startup.
- **`.env` Sanitization & Permissions:** Strips/rejects newline & control-character injection and writes `.env` with `0600` owner-only permissions on Unix.
- **Checked Financial Arithmetic & Calendar Dates:** Added safe bounds and checked `i128` micro-dollar arithmetic in `PaperAccount`, mandatory double-entry reconciliation rejection on corrupted JSON loads, and exact Gregorian leap-year validation in CSV date parsing.
- **O(n) Rolling Analytics & CI Supply-Chain Hardening:** Converted SMA, trend, and synthetic CI windows to `O(n)` rolling accumulators with NaN recovery; pinned GitHub Actions to commit SHAs with minimal `contents: read` permissions.
- **In-App GitHub Link:** Added `Star / Contribute on GitHub (MIT)` to the top-bar `Web App ▾` dropdown and `QUICKSTART.txt`.

## [0.1.1] - 2026-12-10
### Added
- Embedded multi-resolution QuantInvests desktop/taskbar icon (`16`–`256px` `.ico` + `VERSIONINFO`) via `build.rs` and `assets/quant-visualizer.rc` (zero extra crate dependencies).
- Silent Windows GUI subsystem (`windows_subsystem = "windows"`) in release builds (no background console window).
- In-app QuantInvests logo header, top-bar **`Web App ▾`** reference dropdown (with dynamic active-symbol `/analysis/{SYM}` deep link), compact branded bottom reference bar, and Help modal web links.
- Bundled `Create Desktop Shortcut.bat` (creates Desktop + Start Menu `QuantInvests Visualizer.lnk` shortcuts) and `QuantInvests Web App.url` inside the Windows release zip.
- Release symbol stripping (`strip = "symbols"`) and `--remap-path-prefix` build hygiene.

# Changelog

All notable changes to `quant-visualizer` are documented in this file.

## 2026-12-08
- **In-App Settings Tab & Clickable `.env.example` Links (`src/settings_tab.rs`, `src/config.rs`, `src/dialogs.rs`, `src/main.rs`, `.env.example`)**:
  - Added a dedicated **Settings** tab (`AppMode::Settings`) in the top navigation bar covering every `.env.example` option: one-click browser links for QuantInvests Sign Up, API Key Settings, Plans & Quotas, Official API Base, Tiingo BYO Token, and Massive / Polygon BYO Key; Backend Profile switcher; masked API & BYO credentials (`Show secrets` toggle); and collapsible Portal URL & `QUANT_PATH_*` route overrides with reset-to-defaults.
  - Added safe `.env` serialization (`AppConfig::to_env_string` with automatic quoting for `#`/whitespace and default secret redaction), explicit opt-in **Save to `.env` & Apply** (`save_to_env_file`), **Copy `.env` Snippet** to clipboard, **Reload from `.env`** (`reload_from_env_file`), and strictly zero-disk-write **Apply Settings (In-Memory)**.
  - Cleaned up `.env.example` with a top **Quick Links** block of standalone, punctuation-free `https://...` URLs (including full `/settings`, Tiingo, and Massive links) and added BYO provider links plus a **Full Settings Tab ->** shortcut to the quick **API Key / Login** modal (`52/52` offline unit tests passing).

## 2026-12-07
- **Optional BYO Historical OHLCV Key (`Tiingo` / `Massive (Polygon.io)`) (`src/config.rs`, `src/provider.rs`, `src/dialogs.rs`, `src/main.rs`)**:
  - Added `ByoHistoryProvider` (`None`, `Tiingo`, `Massive`) via **API Key / Login** (in memory) or `.env` (`QUANT_BYO_HISTORY_PROVIDER`, `QUANT_BYO_HISTORY_KEY`, `TIINGO_API_KEY`, `MASSIVE_API_KEY`, `POLYGON_API_KEY`) so users can fetch raw split-adjusted daily OHLCV bars for Historical Replay with **0 QuantInvests API calls** and local 45-minute EOD caching.
- **Local OHLCV CSV/TSV Importer & Accuracy Audit (`src/csv_import.rs`, `src/dialogs.rs`, `src/main.rs`)**:
  - Added offline-only **Load CSV** modal and window drag-and-drop import into **Historical Replay** (0 API calls/pings), auto-detecting delimiter (`,`, `\t`, `;`), column aliases (`Date`, `Open`, `High`, `Low`, `Close`, `Adj Close`, `Volume`, optional `ci`/`multiplier`), and date formats.
  - Added structural & accuracy auditing (`CsvDataAudit`): proportional `Adj Close / Close` split/dividend scaling across `O/H/L/C` so candles remain geometrically valid, malformed/duplicate row filtering, oldest-first ordering, `>40%` single-bar jump alerts, and `>7d` gap warnings.
- **Official Data API Alignment, Quota Protection & Launch Hardening (`src/config.rs`, `src/provider.rs`, `src/models.rs`, `src/dialogs.rs`, `src/quant_lab.rs`, `src/main.rs`)**:
  - Updated `DEFAULT_OFFICIAL_API_BASE_URL` to `https://quant-api.quantinvests.com` and aligned Official Data API routes (`/api/v1/screener/signals`, `/api/v1/signals/targets`, `/api/v1/data/historical/{symbol}?days_back=90`, `/api/v1/data/breadth`, `/api/v1/live/signal/{symbol}`, `/api/v1/portfolio/tearsheet`), plus `X-QI-Client: quant-visualizer`, `User-Agent: quant-visualizer/<version>`, `QUANTINVESTS_API_KEY` env fallback, and canonical signup/settings/pricing links.
  - Added columnar `multiplier`/`regime` historical parsing (`ColumnarHistoricalResponse`), string/`%` tearsheet metric parsing (`TearsheetMetrics`) + `equity_curve` fallback, `BreadthHistoryResponse` mapping, `TargetsResponse` (`targets[]`, `full_universe_count`) UI handling, 45-minute local in-memory EOD response caching (bypassed on explicit Refresh), `X-RateLimit-*` / `X-QI-History-Limit-Days: 14` / `truncated` UI indicators, `HTTP 429` retry guard, and tracked-symbol parsing for `HTTP 404`.
  - Aligned `test_live_official_api_smoke` with the 7 live Official Data API endpoints and resolved all `rustfmt` / `clippy --all-targets -- -D warnings` checks (`0` warnings, `45/45` offline tests passing).
  - Added strictly off-by-default opt-in anonymized 9-field trade outcome sharing (`POST /api/telemetry/trade-sample`) with an interactive **View JSON** preview and 5-second throttle.
  - Added `PRIVACY.md`, `SECURITY.md`, `CONTRIBUTING.md`, `.github/workflows/ci.yml`, `Cargo.toml` `license = "MIT"`, and replaced any legacy GIPS phrasing with time-weighted return (TWR) terminology.
- **Educational Disclaimer & EOD Closing Data Scope (`README.md`, `API_CONTRACT.md`, `OPEN_SOURCE_LAUNCH.md`, `src/dialogs.rs`)**:
  - Added clear educational, quantitative research, and paper-simulation-only (not financial advice) disclaimers alongside the public end-of-day (EOD) closing market data scope across the docs and in-app **API Key** / **Quick Help** dialogs.
- **Portfolio Tab Multi-Symbol Paper Account & Default Guest Portfolio (`src/quant_lab.rs`, `src/main.rs`, `src/provider.rs`)**:
  - Wired the live local multi-symbol `PaperAccount` directly into the **Portfolio** tab (`draw_portfolio_tab`) so all open Simulator LONG/SHORT positions, `Ledger Audit: Verified ✓`, free cash, realized P&L, and unrealized P&L appear alongside API/mock portfolio intel.
  - Added a 5-symbol **Default Guest Portfolio (Offline Mock)** (`NVDA`, `AAPL`, `SPY`, `LLY`, `JPM`) with synchronized `Guest Demo Tearsheet`, 5-symbol Rebalance Preview, and a `Get API Key ->` onboarding link to sync personal backend portfolios after signup.
- **Public API Key Onboarding & Private Backend Isolation (`src/config.rs`, `src/dialogs.rs`, `src/provider.rs`, `src/main.rs`)**:
  - Added **Get API Key** signup onboarding (`QUANT_API_SIGNUP_URL`, defaulting to `https://app.quantinvests.com/welcome`) in the top bar and **API Key & Connection** modal, with automatic switching to `Official API` when credentials or a custom base URL are applied.
  - Isolated private backend details by removing internal dev gateway profiles, ports, and stack references from the public UI, docs (`API_CONTRACT.md`, `.env.example`, `README.md`), and default config while preserving full `QUANT_API_BASE_URL` and `QUANT_PATH_*` custom URL overrides via gitignored `.env`.
  - Included `api_key` in `AppConfig::has_auth_credentials()`.
- **Companion Agent Execution Friction & Built-In Finance Knowledge Base (`src/companion.rs`, `src/main.rs`)**:
  - Added realistic bid-ask spread / slippage simulation (`spread_bps`, default `5.0 bps`), `trades_executed`, and `total_execution_cost_dollars` tracking in `ShadowPortfolio::execute` plus spread-aware churn cost in `step_learn`.
  - Added a built-in 12-rule `COMPANION_KNOWLEDGE` reference (`KnowledgeDomain::Execution`, `Ratios`, `Accounting`) and live `contextual_coaching` guidance in the Simulator **Learning Companion Agent** sidebar (`Spread (bps)` slider `0.0..=30.0`, `Exec Cost`, and filterable `Companion Knowledge` tip browser).
- **Lesson 9 — Execution, CCC & Accounting (`src/lessons.rs`)**:
  - Added `LessonTopic::ExecutionAndAccounting` (`9. Execution, CCC & Accounting`) with 3 interactive tabs:
    - **Execution & Spread**: Midpoint `NBB`/`NBO` effective spread (`bps`), Implementation Shortfall (`$`), `% ADTV` participation rate, and an Almgren–Chriss market-impact vs. timing-risk efficient execution frontier plot.
    - **Working Capital CCC**: Interactive `DIO`, `DSO`, `DPO`, and `Cash Conversion Cycle = DIO + DSO - DPO` calculator (highlighting negative-CCC cash generation) with cumulative days chart.
    - **Accounting Traps**: Interactive Debt-Funded Buyback ROE distortion calculator (`pre_roe` vs. `post_roe`) warning against shrinking book equity and leverage inflation.

## 2026-12-06
- **Trading Execution Workspace Skill (`.agents/skills/trading-execution/`)**:
  - Added workspace skill `SKILL.md` covering pre-trade CI `±20` / Multiplier `-8..+8` / ATR 1% risk sizing checks, verified pre-trade confirmation, 5-invariant double-entry reconciliation, and Companion/ML training prep.
  - Added `references/accounting_invariants.md` (exact formulas, LONG↔SHORT flip table, 31-field training schema) and standalone verifier `scripts/audit_trade_log.py`.
- **Double-Entry Financial Execution Audit & Verified Pre-Trade Confirmation (`src/paper_account.rs`, `src/dialogs.rs`, `src/main.rs`)**:
  - Upgraded `PaperAccount` cash arithmetic to exact micro-dollar precision (`$1 = 1,000,000` micro-dollars), tracked `net_deposits` and `realized_pnl_total`, and protected encumbered short-sale proceeds from being withdrawn or spent on unrelated long purchases (`free_cash`, `withdrawable_cash`, `max_buy_qty`).
  - Added `PaperAccount::reconcile` (`AccountAudit`) independently verifying 5 double-entry invariants (Cash Conservation, Realized P&L Conservation, Fundamental Equity Identity, Position Replay Integrity, and Non-Negative Finite Cash) with **atomic rollback** on every trade, deposit, and withdrawal.
  - Added exact dry-run `PaperAccount::preview_order` (`OrderPreview`) powering the **Confirm Verified Execution** modal (enabled by default via `Confirm Trades Before Executing`, with simulator ticks frozen while reviewing), live **Ledger Audit: Verified ✓ (Δ$0.0000)** badge, verified execution receipts, and per-trade `✓` audit tooltips.
- **Automatic Trade Execution Training Log (`src/trade_logger.rs`, `src/paper_account.rs`, `src/companion.rs`, `src/main.rs`)**:
  - Automatically appends every executed Simulator trade (`BUY`, `SELL`, `SHORT`, `COVER`, `SELL/SHORT`, `COVER/BUY`) to `.trade_training_log.jsonl` (gitignored) with full indicator feature state (`trend`, `ci`, `multiplier`, `sig_mult`, `sma_20`, `atr_14`, `support_30`, `resistance_30`, `rsi`), Companion & API signals, position transitions, and exact `realized_pnl`.
  - Added the **Trade Training Log** sidebar panel with an `Auto-Log Trades` toggle, live `Logged` / `Closed` / `Win %` / `Realized P&L` metrics, one-click `Export CSV` (`.trade_training_log.csv`), reward-weighted `Train Companion` offline Q-table replay, `Clear Log`, and color-coded realized P&L badges on `Recent Trades`.
- **Full Long/Short Paper Accounting & Subplot Y-Axis Values (`src/paper_account.rs`, `src/quant_lab.rs`, `src/main.rs`)**:
  - Upgraded `PaperAccount` to signed `shares: i64` with accurate short-sale proceeds accounting so short positions profit when prices fall and lose when prices rise, with `SHORT`/`COVER`/`Close` controls, short ATR trailing stops above price, and live Long/Short unrealized P&L in the Portfolio tab.
  - Added explicit Y-axis ticks, labels, live value callouts, hover coordinates, and aligned `.y_axis_min_width(48.0)` across the Price, CI (`±20` steps), Multiplier (`-8, -4, 0, +4, +8`), and Equity subplots.
- **Desktop Trading UX Upgrades (`src/paper_account.rs`, `src/dialogs.rs`, `src/main.rs`, `src/replay.rs`)**:
  - **Persistent Multi-Symbol Paper Account**: Replaced single-symbol `Portfolio` with `PaperAccount` (`BTreeMap<String, PaperPosition>`, multi-symbol trade log, `.paper_account.json` save/load/auto-load, clickable local holdings list). Switching tickers preserves open positions.
  - **Custom Order Ticket & Quick Sizing**: Added arbitrary `Qty` input, live **Max Affordable** and estimated order value readouts, quick-size presets (`1% Risk`, `10`, `25%`, `50%`, `Max`), and an API Paper Order confirmation modal when `Sync Orders to API` is checked.
  - **Cash Funding & Starting Capital**: Added `+Deposit` / `-Withdraw` cash controls and customizable starting capital on account reset.
  - **Quick Symbol Jump & Period High/Low**: Added a Simulator top-bar ticker jump box (`Ticker...` + Enter/`Go`) and zero-lookahead Period Low / High readout.
  - **In-Memory API Key & `?` Quick Help Modals**: Added a top-bar `API Key / Login` dialog for configuring API keys, custom URLs, & credentials strictly in memory (never written to disk), plus a `?` Quick Help & Indicator Legend modal.
- **CI `±20` Regime Lines & Multiplier (`-8` to `+8`) vs. Separate `Mult Sig` (`±1`)**:
  - Added horizontal **`+20` (Bullish)** and **`-20` (Bearish)** threshold lines on the **CI Value** subplot (`-20..+20` = Congested) and aligned `TrendRegime::from_ci`, synthetic CI scaling, and Companion Agent state bucketing to the `±20` thresholds.
  - Separated composite **`multiplier` (`-8` to `+8`)** from directional **`sig_mult` (`Mult Sig`, `-1`/`0`/`+1`)** across `PriceBar`, `analytics.rs`, the Simulator sidebar (`CI` / `Mult` / `Sig`), and the Multiplier subplot (`-8..+8` line + `±1` `Mult Sig` overlay & `^`/`v` markers).
- **REST API Integration & Switchable Profiles (`src/config.rs`, `src/models.rs`, `src/provider.rs`, `src/client.rs`, `src/quant_lab.rs`, `src/main.rs`)**:
  - Added `ApiProfile` (`OfflineMock`, `Official`) configurable via `QUANT_API_PROFILE` in `.env` and switchable live from the top-right UI dropdown alongside custom `QUANT_API_BASE_URL` / `QUANT_PATH_*` overrides.
  - Updated `API_CONTRACT.md` and `.env.example` with Official API configuration and schemas for core and extended endpoints.
  - Added flexible REST JSON aliases (`close`, `quality`, `sup`/`res`, `ci_signal`, `cash_balance`, `totalValue`/`nav`, fractional/short `shares: f64`) and automatic oldest-first history normalization + OHLC fallback.
  - Added **Portfolio** tab (balances, long/short exposure, clickable open positions, institutional tearsheet KPIs, and rebalance preview) and **Quant Lab** tab (**Macro & Breadth** waves, **VaR Monte Carlo** fan chart, **Efficient Frontier**, **Fama-French 5-Factor**, **Kelly Criterion**, **Multi-Window Sweep**, **L2 Orderbook Depth**, and **Implied Volatility Surface**), plus **Symbol Intel** and AI narrative analysis in the Simulator sidebar.
- **Lesson 8 — 5-Pillar Financial Ratios Upgrade (`src/lessons.rs`)**: Expanded Lesson 8 with all 5 CFI categories (`Liquidity`, `Leverage`, `Efficiency`, `Profitability`, `Market Value` — including `Current/Quick/Cash Ratio`, `D/E`, `Interest Coverage`, `Asset/Inventory Turnover`, `Gross/Operating Margin`, `ROA`, `ROE`, `BVPS`, `P/B`, `P/E`, `PEG`, `EV/EBITDA`, and `Net Debt/EBITDA`), pillar filter tabs, and collapsed `Source` credit.
- **Lesson 8 — Financial Ratios (`src/lessons.rs`)**: Added interactive valuation & balance-sheet analyzer covering `Market Cap`, `Enterprise Value (EV)`, `P/E`, `PEG`, `EV/EBITDA`, `EBITDA Margin %`, `Net Debt / EBITDA`, 4 company archetypes, multiples sensitivity chart, and 5-year debt-paydown projection.
- **Learning Companion Agent (`src/companion.rs`)**: Added a built-in pure-Rust online Q-learning companion that observes `Trend`, `CI`, `Multiplier`, step returns, and manual user trades, displays live `BUY`/`HOLD`/`SELL` suggestions + Q-values, plots `Companion Equity` alongside `Portfolio Equity`, and supports saving/loading `.companion_memory.json` (gitignored).
- **Lesson Attribution**: Added video source credits in `README.md` (`Lesson Sources & Inspiration`) and collapsed `Source` links inside the `Market Lessons` sidebar for Lessons 4 and 7.
- **Lesson 7 — Launching a Hedge Fund ($0 → $1B) (`src/lessons.rs`)**: Added interactive 6-stage hedge fund scaling simulator (`$500K` seed through `$1B` pension allocation) with live management/performance fee & High-Water Mark breakeven math, `$50M` Prime / `$110M` SEC RIA milestones, and Year 3 Q3 drawdown survival trajectory.
- **Lesson 6 — Options, Greeks & Beta (`src/lessons.rs`)**: Added interactive Black-Scholes option pricing, live `Delta`, `Gamma`, `Theta`, `Vega`, `Rho`, and `Beta` summary table, `Value Today vs. Expiration` chart, and a 4-tab Greek/Beta curve explorer (`Delta & Gamma`, `Theta Time Decay`, `Vega Vol Curve`, `Beta Market Shock`).
- **Lesson 5 — Risk Parity Hedge Fund (`src/lessons.rs`)**: Added an interactive 4-step Risk Parity module teaching uncorrelated asset buckets, inverse-volatility (`1 / vol`) weighting, target-volatility leverage scaling, and macro regime stress testing (`Risk Parity` vs. `60/40` vs. `100% Equities`).
- **Lesson 4 — Wall Street Trading Desk Ladder (`src/lessons.rs`)**: Added interactive 7-floor career simulation (`Summer Intern` through `Partner`) showing the trading-vs-management paradox, Risk Limit & blow-up simulator (`95%` warning & cut-at-limit vs. unchecked losses), and 2000→2026 trader-to-engineer staffing shift.
- **Mean-Reverting Synthetic Ticks & Rolling Window**: Replaced exponential `+0.0004` per-tick drift in `Synthetic Tick` mode with mean-reverting dynamics around each symbol's baseline price and capped the synthetic buffer at 500 bars (`MAX_SYNTHETIC_BARS`) with monotonic `tick_offset` X-coordinates.
- **REST Response Compatibility**: Added `ArrayOrData<T>` decoding in `RestApiProvider` for `{ "data": [...] }` responses (matching `API_CONTRACT.md`) and generic `q_values` / `close_price` aliases on `ModelPrediction`.

## 2026-12-05 (Latest)
- **CI Value & Signal Multiplier Subplots**: Added two X-axis/cursor-linked subplots below the main price chart (`CI Value` and `Signal Multiplier`), sidebar toggles, live `CI` / `Mult` readouts, optional `ci`/`multiplier` fields on `PriceBar`, and `^` (green, `> 0`) / `v` (red, `< 0`) change markers on the Multiplier subplot.
- **Candlestick / Line / Both Chart Switcher**: Defaulted the Simulator price chart to **Candlestick** (`egui_plot::BoxPlot`) with OHLC hover tooltips and added a 3-way `Candlestick | Line | Both` toggle in both the chart header and Simulation Settings.
- **Synthetic OHLC Bars**: Added `synthetic_bars` with simulated high/low wicks so candlesticks and ATR calculations work in `Synthetic Tick` mode as well as `Historical Replay`.
- **Documentation Sync**: Updated `README.md`, `API_CONTRACT.md`, and `PROJECT_STATUS.md` for Candlestick/Line/Both views, 3-state Trend fills, CI/Multiplier subplots, and `QUANT_PATH_PAPER_ORDER`.

## 2026-12-05
- **Trend Area Fill & Color-Coded Trend Column** (`eabaf0c`):
  - Added `TrendRegime` (`Bullish`, `Congested`, `Bearish`) classification and label parsing in `src/analytics.rs`.
  - Added green/yellow/red area fill beneath the Simulator price plot, a sidebar `Trend:` badge, and color-coded `Trend` cells in the Screener table.
- **Open-Source API Contract** (`6a70ad7`):
  - Added `API_CONTRACT.md` and linked it from `README.md`.
- **Core Modules, Screener, Replay & Analytics** (`8208c7d`):
  - Added `serde` JSON DTOs (`src/models.rs`), `.env.example`, and `.gitignore` env rules.
  - Added `ReplayStream` (`src/replay.rs`), quantitative helpers (`src/analytics.rs`), env config (`src/config.rs`), `OfflineMockProvider` + `RestApiProvider` (`src/provider.rs`), and non-blocking `ApiWorker` (`src/client.rs`).
  - Wired the `Screener` tab, `Historical Replay` mode, `Model Signal` card, `SMA (20)` / `ATR` overlays, `Max Drawdown %`, `1% Risk Sizing`, and dismissible API status/error banners into `src/main.rs`.
- **Initial Release** (`6e1e1ed`):
  - Initial `eframe` + `egui_plot` Simulator and interactive Market Lessons (`src/lessons.rs`).
