# Privacy Policy (`quant-visualizer`)

`quant-visualizer` is designed around **zero silent telemetry** and full user control.

---

## 1. Default Offline Mock Mode (Zero Network Traffic)

When running in the default **Offline Mock** profile (`ApiProfile::OfflineMock`) with BYO History disabled:
- `quant-visualizer` makes **0 outbound network requests** — no update pings, no analytics, no remote font/CDN loads, and no background polling.
- **Local CSV / TSV Historical Import** (`Load CSV` / drag & drop) processes your files 100% locally in memory with **0 uploads or network traffic**.
- Local state files (`.paper_account.json`, `.companion_memory.json`, `.trade_training_log.jsonl`, `.trade_training_log.csv`) stay strictly on your machine and are excluded from git via `.gitignore`.

---

## 1B. Optional BYO Historical Key Mode (`Tiingo` / `Massive`)

When you explicitly select **Tiingo** or **Massive / Polygon.io** under **BYO Historical OHLCV Key** (disabled by default):
- Requests for Historical Replay daily OHLCV bars go directly from your machine to `api.tiingo.com` (`Authorization: Token ...`) or `api.massive.com` (`Authorization: Bearer ...`) using your own personal key.
- QuantInvests servers receive **0 calls/pings** for these historical lookups, and responses are cached in memory for 45 minutes.
- Your BYO key stays strictly in memory when applied via **API Key / Login** or **Settings -> Apply Settings (In-Memory)** (and is only written to your local gitignored `.env` if you explicitly click **Save to `.env` & Apply** or edit `.env` manually). Usage is subject to your chosen provider's privacy and personal-use terms.

---

## 2. Official API Mode (`https://quant-api.quantinvests.com`)

When you explicitly switch to **Official API** and enter an API key (`X-API-KEY`):
- **In-Memory Credentials (Default) & Explicit Local `.env` Save:** API keys, tokens, and optional login fields entered in **API Key / Login** or applied via **Settings -> Apply Settings (In-Memory)** stay strictly in memory for your active session and are never written to disk. The **Settings** tab also provides an explicit opt-in **Save to `.env` & Apply** button if you want to persist your settings locally in the gitignored `.env` file (never written automatically; `.env` previews mask secrets by default).
- **Headers Sent:** Requests send `X-API-KEY`, optional `Authorization: Bearer`, and `X-QI-Client: quant-visualizer`.
- **Server-Side API Logs:** The QuantInvests Data API records standard, non-PII gateway operational metadata (timestamp, normalized route, symbol, HTTP status, latency, tier, hashed key prefix, and `X-QI-Client`) to enforce rate limits and monitor reliability. Raw API keys and client IP addresses are not stored in API usage analytics.
- **Local Caching:** End-of-day (EOD) API responses are cached in memory for up to 45 minutes to protect your daily call quota (`25 calls/day` on Free Trial).

---

## 3. Optional Opt-In Trade Sample Sharing

In the **Trade Training Log** sidebar panel, **`Share Anonymized Outcomes (Opt-In)` is unchecked (`false`) by default**.

When you explicitly enable it, closing a simulated trade sends at most 1 request per 5 seconds to `POST https://quant-api.quantinvests.com/api/telemetry/trade-sample` containing **only** the following 9 fields (click **View JSON** in the UI to inspect the exact payload before sending):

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

- **Never included:** Cash balances, portfolio equity, share quantities, ticker symbols, file paths, usernames, emails, or API keys.
- Any unrecognized field is strictly rejected (`HTTP 422`) by the API schema.
