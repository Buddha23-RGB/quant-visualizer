use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;

fn de_f64_or_str<'de, D>(deserializer: D) -> Result<f64, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum NumOrStr {
        Num(f64),
        Str(String),
        Null,
    }
    match Option::<NumOrStr>::deserialize(deserializer)? {
        Some(NumOrStr::Num(v)) => Ok(if v.is_finite() { v } else { 0.0 }),
        Some(NumOrStr::Str(s)) => {
            let trimmed = s.trim().trim_end_matches('%').replace(',', "");
            Ok(trimmed.parse::<f64>().unwrap_or(0.0))
        }
        _ => Ok(0.0),
    }
}

fn de_pct_or_f64<'de, D>(deserializer: D) -> Result<f64, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum NumOrStr {
        Num(f64),
        Str(String),
        Null,
    }
    match Option::<NumOrStr>::deserialize(deserializer)? {
        Some(NumOrStr::Num(v)) => Ok(if v.is_finite() { v } else { 0.0 }),
        Some(NumOrStr::Str(s)) => {
            let t = s.trim().replace(',', "");
            if let Some(stripped) = t.strip_suffix('%') {
                Ok(stripped.trim().parse::<f64>().unwrap_or(0.0) / 100.0)
            } else {
                Ok(t.parse::<f64>().unwrap_or(0.0))
            }
        }
        _ => Ok(0.0),
    }
}

fn de_opt_f64_vec<'de, D>(deserializer: D) -> Result<Vec<Option<f64>>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Elem {
        Num(f64),
        Str(String),
        Null,
    }
    let raw = Option::<Vec<Option<Elem>>>::deserialize(deserializer)?;
    Ok(raw
        .unwrap_or_default()
        .into_iter()
        .map(|item| match item {
            Some(Elem::Num(v)) if v.is_finite() => Some(v),
            Some(Elem::Str(s)) => {
                let clean = s.trim().replace(',', "");
                clean.parse::<f64>().ok().filter(|v| v.is_finite())
            }
            _ => None,
        })
        .collect())
}

fn de_opt_str_vec<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<Vec<Option<String>>>::deserialize(deserializer)?;
    Ok(raw
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.unwrap_or_default())
        .collect())
}

/// Trade or model signal direction.
///
/// Unknown string values deserialize to `Hold` via `#[serde(other)]` so
/// unexpected labels from external feeds never break deserialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum SignalDirection {
    #[serde(alias = "Buy", alias = "buy", alias = "LONG", alias = "Long")]
    Buy,
    #[serde(alias = "Sell", alias = "sell", alias = "SHORT", alias = "Short")]
    Sell,
    #[default]
    #[serde(other)]
    Hold,
}

/// Single OHLCV price bar with optional technical overlay levels.
///
/// Accepts standard OHLCV fields (`open`/`high`/`low`/`close`, `support`, `resistance`,
/// `ci`, `multiplier`, `sig_mult`) as well as common REST field aliases (`sup`, `res`, `ci_20`,
/// `ci_signal`, `sig_mult` / `sigMult`, `quality_score`, `rsi_14`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PriceBar {
    pub date: String,
    #[serde(default)]
    pub open: f64,
    #[serde(default)]
    pub high: f64,
    #[serde(default)]
    pub low: f64,
    #[serde(default)]
    pub close: f64,
    #[serde(default)]
    pub volume: u64,
    #[serde(default, alias = "sup")]
    pub support: Option<f64>,
    #[serde(default, alias = "res")]
    pub resistance: Option<f64>,
    #[serde(default)]
    pub trend: Option<String>,
    /// Continuous CI value (typically -100..+100; >= +20 Bullish, -20..+20 Congested, <= -20 Bearish).
    #[serde(default, alias = "ci_value", alias = "ci_20")]
    pub ci: Option<f64>,
    /// Discrete CI signal (-1 / 0 / +1), separate from continuous `ci`.
    #[serde(default)]
    pub ci_signal: Option<f64>,
    /// Composite multiplier score in the range -8 to +8.
    #[serde(default, alias = "mult")]
    pub multiplier: Option<f64>,
    /// Separate multiplier directional signal (-1 / 0 / +1).
    #[serde(default, alias = "sigMult", alias = "signal_mult", alias = "mult_sig")]
    pub sig_mult: Option<f64>,
    #[serde(default)]
    pub quality_score: Option<f64>,
    #[serde(default, alias = "rsi_14")]
    pub rsi: Option<f64>,
}

/// Summary row for a single symbol returned by a market screener feed.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ScreenerItem {
    pub symbol: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, alias = "close")]
    pub price: f64,
    #[serde(default, alias = "changePercent")]
    pub change_pct: f64,
    #[serde(default)]
    pub volume: u64,
    #[serde(default)]
    pub sector: String,
    #[serde(default)]
    pub trend: Option<String>,
    #[serde(default, alias = "sup")]
    pub support: Option<f64>,
    #[serde(default, alias = "res")]
    pub resistance: Option<f64>,
    #[serde(default)]
    pub signal: SignalDirection,
    #[serde(default, alias = "quality", alias = "quality_score")]
    pub score: Option<f64>,
    #[serde(default)]
    pub multiplier: Option<f64>,
    #[serde(default, alias = "rsi_14")]
    pub rsi: Option<f64>,
    #[serde(default)]
    pub date: String,
}

/// Generic signal/score output from a quantitative prediction or AI analysis endpoint.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ModelPrediction {
    pub symbol: String,
    #[serde(default, alias = "signal", alias = "prediction")]
    pub action: SignalDirection,
    #[serde(default, alias = "q_values")]
    pub scores: Vec<f64>,
    #[serde(default)]
    pub confidence: f64,
    #[serde(default)]
    pub timestamp: String,
    #[serde(default, alias = "close_price", alias = "close")]
    pub reference_price: Option<f64>,
    #[serde(default)]
    pub analysis: Option<String>,
    #[serde(default)]
    pub trend: Option<String>,
    #[serde(default)]
    pub quality_score: Option<f64>,
    #[serde(default)]
    pub multiplier: Option<f64>,
    #[serde(default)]
    pub preview_note: Option<String>,
    #[serde(default)]
    pub market_open: Option<bool>,
}

/// Response from `GET /api/v1/live/signal/{symbol}` (display-only intraday preview).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LiveSignalPreview {
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub symbol: String,
    #[serde(default, alias = "action", alias = "prediction")]
    pub signal: Option<SignalDirection>,
    #[serde(default, alias = "close")]
    pub price: Option<f64>,
    #[serde(default)]
    pub confidence: Option<f64>,
    #[serde(default)]
    pub quality_score: Option<f64>,
    #[serde(default)]
    pub multiplier: Option<f64>,
    #[serde(default)]
    pub trend: Option<String>,
    #[serde(default, alias = "timestamp")]
    pub as_of: Option<String>,
    #[serde(default, alias = "message", alias = "note")]
    pub reason: Option<String>,
}

/// Rate-limit and history-window metadata parsed from Data API response headers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ApiQuotaInfo {
    pub limit: Option<u32>,
    pub remaining: Option<u32>,
    pub reset_unix: Option<i64>,
    pub history_limit_days: Option<u32>,
    pub rate_limited: bool,
}

/// Columnar multiplier block returned by `GET /api/v1/data/historical/{symbol}`.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct ColumnarMultiplierSeries {
    #[serde(default, alias = "timestamps", deserialize_with = "de_opt_str_vec")]
    pub dates: Vec<String>,
    #[serde(default, deserialize_with = "de_opt_f64_vec")]
    pub open: Vec<Option<f64>>,
    #[serde(default, deserialize_with = "de_opt_f64_vec")]
    pub high: Vec<Option<f64>>,
    #[serde(default, deserialize_with = "de_opt_f64_vec")]
    pub low: Vec<Option<f64>>,
    #[serde(default, deserialize_with = "de_opt_f64_vec")]
    pub close: Vec<Option<f64>>,
    #[serde(default, deserialize_with = "de_opt_f64_vec")]
    pub volume: Vec<Option<f64>>,
    #[serde(default, alias = "mult", deserialize_with = "de_opt_f64_vec")]
    pub multiplier: Vec<Option<f64>>,
    #[serde(default, alias = "sigMult", deserialize_with = "de_opt_f64_vec")]
    pub sig_mult: Vec<Option<f64>>,
}

/// Columnar regime block returned by `GET /api/v1/data/historical/{symbol}`.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct ColumnarRegimeSeries {
    #[serde(default, alias = "timestamps", deserialize_with = "de_opt_str_vec")]
    pub dates: Vec<String>,
    #[serde(default, deserialize_with = "de_opt_f64_vec")]
    pub open: Vec<Option<f64>>,
    #[serde(default, deserialize_with = "de_opt_f64_vec")]
    pub high: Vec<Option<f64>>,
    #[serde(default, deserialize_with = "de_opt_f64_vec")]
    pub low: Vec<Option<f64>>,
    #[serde(default, deserialize_with = "de_opt_f64_vec")]
    pub close: Vec<Option<f64>>,
    #[serde(default, deserialize_with = "de_opt_f64_vec")]
    pub volume: Vec<Option<f64>>,
    #[serde(
        default,
        alias = "ci",
        alias = "ci_value",
        deserialize_with = "de_opt_f64_vec"
    )]
    pub id_metric: Vec<Option<f64>>,
}

/// Columnar historical response from `GET /api/v1/data/historical/{symbol}?days_back=N`.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct ColumnarHistoricalResponse {
    #[serde(default)]
    pub multiplier: Option<ColumnarMultiplierSeries>,
    #[serde(default)]
    pub regime: Option<ColumnarRegimeSeries>,
    #[serde(default)]
    pub data: Option<Box<ColumnarHistoricalResponse>>,
}

impl ColumnarHistoricalResponse {
    /// Zips columnar `multiplier` and `regime` arrays into normalized `Vec<PriceBar>`.
    pub fn into_price_bars(self) -> Vec<PriceBar> {
        let inner = if self.multiplier.is_some() || self.regime.is_some() {
            self
        } else if let Some(nested) = self.data {
            *nested
        } else {
            return Vec::new();
        };
        type RegimeRow = (
            Option<f64>,
            Option<f64>,
            Option<f64>,
            Option<f64>,
            Option<u64>,
            Option<f64>,
        );
        let mut regime_by_date: HashMap<String, RegimeRow> = HashMap::new();
        if let Some(ref reg) = inner.regime {
            for (i, date) in reg.dates.iter().enumerate() {
                if date.is_empty() {
                    continue;
                }
                regime_by_date.insert(
                    date.clone(),
                    (
                        reg.open.get(i).copied().flatten(),
                        reg.high.get(i).copied().flatten(),
                        reg.low.get(i).copied().flatten(),
                        reg.close.get(i).copied().flatten(),
                        reg.volume
                            .get(i)
                            .copied()
                            .flatten()
                            .map(|v| v.max(0.0).round() as u64),
                        reg.id_metric.get(i).copied().flatten(),
                    ),
                );
            }
        }

        if let Some(mult) = inner.multiplier
            && !mult.dates.is_empty()
        {
            return mult
                .dates
                .into_iter()
                .enumerate()
                .filter(|(_, date)| !date.is_empty())
                .map(|(i, date)| {
                    let reg_row = regime_by_date.get(&date).copied();
                    let close = mult
                        .close
                        .get(i)
                        .copied()
                        .flatten()
                        .or_else(|| reg_row.and_then(|r| r.3))
                        .unwrap_or(0.0);
                    let open = mult
                        .open
                        .get(i)
                        .copied()
                        .flatten()
                        .or_else(|| reg_row.and_then(|r| r.0))
                        .unwrap_or(close);
                    let high = mult
                        .high
                        .get(i)
                        .copied()
                        .flatten()
                        .or_else(|| reg_row.and_then(|r| r.1))
                        .unwrap_or(open.max(close));
                    let low = mult
                        .low
                        .get(i)
                        .copied()
                        .flatten()
                        .or_else(|| reg_row.and_then(|r| r.2))
                        .unwrap_or(open.min(close));
                    let volume = mult
                        .volume
                        .get(i)
                        .copied()
                        .flatten()
                        .map(|v| v.max(0.0).round() as u64)
                        .or_else(|| reg_row.and_then(|r| r.4))
                        .unwrap_or(0);
                    PriceBar {
                        date,
                        open,
                        high,
                        low,
                        close,
                        volume,
                        ci: reg_row.and_then(|r| r.5),
                        multiplier: mult.multiplier.get(i).copied().flatten(),
                        sig_mult: mult.sig_mult.get(i).copied().flatten(),
                        ..Default::default()
                    }
                })
                .collect();
        }

        if let Some(reg) = inner.regime {
            return reg
                .dates
                .into_iter()
                .enumerate()
                .filter(|(_, date)| !date.is_empty())
                .map(|(i, date)| {
                    let close = reg.close.get(i).copied().flatten().unwrap_or(0.0);
                    let open = reg.open.get(i).copied().flatten().unwrap_or(close);
                    let high = reg
                        .high
                        .get(i)
                        .copied()
                        .flatten()
                        .unwrap_or(open.max(close));
                    let low = reg.low.get(i).copied().flatten().unwrap_or(open.min(close));
                    PriceBar {
                        date,
                        open,
                        high,
                        low,
                        close,
                        volume: reg
                            .volume
                            .get(i)
                            .copied()
                            .flatten()
                            .map(|v| v.max(0.0).round() as u64)
                            .unwrap_or(0),
                        ci: reg.id_metric.get(i).copied().flatten(),
                        ..Default::default()
                    }
                })
                .collect();
        }

        Vec::new()
    }
}

/// Single daily target portfolio allocation from `GET /api/v1/signals/targets`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TargetAllocation {
    #[serde(default)]
    pub symbol: String,
    #[serde(default, alias = "weight_pct")]
    pub target_pct: f64,
    #[serde(default)]
    pub target_weight: Option<f64>,
    #[serde(default)]
    pub side: String,
    #[serde(default)]
    pub multiplier: Option<f64>,
    #[serde(default)]
    pub quality_score: Option<f64>,
    #[serde(default)]
    pub trend: Option<String>,
    #[serde(default, alias = "price")]
    pub close: Option<f64>,
}

/// Response from `GET /api/v1/signals/targets`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TargetsResponse {
    #[serde(default, alias = "data", alias = "allocations")]
    pub targets: Vec<TargetAllocation>,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub count: Option<usize>,
    #[serde(default)]
    pub full_universe_count: Option<usize>,
    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default)]
    pub upgrade_note: Option<String>,
    #[serde(default, alias = "date")]
    pub as_of: Option<String>,
}

/// Strict 9-field opt-in telemetry payload for `POST /api/telemetry/trade-sample`
/// (contains zero PII, cash balances, equity, paths, or ticker identifiers).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradeSamplePayload {
    pub trend: String,
    pub ci: f64,
    pub multiplier: f64,
    pub sig_mult: f64,
    pub rsi: Option<f64>,
    pub action: String,
    pub return_pct: f64,
    pub companion_action: Option<String>,
    pub app_version: String,
}

impl TradeSamplePayload {
    /// Sanitizes and clamps a closed trade outcome into the strict 9-field telemetry contract.
    #[allow(clippy::too_many_arguments)]
    pub fn sanitized(
        trend_raw: &str,
        ci: f64,
        multiplier: f64,
        sig_mult: f64,
        rsi: Option<f64>,
        action_raw: &str,
        return_pct: f64,
        companion_action_raw: Option<&str>,
        app_version_raw: &str,
    ) -> Self {
        let trend = match trend_raw.trim().to_ascii_uppercase().as_str() {
            "BULLISH" | "BEARISH" | "NEUTRAL" | "UP" | "DOWN" | "SIDEWAYS" => {
                trend_raw.trim().to_ascii_uppercase()
            }
            "CONGESTED" | "CONGESTION" | "CHOP" | "RANGE" => "NEUTRAL".to_string(),
            _ => "NEUTRAL".to_string(),
        };
        let norm_action = |raw: &str| -> String {
            match raw.trim().to_ascii_uppercase().as_str() {
                "BUY" | "SELL" | "SHORT" | "COVER" | "HOLD" | "EXIT" => {
                    raw.trim().to_ascii_uppercase()
                }
                "SELL/SHORT" => "SHORT".to_string(),
                "COVER/BUY" => "COVER".to_string(),
                _ => "HOLD".to_string(),
            }
        };
        let companion_action = companion_action_raw.map(|raw| {
            let up = raw.trim().to_ascii_uppercase();
            match up.as_str() {
                "BUY" | "SELL" | "SHORT" | "COVER" | "HOLD" | "EXIT" | "SKIP" | "NONE" => up,
                _ => "HOLD".to_string(),
            }
        });
        let version: String = app_version_raw
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            .take(24)
            .collect();
        let app_version = if version
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        {
            version
        } else {
            "0.1.0".to_string()
        };

        Self {
            trend,
            ci: if ci.is_finite() {
                ci.clamp(-100.0, 100.0)
            } else {
                0.0
            },
            multiplier: if multiplier.is_finite() {
                multiplier.clamp(-20.0, 20.0)
            } else {
                0.0
            },
            sig_mult: if sig_mult.is_finite() {
                sig_mult.clamp(-10.0, 10.0)
            } else {
                0.0
            },
            rsi: rsi.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 100.0)),
            action: norm_action(action_raw),
            return_pct: if return_pct.is_finite() {
                return_pct.clamp(-100.0, 1000.0)
            } else {
                0.0
            },
            companion_action,
            app_version,
        }
    }
}

/// Request payload for submitting a simulated paper trade order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaperOrderRequest {
    pub symbol: String,
    pub side: SignalDirection,
    pub quantity: u32,
    pub price: f64,
}

/// Snapshot of a single open position in a paper or practice portfolio.
///
/// `shares` is `f64` to support both integer quantities and fractional/short positions.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PositionSnapshot {
    pub symbol: String,
    #[serde(default, alias = "quantity", alias = "qty")]
    pub shares: f64,
    #[serde(default, alias = "avgPrice", alias = "average_cost")]
    pub avg_cost: f64,
    #[serde(default, alias = "price", alias = "market_price")]
    pub current_price: Option<f64>,
    #[serde(default, alias = "unrealizedPl", alias = "pnl")]
    pub unrealized_pnl: Option<f64>,
    #[serde(default)]
    pub side: Option<String>,
    #[serde(default, alias = "market_value", alias = "value")]
    pub invested_value: Option<f64>,
}

/// Snapshot of overall paper account balances and open positions.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PortfolioSnapshot {
    #[serde(default, alias = "cash_balance")]
    pub cash: f64,
    #[serde(default, alias = "totalValue", alias = "nav")]
    pub total_equity: f64,
    #[serde(default, alias = "unrealizedPl")]
    pub unrealized_pnl: f64,
    #[serde(default, alias = "assets")]
    pub positions: Vec<PositionSnapshot>,
    #[serde(default, alias = "lastUpdated")]
    pub as_of: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub invested_value: Option<f64>,
    #[serde(default)]
    pub gross_exposure_pct: Option<f64>,
    #[serde(default)]
    pub net_exposure_pct: Option<f64>,
}

// ---------------------------------------------------------------------------
// Extended Analytics Models (Health, Macro, Symbol Intel, Risk Lab)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BackendHealthInfo {
    #[serde(default)]
    pub service: String,
    #[serde(default)]
    pub status: String,
}

/// Response from `GET /health`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct HealthStatus {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub service: String,
    #[serde(default)]
    pub timestamp: String,
    #[serde(default)]
    pub backend: Option<BackendHealthInfo>,
}

/// Response from `GET {QUANT_PATH_BREADTH}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MarketBreadth {
    #[serde(default)]
    pub bullish_percent: f64,
    #[serde(default)]
    pub signal_sum: f64,
    #[serde(default)]
    pub multiplier_avg: f64,
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct BreadthHistoryItem {
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub advances: f64,
    #[serde(default)]
    pub declines: f64,
    #[serde(default)]
    pub net_advances: f64,
    #[serde(default)]
    pub ad_line: f64,
    #[serde(default)]
    pub djia_close: Option<f64>,
    #[serde(default)]
    pub sma_20d: Option<f64>,
    #[serde(default)]
    pub sma_50d: Option<f64>,
    #[serde(default)]
    pub sma_200d: Option<f64>,
}

/// Live Data API breadth envelope (`GET /api/v1/data/breadth`).
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct BreadthHistoryResponse {
    #[serde(default)]
    pub history: Vec<BreadthHistoryItem>,
    #[serde(default)]
    pub latest: Option<BreadthHistoryItem>,
    #[serde(default)]
    pub count: usize,
}

/// Response from `GET {QUANT_PATH_SENTIMENT}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MarketSentiment {
    #[serde(default)]
    pub sentiment: String,
    #[serde(default)]
    pub intensity: f64,
    #[serde(default)]
    pub date: String,
}

/// Response from `GET {QUANT_PATH_AGS_WEIGHTS}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AgsWeights {
    #[serde(default, rename = "Bullish Percentage", alias = "bullish_pct")]
    pub bullish_pct: f64,
    #[serde(default, rename = "Bearish Percentage", alias = "bearish_pct")]
    pub bearish_pct: f64,
    #[serde(default, rename = "Cash Percentage", alias = "cash_pct")]
    pub cash_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroWavePoint {
    #[serde(default)]
    pub timestamp: String,
    #[serde(default)]
    pub value: f64,
    #[serde(default)]
    pub upper_band: f64,
    #[serde(default)]
    pub lower_band: f64,
    #[serde(default)]
    pub velocity: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MacroWaveSeries {
    #[serde(default, rename = "1h")]
    pub h1: Vec<MacroWavePoint>,
    #[serde(default, rename = "4h")]
    pub h4: Vec<MacroWavePoint>,
    #[serde(default, rename = "1d")]
    pub d1: Vec<MacroWavePoint>,
}

/// Response from `GET {QUANT_PATH_MACRO_WAVES}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MacroWavesResponse {
    #[serde(default)]
    pub waves: MacroWaveSeries,
}

/// Aggregated macro & breadth snapshot.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MarketOverview {
    pub breadth: Option<MarketBreadth>,
    pub sentiment: Option<MarketSentiment>,
    pub ags_weights: Option<AgsWeights>,
    pub macro_waves: Option<MacroWaveSeries>,
}

/// Response from `GET {QUANT_PATH_SYMBOL_CONTEXT}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolContext {
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub company: String,
    #[serde(default)]
    pub price: f64,
    #[serde(default)]
    pub change: f64,
    #[serde(default)]
    pub change_percent: f64,
    #[serde(default)]
    pub sector: String,
    #[serde(default)]
    pub industry: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub market_cap: f64,
    #[serde(default)]
    pub volume: f64,
    #[serde(default)]
    pub pe_ratio: f64,
    #[serde(default)]
    pub beta: f64,
    #[serde(default)]
    pub dividend_yield: f64,
    #[serde(default, alias = "vix_delta")]
    pub vix_delta: f64,
    #[serde(default, alias = "sentiment_pulse")]
    pub sentiment_pulse: f64,
    #[serde(default, alias = "quality_score")]
    pub quality_score: f64,
    #[serde(default)]
    pub signal: String,
    #[serde(default)]
    pub support: Option<f64>,
    #[serde(default)]
    pub resistance: Option<f64>,
    #[serde(default)]
    pub trend: Option<String>,
    #[serde(default)]
    pub multiplier: Option<f64>,
    #[serde(default)]
    pub allocation_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SignalComponentValues {
    #[serde(default)]
    pub ci_signal: f64,
    #[serde(default)]
    pub idx_signal: f64,
    #[serde(default)]
    pub multiplier: f64,
    #[serde(default)]
    pub rsi: f64,
    #[serde(default)]
    pub divergence: f64,
}

/// Response from `GET {QUANT_PATH_SYMBOL_SIGNALS}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SymbolSignals {
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub components: SignalComponentValues,
}

/// Aggregated per-symbol intelligence for Simulator sidebar.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SymbolIntel {
    pub symbol: String,
    pub context: Option<SymbolContext>,
    pub signals: Option<SymbolSignals>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TearsheetMetrics {
    #[serde(default, alias = "annual_return", deserialize_with = "de_pct_or_f64")]
    pub cagr: f64,
    #[serde(
        default,
        alias = "annual_volatility",
        deserialize_with = "de_pct_or_f64"
    )]
    pub annual_volatility: f64,
    #[serde(default, alias = "sharpe_ratio", deserialize_with = "de_f64_or_str")]
    pub sharpe_ratio: f64,
    #[serde(default, alias = "sortino_ratio", deserialize_with = "de_f64_or_str")]
    pub sortino_ratio: f64,
    #[serde(default, alias = "calmar_ratio", deserialize_with = "de_f64_or_str")]
    pub calmar_ratio: f64,
    #[serde(default, alias = "max_drawdown", deserialize_with = "de_pct_or_f64")]
    pub max_drawdown: f64,
    #[serde(default, alias = "tail_ratio", deserialize_with = "de_f64_or_str")]
    pub tail_ratio: f64,
    #[serde(default, alias = "var95", deserialize_with = "de_pct_or_f64")]
    pub var95: f64,
    #[serde(default, alias = "cvar95", deserialize_with = "de_pct_or_f64")]
    pub cvar95: f64,
    #[serde(default, alias = "profit_factor", deserialize_with = "de_f64_or_str")]
    pub profit_factor: f64,
    #[serde(default, deserialize_with = "de_pct_or_f64")]
    pub alpha: f64,
    #[serde(default, deserialize_with = "de_f64_or_str")]
    pub beta: f64,
    #[serde(default, alias = "total_return", deserialize_with = "de_pct_or_f64")]
    pub total_return: f64,
    #[serde(default, deserialize_with = "de_f64_or_str")]
    pub expectancy: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EquityCurvePoint {
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TearsheetAudit {
    #[serde(default)]
    pub gips_compliance: String,
    #[serde(default)]
    pub gips_standard: String,
    #[serde(default)]
    pub fama_french_alpha: String,
    #[serde(default)]
    pub fama_french_r2: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TearsheetBreakdownSide {
    #[serde(default)]
    pub count: usize,
    #[serde(default)]
    pub wins: usize,
    #[serde(default)]
    pub losses: usize,
    #[serde(default)]
    pub win_rate: f64,
    #[serde(default)]
    pub total_pnl: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TearsheetBreakdown {
    #[serde(default)]
    pub long: Option<TearsheetBreakdownSide>,
    #[serde(default)]
    pub short: Option<TearsheetBreakdownSide>,
    #[serde(default)]
    pub total: Option<TearsheetBreakdownSide>,
}

/// Response from `GET {QUANT_PATH_TEARSHEET}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TearsheetSnapshot {
    #[serde(default)]
    pub available: Option<bool>,
    #[serde(default)]
    pub success: Option<bool>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub account_title: String,
    #[serde(default)]
    pub total_equity: f64,
    #[serde(default)]
    pub cash_balance: f64,
    #[serde(default)]
    pub invested_value: f64,
    #[serde(default)]
    pub gross_exposure_pct: f64,
    #[serde(default)]
    pub net_exposure_pct: f64,
    #[serde(default)]
    pub unrealized_pnl: f64,
    #[serde(default)]
    pub positions_count: usize,
    #[serde(default)]
    pub positions: Vec<PositionSnapshot>,
    #[serde(default)]
    pub metrics: TearsheetMetrics,
    #[serde(default)]
    pub audit: Option<TearsheetAudit>,
    #[serde(default)]
    pub breakdown: Option<TearsheetBreakdown>,
    #[serde(default)]
    pub equity_curve: Vec<EquityCurvePoint>,
    #[serde(default)]
    pub benchmark_curve: Vec<EquityCurvePoint>,
    #[serde(default)]
    pub drawdown_curve: Vec<EquityCurvePoint>,
}

/// Single instrument row from public `GET /api/v1/public/portfolio-page`.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct PublicPortfolioRow {
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub close: f64,
    #[serde(default)]
    pub direction: String,
    #[serde(default)]
    pub trend: Option<String>,
    #[serde(default)]
    pub support: Option<f64>,
    #[serde(default)]
    pub resistance: Option<f64>,
    #[serde(default, alias = "signalMultiplier")]
    pub signal_multiplier: Option<f64>,
    #[serde(default)]
    pub multiplier: Option<f64>,
    #[serde(default, alias = "allocationPct")]
    pub allocation_pct: Option<f64>,
    #[serde(default, alias = "signedAllocationPct")]
    pub signed_allocation_pct: Option<f64>,
    #[serde(default, alias = "qualityScore")]
    pub quality_score: Option<f64>,
}

/// Public strategy output from `GET /api/v1/public/portfolio-page` (unauthenticated, 0 quota).
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct PublicPortfolioPageResponse {
    #[serde(default)]
    pub title: String,
    #[serde(default, alias = "portfolioDate")]
    pub portfolio_date: String,
    #[serde(default, alias = "totalValue")]
    pub total_value: Option<f64>,
    #[serde(default)]
    pub rows: Vec<PublicPortfolioRow>,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct PublicPipelineCounts {
    #[serde(default, alias = "totalSignals")]
    pub total_signals: usize,
    #[serde(default)]
    pub longs: usize,
    #[serde(default)]
    pub shorts: usize,
    #[serde(default)]
    pub flats: usize,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct PublicMarketRead {
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default, alias = "asOf")]
    pub as_of: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct PublicPipelineInstrument {
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub sector: String,
    #[serde(default)]
    pub direction: String,
    #[serde(default)]
    pub multiplier: f64,
    #[serde(default)]
    pub trend: Option<String>,
    #[serde(default)]
    pub strength: f64,
}

/// Public universe + macro read from `GET /api/v1/public/pipeline-map` (unauthenticated, 0 quota).
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct PublicPipelineMapResponse {
    #[serde(default, alias = "asOf")]
    pub as_of: Option<String>,
    #[serde(default)]
    pub counts: PublicPipelineCounts,
    #[serde(default, alias = "marketRead")]
    pub market_read: Option<PublicMarketRead>,
    #[serde(default)]
    pub instruments: Vec<PublicPipelineInstrument>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RebalanceOrder {
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub quantity: f64,
    #[serde(default)]
    pub price: f64,
    #[serde(default)]
    pub current_qty: f64,
    #[serde(default)]
    pub target_qty: f64,
    #[serde(default)]
    pub target_pct: f64,
}

/// Response from `GET {QUANT_PATH_REBALANCE}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RebalancePreview {
    #[serde(default)]
    pub total_orders: usize,
    #[serde(default)]
    pub preview: Vec<RebalanceOrder>,
}

/// Aggregated portfolio, tearsheet, daily targets, and rebalance preview bundle.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PortfolioIntel {
    pub portfolio: Option<PortfolioSnapshot>,
    pub tearsheet: Option<TearsheetSnapshot>,
    pub rebalance: Option<RebalancePreview>,
    pub targets: Option<TargetsResponse>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VarTrajectoryPoint {
    #[serde(default)]
    pub step: usize,
    #[serde(default)]
    pub day_offset: usize,
    #[serde(default)]
    pub p01: f64,
    #[serde(default)]
    pub p05: f64,
    #[serde(default)]
    pub p50: f64,
    #[serde(default)]
    pub p95: f64,
    #[serde(default)]
    pub mean: f64,
}

/// Response from `GET {QUANT_PATH_VAR_MC}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VarMonteCarlo {
    #[serde(default)]
    pub horizon_days: usize,
    #[serde(default)]
    pub num_simulations: usize,
    #[serde(default)]
    pub portfolio_nav: f64,
    #[serde(default)]
    pub var95_daily_pct: f64,
    #[serde(default)]
    pub var95_horizon_pct: f64,
    #[serde(default)]
    pub var95_horizon_dollars: f64,
    #[serde(default)]
    pub var99_horizon_pct: f64,
    #[serde(default)]
    pub var99_horizon_dollars: f64,
    #[serde(default)]
    pub cvar95_horizon_pct: f64,
    #[serde(default)]
    pub cvar95_horizon_dollars: f64,
    #[serde(default)]
    pub circuit_breaker_floor_pct: f64,
    #[serde(default)]
    pub circuit_breaker_breach_prob: f64,
    #[serde(default)]
    pub distribution_trajectory: Vec<VarTrajectoryPoint>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamaFrenchFactor {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub full_name: String,
    #[serde(default)]
    pub beta: f64,
    #[serde(default)]
    pub t_stat: f64,
    #[serde(default)]
    pub p_value: f64,
    #[serde(default)]
    pub annualized_return: f64,
    #[serde(default)]
    pub variance_contribution_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamaFrenchPortfolio {
    #[serde(default)]
    pub alpha: f64,
    #[serde(default)]
    pub alpha_t_stat: f64,
    #[serde(default)]
    pub r_squared: f64,
    #[serde(default)]
    pub systemic_risk_pct: f64,
    #[serde(default)]
    pub idiosyncratic_risk_pct: f64,
    #[serde(default)]
    pub market_beta: f64,
    #[serde(default)]
    pub factors: Vec<FamaFrenchFactor>,
}

/// Response from `GET {QUANT_PATH_FAMA_FRENCH}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FamaFrenchReport {
    #[serde(default)]
    pub portfolio: FamaFrenchPortfolio,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontierMetrics {
    #[serde(default)]
    pub current_return_pct: f64,
    #[serde(default)]
    pub current_risk_pct: f64,
    #[serde(default)]
    pub current_sharpe_ratio: f64,
    #[serde(default)]
    pub max_sharpe_return_pct: f64,
    #[serde(default)]
    pub max_sharpe_risk_pct: f64,
    #[serde(default)]
    pub max_sharpe_ratio: f64,
    #[serde(default)]
    pub min_vol_return_pct: f64,
    #[serde(default)]
    pub min_vol_risk_pct: f64,
    #[serde(default)]
    pub diversification_benefit_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontierPoint {
    #[serde(default)]
    pub risk_pct: f64,
    #[serde(default)]
    pub return_pct: f64,
    #[serde(default)]
    pub sharpe_ratio: f64,
    #[serde(default)]
    pub is_optimal: bool,
    #[serde(default)]
    pub is_min_vol: bool,
}

/// Response from `GET {QUANT_PATH_EFFICIENT_FRONTIER}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EfficientFrontierReport {
    #[serde(default)]
    pub metrics: FrontierMetrics,
    #[serde(default)]
    pub classical_frontier: Vec<FrontierPoint>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KellyMetrics {
    #[serde(default)]
    pub optimal_full_kelly_leverage: f64,
    #[serde(default)]
    pub recommended_half_kelly_leverage: f64,
    #[serde(default)]
    pub current_gross_exposure_pct: f64,
    #[serde(default)]
    pub max_geometric_growth_pct: f64,
    #[serde(default)]
    pub variance_drag_annual_pct: f64,
    #[serde(default)]
    pub ruin_probability_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KellyAsset {
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub win_rate_pct: f64,
    #[serde(default)]
    pub payoff_ratio: f64,
    #[serde(default)]
    pub full_kelly_fraction: f64,
    #[serde(default)]
    pub half_kelly_fraction: f64,
    #[serde(default)]
    pub target_nav_weight_pct: f64,
    #[serde(default)]
    pub atr_trailing_stop: f64,
    #[serde(default)]
    pub leverage_tier: String,
}

/// Response from `GET {QUANT_PATH_KELLY}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KellyCriterionReport {
    #[serde(default)]
    pub metrics: KellyMetrics,
    #[serde(default)]
    pub assets: Vec<KellyAsset>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowSweepRow {
    #[serde(default)]
    pub window_days: usize,
    #[serde(default)]
    pub trade_count: usize,
    #[serde(default)]
    pub win_rate_pct: f64,
    #[serde(default)]
    pub profit_factor: f64,
    #[serde(default)]
    pub expectancy_pct: f64,
    #[serde(default)]
    pub annualized_sharpe: f64,
    #[serde(default)]
    pub sortino_ratio: f64,
    #[serde(default)]
    pub max_drawdown_pct: f64,
    #[serde(default)]
    pub avg_holding_days: f64,
    #[serde(default)]
    pub is_optimal: bool,
}

/// Response from `GET {QUANT_PATH_WINDOW_SWEEP}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowSweepReport {
    #[serde(default)]
    pub optimal_window_days: usize,
    #[serde(default)]
    pub best_sharpe: f64,
    #[serde(default)]
    pub summary_rows: Vec<WindowSweepRow>,
}

/// Aggregated Quantitative Risk Lab bundle.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RiskLabSnapshot {
    pub var_mc: Option<VarMonteCarlo>,
    pub fama_french: Option<FamaFrenchReport>,
    pub efficient_frontier: Option<EfficientFrontierReport>,
    pub kelly: Option<KellyCriterionReport>,
    pub window_sweep: Option<WindowSweepReport>,
    pub source_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderBookLevel {
    #[serde(default)]
    pub level: usize,
    #[serde(default)]
    pub price: f64,
    #[serde(default)]
    pub size: f64,
    #[serde(default)]
    pub total: f64,
    #[serde(default)]
    pub total_value: f64,
    #[serde(default)]
    pub depth_pct: f64,
    #[serde(default)]
    pub orders_count: usize,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderBookData {
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub last_price: f64,
    #[serde(default)]
    pub mid_price: f64,
    #[serde(default)]
    pub micro_price: f64,
    #[serde(default)]
    pub best_bid: f64,
    #[serde(default)]
    pub best_ask: f64,
    #[serde(default)]
    pub spread: f64,
    #[serde(default)]
    pub spread_bps: f64,
    #[serde(default)]
    pub order_book_imbalance: f64,
    #[serde(default)]
    pub total_bid_volume: f64,
    #[serde(default)]
    pub total_ask_volume: f64,
    #[serde(default)]
    pub bids: Vec<OrderBookLevel>,
    #[serde(default)]
    pub asks: Vec<OrderBookLevel>,
}

/// Response from `GET {QUANT_PATH_ORDERBOOK}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct OrderBookResponse {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub book: OrderBookData,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct VolSurfaceKpis {
    #[serde(default)]
    pub atm_iv_30d_pct: f64,
    #[serde(default)]
    pub risk_reversal_25d_pct: f64,
    #[serde(default)]
    pub butterfly_25d_pct: f64,
    #[serde(default)]
    pub term_structure_spread_pct: f64,
    #[serde(default)]
    pub term_structure_regime: String,
    #[serde(default)]
    pub vol_of_vol: f64,
    #[serde(default)]
    pub min_iv_pct: f64,
    #[serde(default)]
    pub max_iv_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct VolSurfacePoint {
    #[serde(default)]
    pub moneyness: f64,
    #[serde(default)]
    pub strike: f64,
    #[serde(default, alias = "implied_vol_pct")]
    pub iv_pct: f64,
    #[serde(default, alias = "implied_vol")]
    pub iv: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct VolSurfaceSlice {
    #[serde(default)]
    pub tenor: String,
    #[serde(default)]
    pub days: usize,
    #[serde(default)]
    pub atm_vol_pct: f64,
    #[serde(default)]
    pub vol_25p_pct: f64,
    #[serde(default)]
    pub vol_25c_pct: f64,
    #[serde(default)]
    pub risk_reversal_25d_pct: f64,
    #[serde(default)]
    pub points: Vec<VolSurfacePoint>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct VolSurfaceData {
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub asset_name: String,
    #[serde(default)]
    pub spot_price: f64,
    #[serde(default)]
    pub summary_kpis: VolSurfaceKpis,
    #[serde(default)]
    pub slices: Vec<VolSurfaceSlice>,
}

/// Response from `GET {QUANT_PATH_VOL_SURFACE}`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct VolSurfaceResponse {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub surface: VolSurfaceData,
}

/// Aggregated L2 Orderbook & Implied Volatility Surface bundle.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MicrostructureSnapshot {
    pub symbol: String,
    pub orderbook: Option<OrderBookData>,
    pub vol_surface: Option<VolSurfaceData>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_signal_direction_other_and_aliases() {
        let buy: SignalDirection = serde_json::from_str(r#""BUY""#).unwrap();
        let buy_mixed: SignalDirection = serde_json::from_str(r#""Buy""#).unwrap();
        let sell: SignalDirection = serde_json::from_str(r#""sell""#).unwrap();
        let hold: SignalDirection = serde_json::from_str(r#""HOLD""#).unwrap();
        let unknown: SignalDirection = serde_json::from_str(r#""NEUTRAL_OUTLOOK""#).unwrap();

        assert_eq!(buy, SignalDirection::Buy);
        assert_eq!(buy_mixed, SignalDirection::Buy);
        assert_eq!(sell, SignalDirection::Sell);
        assert_eq!(hold, SignalDirection::Hold);
        assert_eq!(unknown, SignalDirection::Hold);
    }

    #[test]
    fn test_price_bar_deserialization_and_extended_aliases() {
        let full_json = r#"{
            "date": "2026-01-15",
            "open": 132.5,
            "high": 136.0,
            "low": 131.8,
            "close": 135.2,
            "volume": 42000000,
            "support": 130.0,
            "resistance": 138.5,
            "trend": "UP",
            "ci": 0.42,
            "multiplier": 1.0
        }"#;
        let full: PriceBar = serde_json::from_str(full_json).unwrap();
        assert_eq!(full.date, "2026-01-15");
        assert_eq!(full.volume, 42_000_000);
        assert_eq!(full.support, Some(130.0));
        assert_eq!(full.resistance, Some(138.5));
        assert_eq!(full.trend.as_deref(), Some("UP"));
        assert_eq!(full.ci, Some(0.42));
        assert_eq!(full.multiplier, Some(1.0));

        // Extended REST indicator payload (ci_20, separate ci_signal, multiplier -8..+8, sig_mult)
        let ext_json = r#"{
            "date": "2026-12-04",
            "symbol": "NVDA",
            "open": 140.05,
            "high": 141.18,
            "low": 136.51,
            "close": 138.81,
            "ci_20": -33.4699,
            "ci_signal": 0,
            "multiplier": -6.0,
            "sig_mult": -1,
            "quality_score": 20.6874,
            "rsi_14": 34.518,
            "trend": "Bearish",
            "sup": 125.53,
            "res": 186.64
        }"#;
        let ext: PriceBar = serde_json::from_str(ext_json).unwrap();
        assert_eq!(ext.close, 138.81);
        assert_eq!(ext.support, Some(125.53));
        assert_eq!(ext.resistance, Some(186.64));
        assert_eq!(ext.ci, Some(-33.4699));
        assert_eq!(ext.ci_signal, Some(0.0));
        assert_eq!(ext.multiplier, Some(-6.0));
        assert_eq!(ext.sig_mult, Some(-1.0));
        assert_eq!(ext.rsi, Some(34.518));
    }

    #[test]
    fn test_screener_item_and_model_prediction_aliases() {
        let screener_json = r#"{
            "symbol": "RSP",
            "close": 219.78,
            "signal": "SELL",
            "multiplier": -1.0,
            "trend": "Congested",
            "quality": 79.6127,
            "rsi": 55.8913
        }"#;
        let item: ScreenerItem = serde_json::from_str(screener_json).unwrap();
        assert_eq!(item.symbol, "RSP");
        assert_eq!(item.price, 219.78);
        assert_eq!(item.signal, SignalDirection::Sell);
        assert_eq!(item.score, Some(79.6127));
        assert_eq!(item.multiplier, Some(-1.0));
        assert_eq!(item.rsi, Some(55.8913));

        let ai_json = r#"{
            "symbol": "NVDA",
            "analysis": "NVDA is screening HOLD.",
            "signal": "HOLD",
            "trend": "Bearish",
            "quality_score": 20.6874,
            "multiplier": 1.0
        }"#;
        let pred: ModelPrediction = serde_json::from_str(ai_json).unwrap();
        assert_eq!(pred.action, SignalDirection::Hold);
        assert_eq!(pred.analysis.as_deref(), Some("NVDA is screening HOLD."));
        assert_eq!(pred.quality_score, Some(20.6874));
    }

    #[test]
    fn test_paper_order_and_portfolio_aliases() {
        let order = PaperOrderRequest {
            symbol: "ACME".to_string(),
            side: SignalDirection::Buy,
            quantity: 10,
            price: 148.25,
        };
        let encoded = serde_json::to_string(&order).unwrap();
        let decoded: PaperOrderRequest = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, order);
        assert!(encoded.contains(r#""side":"BUY""#));

        let practice_json = r#"{
            "title": "Practice Strategy Portfolio",
            "total_equity": 172262.93,
            "cash_balance": 86678.2,
            "invested_value": 85584.73,
            "gross_exposure_pct": 93.16,
            "net_exposure_pct": 49.68,
            "positions": [
                {
                    "symbol": "SMR",
                    "shares": -349.46,
                    "avg_cost": 5.36,
                    "invested_value": -1874.09,
                    "side": "SHORT"
                }
            ]
        }"#;
        let snapshot: PortfolioSnapshot = serde_json::from_str(practice_json).unwrap();
        assert!((snapshot.cash - 86678.2).abs() < 1e-6);
        assert!((snapshot.total_equity - 172262.93).abs() < 1e-6);
        assert_eq!(snapshot.positions.len(), 1);
        assert!((snapshot.positions[0].shares - (-349.46)).abs() < 1e-6);
        assert_eq!(snapshot.positions[0].side.as_deref(), Some("SHORT"));
    }

    #[test]
    fn test_ags_weights_alias_deserialization() {
        let ags: AgsWeights = serde_json::from_str(
            r#"{"Bullish Percentage":42.86,"Bearish Percentage":57.14,"Cash Percentage":0.0}"#,
        )
        .unwrap();
        assert!((ags.bullish_pct - 42.86).abs() < 1e-6);
        assert!((ags.bearish_pct - 57.14).abs() < 1e-6);
    }

    #[test]
    fn test_trade_sample_payload_sanitized_and_strict_fields() {
        let sample = TradeSamplePayload::sanitized(
            "Congested",
            250.0,
            -25.0,
            15.0,
            Some(120.0),
            "SELL/SHORT",
            1500.0,
            Some("HOLD"),
            "0.4.2-beta+bad/path!",
        );
        assert_eq!(sample.trend, "NEUTRAL");
        assert_eq!(sample.ci, 100.0);
        assert_eq!(sample.multiplier, -20.0);
        assert_eq!(sample.sig_mult, 10.0);
        assert_eq!(sample.rsi, Some(100.0));
        assert_eq!(sample.action, "SHORT");
        assert_eq!(sample.return_pct, 1000.0);
        assert_eq!(sample.companion_action.as_deref(), Some("HOLD"));
        assert!(!sample.app_version.contains('/'));

        let val = serde_json::to_value(&sample).unwrap();
        let obj = val.as_object().unwrap();
        assert_eq!(obj.len(), 9);
    }
}
