use crate::analytics::{
    classify_price_trends, resolve_ci_series, resolve_multiplier_series, softmax_confidence,
};
use crate::config::{
    AppConfig, ByoHistoryProvider, DEFAULT_CLIENT_HEADER_VALUE, DEFAULT_PUBLIC_PIPELINE_MAP_PATH,
    DEFAULT_PUBLIC_PORTFOLIO_PAGE_PATH,
};
use crate::models::{
    AgsWeights, ApiQuotaInfo, BackendHealthInfo, BreadthHistoryResponse,
    ColumnarHistoricalResponse, EfficientFrontierReport, FamaFrenchFactor, FamaFrenchPortfolio,
    FamaFrenchReport, FrontierMetrics, FrontierPoint, HealthStatus, KellyAsset,
    KellyCriterionReport, KellyMetrics, LiveSignalPreview, MacroWavePoint, MacroWaveSeries,
    MacroWavesResponse, MarketBreadth, MarketOverview, MarketSentiment, MicrostructureSnapshot,
    ModelPrediction, OrderBookData, OrderBookLevel, OrderBookResponse, PaperOrderRequest,
    PortfolioIntel, PortfolioSnapshot, PositionSnapshot, PriceBar, PublicPipelineMapResponse,
    PublicPortfolioPageResponse, RebalanceOrder, RebalancePreview, RiskLabSnapshot, ScreenerItem,
    SignalComponentValues, SignalDirection, SymbolContext, SymbolIntel, SymbolSignals,
    TargetAllocation, TargetsResponse, TearsheetAudit, TearsheetMetrics, TearsheetSnapshot,
    TradeSamplePayload, VarMonteCarlo, VarTrajectoryPoint, VolSurfaceData, VolSurfaceKpis,
    VolSurfacePoint, VolSurfaceResponse, VolSurfaceSlice, WindowSweepReport, WindowSweepRow,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const HTTP_CONNECT_TIMEOUT_SECS: u64 = 8;
const HTTP_GLOBAL_TIMEOUT_SECS: u64 = 20;
const MAX_HTTP_RESPONSE_BYTES: u64 = 10 * 1024 * 1024;

/// Thread-safe data provider interface implemented by both offline mock and REST backends.
pub trait MarketDataProvider: Send + Sync {
    fn fetch_screener(&self) -> Result<Vec<ScreenerItem>, String>;
    fn fetch_history(&self, symbol: &str) -> Result<Vec<PriceBar>, String>;
    fn fetch_prediction(&self, symbol: &str) -> Result<ModelPrediction, String>;
    fn fetch_portfolio(&self) -> Result<PortfolioSnapshot, String>;
    fn submit_paper_order(&self, order: &PaperOrderRequest) -> Result<PortfolioSnapshot, String>;

    // Extended Analytics commands
    fn fetch_health(&self) -> Result<HealthStatus, String>;
    fn fetch_market_overview(&self) -> Result<MarketOverview, String>;
    fn fetch_symbol_intel(&self, symbol: &str) -> Result<SymbolIntel, String>;
    fn fetch_portfolio_intel(&self) -> Result<PortfolioIntel, String>;
    fn fetch_risk_lab(&self) -> Result<RiskLabSnapshot, String>;
    fn fetch_microstructure(&self, symbol: &str) -> Result<MicrostructureSnapshot, String>;

    fn latest_quota_info(&self) -> Option<ApiQuotaInfo> {
        None
    }

    fn invalidate_cache(&self) {}

    fn send_trade_sample(&self, _sample: &TradeSamplePayload) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct MockAccount {
    cash: f64,
    positions: BTreeMap<String, (u32, f64)>,
}

/// Built-in deterministic offline provider using synthetic market data
/// (plus optional BYO third-party historical OHLCV fetching when configured).
pub struct OfflineMockProvider {
    account: Mutex<MockAccount>,
    byo_history: Option<ByoHistoryClient>,
}

impl Default for OfflineMockProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl OfflineMockProvider {
    pub fn new() -> Self {
        Self {
            account: Mutex::new(MockAccount {
                cash: 10_000.0,
                positions: BTreeMap::new(),
            }),
            byo_history: None,
        }
    }

    pub fn with_byo_history(provider: ByoHistoryProvider, api_key: String) -> Self {
        let mut p = Self::new();
        if provider != ByoHistoryProvider::None && !api_key.trim().is_empty() {
            p.byo_history = Some(ByoHistoryClient::new(provider, api_key));
        }
        p
    }

    fn base_price_for(symbol: &str) -> f64 {
        match symbol.to_uppercase().as_str() {
            "NVDA" => 135.0,
            "AAPL" => 225.0,
            "SPY" => 590.0,
            "MSFT" => 415.0,
            "LLY" => 780.0,
            "JPM" => 240.0,
            other => {
                let sum: u32 = other.bytes().map(u32::from).sum();
                60.0 + f64::from(sum % 140)
            }
        }
    }

    fn synthetic_bars(symbol: &str, count: usize) -> Vec<PriceBar> {
        let base = Self::base_price_for(symbol);
        let seed: f64 = symbol
            .bytes()
            .enumerate()
            .map(|(i, b)| (i + 1) as f64 * f64::from(b))
            .sum();
        let mut price = base * 0.92;
        let mut bars = Vec::with_capacity(count);

        for idx in 0..count {
            let phase = (idx as f64) * 0.35 + seed * 0.01;
            let wave = phase.sin() * 0.014 + (phase * 0.5).cos() * 0.006;
            let drift = 0.0015;
            let open = price;
            let close = (open * (1.0 + drift + wave)).max(1.0);
            let spread = (open * 0.011).max(0.25);
            let high = open.max(close) + spread * (0.4 + 0.3 * phase.cos().abs());
            let low = (open.min(close) - spread * (0.4 + 0.3 * phase.sin().abs())).max(0.5);
            let support = (low * 0.985 * 100.0).round() / 100.0;
            let resistance = (high * 1.015 * 100.0).round() / 100.0;

            bars.push(PriceBar {
                date: format!("2026-01-{:02}", (idx % 28) + 1),
                open: (open * 100.0).round() / 100.0,
                high: (high * 100.0).round() / 100.0,
                low: (low * 100.0).round() / 100.0,
                close: (close * 100.0).round() / 100.0,
                volume: 1_200_000 + (idx as u64 * 45_000),
                support: Some(support),
                resistance: Some(resistance),
                trend: None,
                ci: None,
                multiplier: None,
                ..Default::default()
            });
            price = close;
        }
        let closes: Vec<f64> = bars.iter().map(|b| b.close).collect();
        let trends = classify_price_trends(&closes, 10);
        let ci_vals = resolve_ci_series(&bars, 10);
        let mult_vals = resolve_multiplier_series(&bars, &ci_vals);
        let sig_mult_vals = crate::analytics::resolve_sig_mult_series(&bars, &mult_vals);
        for (i, bar) in bars.iter_mut().enumerate() {
            bar.trend = Some(trends[i].label().to_string());
            bar.ci = Some((ci_vals[i] * 100.0).round() / 100.0);
            bar.multiplier = Some(mult_vals[i]);
            bar.sig_mult = Some(sig_mult_vals[i]);
            bar.rsi = Some((50.0 + (ci_vals[i] / 100.0) * 28.0).clamp(15.0, 85.0));
        }
        bars
    }

    fn snapshot_from_account(&self, account: &MockAccount) -> PortfolioSnapshot {
        let mut positions = Vec::with_capacity(account.positions.len());
        let mut market_value = 0.0;
        let mut total_unrealized = 0.0;

        for (symbol, &(shares, avg_cost)) in &account.positions {
            let latest = Self::synthetic_bars(symbol, 40)
                .last()
                .map(|b| b.close)
                .unwrap_or(avg_cost);
            let unrealized = (latest - avg_cost) * f64::from(shares);
            let mv = latest * f64::from(shares);
            market_value += mv;
            total_unrealized += unrealized;

            positions.push(PositionSnapshot {
                symbol: symbol.clone(),
                shares: f64::from(shares),
                avg_cost,
                current_price: Some(latest),
                unrealized_pnl: Some(unrealized),
                side: Some("LONG".to_string()),
                invested_value: Some(mv),
            });
        }

        let total_equity = account.cash + market_value;
        let gross_pct = if total_equity > 0.0 {
            (market_value / total_equity) * 100.0
        } else {
            0.0
        };

        PortfolioSnapshot {
            cash: account.cash,
            total_equity,
            unrealized_pnl: total_unrealized,
            positions,
            as_of: Some("OFFLINE_MOCK".to_string()),
            title: Some("Offline Mock Paper Portfolio".to_string()),
            invested_value: Some(market_value),
            gross_exposure_pct: Some(gross_pct),
            net_exposure_pct: Some(gross_pct),
        }
    }

    /// Default 5-symbol sample portfolio shown to guests in Offline Mock mode before
    /// connecting an Official API key.
    fn default_guest_portfolio(&self) -> PortfolioSnapshot {
        let specs = [
            ("NVDA", 8.0, 0.96),
            ("AAPL", 5.0, 0.98),
            ("SPY", 3.0, 0.97),
            ("LLY", 2.0, 0.95),
            ("JPM", 4.0, 1.01),
        ];
        let cash = 3_505.0;
        let mut positions = Vec::with_capacity(specs.len());
        let mut market_value = 0.0;
        let mut total_unrealized = 0.0;

        for (symbol, shares, cost_mult) in specs {
            let base = Self::base_price_for(symbol);
            let avg_cost = (base * cost_mult * 100.0).round() / 100.0;
            let latest = Self::synthetic_bars(symbol, 40)
                .last()
                .map(|b| b.close)
                .unwrap_or(base);
            let mv = latest * shares;
            let unrealized = (latest - avg_cost) * shares;
            market_value += mv;
            total_unrealized += unrealized;

            positions.push(PositionSnapshot {
                symbol: symbol.to_string(),
                shares,
                avg_cost,
                current_price: Some(latest),
                unrealized_pnl: Some(unrealized),
                side: Some("LONG".to_string()),
                invested_value: Some(mv),
            });
        }

        let total_equity = cash + market_value;
        let gross_pct = if total_equity > 0.0 {
            (market_value / total_equity) * 100.0
        } else {
            0.0
        };

        PortfolioSnapshot {
            cash,
            total_equity,
            unrealized_pnl: total_unrealized,
            positions,
            as_of: Some("GUEST_DEMO".to_string()),
            title: Some("Default Guest Portfolio (Offline Mock)".to_string()),
            invested_value: Some(market_value),
            gross_exposure_pct: Some(gross_pct),
            net_exposure_pct: Some(gross_pct),
        }
    }
}

impl MarketDataProvider for OfflineMockProvider {
    fn fetch_screener(&self) -> Result<Vec<ScreenerItem>, String> {
        let catalog = [
            (
                "NVDA",
                "Nvidia Corp",
                "Technology",
                SignalDirection::Buy,
                84.0,
            ),
            (
                "AAPL",
                "Apple Inc",
                "Technology",
                SignalDirection::Hold,
                58.0,
            ),
            ("SPY", "S&P 500 ETF", "Index", SignalDirection::Buy, 72.0),
            ("LLY", "Eli Lilly", "Healthcare", SignalDirection::Buy, 79.0),
            (
                "JPM",
                "JPMorgan Chase",
                "Financials",
                SignalDirection::Hold,
                54.0,
            ),
        ];

        let items = catalog
            .into_iter()
            .map(|(symbol, name, sector, signal, score)| {
                let bars = Self::synthetic_bars(symbol, 40);
                let last = bars.last().expect("synthetic bars non-empty");
                let prev = &bars[bars.len() - 2];
                let change_pct = ((last.close - prev.close) / prev.close) * 100.0;

                ScreenerItem {
                    symbol: symbol.to_string(),
                    name: name.to_string(),
                    price: last.close,
                    change_pct: (change_pct * 100.0).round() / 100.0,
                    volume: last.volume,
                    sector: sector.to_string(),
                    trend: last.trend.clone(),
                    support: last.support,
                    resistance: last.resistance,
                    signal,
                    score: Some(score),
                    multiplier: last.multiplier,
                    rsi: last.rsi,
                    date: last.date.clone(),
                }
            })
            .collect();

        Ok(items)
    }

    fn fetch_history(&self, symbol: &str) -> Result<Vec<PriceBar>, String> {
        if let Some(ref byo) = self.byo_history {
            return byo.fetch_history(symbol);
        }
        Ok(Self::synthetic_bars(symbol, 60))
    }

    fn fetch_prediction(&self, symbol: &str) -> Result<ModelPrediction, String> {
        let bars = Self::synthetic_bars(symbol, 40);
        let last = bars.last().cloned().unwrap_or_default();
        let latest = last.close.max(1.0);
        let prev = bars
            .get(bars.len().saturating_sub(5))
            .map(|b| b.close)
            .unwrap_or(latest);
        let momentum = (latest - prev) / prev.max(1.0);

        let (action, scores) = if momentum > 0.005 {
            (SignalDirection::Buy, vec![1.6, 0.4, -0.3])
        } else if momentum < -0.005 {
            (SignalDirection::Sell, vec![-0.2, 0.3, 1.5])
        } else {
            (SignalDirection::Hold, vec![0.3, 1.2, 0.2])
        };

        let confidence = softmax_confidence(&scores).unwrap_or(0.5);
        Ok(ModelPrediction {
            symbol: symbol.to_uppercase(),
            action,
            scores,
            confidence,
            timestamp: "OFFLINE_MOCK".to_string(),
            reference_price: Some(latest),
            analysis: Some(format!(
                "Offline synthetic model rates {} {:?} ({:.0}% conf) based on 5-bar momentum.",
                symbol.to_uppercase(),
                action,
                confidence * 100.0
            )),
            trend: last.trend,
            quality_score: Some((confidence * 100.0).round()),
            multiplier: last.multiplier,
            ..Default::default()
        })
    }

    fn fetch_portfolio(&self) -> Result<PortfolioSnapshot, String> {
        let guard = self
            .account
            .lock()
            .map_err(|_| "mock account lock poisoned".to_string())?;
        Ok(self.snapshot_from_account(&guard))
    }

    fn submit_paper_order(&self, order: &PaperOrderRequest) -> Result<PortfolioSnapshot, String> {
        let mut guard = self
            .account
            .lock()
            .map_err(|_| "mock account lock poisoned".to_string())?;

        let sym = order.symbol.to_uppercase();
        if order.quantity == 0 || order.price <= 0.0 {
            return Err("Order quantity and price must be positive".to_string());
        }

        match order.side {
            SignalDirection::Buy => {
                let cost = f64::from(order.quantity) * order.price;
                if guard.cash < cost {
                    return Err(format!(
                        "Insufficient mock cash (${:.2} < ${:.2})",
                        guard.cash, cost
                    ));
                }
                guard.cash -= cost;
                let entry = guard.positions.entry(sym).or_insert((0, 0.0));
                let prev_cost = entry.1 * f64::from(entry.0);
                entry.0 += order.quantity;
                entry.1 = (prev_cost + cost) / f64::from(entry.0);
            }
            SignalDirection::Sell => {
                let remaining = {
                    let Some((shares, _)) = guard.positions.get_mut(&sym) else {
                        return Err(format!("No open position in {sym}"));
                    };
                    if *shares < order.quantity {
                        return Err(format!("Insufficient shares in {sym}"));
                    }
                    *shares -= order.quantity;
                    *shares
                };
                guard.cash += f64::from(order.quantity) * order.price;
                if remaining == 0 {
                    guard.positions.remove(&sym);
                }
            }
            SignalDirection::Hold => {
                return Err("Order side must be BUY or SELL".to_string());
            }
        }

        Ok(self.snapshot_from_account(&guard))
    }

    fn fetch_health(&self) -> Result<HealthStatus, String> {
        Ok(HealthStatus {
            status: "ok".to_string(),
            service: "Offline Mock Provider".to_string(),
            timestamp: "OFFLINE_MOCK".to_string(),
            backend: Some(BackendHealthInfo {
                service: "local-synthetic".to_string(),
                status: "ok".to_string(),
            }),
        })
    }

    fn fetch_market_overview(&self) -> Result<MarketOverview, String> {
        let wave_pts = |scale: f64| -> Vec<MacroWavePoint> {
            (0..24)
                .map(|i| {
                    let phase = i as f64 * 0.45 * scale;
                    let val = phase.sin() * 38.0;
                    let vel = phase.cos() * 11.0;
                    MacroWavePoint {
                        timestamp: format!("{:02}:00", i),
                        value: val,
                        upper_band: 50.0,
                        lower_band: -50.0,
                        velocity: vel,
                    }
                })
                .collect()
        };
        Ok(MarketOverview {
            breadth: Some(MarketBreadth {
                bullish_percent: 58.4,
                signal_sum: 4.0,
                multiplier_avg: 0.22,
                status: "offline_mock".to_string(),
            }),
            sentiment: Some(MarketSentiment {
                sentiment: "BULLISH".to_string(),
                intensity: 0.35,
                date: "OFFLINE_MOCK".to_string(),
            }),
            ags_weights: Some(AgsWeights {
                bullish_pct: 58.0,
                bearish_pct: 32.0,
                cash_pct: 10.0,
            }),
            macro_waves: Some(MacroWaveSeries {
                h1: wave_pts(1.0),
                h4: wave_pts(0.65),
                d1: wave_pts(0.35),
            }),
        })
    }

    fn fetch_symbol_intel(&self, symbol: &str) -> Result<SymbolIntel, String> {
        let bars = Self::synthetic_bars(symbol, 40);
        let last = bars.last().cloned().unwrap_or_default();
        let prev = bars
            .get(bars.len().saturating_sub(2))
            .cloned()
            .unwrap_or_default();
        let chg = last.close - prev.close;
        let chg_pct = if prev.close > 0.0 {
            (chg / prev.close) * 100.0
        } else {
            0.0
        };
        Ok(SymbolIntel {
            symbol: symbol.to_uppercase(),
            context: Some(SymbolContext {
                symbol: symbol.to_uppercase(),
                company: format!("{} (Mock)", symbol.to_uppercase()),
                price: last.close,
                change: chg,
                change_percent: chg_pct,
                sector: "Technology".to_string(),
                industry: "Equity".to_string(),
                description: format!("Synthetic offline profile for {}.", symbol.to_uppercase()),
                market_cap: 1_200_000_000_000.0,
                volume: last.volume as f64,
                pe_ratio: 24.5,
                beta: 1.15,
                dividend_yield: 0.4,
                vix_delta: -0.10,
                sentiment_pulse: 64.0,
                quality_score: 74.0,
                signal: "BUY".to_string(),
                ..Default::default()
            }),
            signals: Some(SymbolSignals {
                symbol: symbol.to_uppercase(),
                date: last.date,
                components: SignalComponentValues {
                    ci_signal: last.ci.unwrap_or(0.0),
                    idx_signal: 0.5,
                    multiplier: last.multiplier.unwrap_or(0.5),
                    rsi: last.rsi.unwrap_or(52.0),
                    divergence: 0.25,
                },
            }),
        })
    }

    fn fetch_portfolio_intel(&self) -> Result<PortfolioIntel, String> {
        let mut portfolio = self.fetch_portfolio().ok();
        if portfolio.as_ref().is_some_and(|p| p.positions.is_empty()) {
            portfolio = Some(self.default_guest_portfolio());
        }
        let current_qty_for = |sym: &str| -> f64 {
            portfolio
                .as_ref()
                .and_then(|p| {
                    p.positions
                        .iter()
                        .find(|pos| pos.symbol.eq_ignore_ascii_case(sym))
                })
                .map(|pos| pos.shares)
                .unwrap_or(0.0)
        };
        let specs = [
            ("NVDA", "BUY", 10.0, 13.5),
            ("AAPL", "BUY", 8.0, 18.0),
            ("SPY", "BUY", 5.0, 29.5),
            ("LLY", "BUY", 3.0, 23.4),
            ("JPM", "HOLD", 6.0, 14.4),
        ];
        let preview: Vec<RebalanceOrder> = specs
            .into_iter()
            .map(|(sym, action, target_qty, target_pct)| {
                let price = Self::base_price_for(sym);
                let current_qty = current_qty_for(sym);
                RebalanceOrder {
                    symbol: sym.to_string(),
                    action: action.to_string(),
                    quantity: (target_qty - current_qty).abs(),
                    price,
                    current_qty,
                    target_qty,
                    target_pct,
                }
            })
            .collect();

        let (ts_eq, ts_cash, ts_inv, ts_gross, ts_count) = portfolio
            .as_ref()
            .map(|p| {
                (
                    p.total_equity,
                    p.cash,
                    p.invested_value.unwrap_or(0.0),
                    p.gross_exposure_pct.unwrap_or(0.0),
                    p.positions.len(),
                )
            })
            .unwrap_or((10_000.0, 10_000.0, 0.0, 0.0, 0));

        Ok(PortfolioIntel {
            portfolio,
            tearsheet: Some(TearsheetSnapshot {
                account_title: "Guest Demo Tearsheet (Offline Mock)".to_string(),
                total_equity: ts_eq,
                cash_balance: ts_cash,
                invested_value: ts_inv,
                gross_exposure_pct: ts_gross,
                positions_count: ts_count,
                metrics: TearsheetMetrics {
                    cagr: 0.165,
                    annual_volatility: 0.112,
                    sharpe_ratio: 1.48,
                    sortino_ratio: 2.05,
                    calmar_ratio: 2.40,
                    max_drawdown: -0.068,
                    tail_ratio: 1.32,
                    var95: -0.014,
                    cvar95: -0.021,
                    profit_factor: 1.95,
                    ..Default::default()
                },
                audit: Some(TearsheetAudit {
                    gips_compliance: "OFFLINE SIMULATION".to_string(),
                    gips_standard: "Synthetic TWR".to_string(),
                    fama_french_alpha: "+2.40%".to_string(),
                    fama_french_r2: 0.84,
                }),
                ..Default::default()
            }),
            rebalance: Some(RebalancePreview {
                total_orders: preview.len(),
                preview,
            }),
            targets: Some(TargetsResponse {
                targets: specs
                    .into_iter()
                    .map(|(sym, side, _qty, pct)| TargetAllocation {
                        symbol: sym.to_string(),
                        target_pct: pct,
                        side: side.to_string(),
                        multiplier: None,
                        close: Some(Self::base_price_for(sym)),
                        ..Default::default()
                    })
                    .collect(),
                truncated: false,
                upgrade_note: None,
                as_of: Some("OFFLINE_MOCK".to_string()),
                ..Default::default()
            }),
        })
    }

    fn fetch_risk_lab(&self) -> Result<RiskLabSnapshot, String> {
        let trajectory: Vec<VarTrajectoryPoint> = (0..=21)
            .map(|d| {
                let s = (d as f64).sqrt();
                VarTrajectoryPoint {
                    step: d,
                    day_offset: d,
                    p01: -2.1 * s,
                    p05: -1.45 * s,
                    p50: 0.05 * d as f64,
                    p95: 1.55 * s,
                    mean: 0.06 * d as f64,
                }
            })
            .collect();

        let frontier: Vec<FrontierPoint> = (0..15)
            .map(|i| {
                let t = i as f64 / 14.0;
                let risk = 5.0 + t * 8.0;
                let ret = 7.5 + (t.sqrt()) * 7.0;
                FrontierPoint {
                    risk_pct: risk,
                    return_pct: ret,
                    sharpe_ratio: (ret - 4.0) / risk,
                    is_optimal: i == 6,
                    is_min_vol: i == 0,
                }
            })
            .collect();

        Ok(RiskLabSnapshot {
            var_mc: Some(VarMonteCarlo {
                horizon_days: 21,
                num_simulations: 5000,
                portfolio_nav: 100_000.0,
                var95_daily_pct: 1.45,
                var95_horizon_pct: 6.65,
                var95_horizon_dollars: 6_650.0,
                var99_horizon_pct: 9.62,
                var99_horizon_dollars: 9_620.0,
                cvar95_horizon_pct: 8.85,
                cvar95_horizon_dollars: 8_850.0,
                circuit_breaker_floor_pct: -5.0,
                circuit_breaker_breach_prob: 9.2,
                distribution_trajectory: trajectory,
            }),
            fama_french: Some(FamaFrenchReport {
                portfolio: FamaFrenchPortfolio {
                    alpha: 2.85,
                    alpha_t_stat: 2.15,
                    r_squared: 0.87,
                    systemic_risk_pct: 84.0,
                    idiosyncratic_risk_pct: 16.0,
                    market_beta: 0.92,
                    factors: vec![
                        FamaFrenchFactor {
                            name: "MKT".to_string(),
                            full_name: "Market Excess Return".to_string(),
                            beta: 0.92,
                            t_stat: 3.4,
                            p_value: 0.02,
                            annualized_return: 5.5,
                            variance_contribution_pct: 65.0,
                        },
                        FamaFrenchFactor {
                            name: "SMB".to_string(),
                            full_name: "Size (Small Minus Big)".to_string(),
                            beta: -0.14,
                            t_stat: -0.6,
                            p_value: 0.45,
                            annualized_return: -0.4,
                            variance_contribution_pct: 6.0,
                        },
                        FamaFrenchFactor {
                            name: "HML".to_string(),
                            full_name: "Value (High Minus Low)".to_string(),
                            beta: -0.09,
                            t_stat: -0.4,
                            p_value: 0.52,
                            annualized_return: -0.2,
                            variance_contribution_pct: 5.0,
                        },
                        FamaFrenchFactor {
                            name: "RMW".to_string(),
                            full_name: "Profitability".to_string(),
                            beta: 0.34,
                            t_stat: 1.5,
                            p_value: 0.14,
                            annualized_return: 1.4,
                            variance_contribution_pct: 12.0,
                        },
                        FamaFrenchFactor {
                            name: "CMA".to_string(),
                            full_name: "Investment".to_string(),
                            beta: 0.12,
                            t_stat: 0.5,
                            p_value: 0.55,
                            annualized_return: 0.5,
                            variance_contribution_pct: 4.0,
                        },
                    ],
                },
            }),
            efficient_frontier: Some(EfficientFrontierReport {
                metrics: FrontierMetrics {
                    current_return_pct: 11.0,
                    current_risk_pct: 7.2,
                    current_sharpe_ratio: 1.05,
                    max_sharpe_return_pct: 12.6,
                    max_sharpe_risk_pct: 8.4,
                    max_sharpe_ratio: 1.52,
                    min_vol_return_pct: 7.5,
                    min_vol_risk_pct: 5.0,
                    diversification_benefit_pct: 24.5,
                },
                classical_frontier: frontier,
            }),
            kelly: Some(KellyCriterionReport {
                metrics: KellyMetrics {
                    optimal_full_kelly_leverage: 1.35,
                    recommended_half_kelly_leverage: 0.68,
                    current_gross_exposure_pct: 65.0,
                    max_geometric_growth_pct: 13.4,
                    variance_drag_annual_pct: 1.9,
                    ruin_probability_pct: 0.75,
                },
                assets: vec![
                    KellyAsset {
                        symbol: "NVDA".to_string(),
                        name: "Nvidia Corp".to_string(),
                        win_rate_pct: 58.0,
                        payoff_ratio: 1.80,
                        full_kelly_fraction: 0.34,
                        half_kelly_fraction: 0.17,
                        target_nav_weight_pct: 8.0,
                        atr_trailing_stop: 124.5,
                        leverage_tier: "OPTIMAL".to_string(),
                    },
                    KellyAsset {
                        symbol: "SPY".to_string(),
                        name: "S&P 500 ETF".to_string(),
                        win_rate_pct: 61.0,
                        payoff_ratio: 1.50,
                        full_kelly_fraction: 0.35,
                        half_kelly_fraction: 0.175,
                        target_nav_weight_pct: 8.0,
                        atr_trailing_stop: 572.0,
                        leverage_tier: "OPTIMAL".to_string(),
                    },
                ],
            }),
            window_sweep: Some(WindowSweepReport {
                optimal_window_days: 20,
                best_sharpe: 1.48,
                summary_rows: vec![
                    WindowSweepRow {
                        window_days: 10,
                        trade_count: 14200,
                        win_rate_pct: 44.1,
                        profit_factor: 1.04,
                        expectancy_pct: 0.06,
                        annualized_sharpe: 0.42,
                        sortino_ratio: 0.65,
                        max_drawdown_pct: 22.0,
                        avg_holding_days: 7.5,
                        is_optimal: false,
                    },
                    WindowSweepRow {
                        window_days: 20,
                        trade_count: 10800,
                        win_rate_pct: 52.4,
                        profit_factor: 1.48,
                        expectancy_pct: 0.31,
                        annualized_sharpe: 1.48,
                        sortino_ratio: 2.05,
                        max_drawdown_pct: 12.4,
                        avg_holding_days: 14.2,
                        is_optimal: true,
                    },
                ],
            }),
            source_note: Some("Offline Mock synthetic risk analytics".to_string()),
        })
    }

    fn fetch_microstructure(&self, symbol: &str) -> Result<MicrostructureSnapshot, String> {
        let mid = Self::base_price_for(symbol);
        let mut cum_bid = 0.0;
        let mut cum_ask = 0.0;
        let mut bids = Vec::new();
        let mut asks = Vec::new();
        for lvl in 1..=10 {
            let sz = 120.0 + (lvl as f64 * 25.0);
            cum_bid += sz;
            let bp = ((mid - lvl as f64 * 0.02) * 100.0).round() / 100.0;
            bids.push(OrderBookLevel {
                level: lvl,
                price: bp,
                size: sz,
                total: cum_bid,
                total_value: cum_bid * bp,
                depth_pct: lvl as f64 * 10.0,
                orders_count: 3 + lvl,
            });
            cum_ask += sz * 0.96;
            let ap = ((mid + lvl as f64 * 0.02) * 100.0).round() / 100.0;
            asks.push(OrderBookLevel {
                level: lvl,
                price: ap,
                size: sz * 0.96,
                total: cum_ask,
                total_value: cum_ask * ap,
                depth_pct: lvl as f64 * 10.0,
                orders_count: 2 + lvl,
            });
        }

        let smile = |tenor: &str, days: usize, atm: f64| -> VolSurfaceSlice {
            let moneyness = [
                0.75, 0.80, 0.85, 0.90, 0.95, 1.0, 1.05, 1.10, 1.15, 1.20, 1.25,
            ];
            let points = moneyness
                .into_iter()
                .map(|m: f64| {
                    let skew = (1.0 - m) * 28.0 + (1.0 - m).powi(2) * 55.0;
                    let iv_pct = (atm + skew).max(12.0);
                    VolSurfacePoint {
                        moneyness: m,
                        strike: mid * m,
                        iv_pct,
                        iv: iv_pct / 100.0,
                    }
                })
                .collect();
            VolSurfaceSlice {
                tenor: tenor.to_string(),
                days,
                atm_vol_pct: atm,
                vol_25p_pct: atm + 7.5,
                vol_25c_pct: atm - 2.5,
                risk_reversal_25d_pct: 10.0,
                points,
            }
        };

        Ok(MicrostructureSnapshot {
            symbol: symbol.to_uppercase(),
            orderbook: Some(OrderBookData {
                symbol: symbol.to_uppercase(),
                last_price: mid,
                mid_price: mid,
                micro_price: mid + 0.002,
                best_bid: mid - 0.02,
                best_ask: mid + 0.02,
                spread: 0.04,
                spread_bps: (0.04 / mid) * 10_000.0,
                order_book_imbalance: 0.02,
                total_bid_volume: cum_bid,
                total_ask_volume: cum_ask,
                bids,
                asks,
            }),
            vol_surface: Some(VolSurfaceData {
                symbol: symbol.to_uppercase(),
                asset_name: format!("{} (Mock)", symbol.to_uppercase()),
                spot_price: mid,
                summary_kpis: VolSurfaceKpis {
                    atm_iv_30d_pct: 42.5,
                    risk_reversal_25d_pct: 10.0,
                    butterfly_25d_pct: 2.4,
                    term_structure_spread_pct: -4.2,
                    term_structure_regime: "BACKWARDATION".to_string(),
                    vol_of_vol: 0.48,
                    min_iv_pct: 28.0,
                    max_iv_pct: 74.0,
                },
                slices: vec![
                    smile("7d", 7, 48.0),
                    smile("30d", 30, 42.5),
                    smile("90d", 90, 39.0),
                    smile("365d", 365, 36.5),
                ],
            }),
        })
    }

    fn invalidate_cache(&self) {
        if let Some(ref byo) = self.byo_history {
            byo.invalidate_cache();
        }
    }
}

#[derive(Serialize)]
struct LoginRequest<'a> {
    username: &'a str,
    password: &'a str,
}

#[derive(Deserialize)]
struct LoginResponse {
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    token: Option<String>,
}

/// Normalizes historical bars to oldest-first ordering and fills missing OHLC fields
/// when feeds omit `open`/`high`/`low`.
pub fn normalize_history_bars(mut bars: Vec<PriceBar>) -> Vec<PriceBar> {
    if bars.len() >= 2 && bars[0].date > bars[bars.len() - 1].date {
        bars.reverse();
    }
    let mut prev_close: Option<f64> = None;
    for bar in &mut bars {
        if bar.close <= 0.0 && bar.open > 0.0 {
            bar.close = bar.open;
        }
        if bar.open <= 0.0 {
            bar.open = prev_close.unwrap_or(bar.close);
        }
        if bar.high <= 0.0 {
            bar.high = bar.open.max(bar.close);
        }
        if bar.low <= 0.0 {
            bar.low = bar.open.min(bar.close);
        }
        prev_close = Some(bar.close);
    }
    bars
}

const EOD_CACHE_TTL_SECS: u64 = 45 * 60;
const DEFAULT_USER_AGENT: &str = concat!("quant-visualizer/", env!("CARGO_PKG_VERSION"));

#[derive(Clone)]
struct CachedJson {
    body: String,
    fetched_at: Instant,
}

#[derive(Deserialize)]
struct ErrorWithSymbols {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    symbols: Vec<String>,
}

/// HTTP-backed provider configured via `AppConfig` using `ureq` v3.
///
/// Auth tokens are kept strictly in memory and never persisted to disk.
/// EOD endpoints are cached locally to protect daily API quotas.
pub struct RestApiProvider {
    config: AppConfig,
    agent: ureq::Agent,
    token: Mutex<Option<String>>,
    eod_cache: Mutex<HashMap<String, CachedJson>>,
    quota: Mutex<Option<ApiQuotaInfo>>,
    rate_limited_until: Mutex<Option<i64>>,
    byo_history: Option<ByoHistoryClient>,
}

impl RestApiProvider {
    pub fn new(config: AppConfig) -> Self {
        let initial_token = config.api_token.clone();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(HTTP_CONNECT_TIMEOUT_SECS)))
            .timeout_global(Some(Duration::from_secs(HTTP_GLOBAL_TIMEOUT_SECS)))
            .max_redirects(0)
            .build()
            .into();
        let byo_history = if config.has_byo_history() {
            config
                .byo_history_key
                .as_ref()
                .map(|k| ByoHistoryClient::new(config.byo_history_provider, k.clone()))
        } else {
            None
        };
        Self {
            config,
            agent,
            token: Mutex::new(initial_token),
            eod_cache: Mutex::new(HashMap::new()),
            quota: Mutex::new(None),
            rate_limited_until: Mutex::new(None),
            byo_history,
        }
    }

    fn now_unix_secs() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }

    fn update_quota_from_headers(&self, status: u16, headers: &ureq::http::HeaderMap) {
        let parse_u32 = |name: &str| -> Option<u32> {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u32>().ok())
        };
        let parse_i64 = |name: &str| -> Option<i64> {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<i64>().ok())
        };

        let limit = parse_u32("x-ratelimit-limit");
        let remaining = parse_u32("x-ratelimit-remaining");
        let reset_unix = parse_i64("x-ratelimit-reset");
        let history_limit_days = parse_u32("x-qi-history-limit-days");
        let rate_limited = status == 429;

        if rate_limited {
            let until = reset_unix.unwrap_or_else(|| Self::now_unix_secs() + 60);
            if let Ok(mut guard) = self.rate_limited_until.lock() {
                *guard = Some(until);
            }
        }

        if (limit.is_some()
            || remaining.is_some()
            || reset_unix.is_some()
            || history_limit_days.is_some()
            || rate_limited)
            && let Ok(mut guard) = self.quota.lock()
        {
            let mut info = guard.clone().unwrap_or_default();
            if limit.is_some() {
                info.limit = limit;
            }
            if remaining.is_some() {
                info.remaining = remaining;
            }
            if reset_unix.is_some() {
                info.reset_unix = reset_unix;
            }
            if history_limit_days.is_some() {
                info.history_limit_days = history_limit_days;
            }
            info.rate_limited = rate_limited;
            *guard = Some(info);
        }
    }

    fn check_rate_limit_guard(&self) -> Result<(), String> {
        if let Ok(mut guard) = self.rate_limited_until.lock()
            && let Some(until) = *guard
        {
            let now = Self::now_unix_secs();
            if now < until {
                return Err(format!(
                    "Daily API quota reached (HTTP 429). Auto-retrying paused until UTC {until}. Switch to Offline Mock or upgrade at {}",
                    self.config.pricing_url
                ));
            }
            *guard = None;
        }
        Ok(())
    }

    fn format_http_error(&self, url: &str, status: u16, body: &str) -> String {
        match status {
            401 => format!(
                "Missing or expired API key (HTTP 401). Open API Key / Login or manage your key at {} (sign up: {}).",
                self.config.settings_url, self.config.signup_url
            ),
            403 => format!(
                "Invalid API key or Guest tier restriction (HTTP 403). Create a free account at {} and copy your key from {}.",
                self.config.signup_url, self.config.settings_url
            ),
            404 => {
                if let Ok(parsed) = serde_json::from_str::<ErrorWithSymbols>(body) {
                    if !parsed.symbols.is_empty() {
                        let sample: Vec<&str> =
                            parsed.symbols.iter().take(12).map(String::as_str).collect();
                        let extra = if parsed.symbols.len() > 12 {
                            format!(" (+{} more)", parsed.symbols.len() - 12)
                        } else {
                            String::new()
                        };
                        return format!(
                            "Symbol not tracked by Data API (HTTP 404). Tracked symbols ({}): {}{extra}",
                            parsed.symbols.len(),
                            sample.join(", ")
                        );
                    }
                    if let Some(msg) = parsed.error.or(parsed.detail) {
                        return format!("HTTP 404 from {url}: {msg}");
                    }
                }
                format!("Endpoint or symbol not found (HTTP 404) at {url}")
            }
            429 => {
                let reset_note = self
                    .quota
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().and_then(|q| q.reset_unix))
                    .map(|ts| format!(" Resets at UTC {ts}."))
                    .unwrap_or_default();
                format!(
                    "Daily API quota exceeded (HTTP 429).{reset_note} Fallback to Offline Mock or upgrade at {}",
                    self.config.pricing_url
                )
            }
            500..=599 => format!(
                "API server error (HTTP {status}) from {url}. You can continue in Offline Mock mode."
            ),
            _ => format!("GET/POST {url} failed with HTTP {status}"),
        }
    }

    fn ensure_token(&self) -> Result<Option<String>, String> {
        {
            let guard = self
                .token
                .lock()
                .map_err(|_| "token lock poisoned".to_string())?;
            if guard.is_some() {
                return Ok(guard.clone());
            }
        }

        let (Some(username), Some(password)) = (
            self.config.api_username.as_deref(),
            self.config.api_password.as_deref(),
        ) else {
            return Ok(None);
        };

        let login_url = self.config.build_url(&self.config.path_login, None)?;
        let mut req = self
            .agent
            .post(&login_url)
            .header("User-Agent", DEFAULT_USER_AGENT)
            .header("X-QI-Client", DEFAULT_CLIENT_HEADER_VALUE);
        if let Some(key) = self.config.api_key.as_deref() {
            req = req.header("X-API-KEY", key);
        }

        let mut resp = req
            .send_json(&LoginRequest { username, password })
            .map_err(|e| format!("Login request failed: {e}"))?;
        let status = resp.status().as_u16();
        let body_text = resp
            .body_mut()
            .with_config()
            .limit(MAX_HTTP_RESPONSE_BYTES)
            .read_to_string()
            .unwrap_or_default();
        if !(200..=299).contains(&status) {
            return Err(self.format_http_error(&login_url, status, &body_text));
        }
        let parsed: LoginResponse = serde_json::from_str(&body_text)
            .map_err(|e| format!("Failed to parse login response: {e}"))?;

        let token = parsed.access_token.or(parsed.token);
        if let Some(ref tok) = token {
            let mut guard = self
                .token
                .lock()
                .map_err(|_| "token lock poisoned".to_string())?;
            *guard = Some(tok.clone());
        }
        Ok(token)
    }

    fn get_raw(
        &self,
        path_template: &str,
        symbol: Option<&str>,
        use_cache: bool,
    ) -> Result<String, String> {
        let url = self.config.build_url(path_template, symbol)?;
        if use_cache
            && let Ok(guard) = self.eod_cache.lock()
            && let Some(entry) = guard.get(&url)
            && entry.fetched_at.elapsed().as_secs() < EOD_CACHE_TTL_SECS
        {
            return Ok(entry.body.clone());
        }

        self.check_rate_limit_guard()?;

        let token = self.ensure_token()?;
        let mut req = self
            .agent
            .get(&url)
            .header("User-Agent", DEFAULT_USER_AGENT)
            .header("X-QI-Client", DEFAULT_CLIENT_HEADER_VALUE);
        if let Some(ref tok) = token {
            req = req.header("Authorization", &format!("Bearer {tok}"));
        }
        if let Some(key) = self.config.api_key.as_deref() {
            req = req.header("X-API-KEY", key);
        }

        let mut resp = req.call().map_err(|e| format!("GET {url} failed: {e}"))?;
        let status = resp.status().as_u16();
        self.update_quota_from_headers(status, resp.headers());
        let body_text = resp
            .body_mut()
            .with_config()
            .limit(MAX_HTTP_RESPONSE_BYTES)
            .read_to_string()
            .map_err(|e| format!("Failed reading response from {url}: {e}"))?;

        if !(200..=299).contains(&status) {
            return Err(self.format_http_error(&url, status, &body_text));
        }

        if use_cache && let Ok(mut guard) = self.eod_cache.lock() {
            guard.insert(
                url,
                CachedJson {
                    body: body_text.clone(),
                    fetched_at: Instant::now(),
                },
            );
        }

        Ok(body_text)
    }

    fn get_json_with_cache<T: for<'de> Deserialize<'de>>(
        &self,
        path_template: &str,
        symbol: Option<&str>,
        use_cache: bool,
    ) -> Result<T, String> {
        let body = self.get_raw(path_template, symbol, use_cache)?;
        serde_json::from_str::<T>(&body)
            .map_err(|e| format!("Invalid JSON from {path_template}: {e}"))
    }

    fn get_json<T: for<'de> Deserialize<'de>>(
        &self,
        path_template: &str,
        symbol: Option<&str>,
    ) -> Result<T, String> {
        self.get_json_with_cache(path_template, symbol, false)
    }

    fn post_json<B: Serialize, T: for<'de> Deserialize<'de>>(
        &self,
        path_template: &str,
        body: &B,
    ) -> Result<T, String> {
        self.check_rate_limit_guard()?;
        let url = self.config.build_url(path_template, None)?;
        let token = self.ensure_token()?;
        let mut req = self
            .agent
            .post(&url)
            .header("User-Agent", DEFAULT_USER_AGENT)
            .header("X-QI-Client", DEFAULT_CLIENT_HEADER_VALUE);
        if let Some(ref tok) = token {
            req = req.header("Authorization", &format!("Bearer {tok}"));
        }
        if let Some(key) = self.config.api_key.as_deref() {
            req = req.header("X-API-KEY", key);
        }

        let mut resp = req
            .send_json(body)
            .map_err(|e| format!("POST {url} failed: {e}"))?;
        let status = resp.status().as_u16();
        self.update_quota_from_headers(status, resp.headers());
        let body_text = resp
            .body_mut()
            .with_config()
            .limit(MAX_HTTP_RESPONSE_BYTES)
            .read_to_string()
            .map_err(|e| format!("Failed reading response from {url}: {e}"))?;
        if !(200..=299).contains(&status) {
            return Err(self.format_http_error(&url, status, &body_text));
        }
        serde_json::from_str::<T>(&body_text).map_err(|e| format!("Invalid JSON from {url}: {e}"))
    }

    fn fetch_public_portfolio_page(&self) -> Option<PublicPortfolioPageResponse> {
        self.get_json_with_cache::<PublicPortfolioPageResponse>(
            DEFAULT_PUBLIC_PORTFOLIO_PAGE_PATH,
            None,
            true,
        )
        .ok()
    }

    fn fetch_public_pipeline_map(&self) -> Option<PublicPipelineMapResponse> {
        self.get_json_with_cache::<PublicPipelineMapResponse>(
            DEFAULT_PUBLIC_PIPELINE_MAP_PATH,
            None,
            true,
        )
        .ok()
    }

    fn cached_history_bars(&self, symbol: &str) -> Option<Vec<PriceBar>> {
        let url = self
            .config
            .build_url(&self.config.path_history, Some(symbol))
            .ok()?;
        let raw = self.eod_cache.lock().ok()?.get(&url)?.body.clone();
        parse_history_payload(&raw).ok()
    }

    fn use_official_hosted_shortcuts(&self) -> bool {
        self.config.is_official_hosted_api()
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ArrayOrData<T> {
    Array(Vec<T>),
    Wrapped {
        #[serde(alias = "bars", alias = "history", alias = "stocks", alias = "items")]
        data: Vec<T>,
    },
}

impl<T> ArrayOrData<T> {
    fn into_vec(self) -> Vec<T> {
        match self {
            Self::Array(items) => items,
            Self::Wrapped { data } => data,
        }
    }
}

impl MarketDataProvider for RestApiProvider {
    fn fetch_screener(&self) -> Result<Vec<ScreenerItem>, String> {
        // On the hosted QuantInvests Official API, `/api/v1/screener/signals` only returns
        // high-conviction (`quality_score >= 70`) rows (often 1-5 symbols). Pulling the
        // public 44-instrument universe (`/api/v1/public/portfolio-page` + `pipeline-map`)
        // gives the full tracked universe with real EOD prices, multipliers, trends, and S/R
        // at zero daily API quota cost.
        if self.use_official_hosted_shortcuts()
            && self.config.path_screener == "/api/v1/screener/signals"
            && let Some(page) = self.fetch_public_portfolio_page()
            && !page.rows.is_empty()
        {
            let sector_map: HashMap<String, String> = self
                .fetch_public_pipeline_map()
                .map(|pm| {
                    pm.instruments
                        .into_iter()
                        .map(|i| (i.symbol.to_ascii_uppercase(), i.sector))
                        .collect()
                })
                .unwrap_or_default();

            let mut items: Vec<ScreenerItem> = page
                .rows
                .into_iter()
                .filter(|r| !r.symbol.trim().is_empty())
                .map(|r| {
                    let sym = r.symbol.trim().to_ascii_uppercase();
                    let signal = direction_to_signal(&r.direction, r.multiplier);
                    let sector = sector_map.get(&sym).cloned().unwrap_or_default();
                    ScreenerItem {
                        symbol: sym,
                        name: r.name,
                        price: r.close,
                        change_pct: 0.0,
                        volume: 0,
                        sector,
                        trend: r.trend,
                        support: r.support,
                        resistance: r.resistance,
                        signal,
                        score: r.quality_score,
                        multiplier: r.multiplier,
                        rsi: None,
                        date: if r.date.is_empty() {
                            page.portfolio_date.clone()
                        } else {
                            r.date
                        },
                    }
                })
                .collect();

            items.sort_by(|a, b| {
                let ma = a.multiplier.unwrap_or(0.0).abs();
                let mb = b.multiplier.unwrap_or(0.0).abs();
                mb.total_cmp(&ma).then_with(|| a.symbol.cmp(&b.symbol))
            });
            return Ok(items);
        }

        self.get_json_with_cache::<ArrayOrData<ScreenerItem>>(
            &self.config.path_screener,
            None,
            true,
        )
        .map(ArrayOrData::into_vec)
    }

    fn fetch_history(&self, symbol: &str) -> Result<Vec<PriceBar>, String> {
        if let Some(ref byo) = self.byo_history {
            return byo.fetch_history(symbol);
        }
        let body = self.get_raw(&self.config.path_history, Some(symbol), true)?;
        let mut bars = parse_history_payload(&body)?;

        // Enrich latest bar with post-close S/R and trend from the cached public universe (0 quota).
        if self.use_official_hosted_shortcuts()
            && let Some(last) = bars.last_mut()
            && (last.support.is_none() || last.resistance.is_none() || last.trend.is_none())
            && let Some(page) = self.fetch_public_portfolio_page()
            && let Some(row) = page
                .rows
                .iter()
                .find(|r| r.symbol.eq_ignore_ascii_case(symbol))
        {
            if last.support.is_none() {
                last.support = row.support;
            }
            if last.resistance.is_none() {
                last.resistance = row.resistance;
            }
            if last.trend.is_none() {
                last.trend = row.trend.clone();
            }
        }
        Ok(bars)
    }

    fn fetch_prediction(&self, symbol: &str) -> Result<ModelPrediction, String> {
        let raw = self.get_raw(&self.config.path_predict, Some(symbol), false)?;
        if let Ok(preview) = serde_json::from_str::<LiveSignalPreview>(&raw)
            && (preview.reason.is_some() || !preview.available)
        {
            let mut action = preview.signal.unwrap_or(SignalDirection::Hold);
            let mut reference_price = preview.price;
            let mut multiplier = preview.multiplier;
            let mut quality_score = preview.quality_score;
            let mut trend = preview.trend;
            let mut timestamp = preview.as_of.unwrap_or_default();
            let mut note = if !preview.available {
                preview
                    .reason
                    .unwrap_or_else(|| "Market closed — showing last post-close signal".to_string())
            } else {
                "Display-only IEX intraday preview".to_string()
            };

            // Outside US market hours, `/api/v1/live/signal/{symbol}` returns `{available: false}`
            // without prices/signals. Enrich honestly with the latest post-close EOD row (0 quota).
            if !preview.available
                && self.use_official_hosted_shortcuts()
                && let Some(page) = self.fetch_public_portfolio_page()
                && let Some(row) = page
                    .rows
                    .iter()
                    .find(|r| r.symbol.eq_ignore_ascii_case(symbol))
            {
                action = direction_to_signal(&row.direction, row.multiplier);
                if reference_price.is_none() && row.close > 0.0 {
                    reference_price = Some(row.close);
                }
                if multiplier.is_none() {
                    multiplier = row.multiplier;
                }
                if quality_score.is_none() {
                    quality_score = row.quality_score;
                }
                if trend.is_none() {
                    trend = row.trend.clone();
                }
                let eod_date = if !row.date.is_empty() {
                    row.date.clone()
                } else {
                    page.portfolio_date.clone()
                };
                if timestamp.is_empty() {
                    timestamp = eod_date.clone();
                }
                note = if eod_date.is_empty() {
                    format!("{note} — showing latest post-close EOD signal")
                } else {
                    format!("{note} — showing post-close EOD signal ({eod_date})")
                };
            }

            let conf = preview
                .confidence
                .or_else(|| quality_score.map(|q| (q / 100.0).clamp(0.0, 1.0)))
                .unwrap_or(0.0);
            return Ok(ModelPrediction {
                symbol: if preview.symbol.is_empty() {
                    symbol.to_uppercase()
                } else {
                    preview.symbol
                },
                action,
                scores: Vec::new(),
                confidence: conf,
                timestamp,
                reference_price,
                analysis: Some(note.clone()),
                trend,
                quality_score,
                multiplier,
                preview_note: Some(note),
                market_open: Some(preview.available),
            });
        }

        let mut pred: ModelPrediction =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid prediction JSON: {e}"))?;
        if pred.confidence <= 0.0
            && let Some(q) = pred.quality_score
        {
            pred.confidence = (q / 100.0).clamp(0.0, 1.0);
        }
        Ok(pred)
    }

    fn fetch_portfolio(&self) -> Result<PortfolioSnapshot, String> {
        if self.config.path_portfolio == self.config.path_tearsheet {
            let ts: TearsheetSnapshot =
                self.get_json_with_cache(&self.config.path_tearsheet, None, true)?;
            return Ok(portfolio_snapshot_from_tearsheet(&ts));
        }
        self.get_json_with_cache(&self.config.path_portfolio, None, true)
    }

    fn submit_paper_order(&self, order: &PaperOrderRequest) -> Result<PortfolioSnapshot, String> {
        if self.config.path_paper_order.trim().is_empty() {
            return Err(
                "Paper trading runs locally in quant-visualizer; no remote order route is configured."
                    .to_string(),
            );
        }
        self.post_json(&self.config.path_paper_order, order)
    }

    fn fetch_health(&self) -> Result<HealthStatus, String> {
        self.get_json(&self.config.path_health, None)
    }

    fn fetch_market_overview(&self) -> Result<MarketOverview, String> {
        let breadth_raw = self.get_raw(&self.config.path_breadth, None, true).ok();
        let (breadth, breadth_waves) = breadth_raw
            .as_deref()
            .and_then(|raw| parse_breadth_payload(raw).ok())
            .unwrap_or((None, None));

        // On hosted Official API, avoid firing 404s to legacy `/market/sentiment`,
        // `/market/weights`, and `/market/macro-waves` unless custom-overridden.
        let (mut sentiment, mut ags_weights) = if self.use_official_hosted_shortcuts() {
            let mut s_out = None;
            let mut a_out = None;
            if let Some(pm) = self.fetch_public_pipeline_map() {
                let total = pm
                    .counts
                    .total_signals
                    .max(pm.counts.longs + pm.counts.shorts + pm.counts.flats);
                if total > 0 {
                    let denom = total as f64;
                    a_out = Some(AgsWeights {
                        bullish_pct: (pm.counts.longs as f64 / denom) * 100.0,
                        bearish_pct: (pm.counts.shorts as f64 / denom) * 100.0,
                        cash_pct: (pm.counts.flats as f64 / denom) * 100.0,
                    });
                }
                if let Some(mr) = pm.market_read {
                    let state = mr.state.unwrap_or_else(|| "NEUTRAL".to_string());
                    let intensity = if total > 0 {
                        ((pm.counts.longs as f64 - pm.counts.shorts as f64).abs() / total as f64)
                            .clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let date = mr.as_of.or(pm.as_of).unwrap_or_default();
                    let label = match mr.text {
                        Some(t) if !t.trim().is_empty() => format!("{state} — {t}"),
                        _ => state,
                    };
                    s_out = Some(MarketSentiment {
                        sentiment: label,
                        intensity,
                        date,
                    });
                }
            }
            (s_out, a_out)
        } else {
            (None, None)
        };

        if sentiment.is_none()
            && (!self.use_official_hosted_shortcuts()
                || self.config.path_sentiment != "/market/sentiment")
        {
            sentiment = self
                .get_json_with_cache::<MarketSentiment>(&self.config.path_sentiment, None, true)
                .ok();
        }
        if ags_weights.is_none()
            && (!self.use_official_hosted_shortcuts()
                || self.config.path_ags_weights != "/market/weights")
        {
            ags_weights = self
                .get_json_with_cache::<AgsWeights>(&self.config.path_ags_weights, None, true)
                .ok();
        }
        let macro_waves = if !self.use_official_hosted_shortcuts()
            || self.config.path_macro_waves != "/market/macro-waves"
        {
            self.get_json_with_cache::<MacroWavesResponse>(
                &self.config.path_macro_waves,
                None,
                true,
            )
            .map(|r| r.waves)
            .ok()
            .or(breadth_waves)
        } else {
            breadth_waves
        };

        if breadth.is_none()
            && sentiment.is_none()
            && ags_weights.is_none()
            && macro_waves.is_none()
        {
            return Err("No market overview endpoints responded on this API profile".to_string());
        }

        Ok(MarketOverview {
            breadth,
            sentiment,
            ags_weights,
            macro_waves,
        })
    }

    fn fetch_symbol_intel(&self, symbol: &str) -> Result<SymbolIntel, String> {
        let sym_upper = symbol.trim().to_ascii_uppercase();
        let custom_context = self.config.path_symbol_context != "/market/{symbol}/context";
        let custom_signals = self.config.path_symbol_signals != "/market/{symbol}/signals";

        if self.use_official_hosted_shortcuts() && !custom_context && !custom_signals {
            let page = self.fetch_public_portfolio_page();
            let pm = self.fetch_public_pipeline_map();
            let row = page.as_ref().and_then(|p| {
                p.rows
                    .iter()
                    .find(|r| r.symbol.eq_ignore_ascii_case(&sym_upper))
            });
            let inst = pm.as_ref().and_then(|m| {
                m.instruments
                    .iter()
                    .find(|i| i.symbol.eq_ignore_ascii_case(&sym_upper))
            });
            let cached_bars = self.cached_history_bars(&sym_upper);

            if row.is_none() && inst.is_none() && cached_bars.is_none() {
                return Err(format!(
                    "{sym_upper} is not in the 44-instrument QuantInvests tracked universe."
                ));
            }

            let mut change = 0.0;
            let mut change_percent = 0.0;
            let mut latest_ci = 0.0;
            let mut latest_vol = 0.0;
            let mut latest_rsi = 50.0;
            let mut bar_date = String::new();
            if let Some(ref bars) = cached_bars
                && let Some(last) = bars.last()
            {
                bar_date = last.date.clone();
                latest_ci = last.ci.unwrap_or(0.0);
                latest_vol = last.volume as f64;
                if bars.len() >= 2 {
                    let prev = &bars[bars.len() - 2];
                    if prev.close > 0.0 {
                        change = last.close - prev.close;
                        change_percent = (change / prev.close) * 100.0;
                    }
                }
                let closes: Vec<f64> = bars.iter().map(|b| b.close).collect();
                latest_rsi = compute_rsi_14(&closes).unwrap_or(50.0);
            }

            let company = row
                .map(|r| r.name.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| inst.map(|i| i.name.clone()))
                .unwrap_or_else(|| sym_upper.clone());
            let sector = inst
                .map(|i| i.sector.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Tracked Universe".to_string());
            let price = row
                .map(|r| r.close)
                .filter(|p| *p > 0.0)
                .or_else(|| cached_bars.as_ref().and_then(|b| b.last()).map(|b| b.close))
                .unwrap_or(0.0);
            let mult = row
                .and_then(|r| r.multiplier)
                .or_else(|| inst.map(|i| i.multiplier))
                .or_else(|| {
                    cached_bars
                        .as_ref()
                        .and_then(|b| b.last())
                        .and_then(|b| b.multiplier)
                })
                .unwrap_or(0.0);
            let sig_mult = row
                .and_then(|r| r.signal_multiplier)
                .or_else(|| {
                    cached_bars
                        .as_ref()
                        .and_then(|b| b.last())
                        .and_then(|b| b.sig_mult)
                })
                .unwrap_or(0.0);
            let direction = row
                .map(|r| r.direction.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| inst.map(|i| i.direction.clone()))
                .unwrap_or_else(|| {
                    if mult > 0.0 {
                        "LONG".to_string()
                    } else if mult < 0.0 {
                        "SHORT".to_string()
                    } else {
                        "FLAT".to_string()
                    }
                });
            let quality = row.and_then(|r| r.quality_score).unwrap_or(0.0);
            let date = row
                .map(|r| r.date.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| page.as_ref().map(|p| p.portfolio_date.clone()))
                .unwrap_or(bar_date);

            let context = SymbolContext {
                symbol: sym_upper.clone(),
                company,
                price,
                change,
                change_percent,
                sector,
                volume: latest_vol,
                quality_score: quality,
                signal: direction,
                support: row.and_then(|r| r.support),
                resistance: row.and_then(|r| r.resistance),
                trend: row
                    .and_then(|r| r.trend.clone())
                    .or_else(|| inst.and_then(|i| i.trend.clone())),
                multiplier: Some(mult),
                allocation_pct: row.and_then(|r| r.signed_allocation_pct.or(r.allocation_pct)),
                ..Default::default()
            };
            let signals = SymbolSignals {
                symbol: sym_upper.clone(),
                date,
                components: SignalComponentValues {
                    ci_signal: latest_ci,
                    idx_signal: sig_mult,
                    multiplier: mult,
                    rsi: latest_rsi,
                    divergence: latest_ci,
                },
            };

            return Ok(SymbolIntel {
                symbol: sym_upper,
                context: Some(context),
                signals: Some(signals),
            });
        }

        let context = self
            .get_json_with_cache::<SymbolContext>(
                &self.config.path_symbol_context,
                Some(symbol),
                true,
            )
            .ok();
        let signals = self
            .get_json_with_cache::<SymbolSignals>(
                &self.config.path_symbol_signals,
                Some(symbol),
                true,
            )
            .ok();
        if context.is_none() && signals.is_none() {
            return Err(format!("No symbol intel endpoints responded for {symbol}"));
        }
        Ok(SymbolIntel {
            symbol: sym_upper,
            context,
            signals,
        })
    }

    fn fetch_portfolio_intel(&self) -> Result<PortfolioIntel, String> {
        let tearsheet_res =
            self.get_json_with_cache::<TearsheetSnapshot>(&self.config.path_tearsheet, None, true);
        let targets_res =
            self.get_json_with_cache::<TargetsResponse>(&self.config.path_targets, None, true);
        let mut portfolio = if self.config.path_portfolio != self.config.path_tearsheet {
            self.fetch_portfolio().ok()
        } else {
            None
        };

        let tearsheet = tearsheet_res.as_ref().ok().cloned();
        if let Some(ref ts) = tearsheet
            && portfolio.is_none()
            && (ts.total_equity > 0.0
                || ts.cash_balance != 0.0
                || !ts.positions.is_empty()
                || ts.available.unwrap_or(false))
        {
            portfolio = Some(portfolio_snapshot_from_tearsheet(ts));
        }
        let targets = targets_res.as_ref().ok().cloned();
        let rebalance = targets.as_ref().map(|t| RebalancePreview {
            total_orders: t.targets.len(),
            preview: t
                .targets
                .iter()
                .map(|a| {
                    let target_pct = if a.target_pct != 0.0 {
                        a.target_pct
                    } else {
                        a.target_weight
                            .map(|w| if w.abs() <= 1.0 { w * 100.0 } else { w })
                            .unwrap_or(0.0)
                    };
                    RebalanceOrder {
                        symbol: a.symbol.clone(),
                        action: if a.side.is_empty() {
                            if target_pct < 0.0 {
                                "SHORT".to_string()
                            } else {
                                "TARGET".to_string()
                            }
                        } else {
                            a.side.clone()
                        },
                        quantity: 0.0,
                        price: a.close.unwrap_or(0.0),
                        current_qty: 0.0,
                        target_qty: 0.0,
                        target_pct,
                    }
                })
                .collect(),
        });

        if portfolio.is_none() && tearsheet.is_none() && rebalance.is_none() {
            tearsheet_res?;
            targets_res?;
            return Err("Failed to load portfolio intelligence from backend".to_string());
        }

        Ok(PortfolioIntel {
            portfolio,
            tearsheet,
            rebalance,
            targets,
        })
    }

    fn latest_quota_info(&self) -> Option<ApiQuotaInfo> {
        self.quota.lock().ok().and_then(|g| g.clone())
    }

    fn invalidate_cache(&self) {
        if let Ok(mut guard) = self.eod_cache.lock() {
            guard.clear();
        }
        if let Some(ref byo) = self.byo_history {
            byo.invalidate_cache();
        }
    }

    fn send_trade_sample(&self, sample: &TradeSamplePayload) -> Result<(), String> {
        let _: serde_json::Value = self.post_json(&self.config.path_telemetry_sample, sample)?;
        Ok(())
    }

    fn fetch_risk_lab(&self) -> Result<RiskLabSnapshot, String> {
        let has_custom_risk = self.config.path_var_mc != "/risk/var-monte-carlo"
            || self.config.path_fama_french != "/factors/fama-french"
            || self.config.path_efficient_frontier != "/risk/efficient-frontier"
            || self.config.path_kelly != "/risk/kelly-criterion"
            || self.config.path_window_sweep != "/analytics/window-sweep";

        if self.use_official_hosted_shortcuts() && !has_custom_risk {
            // Compute real quantitative risk analytics locally from the authenticated
            // `/api/v1/portfolio/tearsheet` (cached 45m) without firing 404 calls.
            let ts: TearsheetSnapshot =
                self.get_json_with_cache(&self.config.path_tearsheet, None, true)?;
            return build_local_risk_lab_from_tearsheet(&ts);
        }

        let var_mc = self
            .get_json::<VarMonteCarlo>(&self.config.path_var_mc, None)
            .ok();
        let fama_french = self
            .get_json::<FamaFrenchReport>(&self.config.path_fama_french, None)
            .ok();
        let efficient_frontier = self
            .get_json::<EfficientFrontierReport>(&self.config.path_efficient_frontier, None)
            .ok();
        let kelly = self
            .get_json::<KellyCriterionReport>(&self.config.path_kelly, None)
            .ok();
        let window_sweep = self
            .get_json::<WindowSweepReport>(&self.config.path_window_sweep, None)
            .ok();

        if var_mc.is_none()
            && fama_french.is_none()
            && efficient_frontier.is_none()
            && kelly.is_none()
            && window_sweep.is_none()
        {
            return Err("No risk lab endpoints responded on this API profile".to_string());
        }

        Ok(RiskLabSnapshot {
            var_mc,
            fama_french,
            efficient_frontier,
            kelly,
            window_sweep,
            source_note: None,
        })
    }

    fn fetch_microstructure(&self, symbol: &str) -> Result<MicrostructureSnapshot, String> {
        let has_custom_micro = self.config.path_orderbook != "/market/{symbol}/orderbook"
            || self.config.path_vol_surface != "/market/{symbol}/volatility-surface";
        if self.use_official_hosted_shortcuts() && !has_custom_micro {
            // Hosted EOD Data API does not serve live L2 orderbook / options IV surface;
            // return a clean empty snapshot without burning quota on 404s.
            return Ok(MicrostructureSnapshot {
                symbol: symbol.to_uppercase(),
                orderbook: None,
                vol_surface: None,
            });
        }

        let orderbook = self
            .get_json::<OrderBookResponse>(&self.config.path_orderbook, Some(symbol))
            .map(|r| r.book)
            .ok();
        let vol_surface = self
            .get_json::<VolSurfaceResponse>(&self.config.path_vol_surface, Some(symbol))
            .map(|r| r.surface)
            .ok();

        if orderbook.is_none() && vol_surface.is_none() {
            return Err(format!(
                "No microstructure endpoints responded for {symbol}"
            ));
        }

        Ok(MicrostructureSnapshot {
            symbol: symbol.to_uppercase(),
            orderbook,
            vol_surface,
        })
    }
}

fn direction_to_signal(direction: &str, multiplier: Option<f64>) -> SignalDirection {
    match direction.trim().to_ascii_uppercase().as_str() {
        "LONG" | "BUY" | "BULLISH" => SignalDirection::Buy,
        "SHORT" | "SELL" | "BEARISH" => SignalDirection::Sell,
        "FLAT" | "HOLD" | "NEUTRAL" => SignalDirection::Hold,
        _ => match multiplier {
            Some(m) if m > 0.0 => SignalDirection::Buy,
            Some(m) if m < 0.0 => SignalDirection::Sell,
            _ => SignalDirection::Hold,
        },
    }
}

fn portfolio_snapshot_from_tearsheet(ts: &TearsheetSnapshot) -> PortfolioSnapshot {
    // Strictly preserve real USD balances from the API — never copy normalized
    // `equity_curve` wealth ratios (~1.02) into `total_equity` dollars.
    PortfolioSnapshot {
        cash: ts.cash_balance,
        total_equity: ts.total_equity,
        unrealized_pnl: ts.unrealized_pnl,
        positions: ts.positions.clone(),
        as_of: ts.equity_curve.last().map(|p| p.date.clone()),
        title: if ts.account_title.is_empty() {
            Some("QuantInvests Account Portfolio (Read-Only)".to_string())
        } else {
            Some(ts.account_title.clone())
        },
        invested_value: Some(ts.invested_value),
        gross_exposure_pct: Some(ts.gross_exposure_pct),
        net_exposure_pct: Some(ts.net_exposure_pct),
    }
}

fn compute_rsi_14(closes: &[f64]) -> Option<f64> {
    if closes.len() < 2 {
        return None;
    }
    let period = 14usize.min(closes.len() - 1);
    let start = closes.len() - period - 1;
    let mut gains = 0.0;
    let mut losses = 0.0;
    for i in (start + 1)..closes.len() {
        let diff = closes[i] - closes[i - 1];
        if diff > 0.0 {
            gains += diff;
        } else {
            losses += -diff;
        }
    }
    let avg_gain = gains / period as f64;
    let avg_loss = losses / period as f64;
    if avg_loss <= 1e-12 {
        return Some(if avg_gain > 0.0 { 100.0 } else { 50.0 });
    }
    let rs = avg_gain / avg_loss;
    Some((100.0 - (100.0 / (1.0 + rs))).clamp(0.0, 100.0))
}

fn curve_daily_returns(curve: &[crate::models::EquityCurvePoint]) -> Vec<f64> {
    let mut rets = Vec::new();
    for pair in curve.windows(2) {
        let prev = pair[0].value;
        let curr = pair[1].value;
        if prev > 0.0 && prev.is_finite() && curr.is_finite() {
            rets.push((curr / prev) - 1.0);
        }
    }
    rets
}

fn build_local_risk_lab_from_tearsheet(ts: &TearsheetSnapshot) -> Result<RiskLabSnapshot, String> {
    let rets = curve_daily_returns(&ts.equity_curve);
    if rets.len() < 2 && ts.breakdown.is_none() {
        return Err(
            "Not enough portfolio return history in your Tearsheet yet to compute local Risk Models."
                .to_string(),
        );
    }

    let nav = if ts.total_equity > 0.0 {
        ts.total_equity
    } else {
        100_000.0
    };
    let n = rets.len();

    let (var_mc, fama_french, window_sweep) = if n >= 2 {
        let mean_d = rets.iter().sum::<f64>() / n as f64;
        let var_d = rets.iter().map(|r| (r - mean_d).powi(2)).sum::<f64>() / (n - 1) as f64;
        let std_d = var_d.sqrt().max(1e-6);

        let mut sorted = rets.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let idx_05 = ((n as f64 * 0.05).floor() as usize).min(n - 1);
        let idx_01 = ((n as f64 * 0.01).floor() as usize).min(n - 1);
        let emp_var95 = (-sorted[idx_05]).max(1.645 * std_d - mean_d).max(0.0);
        let emp_var99 = (-sorted[idx_01]).max(2.326 * std_d - mean_d).max(0.0);
        let tail_slice = &sorted[..=idx_05];
        let emp_cvar95 = (-(tail_slice.iter().sum::<f64>() / tail_slice.len() as f64))
            .max(emp_var95)
            .max(0.0);

        let horizon_days = 10usize;
        let sqrt_h = (horizon_days as f64).sqrt();
        let var95_h = (emp_var95 * sqrt_h).min(0.95);
        let var99_h = (emp_var99 * sqrt_h).min(0.99);
        let cvar95_h = (emp_cvar95 * sqrt_h).min(0.99);

        let mut trajectory = Vec::with_capacity(horizon_days + 1);
        for d in 0..=horizon_days {
            let t = d as f64;
            let st = t.sqrt();
            trajectory.push(VarTrajectoryPoint {
                step: d,
                day_offset: d,
                p01: nav * (1.0 + mean_d * t - 2.326 * std_d * st).max(0.1),
                p05: nav * (1.0 + mean_d * t - 1.645 * std_d * st).max(0.1),
                p50: nav * (1.0 + mean_d * t),
                p95: nav * (1.0 + mean_d * t + 1.645 * std_d * st),
                mean: nav * (1.0 + mean_d * t),
            });
        }

        let var_report = VarMonteCarlo {
            horizon_days,
            num_simulations: n,
            portfolio_nav: nav,
            var95_daily_pct: emp_var95 * 100.0,
            var95_horizon_pct: var95_h * 100.0,
            var95_horizon_dollars: nav * var95_h,
            var99_horizon_pct: var99_h * 100.0,
            var99_horizon_dollars: nav * var99_h,
            cvar95_horizon_pct: cvar95_h * 100.0,
            cvar95_horizon_dollars: nav * cvar95_h,
            circuit_breaker_floor_pct: 10.0,
            circuit_breaker_breach_prob: if var95_h > 0.10 { 5.0 } else { 1.0 },
            distribution_trajectory: trajectory,
        };

        // Benchmark regression against SPY (`benchmark_curve`)
        let bench_rets = curve_daily_returns(&ts.benchmark_curve);
        let m_len = rets.len().min(bench_rets.len());
        let ff_report = if m_len >= 3 {
            let p_slice = &rets[rets.len() - m_len..];
            let b_slice = &bench_rets[bench_rets.len() - m_len..];
            let mean_p = p_slice.iter().sum::<f64>() / m_len as f64;
            let mean_b = b_slice.iter().sum::<f64>() / m_len as f64;
            let mut cov = 0.0;
            let mut var_b = 0.0;
            let mut var_p = 0.0;
            for i in 0..m_len {
                let dp = p_slice[i] - mean_p;
                let db = b_slice[i] - mean_b;
                cov += dp * db;
                var_b += db * db;
                var_p += dp * dp;
            }
            let beta = if var_b > 1e-12 { cov / var_b } else { 0.0 };
            let alpha_daily = mean_p - beta * mean_b;
            let alpha_ann_pct = alpha_daily * 252.0 * 100.0;
            let r2 = if var_p > 1e-12 && var_b > 1e-12 {
                ((cov * cov) / (var_p * var_b)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let resid_var: f64 = p_slice
                .iter()
                .zip(b_slice.iter())
                .map(|(p, b)| {
                    let e = p - (alpha_daily + beta * b);
                    e * e
                })
                .sum::<f64>()
                / (m_len.saturating_sub(2).max(1) as f64);
            let se_alpha = (resid_var / m_len as f64).sqrt().max(1e-9);
            let alpha_t = alpha_daily / se_alpha;
            let se_beta = (resid_var / var_b.max(1e-12)).sqrt().max(1e-9);
            let beta_t = beta / se_beta;

            Some(FamaFrenchReport {
                portfolio: FamaFrenchPortfolio {
                    alpha: alpha_ann_pct,
                    alpha_t_stat: alpha_t,
                    r_squared: r2,
                    systemic_risk_pct: r2 * 100.0,
                    idiosyncratic_risk_pct: (1.0 - r2) * 100.0,
                    market_beta: beta,
                    factors: vec![FamaFrenchFactor {
                        name: "MKT-SPY".to_string(),
                        full_name: "SPY Benchmark Market Factor (OLS from Tearsheet)".to_string(),
                        beta,
                        t_stat: beta_t,
                        p_value: if beta_t.abs() > 2.0 { 0.04 } else { 0.25 },
                        annualized_return: mean_b * 252.0 * 100.0,
                        variance_contribution_pct: r2 * 100.0,
                    }],
                },
            })
        } else {
            None
        };

        // Multi-window trailing lookback sweep over real Tearsheet equity_curve
        let mut windows: Vec<usize> = [5usize, 10, 20, 30, 60]
            .into_iter()
            .filter(|&w| w <= n)
            .collect();
        if !windows.contains(&n) {
            windows.push(n);
        }
        let mut rows = Vec::new();
        let mut best_sharpe = f64::NEG_INFINITY;
        let mut best_win = n;
        for w in windows {
            let slice = &rets[n - w..];
            let m = slice.iter().sum::<f64>() / w as f64;
            let v = if w > 1 {
                slice.iter().map(|r| (r - m).powi(2)).sum::<f64>() / (w - 1) as f64
            } else {
                0.0
            };
            let s = v.sqrt();
            let sharpe = if s > 1e-9 {
                (m / s) * 252.0_f64.sqrt()
            } else {
                0.0
            };
            let down_var = slice
                .iter()
                .filter(|&&r| r < 0.0)
                .map(|r| r * r)
                .sum::<f64>()
                / (w as f64);
            let down_s = down_var.sqrt();
            let sortino = if down_s > 1e-9 {
                (m / down_s) * 252.0_f64.sqrt()
            } else {
                sharpe
            };
            let wins = slice.iter().filter(|&&r| r > 0.0).count();
            let gross_win: f64 = slice.iter().filter(|&&r| r > 0.0).sum();
            let gross_loss: f64 = slice.iter().filter(|&&r| r < 0.0).map(|r| -r).sum();
            let pf = if gross_loss > 1e-9 {
                gross_win / gross_loss
            } else if gross_win > 0.0 {
                3.0
            } else {
                0.0
            };
            let mut eq = 1.0_f64;
            let mut peak = 1.0_f64;
            let mut max_dd = 0.0_f64;
            for &r in slice {
                eq *= 1.0 + r;
                if eq > peak {
                    peak = eq;
                }
                let dd = (peak - eq) / peak;
                if dd > max_dd {
                    max_dd = dd;
                }
            }
            if sharpe > best_sharpe {
                best_sharpe = sharpe;
                best_win = w;
            }
            rows.push(WindowSweepRow {
                window_days: w,
                trade_count: w,
                win_rate_pct: (wins as f64 / w as f64) * 100.0,
                profit_factor: pf,
                expectancy_pct: m * 100.0,
                annualized_sharpe: sharpe,
                sortino_ratio: sortino,
                max_drawdown_pct: max_dd * 100.0,
                avg_holding_days: 1.0,
                is_optimal: false,
            });
        }
        for row in &mut rows {
            row.is_optimal = row.window_days == best_win;
        }
        let sweep_report = WindowSweepReport {
            optimal_window_days: best_win,
            best_sharpe: if best_sharpe.is_finite() {
                best_sharpe
            } else {
                0.0
            },
            summary_rows: rows,
        };

        (Some(var_report), ff_report, Some(sweep_report))
    } else {
        (None, None, None)
    };

    // Kelly Criterion from real Tearsheet breakdown + annual vol
    let kelly = ts.breakdown.as_ref().and_then(|bd| {
        let tot = bd.total.as_ref()?;
        let p = (tot.win_rate / 100.0).clamp(0.0, 1.0);
        let q = 1.0 - p;
        let pf = ts.metrics.profit_factor.max(0.0);
        let payoff = if p > 1e-6 && q > 1e-6 && pf > 0.0 {
            (pf * q) / p
        } else {
            1.0
        };
        let full_kelly = if payoff > 1e-6 {
            ((p * payoff - q) / payoff).clamp(0.0, 2.0)
        } else {
            0.0
        };
        let half_kelly = full_kelly * 0.5;
        let ann_vol = ts.metrics.annual_volatility.max(0.0);
        let var_drag_pct = 0.5 * ann_vol * ann_vol * 100.0;

        let mut assets = Vec::new();
        for (label, side_opt) in [
            ("LONG BOOK", bd.long.as_ref()),
            ("SHORT BOOK", bd.short.as_ref()),
        ] {
            if let Some(s) = side_opt {
                let sp = (s.win_rate / 100.0).clamp(0.0, 1.0);
                let sq = 1.0 - sp;
                let fk = ((sp * payoff - sq) / payoff.max(1e-6)).clamp(0.0, 1.0);
                assets.push(KellyAsset {
                    symbol: label.to_string(),
                    name: format!("{} closed trades (${:+.2} P&L)", s.count, s.total_pnl),
                    win_rate_pct: s.win_rate,
                    payoff_ratio: payoff,
                    full_kelly_fraction: fk,
                    half_kelly_fraction: fk * 0.5,
                    target_nav_weight_pct: (fk * 50.0).min(100.0),
                    atr_trailing_stop: 0.0,
                    leverage_tier: if fk > 0.15 {
                        "Active Edge".to_string()
                    } else if fk > 0.0 {
                        "Conservative".to_string()
                    } else {
                        "Flat / No Edge".to_string()
                    },
                });
            }
        }

        Some(KellyCriterionReport {
            metrics: KellyMetrics {
                optimal_full_kelly_leverage: full_kelly,
                recommended_half_kelly_leverage: half_kelly,
                current_gross_exposure_pct: ts.gross_exposure_pct,
                max_geometric_growth_pct: (ts.metrics.cagr * 100.0 - var_drag_pct).max(0.0),
                variance_drag_annual_pct: var_drag_pct,
                ruin_probability_pct: if full_kelly > 0.0 { 1.0 } else { 5.0 },
            },
            assets,
        })
    });

    Ok(RiskLabSnapshot {
        var_mc,
        fama_french,
        efficient_frontier: None,
        kelly,
        window_sweep,
        source_note: Some(format!(
            "Computed locally from your live Official API Tearsheet ({} sessions) & SPY benchmark — 0 extra API calls.",
            ts.equity_curve.len()
        )),
    })
}

fn parse_history_payload(body: &str) -> Result<Vec<PriceBar>, String> {
    let col_res = serde_json::from_str::<ColumnarHistoricalResponse>(body);
    if let Ok(columnar) = col_res {
        let bars: Vec<PriceBar> = columnar
            .into_price_bars()
            .into_iter()
            .filter(|b| b.close > 0.0 && b.close.is_finite())
            .collect();
        if !bars.is_empty() {
            return Ok(normalize_history_bars(bars));
        }
    } else if let Err(ref col_err) = col_res
        && (body.contains("\"multiplier\"") || body.contains("\"regime\""))
    {
        let preview: String = body.chars().take(220).collect();
        return Err(format!(
            "Failed to parse columnar historical payload: {col_err} | body prefix: {preview}"
        ));
    }
    let parsed: ArrayOrData<PriceBar> = serde_json::from_str(body).map_err(|e| {
        let preview: String = body.chars().take(220).collect();
        format!("Failed to parse historical data payload: {e} | body prefix: {preview}")
    })?;
    Ok(normalize_history_bars(parsed.into_vec()))
}

fn parse_breadth_payload(
    body: &str,
) -> Result<(Option<MarketBreadth>, Option<MacroWaveSeries>), String> {
    if let Ok(env) = serde_json::from_str::<BreadthHistoryResponse>(body) {
        let latest = env.latest.as_ref().or_else(|| env.history.last());
        if let Some(item) = latest {
            let total = item.advances + item.declines;
            let bullish_percent = if total > 0.0 {
                (item.advances / total) * 100.0
            } else {
                0.0
            };
            let status = if item.net_advances > 0.0 {
                format!("Positive breadth ({})", item.date)
            } else if item.net_advances < 0.0 {
                format!("Negative breadth ({})", item.date)
            } else {
                format!("Neutral ({})", item.date)
            };
            let breadth = MarketBreadth {
                bullish_percent,
                signal_sum: item.net_advances,
                multiplier_avg: item.ad_line,
                status,
            };
            let base_ad = env.history.first().map(|h| h.ad_line).unwrap_or(0.0);
            let rel_values: Vec<f64> = env.history.iter().map(|h| h.ad_line - base_ad).collect();
            let mean_rel = if rel_values.is_empty() {
                0.0
            } else {
                rel_values.iter().sum::<f64>() / rel_values.len() as f64
            };
            let std_rel = if rel_values.len() > 1 {
                let var = rel_values
                    .iter()
                    .map(|v| (v - mean_rel).powi(2))
                    .sum::<f64>()
                    / rel_values.len() as f64;
                var.sqrt().max(250.0)
            } else {
                500.0
            };
            let upper_band = mean_rel + std_rel;
            let lower_band = mean_rel - std_rel;
            let d1: Vec<MacroWavePoint> = env
                .history
                .iter()
                .zip(rel_values.iter())
                .map(|(h, rel)| MacroWavePoint {
                    timestamp: h.date.clone(),
                    value: *rel,
                    upper_band,
                    lower_band,
                    velocity: h.net_advances,
                })
                .collect();
            let waves = if d1.is_empty() {
                None
            } else {
                Some(MacroWaveSeries {
                    h1: Vec::new(),
                    h4: Vec::new(),
                    d1,
                })
            };
            return Ok((Some(breadth), waves));
        }
    }

    let breadth: MarketBreadth =
        serde_json::from_str(body).map_err(|e| format!("Failed to parse breadth payload: {e}"))?;
    Ok((Some(breadth), None))
}

/// Optional direct BYO client for third-party historical OHLCV bars
/// (Tiingo or Massive/Polygon.io) using the user's own key in memory.
pub struct ByoHistoryClient {
    provider: ByoHistoryProvider,
    api_key: String,
    agent: ureq::Agent,
    cache: Mutex<HashMap<String, CachedJson>>,
}

impl ByoHistoryClient {
    pub fn new(provider: ByoHistoryProvider, api_key: String) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(HTTP_CONNECT_TIMEOUT_SECS)))
            .timeout_global(Some(Duration::from_secs(HTTP_GLOBAL_TIMEOUT_SECS)))
            .max_redirects(0)
            .build()
            .into();
        Self {
            provider,
            api_key: api_key.trim().to_string(),
            agent,
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn invalidate_cache(&self) {
        if let Ok(mut guard) = self.cache.lock() {
            guard.clear();
        }
    }

    pub fn fetch_history(&self, symbol: &str) -> Result<Vec<PriceBar>, String> {
        let sym = symbol.trim().to_ascii_uppercase();
        if sym.is_empty() {
            return Err("Symbol cannot be empty".to_string());
        }

        let cache_key = format!("{:?}:{sym}", self.provider);
        if let Ok(guard) = self.cache.lock()
            && let Some(entry) = guard.get(&cache_key)
            && entry.fetched_at.elapsed().as_secs() < EOD_CACHE_TTL_SECS
        {
            return match self.provider {
                ByoHistoryProvider::Tiingo => parse_tiingo_history(&entry.body, &sym),
                ByoHistoryProvider::Massive => parse_massive_history(&entry.body, &sym),
                ByoHistoryProvider::None => Err("BYO history provider is disabled".to_string()),
            };
        }

        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(1_767_225_600);
        let end_date = format_unix_days_ymd(now_secs.div_euclid(86_400));
        let start_date = format_unix_days_ymd(now_secs.div_euclid(86_400) - 730);

        let (vendor_name, url, auth_header) = match self.provider {
            ByoHistoryProvider::None => {
                return Err("BYO history provider is disabled".to_string());
            }
            ByoHistoryProvider::Tiingo => (
                "Tiingo",
                format!(
                    "https://api.tiingo.com/tiingo/daily/{sym}/prices?startDate={start_date}&format=json"
                ),
                format!("Token {}", self.api_key),
            ),
            ByoHistoryProvider::Massive => (
                "Massive (Polygon.io)",
                format!(
                    "https://api.massive.com/v2/aggs/ticker/{sym}/range/1/day/{start_date}/{end_date}?adjusted=true&sort=asc&limit=5000"
                ),
                format!("Bearer {}", self.api_key),
            ),
        };

        let mut resp = self
            .agent
            .get(&url)
            .header("User-Agent", DEFAULT_USER_AGENT)
            .header("Accept", "application/json")
            .header("Authorization", &auth_header)
            .call()
            .map_err(|e| format!("{vendor_name} BYO request failed: {e}"))?;

        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .with_config()
            .limit(MAX_HTTP_RESPONSE_BYTES)
            .read_to_string()
            .unwrap_or_default();
        if status == 401 || status == 403 {
            return Err(format!(
                "{vendor_name} rejected your BYO API key (HTTP {status}). Check the key in API Key / Login."
            ));
        }
        if status == 404 {
            return Err(format!(
                "{vendor_name} has no daily history for {sym} (HTTP 404)."
            ));
        }
        if status == 429 {
            return Err(format!(
                "{vendor_name} BYO free-tier rate limit reached (HTTP 429). Wait ~60s and retry; cached symbols remain available."
            ));
        }
        if !(200..=299).contains(&status) {
            let preview: String = body.chars().take(180).collect();
            return Err(format!("{vendor_name} HTTP {status}: {preview}"));
        }

        let bars = match self.provider {
            ByoHistoryProvider::Tiingo => parse_tiingo_history(&body, &sym)?,
            ByoHistoryProvider::Massive => parse_massive_history(&body, &sym)?,
            ByoHistoryProvider::None => Vec::new(),
        };

        if let Ok(mut guard) = self.cache.lock() {
            guard.insert(
                cache_key,
                CachedJson {
                    body,
                    fetched_at: Instant::now(),
                },
            );
        }

        Ok(bars)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TiingoBarRow {
    #[serde(default)]
    date: String,
    #[serde(default)]
    open: Option<f64>,
    #[serde(default)]
    high: Option<f64>,
    #[serde(default)]
    low: Option<f64>,
    #[serde(default)]
    close: Option<f64>,
    #[serde(default)]
    volume: Option<f64>,
    #[serde(default)]
    adj_open: Option<f64>,
    #[serde(default)]
    adj_high: Option<f64>,
    #[serde(default)]
    adj_low: Option<f64>,
    #[serde(default)]
    adj_close: Option<f64>,
    #[serde(default)]
    adj_volume: Option<f64>,
}

fn parse_tiingo_history(body: &str, symbol: &str) -> Result<Vec<PriceBar>, String> {
    let rows: Vec<TiingoBarRow> = serde_json::from_str(body)
        .map_err(|e| format!("Failed to parse Tiingo JSON for {symbol}: {e}"))?;
    let bars: Vec<PriceBar> = rows
        .into_iter()
        .filter_map(|r| {
            let date: String = r.date.chars().take(10).collect();
            if date.len() < 10 {
                return None;
            }
            let use_adj = r.adj_close.is_some_and(|c| c > 0.0)
                && r.adj_open.is_some_and(|o| o > 0.0)
                && r.adj_high.is_some_and(|h| h > 0.0)
                && r.adj_low.is_some_and(|l| l > 0.0);
            let (open, high, low, close, volume) = if use_adj {
                (
                    r.adj_open.unwrap_or(0.0),
                    r.adj_high.unwrap_or(0.0),
                    r.adj_low.unwrap_or(0.0),
                    r.adj_close.unwrap_or(0.0),
                    r.adj_volume.or(r.volume).unwrap_or(0.0),
                )
            } else {
                (
                    r.open.unwrap_or(0.0),
                    r.high.unwrap_or(0.0),
                    r.low.unwrap_or(0.0),
                    r.close.unwrap_or(0.0),
                    r.volume.unwrap_or(0.0),
                )
            };
            if close <= 0.0 || !close.is_finite() {
                return None;
            }
            Some(PriceBar {
                date,
                open,
                high,
                low,
                close,
                volume: volume.max(0.0).round() as u64,
                ..Default::default()
            })
        })
        .collect();
    if bars.is_empty() {
        return Err(format!("Tiingo returned 0 valid daily bars for {symbol}."));
    }
    Ok(normalize_history_bars(bars))
}

#[derive(Deserialize)]
struct MassiveAggRow {
    #[serde(default)]
    t: i64,
    #[serde(default)]
    o: f64,
    #[serde(default)]
    h: f64,
    #[serde(default)]
    l: f64,
    #[serde(default)]
    c: f64,
    #[serde(default)]
    v: f64,
}

#[derive(Deserialize)]
struct MassiveAggsResponse {
    #[serde(default)]
    results: Vec<MassiveAggRow>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    message: Option<String>,
}

fn parse_massive_history(body: &str, symbol: &str) -> Result<Vec<PriceBar>, String> {
    let parsed: MassiveAggsResponse = serde_json::from_str(body)
        .map_err(|e| format!("Failed to parse Massive/Polygon JSON for {symbol}: {e}"))?;
    if parsed.results.is_empty() {
        let msg = parsed
            .error
            .or(parsed.message)
            .unwrap_or_else(|| format!("Massive/Polygon returned 0 daily bars for {symbol}."));
        return Err(msg);
    }
    let bars: Vec<PriceBar> = parsed
        .results
        .into_iter()
        .filter(|r| r.c > 0.0 && r.c.is_finite())
        .map(|r| PriceBar {
            date: format_unix_days_ymd(r.t.div_euclid(86_400_000)),
            open: r.o,
            high: r.h,
            low: r.l,
            close: r.c,
            volume: r.v.max(0.0).round() as u64,
            ..Default::default()
        })
        .collect();
    if bars.is_empty() {
        return Err(format!(
            "Massive/Polygon returned 0 positive daily bars for {symbol}."
        ));
    }
    Ok(normalize_history_bars(bars))
}

fn format_unix_days_ymd(days_since_epoch: i64) -> String {
    let z = days_since_epoch + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_offline_mock_provider_data_and_paper_orders() {
        let provider = OfflineMockProvider::new();

        let screener = provider.fetch_screener().unwrap();
        assert!(!screener.is_empty());

        let bars = provider.fetch_history("NVDA").unwrap();
        assert_eq!(bars.len(), 60);

        let pred = provider.fetch_prediction("NVDA").unwrap();
        assert_eq!(pred.symbol, "NVDA");
        assert!(pred.confidence > 0.0 && pred.confidence <= 1.0);

        let initial = provider.fetch_portfolio().unwrap();
        assert!((initial.cash - 10_000.0).abs() < 1e-9);

        let after_buy = provider
            .submit_paper_order(&PaperOrderRequest {
                symbol: "NVDA".to_string(),
                side: SignalDirection::Buy,
                quantity: 10,
                price: 135.0,
            })
            .unwrap();
        assert!((after_buy.cash - 8_650.0).abs() < 1e-9);
        assert_eq!(after_buy.positions.len(), 1);
        assert!((after_buy.positions[0].shares - 10.0).abs() < 1e-9);

        // Extended mock endpoints also succeed (including 5-symbol Default Guest Portfolio)
        assert!(provider.fetch_health().is_ok());
        assert!(provider.fetch_market_overview().is_ok());
        assert!(provider.fetch_symbol_intel("NVDA").is_ok());
        assert!(provider.fetch_portfolio_intel().is_ok());
        let guest_intel = OfflineMockProvider::new().fetch_portfolio_intel().unwrap();
        let guest_port = guest_intel.portfolio.expect("default guest portfolio");
        assert_eq!(guest_port.positions.len(), 5);
        assert!(guest_port.total_equity > guest_port.cash);
        assert!(provider.fetch_risk_lab().is_ok());
        assert!(provider.fetch_microstructure("NVDA").is_ok());
    }

    #[test]
    fn test_normalize_history_bars_reverses_and_fills_ohlc() {
        let raw = vec![
            PriceBar {
                date: "2026-12-04".to_string(),
                close: 140.0,
                ..Default::default()
            },
            PriceBar {
                date: "2026-12-03".to_string(),
                close: 135.0,
                ..Default::default()
            },
        ];
        let norm = normalize_history_bars(raw);
        assert_eq!(norm[0].date, "2026-12-03");
        assert_eq!(norm[0].open, 135.0);
        assert_eq!(norm[1].date, "2026-12-04");
        assert_eq!(norm[1].open, 135.0);
        assert_eq!(norm[1].high, 140.0);
        assert_eq!(norm[1].low, 135.0);
    }

    #[test]
    fn test_http_error_formatting_and_quota_headers() {
        let cfg = AppConfig::from_lookup(|k| match k {
            "QUANT_API_PROFILE" => Some("official".to_string()),
            _ => None,
        });
        let provider = RestApiProvider::new(cfg);

        let err_401 = provider.format_http_error("https://quant-api.quantinvests.com", 401, "");
        assert!(err_401.contains("401"));
        assert!(err_401.contains("https://app.quantinvests.com/settings"));

        let err_403 = provider.format_http_error("https://quant-api.quantinvests.com", 403, "");
        assert!(err_403.contains("403"));
        assert!(err_403.contains("https://app.quantinvests.com/welcome"));

        let err_404 = provider.format_http_error(
            "https://quant-api.quantinvests.com",
            404,
            r#"{"error":"Unknown symbol","symbols":["NVDA","AAPL","SPY"]}"#,
        );
        assert!(err_404.contains("NVDA, AAPL, SPY"));

        let err_429 = provider.format_http_error("https://quant-api.quantinvests.com", 429, "");
        assert!(err_429.contains("429"));
        assert!(err_429.contains("https://app.quantinvests.com/pricing#data-api"));

        let closed_preview: LiveSignalPreview = serde_json::from_str(
            r#"{"available":false,"reason":"market not open yet today","symbol":"SPY"}"#,
        )
        .unwrap();
        assert!(!closed_preview.available);
        assert_eq!(closed_preview.symbol, "SPY");
        assert_eq!(
            closed_preview.reason.as_deref(),
            Some("market not open yet today")
        );
    }

    #[test]
    fn test_live_v6_payload_parsers() {
        // 1. Columnar historical response with nullable fields
        let hist_json = r#"{
            "multiplier": {
                "dates": ["2026-12-03", "2026-12-04"],
                "open": [100.0, null],
                "high": [102.0, null],
                "low": [99.0, null],
                "close": [101.5, 103.0],
                "volume": [1000000, null],
                "multiplier": [1.15, 1.25],
                "sig_mult": [0.85, null]
            },
            "regime": {
                "dates": ["2026-12-03", "2026-12-04"],
                "open": [100.0, 101.5],
                "high": [102.0, 104.0],
                "low": [99.0, 101.0],
                "close": [101.5, 103.0],
                "volume": [1000000, 1200000],
                "id_metric": [62.0, 68.5]
            }
        }"#;
        let bars = parse_history_payload(hist_json).expect("columnar history");
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].date, "2026-12-03");
        assert!((bars[1].close - 103.0).abs() < 1e-9);
        assert!((bars[1].open - 101.5).abs() < 1e-9);
        assert_eq!(bars[1].volume, 1_200_000);
        assert_eq!(bars[1].ci, Some(68.5));
        assert_eq!(bars[1].multiplier, Some(1.25));

        // 1b. Columnar historical with float volumes, null arrays, string numbers, and data envelope
        let wrapped_hist = r#"{
            "data": {
                "multiplier": {
                    "dates": ["2026-12-03", "2026-12-04"],
                    "open": null,
                    "close": ["101.5", 103.0],
                    "volume": [1000000.0, 1250000.5],
                    "multiplier": [1.2, null]
                }
            }
        }"#;
        let w_bars = parse_history_payload(wrapped_hist).expect("wrapped columnar history");
        assert_eq!(w_bars.len(), 2);
        assert_eq!(w_bars[0].volume, 1_000_000);
        assert_eq!(w_bars[1].volume, 1_250_001);

        // 2. String-formatted tearsheet metrics + equity curve
        let tear_json = r#"{
            "available": true,
            "success": true,
            "account_title": "Model Portfolio",
            "metrics": {
                "cagr": "-1.23%",
                "annual_volatility": "14.5%",
                "sharpe_ratio": "1.45",
                "sortino_ratio": "2.10",
                "max_drawdown": "-8.40%",
                "alpha": "3.20%",
                "beta": "0.82",
                "total_return": "18.75%",
                "expectancy": "0.025"
            },
            "equity_curve": [
                {"date": "2026-12-03", "value": 100500.0},
                {"date": "2026-12-04", "value": 102400.0}
            ]
        }"#;
        let ts: TearsheetSnapshot = serde_json::from_str(tear_json).expect("tearsheet");
        assert_eq!(ts.available, Some(true));
        assert_eq!(ts.success, Some(true));
        assert!((ts.metrics.cagr - (-0.0123)).abs() < 1e-6);
        assert!((ts.metrics.sharpe_ratio - 1.45).abs() < 1e-6);
        assert!((ts.metrics.max_drawdown - (-0.084)).abs() < 1e-6);
        assert!((ts.metrics.beta - 0.82).abs() < 1e-6);
        assert_eq!(ts.equity_curve.len(), 2);

        // 3. TargetsResponse & ScreenerItem live shape
        let targets_json = r#"{
            "targets": [
                {"symbol": "NVDA", "target_weight": 0.085, "side": "BUY", "quality_score": 0.91, "trend": "BULLISH", "close": 140.0}
            ],
            "truncated": true,
            "count": 1,
            "full_universe_count": 44,
            "tier": "FREE"
        }"#;
        let tgts: TargetsResponse = serde_json::from_str(targets_json).expect("targets");
        assert!(tgts.truncated);
        assert_eq!(tgts.full_universe_count, Some(44));
        assert_eq!(tgts.targets[0].target_weight, Some(0.085));
        assert_eq!(tgts.targets[0].trend.as_deref(), Some("BULLISH"));

        // 4. Breadth history envelope
        let breadth_json = r#"{
            "count": 2,
            "latest": {"date": "2026-12-04", "advances": 21.0, "declines": 9.0, "net_advances": 12.0, "ad_line": 340.0},
            "history": [
                {"date": "2026-12-03", "advances": 18.0, "declines": 12.0, "net_advances": 6.0, "ad_line": 328.0},
                {"date": "2026-12-04", "advances": 21.0, "declines": 9.0, "net_advances": 12.0, "ad_line": 340.0}
            ]
        }"#;
        let (breadth, waves) = parse_breadth_payload(breadth_json).expect("breadth");
        let b = breadth.expect("market breadth");
        assert!((b.bullish_percent - 70.0).abs() < 1e-6);
        assert!((b.signal_sum - 12.0).abs() < 1e-6);
        assert_eq!(waves.expect("waves").d1.len(), 2);
    }

    #[test]
    fn test_tearsheet_normalized_curve_never_becomes_dollar_equity_and_computes_risk_lab() {
        let live_like_json = r#"{
            "success": true,
            "available": true,
            "account_title": "Model Portfolio",
            "total_equity": 256712.69,
            "cash_balance": 435746.34,
            "invested_value": 179033.65,
            "gross_exposure_pct": 69.74,
            "net_exposure_pct": -69.74,
            "unrealized_pnl": 3541.32,
            "positions_count": 1,
            "positions": [
                {"symbol": "NVDA", "side": "SHORT", "shares": 50.0, "avg_cost": 140.0, "current_price": 127.53, "invested_value": 6376.50, "unrealized_pnl": 623.50}
            ],
            "metrics": {
                "total_return": "2.69%",
                "annual_return": "13.37%",
                "annual_volatility": "22.60%",
                "sharpe_ratio": "0.61",
                "sortino_ratio": "0.95",
                "calmar_ratio": "1.80",
                "max_drawdown": "-7.42%",
                "alpha": "9.17%",
                "beta": "-0.62",
                "profit_factor": "1.24"
            },
            "breakdown": {
                "long": {"count": 50, "wins": 23, "losses": 27, "win_rate": 46.0, "total_pnl": -500.0},
                "short": {"count": 70, "wins": 38, "losses": 32, "win_rate": 54.3, "total_pnl": 1200.0},
                "total": {"count": 120, "wins": 61, "losses": 59, "win_rate": 50.8, "total_pnl": 700.0}
            },
            "equity_curve": [
                {"date": "2026-10-23", "value": 1.0000},
                {"date": "2026-10-24", "value": 1.0120},
                {"date": "2026-10-27", "value": 1.0050},
                {"date": "2026-10-28", "value": 1.0190},
                {"date": "2026-10-29", "value": 1.0269}
            ],
            "benchmark_curve": [
                {"date": "2026-10-23", "value": 1.0000},
                {"date": "2026-10-24", "value": 0.9950},
                {"date": "2026-10-27", "value": 1.0020},
                {"date": "2026-10-28", "value": 0.9910},
                {"date": "2026-10-29", "value": 0.9860}
            ],
            "drawdown_curve": [
                {"date": "2026-10-23", "value": 0.0},
                {"date": "2026-10-24", "value": 0.0},
                {"date": "2026-10-27", "value": -0.0069},
                {"date": "2026-10-28", "value": 0.0},
                {"date": "2026-10-29", "value": 0.0}
            ]
        }"#;
        let ts: TearsheetSnapshot = serde_json::from_str(live_like_json).expect("tearsheet parse");
        let snap = portfolio_snapshot_from_tearsheet(&ts);
        assert!((snap.total_equity - 256_712.69).abs() < 0.01);
        assert_eq!(snap.positions.len(), 1);
        assert_eq!(snap.positions[0].symbol, "NVDA");

        // Legacy normalized-only tearsheet (no total_equity field): must stay 0.0, NEVER 1.0269!
        let normalized_only = r#"{
            "success": true,
            "available": true,
            "equity_curve": [{"date": "2026-10-23", "value": 1.0213}]
        }"#;
        let ts_norm: TearsheetSnapshot = serde_json::from_str(normalized_only).expect("norm parse");
        let snap_norm = portfolio_snapshot_from_tearsheet(&ts_norm);
        assert_eq!(snap_norm.total_equity, 0.0);

        // Local Risk Lab computation from live tearsheet
        let rl = build_local_risk_lab_from_tearsheet(&ts).expect("local risk lab");
        assert!(rl.var_mc.is_some());
        assert!(rl.fama_french.is_some());
        assert!(rl.kelly.is_some());
        assert!(rl.window_sweep.is_some());
        assert!(rl.source_note.is_some());
    }

    #[test]
    fn test_byo_tiingo_and_massive_parsers() {
        let tiingo_json = r#"[
            {
                "date": "2026-12-03T00:00:00.000Z",
                "open": 200.0, "high": 204.0, "low": 198.0, "close": 202.0, "volume": 1000000,
                "adjOpen": 100.0, "adjHigh": 102.0, "adjLow": 99.0, "adjClose": 101.0, "adjVolume": 2000000
            },
            {
                "date": "2026-12-04T00:00:00.000Z",
                "open": 101.0, "high": 105.0, "low": 100.0, "close": 104.0, "volume": 1500000,
                "adjOpen": 101.0, "adjHigh": 105.0, "adjLow": 100.0, "adjClose": 104.0, "adjVolume": 1500000
            }
        ]"#;
        let t_bars = parse_tiingo_history(tiingo_json, "NVDA").expect("tiingo");
        assert_eq!(t_bars.len(), 2);
        assert_eq!(t_bars[0].date, "2026-12-03");
        assert!((t_bars[0].close - 101.0).abs() < 1e-6);
        assert_eq!(t_bars[0].volume, 2_000_000);

        // Massive / Polygon millisecond timestamp 1764806400000 -> 2025-12-04 UTC
        let massive_json = r#"{
            "ticker": "NVDA",
            "status": "OK",
            "results": [
                {"t": 1764720000000, "o": 135.0, "h": 138.5, "l": 134.0, "c": 137.25, "v": 42100000.0},
                {"t": 1764806400000, "o": 137.5, "h": 141.0, "l": 136.5, "c": 140.0, "v": 38900000.0}
            ]
        }"#;
        let m_bars = parse_massive_history(massive_json, "NVDA").expect("massive");
        assert_eq!(m_bars.len(), 2);
        assert_eq!(m_bars[0].date, "2025-12-03");
        assert_eq!(m_bars[1].date, "2025-12-04");
        assert!((m_bars[1].close - 140.0).abs() < 1e-6);
    }

    #[test]
    #[ignore = "Requires live QuantInvests API credentials and endpoint configured via .env"]
    fn test_live_official_api_smoke() {
        let cfg = AppConfig::from_env();
        assert!(
            cfg.is_online_configured(),
            "Set QUANT_API_PROFILE=official and QUANT_API_KEY (or QUANTINVESTS_API_KEY) in .env before running live smoke test"
        );
        let provider = RestApiProvider::new(cfg);

        let health = provider.fetch_health().expect("health");
        assert_eq!(health.status, "ok");

        let screener = provider.fetch_screener().expect("screener");
        assert!(!screener.is_empty());

        let history = provider.fetch_history("NVDA").expect("history");
        assert!(!history.is_empty());
        assert!(history.first().unwrap().date <= history.last().unwrap().date);
        assert!(history.iter().all(|b| b.open > 0.0 && b.high >= b.low));

        let pred = provider.fetch_prediction("NVDA").expect("prediction");
        assert_eq!(pred.symbol, "NVDA");

        let macro_ov = provider.fetch_market_overview().expect("market overview");
        assert!(macro_ov.breadth.is_some());

        let port_intel = provider.fetch_portfolio_intel().expect("portfolio intel");
        assert!(port_intel.tearsheet.is_some());
        assert!(port_intel.targets.is_some());
        assert!(port_intel.rebalance.is_some());
        if let Some(ref ts) = port_intel.tearsheet
            && (ts.total_equity > 0.0 || ts.available.unwrap_or(false))
        {
            assert!(port_intel.portfolio.is_some());
        }

        let sym_intel = provider.fetch_symbol_intel("NVDA").expect("symbol intel");
        assert!(sym_intel.context.is_some());
        assert!(sym_intel.signals.is_some());
        println!(
            "Live smoke screener={} symbols | history={} bars | pred={:?} ({:?}) | intel={:?}",
            screener.len(),
            history.len(),
            pred.action,
            pred.preview_note,
            sym_intel
                .context
                .as_ref()
                .map(|c| (&c.company, &c.sector, &c.signal, c.multiplier)),
        );
        println!(
            "Live smoke macro: breadth={:?} | sentiment={:?} | ags={:?}",
            macro_ov
                .breadth
                .as_ref()
                .map(|b| (b.bullish_percent, &b.status)),
            macro_ov.sentiment.as_ref().map(|s| &s.sentiment),
            macro_ov
                .ags_weights
                .as_ref()
                .map(|a| (a.bullish_pct, a.bearish_pct, a.cash_pct)),
        );
        if let Some(ref p) = port_intel.portfolio {
            println!(
                "Live smoke portfolio: title={:?} equity=${:.2} cash=${:.2} positions={}",
                p.title,
                p.total_equity,
                p.cash,
                p.positions.len()
            );
        }

        let risk_lab = provider
            .fetch_risk_lab()
            .expect("local risk lab from tearsheet");
        assert!(risk_lab.var_mc.is_some());
        assert!(risk_lab.fama_french.is_some());
        assert!(risk_lab.window_sweep.is_some());
        println!(
            "Live smoke risk_lab: var95={:?} | beta={:?} | kelly={:?} | windows={:?}",
            risk_lab.var_mc.as_ref().map(|v| v.var95_horizon_pct),
            risk_lab
                .fama_french
                .as_ref()
                .map(|f| f.portfolio.market_beta),
            risk_lab
                .kelly
                .as_ref()
                .map(|k| k.metrics.recommended_half_kelly_leverage),
            risk_lab.window_sweep.as_ref().map(|w| w.summary_rows.len()),
        );
        let micro = provider
            .fetch_microstructure("NVDA")
            .expect("microstructure clean no-op");
        assert_eq!(micro.symbol, "NVDA");

        if let Some(q) = provider.latest_quota_info() {
            println!(
                "Live smoke quota: remaining={:?}/{:?}, history_limit_days={:?}",
                q.remaining, q.limit, q.history_limit_days
            );
        }
        if let Some(ref tgts) = port_intel.targets {
            println!(
                "Live smoke targets: returned={}, truncated={}, full_universe={:?}, tier={:?}",
                tgts.targets.len(),
                tgts.truncated,
                tgts.full_universe_count,
                tgts.tier
            );
        }
    }
}
