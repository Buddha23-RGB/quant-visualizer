use crate::models::PriceBar;
use crate::provider::normalize_history_bars;
use std::collections::BTreeMap;
use std::path::Path;

/// Maximum local CSV/TSV file size loaded into memory (`25 MiB`).
pub const MAX_CSV_FILE_BYTES: u64 = 25 * 1024 * 1024;
/// Maximum number of CSV data rows processed in a single import.
pub const MAX_CSV_ROWS: usize = 250_000;

/// Options controlling local OHLCV CSV ingestion and accuracy adjustments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvImportOptions {
    /// When `true` and an `Adj Close` column is present, proportionally scale
    /// `Open`, `High`, `Low`, and `Close` by `adj_close / close` so candles stay
    /// geometrically consistent across historical splits and dividends.
    pub adjust_splits_using_adj_close: bool,
    /// Fallback symbol inferred from a file name (or user input) when the CSV
    /// does not include a `symbol` / `ticker` column.
    pub symbol_hint: Option<String>,
}

impl Default for CsvImportOptions {
    fn default() -> Self {
        Self {
            adjust_splits_using_adj_close: true,
            symbol_hint: None,
        }
    }
}

/// Structural and accuracy audit produced while scanning a local CSV dataset.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CsvDataAudit {
    pub detected_delimiter: char,
    pub total_data_rows: usize,
    pub valid_bars: usize,
    pub skipped_rows: usize,
    pub duplicate_dates: usize,
    pub was_reversed_order: bool,
    pub ohlc_anomalies_fixed: usize,
    pub adj_close_events: usize,
    pub adj_close_applied: bool,
    pub extreme_jump_dates: Vec<String>,
    pub date_gaps_over_7d: usize,
    pub has_quant_signals: bool,
    pub inferred_symbol: Option<String>,
    pub date_range: Option<(String, String)>,
    pub warnings: Vec<String>,
}

impl CsvDataAudit {
    pub fn is_clean(&self) -> bool {
        self.warnings.is_empty() && self.skipped_rows == 0 && self.ohlc_anomalies_fixed == 0
    }
}

/// Validated bars and accompanying data-quality audit from `parse_ohlcv_csv`.
#[derive(Debug, Clone, PartialEq)]
pub struct CsvImportResult {
    pub bars: Vec<PriceBar>,
    pub audit: CsvDataAudit,
}

#[derive(Debug, Clone, Copy, Default)]
struct ColumnMap {
    date: Option<usize>,
    open: Option<usize>,
    high: Option<usize>,
    low: Option<usize>,
    close: Option<usize>,
    adj_close: Option<usize>,
    volume: Option<usize>,
    ci: Option<usize>,
    multiplier: Option<usize>,
    sig_mult: Option<usize>,
    trend: Option<usize>,
    symbol: Option<usize>,
}

/// Infers a clean uppercase ticker symbol from a CSV path stem (e.g. `nvda_daily.csv` -> `NVDA`).
pub fn infer_symbol_from_path(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?.trim();
    if stem.is_empty() {
        return None;
    }
    let token = stem
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-')
        .find(|s| !s.is_empty())?;
    let up = token.to_ascii_uppercase();
    if up.len() <= 12 { Some(up) } else { None }
}

/// Parses and structurally audits an OHLCV CSV/TSV string for Historical Replay.
pub fn parse_ohlcv_csv(input: &str, options: &CsvImportOptions) -> Result<CsvImportResult, String> {
    if input.len() as u64 > MAX_CSV_FILE_BYTES {
        return Err(format!(
            "CSV input exceeds maximum allowed size ({} MiB)",
            MAX_CSV_FILE_BYTES / (1024 * 1024)
        ));
    }
    let cleaned = input.trim_start_matches('\u{feff}');
    let mut lines = cleaned
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty());

    let header_line = lines.next().ok_or_else(|| {
        "CSV input is empty (expected a header row and at least 5 bars)".to_string()
    })?;
    let delimiter = detect_delimiter(header_line);
    let headers = split_csv_line(header_line, delimiter);
    let cols = map_columns(&headers);

    if cols.date.is_none() || cols.close.is_none() {
        return Err(format!(
            "Missing required columns (`date`/`timestamp` and `close`). Found headers: [{}]",
            headers.join(", ")
        ));
    }

    let date_idx = cols.date.unwrap();
    let close_idx = cols.close.unwrap();
    let has_quant_signals = cols.ci.is_some() || cols.multiplier.is_some();

    let mut total_data_rows = 0usize;
    let mut skipped_rows = 0usize;
    let mut ohlc_anomalies_fixed = 0usize;
    let mut adj_close_events = 0usize;
    let mut inferred_symbol = options.symbol_hint.clone();
    let mut raw_rows: Vec<(String, PriceBar)> = Vec::new();

    for line in lines {
        total_data_rows += 1;
        if total_data_rows > MAX_CSV_ROWS {
            return Err(format!(
                "CSV exceeds maximum allowed row count ({MAX_CSV_ROWS} rows)"
            ));
        }
        let fields = split_csv_line(line, delimiter);
        let raw_date = fields.get(date_idx).map(|s| s.trim()).unwrap_or("");
        let Some(norm_date) = normalize_date_key(raw_date) else {
            skipped_rows += 1;
            continue;
        };

        let Some(mut close) = fields.get(close_idx).and_then(|s| parse_num(s)) else {
            skipped_rows += 1;
            continue;
        };
        if !close.is_finite() || close <= 0.0 {
            skipped_rows += 1;
            continue;
        }

        let mut open = cols
            .open
            .and_then(|i| fields.get(i))
            .and_then(|s| parse_num(s))
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(close);
        let mut high = cols
            .high
            .and_then(|i| fields.get(i))
            .and_then(|s| parse_num(s))
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or_else(|| open.max(close));
        let mut low = cols
            .low
            .and_then(|i| fields.get(i))
            .and_then(|s| parse_num(s))
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or_else(|| open.min(close));

        if let Some(adj_idx) = cols.adj_close
            && let Some(adj) = fields.get(adj_idx).and_then(|s| parse_num(s))
            && adj.is_finite()
            && adj > 0.0
        {
            let rel_diff = ((adj - close) / close).abs();
            if rel_diff > 0.005 {
                adj_close_events += 1;
            }
            if options.adjust_splits_using_adj_close && rel_diff > 1e-6 {
                let ratio = adj / close;
                open *= ratio;
                high *= ratio;
                low *= ratio;
                close = adj;
            }
        }

        let max_oc = open.max(close);
        let min_oc = open.min(close);
        if high < low || high + 1e-9 < max_oc || low - 1e-9 > min_oc {
            ohlc_anomalies_fixed += 1;
            if high < low {
                std::mem::swap(&mut high, &mut low);
            }
            high = high.max(max_oc);
            low = low.min(min_oc);
        }

        let volume = cols
            .volume
            .and_then(|i| fields.get(i))
            .and_then(|s| parse_num(s))
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| v.round() as u64)
            .unwrap_or(0);

        if inferred_symbol.is_none()
            && let Some(sym_idx) = cols.symbol
            && let Some(sym) = fields.get(sym_idx).map(|s| s.trim())
            && !sym.is_empty()
        {
            inferred_symbol = Some(sym.to_ascii_uppercase());
        }

        let bar = PriceBar {
            date: norm_date.clone(),
            open,
            high,
            low,
            close,
            volume,
            ci: cols
                .ci
                .and_then(|i| fields.get(i))
                .and_then(|s| parse_num(s)),
            multiplier: cols
                .multiplier
                .and_then(|i| fields.get(i))
                .and_then(|s| parse_num(s)),
            sig_mult: cols
                .sig_mult
                .and_then(|i| fields.get(i))
                .and_then(|s| parse_num(s)),
            trend: cols
                .trend
                .and_then(|i| fields.get(i))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            ..Default::default()
        };
        raw_rows.push((norm_date, bar));
    }

    if raw_rows.len() < 5 {
        return Err(format!(
            "Parsed only {} valid OHLCV bars ({} skipped); need at least 5 bars for replay.",
            raw_rows.len(),
            skipped_rows
        ));
    }

    let was_reversed_order = raw_rows.len() >= 2 && raw_rows[0].0 > raw_rows[raw_rows.len() - 1].0;

    // Sort oldest-first and deduplicate matching timestamps (keeping latest entry).
    let mut by_date: BTreeMap<String, PriceBar> = BTreeMap::new();
    let mut duplicate_dates = 0usize;
    for (key, bar) in raw_rows {
        if by_date.insert(key, bar).is_some() {
            duplicate_dates += 1;
        }
    }

    let bars = normalize_history_bars(by_date.into_values().collect());
    if bars.len() < 5 {
        return Err(format!(
            "Only {} unique bars remained after deduplication; need at least 5 bars.",
            bars.len()
        ));
    }

    let mut extreme_jump_dates = Vec::new();
    let mut date_gaps_over_7d = 0usize;
    for pair in bars.windows(2) {
        let prev = &pair[0];
        let curr = &pair[1];
        if prev.close > 0.0 {
            let pct_jump = ((curr.close - prev.close) / prev.close).abs();
            if pct_jump > 0.40 {
                extreme_jump_dates.push(format!(
                    "{} ({:+.1}%)",
                    curr.date,
                    (curr.close / prev.close - 1.0) * 100.0
                ));
            }
        }
        if let (Some(d1), Some(d2)) = (parse_ymd_days(&prev.date), parse_ymd_days(&curr.date))
            && d2 - d1 > 7
        {
            date_gaps_over_7d += 1;
        }
    }

    let mut warnings = Vec::new();
    if skipped_rows > 0 {
        warnings.push(format!(
            "Skipped {skipped_rows} malformed/missing/non-positive rows."
        ));
    }
    if duplicate_dates > 0 {
        warnings.push(format!(
            "Deduplicated {duplicate_dates} repeated timestamp rows (kept last entry)."
        ));
    }
    if ohlc_anomalies_fixed > 0 {
        warnings.push(format!(
            "Repaired {ohlc_anomalies_fixed} rows with inverted or out-of-bounds High/Low OHLC values."
        ));
    }
    if adj_close_events > 0 && !options.adjust_splits_using_adj_close {
        warnings.push(format!(
            "Detected {adj_close_events} rows where Adj Close differs >0.5% from Close; enable Split Adjustment to avoid split cliffs."
        ));
    }
    if !extreme_jump_dates.is_empty() {
        let sample: Vec<&str> = extreme_jump_dates
            .iter()
            .take(3)
            .map(String::as_str)
            .collect();
        warnings.push(format!(
            "Flagged {} large single-bar moves (>40%, possible unadjusted split or bad tick): {}",
            extreme_jump_dates.len(),
            sample.join(", ")
        ));
    }
    if date_gaps_over_7d > 0 {
        warnings.push(format!(
            "Detected {date_gaps_over_7d} multi-day gaps (>7 calendar days between bars)."
        ));
    }

    let date_range = match (bars.first(), bars.last()) {
        (Some(f), Some(l)) => Some((f.date.clone(), l.date.clone())),
        _ => None,
    };

    let audit = CsvDataAudit {
        detected_delimiter: delimiter,
        total_data_rows,
        valid_bars: bars.len(),
        skipped_rows,
        duplicate_dates,
        was_reversed_order,
        ohlc_anomalies_fixed,
        adj_close_events,
        adj_close_applied: options.adjust_splits_using_adj_close && adj_close_events > 0,
        extreme_jump_dates,
        date_gaps_over_7d,
        has_quant_signals,
        inferred_symbol,
        date_range,
        warnings,
    };

    Ok(CsvImportResult { bars, audit })
}

fn detect_delimiter(header_line: &str) -> char {
    let candidates = [
        (',', header_line.matches(',').count()),
        ('\t', header_line.matches('\t').count()),
        (';', header_line.matches(';').count()),
    ];
    candidates
        .into_iter()
        .max_by_key(|&(_, count)| count)
        .filter(|&(_, count)| count > 0)
        .map(|(ch, _)| ch)
        .unwrap_or(',')
}

fn split_csv_line(line: &str, delimiter: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                current.push('"');
                chars.next();
            } else {
                in_quotes = !in_quotes;
            }
        } else if ch == delimiter && !in_quotes {
            fields.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    fields.push(current.trim().to_string());
    fields
}

fn map_columns(headers: &[String]) -> ColumnMap {
    let mut map = ColumnMap::default();
    for (idx, raw) in headers.iter().enumerate() {
        let norm: String = raw
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        match norm.as_str() {
            "date" | "timestamp" | "time" | "datetime" | "period" if map.date.is_none() => {
                map.date = Some(idx);
            }
            "open" | "openprice" if map.open.is_none() => map.open = Some(idx),
            "high" | "highprice" if map.high.is_none() => map.high = Some(idx),
            "low" | "lowprice" if map.low.is_none() => map.low = Some(idx),
            "close" | "closeprice" | "last" | "price" if map.close.is_none() => {
                map.close = Some(idx);
            }
            "adjclose" | "adjustedclose" if map.adj_close.is_none() => map.adj_close = Some(idx),
            "volume" | "vol" if map.volume.is_none() => map.volume = Some(idx),
            "ci" | "cisignal" | "idmetric" if map.ci.is_none() => map.ci = Some(idx),
            "multiplier" | "mult" if map.multiplier.is_none() => map.multiplier = Some(idx),
            "sigmult" | "multsig" if map.sig_mult.is_none() => map.sig_mult = Some(idx),
            "trend" if map.trend.is_none() => map.trend = Some(idx),
            "symbol" | "ticker" if map.symbol.is_none() => map.symbol = Some(idx),
            _ => {}
        }
    }
    map
}

fn parse_num(raw: &str) -> Option<f64> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("nan")
        || trimmed.eq_ignore_ascii_case("null")
        || trimmed.eq_ignore_ascii_case("na")
        || trimmed == "-"
    {
        return None;
    }
    let clean: String = trimmed
        .chars()
        .filter(|&c| c != ',' && c != '$' && !c.is_ascii_whitespace())
        .collect();
    clean.parse::<f64>().ok()
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn normalize_date_key(raw: &str) -> Option<String> {
    let s = raw.trim().trim_matches('"');
    if s.len() < 8 {
        return None;
    }
    // Match YYYY-MM-DD or YYYY/MM/DD prefix (e.g. "2026-12-04 00:00:00-05:00" or ISO-8601)
    let prefix = s.get(0..10);
    if let Some(p) = prefix {
        let bytes = p.as_bytes();
        if (bytes[4] == b'-' || bytes[4] == b'/')
            && (bytes[7] == b'-' || bytes[7] == b'/')
            && let (Ok(y), Ok(m), Ok(d)) = (
                p[0..4].parse::<i32>(),
                p[5..7].parse::<u32>(),
                p[8..10].parse::<u32>(),
            )
            && (1900..=2100).contains(&y)
            && (1..=12).contains(&m)
            && (1..=days_in_month(y, m)).contains(&d)
        {
            return Some(format!("{y:04}-{m:02}-{d:02}"));
        }
    }

    // Match MM/DD/YYYY (common US broker export)
    let date_part = s.split([' ', 'T']).next().unwrap_or(s);
    let parts: Vec<&str> = date_part.split('/').collect();
    if parts.len() == 3
        && let (Ok(m), Ok(d), Ok(y)) = (
            parts[0].parse::<u32>(),
            parts[1].parse::<u32>(),
            parts[2].parse::<i32>(),
        )
        && (1900..=2100).contains(&y)
        && (1..=12).contains(&m)
        && (1..=days_in_month(y, m)).contains(&d)
    {
        return Some(format!("{y:04}-{m:02}-{d:02}"));
    }

    None
}

/// Converts `YYYY-MM-DD` to approximate days since epoch for calendar-gap detection.
fn parse_ymd_days(date: &str) -> Option<i64> {
    if date.len() < 10 {
        return None;
    }
    let y = date[0..4].parse::<i64>().ok()?;
    let m = date[5..7].parse::<i64>().ok()?;
    let d = date[8..10].parse::<i64>().ok()?;
    // Civil-from-days / Howard Hinnant epoch algorithm
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_csv_import_handles_yahoo_style_adj_close_reversed_and_validates_ohlc() {
        // Reversed (newest-first) export with Adj Close split adjustment (2:1 split before 2026-12-03),
        // one malformed NaN row, one duplicate date, and one inverted High/Low row.
        let csv = "\
Date,Open,High,Low,Close,Adj Close,Volume
2026-12-05,102.0,104.0,101.0,103.0,103.0,\"1,200,000\"
2026-12-04,100.0,99.0,102.0,101.0,101.0,950000
2026-12-03,200.0,204.0,198.0,202.0,101.0,1500000
2026-12-03,199.0,204.0,198.0,202.0,101.0,1500000
2026-12-02,bad,200.0,190.0,NaN,NaN,0
2026-12-01,196.0,198.0,192.0,197.0,98.5,1100000
2026-11-30,194.0,196.0,191.0,195.0,97.5,1050000
";
        let res = parse_ohlcv_csv(
            csv,
            &CsvImportOptions {
                adjust_splits_using_adj_close: true,
                symbol_hint: Some("NVDA".to_string()),
            },
        )
        .expect("valid CSV import");

        assert_eq!(res.bars.len(), 5);
        assert!(res.audit.was_reversed_order);
        assert_eq!(res.audit.skipped_rows, 1);
        assert_eq!(res.audit.duplicate_dates, 1);
        assert_eq!(res.audit.ohlc_anomalies_fixed, 1);
        assert_eq!(res.audit.adj_close_events, 4);
        assert!(res.audit.adj_close_applied);
        assert!(res.audit.extreme_jump_dates.is_empty());
        assert_eq!(
            res.audit.date_range,
            Some(("2026-11-30".to_string(), "2026-12-05".to_string()))
        );

        // Oldest bar (2026-11-30) should be split-adjusted proportionally by 0.5x
        assert!((res.bars[0].close - 97.5).abs() < 1e-6);
        assert!((res.bars[0].open - 97.0).abs() < 1e-6);
        assert!(
            res.bars
                .iter()
                .all(|b| b.high >= b.low && b.high >= b.open.max(b.close))
        );
    }

    #[test]
    fn test_csv_import_flags_unadjusted_split_jump_and_missing_required_headers() {
        let bad_headers = "Time,Bid,Ask\n2026-01-01,100,101\n";
        let err = parse_ohlcv_csv(bad_headers, &CsvImportOptions::default()).unwrap_err();
        assert!(err.contains("Missing required columns"));

        let jump_csv = "\
date;open;high;low;close;volume
01/02/2026;100;102;99;101;1000
01/03/2026;101;103;100;102;1000
01/04/2026;50;52;49;51;2000
01/05/2026;51;53;50;52;1500
01/20/2026;52;54;51;53;1200
";
        let res = parse_ohlcv_csv(jump_csv, &CsvImportOptions::default()).unwrap();
        assert_eq!(res.audit.detected_delimiter, ';');
        assert_eq!(res.audit.extreme_jump_dates.len(), 1);
        assert_eq!(res.audit.date_gaps_over_7d, 1);
        assert!(!res.audit.is_clean());
    }

    #[test]
    fn test_normalize_date_rejects_impossible_calendar_dates_and_validates_leap_years() {
        assert_eq!(
            normalize_date_key("2024-02-29").as_deref(),
            Some("2024-02-29")
        );
        assert_eq!(
            normalize_date_key("2000-02-29").as_deref(),
            Some("2000-02-29")
        );
        assert_eq!(normalize_date_key("2025-02-29"), None);
        assert_eq!(normalize_date_key("1900-02-29"), None);
        assert_eq!(normalize_date_key("2026-04-31"), None);
        assert_eq!(normalize_date_key("2026-02-30"), None);
        assert_eq!(normalize_date_key("02/29/2025"), None);
        assert_eq!(
            normalize_date_key("02/29/2024").as_deref(),
            Some("2024-02-29")
        );
    }
}
