use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_TRADE_LOG_JSONL: &str = ".trade_training_log.jsonl";
pub const DEFAULT_TRADE_LOG_CSV: &str = ".trade_training_log.csv";

/// Single ML/RL-ready trade execution record capturing the full market state,
/// position transition, execution details, and realized P&L at the moment of trade.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrainingTradeRecord {
    pub timestamp_unix_ms: u64,
    pub bar_date: String,
    pub tick: usize,
    pub data_source: String,
    pub api_profile: String,
    pub synced_to_api: bool,

    // Action & position transition
    pub symbol: String,
    pub action: String,
    pub qty: u32,
    pub price: f64,
    pub notional: f64,
    pub shares_before: i64,
    pub shares_after: i64,
    pub avg_cost_before: f64,
    pub avg_cost_after: f64,
    pub realized_pnl: f64,
    pub cash_after: f64,
    pub equity_after: f64,

    // Market & indicator features at execution time (s_t)
    pub trend: String,
    pub ci: f64,
    pub multiplier: f64,
    pub sig_mult: f64,
    pub sma_20: Option<f64>,
    pub atr_14: Option<f64>,
    pub support_30: Option<f64>,
    pub resistance_30: Option<f64>,
    pub rsi: Option<f64>,

    // Policy comparison features
    pub companion_action: String,
    pub companion_confidence: f64,
    pub api_model_action: Option<String>,
    pub api_model_confidence: Option<f64>,
}

/// Summary metrics over all logged training trades.
#[derive(Debug, Clone, Copy, Default)]
pub struct TrainingLogStats {
    pub total_trades: usize,
    pub closed_trades: usize,
    pub winning_trades: usize,
    pub total_realized_pnl: f64,
}

impl TrainingLogStats {
    pub fn win_rate_pct(self) -> f64 {
        if self.closed_trades == 0 {
            0.0
        } else {
            (self.winning_trades as f64 / self.closed_trades as f64) * 100.0
        }
    }
}

/// Append-only JSONL trade execution logger with in-memory cache and CSV export
/// for offline ML / RL model training and Companion Agent replay.
/// Maximum JSONL trade-log file size loaded into memory (`50 MiB`).
pub const MAX_TRADE_LOG_BYTES: u64 = 50 * 1024 * 1024;
/// Maximum number of trade-log records loaded into memory.
pub const MAX_TRADE_LOG_RECORDS: usize = 200_000;

#[derive(Debug, Clone, Default)]
pub struct TradeTrainingLogger {
    pub records: Vec<TrainingTradeRecord>,
    pub skipped_invalid_lines: usize,
    pub first_invalid_line: Option<usize>,
    pub truncated_by_limit: bool,
}

impl TradeTrainingLogger {
    pub fn now_unix_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    /// Loads existing JSONL records from `path` (missing file returns an empty logger),
    /// enforcing file-size/record caps and tracking any malformed lines instead of silently dropping them.
    pub fn load_jsonl(path: &Path) -> Self {
        let Ok(meta) = fs::metadata(path) else {
            return Self::default();
        };
        if meta.len() > MAX_TRADE_LOG_BYTES {
            return Self {
                records: Vec::new(),
                skipped_invalid_lines: 0,
                first_invalid_line: None,
                truncated_by_limit: true,
            };
        }
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut records = Vec::new();
        let mut skipped_invalid_lines = 0usize;
        let mut first_invalid_line = None;
        let mut truncated_by_limit = false;

        for (idx, line) in raw.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            if records.len() >= MAX_TRADE_LOG_RECORDS {
                truncated_by_limit = true;
                break;
            }
            match serde_json::from_str::<TrainingTradeRecord>(line) {
                Ok(rec) => records.push(rec),
                Err(_) => {
                    skipped_invalid_lines += 1;
                    if first_invalid_line.is_none() {
                        first_invalid_line = Some(idx + 1);
                    }
                }
            }
        }
        Self {
            records,
            skipped_invalid_lines,
            first_invalid_line,
            truncated_by_limit,
        }
    }

    /// Appends a single record to memory and to the append-only JSONL file on disk.
    pub fn record_and_append(
        &mut self,
        path: &Path,
        record: TrainingTradeRecord,
    ) -> Result<(), String> {
        let json_line = serde_json::to_string(&record)
            .map_err(|e| format!("Failed to serialize training trade record: {e}"))?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|e| format!("Failed to open {}: {e}", path.display()))?;
        writeln!(file, "{json_line}")
            .map_err(|e| format!("Failed to append to {}: {e}", path.display()))?;
        self.records.push(record);
        Ok(())
    }

    /// Exports all logged records to a flat CSV file ready for pandas / PyTorch / scikit-learn.
    pub fn export_csv(&self, path: &Path) -> Result<usize, String> {
        let mut out = String::from(
            "timestamp_unix_ms,bar_date,tick,data_source,api_profile,synced_to_api,\
             symbol,action,qty,price,notional,shares_before,shares_after,\
             avg_cost_before,avg_cost_after,realized_pnl,cash_after,equity_after,\
             trend,ci,multiplier,sig_mult,sma_20,atr_14,support_30,resistance_30,rsi,\
             companion_action,companion_confidence,api_model_action,api_model_confidence\n",
        );

        let opt_f64 = |v: Option<f64>| v.map(|x| format!("{x:.6}")).unwrap_or_default();

        for r in &self.records {
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{:.4},{:.4},{},{},{:.4},{:.4},{:.4},{:.4},{:.4},{},{:.4},{:.2},{:.0},{},{},{},{},{},{},{:.4},{},{}\n",
                r.timestamp_unix_ms,
                csv_escape(&r.bar_date),
                r.tick,
                csv_escape(&r.data_source),
                csv_escape(&r.api_profile),
                r.synced_to_api,
                csv_escape(&r.symbol),
                csv_escape(&r.action),
                r.qty,
                r.price,
                r.notional,
                r.shares_before,
                r.shares_after,
                r.avg_cost_before,
                r.avg_cost_after,
                r.realized_pnl,
                r.cash_after,
                r.equity_after,
                csv_escape(&r.trend),
                r.ci,
                r.multiplier,
                r.sig_mult,
                opt_f64(r.sma_20),
                opt_f64(r.atr_14),
                opt_f64(r.support_30),
                opt_f64(r.resistance_30),
                opt_f64(r.rsi),
                csv_escape(&r.companion_action),
                r.companion_confidence,
                r.api_model_action.as_deref().map(csv_escape).unwrap_or_default(),
                opt_f64(r.api_model_confidence),
            ));
        }

        fs::write(path, out).map_err(|e| format!("Failed to write CSV {}: {e}", path.display()))?;
        Ok(self.records.len())
    }

    /// Clears both the in-memory records and the JSONL file on disk.
    pub fn clear(&mut self, path: &Path) -> Result<(), String> {
        self.records.clear();
        if path.exists() {
            fs::remove_file(path)
                .map_err(|e| format!("Failed to remove {}: {e}", path.display()))?;
        }
        Ok(())
    }

    pub fn stats(&self) -> TrainingLogStats {
        let mut s = TrainingLogStats {
            total_trades: self.records.len(),
            ..Default::default()
        };
        for r in &self.records {
            let is_closing = r.realized_pnl.abs() > 1e-9
                || (r.shares_before > 0 && r.shares_after < r.shares_before)
                || (r.shares_before < 0 && r.shares_after > r.shares_before);
            if is_closing {
                s.closed_trades += 1;
                s.total_realized_pnl += r.realized_pnl;
                if r.realized_pnl > 0.0 {
                    s.winning_trades += 1;
                }
            }
        }
        s
    }
}

/// Escapes a text field for CSV export and neutralizes spreadsheet formula injection
/// (fields starting with `=`, `+`, `-`, `@`, `\t`, or `\r`).
fn csv_escape(raw: &str) -> String {
    let trimmed_start = raw.trim_start_matches(' ');
    let needs_formula_guard = raw
        .chars()
        .next()
        .is_some_and(|c| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r'))
        || trimmed_start
            .chars()
            .next()
            .is_some_and(|c| matches!(c, '=' | '+' | '-' | '@'));
    let safe = if needs_formula_guard {
        format!("'{raw}")
    } else {
        raw.to_string()
    };
    if safe.contains(',') || safe.contains('"') || safe.contains('\n') || safe.contains('\r') {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_record(action: &str, before: i64, after: i64, pnl: f64) -> TrainingTradeRecord {
        TrainingTradeRecord {
            timestamp_unix_ms: 1_700_000_000_000,
            bar_date: "2026-12-04".to_string(),
            tick: 10,
            data_source: "HistoricalReplay".to_string(),
            api_profile: "Official".to_string(),
            synced_to_api: false,
            symbol: "NVDA".to_string(),
            action: action.to_string(),
            qty: 10,
            price: 138.81,
            notional: 1388.10,
            shares_before: before,
            shares_after: after,
            avg_cost_before: 150.0,
            avg_cost_after: if after == 0 { 0.0 } else { 138.81 },
            realized_pnl: pnl,
            cash_after: 10_111.90,
            equity_after: 10_111.90,
            trend: "BEARISH".to_string(),
            ci: -33.5,
            multiplier: -5.0,
            sig_mult: -1.0,
            sma_20: Some(157.0),
            atr_14: Some(9.38),
            support_30: Some(125.5),
            resistance_30: Some(186.6),
            rsi: Some(34.5),
            companion_action: "SELL".to_string(),
            companion_confidence: 0.72,
            api_model_action: Some("HOLD".to_string()),
            api_model_confidence: Some(0.21),
        }
    }

    #[test]
    fn test_jsonl_append_reload_csv_and_stats() {
        let jsonl_path = std::env::temp_dir().join("quant_vis_trade_log_test.jsonl");
        let csv_path = std::env::temp_dir().join("quant_vis_trade_log_test.csv");
        let _ = fs::remove_file(&jsonl_path);
        let _ = fs::remove_file(&csv_path);

        let mut logger = TradeTrainingLogger::default();
        logger
            .record_and_append(&jsonl_path, sample_record("SHORT", 0, -10, 0.0))
            .unwrap();
        logger
            .record_and_append(&jsonl_path, sample_record("COVER", -10, 0, 111.90))
            .unwrap();

        let reloaded = TradeTrainingLogger::load_jsonl(&jsonl_path);
        assert_eq!(reloaded.records.len(), 2);
        assert_eq!(reloaded.records[1].action, "COVER");

        let stats = reloaded.stats();
        assert_eq!(stats.total_trades, 2);
        assert_eq!(stats.closed_trades, 1);
        assert_eq!(stats.winning_trades, 1);
        assert!((stats.total_realized_pnl - 111.90).abs() < 1e-6);
        assert!((stats.win_rate_pct() - 100.0).abs() < 1e-6);

        let rows = reloaded.export_csv(&csv_path).unwrap();
        assert_eq!(rows, 2);
        let csv = fs::read_to_string(&csv_path).unwrap();
        assert!(csv.contains("timestamp_unix_ms,bar_date"));
        assert!(csv.contains("COVER,10,138.8100"));

        let _ = fs::remove_file(&jsonl_path);
        let _ = fs::remove_file(&csv_path);
    }

    #[test]
    fn test_csv_escape_neutralizes_formula_injection() {
        assert_eq!(csv_escape("=CMD|' /C calc'!A0"), "'=CMD|' /C calc'!A0");
        assert_eq!(csv_escape("+SUM(A1:A2)"), "'+SUM(A1:A2)");
        assert_eq!(csv_escape("-2+3"), "'-2+3");
        assert_eq!(csv_escape("@SUM(1,2)"), r#""'@SUM(1,2)""#);
        assert_eq!(csv_escape("  =1+1"), "'  =1+1");
        assert_eq!(csv_escape("NVDA"), "NVDA");
    }

    #[test]
    fn test_load_jsonl_surfaces_invalid_lines() {
        let dir = std::env::temp_dir();
        let path = dir.join("quant_vis_test_bad_lines.jsonl");
        let valid = serde_json::to_string(&sample_record("BUY", 0, 10, 0.0)).unwrap();
        fs::write(
            &path,
            format!("{valid}\nnot-valid-json\n{valid}\n{{broken\n"),
        )
        .unwrap();
        let loaded = TradeTrainingLogger::load_jsonl(&path);
        let _ = fs::remove_file(&path);
        assert_eq!(loaded.records.len(), 2);
        assert_eq!(loaded.skipped_invalid_lines, 2);
        assert_eq!(loaded.first_invalid_line, Some(2));
    }
}
