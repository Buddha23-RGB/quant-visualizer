use crate::analytics::{
    CI_BEARISH_THRESHOLD, CI_BULLISH_THRESHOLD, TrendRegime, softmax_confidence,
};
use crate::models::{ModelPrediction, SignalDirection};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const DEFAULT_BRAIN_PATH: &str = ".companion_memory.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnowledgeDomain {
    Execution,
    Ratios,
    Accounting,
}

impl KnowledgeDomain {
    pub fn label(self) -> &'static str {
        match self {
            Self::Execution => "Execution",
            Self::Ratios => "Ratios",
            Self::Accounting => "Accounting",
        }
    }
}

pub struct KnowledgeCard {
    pub domain: KnowledgeDomain,
    pub title: &'static str,
    pub rule: &'static str,
}

pub const COMPANION_KNOWLEDGE: &[KnowledgeCard] = &[
    KnowledgeCard {
        domain: KnowledgeDomain::Execution,
        title: "Quoted vs. Effective Spread (E/Q)",
        rule: "Zero-commission orders still pay spread: Effective Spread = 2 * |Fill - Mid|. E/Q < 1.0 indicates price improvement.",
    },
    KnowledgeCard {
        domain: KnowledgeDomain::Execution,
        title: "Almgren-Chriss Execution Frontier",
        rule: "Trading faster lowers timing/volatility risk but increases temporary market impact. Choppy markets punish overtrading.",
    },
    KnowledgeCard {
        domain: KnowledgeDomain::Execution,
        title: "ADTV Liquidity Sizing",
        rule: "Days to Liquidate = Shares / (ADTV * Participation%). Keep order size modest relative to daily volume to limit slippage.",
    },
    KnowledgeCard {
        domain: KnowledgeDomain::Execution,
        title: "Purged & Embargoed Cross-Validation",
        rule: "Multi-bar forward return labels overlap in time; purge overlapping training samples and add an embargo to prevent leakage.",
    },
    KnowledgeCard {
        domain: KnowledgeDomain::Ratios,
        title: "Enterprise Value vs. Market Cap",
        rule: "EV = Market Cap + Total Debt - Cash. P/E ignores leverage, whereas EV/EBITDA reflects true debt-adjusted valuation.",
    },
    KnowledgeCard {
        domain: KnowledgeDomain::Ratios,
        title: "ROE Buyback Distortion",
        rule: "Debt-funded share buybacks shrink book equity and lift ROE/EPS mechanically without improving core operating margins.",
    },
    KnowledgeCard {
        domain: KnowledgeDomain::Ratios,
        title: "Cash Conversion Cycle (CCC)",
        rule: "CCC = DIO + DSO - DPO. Lower CCC frees working capital faster; negative CCC turns suppliers into interest-free financing.",
    },
    KnowledgeCard {
        domain: KnowledgeDomain::Ratios,
        title: "Current vs. Quick (Acid-Test) Ratio",
        rule: "Quick Ratio strips inventory from Current Assets to test immediate solvency without relying on selling slow stock.",
    },
    KnowledgeCard {
        domain: KnowledgeDomain::Accounting,
        title: "OCI vs. Net Income",
        rule: "Unrealized gains/losses on available-for-sale securities or cash-flow hedges hit Other Comprehensive Income (OCI), bypassing Net Income.",
    },
    KnowledgeCard {
        domain: KnowledgeDomain::Accounting,
        title: "Leases on Balance Sheet (ASC 842)",
        rule: "Both operating and finance leases record Right-of-Use (ROU) assets and lease liabilities, raising reported assets and leverage.",
    },
    KnowledgeCard {
        domain: KnowledgeDomain::Accounting,
        title: "Revenue Recognition (ASC 606)",
        rule: "Over-time cost-to-cost vs. point-in-time recognition shifts when revenue and EBITDA appear across reporting quarters.",
    },
    KnowledgeCard {
        domain: KnowledgeDomain::Accounting,
        title: "Wash-Sale Rule (IRC §1091)",
        rule: "Selling at a loss and rebuying within 30 days disallows the current tax deduction and adds the loss into the replacement cost basis.",
    },
];

pub fn knowledge_cards(domain: Option<KnowledgeDomain>) -> Vec<&'static KnowledgeCard> {
    COMPANION_KNOWLEDGE
        .iter()
        .filter(|c| domain.is_none_or(|d| c.domain == d))
        .collect()
}

/// Compact, human-readable discrete state key for the Q-learning companion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketState {
    pub trend: TrendRegime,
    pub ci_bucket: i8,
    pub mult_sign: i8,
    pub holding: bool,
}

impl MarketState {
    pub fn from_signals(trend: TrendRegime, ci: f64, multiplier: f64, holding: bool) -> Self {
        let ci_bucket = if ci >= CI_BULLISH_THRESHOLD {
            1
        } else if ci <= CI_BEARISH_THRESHOLD {
            -1
        } else {
            0
        };
        let mult_sign = if multiplier > 0.5 {
            1
        } else if multiplier < -0.5 {
            -1
        } else {
            0
        };
        Self {
            trend,
            ci_bucket,
            mult_sign,
            holding,
        }
    }

    pub fn key(&self) -> String {
        let ci_lbl = match self.ci_bucket {
            1 => "CI+",
            -1 => "CI-",
            _ => "CI0",
        };
        let mult_lbl = match self.mult_sign {
            1 => "M+",
            -1 => "M-",
            _ => "M0",
        };
        let pos_lbl = if self.holding { "HOLDING" } else { "FLAT" };
        format!("{}|{}|{}|{}", self.trend.label(), ci_lbl, mult_lbl, pos_lbl)
    }
}

fn action_index(action: SignalDirection) -> usize {
    match action {
        SignalDirection::Buy => 0,
        SignalDirection::Hold => 1,
        SignalDirection::Sell => 2,
    }
}

fn index_to_action(idx: usize) -> SignalDirection {
    match idx {
        0 => SignalDirection::Buy,
        2 => SignalDirection::Sell,
        _ => SignalDirection::Hold,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShadowPortfolio {
    pub cash: f64,
    pub shares: u32,
    pub avg_cost: f64,
}

impl Default for ShadowPortfolio {
    fn default() -> Self {
        Self {
            cash: 10_000.0,
            shares: 0,
            avg_cost: 0.0,
        }
    }
}

impl ShadowPortfolio {
    pub fn total_equity(&self, price: f64) -> f64 {
        self.cash + f64::from(self.shares) * price
    }

    /// Executes a simulated fill with half-spread + slippage friction (`spread_bps`).
    /// Returns `Some(execution_cost_dollars)` if a trade filled.
    fn execute(&mut self, action: SignalDirection, price: f64, spread_bps: f64) -> Option<f64> {
        if price <= 0.0 || !price.is_finite() {
            return None;
        }
        let half_spread = (spread_bps.max(0.0) / 10_000.0) * 0.5;
        match action {
            SignalDirection::Buy => {
                let exec_price = price * (1.0 + half_spread);
                // Allocate ~25% of remaining cash (or at least 1 share if affordable)
                let target_budget = (self.cash * 0.25).max(exec_price);
                let qty = (target_budget / exec_price).floor() as u32;
                let cost = f64::from(qty) * exec_price;
                if qty == 0 || self.cash < cost {
                    return None;
                }
                let prev_total = self.avg_cost * f64::from(self.shares);
                self.shares += qty;
                self.avg_cost = (prev_total + cost) / f64::from(self.shares);
                self.cash -= cost;
                Some(f64::from(qty) * (exec_price - price))
            }
            SignalDirection::Sell => {
                if self.shares == 0 {
                    return None;
                }
                let exec_price = (price * (1.0 - half_spread)).max(0.01);
                let qty = self.shares.div_ceil(2).max(1).min(self.shares);
                self.shares -= qty;
                self.cash += f64::from(qty) * exec_price;
                if self.shares == 0 {
                    self.avg_cost = 0.0;
                }
                Some(f64::from(qty) * (price - exec_price))
            }
            SignalDirection::Hold => None,
        }
    }
}

/// Pure-Rust online Q-learning companion agent that observes Trend, CI, Multiplier,
/// and trade outcomes in real time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanionAgent {
    pub q_table: BTreeMap<String, [f64; 3]>,
    pub alpha: f64,
    pub gamma: f64,
    pub epsilon: f64,
    pub steps_learned: usize,
    pub cumulative_reward: f64,
    pub recent_rewards: Vec<f64>,
    pub shadow: ShadowPortfolio,
    #[serde(skip)]
    pub equity_history: Vec<f64>,
    #[serde(default)]
    pub last_state_key: String,
    #[serde(default)]
    pub last_action: SignalDirection,
    #[serde(default)]
    pub last_q_values: [f64; 3],
    #[serde(default)]
    pub last_confidence: f64,
    #[serde(default = "default_spread_bps")]
    pub spread_bps: f64,
    #[serde(default)]
    pub trades_executed: usize,
    #[serde(default)]
    pub total_execution_cost_dollars: f64,
    #[serde(default = "default_rng_state")]
    rng_state: u64,
}

fn default_spread_bps() -> f64 {
    5.0
}

fn default_rng_state() -> u64 {
    0xA5A5_5A5A_9E37_79B9
}

impl Default for CompanionAgent {
    fn default() -> Self {
        Self {
            q_table: BTreeMap::new(),
            alpha: 0.18,
            gamma: 0.88,
            epsilon: 0.12,
            steps_learned: 0,
            cumulative_reward: 0.0,
            recent_rewards: Vec::new(),
            shadow: ShadowPortfolio::default(),
            equity_history: vec![10_000.0],
            last_state_key: String::new(),
            last_action: SignalDirection::Hold,
            last_q_values: [0.0; 3],
            last_confidence: 1.0 / 3.0,
            spread_bps: default_spread_bps(),
            trades_executed: 0,
            total_execution_cost_dollars: 0.0,
            rng_state: default_rng_state(),
        }
    }
}

impl CompanionAgent {
    fn next_unit(&mut self) -> f64 {
        let mut x = self.rng_state | 1;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        (x as f64) / (u64::MAX as f64)
    }

    pub fn q_values_for(&self, state_key: &str) -> [f64; 3] {
        self.q_table.get(state_key).copied().unwrap_or([0.0; 3])
    }

    fn best_action(q: &[f64; 3]) -> SignalDirection {
        let mut best_idx = 1; // tie-break toward Hold
        let mut best_val = q[1];
        for (idx, &val) in q.iter().enumerate() {
            if val > best_val + 1e-9 {
                best_val = val;
                best_idx = idx;
            }
        }
        index_to_action(best_idx)
    }

    /// Selects an action greedily (for inference / Model Signal display) without mutating Q-values.
    pub fn predict(
        &self,
        symbol: &str,
        trend: TrendRegime,
        ci: f64,
        multiplier: f64,
        holding: bool,
        reference_price: f64,
    ) -> ModelPrediction {
        let state = MarketState::from_signals(trend, ci, multiplier, holding);
        let q = self.q_values_for(&state.key());
        let action = Self::best_action(&q);
        let confidence = softmax_confidence(&q).unwrap_or(1.0 / 3.0);
        ModelPrediction {
            symbol: symbol.to_string(),
            action,
            scores: q.to_vec(),
            confidence,
            timestamp: format!("COMPANION ({} steps)", self.steps_learned),
            reference_price: Some(reference_price),
            ..Default::default()
        }
    }

    /// Executes one online Q-learning step using the price transition `prev_price -> curr_price`.
    pub fn step_learn(
        &mut self,
        prev_price: f64,
        curr_price: f64,
        trend: TrendRegime,
        ci: f64,
        multiplier: f64,
    ) {
        if prev_price <= 0.0
            || curr_price <= 0.0
            || !prev_price.is_finite()
            || !curr_price.is_finite()
        {
            return;
        }

        let state = MarketState::from_signals(trend, ci, multiplier, self.shadow.shares > 0);
        let state_key = state.key();
        let q_curr = self.q_values_for(&state_key);

        let chosen = if self.next_unit() < self.epsilon {
            let pick = (self.next_unit() * 3.0).floor() as usize;
            index_to_action(pick.min(2))
        } else {
            Self::best_action(&q_curr)
        };

        let exec_cost_dollars = self.shadow.execute(chosen, prev_price, self.spread_bps);
        if let Some(cost) = exec_cost_dollars {
            self.trades_executed += 1;
            self.total_execution_cost_dollars += cost.max(0.0);
        }
        let ret_pct = ((curr_price - prev_price) / prev_price) * 100.0;
        let churn_cost = if exec_cost_dollars.is_some() {
            (self.spread_bps.max(0.0) / 100.0) * 0.5 + 0.01
        } else {
            0.0
        };
        let reward = if self.shadow.shares > 0 {
            ret_pct - churn_cost
        } else {
            // Flat avoids losses during drops or misses rallies slightly
            (-ret_pct * 0.25) - churn_cost
        };

        let next_state = MarketState::from_signals(trend, ci, multiplier, self.shadow.shares > 0);
        let next_q = self.q_values_for(&next_state.key());
        let max_next_q = next_q.iter().copied().fold(f64::NEG_INFINITY, f64::max);

        let a_idx = action_index(chosen);
        let mut updated_q = q_curr;
        let td_target = reward + self.gamma * max_next_q;
        updated_q[a_idx] += self.alpha * (td_target - updated_q[a_idx]);
        updated_q[a_idx] = updated_q[a_idx].clamp(-25.0, 25.0);
        self.q_table.insert(state_key.clone(), updated_q);

        self.steps_learned += 1;
        self.cumulative_reward += reward;
        self.recent_rewards.push(reward);
        if self.recent_rewards.len() > 50 {
            self.recent_rewards.remove(0);
        }

        self.last_state_key = state_key;
        self.last_action = Self::best_action(&updated_q);
        self.last_q_values = updated_q;
        self.last_confidence = softmax_confidence(&updated_q).unwrap_or(1.0 / 3.0);

        let eq = self.shadow.total_equity(curr_price);
        self.equity_history.push(eq);
    }

    /// Gives the companion a small demonstration nudge when the user trades manually.
    pub fn learn_from_user_trade(
        &mut self,
        trend: TrendRegime,
        ci: f64,
        multiplier: f64,
        holding: bool,
        action: SignalDirection,
    ) {
        let key = MarketState::from_signals(trend, ci, multiplier, holding).key();
        let mut q = self.q_values_for(&key);
        let idx = action_index(action);
        q[idx] = (q[idx] + 0.08).clamp(-25.0, 25.0);
        self.q_table.insert(key.clone(), q);
        self.last_state_key = key;
        self.last_q_values = q;
        self.last_action = Self::best_action(&q);
        self.last_confidence = softmax_confidence(&q).unwrap_or(1.0 / 3.0);
    }

    /// Offline replay update from a logged trade execution record.
    /// Closing trades update Q-values using realized return percentage; opening
    /// trades apply a small demonstration nudge.
    #[allow(clippy::too_many_arguments)]
    pub fn learn_from_trade_outcome(
        &mut self,
        trend: TrendRegime,
        ci: f64,
        multiplier: f64,
        holding: bool,
        action: SignalDirection,
        realized_pnl: f64,
        notional: f64,
    ) {
        let key = MarketState::from_signals(trend, ci, multiplier, holding).key();
        let mut q = self.q_values_for(&key);
        let idx = action_index(action);
        let reward = if realized_pnl.abs() > 1e-6 && notional > 0.0 {
            let ret_pct = ((realized_pnl / notional) * 100.0).clamp(-5.0, 5.0);
            q[idx] += self.alpha * (ret_pct - q[idx]);
            ret_pct
        } else {
            q[idx] += 0.08;
            0.08
        };
        q[idx] = q[idx].clamp(-25.0, 25.0);
        self.q_table.insert(key.clone(), q);
        self.steps_learned += 1;
        self.cumulative_reward += reward;
        self.recent_rewards.push(reward);
        if self.recent_rewards.len() > 50 {
            self.recent_rewards.remove(0);
        }
        self.last_state_key = key;
        self.last_q_values = q;
        self.last_action = Self::best_action(&q);
        self.last_confidence = softmax_confidence(&q).unwrap_or(1.0 / 3.0);
    }

    pub fn reset_shadow_session(&mut self, starting_price: f64) {
        self.shadow = ShadowPortfolio::default();
        self.equity_history = vec![self.shadow.total_equity(starting_price.max(1.0))];
        self.trades_executed = 0;
        self.total_execution_cost_dollars = 0.0;
    }

    /// Returns a concise regime + execution-cost rationale for the current market state.
    pub fn contextual_coaching(
        &self,
        trend: TrendRegime,
        ci: f64,
        multiplier: f64,
        action: SignalDirection,
    ) -> String {
        let state = MarketState::from_signals(trend, ci, multiplier, self.shadow.shares > 0);
        match (trend, action) {
            (TrendRegime::Congested, SignalDirection::Hold) => format!(
                "{} — Congested chop with {:.1} bps spread drag favors Hold to avoid Almgren-Chriss impact.",
                state.key(),
                self.spread_bps
            ),
            (TrendRegime::Bullish, SignalDirection::Buy) => format!(
                "{} — Bullish alignment (CI {:+.1}, Mult {:+.1}x). Size with 1% ATR risk & limit spread slippage.",
                state.key(),
                ci,
                multiplier
            ),
            (TrendRegime::Bearish, SignalDirection::Sell) => format!(
                "{} — Bearish regime (CI {:+.1}). De-risking preserves capital & avoids negative drawdown convexity.",
                state.key(),
                ci
            ),
            _ => format!(
                "{} — Avg reward {:+.3} across {} steps (spread cost ${:.2}).",
                state.key(),
                self.mean_recent_reward(),
                self.steps_learned,
                self.total_execution_cost_dollars
            ),
        }
    }

    pub fn trim_equity_history(&mut self, max_len: usize) {
        while self.equity_history.len() > max_len {
            self.equity_history.remove(0);
        }
    }

    pub fn mean_recent_reward(&self) -> f64 {
        if self.recent_rewards.is_empty() {
            0.0
        } else {
            self.recent_rewards.iter().sum::<f64>() / self.recent_rewards.len() as f64
        }
    }

    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize companion brain: {e}"))?;
        fs::write(path, json).map_err(|e| format!("Failed to write {}: {e}", path.display()))
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        let mut loaded: Self =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid companion brain JSON: {e}"))?;
        if loaded.equity_history.is_empty() {
            loaded.equity_history = vec![loaded.shadow.cash];
        }
        Ok(loaded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_companion_learns_bullish_and_bearish_regimes() {
        let mut agent = CompanionAgent {
            epsilon: 0.0, // deterministic exploitation for test
            ..Default::default()
        };

        // Teach that Bullish + CI+ (>= +20) + M+ rises consistently
        for _ in 0..25 {
            agent.step_learn(100.0, 102.0, TrendRegime::Bullish, 32.0, 4.0);
        }
        assert_eq!(agent.steps_learned, 25);
        assert!(agent.shadow.total_equity(102.0) >= 10_000.0);

        let pred = agent.predict("NVDA", TrendRegime::Bullish, 32.0, 4.0, false, 102.0);
        assert_eq!(pred.action, SignalDirection::Buy);
        assert!(pred.confidence > 0.33);
    }

    #[test]
    fn test_companion_demonstration_and_persistence() {
        let mut agent = CompanionAgent::default();
        agent.learn_from_user_trade(
            TrendRegime::Bearish,
            -28.0,
            -4.0,
            true,
            SignalDirection::Sell,
        );
        let pred = agent.predict("NVDA", TrendRegime::Bearish, -28.0, -4.0, true, 130.0);
        assert_eq!(pred.action, SignalDirection::Sell);

        let tmp_path = std::env::temp_dir().join("quant_vis_companion_test.json");
        agent.save_to_file(&tmp_path).unwrap();
        let reloaded = CompanionAgent::load_from_file(&tmp_path).unwrap();
        let _ = fs::remove_file(&tmp_path);

        assert_eq!(reloaded.q_table, agent.q_table);
        assert_eq!(reloaded.last_action, SignalDirection::Sell);
    }

    #[test]
    fn test_companion_execution_costs_and_knowledge_base() {
        let mut agent = CompanionAgent {
            epsilon: 0.0,
            spread_bps: 20.0,
            ..Default::default()
        };
        // Teach Buy on Bullish -> executes with non-zero spread cost
        for _ in 0..5 {
            agent.step_learn(100.0, 102.0, TrendRegime::Bullish, 35.0, 4.0);
        }
        assert!(agent.trades_executed > 0);
        assert!(agent.total_execution_cost_dollars > 0.0);

        assert_eq!(knowledge_cards(Some(KnowledgeDomain::Execution)).len(), 4);
        assert_eq!(knowledge_cards(Some(KnowledgeDomain::Ratios)).len(), 4);
        assert_eq!(knowledge_cards(Some(KnowledgeDomain::Accounting)).len(), 4);
        assert_eq!(knowledge_cards(None).len(), 12);

        let note =
            agent.contextual_coaching(TrendRegime::Congested, 0.0, 0.0, SignalDirection::Hold);
        assert!(note.contains("Almgren-Chriss"));
    }
}
