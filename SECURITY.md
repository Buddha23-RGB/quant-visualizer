# Security Policy (`quant-visualizer`)

## Supported Versions

Security fixes apply to the latest commit on the default branch and the latest tagged release.

---

## Credential & Data Handling

- `quant-visualizer` keeps all credentials (`X-API-KEY`, JWT tokens, optional usernames/passwords, and optional BYO **Tiingo** / **Massive** historical keys) strictly in memory when applied via **API Key / Login** or **Settings -> Apply Settings (In-Memory)**. Disk persistence only occurs if you explicitly click **Save to `.env` & Apply** in the **Settings** tab (writing to the local gitignored `.env` file); secrets remain masked in the UI and `.env` preview unless you toggle **Show secrets**.
- Local `.env` configuration files and runtime trading logs (`.paper_account.json`, `.companion_memory.json`, `.trade_training_log.jsonl`, `.trade_training_log.csv`) are gitignored by default.
- Official API and BYO Historical requests use HTTPS (`https://quant-api.quantinvests.com`, `https://api.tiingo.com`, `https://api.massive.com`). The UI displays an explicit warning if a user configures a plaintext `http://` custom URL.
- **Offline Mock** and **Local CSV / TSV Import** modes perform zero network I/O; CSV ingestion rejects non-positive/malformed rows and repairs OHLC bounds locally in memory.

---

## Reporting a Vulnerability

If you discover a security issue (such as credential leakage, path traversal, deserialization bugs, or unintended network behavior):

1. **Do not** open a public GitHub issue with exploit details.
2. Report privately via **GitHub Security Advisories** on the repository (`Security -> Advisories -> Report a vulnerability`), or contact the maintainer through the security contact listed on `https://quantinvests.com`.
3. Include steps to reproduce, affected files/versions, and any suggested mitigation. We aim to acknowledge reports promptly and coordinate disclosure once a fix is released.
