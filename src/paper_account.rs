use crate::models::SignalDirection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const DEFAULT_PAPER_ACCOUNT_PATH: &str = ".paper_account.json";

/// Micro-dollar scaling factor (`$1.00 = 1_000_000` micro-dollars) used to prevent
/// binary floating-point drift on cash additions and subtractions.
const MICROS_PER_DOLLAR: f64 = 1_000_000.0;

/// Maximum allowable discrepancy (`$0.0001`, 1/100th of a cent) for double-entry reconciliation.
pub const AUDIT_TOLERANCE: f64 = 1e-4;
/// Safe upper bound on a single share price (`$1,000,000,000`) to prevent integer overflow.
pub const MAX_PRICE_USD: f64 = 1_000_000_000.0;
/// Safe upper bound on cash / notional amounts (`$1,000,000,000,000`).
pub const MAX_CASH_USD: f64 = 1_000_000_000_000.0;
/// Safe upper bound on shares in a single order.
pub const MAX_SHARES_PER_ORDER: u32 = 100_000_000;
/// Maximum persisted `.paper_account.json` file size (`10 MiB`).
pub const MAX_ACCOUNT_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// Maximum persisted trade entries loaded from `.paper_account.json`.
pub const MAX_ACCOUNT_TRADES: usize = 100_000;

#[inline]
fn checked_to_micros(dollars: f64) -> Result<i128, String> {
    if !dollars.is_finite() || dollars.abs() > MAX_CASH_USD {
        return Err(format!(
            "Monetary amount out of safe range (max ${MAX_CASH_USD:.0})"
        ));
    }
    Ok((dollars * MICROS_PER_DOLLAR).round() as i128)
}

#[inline]
fn to_micros(dollars: f64) -> i128 {
    if !dollars.is_finite() {
        return 0;
    }
    (dollars.clamp(-MAX_CASH_USD, MAX_CASH_USD) * MICROS_PER_DOLLAR).round() as i128
}

#[inline]
fn from_micros(micros: i128) -> f64 {
    (micros as f64) / MICROS_PER_DOLLAR
}

#[inline]
fn round_micros(dollars: f64) -> f64 {
    from_micros(to_micros(dollars))
}

/// Single open position tracked in the local multi-symbol paper account.
///
/// `shares > 0` represents a **LONG** position; `shares < 0` represents a **SHORT** position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaperPosition {
    pub shares: i64,
    pub avg_cost: f64,
    #[serde(default)]
    pub last_price: f64,
}

/// Recorded execution in the local paper trade ledger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaperTradeEntry {
    #[serde(default)]
    pub seq_id: u64,
    pub symbol: String,
    pub tick: usize,
    pub action: String,
    pub qty: u32,
    pub price: f64,
    #[serde(default)]
    pub notional: f64,
    #[serde(default)]
    pub cash_before: f64,
    #[serde(default)]
    pub cash_after: f64,
    #[serde(default)]
    pub shares_before: i64,
    #[serde(default)]
    pub shares_after: i64,
    #[serde(default)]
    pub avg_cost_before: f64,
    #[serde(default)]
    pub avg_cost_after: f64,
    #[serde(default)]
    pub realized_pnl: f64,
    #[serde(default)]
    pub verified: bool,
}

/// Independent double-entry reconciliation report proving cash, realized P&L,
/// open positions, and total equity all agree with zero drift.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountAudit {
    pub ok: bool,
    pub cash_expected: f64,
    pub cash_actual: f64,
    pub cash_diff: f64,
    pub realized_pnl_expected: f64,
    pub realized_pnl_actual: f64,
    pub realized_pnl_diff: f64,
    pub equity_expected: f64,
    pub equity_actual: f64,
    pub equity_diff: f64,
    pub positions_match_replay: bool,
    pub max_discrepancy: f64,
    pub summary: String,
}

/// Exact pre-trade execution preview computed on a dry-run clone of the account
/// so confirmed numbers are guaranteed bit-for-bit identical to committed state.
#[derive(Debug, Clone, PartialEq)]
pub struct OrderPreview {
    pub symbol: String,
    pub side: SignalDirection,
    pub action: String,
    pub qty: u32,
    pub price: f64,
    pub notional: f64,
    pub cash_before: f64,
    pub cash_delta: f64,
    pub cash_after: f64,
    pub shares_before: i64,
    pub shares_after: i64,
    pub avg_cost_before: f64,
    pub avg_cost_after: f64,
    pub realized_pnl: f64,
    pub equity_before: f64,
    pub equity_after: f64,
    pub audit_ok: bool,
    pub audit_discrepancy: f64,
}

/// Detailed verified execution result returned by `PaperAccount::buy` and `PaperAccount::sell`.
#[derive(Debug, Clone, PartialEq)]
pub struct TradeOutcome {
    pub seq_id: u64,
    pub symbol: String,
    pub action: String,
    pub qty: u32,
    pub price: f64,
    pub notional: f64,
    pub cash_before: f64,
    pub cash_after: f64,
    pub shares_before: i64,
    pub shares_after: i64,
    pub avg_cost_before: f64,
    pub avg_cost_after: f64,
    pub realized_pnl: f64,
    pub equity_before: f64,
    pub equity_after: f64,
    pub audit: AccountAudit,
}

/// Persistent multi-symbol local paper trading account supporting both **LONG** and **SHORT**
/// positions, custom starting capital, cash deposits/withdrawals, JSON persistence,
/// and automatic double-entry reconciliation with atomic rollback protection.
///
/// Accounting invariants verified on every mutation:
/// 1. **Cash Conservation**: `starting_cash + net_deposits + sum(sell_proceeds) - sum(buy_costs) == cash`
/// 2. **Realized P&L Conservation**: `sum(trade.realized_pnl) == realized_pnl_total`
/// 3. **Equity Identity**: `starting_cash + net_deposits + realized_pnl_total + total_unrealized_pnl == total_equity`
/// 4. **Position Replay Integrity**: Replaying `trades` reproduces exact `shares` and `avg_cost` for every symbol
/// 5. **Encumbered Short Proceeds**: Short-sale proceeds cannot be withdrawn or spent to buy unrelated longs
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaperAccount {
    pub starting_cash: f64,
    #[serde(default)]
    pub net_deposits: f64,
    pub cash: f64,
    #[serde(default)]
    pub realized_pnl_total: f64,
    #[serde(default = "default_next_seq_id")]
    pub next_seq_id: u64,
    #[serde(default)]
    pub positions: BTreeMap<String, PaperPosition>,
    #[serde(default)]
    pub trades: Vec<PaperTradeEntry>,
}

fn default_next_seq_id() -> u64 {
    1
}

impl Default for PaperAccount {
    fn default() -> Self {
        Self::new(10_000.0)
    }
}

impl PaperAccount {
    pub fn new(starting_cash: f64) -> Self {
        let initial = round_micros(starting_cash.max(0.0));
        Self {
            starting_cash: initial,
            net_deposits: 0.0,
            cash: initial,
            realized_pnl_total: 0.0,
            next_seq_id: 1,
            positions: BTreeMap::new(),
            trades: Vec::new(),
        }
    }

    pub fn reset(&mut self, starting_cash: f64) {
        let initial = round_micros(starting_cash.max(0.0));
        self.starting_cash = initial;
        self.net_deposits = 0.0;
        self.cash = initial;
        self.realized_pnl_total = 0.0;
        self.next_seq_id = 1;
        self.positions.clear();
        self.trades.clear();
    }

    /// Deposits cash into the account and updates `net_deposits` atomically.
    pub fn deposit(&mut self, amount: f64) -> Result<(), String> {
        if !amount.is_finite() || amount <= 0.0 {
            return Err("Deposit amount must be positive".to_string());
        }
        let delta_micros = to_micros(amount);
        if delta_micros <= 0 {
            return Err("Deposit amount must be positive".to_string());
        }
        let snapshot = self.clone();
        self.cash = from_micros(to_micros(self.cash) + delta_micros);
        self.net_deposits = from_micros(to_micros(self.net_deposits) + delta_micros);

        let audit = self.reconcile("", 0.0);
        if !audit.ok {
            *self = snapshot;
            return Err(format!(
                "Deposit audit failed (rolled back): {}",
                audit.summary
            ));
        }
        Ok(())
    }

    /// Withdraws cash while respecting unencumbered cash / short-sale collateral.
    /// Equivalent to `withdraw_checked(amount, "", 0.0)` using stored position mark prices.
    #[cfg(test)]
    pub fn withdraw(&mut self, amount: f64) -> Result<(), String> {
        self.withdraw_checked(amount, "", 0.0)
    }

    /// Withdraws cash using live `active_symbol` / `active_price` for short-collateral verification.
    pub fn withdraw_checked(
        &mut self,
        amount: f64,
        active_symbol: &str,
        active_price: f64,
    ) -> Result<(), String> {
        if !amount.is_finite() || amount <= 0.0 {
            return Err("Withdrawal amount must be positive".to_string());
        }
        let delta_micros = to_micros(amount);
        if delta_micros <= 0 {
            return Err("Withdrawal amount must be positive".to_string());
        }
        let avail = self.withdrawable_cash(active_symbol, active_price);
        if delta_micros > to_micros(avail) {
            return Err(format!(
                "Insufficient withdrawable cash (${:.2} > ${:.2} unencumbered; short proceeds are reserved)",
                from_micros(delta_micros),
                avail
            ));
        }
        let snapshot = self.clone();
        self.cash = from_micros(to_micros(self.cash) - delta_micros);
        self.net_deposits = from_micros(to_micros(self.net_deposits) - delta_micros);

        let audit = self.reconcile(active_symbol, active_price);
        if !audit.ok {
            *self = snapshot;
            return Err(format!(
                "Withdrawal audit failed (rolled back): {}",
                audit.summary
            ));
        }
        Ok(())
    }

    pub fn update_mark_price(&mut self, symbol: &str, price: f64) {
        if price > 0.0
            && price.is_finite()
            && let Some(pos) = self.positions.get_mut(&symbol.to_uppercase())
        {
            pos.last_price = price;
        }
    }

    /// Signed share count (`> 0` long, `< 0` short, `0` flat).
    pub fn shares_of(&self, symbol: &str) -> i64 {
        self.positions
            .get(&symbol.to_uppercase())
            .map(|p| p.shares)
            .unwrap_or(0)
    }

    pub fn avg_cost_of(&self, symbol: &str) -> f64 {
        self.positions
            .get(&symbol.to_uppercase())
            .map(|p| p.avg_cost)
            .unwrap_or(0.0)
    }

    #[inline]
    fn mark_price_for(
        &self,
        sym: &str,
        pos: &PaperPosition,
        active_upper: &str,
        active_price: f64,
    ) -> f64 {
        if !active_upper.is_empty()
            && sym == active_upper
            && active_price > 0.0
            && active_price.is_finite()
        {
            active_price
        } else if pos.last_price > 0.0 && pos.last_price.is_finite() {
            pos.last_price
        } else {
            pos.avg_cost
        }
    }

    /// Total absolute market value of all open SHORT liabilities (`>= 0`).
    pub fn gross_short_liability(&self, active_symbol: &str, active_price: f64) -> f64 {
        let active_upper = active_symbol.to_uppercase();
        self.positions
            .iter()
            .filter(|(_, p)| p.shares < 0)
            .map(|(sym, p)| {
                let px = self.mark_price_for(sym, p, &active_upper, active_price);
                (p.shares.unsigned_abs() as f64) * px
            })
            .sum()
    }

    /// Unencumbered cash available for buying new longs (excludes short-sale proceeds
    /// reserved to buy back borrowed shares).
    pub fn free_cash(&self, active_symbol: &str, active_price: f64) -> f64 {
        let short_liab = self.gross_short_liability(active_symbol, active_price);
        round_micros((self.cash - short_liab).max(0.0))
    }

    /// Maximum cash safely withdrawable without dipping into short-sale proceeds or
    /// breaching 1x short equity collateral (`equity_after >= gross_short_liability`).
    pub fn withdrawable_cash(&self, active_symbol: &str, active_price: f64) -> f64 {
        let short_liab = self.gross_short_liability(active_symbol, active_price);
        let equity = self.total_equity(active_symbol, active_price);
        let free_by_equity = (equity - short_liab).max(0.0);
        let free_by_cash = (self.cash - short_liab).max(0.0);
        round_micros(free_by_equity.min(free_by_cash).max(0.0))
    }

    /// Maximum whole shares buyable at `price` using total cash (backwards-compatible helper).
    /// Prefer `max_buy_qty(symbol, price)` when short positions may be open.
    #[cfg(test)]
    pub fn max_affordable(&self, price: f64) -> u32 {
        self.max_buy_qty("", price)
    }

    /// Exact maximum whole shares buyable/coverable for `symbol` at `price`:
    /// - Covering an existing short on `symbol` can draw from total `cash` (releasing its liability 1:1).
    /// - Opening/adding a LONG position can only draw from unencumbered `free_cash` so
    ///   short-sale proceeds from other symbols are never spent on longs.
    pub fn max_buy_qty(&self, symbol: &str, price: f64) -> u32 {
        if !price.is_finite() || price <= 0.0 || self.cash <= 0.0 {
            return 0;
        }
        let sym_upper = symbol.to_uppercase();
        let prev_shares = if sym_upper.is_empty() {
            0
        } else {
            self.shares_of(&sym_upper)
        };

        let other_short_liab: f64 = self
            .positions
            .iter()
            .filter(|(s, p)| p.shares < 0 && *s != &sym_upper)
            .map(|(s, p)| {
                let px = self.mark_price_for(s, p, &sym_upper, price);
                (p.shares.unsigned_abs() as f64) * px
            })
            .sum();

        let price_micros = to_micros(price);
        if price_micros <= 0 {
            return 0;
        }
        let cash_micros = to_micros(self.cash);

        if prev_shares < 0 {
            let short_qty = prev_shares.unsigned_abs() as i128;
            let max_by_cash = (cash_micros / price_micros).max(0);
            if max_by_cash <= short_qty {
                return max_by_cash.min(u32::MAX as i128) as u32;
            }
            // Can cover full short; any extra shares going long must come from cash remaining
            // above other symbols' short liabilities.
            let cover_cost_micros = short_qty * price_micros;
            let rem_free_micros =
                (cash_micros - cover_cost_micros - to_micros(other_short_liab)).max(0);
            let extra_long = rem_free_micros / price_micros;
            (short_qty + extra_long).min(u32::MAX as i128) as u32
        } else {
            let free_micros = (cash_micros - to_micros(other_short_liab)).max(0);
            (free_micros / price_micros).min(u32::MAX as i128) as u32
        }
    }

    /// Maximum additional shares shortable at `price` under a 1x gross-exposure collateral cap.
    pub fn max_shortable(&self, active_symbol: &str, price: f64) -> u32 {
        if !price.is_finite() || price <= 0.0 {
            return 0;
        }
        let equity = self.total_equity(active_symbol, price);
        let gross_short = self.gross_short_liability(active_symbol, price);
        let remaining_cap = (equity - gross_short).max(0.0);
        let price_micros = to_micros(price);
        if price_micros <= 0 {
            return 0;
        }
        let qty = to_micros(remaining_cap) / price_micros;
        qty.clamp(0, u32::MAX as i128) as u32
    }

    /// Runs an exact dry-run preview on a clone of the account without mutating `self`.
    /// Guarantees that displayed cash delta, position transition, realized P&L, and equity
    /// match the actual execution bit-for-bit.
    pub fn preview_order(
        &self,
        symbol: &str,
        side: SignalDirection,
        qty: u32,
        price: f64,
    ) -> Result<OrderPreview, String> {
        let mut dry = self.clone();
        let outcome = match side {
            SignalDirection::Buy => dry.buy(symbol, qty, price, 0)?,
            SignalDirection::Sell => dry.sell(symbol, qty, price, 0)?,
            SignalDirection::Hold => return Err("Cannot preview HOLD order".to_string()),
        };
        Ok(OrderPreview {
            symbol: outcome.symbol,
            side,
            action: outcome.action,
            qty: outcome.qty,
            price: outcome.price,
            notional: outcome.notional,
            cash_before: outcome.cash_before,
            cash_delta: round_micros(outcome.cash_after - outcome.cash_before),
            cash_after: outcome.cash_after,
            shares_before: outcome.shares_before,
            shares_after: outcome.shares_after,
            avg_cost_before: outcome.avg_cost_before,
            avg_cost_after: outcome.avg_cost_after,
            realized_pnl: outcome.realized_pnl,
            equity_before: outcome.equity_before,
            equity_after: outcome.equity_after,
            audit_ok: outcome.audit.ok,
            audit_discrepancy: outcome.audit.max_discrepancy,
        })
    }

    /// Buys `qty` shares: covers an existing short first, then opens/adds to a long position.
    /// Performs exact micro-dollar cash subtraction and rolls back atomically if any
    /// double-entry reconciliation invariant fails.
    pub fn buy(
        &mut self,
        symbol: &str,
        qty: u32,
        price: f64,
        tick: usize,
    ) -> Result<TradeOutcome, String> {
        if qty == 0 || !price.is_finite() || price <= 0.0 {
            return Err("Order quantity and price must be positive".to_string());
        }
        if qty > MAX_SHARES_PER_ORDER {
            return Err(format!(
                "Order quantity exceeds maximum allowed ({MAX_SHARES_PER_ORDER} shares)"
            ));
        }
        if price > MAX_PRICE_USD {
            return Err(format!(
                "Order price exceeds maximum allowed (${MAX_PRICE_USD:.0})"
            ));
        }
        let sym = symbol.trim().to_uppercase();
        if sym.is_empty() {
            return Err("Symbol cannot be empty".to_string());
        }

        let price = round_micros(price);
        let price_micros = checked_to_micros(price)?;
        let cost_micros = i128::from(qty)
            .checked_mul(price_micros)
            .ok_or_else(|| "Order notional overflow".to_string())?;
        let cost = from_micros(cost_micros);
        if cost > MAX_CASH_USD {
            return Err("Order notional exceeds safe account limit".to_string());
        }
        let cash_micros_before = checked_to_micros(self.cash)?;

        let prev_shares = self.shares_of(&sym);
        let prev_avg = self.avg_cost_of(&sym);
        let q = i64::from(qty);
        let new_shares = prev_shares
            .checked_add(q)
            .ok_or_else(|| "Share count overflow".to_string())?;

        // Check total cash sufficiency first (covers can use short proceeds; cash never goes < 0)
        if cash_micros_before < cost_micros {
            return Err(format!(
                "Insufficient cash (${:.2} available < ${:.2} required)",
                self.cash, cost
            ));
        }

        // If opening/adding a long position, ensure short-sale proceeds from other symbols
        // remain reserved and are never spent to buy unrelated longs.
        if new_shares > 0 {
            let other_short_liab: f64 = self
                .positions
                .iter()
                .filter(|(s, p)| p.shares < 0 && *s != &sym)
                .map(|(s, p)| {
                    let px = self.mark_price_for(s, p, &sym, price);
                    (p.shares.unsigned_abs() as f64) * px
                })
                .sum();
            let cash_micros_after = cash_micros_before - cost_micros;
            if cash_micros_after < to_micros(other_short_liab) {
                let avail_for_long =
                    from_micros((cash_micros_before - to_micros(other_short_liab)).max(0));
                return Err(format!(
                    "Insufficient unencumbered cash for long (${:.2} free < ${:.2}; short proceeds are reserved)",
                    avail_for_long, cost
                ));
            }
        }

        let snapshot = self.clone();
        let cash_before = self.cash;
        let equity_before = self.total_equity(&sym, price);

        let action_label = if prev_shares < 0 && new_shares <= 0 {
            "COVER"
        } else if prev_shares < 0 && new_shares > 0 {
            "COVER/BUY"
        } else {
            "BUY"
        };

        // Realized P&L when covering part or all of a SHORT position:
        // (entry_short_price - cover_price) * covered_shares
        let realized_pnl = if prev_shares < 0 {
            let covered = q.min(prev_shares.abs()) as f64;
            (prev_avg - price) * covered
        } else {
            0.0
        };

        self.cash = from_micros(cash_micros_before - cost_micros);
        self.realized_pnl_total += realized_pnl;

        if new_shares == 0 {
            self.positions.remove(&sym);
        } else if prev_shares >= 0 {
            let entry = self.positions.entry(sym.clone()).or_insert(PaperPosition {
                shares: 0,
                avg_cost: 0.0,
                last_price: price,
            });
            let prev_total = entry.avg_cost * (entry.shares as f64);
            entry.shares = new_shares;
            entry.avg_cost = (prev_total + cost) / (entry.shares as f64);
            entry.last_price = price;
        } else if new_shares < 0 {
            // Partial short cover: remaining short retains original entry avg_cost
            if let Some(entry) = self.positions.get_mut(&sym) {
                entry.shares = new_shares;
                entry.last_price = price;
            }
        } else {
            // Flipped from SHORT to LONG: new long basis is exact execution price
            self.positions.insert(
                sym.clone(),
                PaperPosition {
                    shares: new_shares,
                    avg_cost: price,
                    last_price: price,
                },
            );
        }

        let avg_after = self.avg_cost_of(&sym);
        let seq_id = self.next_seq_id;
        self.next_seq_id = self.next_seq_id.saturating_add(1);
        let cash_after = self.cash;

        self.trades.push(PaperTradeEntry {
            seq_id,
            symbol: sym.clone(),
            tick,
            action: action_label.to_string(),
            qty,
            price,
            notional: cost,
            cash_before,
            cash_after,
            shares_before: prev_shares,
            shares_after: new_shares,
            avg_cost_before: prev_avg,
            avg_cost_after: avg_after,
            realized_pnl,
            verified: false,
        });

        let audit = self.reconcile(&sym, price);
        if !audit.ok {
            *self = snapshot;
            return Err(format!(
                "Execution accounting audit failed — rolled back safely: {}",
                audit.summary
            ));
        }
        if let Some(last) = self.trades.last_mut() {
            last.verified = true;
        }

        let equity_after = self.total_equity(&sym, price);

        Ok(TradeOutcome {
            seq_id,
            symbol: sym,
            action: action_label.to_string(),
            qty,
            price,
            notional: cost,
            cash_before,
            cash_after,
            shares_before: prev_shares,
            shares_after: new_shares,
            avg_cost_before: prev_avg,
            avg_cost_after: avg_after,
            realized_pnl,
            equity_before,
            equity_after,
            audit,
        })
    }

    /// Sells `qty` shares: closes an existing long first, then opens/adds to a SHORT position.
    /// Performs exact micro-dollar cash addition and rolls back atomically if any
    /// double-entry reconciliation invariant fails.
    pub fn sell(
        &mut self,
        symbol: &str,
        qty: u32,
        price: f64,
        tick: usize,
    ) -> Result<TradeOutcome, String> {
        if qty == 0 || !price.is_finite() || price <= 0.0 {
            return Err("Order quantity and price must be positive".to_string());
        }
        if qty > MAX_SHARES_PER_ORDER {
            return Err(format!(
                "Order quantity exceeds maximum allowed ({MAX_SHARES_PER_ORDER} shares)"
            ));
        }
        if price > MAX_PRICE_USD {
            return Err(format!(
                "Order price exceeds maximum allowed (${MAX_PRICE_USD:.0})"
            ));
        }
        let sym = symbol.trim().to_uppercase();
        if sym.is_empty() {
            return Err("Symbol cannot be empty".to_string());
        }

        let price = round_micros(price);
        let price_micros = checked_to_micros(price)?;
        let checked_proceeds_micros = i128::from(qty)
            .checked_mul(price_micros)
            .ok_or_else(|| "Order proceeds overflow".to_string())?;
        let cash_micros_before = checked_to_micros(self.cash)?;
        let cash_micros_after_sell = cash_micros_before
            .checked_add(checked_proceeds_micros)
            .ok_or_else(|| "Account cash overflow".to_string())?;
        if from_micros(cash_micros_after_sell) > MAX_CASH_USD {
            return Err("Order proceeds exceed safe account cash limit".to_string());
        }
        let prev_shares = self.shares_of(&sym);
        let prev_avg = self.avg_cost_of(&sym);
        let q = i64::from(qty);
        let new_shares = prev_shares
            .checked_sub(q)
            .ok_or_else(|| "Share count overflow".to_string())?;

        let added_short = if new_shares < 0 {
            (new_shares.abs() - (-prev_shares).max(0)).max(0) as u32
        } else {
            0
        };
        if added_short > 0 {
            let max_s = self.max_shortable(&sym, price);
            if added_short > max_s {
                return Err(format!(
                    "Short margin limit exceeded for {sym} (requested {added_short} sh, max shortable {max_s} sh)"
                ));
            }
        }

        let snapshot = self.clone();
        let cash_before = self.cash;
        let equity_before = self.total_equity(&sym, price);

        let action_label = if prev_shares <= 0 {
            "SHORT"
        } else if new_shares < 0 {
            "SELL/SHORT"
        } else {
            "SELL"
        };

        // Realized P&L when selling part or all of a LONG position:
        // (sell_price - avg_buy_price) * sold_shares
        let realized_pnl = if prev_shares > 0 {
            let sold = q.min(prev_shares) as f64;
            (price - prev_avg) * sold
        } else {
            0.0
        };

        let proceeds_micros = checked_proceeds_micros;
        let proceeds = from_micros(proceeds_micros);
        self.cash = from_micros(cash_micros_after_sell);
        self.realized_pnl_total += realized_pnl;

        if new_shares == 0 {
            self.positions.remove(&sym);
        } else if prev_shares <= 0 {
            let entry = self.positions.entry(sym.clone()).or_insert(PaperPosition {
                shares: 0,
                avg_cost: 0.0,
                last_price: price,
            });
            let prev_abs = entry.shares.unsigned_abs() as f64;
            let new_abs = new_shares.unsigned_abs() as f64;
            let prev_notional = entry.avg_cost * prev_abs;
            entry.shares = new_shares;
            entry.avg_cost = (prev_notional + proceeds) / new_abs;
            entry.last_price = price;
        } else if new_shares > 0 {
            // Partial long sale: remaining long retains original avg_cost
            if let Some(entry) = self.positions.get_mut(&sym) {
                entry.shares = new_shares;
                entry.last_price = price;
            }
        } else {
            // Flipped from LONG to SHORT: new short basis is exact execution price
            self.positions.insert(
                sym.clone(),
                PaperPosition {
                    shares: new_shares,
                    avg_cost: price,
                    last_price: price,
                },
            );
        }

        let avg_after = self.avg_cost_of(&sym);
        let seq_id = self.next_seq_id;
        self.next_seq_id = self.next_seq_id.saturating_add(1);
        let cash_after = self.cash;

        self.trades.push(PaperTradeEntry {
            seq_id,
            symbol: sym.clone(),
            tick,
            action: action_label.to_string(),
            qty,
            price,
            notional: proceeds,
            cash_before,
            cash_after,
            shares_before: prev_shares,
            shares_after: new_shares,
            avg_cost_before: prev_avg,
            avg_cost_after: avg_after,
            realized_pnl,
            verified: false,
        });

        let audit = self.reconcile(&sym, price);
        if !audit.ok {
            *self = snapshot;
            return Err(format!(
                "Execution accounting audit failed — rolled back safely: {}",
                audit.summary
            ));
        }
        if let Some(last) = self.trades.last_mut() {
            last.verified = true;
        }

        let equity_after = self.total_equity(&sym, price);

        Ok(TradeOutcome {
            seq_id,
            symbol: sym,
            action: action_label.to_string(),
            qty,
            price,
            notional: proceeds,
            cash_before,
            cash_after,
            shares_before: prev_shares,
            shares_after: new_shares,
            avg_cost_before: prev_avg,
            avg_cost_after: avg_after,
            realized_pnl,
            equity_before,
            equity_after,
            audit,
        })
    }

    /// Independently replays all trades from `starting_cash + net_deposits` and verifies
    /// all 5 double-entry accounting invariants (cash conservation, realized P&L conservation,
    /// position replay integrity, fundamental equity identity, and finiteness/non-negative cash).
    pub fn reconcile(&self, active_symbol: &str, active_price: f64) -> AccountAudit {
        let mut replay_cash_micros = to_micros(self.starting_cash) + to_micros(self.net_deposits);
        let mut replay_realized = 0.0_f64;
        let mut replay_positions: BTreeMap<String, (i64, f64)> = BTreeMap::new();

        for tr in &self.trades {
            let sym = tr.symbol.to_uppercase();
            let px = round_micros(tr.price);
            let q = i64::from(tr.qty);
            let notional_micros = i128::from(tr.qty) * to_micros(px);
            let notional = from_micros(notional_micros);

            let is_buy = matches!(tr.action.as_str(), "BUY" | "COVER" | "COVER/BUY");
            let is_sell = matches!(tr.action.as_str(), "SELL" | "SHORT" | "SELL/SHORT");

            let (prev_sh, prev_avg) = replay_positions.get(&sym).copied().unwrap_or((0, 0.0));

            if is_buy {
                replay_cash_micros -= notional_micros;
                let new_sh = prev_sh + q;
                if prev_sh < 0 {
                    let covered = q.min(prev_sh.abs()) as f64;
                    replay_realized += (prev_avg - px) * covered;
                }
                if new_sh == 0 {
                    replay_positions.remove(&sym);
                } else if prev_sh >= 0 {
                    let new_avg = (prev_avg * (prev_sh as f64) + notional) / (new_sh as f64);
                    replay_positions.insert(sym, (new_sh, new_avg));
                } else if new_sh < 0 {
                    replay_positions.insert(sym, (new_sh, prev_avg));
                } else {
                    replay_positions.insert(sym, (new_sh, px));
                }
            } else if is_sell {
                replay_cash_micros += notional_micros;
                let new_sh = prev_sh - q;
                if prev_sh > 0 {
                    let sold = q.min(prev_sh) as f64;
                    replay_realized += (px - prev_avg) * sold;
                }
                if new_sh == 0 {
                    replay_positions.remove(&sym);
                } else if prev_sh <= 0 {
                    let prev_abs = prev_sh.unsigned_abs() as f64;
                    let new_abs = new_sh.unsigned_abs() as f64;
                    let new_avg = (prev_avg * prev_abs + notional) / new_abs;
                    replay_positions.insert(sym, (new_sh, new_avg));
                } else if new_sh > 0 {
                    replay_positions.insert(sym, (new_sh, prev_avg));
                } else {
                    replay_positions.insert(sym, (new_sh, px));
                }
            }
        }

        let cash_expected = from_micros(replay_cash_micros);
        let cash_actual = self.cash;
        let cash_diff = (cash_actual - cash_expected).abs();

        let realized_pnl_expected = replay_realized;
        let realized_pnl_actual = self.realized_pnl_total;
        let realized_pnl_diff = (realized_pnl_actual - realized_pnl_expected).abs();

        let unrealized = self.total_unrealized_pnl(active_symbol, active_price);
        let equity_expected =
            self.starting_cash + self.net_deposits + self.realized_pnl_total + unrealized;
        let equity_actual = self.total_equity(active_symbol, active_price);
        let equity_diff = (equity_actual - equity_expected).abs();

        let mut positions_match_replay = replay_positions.len() == self.positions.len();
        if positions_match_replay {
            for (sym, pos) in &self.positions {
                match replay_positions.get(sym) {
                    Some(&(r_sh, r_avg))
                        if r_sh == pos.shares
                            && (r_avg - pos.avg_cost).abs() <= AUDIT_TOLERANCE => {}
                    _ => {
                        positions_match_replay = false;
                        break;
                    }
                }
            }
        }

        let all_finite = self.starting_cash.is_finite()
            && self.net_deposits.is_finite()
            && self.cash.is_finite()
            && self.realized_pnl_total.is_finite()
            && equity_actual.is_finite()
            && equity_expected.is_finite()
            && self.cash >= -AUDIT_TOLERANCE;

        let max_discrepancy = cash_diff.max(realized_pnl_diff).max(equity_diff);
        let ok = all_finite
            && positions_match_replay
            && cash_diff <= AUDIT_TOLERANCE
            && realized_pnl_diff <= AUDIT_TOLERANCE
            && equity_diff <= AUDIT_TOLERANCE;

        let summary = if ok {
            format!("Verified ✓ (Δ${max_discrepancy:.4})")
        } else {
            let mut reasons = Vec::new();
            if !all_finite {
                reasons.push(format!("non-finite/negative cash (${:.4})", self.cash));
            }
            if cash_diff > AUDIT_TOLERANCE {
                reasons.push(format!(
                    "cash mismatch (exp ${cash_expected:.4} vs act ${cash_actual:.4})"
                ));
            }
            if realized_pnl_diff > AUDIT_TOLERANCE {
                reasons.push(format!(
                    "realized P&L mismatch (exp ${realized_pnl_expected:.4} vs act ${realized_pnl_actual:.4})"
                ));
            }
            if equity_diff > AUDIT_TOLERANCE {
                reasons.push(format!(
                    "equity identity mismatch (exp ${equity_expected:.4} vs act ${equity_actual:.4})"
                ));
            }
            if !positions_match_replay {
                reasons.push("open positions differ from trade ledger replay".to_string());
            }
            format!("MISMATCH: {}", reasons.join("; "))
        };

        AccountAudit {
            ok,
            cash_expected,
            cash_actual,
            cash_diff,
            realized_pnl_expected,
            realized_pnl_actual,
            realized_pnl_diff,
            equity_expected,
            equity_actual,
            equity_diff,
            positions_match_replay,
            max_discrepancy,
            summary,
        }
    }

    /// Unrealized P&L for `symbol` at `current_price`.
    /// Works identically for LONG (`shares > 0`) and SHORT (`shares < 0`):
    /// - LONG: `(current - avg) * (+shares)` -> positive when price rises
    /// - SHORT: `(current - avg) * (-|shares|) = (avg - current) * |shares|` -> positive when price falls
    pub fn symbol_unrealized_pnl(&self, symbol: &str, current_price: f64) -> f64 {
        let Some(pos) = self.positions.get(&symbol.to_uppercase()) else {
            return 0.0;
        };
        if pos.shares == 0 {
            0.0
        } else {
            (current_price - pos.avg_cost) * (pos.shares as f64)
        }
    }

    /// Signed market value across all positions (`> 0` for longs, `< 0` short liability).
    pub fn total_market_value(&self, active_symbol: &str, active_price: f64) -> f64 {
        let active_upper = active_symbol.to_uppercase();
        self.positions
            .iter()
            .map(|(sym, pos)| {
                let px = self.mark_price_for(sym, pos, &active_upper, active_price);
                px * (pos.shares as f64)
            })
            .sum()
    }

    pub fn total_equity(&self, active_symbol: &str, active_price: f64) -> f64 {
        self.cash + self.total_market_value(active_symbol, active_price)
    }

    pub fn total_unrealized_pnl(&self, active_symbol: &str, active_price: f64) -> f64 {
        let active_upper = active_symbol.to_uppercase();
        self.positions
            .iter()
            .map(|(sym, pos)| {
                let px = self.mark_price_for(sym, pos, &active_upper, active_price);
                (px - pos.avg_cost) * (pos.shares as f64)
            })
            .sum()
    }

    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize paper account: {e}"))?;
        fs::write(path, json).map_err(|e| format!("Failed to write {}: {e}", path.display()))
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let meta =
            fs::metadata(path).map_err(|e| format!("Failed to inspect {}: {e}", path.display()))?;
        if meta.len() > MAX_ACCOUNT_FILE_BYTES {
            return Err(format!(
                "Paper account file exceeds maximum allowed size ({} MiB)",
                MAX_ACCOUNT_FILE_BYTES / (1024 * 1024)
            ));
        }
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        let mut acct: Self =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid paper account JSON: {e}"))?;

        if acct.trades.len() > MAX_ACCOUNT_TRADES {
            return Err(format!(
                "Paper account exceeds maximum allowed trade history ({MAX_ACCOUNT_TRADES} entries)"
            ));
        }
        for (name, val) in [
            ("starting_cash", acct.starting_cash),
            ("cash", acct.cash),
            ("realized_pnl_total", acct.realized_pnl_total),
            ("net_deposits", acct.net_deposits),
        ] {
            if !val.is_finite() || val.abs() > MAX_CASH_USD {
                return Err(format!("Invalid persisted paper account {name}"));
            }
        }
        if acct.starting_cash < 0.0 || acct.cash < -AUDIT_TOLERANCE {
            return Err(
                "Persisted paper account has negative cash or starting balance".to_string(),
            );
        }
        for (sym, pos) in &acct.positions {
            if sym.trim().is_empty()
                || !pos.avg_cost.is_finite()
                || pos.avg_cost < 0.0
                || pos.avg_cost > MAX_PRICE_USD
                || !pos.last_price.is_finite()
                || pos.last_price < 0.0
                || pos.last_price > MAX_PRICE_USD
            {
                return Err(format!("Invalid persisted position for '{sym}'"));
            }
        }
        for trade in &acct.trades {
            if !trade.price.is_finite()
                || trade.price <= 0.0
                || trade.price > MAX_PRICE_USD
                || !trade.notional.is_finite()
                || trade.notional.abs() > MAX_CASH_USD
                || trade.qty == 0
                || trade.qty > MAX_SHARES_PER_ORDER
            {
                return Err("Persisted paper trade entry failed bounds validation".to_string());
            }
        }

        // Seamless migration for legacy `.paper_account.json` files created before
        // `realized_pnl_total` / `net_deposits` / `next_seq_id` were tracked:
        if !acct.trades.is_empty() {
            let max_seq = acct.trades.iter().map(|t| t.seq_id).max().unwrap_or(0);
            if acct.next_seq_id <= max_seq {
                acct.next_seq_id = max_seq.saturating_add(1).max(acct.trades.len() as u64 + 1);
            }
            let pre_audit = acct.reconcile("", 0.0);
            if !pre_audit.ok
                && acct.realized_pnl_total.abs() < 1e-9
                && pre_audit.realized_pnl_expected.abs() > 1e-9
            {
                acct.realized_pnl_total = pre_audit.realized_pnl_expected;
            }
            let post_audit = acct.reconcile("", 0.0);
            if !post_audit.ok && acct.net_deposits.abs() < 1e-9 && post_audit.positions_match_replay
            {
                // Legacy file had deposits/withdrawals before `net_deposits` existed
                acct.net_deposits = round_micros(acct.cash - post_audit.cash_expected);
            }
        }

        let final_audit = acct.reconcile("", 0.0);
        if !final_audit.ok {
            return Err(format!(
                "Persisted paper account failed double-entry reconciliation: {}",
                final_audit.summary
            ));
        }
        Ok(acct)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_multi_symbol_buy_sell_and_avg_cost() {
        let mut acct = PaperAccount::new(10_000.0);
        assert_eq!(acct.max_affordable(100.0), 100);

        let o1 = acct.buy("NVDA", 10, 100.0, 1).unwrap();
        assert!(o1.audit.ok);
        let o2 = acct.buy("NVDA", 10, 120.0, 2).unwrap();
        assert!(o2.audit.ok);
        assert_eq!(acct.shares_of("NVDA"), 20);
        assert!((acct.avg_cost_of("NVDA") - 110.0).abs() < 1e-9);
        assert!((acct.cash - 7_800.0).abs() < 1e-9);

        // Multi-symbol position preserved alongside NVDA
        acct.buy("AAPL", 5, 200.0, 3).unwrap();
        assert_eq!(acct.positions.len(), 2);
        assert!((acct.total_equity("NVDA", 130.0) - (6_800.0 + 2_600.0 + 1_000.0)).abs() < 1e-9);
        assert!((acct.symbol_unrealized_pnl("NVDA", 130.0) - 400.0).abs() < 1e-9);
        assert!(acct.reconcile("NVDA", 130.0).ok);

        let o4 = acct.sell("NVDA", 20, 130.0, 4).unwrap();
        assert!((o4.realized_pnl - 400.0).abs() < 1e-9);
        assert!((acct.realized_pnl_total - 400.0).abs() < 1e-9);
        assert_eq!(acct.shares_of("NVDA"), 0);
        assert_eq!(acct.positions.len(), 1);
        assert_eq!(acct.trades.len(), 4);
        assert!(acct.reconcile("NVDA", 130.0).ok);
    }

    #[test]
    fn test_short_profits_when_stock_drops_and_loses_when_stock_rises() {
        let mut acct = PaperAccount::new(10_000.0);

        // Short 10 shares of NVDA at $100
        let o1 = acct.sell("NVDA", 10, 100.0, 1).unwrap();
        assert!(o1.audit.ok);
        assert_eq!(acct.shares_of("NVDA"), -10);
        assert!((acct.avg_cost_of("NVDA") - 100.0).abs() < 1e-9);
        // Equity right at entry must remain $10,000
        assert!((acct.total_equity("NVDA", 100.0) - 10_000.0).abs() < 1e-9);
        assert!((acct.symbol_unrealized_pnl("NVDA", 100.0) - 0.0).abs() < 1e-9);

        // Stock drops to $80 -> SHORT MAKES +$200!
        assert!((acct.symbol_unrealized_pnl("NVDA", 80.0) - 200.0).abs() < 1e-9);
        assert!((acct.total_equity("NVDA", 80.0) - 10_200.0).abs() < 1e-9);
        assert!(acct.reconcile("NVDA", 80.0).ok);

        // Stock rises to $115 -> SHORT LOSES -$150!
        assert!((acct.symbol_unrealized_pnl("NVDA", 115.0) - (-150.0)).abs() < 1e-9);
        assert!((acct.total_equity("NVDA", 115.0) - 9_850.0).abs() < 1e-9);
        assert!(acct.reconcile("NVDA", 115.0).ok);

        // Cover all 10 shares at $80 -> realize exact +$200 profit in cash
        let o2 = acct.buy("NVDA", 10, 80.0, 2).unwrap();
        assert!(o2.audit.ok);
        assert!((o2.realized_pnl - 200.0).abs() < 1e-9);
        assert_eq!(acct.shares_of("NVDA"), 0);
        assert!((acct.cash - 10_200.0).abs() < 1e-9);
        assert!((acct.total_equity("NVDA", 80.0) - 10_200.0).abs() < 1e-9);
        assert_eq!(acct.trades[0].action, "SHORT");
        assert_eq!(acct.trades[1].action, "COVER");
        assert!(acct.trades[1].verified);
    }

    #[test]
    fn test_position_flips_long_to_short_and_short_to_long_reconcile_exactly() {
        let mut acct = PaperAccount::new(10_000.0);

        // Open LONG 10 @ $100 -> cash $9,000
        acct.buy("NVDA", 10, 100.0, 1).unwrap();
        // Flip LONG 10 -> SHORT 5 in one SELL/SHORT of 15 @ $120:
        // Realized = (120 - 100) * 10 = +$200; new SHORT 5 @ $120; cash = 9000 + 1800 = $10,800
        let flip1 = acct.sell("NVDA", 15, 120.0, 2).unwrap();
        assert_eq!(flip1.action, "SELL/SHORT");
        assert!((flip1.realized_pnl - 200.0).abs() < 1e-9);
        assert_eq!(acct.shares_of("NVDA"), -5);
        assert!((acct.avg_cost_of("NVDA") - 120.0).abs() < 1e-9);
        assert!((acct.cash - 10_800.0).abs() < 1e-9);
        assert!((acct.total_equity("NVDA", 120.0) - 10_200.0).abs() < 1e-9);
        assert!(flip1.audit.ok);

        // Now stock drops to $100; flip SHORT 5 -> LONG 8 in one COVER/BUY of 13 @ $100:
        // Realized on short cover = (120 - 100) * 5 = +$100; cumulative realized = +$300
        // New LONG 8 @ $100; cash = 10,800 - 1,300 = $9,500; equity = 9,500 + 800 = $10,300
        let flip2 = acct.buy("NVDA", 13, 100.0, 3).unwrap();
        assert_eq!(flip2.action, "COVER/BUY");
        assert!((flip2.realized_pnl - 100.0).abs() < 1e-9);
        assert!((acct.realized_pnl_total - 300.0).abs() < 1e-9);
        assert_eq!(acct.shares_of("NVDA"), 8);
        assert!((acct.avg_cost_of("NVDA") - 100.0).abs() < 1e-9);
        assert!((acct.cash - 9_500.0).abs() < 1e-9);
        assert!((acct.total_equity("NVDA", 100.0) - 10_300.0).abs() < 1e-9);
        assert!(flip2.audit.ok);
    }

    #[test]
    fn test_short_proceeds_cannot_be_withdrawn_or_spent_on_other_longs() {
        let mut acct = PaperAccount::new(10_000.0);

        // Short 50 NVDA @ $100 -> cash rises to $15,000, short liability = $5,000, equity = $10,000
        acct.sell("NVDA", 50, 100.0, 1).unwrap();
        assert!((acct.cash - 15_000.0).abs() < 1e-9);
        assert!((acct.gross_short_liability("NVDA", 100.0) - 5_000.0).abs() < 1e-9);
        assert!((acct.free_cash("NVDA", 100.0) - 10_000.0).abs() < 1e-9);
        // Withdrawable cash respects 1x collateral: equity ($10k) - short_liab ($5k) = $5,000
        assert!((acct.withdrawable_cash("NVDA", 100.0) - 5_000.0).abs() < 1e-9);
        assert!(acct.withdraw_checked(5_001.0, "NVDA", 100.0).is_err());

        // Cannot spend the $5,000 reserved short proceeds to buy $12,000 of AAPL
        assert_eq!(acct.max_buy_qty("AAPL", 100.0), 100); // $10,000 free / $100 = 100 sh
        assert!(acct.buy("AAPL", 120, 100.0, 2).is_err());

        // Buying 100 AAPL ($10,000) succeeds, leaving $5,000 cash reserved for covering NVDA
        acct.buy("AAPL", 100, 100.0, 2).unwrap();
        assert!((acct.cash - 5_000.0).abs() < 1e-9);
        assert!((acct.free_cash("NVDA", 100.0) - 0.0).abs() < 1e-9);

        // Covering NVDA @ $90 uses the $5,000 reserved cash -> cash becomes $500, realized +$500!
        let cov = acct.buy("NVDA", 50, 90.0, 3).unwrap();
        assert!((cov.realized_pnl - 500.0).abs() < 1e-9);
        assert!((acct.cash - 500.0).abs() < 1e-9);
        assert!((acct.total_equity("AAPL", 100.0) - 10_500.0).abs() < 1e-9);
        assert!(acct.reconcile("AAPL", 100.0).ok);
    }

    #[test]
    fn test_preview_matches_actual_execution_and_stress_reconciliation() {
        let mut acct = PaperAccount::new(25_000.0);

        let steps: Vec<(&str, SignalDirection, u32, f64)> = vec![
            ("NVDA", SignalDirection::Buy, 17, 138.8125),
            ("NVDA", SignalDirection::Buy, 9, 141.3333),
            ("AAPL", SignalDirection::Sell, 25, 224.55),
            ("SPY", SignalDirection::Buy, 11, 588.125),
            ("NVDA", SignalDirection::Sell, 12, 145.67),
            ("AAPL", SignalDirection::Buy, 10, 219.10),
            ("NVDA", SignalDirection::Sell, 20, 143.25), // SELL/SHORT flip
            ("AAPL", SignalDirection::Buy, 25, 215.40),  // COVER/BUY flip
            ("SPY", SignalDirection::Sell, 11, 591.80),
            ("NVDA", SignalDirection::Buy, 6, 136.90), // Full short cover
            ("AAPL", SignalDirection::Sell, 10, 221.75), // Close flipped long
        ];

        for (i, (sym, side, qty, price)) in steps.into_iter().enumerate() {
            let preview = acct.preview_order(sym, side, qty, price).unwrap();
            assert!(preview.audit_ok);

            let outcome = match side {
                SignalDirection::Buy => acct.buy(sym, qty, price, i + 1).unwrap(),
                SignalDirection::Sell => acct.sell(sym, qty, price, i + 1).unwrap(),
                SignalDirection::Hold => unreachable!(),
            };

            // Preview must match actual execution bit-for-bit
            assert_eq!(preview.action, outcome.action);
            assert_eq!(preview.shares_before, outcome.shares_before);
            assert_eq!(preview.shares_after, outcome.shares_after);
            assert!((preview.cash_after - outcome.cash_after).abs() < 1e-9);
            assert!((preview.avg_cost_after - outcome.avg_cost_after).abs() < 1e-9);
            assert!((preview.realized_pnl - outcome.realized_pnl).abs() < 1e-9);
            assert!((preview.equity_after - outcome.equity_after).abs() < 1e-9);
            assert!(
                outcome.audit.ok,
                "Audit failed at step {}: {}",
                i + 1,
                outcome.audit.summary
            );
            assert!(outcome.audit.max_discrepancy < 1e-6);

            if i == 3 {
                acct.deposit(3_333.33).unwrap();
            } else if i == 6 {
                acct.withdraw_checked(1_111.11, sym, price).unwrap();
            }
            let mid_audit = acct.reconcile(sym, price);
            assert!(mid_audit.ok, "Mid-audit failed: {}", mid_audit.summary);
        }

        // All positions closed: cash must equal starting_cash + net_deposits + realized_pnl_total
        assert!(acct.positions.is_empty());
        let final_audit = acct.reconcile("", 0.0);
        assert!(
            final_audit.ok,
            "Final audit failed: {}",
            final_audit.summary
        );
        assert!(final_audit.max_discrepancy < 1e-6);
        assert!(
            (acct.cash - (acct.starting_cash + acct.net_deposits + acct.realized_pnl_total)).abs()
                < 1e-6
        );
    }

    #[test]
    fn test_deposit_withdraw_and_json_persistence() {
        let mut acct = PaperAccount::new(5_000.0);
        acct.deposit(2_500.0).unwrap();
        assert!((acct.cash - 7_500.0).abs() < 1e-9);
        assert!((acct.net_deposits - 2_500.0).abs() < 1e-9);

        acct.withdraw(1_500.0).unwrap();
        assert!((acct.cash - 6_000.0).abs() < 1e-9);
        assert!((acct.net_deposits - 1_000.0).abs() < 1e-9);
        assert!(acct.withdraw(99_999.0).is_err());

        acct.buy("SPY", 5, 500.0, 1).unwrap();
        let tmp = std::env::temp_dir().join("quant_vis_paper_account_test.json");
        acct.save_to_file(&tmp).unwrap();
        let loaded = PaperAccount::load_from_file(&tmp).unwrap();
        let _ = fs::remove_file(&tmp);

        assert_eq!(loaded, acct);
        assert!(loaded.reconcile("SPY", 500.0).ok);
    }

    #[test]
    fn test_extreme_prices_and_overflow_rejected_safely() {
        let mut acct = PaperAccount::new(10_000.0);
        assert!(acct.buy("NVDA", 1, 1e100, 1).is_err());
        assert!(acct.sell("NVDA", 1, 1e100, 1).is_err());
        assert!(acct.buy("NVDA", MAX_SHARES_PER_ORDER + 1, 1.0, 1).is_err());
        assert!((acct.cash - 10_000.0).abs() < 1e-9);
    }

    #[test]
    fn test_load_from_file_rejects_tampered_account() {
        let mut acct = PaperAccount::new(10_000.0);
        acct.buy("NVDA", 10, 100.0, 1).unwrap();
        // Tamper with position shares so it diverges from the trade ledger
        acct.positions.get_mut("NVDA").unwrap().shares = 999;
        let path = std::env::temp_dir().join("quant_vis_test_tampered_acct.json");
        acct.save_to_file(&path).unwrap();
        let res = PaperAccount::load_from_file(&path);
        let _ = fs::remove_file(&path);
        assert!(res.is_err());
    }
}
