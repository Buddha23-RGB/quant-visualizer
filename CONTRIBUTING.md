# Contributing to `quant-visualizer`

Thank you for helping improve `quant-visualizer`! We welcome bug reports, UI polish, quantitative visualizations, Market Lessons, and execution/accounting improvements under the **MIT License**.

---

## Scope & Core Principles

1. **Offline-First & Zero Telemetry Default:**
   - Every core feature (Simulator, Candlestick/Indicator charts, Paper Account, Companion RL, Market Lessons, and Quant Lab mock views) must work cleanly in **Offline Mock** mode with **0 outbound network calls**.
2. **Double-Entry Accounting Integrity:**
   - Any changes to `src/paper_account.rs` must preserve all 5 double-entry invariants (`AUDIT_TOLERANCE = $0.0001`), micro-dollar cash precision, encumbered short-proceeds protection, and exact `preview_order` equivalence.
3. **Educational & Simulation Scope:**
   - Keep UI copy, lessons, and docs strictly educational/research-oriented. Do not add automated live brokerage execution or misleading performance compliance claims.
4. **MIT-Compatible Dependencies Only:**
   - All new crates must use permissive MIT-compatible licenses (`MIT`, `Apache-2.0`, `BSD`, `ISC`, `Zlib`). Avoid GPL/AGPL or commercial-licensed dependencies.

---

## Development & Pre-PR Checks

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

1. Fork the repository and create a focused branch from `main` / `master`.
2. Add unit tests for new math, ledger, serialization, or simulation logic.
3. Never commit `.env`, `.paper_account.json`, `.companion_memory.json`, `.trade_training_log.jsonl`, or `.trade_training_log.csv`.
4. Open a concise PR describing what changed, why, and how it was tested.
