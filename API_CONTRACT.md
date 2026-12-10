# REST API Contract (`quant-visualizer`)

`quant-visualizer` runs in **Offline Mock Mode** out of the box with **0 outbound network requests**. To stream end-of-day (EOD) market history, daily signals, target allocations, and tearsheets from the **QuantInvests Official Data API** (`https://quant-api.quantinvests.com`), sign up for a free account at [https://app.quantinvests.com/welcome](https://app.quantinvests.com/welcome) and copy your `qi_...` key from [https://app.quantinvests.com/settings](https://app.quantinvests.com/settings).

- **Via `.env`:** Copy [`.env.example`](.env.example) to `.env` and set `QUANT_API_PROFILE=official` + `QUANT_API_KEY=qi_your_api_key_here` (and optionally `QUANT_API_BASE_URL` for a custom server), or leave unset for Offline Mock Mode.
- **At Runtime (Desktop UI):** Open the **Settings** tab to click all onboarding/BYO links directly, edit any `.env.example` variable or route override, apply strictly in memory, or explicitly save/copy a local gitignored `.env` file. You can also use the top-right **API Profile selector** (`Official API` / `Offline Mock`), **Get API Key**, or the quick **API Key / Login** modal.

> [!NOTE]
> **Educational & Simulation Disclaimer / Market Data Scope:** `quant-visualizer` and compatible API feeds are strictly for **educational, quantitative research, and local paper-simulation use only** and do **not** constitute investment or financial advice. Authoritative signals and target weights run nightly post-close on **public end-of-day (EOD) closing market prices** (enriched historical API data starts May/June 2025 across 44 tracked symbols). `/api/v1/live/signal/{symbol}` is a display-only intraday preview backed by a free single-exchange (IEX) feed — not real-time execution or consolidated SIP data. Paper trading runs 100% locally inside `quant-visualizer`.

---

## Configuration (`.env`)

Copy [`.env.example`](.env.example) to `.env` (`.env` is gitignored), or fill out all options directly in the in-app **Settings** tab (which also supports **Apply Settings (In-Memory)**, **Save to `.env` & Apply**, **Copy `.env` Snippet**, and **Reload from `.env`**).

| Variable | Default | Description |
| :--- | :--- | :--- |
| `QUANT_API_PROFILE` | `offline` *(when URL unset)* | Active backend profile: `offline` or `official`. |
| `QUANT_API_BASE_URL` | *(unset)* | Optional custom base URL override. Leave unset (with no profile) for Offline Mock Mode. |
| `QUANT_OFFICIAL_API_BASE_URL` | `https://quant-api.quantinvests.com` | Base URL used when switching to `Official API` in the UI. |
| `QUANT_API_SIGNUP_URL` | `https://app.quantinvests.com/welcome` | URL for new-user account creation. |
| `QUANT_API_SETTINGS_URL` | `https://app.quantinvests.com/settings` | URL for copying/rotating your `qi_...` key. |
| `QUANT_API_PRICING_URL` | `https://app.quantinvests.com/pricing#data-api` | URL for Data API plans and quotas. |
| `QUANT_API_KEY` | *(empty)* | API key sent in the `X-API-KEY` header (`qi_your_api_key_here`). Also reads `QUANTINVESTS_API_KEY` as a fallback alias. |
| `QUANT_API_TOKEN` | *(empty)* | Optional pre-issued JWT sent as `Authorization: Bearer <token>`. |
| `QUANT_API_USERNAME` | *(empty)* | Optional username sent to `QUANT_PATH_LOGIN` (`POST`). |
| `QUANT_API_PASSWORD` | *(empty)* | Optional password sent to `QUANT_PATH_LOGIN` (`POST`). |
| `QUANT_BYO_HISTORY_PROVIDER` | `none` | Optional third-party OHLCV history feed (`none`, `tiingo`, `massive`/`polygon`). Uses 0 QuantInvests calls. |
| `QUANT_BYO_HISTORY_KEY` | *(empty)* | Optional BYO API key for Tiingo or Massive/Polygon (also reads `TIINGO_API_KEY`, `MASSIVE_API_KEY`, `POLYGON_API_KEY`). |

### Required & Optional Headers
- `X-API-KEY: qi_...` — Sent on Official Data API requests when `QUANT_API_KEY` (or `QUANTINVESTS_API_KEY`) is configured.
- `X-QI-Client: quant-visualizer` — Sent on Official API calls for coarse client attribution (zero PII).
- `User-Agent: quant-visualizer/<version>` — Explicit HTTP client User-Agent sent on every request.

---

## Official Data API Endpoints (`https://quant-api.quantinvests.com`)

| Purpose | Env Var | Default Path | Free Trial (`25/day`) | Paid Tiers (`STARTER`–`FIRM`) |
| :--- | :--- | :--- | :--- | :--- |
| **Top Screener Signals** | `QUANT_PATH_SCREENER` | `GET /api/v1/screener/signals` | Allowed (`data[]`) | Allowed (`data[]`) |
| **Daily Target Weights** | `QUANT_PATH_TARGETS` | `GET /api/v1/signals/targets` | Top 5 (`targets[]`, `truncated: true`, `full_universe_count`) | All 44 targets (`targets[]`) |
| **Symbol History (May/June 2025+)** | `QUANT_PATH_HISTORY` | `GET /api/v1/data/historical/{symbol}?days_back=90` | Clamped to **14 days** (`X-QI-History-Limit-Days: 14`; columnar `multiplier` + `regime`) | Full depth |
| **Market Breadth (NYSE A/D counts)** | `QUANT_PATH_BREADTH` | `GET /api/v1/data/breadth` | Clamped to **14 days** (`history[]`, `latest`, `count`) | Full depth |
| **Intraday Preview (Display-Only)** | `QUANT_PATH_PREDICT` | `GET /api/v1/live/signal/{symbol}` | Metered (`available: false` + `reason` after-hours) | Metered |
| **Read-Only Portfolio Tearsheet** | `QUANT_PATH_TEARSHEET` | `GET /api/v1/portfolio/tearsheet` | Allowed with key (`401` without key; supports string `%` metrics & `equity_curve`) | Allowed |
| **Opt-In Trade Sample** | `QUANT_PATH_TELEMETRY_SAMPLE` | `POST /api/telemetry/trade-sample` | Opt-in only (`false` by default) | Opt-in only |

- **Smart EOD Cache:** `RestApiProvider` and `ByoHistoryClient` cache EOD endpoints locally in memory for **45 minutes** (until explicit **Refresh**) so tab switches and chart interactions never burn daily quotas.
- **Quota & Error Handling:** Reads `X-RateLimit-Limit`, `X-RateLimit-Remaining`, `X-RateLimit-Reset`, and `X-QI-History-Limit-Days`, stops auto-retrying on `HTTP 429`, surfaces tracked symbols on `HTTP 404`, and provides clean prompts on `HTTP 401`/`403`.
- **Local Paper Execution:** Paper trading runs 100% locally in `PaperAccount`; `QUANT_PATH_PAPER_ORDER` is empty by default.

---

## Local CSV Import & Optional BYO Historical Feeds (0 QuantInvests Calls)

- **Local CSV / TSV Importer (`Load CSV` or Drag & Drop):**
  - Accepts `,`, `\t`, or `;` delimited OHLCV files with required `date`/`timestamp` and `close` columns plus optional `open`, `high`, `low`, `adj close`, `volume`, `ci`, `multiplier`, `sig_mult`, `trend`, and `symbol` columns.
  - Performs an in-memory structural & accuracy audit before loading into **Historical Replay**: normalizes dates (`YYYY-MM-DD`, ISO-8601, `MM/DD/YYYY`), sorts oldest-first, deduplicates repeated dates, skips malformed/non-positive rows, scales `O/H/L/C` proportionally when `Adj Close` reflects splits/dividends (toggleable), repairs inverted `High/Low` bounds, and warns on `>40%` jumps or `>7`-day gaps.
- **BYO Historical OHLCV Key (`Disabled` by default):**
  - **Tiingo** ([get token](https://www.tiingo.com/account/api/token)): `GET https://api.tiingo.com/tiingo/daily/{symbol}/prices?startDate={YYYY-MM-DD}&format=json` with `Authorization: Token <key>` (prefers split/dividend-adjusted `adjOpen`/`adjHigh`/`adjLow`/`adjClose`/`adjVolume`).
  - **Massive / Polygon.io** ([get key](https://massive.com/dashboard/keys)): `GET https://api.massive.com/v2/aggs/ticker/{symbol}/range/1/day/{from}/{to}?adjusted=true&sort=asc&limit=5000` with `Authorization: Bearer <key>`.
  - Supplies raw daily OHLCV bars only (`0` calls to QuantInvests; subject to your provider's personal-use terms). Proprietary **CI**, **Multiplier (`-8..+8`)**, **Screener**, **Targets**, and **Tearsheets** require the **Official API**.

---

## Strict Opt-In Telemetry Contract (`POST /api/telemetry/trade-sample`)

Disabled (`false`) by default. When explicitly enabled in **Trade Training Log**, closing a trade sends at most 1 request per 5 seconds containing **only** these 9 fields (`extra="forbid"`, zero PII/balances/tickers/paths):

```json
{
  "trend": "BULLISH",
  "ci": 1.25,
  "multiplier": 2.5,
  "sig_mult": 1.0,
  "rsi": 57.8,
  "action": "BUY",
  "return_pct": 3.14,
  "companion_action": "HOLD",
  "app_version": "0.1.0"
}
```

- `trend`: `"BULLISH" | "BEARISH" | "NEUTRAL" | "UP" | "DOWN" | "SIDEWAYS"`
- `ci`: finite float in `[-100.0, 100.0]`
- `multiplier`: finite float in `[-20.0, 20.0]`
- `sig_mult`: finite float in `[-10.0, 10.0]`
- `rsi`: optional finite float in `[0.0, 100.0]`
- `action`: `"BUY" | "SELL" | "SHORT" | "COVER" | "HOLD" | "EXIT"`
- `return_pct`: finite float in `[-100.0, 1000.0]`
- `companion_action`: optional `"BUY" | "SELL" | "SHORT" | "COVER" | "HOLD" | "EXIT" | "SKIP" | "NONE"`
- `app_version`: `^[0-9A-Za-z][0-9A-Za-z._-]{0,23}$`
