## Summary
<!-- Briefly explain what this PR changes and why. -->

## Type of Change
- [ ] Bug fix
- [ ] New visualization / Market Lesson / Quant Lab module
- [ ] Paper accounting / replay / CSV importer improvement
- [ ] Documentation / build / CI

## Contributor Checklist
- [ ] **Offline-First:** Core app runs cleanly in Offline Mock mode with `0` outbound network calls.
- [ ] **Double-Entry Integrity:** All 5 ledger invariants in `src/paper_account.rs` pass (`cargo test`).
- [ ] **Educational Scope:** Copy and features remain strictly educational/research/local paper simulation (no live brokerage order execution).
- [ ] **Permissive License:** Any new crate uses an MIT-compatible license (`MIT`, `Apache-2.0`, `BSD`, `ISC`, `Zlib`).
- [ ] **No Secrets:** No `.env`, API keys, or local `.paper_account.json` / `.trade_training_log.*` files included.
- [ ] **Local Checks Passed:**
  - `cargo fmt --check`
  - `cargo clippy --all-targets -- -D warnings`
  - `cargo test`
