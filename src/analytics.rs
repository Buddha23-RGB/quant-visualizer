use crate::models::PriceBar;

/// Computes the percentage drawdown at each equity point relative to the running peak.
/// Values are non-negative percentages (`0.0` at a new high, `20.0` for a 20% drop).
pub fn drawdown_series(equity: &[f64]) -> Vec<f64> {
    let mut peak = f64::NEG_INFINITY;
    equity
        .iter()
        .map(|&eq| {
            if eq > peak {
                peak = eq;
            }
            if peak <= 0.0 || !eq.is_finite() {
                0.0
            } else {
                ((peak - eq) / peak * 100.0).max(0.0)
            }
        })
        .collect()
}

/// Returns the maximum peak-to-trough percentage drawdown across `equity`.
pub fn max_drawdown_pct(equity: &[f64]) -> f64 {
    drawdown_series(equity).into_iter().fold(0.0, f64::max)
}

/// Computes a Simple Moving Average (SMA) for each index in `prices`.
/// Indices prior to `period - 1` (or when `period == 0`) yield `None`.
pub fn simple_moving_average(prices: &[f64], period: usize) -> Vec<Option<f64>> {
    if period == 0 {
        return vec![None; prices.len()];
    }
    let mut result = Vec::with_capacity(prices.len());
    let mut rolling_sum = 0.0_f64;
    let mut non_finite_in_window = 0usize;

    for (i, &price) in prices.iter().enumerate() {
        if price.is_finite() {
            rolling_sum += price;
        } else {
            non_finite_in_window += 1;
        }
        if i >= period {
            let leaving = prices[i - period];
            if leaving.is_finite() {
                rolling_sum -= leaving;
            } else {
                non_finite_in_window = non_finite_in_window.saturating_sub(1);
                if non_finite_in_window == 0 {
                    rolling_sum = prices[i + 1 - period..=i].iter().sum();
                }
            }
        }
        if i + 1 < period {
            result.push(None);
        } else if non_finite_in_window > 0 {
            result.push(Some(f64::NAN));
        } else {
            result.push(Some(rolling_sum / period as f64));
        }
    }
    result
}

/// Computes Wilder's Average True Range (ATR) over `period` bars.
/// Returns `None` if `period == 0` or `bars.len() < period`.
pub fn average_true_range(bars: &[PriceBar], period: usize) -> Option<f64> {
    if period == 0 || bars.len() < period {
        return None;
    }

    let true_ranges: Vec<f64> = bars
        .iter()
        .enumerate()
        .map(|(i, bar)| {
            let hl = (bar.high - bar.low).abs();
            if i == 0 {
                hl
            } else {
                let prev_close = bars[i - 1].close;
                let hc = (bar.high - prev_close).abs();
                let lc = (bar.low - prev_close).abs();
                hl.max(hc).max(lc)
            }
        })
        .collect();

    let mut atr: f64 = true_ranges[..period].iter().sum::<f64>() / period as f64;
    for &tr in &true_ranges[period..] {
        atr = (atr * (period - 1) as f64 + tr) / period as f64;
    }
    Some(atr)
}

/// Computes an ATR-based trailing stop price for a long or short position.
pub fn trailing_stop_level(price: f64, atr: f64, multiplier: f64, is_long: bool) -> f64 {
    let offset = atr.max(0.0) * multiplier.max(0.0);
    if is_long {
        price - offset
    } else {
        price + offset
    }
}

/// Computes share quantity based on fixed-fractional account risk per trade.
pub fn position_size_by_risk(equity: f64, risk_pct: f64, entry: f64, stop: f64) -> u32 {
    if equity <= 0.0 || risk_pct <= 0.0 || entry <= 0.0 {
        return 0;
    }
    let risk_per_share = (entry - stop).abs();
    if risk_per_share <= 1e-9 {
        return 0;
    }
    let risk_dollars = equity * (risk_pct / 100.0);
    let shares = (risk_dollars / risk_per_share).floor();
    if !shares.is_finite() || shares <= 0.0 {
        0
    } else {
        shares.min(u32::MAX as f64) as u32
    }
}

/// Converts raw model logits/scores via numerically stable softmax and returns
/// the highest class probability in `(0.0, 1.0]`.
pub fn softmax_confidence(scores: &[f64]) -> Option<f64> {
    if scores.is_empty() || scores.iter().any(|s| !s.is_finite()) {
        return None;
    }
    let max_score = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let sum_exp: f64 = scores.iter().map(|&s| (s - max_score).exp()).sum();
    if sum_exp <= 0.0 || !sum_exp.is_finite() {
        return None;
    }
    // Because max(scores - max_score) == 0.0, exp(0.0) == 1.0 is the largest numerator.
    Some(1.0 / sum_exp)
}

/// CI threshold at or above which the regime transitions into Bullish.
pub const CI_BULLISH_THRESHOLD: f64 = 20.0;
/// CI threshold at or below which the regime transitions into Bearish.
/// Values strictly between `-20.0` and `+20.0` are Congested.
pub const CI_BEARISH_THRESHOLD: f64 = -20.0;
/// Minimum composite multiplier level.
pub const MULTIPLIER_MIN: f64 = -8.0;
/// Maximum composite multiplier level.
pub const MULTIPLIER_MAX: f64 = 8.0;

/// Three-state price trend regime used for chart area fills and Screener badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrendRegime {
    Bullish,
    Congested,
    Bearish,
}

impl TrendRegime {
    /// Parses a trend label from a bar or screener row (case-insensitive).
    pub fn from_label(label: &str) -> Option<Self> {
        match label.trim().to_ascii_uppercase().as_str() {
            "BULLISH" | "BULL" | "UP" | "UPTREND" => Some(Self::Bullish),
            "CONGESTED" | "CONGESTION" | "SIDEWAYS" | "RANGE" | "RANGING" | "NEUTRAL" | "CHOP" => {
                Some(Self::Congested)
            }
            "BEARISH" | "BEAR" | "DOWN" | "DOWNTREND" => Some(Self::Bearish),
            _ => None,
        }
    }

    /// Classifies trend regime from a continuous CI value using the `±20` thresholds:
    /// `ci >= +20` -> `Bullish`, `ci <= -20` -> `Bearish`, middle band -> `Congested`.
    pub fn from_ci(ci: f64) -> Self {
        if !ci.is_finite() {
            Self::Congested
        } else if ci >= CI_BULLISH_THRESHOLD {
            Self::Bullish
        } else if ci <= CI_BEARISH_THRESHOLD {
            Self::Bearish
        } else {
            Self::Congested
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bullish => "BULLISH",
            Self::Congested => "CONGESTED",
            Self::Bearish => "BEARISH",
        }
    }
}

/// Classifies each close price into `Bullish`, `Congested`, or `Bearish`
/// relative to a short rolling average (`window` bars).
pub fn classify_price_trends(prices: &[f64], window: usize) -> Vec<TrendRegime> {
    let w = window.max(2);
    let mut out = Vec::with_capacity(prices.len());
    let mut rolling_sum = 0.0_f64;
    let mut non_finite_in_window = 0usize;

    for (i, &price) in prices.iter().enumerate() {
        if price.is_finite() {
            rolling_sum += price;
        } else {
            non_finite_in_window += 1;
        }
        if i >= w {
            let leaving = prices[i - w];
            if leaving.is_finite() {
                rolling_sum -= leaving;
            } else {
                non_finite_in_window = non_finite_in_window.saturating_sub(1);
                if non_finite_in_window == 0 {
                    rolling_sum = prices[i + 1 - w..=i].iter().sum();
                }
            }
        }
        let len = (i + 1).min(w);
        if non_finite_in_window > 0 {
            out.push(TrendRegime::Congested);
            continue;
        }
        let avg = rolling_sum / len as f64;
        if avg <= 0.0 || !avg.is_finite() {
            out.push(TrendRegime::Congested);
            continue;
        }
        let rel = (price - avg) / avg;
        let synthetic_ci = 100.0 * (rel * 16.0).tanh();
        out.push(TrendRegime::from_ci(synthetic_ci));
    }
    out
}

/// Resolves the `TrendRegime` for each bar, preferring any explicit `bar.trend`
/// string, then `bar.ci` against the `±20` thresholds, and falling back to
/// price-based classification when absent.
pub fn classify_bar_trends(bars: &[PriceBar], window: usize) -> Vec<TrendRegime> {
    let ci_series = resolve_ci_series(bars, window);
    bars.iter()
        .zip(ci_series)
        .map(|(bar, ci)| {
            bar.trend
                .as_deref()
                .and_then(TrendRegime::from_label)
                .unwrap_or_else(|| TrendRegime::from_ci(ci))
        })
        .collect()
}

/// Resolves the continuous `CI` indicator series for `bars`, preferring explicit `bar.ci`
/// values and falling back to a synthetic CI oscillator in `[-100.0, 100.0]` aligned with
/// the `+20` (Bullish) / `-20` (Bearish) regime thresholds.
pub fn resolve_ci_series(bars: &[PriceBar], window: usize) -> Vec<f64> {
    let w = window.max(2);
    let mut out = Vec::with_capacity(bars.len());
    let mut rolling_sum = 0.0_f64;
    let mut non_finite_in_window = 0usize;

    for (i, bar) in bars.iter().enumerate() {
        if bar.close.is_finite() {
            rolling_sum += bar.close;
        } else {
            non_finite_in_window += 1;
        }
        if i >= w {
            let leaving = bars[i - w].close;
            if leaving.is_finite() {
                rolling_sum -= leaving;
            } else {
                non_finite_in_window = non_finite_in_window.saturating_sub(1);
                if non_finite_in_window == 0 {
                    rolling_sum = bars[i + 1 - w..=i].iter().map(|b| b.close).sum();
                }
            }
        }
        if let Some(ci) = bar.ci.filter(|v| v.is_finite()) {
            out.push(ci);
            continue;
        }
        let len = (i + 1).min(w);
        if non_finite_in_window > 0 {
            out.push(0.0);
            continue;
        }
        let avg = rolling_sum / len as f64;
        if avg <= 0.0 || !avg.is_finite() {
            out.push(0.0);
        } else {
            let rel = (bar.close - avg) / avg;
            out.push(100.0 * (rel * 16.0).tanh());
        }
    }
    out
}

/// Resolves the composite multiplier series (`-8` to `+8`) for `bars`, preferring explicit
/// `bar.multiplier` values and falling back to integer steps in `[-8.0, 8.0]` from `ci_values`.
pub fn resolve_multiplier_series(bars: &[PriceBar], ci_values: &[f64]) -> Vec<f64> {
    bars.iter()
        .enumerate()
        .map(|(i, bar)| {
            if let Some(m) = bar.multiplier.filter(|v| v.is_finite()) {
                return m.clamp(MULTIPLIER_MIN, MULTIPLIER_MAX);
            }
            let ci = ci_values.get(i).copied().unwrap_or(0.0);
            (ci / 8.0).round().clamp(MULTIPLIER_MIN, MULTIPLIER_MAX)
        })
        .collect()
}

/// Resolves the separate multiplier directional signal (`sig_mult` in `{-1, 0, +1}`).
/// Prefers explicit `bar.sig_mult`; otherwise derives direction from multiplier steps.
pub fn resolve_sig_mult_series(bars: &[PriceBar], mult_values: &[f64]) -> Vec<f64> {
    let mut out = Vec::with_capacity(bars.len());
    let mut prev_sig = 0.0_f64;
    for (i, bar) in bars.iter().enumerate() {
        if let Some(s) = bar.sig_mult.filter(|v| v.is_finite()) {
            let norm = if s > 0.0 {
                1.0
            } else if s < 0.0 {
                -1.0
            } else {
                0.0
            };
            prev_sig = norm;
            out.push(norm);
            continue;
        }
        let curr = mult_values.get(i).copied().unwrap_or(0.0);
        let sig = if i == 0 {
            if curr > 0.0 {
                1.0
            } else if curr < 0.0 {
                -1.0
            } else {
                0.0
            }
        } else {
            let prev = mult_values[i - 1];
            if curr > prev + 1e-9 {
                1.0
            } else if curr < prev - 1e-9 {
                -1.0
            } else if prev_sig != 0.0 {
                prev_sig
            } else if curr > 0.0 {
                1.0
            } else if curr < 0.0 {
                -1.0
            } else {
                0.0
            }
        };
        prev_sig = sig;
        out.push(sig);
    }
    out
}

/// Returns `(up_markers, down_markers)` placed on the multiplier curve whenever `sig_mult`
/// flips or the multiplier steps in the direction of `sig_mult`:
/// `^` (green) for bullish `sig_mult > 0`, `v` (red) for bearish `sig_mult < 0`.
pub fn sig_mult_markers(mults: &[f64], sig_mults: &[f64]) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let mut up = Vec::new();
    let mut down = Vec::new();
    let n = mults.len().min(sig_mults.len());
    for i in 1..n {
        let sig_changed = (sig_mults[i] - sig_mults[i - 1]).abs() > 1e-9;
        let mult_changed = (mults[i] - mults[i - 1]).abs() > 1e-9;
        if sig_changed || mult_changed {
            if sig_mults[i] > 0.0 {
                up.push([i as f64, mults[i]]);
            } else if sig_mults[i] < 0.0 {
                down.push([i as f64, mults[i]]);
            }
        }
    }
    (up, down)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(high: f64, low: f64, close: f64) -> PriceBar {
        PriceBar {
            date: "2026-01-01".to_string(),
            open: close,
            high,
            low,
            close,
            volume: 0,
            support: None,
            resistance: None,
            trend: None,
            ci: None,
            multiplier: None,
            ..Default::default()
        }
    }

    #[test]
    fn test_drawdown_series_and_max() {
        let equity = [100.0, 120.0, 90.0, 108.0, 130.0, 104.0];
        let dd = drawdown_series(&equity);
        assert!((dd[0] - 0.0).abs() < 1e-9);
        assert!((dd[1] - 0.0).abs() < 1e-9);
        assert!((dd[2] - 25.0).abs() < 1e-9);
        assert!((dd[3] - 10.0).abs() < 1e-9);
        assert!((dd[4] - 0.0).abs() < 1e-9);
        assert!((dd[5] - 20.0).abs() < 1e-9);
        assert!((max_drawdown_pct(&equity) - 25.0).abs() < 1e-9);
        assert_eq!(max_drawdown_pct(&[]), 0.0);
    }

    #[test]
    fn test_simple_moving_average() {
        let prices = [10.0, 12.0, 14.0, 16.0];
        let sma = simple_moving_average(&prices, 3);
        assert_eq!(sma[0], None);
        assert_eq!(sma[1], None);
        assert!((sma[2].unwrap() - 12.0).abs() < 1e-9);
        assert!((sma[3].unwrap() - 14.0).abs() < 1e-9);
        assert_eq!(simple_moving_average(&prices, 0), vec![None; 4]);
    }

    #[test]
    fn test_average_true_range_and_trailing_stop() {
        let bars = [
            bar(10.0, 8.0, 9.0),  // TR = 2.0
            bar(12.0, 9.0, 11.0), // TR = max(3, 3, 0) = 3.0
            bar(11.0, 7.0, 8.0),  // TR = max(4, 0, 4) = 4.0
            bar(10.0, 8.0, 9.5),  // TR = max(2, 2, 0) = 2.0
        ];
        // Initial 3-bar ATR = (2 + 3 + 4) / 3 = 3.0; Wilder step 4: (3*2 + 2) / 3 = 8/3
        let atr = average_true_range(&bars, 3).unwrap();
        assert!((atr - (8.0 / 3.0)).abs() < 1e-9);
        assert_eq!(average_true_range(&bars[..2], 3), None);
        assert_eq!(average_true_range(&bars, 0), None);

        assert!((trailing_stop_level(100.0, 2.5, 2.0, true) - 95.0).abs() < 1e-9);
        assert!((trailing_stop_level(100.0, 2.5, 2.0, false) - 105.0).abs() < 1e-9);
    }

    #[test]
    fn test_position_size_by_risk() {
        // $10,000 equity, 1% risk = $100; entry $50, stop $45 -> $5/share risk => 20 shares
        assert_eq!(position_size_by_risk(10_000.0, 1.0, 50.0, 45.0), 20);
        // Zero or invalid inputs safely return 0
        assert_eq!(position_size_by_risk(10_000.0, 1.0, 50.0, 50.0), 0);
        assert_eq!(position_size_by_risk(0.0, 1.0, 50.0, 45.0), 0);
    }

    #[test]
    fn test_softmax_confidence() {
        let equal = softmax_confidence(&[1.0, 1.0, 1.0]).unwrap();
        assert!((equal - (1.0 / 3.0)).abs() < 1e-9);

        // Large logits remain numerically stable
        let confident = softmax_confidence(&[1000.0, 1002.0, 999.0]).unwrap();
        let expected = 1.0 / (1.0 + (-2.0_f64).exp() + (-3.0_f64).exp());
        assert!((confident - expected).abs() < 1e-9);

        assert_eq!(softmax_confidence(&[]), None);
        assert_eq!(softmax_confidence(&[1.0, f64::NAN]), None);
    }

    #[test]
    fn test_trend_regime_parsing_and_classification() {
        assert_eq!(
            TrendRegime::from_label("bullish"),
            Some(TrendRegime::Bullish)
        );
        assert_eq!(TrendRegime::from_label("UP"), Some(TrendRegime::Bullish));
        assert_eq!(
            TrendRegime::from_label("Congested"),
            Some(TrendRegime::Congested)
        );
        assert_eq!(
            TrendRegime::from_label("sideways"),
            Some(TrendRegime::Congested)
        );
        assert_eq!(
            TrendRegime::from_label("BEARISH"),
            Some(TrendRegime::Bearish)
        );
        assert_eq!(TrendRegime::from_label("down"), Some(TrendRegime::Bearish));
        assert_eq!(TrendRegime::from_label("unknown"), None);

        assert_eq!(TrendRegime::from_ci(25.0), TrendRegime::Bullish);
        assert_eq!(TrendRegime::from_ci(20.0), TrendRegime::Bullish);
        assert_eq!(TrendRegime::from_ci(0.0), TrendRegime::Congested);
        assert_eq!(TrendRegime::from_ci(-19.9), TrendRegime::Congested);
        assert_eq!(TrendRegime::from_ci(-20.0), TrendRegime::Bearish);

        let prices = [100.0, 100.1, 100.0, 103.0, 96.0];
        let auto = classify_price_trends(&prices, 3);
        assert_eq!(auto[0], TrendRegime::Congested);
        assert_eq!(auto[1], TrendRegime::Congested);
        assert_eq!(auto[3], TrendRegime::Bullish);
        assert_eq!(auto[4], TrendRegime::Bearish);

        let mut b0 = bar(101.0, 99.0, 100.0);
        b0.trend = Some("BEARISH".to_string());
        let mut b1 = bar(102.0, 99.0, 100.0);
        b1.ci = Some(10.0);
        let mut b2 = bar(105.0, 100.0, 104.0);
        b2.ci = Some(28.0);
        let resolved = classify_bar_trends(&[b0, b1, b2], 3);
        assert_eq!(
            resolved,
            vec![
                TrendRegime::Bearish,
                TrendRegime::Congested,
                TrendRegime::Bullish
            ]
        );
    }

    #[test]
    fn test_ci_multiplier_and_sig_mult_markers() {
        let mut bars = vec![
            bar(101.0, 99.0, 100.0),
            bar(102.0, 99.0, 101.0),
            bar(103.0, 100.0, 102.0),
            bar(101.0, 97.0, 98.0),
            bar(99.0, 95.0, 96.0),
        ];
        bars[0].ci = Some(0.0);
        bars[0].multiplier = Some(0.0);
        bars[0].sig_mult = Some(1.0);
        bars[1].ci = Some(24.0);
        bars[1].multiplier = Some(4.0);
        bars[1].sig_mult = Some(1.0);
        bars[2].ci = Some(32.0);
        bars[2].multiplier = Some(4.0); // unchanged mult & sig_mult -> no marker
        bars[2].sig_mult = Some(1.0);
        bars[3].ci = Some(-28.0);
        bars[3].multiplier = Some(-5.0);
        bars[3].sig_mult = Some(-1.0);
        bars[4].ci = Some(-64.0);
        bars[4].multiplier = Some(-8.0);
        bars[4].sig_mult = Some(-1.0);

        let ci = resolve_ci_series(&bars, 3);
        assert_eq!(ci.len(), 5);
        assert!((ci[0] - 0.0).abs() < 1e-9);
        assert!((ci[4] - (-64.0)).abs() < 1e-9);

        let mults = resolve_multiplier_series(&bars, &ci);
        assert_eq!(mults, vec![0.0, 4.0, 4.0, -5.0, -8.0]);

        let sig_mults = resolve_sig_mult_series(&bars, &mults);
        assert_eq!(sig_mults, vec![1.0, 1.0, 1.0, -1.0, -1.0]);

        let (up, down) = sig_mult_markers(&mults, &sig_mults);
        assert_eq!(up, vec![[1.0, 4.0]]);
        assert_eq!(down, vec![[3.0, -5.0], [4.0, -8.0]]);
    }

    #[test]
    fn test_rolling_sma_handles_non_finite_recovery() {
        let prices = vec![10.0, f64::NAN, 20.0, 30.0, 40.0];
        let sma = simple_moving_average(&prices, 2);
        assert!(sma[0].is_none());
        assert!(sma[1].unwrap().is_nan());
        assert!(sma[2].unwrap().is_nan());
        assert!((sma[3].unwrap() - 25.0).abs() < 1e-9);
        assert!((sma[4].unwrap() - 35.0).abs() < 1e-9);
    }
}
