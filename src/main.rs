#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analytics;
mod client;
mod companion;
mod config;
mod csv_import;
mod dialogs;
mod learning_harness;
mod lessons;
mod models;
mod paper_account;
mod provider;
mod quant_lab;
mod replay;
mod settings_tab;
mod trade_logger;
mod updater;

use analytics::TrendRegime;
use client::{ApiCommand, ApiEvent, ApiWorker};
use companion::{CompanionAgent, DEFAULT_BRAIN_PATH, KnowledgeDomain, knowledge_cards};
use config::{ApiProfile, AppConfig, ByoHistoryProvider};
use csv_import::CsvImportResult;
use dialogs::{
    CsvImportDialogAction, CsvImportDialogState, LoginDialogAction, LoginDialogState,
    OrderConfirmAction, PendingApiOrder, show_csv_import_dialog, show_help_dialog,
    show_login_dialog, show_order_confirm_dialog,
};
use eframe::egui;
use egui_plot::{
    BoxElem, BoxPlot, BoxSpread, GridInput, GridMark, HLine, Legend, Line, MarkerShape, Plot,
    PlotPoint, PlotPoints, Points, Polygon, Text,
};
use lessons::LessonsState;
use models::{
    ApiQuotaInfo, HealthStatus, MarketOverview, MicrostructureSnapshot, ModelPrediction,
    PaperOrderRequest, PortfolioIntel, PriceBar, RiskLabSnapshot, ScreenerItem, SignalDirection,
    SymbolIntel, TradeSamplePayload,
};
use paper_account::{DEFAULT_PAPER_ACCOUNT_PATH, PaperAccount};
use provider::{MarketDataProvider, OfflineMockProvider, RestApiProvider};
use quant_lab::{QuantLabAction, QuantLabUiState, draw_portfolio_tab, draw_quant_lab_tab};
use replay::ReplayStream;
use settings_tab::{SettingsTabAction, SettingsTabState, draw_settings_tab};
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use trade_logger::{
    DEFAULT_TRADE_LOG_CSV, DEFAULT_TRADE_LOG_JSONL, TradeTrainingLogger, TrainingTradeRecord,
};
use updater::UpdaterState;

fn load_app_icon() -> egui::IconData {
    egui::IconData {
        rgba: include_bytes!("../assets/icon_64.rgba").to_vec(),
        width: 64,
        height: 64,
    }
}

fn main() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("QuantInvests Visualizer")
            .with_inner_size([1360.0, 840.0])
            .with_min_inner_size([960.0, 640.0])
            .with_icon(std::sync::Arc::new(load_app_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "QuantInvests Visualizer",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(QuantApp::new(cc.egui_ctx.clone())))
        }),
    )
}

fn trend_color(regime: TrendRegime) -> egui::Color32 {
    match regime {
        TrendRegime::Bullish => egui::Color32::from_rgb(70, 210, 120),
        TrendRegime::Congested => egui::Color32::from_rgb(245, 200, 65),
        TrendRegime::Bearish => egui::Color32::from_rgb(240, 90, 90),
    }
}

fn default_start_price(symbol: &str) -> f64 {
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

/// Computes rolling support (min) and resistance (max) over the last `window` ticks.
fn support_resistance(prices: &[f64], window: usize) -> Option<(f64, f64)> {
    let start = prices.len().saturating_sub(window);
    let slice = &prices[start..];
    let first = *slice.first()?;
    let mut min_p = first;
    let mut max_p = first;
    for &p in &slice[1..] {
        if p < min_p {
            min_p = p;
        }
        if p > max_p {
            max_p = p;
        }
    }
    Some((min_p, max_p))
}

struct Rng64 {
    state: u64,
}

impl Rng64 {
    fn from_clock() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self { state: nanos | 1 }
    }

    /// Uniform float in [-1.0, 1.0]
    fn next_signed(&mut self) -> f64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        let unit = (x as f64) / (u64::MAX as f64);
        unit * 2.0 - 1.0
    }
}

#[derive(Clone, Copy, PartialEq)]
enum AppMode {
    Simulator,
    Screener,
    Portfolio,
    QuantLab,
    Lessons,
    Settings,
}

#[derive(Clone, Copy, PartialEq)]
enum DataSource {
    SyntheticTick,
    HistoricalReplay,
}

#[derive(Clone, Copy, PartialEq)]
enum ChartStyle {
    Candlestick,
    Line,
    Both,
}

const MAX_SYNTHETIC_BARS: usize = 500;
const WEB_APP_BASE_URL: &str = "https://app.quantinvests.com";
const BRAND_TEAL: egui::Color32 = egui::Color32::from_rgb(0, 242, 195);
const BRAND_MUTED: egui::Color32 = egui::Color32::from_rgb(148, 163, 184);

struct QuantApp {
    egui_ctx: egui::Context,
    logo_texture: egui::TextureHandle,
    config: AppConfig,
    mode: AppMode,
    data_source: DataSource,
    chart_style: ChartStyle,
    lessons: LessonsState,
    active_symbol: String,
    symbol_jump_input: String,
    prices: Vec<f64>,
    synthetic_bars: Vec<PriceBar>,
    tick_offset: usize,
    equity_history: Vec<f64>,
    paper: PaperAccount,
    order_qty: u32,
    cash_adjust_amount: f64,
    starting_cash_input: f64,
    playing: bool,
    ticks_per_sec: f32,
    volatility: f64,
    show_levels: bool,
    show_sma: bool,
    show_atr_stop: bool,
    show_trend_fill: bool,
    show_ci_subplot: bool,
    show_mult_subplot: bool,
    confirm_executions: bool,
    sync_orders_to_api: bool,
    auto_log_trades: bool,
    trade_logger: TradeTrainingLogger,
    companion: CompanionAgent,
    companion_auto_learn: bool,
    show_companion_equity: bool,
    companion_kb_domain: Option<KnowledgeDomain>,
    companion_kb_index: usize,
    rng: Rng64,
    last_step: Instant,
    tick_accum: f64,

    // Opt-in anonymized trade telemetry (strictly off by default)
    share_opt_in_telemetry: bool,
    show_telemetry_json_preview: bool,
    last_telemetry_sent: Option<Instant>,
    last_telemetry_sample: Option<TradeSamplePayload>,

    // Modals, Settings & confirmation guards
    login_dialog: LoginDialogState,
    settings_tab: SettingsTabState,
    csv_dialog: CsvImportDialogState,
    help_dialog_open: bool,
    pending_api_order: Option<PendingApiOrder>,

    // Worker & async data state
    worker: ApiWorker,
    is_online: bool,
    quota_info: Option<ApiQuotaInfo>,
    health: Option<HealthStatus>,
    status_note: Option<String>,
    last_error: Option<String>,
    screener_items: Vec<ScreenerItem>,
    screener_filter: String,
    screener_loading: bool,
    replay: ReplayStream,
    replay_loading: bool,
    prediction: Option<ModelPrediction>,
    prediction_loading: bool,
    symbol_intel: Option<SymbolIntel>,
    symbol_intel_loading: bool,
    market_overview: Option<MarketOverview>,
    market_loading: bool,
    portfolio_intel: Option<PortfolioIntel>,
    portfolio_loading: bool,
    risk_lab: Option<RiskLabSnapshot>,
    risk_loading: bool,
    microstructure: Option<MicrostructureSnapshot>,
    micro_loading: bool,
    quant_lab_ui: QuantLabUiState,
    updater: UpdaterState,
}

impl QuantApp {
    fn spawn_worker_for_config(config: &AppConfig, ctx: egui::Context) -> ApiWorker {
        let provider: Box<dyn MarketDataProvider> = if config.is_online_configured() {
            Box::new(RestApiProvider::new(config.clone()))
        } else if config.has_byo_history() {
            Box::new(OfflineMockProvider::with_byo_history(
                config.byo_history_provider,
                config.byo_history_key.clone().unwrap_or_default(),
            ))
        } else {
            Box::new(OfflineMockProvider::new())
        };
        ApiWorker::spawn(provider, Some(ctx))
    }

    fn new(ctx: egui::Context) -> Self {
        let config = AppConfig::from_env();
        let is_online = config.is_online_configured();
        let worker = Self::spawn_worker_for_config(&config, ctx.clone());
        let _ = worker.send(ApiCommand::FetchHealth);
        let _ = worker.send(ApiCommand::FetchScreener);
        let _ = worker.send(ApiCommand::FetchSymbolIntel {
            symbol: "NVDA".to_string(),
        });
        if is_online {
            let _ = worker.send(ApiCommand::FetchPortfolio);
        }

        let companion =
            CompanionAgent::load_from_file(Path::new(DEFAULT_BRAIN_PATH)).unwrap_or_default();
        let paper =
            PaperAccount::load_from_file(Path::new(DEFAULT_PAPER_ACCOUNT_PATH)).unwrap_or_default();
        let trade_logger = TradeTrainingLogger::load_jsonl(Path::new(DEFAULT_TRADE_LOG_JSONL));
        let initial_status_note = if trade_logger.skipped_invalid_lines > 0 {
            Some(format!(
                "Trade log warning: skipped {} malformed line(s) (first at line {})",
                trade_logger.skipped_invalid_lines,
                trade_logger.first_invalid_line.unwrap_or(1)
            ))
        } else if trade_logger.truncated_by_limit {
            Some("Trade log warning: file exceeded safe load limit and was truncated".to_string())
        } else {
            None
        };
        let starting_cash_input = paper.starting_cash.max(1_000.0);
        let mut login_dialog = LoginDialogState::default();
        login_dialog.sync_from_config(&config);
        let mut settings_tab = SettingsTabState::default();
        settings_tab.sync_from_config(&config);

        let logo_texture = ctx.load_texture(
            "quantinvests_brand_logo",
            egui::ColorImage::from_rgba_unmultiplied(
                [64, 64],
                include_bytes!("../assets/icon_64.rgba"),
            ),
            egui::TextureOptions::LINEAR,
        );

        let mut app = Self {
            egui_ctx: ctx,
            logo_texture,
            config,
            mode: AppMode::Simulator,
            data_source: DataSource::SyntheticTick,
            chart_style: ChartStyle::Candlestick,
            lessons: LessonsState::default(),
            active_symbol: "NVDA".to_string(),
            symbol_jump_input: String::new(),
            prices: Vec::new(),
            synthetic_bars: Vec::new(),
            tick_offset: 0,
            equity_history: Vec::new(),
            paper,
            order_qty: 10,
            cash_adjust_amount: 5_000.0,
            starting_cash_input,
            playing: true,
            ticks_per_sec: 4.0,
            volatility: 0.012,
            show_levels: true,
            show_sma: true,
            show_atr_stop: false,
            show_trend_fill: true,
            show_ci_subplot: true,
            show_mult_subplot: true,
            confirm_executions: true,
            sync_orders_to_api: false,
            auto_log_trades: true,
            trade_logger,
            companion,
            companion_auto_learn: true,
            show_companion_equity: true,
            companion_kb_domain: None,
            companion_kb_index: 0,
            rng: Rng64::from_clock(),
            last_step: Instant::now(),
            tick_accum: 0.0,
            share_opt_in_telemetry: false,
            show_telemetry_json_preview: false,
            last_telemetry_sent: None,
            last_telemetry_sample: None,
            login_dialog,
            settings_tab,
            csv_dialog: CsvImportDialogState::default(),
            help_dialog_open: false,
            pending_api_order: None,
            worker,
            is_online,
            quota_info: None,
            health: None,
            status_note: initial_status_note,
            last_error: None,
            screener_items: Vec::new(),
            screener_filter: String::new(),
            screener_loading: true,
            replay: ReplayStream::default(),
            replay_loading: false,
            prediction: None,
            prediction_loading: false,
            symbol_intel: None,
            symbol_intel_loading: true,
            market_overview: None,
            market_loading: false,
            portfolio_intel: None,
            portfolio_loading: false,
            risk_lab: None,
            risk_loading: false,
            microstructure: None,
            micro_loading: false,
            quant_lab_ui: QuantLabUiState::default(),
            updater: UpdaterState::default(),
        };
        app.seed_history(40);
        if app.config.is_online_configured() && app.config.profile == ApiProfile::Official {
            if app.config.api_key.is_none() && app.config.api_token.is_none() {
                app.status_note = Some(
                    "Official API active without an API key — paste your qi_... key in Settings (or API Key / Login) to unlock Portfolio & Targets."
                        .to_string(),
                );
            }
            app.updater
                .check_for_updates(app.config.api_base_url.as_deref(), app.egui_ctx.clone());
        }
        app
    }

    fn reconnect_worker(&mut self, note: String) {
        self.is_online = self.config.is_online_configured();
        self.worker = Self::spawn_worker_for_config(&self.config, self.egui_ctx.clone());
        self.quota_info = None;
        self.health = None;
        self.last_error = None;
        self.prediction = None;
        self.symbol_intel = None;
        self.market_overview = None;
        self.portfolio_intel = None;
        self.risk_lab = None;
        self.microstructure = None;
        self.screener_loading = true;
        self.symbol_intel_loading = true;
        self.status_note = Some(note);

        let _ = self.worker.send(ApiCommand::FetchHealth);
        let _ = self.worker.send(ApiCommand::FetchScreener);
        let _ = self.worker.send(ApiCommand::FetchSymbolIntel {
            symbol: self.active_symbol.clone(),
        });
        if self.is_online && self.data_source == DataSource::SyntheticTick {
            // Connecting Official API should immediately display real market bars
            // rather than leaving the Simulator chart stuck on synthetic ticks.
            self.data_source = DataSource::HistoricalReplay;
        }
        if self.mode == AppMode::Portfolio {
            self.request_portfolio_intel();
        }
        if self.mode == AppMode::QuantLab {
            self.request_market_overview();
            self.request_risk_lab();
            self.request_microstructure(self.active_symbol.clone());
        }
        if self.data_source == DataSource::HistoricalReplay {
            self.replay = ReplayStream::default();
            self.request_replay_history();
        }
    }

    fn switch_api_profile(&mut self, target: ApiProfile) {
        if self.config.profile == target {
            return;
        }
        self.config = self.config.switched_to(target);
        self.login_dialog.sync_from_config(&self.config);
        self.settings_tab.sync_from_config(&self.config);
        let target_desc = match target {
            ApiProfile::OfflineMock => "Offline Mock".to_string(),
            ApiProfile::Official => format!(
                "Official API ({})",
                self.config.api_base_url.as_deref().unwrap_or("")
            ),
        };
        self.reconnect_worker(format!("Switched backend -> {target_desc}"));
    }

    fn request_symbol_intel(&mut self) {
        self.symbol_intel_loading = true;
        if let Err(err) = self.worker.send(ApiCommand::FetchSymbolIntel {
            symbol: self.active_symbol.clone(),
        }) {
            self.symbol_intel_loading = false;
            self.last_error = Some(err);
        }
    }

    fn request_market_overview(&mut self) {
        self.market_loading = true;
        self.last_error = None;
        if let Err(err) = self.worker.send(ApiCommand::FetchMarketOverview) {
            self.market_loading = false;
            self.last_error = Some(err);
        }
    }

    fn request_portfolio_intel(&mut self) {
        self.portfolio_loading = true;
        self.last_error = None;
        if let Err(err) = self.worker.send(ApiCommand::FetchPortfolioIntel) {
            self.portfolio_loading = false;
            self.last_error = Some(err);
        }
    }

    fn request_risk_lab(&mut self) {
        self.risk_loading = true;
        self.last_error = None;
        if let Err(err) = self.worker.send(ApiCommand::FetchRiskLab) {
            self.risk_loading = false;
            self.last_error = Some(err);
        }
    }

    fn request_microstructure(&mut self, symbol: String) {
        self.micro_loading = true;
        self.last_error = None;
        if let Err(err) = self.worker.send(ApiCommand::FetchMicrostructure { symbol }) {
            self.micro_loading = false;
            self.last_error = Some(err);
        }
    }

    fn handle_worker_events(&mut self) {
        for event in self.worker.drain_events() {
            match event {
                ApiEvent::HealthLoaded(res) => match res {
                    Ok(h) => self.health = Some(h),
                    Err(err) => {
                        self.health = None;
                        if self.is_online {
                            self.last_error = Some(err);
                        }
                    }
                },
                ApiEvent::ScreenerLoaded(res) => {
                    self.screener_loading = false;
                    match res {
                        Ok(items) => {
                            self.screener_items = items;
                            self.last_error = None;
                        }
                        Err(err) => self.last_error = Some(err),
                    }
                }
                ApiEvent::HistoryLoaded { symbol, result } => {
                    self.replay_loading = false;
                    if symbol != self.active_symbol {
                        continue;
                    }
                    match result {
                        Ok(bars) => {
                            self.last_error = None;
                            self.replay = ReplayStream::from_bars(bars);
                            self.load_initial_replay_bar();
                        }
                        Err(err) => self.last_error = Some(err),
                    }
                }
                ApiEvent::PredictionLoaded { symbol, result } => {
                    self.prediction_loading = false;
                    if symbol != self.active_symbol {
                        continue;
                    }
                    match result {
                        Ok(pred) => {
                            self.last_error = None;
                            self.prediction = Some(pred);
                        }
                        Err(err) => self.last_error = Some(err),
                    }
                }
                ApiEvent::PortfolioLoaded(res) => match res {
                    Ok(snapshot) => {
                        self.last_error = None;
                        if snapshot.total_equity > 0.0 || snapshot.cash != 0.0 {
                            self.status_note = Some(format!(
                                "API Cash: ${:.2} | Equity: ${:.2}",
                                snapshot.cash, snapshot.total_equity
                            ));
                        }
                    }
                    Err(err) => self.last_error = Some(err),
                },
                ApiEvent::OrderSubmitted(res) => match res {
                    Ok(snapshot) => {
                        self.last_error = None;
                        self.status_note =
                            Some(format!("Synced order (API Cash: ${:.2})", snapshot.cash));
                    }
                    Err(err) => self.last_error = Some(err),
                },
                ApiEvent::MarketOverviewLoaded(res) => {
                    self.market_loading = false;
                    match res {
                        Ok(ov) => {
                            self.last_error = None;
                            self.market_overview = Some(ov);
                        }
                        Err(err) => self.last_error = Some(err),
                    }
                }
                ApiEvent::SymbolIntelLoaded { symbol, result } => {
                    self.symbol_intel_loading = false;
                    if symbol != self.active_symbol {
                        continue;
                    }
                    if let Ok(intel) = result {
                        self.symbol_intel = Some(intel);
                    }
                }
                ApiEvent::PortfolioIntelLoaded(res) => {
                    self.portfolio_loading = false;
                    match res {
                        Ok(intel) => {
                            self.last_error = None;
                            if let Some(ref p) = intel.portfolio
                                && (p.total_equity > 0.0 || p.cash != 0.0)
                            {
                                self.status_note = Some(format!(
                                    "Portfolio Equity: ${:.2} | Cash: ${:.2}",
                                    p.total_equity, p.cash
                                ));
                            }
                            self.portfolio_intel = Some(*intel);
                        }
                        Err(err) => self.last_error = Some(err),
                    }
                }
                ApiEvent::RiskLabLoaded(res) => {
                    self.risk_loading = false;
                    match res {
                        Ok(rl) => {
                            self.last_error = None;
                            self.risk_lab = Some(rl);
                        }
                        Err(err) => self.last_error = Some(err),
                    }
                }
                ApiEvent::MicrostructureLoaded(result) => {
                    self.micro_loading = false;
                    match result {
                        Ok(ms) => {
                            self.last_error = None;
                            self.microstructure = Some(ms);
                        }
                        Err(err) => self.last_error = Some(err),
                    }
                }
                ApiEvent::QuotaUpdated(info) => {
                    self.quota_info = info;
                }
                ApiEvent::TradeSampleSent(res) => {
                    // Opt-in telemetry fails silently without bothering the user if offline/throttled
                    let _ = res;
                }
            }
        }
    }

    fn switch_symbol(&mut self, symbol: String, source: DataSource) {
        let sym_upper = symbol.trim().to_uppercase();
        if sym_upper.is_empty() {
            return;
        }
        let prev_price = self.current_price();
        if prev_price > 0.0 {
            self.paper
                .update_mark_price(&self.active_symbol, prev_price);
        }
        self.active_symbol = sym_upper.clone();
        self.quant_lab_ui.micro_symbol_input = sym_upper;
        self.data_source = source;
        self.prediction = None;
        self.prediction_loading = false;
        self.symbol_intel = None;
        self.request_symbol_intel();
        self.reset_chart_stream();
    }

    fn apply_local_csv(&mut self, imported: CsvImportResult) {
        let prev_price = self.current_price();
        if prev_price > 0.0 {
            self.paper
                .update_mark_price(&self.active_symbol, prev_price);
        }
        let target_sym = imported
            .audit
            .inferred_symbol
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.active_symbol.clone());

        self.playing = false;
        self.active_symbol = target_sym.clone();
        self.quant_lab_ui.micro_symbol_input = target_sym.clone();
        self.data_source = DataSource::HistoricalReplay;
        self.tick_accum = 0.0;
        self.tick_offset = 0;
        self.prediction = None;
        self.prediction_loading = false;
        self.last_error = None;
        self.replay = ReplayStream::from_bars(imported.bars);
        self.load_initial_replay_bar();

        let a = &imported.audit;
        self.status_note = Some(format!(
            "Loaded {} CSV bars for {} (0 API calls; skipped: {}, warnings: {})",
            a.valid_bars,
            target_sym,
            a.skipped_rows,
            a.warnings.len(),
        ));
    }

    /// Resets only the active chart/replay stream while preserving multi-symbol PaperAccount holdings.
    fn reset_chart_stream(&mut self) {
        self.tick_accum = 0.0;
        self.tick_offset = 0;

        match self.data_source {
            DataSource::SyntheticTick => self.seed_history(40),
            DataSource::HistoricalReplay => {
                self.prices.clear();
                self.equity_history.clear();
                let (_, total) = self.replay.progress();
                if total == 0 {
                    self.request_replay_history();
                } else {
                    self.replay.reset();
                    self.load_initial_replay_bar();
                }
            }
        }
    }

    fn request_replay_history(&mut self) {
        self.replay_loading = true;
        self.last_error = None;
        if let Err(err) = self.worker.send(ApiCommand::FetchHistory {
            symbol: self.active_symbol.clone(),
        }) {
            self.replay_loading = false;
            self.last_error = Some(err);
        }
    }

    fn load_initial_replay_bar(&mut self) {
        self.prices.clear();
        self.equity_history.clear();
        let (_, total) = self.replay.progress();
        if total == 0 {
            return;
        }
        // For short windows (e.g. Free Trial 14-day = ~10 sessions), display all loaded bars
        // immediately so the chart, SMA, CI, and Multiplier curves are readable right away.
        // For longer histories, preload an initial warm-up window and leave the rest for Play/Step.
        let initial_bars = if total <= 25 {
            total
        } else {
            (total / 2).clamp(15, 35)
        };
        let mut last_price = None;
        for idx in 0..initial_bars {
            if let Some(bar) = self.replay.step() {
                let price = bar.close;
                self.prices.push(price);
                self.paper.update_mark_price(&self.active_symbol, price);
                self.equity_history
                    .push(self.paper.total_equity(&self.active_symbol, price));
                if idx == 0 {
                    self.companion.reset_shadow_session(price);
                }
                last_price = Some(price);
            }
        }
        if let Some(p) = last_price
            && self.is_online
        {
            self.status_note = Some(format!(
                "Loaded {} ({} real EOD bars, latest ${p:.2})",
                self.active_symbol, total
            ));
        }
    }

    fn seed_history(&mut self, bars: usize) {
        let start = default_start_price(&self.active_symbol);
        self.tick_offset = 0;
        self.prices = vec![start];
        self.synthetic_bars = vec![PriceBar {
            date: "T0".to_string(),
            open: start,
            high: start * 1.003,
            low: start * 0.997,
            close: start,
            volume: 0,
            support: None,
            resistance: None,
            trend: None,
            ci: None,
            multiplier: None,
            ..Default::default()
        }];
        self.paper.update_mark_price(&self.active_symbol, start);
        self.equity_history = vec![self.paper.total_equity(&self.active_symbol, start)];
        self.companion.reset_shadow_session(start);
        for _ in 1..bars {
            self.step_synthetic_tick();
        }
    }

    fn current_price(&self) -> f64 {
        *self.prices.last().unwrap_or(&0.0)
    }

    fn advance_one_step(&mut self) {
        match self.data_source {
            DataSource::SyntheticTick => self.step_synthetic_tick(),
            DataSource::HistoricalReplay => {
                let prev = self.current_price();
                if let Some(bar) = self.replay.step() {
                    let next_price = bar.close;
                    self.prices.push(next_price);
                    self.paper
                        .update_mark_price(&self.active_symbol, next_price);
                    self.equity_history
                        .push(self.paper.total_equity(&self.active_symbol, next_price));
                    self.update_companion_after_step(prev, next_price);
                } else {
                    self.playing = false;
                }
            }
        }
    }

    fn step_synthetic_tick(&mut self) {
        let prev = self.current_price();
        let anchor = default_start_price(&self.active_symbol);
        let pull = ((anchor - prev) / anchor) * 0.015;
        let shock = self.rng.next_signed() * self.volatility;
        let next_price = (prev * (1.0 + pull + shock)).max(1.0);
        let wick_up =
            prev.max(next_price) * (self.rng.next_signed().abs() * self.volatility * 0.55);
        let wick_dn =
            prev.min(next_price) * (self.rng.next_signed().abs() * self.volatility * 0.55);
        let high = prev.max(next_price) + wick_up;
        let low = (prev.min(next_price) - wick_dn).max(0.5);
        let idx = self.tick_offset + self.synthetic_bars.len();
        self.synthetic_bars.push(PriceBar {
            date: format!("T{idx}"),
            open: prev,
            high,
            low,
            close: next_price,
            volume: 0,
            support: None,
            resistance: None,
            trend: None,
            ci: None,
            multiplier: None,
            ..Default::default()
        });
        self.prices.push(next_price);
        self.paper
            .update_mark_price(&self.active_symbol, next_price);
        self.equity_history
            .push(self.paper.total_equity(&self.active_symbol, next_price));

        if self.prices.len() > MAX_SYNTHETIC_BARS {
            self.prices.remove(0);
            self.synthetic_bars.remove(0);
            self.equity_history.remove(0);
            self.tick_offset += 1;
        }
        self.update_companion_after_step(prev, next_price);
    }

    fn update_companion_after_step(&mut self, prev_price: f64, curr_price: f64) {
        if self.companion_auto_learn {
            let (trend, ci, mult) = {
                let bars = self.bars_for_analytics();
                let trend = analytics::classify_bar_trends(bars, 10)
                    .last()
                    .copied()
                    .unwrap_or(TrendRegime::Congested);
                let ci_vals = analytics::resolve_ci_series(bars, 10);
                let mult_vals = analytics::resolve_multiplier_series(bars, &ci_vals);
                (
                    trend,
                    ci_vals.last().copied().unwrap_or(0.0),
                    mult_vals.last().copied().unwrap_or(0.0),
                )
            };
            self.companion
                .step_learn(prev_price, curr_price, trend, ci, mult);
        } else {
            let eq = self.companion.shadow.total_equity(curr_price);
            self.companion.equity_history.push(eq);
        }
        self.companion
            .trim_equity_history(self.equity_history.len());
    }

    fn place_trade(&mut self, side: SignalDirection, qty: u32) {
        let price = self.current_price();
        if price <= 0.0 || qty == 0 || side == SignalDirection::Hold {
            return;
        }
        let preview = match self
            .paper
            .preview_order(&self.active_symbol, side, qty, price)
        {
            Ok(p) => p,
            Err(err) => {
                self.last_error = Some(err);
                return;
            }
        };
        self.last_error = None;
        let sync_to_api = self.sync_orders_to_api && self.is_online;
        if self.confirm_executions || sync_to_api {
            self.pending_api_order = Some(PendingApiOrder {
                symbol: preview.symbol.clone(),
                side,
                quantity: preview.qty,
                price: preview.price,
                sync_to_api,
                preview,
            });
        } else {
            self.execute_trade(&preview.symbol, side, preview.qty, preview.price, false);
        }
    }

    fn execute_trade(
        &mut self,
        symbol: &str,
        side: SignalDirection,
        qty: u32,
        price: f64,
        sync_to_api: bool,
    ) {
        let tick = self.tick_offset + self.prices.len().saturating_sub(1);
        let outcome = match side {
            SignalDirection::Buy => self.paper.buy(symbol, qty, price, tick),
            SignalDirection::Sell => self.paper.sell(symbol, qty, price, tick),
            SignalDirection::Hold => return,
        };
        let outcome = match outcome {
            Ok(o) => o,
            Err(err) => {
                self.last_error = Some(err);
                return;
            }
        };
        self.last_error = None;
        if let Some(last_eq) = self.equity_history.last_mut() {
            *last_eq = outcome.equity_after;
        }
        let cash_delta = outcome.cash_after - outcome.cash_before;
        let pnl_part = if outcome.realized_pnl.abs() > 1e-6 {
            format!(" | Realized ${:+.2}", outcome.realized_pnl)
        } else {
            String::new()
        };
        self.status_note = Some(format!(
            "Confirmed #{} {} {} {} @ ${:.2} | Cash ${:+.2} → ${:.2}{} | {}",
            outcome.seq_id,
            outcome.action,
            outcome.qty,
            outcome.symbol,
            outcome.price,
            cash_delta,
            outcome.cash_after,
            pnl_part,
            outcome.audit.summary,
        ));

        let (bar_date, trend, ci, mult, sig_mult, sma_20, atr_14, sup_30, res_30, rsi) = {
            let bars = self.bars_for_analytics();
            let last_bar = bars.last();
            let bar_date = last_bar
                .map(|b| b.date.clone())
                .unwrap_or_else(|| format!("T{tick}"));
            let trend = analytics::classify_bar_trends(bars, 10)
                .last()
                .copied()
                .unwrap_or(TrendRegime::Congested);
            let ci_vals = analytics::resolve_ci_series(bars, 10);
            let mult_vals = analytics::resolve_multiplier_series(bars, &ci_vals);
            let sig_vals = analytics::resolve_sig_mult_series(bars, &mult_vals);
            let ci = ci_vals.last().copied().unwrap_or(0.0);
            let mult = mult_vals.last().copied().unwrap_or(0.0);
            let sig_mult = sig_vals.last().copied().unwrap_or(0.0);
            let sma_20 = analytics::simple_moving_average(&self.prices, 20)
                .last()
                .copied()
                .flatten();
            let atr_14 = analytics::average_true_range(bars, 14);
            let (sup_30, res_30) = match support_resistance(&self.prices, 30) {
                Some((s, r)) => (Some(s), Some(r)),
                None => (None, None),
            };
            let rsi = last_bar.and_then(|b| b.rsi).or_else(|| {
                self.symbol_intel
                    .as_ref()
                    .and_then(|i| i.signals.as_ref())
                    .map(|s| s.components.rsi)
            });
            (
                bar_date, trend, ci, mult, sig_mult, sma_20, atr_14, sup_30, res_30, rsi,
            )
        };

        // Snapshot companion's policy BEFORE applying this demonstration nudge
        let comp_pred =
            self.companion
                .predict(symbol, trend, ci, mult, outcome.shares_before > 0, price);
        let companion_action = match comp_pred.action {
            SignalDirection::Buy => "BUY",
            SignalDirection::Sell => "SELL",
            SignalDirection::Hold => "HOLD",
        }
        .to_string();

        self.companion
            .learn_from_user_trade(trend, ci, mult, outcome.shares_before > 0, side);

        let companion_action_copy = companion_action.clone();
        if self.auto_log_trades {
            let api_model_action = self.prediction.as_ref().map(|p| {
                match p.action {
                    SignalDirection::Buy => "BUY",
                    SignalDirection::Sell => "SELL",
                    SignalDirection::Hold => "HOLD",
                }
                .to_string()
            });
            let api_model_confidence = self
                .prediction
                .as_ref()
                .map(|p| analytics::softmax_confidence(&p.scores).unwrap_or(p.confidence));
            let data_source = match self.data_source {
                DataSource::SyntheticTick => "SyntheticTick",
                DataSource::HistoricalReplay => "HistoricalReplay",
            }
            .to_string();
            let api_profile = format!("{:?}", self.config.profile);
            let equity_after = self.paper.total_equity(symbol, price);

            let record = TrainingTradeRecord {
                timestamp_unix_ms: TradeTrainingLogger::now_unix_ms(),
                bar_date,
                tick,
                data_source,
                api_profile,
                synced_to_api: sync_to_api && self.is_online,
                symbol: outcome.symbol.clone(),
                action: outcome.action.clone(),
                qty: outcome.qty,
                price: outcome.price,
                notional: f64::from(outcome.qty) * outcome.price,
                shares_before: outcome.shares_before,
                shares_after: outcome.shares_after,
                avg_cost_before: outcome.avg_cost_before,
                avg_cost_after: outcome.avg_cost_after,
                realized_pnl: outcome.realized_pnl,
                cash_after: self.paper.cash,
                equity_after,
                trend: trend.label().to_string(),
                ci,
                multiplier: mult,
                sig_mult,
                sma_20,
                atr_14,
                support_30: sup_30,
                resistance_30: res_30,
                rsi,
                companion_action,
                companion_confidence: comp_pred.confidence,
                api_model_action,
                api_model_confidence,
            };
            if let Err(err) = self
                .trade_logger
                .record_and_append(Path::new(DEFAULT_TRADE_LOG_JSONL), record)
            {
                self.last_error = Some(err);
            }
        }

        // Strict opt-in anonymized telemetry on trade close (max 1 req / 5s, zero PII/tickers)
        let is_close = outcome.realized_pnl.abs() > 1e-6
            || (outcome.shares_before != 0 && outcome.shares_after == 0);
        if is_close {
            let return_pct = if outcome.avg_cost_before > 0.0 {
                if outcome.shares_before > 0 {
                    ((outcome.price - outcome.avg_cost_before) / outcome.avg_cost_before) * 100.0
                } else if outcome.shares_before < 0 {
                    ((outcome.avg_cost_before - outcome.price) / outcome.avg_cost_before) * 100.0
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let sample = TradeSamplePayload::sanitized(
                trend.label(),
                ci,
                mult,
                sig_mult,
                rsi,
                &outcome.action,
                return_pct,
                Some(&companion_action_copy),
                env!("CARGO_PKG_VERSION"),
            );
            self.last_telemetry_sample = Some(sample.clone());
            if self.share_opt_in_telemetry
                && self
                    .last_telemetry_sent
                    .is_none_or(|last| last.elapsed().as_secs() >= 5)
            {
                self.last_telemetry_sent = Some(Instant::now());
                let _ = self.worker.send(ApiCommand::SendTradeSample(sample));
            }
        }

        if sync_to_api && self.is_online && !self.config.path_paper_order.trim().is_empty() {
            let order = PaperOrderRequest {
                symbol: symbol.to_string(),
                side,
                quantity: qty,
                price,
            };
            if let Err(err) = self.worker.send(ApiCommand::SubmitPaperOrder(order)) {
                self.last_error = Some(err);
            }
        }
    }

    fn bars_for_analytics(&self) -> &[PriceBar] {
        if self.data_source == DataSource::HistoricalReplay {
            self.replay.visible_bars()
        } else {
            &self.synthetic_bars
        }
    }

    fn draw_top_bar(&mut self, ctx: &egui::Context) {
        let mut requested_profile: Option<ApiProfile> = None;

        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Image::new((
                    self.logo_texture.id(),
                    egui::vec2(22.0, 22.0),
                )));
                ui.label(
                    egui::RichText::new("QuantInvests")
                        .strong()
                        .size(16.0)
                        .color(egui::Color32::WHITE),
                );
                ui.label(
                    egui::RichText::new("Visualizer")
                        .strong()
                        .size(16.0)
                        .color(BRAND_TEAL),
                );
                ui.label(
                    egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .small()
                        .color(BRAND_MUTED),
                );
                if let Some(m) = self.updater.manifest.as_ref().filter(|_| self.updater.has_update()) {
                    let lbl = format!("Update v{}", m.latest_version);
                    if ui
                        .small_button(
                            egui::RichText::new(lbl)
                                .strong()
                                .color(egui::Color32::from_rgb(56, 189, 128)),
                        )
                        .on_hover_text("Click to open the Simulator sidebar updater and install the verified release.")
                        .clicked()
                    {
                        self.mode = AppMode::Simulator;
                    }
                }
                ui.separator();

                if ui
                    .selectable_label(self.mode == AppMode::Simulator, "Simulator")
                    .clicked()
                {
                    self.mode = AppMode::Simulator;
                }
                if ui
                    .selectable_label(self.mode == AppMode::Screener, "Screener")
                    .clicked()
                {
                    self.mode = AppMode::Screener;
                    self.playing = false;
                }
                if ui
                    .selectable_label(self.mode == AppMode::Portfolio, "Portfolio")
                    .clicked()
                {
                    self.mode = AppMode::Portfolio;
                    self.playing = false;
                    if self.portfolio_intel.is_none() && !self.portfolio_loading {
                        self.request_portfolio_intel();
                    }
                }
                if ui
                    .selectable_label(self.mode == AppMode::QuantLab, "Quant Lab")
                    .clicked()
                {
                    self.mode = AppMode::QuantLab;
                    self.playing = false;
                    if self.market_overview.is_none() && !self.market_loading {
                        self.request_market_overview();
                    }
                    if self.risk_lab.is_none() && !self.risk_loading {
                        self.request_risk_lab();
                    }
                    if self.microstructure.is_none() && !self.micro_loading {
                        self.request_microstructure(self.active_symbol.clone());
                    }
                }
                if ui
                    .selectable_label(self.mode == AppMode::Lessons, "Market Lessons")
                    .clicked()
                {
                    self.mode = AppMode::Lessons;
                    self.playing = false;
                }
                if ui
                    .selectable_label(self.mode == AppMode::Settings, "Settings")
                    .on_hover_text(
                        "Open in-app Settings: clickable API/BYO links, .env.example fields, route overrides, and optional .env save/copy",
                    )
                    .clicked()
                {
                    self.mode = AppMode::Settings;
                    self.playing = false;
                }

                ui.menu_button(
                    egui::RichText::new("Web App ▾").strong().color(BRAND_TEAL),
                    |ui| {
                        ui.set_min_width(235.0);
                        ui.label(
                            egui::RichText::new("QuantInvests Web Platform")
                                .strong()
                                .color(egui::Color32::WHITE),
                        );
                        ui.label(
                            egui::RichText::new("Where The Quant Invests For You")
                                .small()
                                .color(BRAND_MUTED),
                        );
                        ui.separator();

                        let sym = self.active_symbol.trim().to_ascii_uppercase();
                        let sym_url = if sym.is_empty() {
                            format!("{WEB_APP_BASE_URL}/screener")
                        } else {
                            format!("{WEB_APP_BASE_URL}/analysis/{sym}")
                        };
                        let sym_label = if sym.is_empty() {
                            "Symbol Deep Analysis".to_string()
                        } else {
                            format!("Live Analysis: {sym}")
                        };

                        ui.hyperlink_to("Dashboard & Live Portfolio", format!("{WEB_APP_BASE_URL}/"));
                        ui.hyperlink_to(sym_label, sym_url);
                        ui.hyperlink_to("Signal Screener (44 Symbols)", format!("{WEB_APP_BASE_URL}/screener"));
                        ui.hyperlink_to("NYSE Market Breadth", format!("{WEB_APP_BASE_URL}/breadth"));
                        ui.hyperlink_to("Daily Market Recaps", format!("{WEB_APP_BASE_URL}/recap"));
                        ui.hyperlink_to("AI Companion", format!("{WEB_APP_BASE_URL}/companion"));
                        ui.hyperlink_to("Neural Chat", format!("{WEB_APP_BASE_URL}/chat"));
                        ui.separator();
                        ui.hyperlink_to("Downloads & Free API Key", format!("{WEB_APP_BASE_URL}/downloads"));
                        ui.hyperlink_to("Data API Plans & Pricing", format!("{WEB_APP_BASE_URL}/pricing#data-api"));
                        ui.hyperlink_to("Educational & Risk Disclaimer", format!("{WEB_APP_BASE_URL}/disclaimer"));
                        ui.hyperlink_to("Star / Contribute on GitHub (MIT)", "https://github.com/Buddha23-RGB/quant-visualizer");
                    },
                );

                if self.mode == AppMode::Simulator {
                    ui.separator();
                    for sym in ["NVDA", "AAPL", "SPY"] {
                        if ui
                            .selectable_label(self.active_symbol == sym, sym)
                            .clicked()
                            && self.active_symbol != sym
                        {
                            self.replay = ReplayStream::default();
                            self.switch_symbol(sym.to_string(), self.data_source);
                        }
                    }

                    // Quick Symbol Jump (any ticker -> Historical Replay + Symbol Intel)
                    let jump_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.symbol_jump_input)
                            .desired_width(68.0)
                            .hint_text("Ticker..."),
                    );
                    let enter_pressed =
                        jump_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.small_button("Go").clicked() || enter_pressed {
                        let sym = self.symbol_jump_input.trim().to_uppercase();
                        if !sym.is_empty() {
                            self.symbol_jump_input.clear();
                            self.playing = false;
                            self.replay = ReplayStream::default();
                            self.switch_symbol(sym, DataSource::HistoricalReplay);
                        }
                    }

                    ui.separator();
                    let play_label = if self.playing { "Pause" } else { "Play" };
                    if ui.button(play_label).clicked() {
                        self.playing = !self.playing;
                    }
                    if ui.button("Step +1").clicked() {
                        self.advance_one_step();
                    }
                    if ui
                        .button("Reset Chart")
                        .on_hover_text("Resets the chart/replay stream (preserves Paper Account holdings)")
                        .clicked()
                    {
                        self.reset_chart_stream();
                    }
                    if ui
                        .button("Load CSV")
                        .on_hover_text(
                            "Import a local OHLCV CSV/TSV file (or drag & drop onto window) — 0 API calls",
                        )
                        .clicked()
                    {
                        self.csv_dialog.open = true;
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button("?")
                        .on_hover_text("Quick Help & Indicator Legend")
                        .clicked()
                    {
                        self.help_dialog_open = !self.help_dialog_open;
                    }

                    let login_label =
                        if self.config.has_auth_credentials() || self.config.has_byo_history() {
                            "API Key ✓"
                        } else {
                            "API Key / Login"
                        };
                    if ui
                        .small_button(login_label)
                        .on_hover_text(
                            "Enter your X-API-KEY, custom API URL, or credentials (kept strictly in memory)",
                        )
                        .clicked()
                    {
                        self.login_dialog.sync_from_config(&self.config);
                        self.login_dialog.open = true;
                    }
                    if !self.config.has_auth_credentials() {
                        ui.hyperlink_to("Get API Key", &self.config.signup_url)
                            .on_hover_text(format!(
                                "Sign up at {} to get an Official API key",
                                self.config.signup_url
                            ));
                    }

                    let current_profile = self.config.profile;
                    let mut selected = current_profile;
                    egui::ComboBox::from_id_salt("api_profile_selector")
                        .selected_text(current_profile.label())
                        .width(115.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut selected,
                                ApiProfile::Official,
                                "Official API",
                            );
                            ui.selectable_value(
                                &mut selected,
                                ApiProfile::OfflineMock,
                                "Offline Mock",
                            );
                        })
                        .response
                        .on_hover_text(
                            "Switch between Official API (https://quant-api.quantinvests.com or custom QUANT_API_BASE_URL) and built-in Offline Mock (0 network calls).",
                        );
                    if selected != current_profile {
                        requested_profile = Some(selected);
                    }

                    let (health_text, health_color) = match (&self.health, self.config.profile) {
                        (Some(h), ApiProfile::Official) if h.status.eq_ignore_ascii_case("ok") => (
                            "Official OK".to_string(),
                            egui::Color32::from_rgb(80, 220, 120),
                        ),
                        (_, ApiProfile::OfflineMock) => (
                            "Offline".to_string(),
                            egui::Color32::from_rgb(130, 195, 255),
                        ),
                        (None, ApiProfile::Official) => (
                            "Official".to_string(),
                            egui::Color32::from_rgb(80, 220, 120),
                        ),
                        (Some(h), _) => (
                            h.status.clone(),
                            egui::Color32::from_rgb(240, 160, 80),
                        ),
                    };
                    ui.colored_label(health_color, health_text);

                    if self.is_online
                        && let Some(ref q) = self.quota_info {
                            if let (Some(rem), Some(lim)) = (q.remaining, q.limit) {
                                ui.separator();
                                let q_col = if q.rate_limited || rem == 0 {
                                    egui::Color32::from_rgb(240, 95, 95)
                                } else if rem <= 5 {
                                    egui::Color32::from_rgb(245, 200, 65)
                                } else {
                                    egui::Color32::from_rgb(155, 205, 240)
                                };
                                ui.colored_label(q_col, format!("API: {rem}/{lim} left"))
                                    .on_hover_text("Remaining daily Data API calls (resets at UTC midnight). EOD data is cached locally for 45 min.");
                            }
                            if q.history_limit_days == Some(14) {
                                ui.separator();
                                ui.hyperlink_to("Trial: 14d", &self.config.pricing_url)
                                    .on_hover_text("Free Trial returns the last 14 days of history. Click to view full-history plans.");
                            }
                        }

                    if let Some(ref note) = self.status_note.clone() {
                        ui.separator();
                        if ui.small_button("×").on_hover_text("Dismiss status").clicked() {
                            self.status_note = None;
                        }
                        ui.small(note);
                    }
                });
            });

            if let Some(err) = self.last_error.clone() {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.colored_label(
                        egui::Color32::from_rgb(240, 95, 95),
                        format!("API Error: {err}"),
                    );
                    if ui.small_button("Dismiss").clicked() {
                        self.last_error = None;
                    }
                });
            }
        });

        if let Some(target) = requested_profile {
            self.switch_api_profile(target);
        }
    }

    fn draw_screener(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Market Screener");
                ui.separator();
                ui.add(
                    egui::TextEdit::singleline(&mut self.screener_filter)
                        .hint_text("Filter by symbol, name, or sector..."),
                );
                if ui
                    .add_enabled(!self.screener_loading, egui::Button::new("Refresh"))
                    .clicked()
                {
                    self.screener_loading = true;
                    self.last_error = None;
                    let _ = self.worker.send(ApiCommand::ClearCache);
                    if let Err(err) = self.worker.send(ApiCommand::FetchScreener) {
                        self.screener_loading = false;
                        self.last_error = Some(err);
                    }
                }
                if self.screener_loading {
                    ui.small("Loading...");
                }
                ui.small(format!("({} symbols)", self.screener_items.len()));
            });
            ui.small("Click any symbol to load it into Simulator (Historical Replay).");
            ui.separator();

            let query = self.screener_filter.trim().to_lowercase();
            let filtered: Vec<ScreenerItem> = self
                .screener_items
                .iter()
                .filter(|item| {
                    query.is_empty()
                        || item.symbol.to_lowercase().contains(&query)
                        || item.name.to_lowercase().contains(&query)
                        || item.sector.to_lowercase().contains(&query)
                })
                .cloned()
                .collect();

            if filtered.is_empty() {
                ui.label(if self.screener_loading {
                    "Fetching screener data..."
                } else {
                    "No matching symbols found."
                });
                return;
            }

            let mut selected_symbol: Option<String> = None;
            egui::ScrollArea::both().show(ui, |ui| {
                egui::Grid::new("screener_grid")
                    .striped(true)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        for header in [
                            "Symbol",
                            "Price",
                            "Signal",
                            "Quality/Score",
                            "Mult",
                            "RSI",
                            "Trend",
                            "Change %",
                            "Support",
                            "Resistance",
                            "Name / Sector",
                        ] {
                            ui.strong(header);
                        }
                        ui.end_row();

                        for item in &filtered {
                            if ui
                                .selectable_label(self.active_symbol == item.symbol, &item.symbol)
                                .clicked()
                            {
                                selected_symbol = Some(item.symbol.clone());
                            }
                            ui.label(format!("${:.2}", item.price));

                            let (sig_text, sig_color) = match item.signal {
                                SignalDirection::Buy => {
                                    ("BUY", egui::Color32::from_rgb(80, 220, 120))
                                }
                                SignalDirection::Sell => {
                                    ("SELL", egui::Color32::from_rgb(240, 90, 90))
                                }
                                SignalDirection::Hold => {
                                    ("HOLD", egui::Color32::from_rgb(240, 200, 80))
                                }
                            };
                            ui.colored_label(sig_color, sig_text);

                            ui.label(
                                item.score
                                    .map(|s| format!("{s:.1}"))
                                    .unwrap_or_else(|| "-".to_string()),
                            );
                            if let Some(m) = item.multiplier {
                                let m_col = if m > 0.0 {
                                    egui::Color32::from_rgb(80, 220, 120)
                                } else if m < 0.0 {
                                    egui::Color32::from_rgb(240, 90, 90)
                                } else {
                                    egui::Color32::from_rgb(240, 200, 80)
                                };
                                ui.colored_label(m_col, format!("{m:+.1}x"));
                            } else {
                                ui.label("-");
                            }
                            ui.label(
                                item.rsi
                                    .map(|r| format!("{r:.1}"))
                                    .unwrap_or_else(|| "-".to_string()),
                            );

                            if let Some(ref raw_trend) = item.trend {
                                let color = TrendRegime::from_label(raw_trend)
                                    .map(trend_color)
                                    .unwrap_or(egui::Color32::GRAY);
                                ui.colored_label(color, raw_trend);
                            } else {
                                ui.label("-");
                            }

                            let chg_color = if item.change_pct >= 0.0 {
                                egui::Color32::from_rgb(80, 220, 120)
                            } else {
                                egui::Color32::from_rgb(240, 90, 90)
                            };
                            if item.change_pct.abs() > 1e-6 {
                                ui.colored_label(chg_color, format!("{:+.2}%", item.change_pct));
                            } else {
                                ui.label("-");
                            }

                            ui.label(
                                item.support
                                    .map(|s| format!("${s:.2}"))
                                    .unwrap_or_else(|| "-".to_string()),
                            );
                            ui.label(
                                item.resistance
                                    .map(|r| format!("${r:.2}"))
                                    .unwrap_or_else(|| "-".to_string()),
                            );

                            let desc = match (item.name.is_empty(), item.sector.is_empty()) {
                                (false, false) => format!("{} ({})", item.name, item.sector),
                                (false, true) => item.name.clone(),
                                (true, false) => item.sector.clone(),
                                (true, true) => "-".to_string(),
                            };
                            ui.label(desc);
                            ui.end_row();
                        }
                    });
            });

            if let Some(sym) = selected_symbol {
                self.mode = AppMode::Simulator;
                self.playing = false;
                self.replay = ReplayStream::default();
                self.switch_symbol(sym, DataSource::HistoricalReplay);
            }
        });
    }

    fn draw_simulator_sidebar(&mut self, ctx: &egui::Context) {
        let mut jump_to_holding: Option<String> = None;

        egui::SidePanel::left("controls_panel")
            .resizable(false)
            .min_width(290.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.updater.show_sidebar_banner(ui, ctx);
                    let price = self.current_price();
                    let active_sym = self.active_symbol.clone();
                    let active_shares = self.paper.shares_of(&active_sym);
                    let active_avg_cost = self.paper.avg_cost_of(&active_sym);
                    let equity = self.paper.total_equity(&active_sym, price);
                    let sym_pnl = self.paper.symbol_unrealized_pnl(&active_sym, price);
                    let total_pnl = self.paper.total_unrealized_pnl(&active_sym, price);
                    let max_dd = analytics::max_drawdown_pct(&self.equity_history);

                    let (current_trend, sidebar_atr, current_ci, current_mult, current_sig_mult, range_hl) = {
                        let bars = self.bars_for_analytics();
                        let trend = analytics::classify_bar_trends(bars, 10)
                            .last()
                            .copied()
                            .unwrap_or(TrendRegime::Congested);
                        let atr = analytics::average_true_range(bars, 14);
                        let ci_vals = analytics::resolve_ci_series(bars, 10);
                        let mult_vals = analytics::resolve_multiplier_series(bars, &ci_vals);
                        let sig_mult_vals = analytics::resolve_sig_mult_series(bars, &mult_vals);
                        let range_hl = if self.data_source == DataSource::HistoricalReplay {
                            self.replay.visible_high_low()
                        } else if !bars.is_empty() {
                            let lo = bars.iter().map(|b| b.low).fold(f64::INFINITY, f64::min);
                            let hi = bars.iter().map(|b| b.high).fold(f64::NEG_INFINITY, f64::max);
                            Some((lo, hi))
                        } else {
                            None
                        };
                        (
                            trend,
                            atr,
                            ci_vals.last().copied().unwrap_or(0.0),
                            mult_vals.last().copied().unwrap_or(0.0),
                            sig_mult_vals.last().copied().unwrap_or(0.0),
                            range_hl,
                        )
                    };

                    ui.heading(format!("{}  ${:.2}", self.active_symbol, price));
                    ui.horizontal(|ui| {
                        match self.data_source {
                            DataSource::SyntheticTick => {
                                ui.label(format!(
                                    "Tick: {}",
                                    self.tick_offset + self.prices.len().saturating_sub(1)
                                ));
                            }
                            DataSource::HistoricalReplay => {
                                let (cur, total) = self.replay.progress();
                                let suffix = if self.replay_loading {
                                    " (loading...)"
                                } else if total > 0 && self.replay.is_finished() {
                                    " (end)"
                                } else {
                                    ""
                                };
                                let date_hint = self
                                    .replay
                                    .visible_bars()
                                    .last()
                                    .map(|b| format!(" ({})", b.date))
                                    .unwrap_or_default();
                                ui.label(format!("Bars {cur}/{total}{date_hint}{suffix}"));
                            }
                        }
                        ui.separator();
                        ui.colored_label(
                            trend_color(current_trend),
                            format!("Trend: {}", current_trend.label()),
                        );
                    });
                    ui.horizontal(|ui| {
                        let ci_color = trend_color(TrendRegime::from_ci(current_ci));
                        ui.colored_label(ci_color, format!("CI: {:+.1}", current_ci));
                        ui.separator();
                        let mult_color = if current_mult > 0.0 {
                            egui::Color32::from_rgb(70, 210, 120)
                        } else if current_mult < 0.0 {
                            egui::Color32::from_rgb(240, 90, 90)
                        } else {
                            egui::Color32::from_rgb(245, 200, 65)
                        };
                        ui.colored_label(mult_color, format!("Mult: {:+.0}", current_mult));
                        ui.separator();
                        let sig_color = if current_sig_mult > 0.0 {
                            egui::Color32::from_rgb(70, 210, 120)
                        } else if current_sig_mult < 0.0 {
                            egui::Color32::from_rgb(240, 90, 90)
                        } else {
                            egui::Color32::from_rgb(245, 200, 65)
                        };
                        ui.colored_label(sig_color, format!("Sig: {:+.0}", current_sig_mult));
                    });
                    if let Some((lo, hi)) = range_hl {
                        ui.small(format!("Period Low / High: ${lo:.2} / ${hi:.2}"));
                    }

                    ui.add_space(4.0);
                    ui.strong("Data Source");
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(
                                self.data_source == DataSource::SyntheticTick,
                                "Synthetic Tick",
                            )
                            .clicked()
                            && self.data_source != DataSource::SyntheticTick
                        {
                            let sym = self.active_symbol.clone();
                            self.switch_symbol(sym, DataSource::SyntheticTick);
                        }
                        if ui
                            .selectable_label(
                                self.data_source == DataSource::HistoricalReplay,
                                "Historical Replay",
                            )
                            .clicked()
                            && self.data_source != DataSource::HistoricalReplay
                        {
                            let sym = self.active_symbol.clone();
                            self.replay = ReplayStream::default();
                            self.switch_symbol(sym, DataSource::HistoricalReplay);
                        }
                        if ui
                            .small_button("CSV...")
                            .on_hover_text("Import local OHLCV CSV/TSV with structural & accuracy validation (0 API calls)")
                            .clicked()
                        {
                            self.csv_dialog.open = true;
                        }
                    });
                    if self.config.has_byo_history() {
                        ui.small(format!(
                            "History Feed: {} (raw OHLCV, 0 QI calls)",
                            self.config.byo_history_provider.label()
                        ));
                    }

                    ui.separator();
                    let audit = self.paper.reconcile(&active_sym, price);
                    let free_cash = self.paper.free_cash(&active_sym, price);
                    let short_liab = self.paper.gross_short_liability(&active_sym, price);
                    let realized_total = self.paper.realized_pnl_total;
                    let net_total_pnl = realized_total + total_pnl;

                    ui.horizontal(|ui| {
                        ui.strong("Paper Account (Multi-Symbol)");
                        if self.is_online && ui.small_button("API").on_hover_text("Refresh API portfolio").clicked() {
                            let _ = self.worker.send(ApiCommand::FetchPortfolio);
                        }
                    });
                    let audit_col = if audit.ok {
                        egui::Color32::from_rgb(80, 220, 120)
                    } else {
                        egui::Color32::from_rgb(240, 90, 90)
                    };
                    ui.horizontal(|ui| {
                        ui.small("Ledger Audit:");
                        ui.colored_label(audit_col, egui::RichText::new(&audit.summary).small().strong())
                            .on_hover_text(format!(
                                "Double-Entry Equation:\n\
                                 Starting Cash:  ${:.2}\n\
                                 Net Deposits:   ${:+.2}\n\
                                 Realized P&L:   ${:+.2}\n\
                                 Unrealized P&L: ${:+.2}\n\
                                 ─────────────────────────\n\
                                 Expected Eq:    ${:.4}\n\
                                 Actual Eq:      ${:.4}\n\
                                 Cash Diff:      ${:.6}\n\
                                 Positions Match Replay: {}",
                                self.paper.starting_cash,
                                self.paper.net_deposits,
                                realized_total,
                                total_pnl,
                                audit.equity_expected,
                                audit.equity_actual,
                                audit.cash_diff,
                                audit.positions_match_replay,
                            ));
                    });
                    if short_liab > 1e-6 {
                        ui.label(format!(
                            "Cash:         ${:.2} (Free: ${:.2})",
                            self.paper.cash, free_cash
                        ))
                        .on_hover_text(format!(
                            "Total cash includes ${short_liab:.2} reserved as short-sale proceeds to cover open short liabilities."
                        ));
                    } else {
                        ui.label(format!("Cash:         ${:.2}", self.paper.cash));
                    }
                    let pos_side_str = if active_shares > 0 {
                        format!("LONG {} sh (@ ${:.2})", active_shares, active_avg_cost)
                    } else if active_shares < 0 {
                        format!(
                            "SHORT {} sh (@ ${:.2})",
                            active_shares.unsigned_abs(),
                            active_avg_cost
                        )
                    } else {
                        "FLAT (0 sh)".to_string()
                    };
                    let pos_col = if active_shares > 0 {
                        egui::Color32::from_rgb(80, 220, 120)
                    } else if active_shares < 0 {
                        egui::Color32::from_rgb(245, 165, 75)
                    } else {
                        egui::Color32::GRAY
                    };
                    ui.horizontal(|ui| {
                        ui.label(format!("{active_sym}:"));
                        ui.colored_label(pos_col, pos_side_str);
                    });
                    ui.label(format!("Total Eq:     ${:.2}", equity));
                    ui.label(format!("Max Drawdown: {:.2}%", max_dd));
                    let real_col = if realized_total >= 0.0 {
                        egui::Color32::from_rgb(80, 220, 120)
                    } else {
                        egui::Color32::from_rgb(240, 90, 90)
                    };
                    ui.colored_label(
                        real_col,
                        format!("Realized P&L: ${:+.2} (Net: ${:+.2})", realized_total, net_total_pnl),
                    );
                    let pnl_color = if total_pnl >= 0.0 {
                        egui::Color32::from_rgb(80, 220, 120)
                    } else {
                        egui::Color32::from_rgb(240, 90, 90)
                    };
                    ui.colored_label(
                        pnl_color,
                        format!("Open P&L:     ${:+.2} ({}: ${:+.2})", total_pnl, active_sym, sym_pnl),
                    );

                    // Cash funding & account persistence
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut self.cash_adjust_amount)
                                .prefix("$")
                                .speed(250.0)
                                .range(100.0..=1_000_000.0),
                        );
                        if ui.small_button("+Deposit").clicked() {
                            match self.paper.deposit(self.cash_adjust_amount) {
                                Ok(()) => {
                                    if let Some(last_eq) = self.equity_history.last_mut() {
                                        *last_eq = self.paper.total_equity(&active_sym, price);
                                    }
                                    self.last_error = None;
                                    self.status_note = Some(format!(
                                        "Deposited ${:.2} (Cash: ${:.2} | Net Dep: ${:+.2})",
                                        self.cash_adjust_amount,
                                        self.paper.cash,
                                        self.paper.net_deposits,
                                    ));
                                }
                                Err(err) => self.last_error = Some(err),
                            }
                        }
                        if ui.small_button("-Withdraw").clicked() {
                            match self.paper.withdraw_checked(
                                self.cash_adjust_amount,
                                &active_sym,
                                price,
                            ) {
                                Ok(()) => {
                                    if let Some(last_eq) = self.equity_history.last_mut() {
                                        *last_eq = self.paper.total_equity(&active_sym, price);
                                    }
                                    self.last_error = None;
                                    self.status_note = Some(format!(
                                        "Withdrew ${:.2} (Cash: ${:.2} | Net Dep: ${:+.2})",
                                        self.cash_adjust_amount,
                                        self.paper.cash,
                                        self.paper.net_deposits,
                                    ));
                                }
                                Err(err) => self.last_error = Some(err),
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.small_button("Save Acct").clicked() {
                            match self.paper.save_to_file(Path::new(DEFAULT_PAPER_ACCOUNT_PATH)) {
                                Ok(()) => {
                                    self.last_error = None;
                                    self.status_note = Some(format!(
                                        "Saved paper account ({} positions)",
                                        self.paper.positions.len()
                                    ));
                                }
                                Err(err) => self.last_error = Some(err),
                            }
                        }
                        if ui.small_button("Load Acct").clicked() {
                            match PaperAccount::load_from_file(Path::new(DEFAULT_PAPER_ACCOUNT_PATH))
                            {
                                Ok(loaded) => {
                                    self.starting_cash_input = loaded.starting_cash.max(1_000.0);
                                    self.paper = loaded;
                                    if let Some(last_eq) = self.equity_history.last_mut() {
                                        *last_eq = self.paper.total_equity(&active_sym, price);
                                    }
                                    let load_audit = self.paper.reconcile(&active_sym, price);
                                    self.last_error = None;
                                    self.status_note = Some(format!(
                                        "Loaded .paper_account.json ({})",
                                        load_audit.summary
                                    ));
                                }
                                Err(err) => self.last_error = Some(err),
                            }
                        }
                        ui.add(
                            egui::DragValue::new(&mut self.starting_cash_input)
                                .prefix("$")
                                .speed(500.0)
                                .range(1_000.0..=10_000_000.0),
                        );
                        if ui
                            .small_button("Reset")
                            .on_hover_text("Reset paper account cash to this starting balance and clear positions")
                            .clicked()
                        {
                            self.paper.reset(self.starting_cash_input);
                            self.equity_history = vec![self.paper.total_equity(&active_sym, price)];
                            self.status_note = Some(format!(
                                "Reset paper account to ${:.0}",
                                self.starting_cash_input
                            ));
                        }
                    });

                    if !self.paper.positions.is_empty() {
                        ui.add_space(3.0);
                        ui.small("Held Positions (click to view):");
                        for (sym, pos) in &self.paper.positions {
                            let mark = if *sym == active_sym && price > 0.0 {
                                price
                            } else {
                                pos.last_price
                            };
                            let upnl = (mark - pos.avg_cost) * (pos.shares as f64);
                            let col = if upnl >= 0.0 {
                                egui::Color32::from_rgb(80, 220, 120)
                            } else {
                                egui::Color32::from_rgb(240, 90, 90)
                            };
                            let tag = if pos.shares >= 0 { "L" } else { "S" };
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(*sym == active_sym, sym)
                                    .clicked()
                                    && *sym != active_sym
                                {
                                    jump_to_holding = Some(sym.clone());
                                }
                                ui.small(format!(
                                    "{tag} {} @ ${:.2}",
                                    pos.shares.unsigned_abs(),
                                    pos.avg_cost
                                ));
                                ui.colored_label(col, format!("${:+.2}", upnl));
                            });
                        }
                    }

                    ui.separator();
                    ui.strong("Order Ticket (Long / Short)");
                    let is_long_bias = active_shares >= 0;
                    let atr_risk_shares = sidebar_atr.map(|atr| {
                        let stop = analytics::trailing_stop_level(price, atr, 2.0, is_long_bias);
                        (
                            analytics::position_size_by_risk(equity, 1.0, price, stop),
                            stop,
                        )
                    });
                    let risk_sizing_text = atr_risk_shares
                        .map(|(shares, stop)| {
                            let mode = if is_long_bias { "Long" } else { "Short" };
                            format!("1% Risk ({mode} ATR stop): {shares} sh (@ ${stop:.2})")
                        })
                        .unwrap_or_else(|| "1% Risk Sizing: waiting for 14 bars...".into());
                    ui.small(risk_sizing_text);

                    let max_aff = self.paper.max_buy_qty(&active_sym, price);
                    let max_short = self.paper.max_shortable(&active_sym, price);
                    let est_val = f64::from(self.order_qty) * price;
                    ui.horizontal(|ui| {
                        ui.label("Qty:");
                        ui.add(
                            egui::DragValue::new(&mut self.order_qty)
                                .speed(1.0)
                                .range(1..=100_000),
                        );
                        ui.small(format!("Est: ${est_val:.2}"));
                    });
                    ui.small(format!("Max Buy: {max_aff} sh | Max Short: {max_short} sh"));
                    ui.horizontal(|ui| {
                        if let Some((r_sh, _)) = atr_risk_shares
                            && ui
                                .add_enabled(r_sh > 0, egui::Button::new("1% Risk").small())
                                .clicked()
                            {
                                self.order_qty = r_sh;
                            }
                        if ui.small_button("10").clicked() {
                            self.order_qty = 10;
                        }
                        if ui
                            .add_enabled(max_aff >= 4, egui::Button::new("25%").small())
                            .clicked()
                        {
                            self.order_qty = (max_aff / 4).max(1);
                        }
                        if ui
                            .add_enabled(max_aff >= 2, egui::Button::new("50%").small())
                            .clicked()
                        {
                            self.order_qty = (max_aff / 2).max(1);
                        }
                        if ui
                            .add_enabled(max_aff > 0, egui::Button::new("Max").small())
                            .clicked()
                        {
                            self.order_qty = max_aff;
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let qty = self.order_qty;
                        let can_buy = price > 0.0 && qty > 0 && qty <= max_aff;
                        let buy_label = if active_shares < 0 {
                            format!("Cover {qty}")
                        } else {
                            format!("Buy {qty}")
                        };
                        if ui
                            .add_enabled(can_buy, egui::Button::new(buy_label))
                            .clicked()
                        {
                            self.place_trade(SignalDirection::Buy, qty);
                        }
                        let sell_capacity = (active_shares.max(0) as u32).saturating_add(max_short);
                        let can_sell = price > 0.0 && qty > 0 && qty <= sell_capacity;
                        let sell_label = if active_shares <= 0 {
                            format!("Short {qty}")
                        } else {
                            format!("Sell {qty}")
                        };
                        if ui
                            .add_enabled(can_sell, egui::Button::new(sell_label))
                            .clicked()
                        {
                            self.place_trade(SignalDirection::Sell, qty);
                        }
                        let abs_shares = active_shares.unsigned_abs().min(u32::MAX as u64) as u32;
                        if ui
                            .add_enabled(
                                price > 0.0 && abs_shares > 0,
                                egui::Button::new(format!("Close {active_sym}")),
                            )
                            .clicked()
                        {
                            let close_side = if active_shares > 0 {
                                SignalDirection::Sell
                            } else {
                                SignalDirection::Buy
                            };
                            self.place_trade(close_side, abs_shares);
                        }
                    });

                    ui.checkbox(&mut self.confirm_executions, "Confirm Trades Before Executing")
                        .on_hover_text(
                            "Shows exact pre-trade cash delta, position transition, realized P&L, and double-entry audit before committing.",
                        );
                    if !self.config.path_paper_order.trim().is_empty() {
                        ui.checkbox(&mut self.sync_orders_to_api, "Sync Orders to API")
                            .on_hover_text(
                                "Off by default. When enabled and connected, confirmed trades also post to QUANT_PATH_PAPER_ORDER.",
                            );
                    } else {
                        self.sync_orders_to_api = false;
                        ui.small("Execution Mode: 100% Local Paper Simulation");
                    }

                    ui.separator();
                    ui.strong("Model Signal / Live Preview");
                    if ui
                        .add_enabled(
                            !self.prediction_loading,
                            egui::Button::new("Check Signal Preview"),
                        )
                        .on_hover_text(
                            "Checks the display-only signal preview (live intraday preview during market hours; Offline Mock simulation otherwise).",
                        )
                        .clicked()
                    {
                        self.prediction_loading = true;
                        self.last_error = None;
                        if let Err(err) = self.worker.send(ApiCommand::FetchPrediction {
                            symbol: self.active_symbol.clone(),
                        }) {
                            self.prediction_loading = false;
                            self.last_error = Some(err);
                        }
                    }

                    if self.prediction_loading {
                        ui.small("Fetching model prediction...");
                    } else if let Some(ref pred) = self.prediction {
                        let (action_label, action_color) = match pred.action {
                            SignalDirection::Buy => ("BUY", egui::Color32::from_rgb(80, 220, 120)),
                            SignalDirection::Sell => ("SELL", egui::Color32::from_rgb(240, 90, 90)),
                            SignalDirection::Hold => ("HOLD", egui::Color32::from_rgb(240, 200, 80)),
                        };
                        let confidence_pct = analytics::softmax_confidence(&pred.scores)
                            .unwrap_or(pred.confidence)
                            * 100.0;
                        ui.horizontal(|ui| {
                            ui.label("Action:");
                            ui.colored_label(action_color, action_label);
                            if let Some(ref tr) = pred.trend {
                                ui.separator();
                                ui.small(format!("Trend: {tr}"));
                            }
                        });
                        ui.label(format!("Confidence / Quality: {confidence_pct:.1}%"));
                        if let Some(ref_price) = pred.reference_price {
                            ui.label(format!("Reference Price: ${ref_price:.2}"));
                        }
                        if let Some(ref note) = pred.preview_note {
                            ui.colored_label(
                                if pred.market_open == Some(false) {
                                    egui::Color32::from_rgb(245, 200, 65)
                                } else {
                                    egui::Color32::from_rgb(140, 195, 240)
                                },
                                note,
                            );
                        } else if let Some(ref text) = pred.analysis {
                            ui.small(text);
                        }
                    } else {
                        ui.small("Click above to inspect the current model / AI agent signal.");
                    }

                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.strong("Symbol Intel (API)");
                        if ui
                            .add_enabled(!self.symbol_intel_loading, egui::Button::new("↻").small())
                            .on_hover_text("Refresh symbol context & signal components")
                            .clicked()
                        {
                            self.request_symbol_intel();
                        }
                    });
                    if self.symbol_intel_loading {
                        ui.small("Loading symbol intel...");
                    } else if let Some(ref intel) = self.symbol_intel {
                        if let Some(ref ctx_data) = intel.context {
                            if !ctx_data.company.is_empty() {
                                ui.small(format!(
                                    "{} ({})",
                                    ctx_data.company, ctx_data.sector
                                ));
                            }
                            if ctx_data.pe_ratio != 0.0 || ctx_data.beta != 0.0 {
                                ui.small(format!(
                                    "P/E: {:.1} | Beta: {:.2} | Pulse: {:.0}",
                                    ctx_data.pe_ratio, ctx_data.beta, ctx_data.sentiment_pulse
                                ));
                            } else {
                                let mult_txt = ctx_data
                                    .multiplier
                                    .map(|m| format!("{m:+.1}x"))
                                    .unwrap_or_else(|| "-".to_string());
                                ui.small(format!(
                                    "Signal: {} | Mult: {} | Quality: {:.0}",
                                    ctx_data.signal, mult_txt, ctx_data.quality_score
                                ));
                                if let (Some(sup), Some(res)) =
                                    (ctx_data.support, ctx_data.resistance)
                                {
                                    let trend_txt = ctx_data.trend.as_deref().unwrap_or("-");
                                    ui.small(format!(
                                        "S/R: ${sup:.2} / ${res:.2} | {trend_txt}"
                                    ));
                                }
                            }
                        }
                        if let Some(ref sig) = intel.signals {
                            let c = &sig.components;
                            ui.small(format!(
                                "RSI: {:.1} | CI: {:+.1} | Idx: {:+.1} | Div: {:+.1}",
                                c.rsi, c.ci_signal, c.idx_signal, c.divergence
                            ));
                        }
                    } else {
                        ui.small("No symbol intel available for this profile.");
                    }

                    ui.separator();
                    ui.strong("Learning Companion Agent");
                    ui.checkbox(&mut self.companion_auto_learn, "Auto-Learn on Each Bar");
                    ui.checkbox(&mut self.show_companion_equity, "Plot Companion Equity");

                    let comp_pred = self.companion.predict(
                        &self.active_symbol,
                        current_trend,
                        current_ci,
                        current_mult,
                        self.companion.shadow.shares > 0,
                        price,
                    );
                    let (comp_act, comp_col) = match comp_pred.action {
                        SignalDirection::Buy => ("BUY", egui::Color32::from_rgb(80, 220, 120)),
                        SignalDirection::Sell => ("SELL", egui::Color32::from_rgb(240, 90, 90)),
                        SignalDirection::Hold => ("HOLD", egui::Color32::from_rgb(240, 200, 80)),
                    };
                    ui.horizontal(|ui| {
                        ui.label("Companion:");
                        ui.colored_label(comp_col, comp_act);
                        ui.small(format!("({:.1}%)", comp_pred.confidence * 100.0));
                    });
                    ui.small(format!(
                        "Steps: {} | States: {} | Avg R: {:+.3}",
                        self.companion.steps_learned,
                        self.companion.q_table.len(),
                        self.companion.mean_recent_reward(),
                    ));
                    ui.small(format!(
                        "Shadow Eq: ${:.2} ({} sh | Exec Cost: ${:.2})",
                        self.companion.shadow.total_equity(price),
                        self.companion.shadow.shares,
                        self.companion.total_execution_cost_dollars,
                    ));
                    ui.add(
                        egui::Slider::new(&mut self.companion.spread_bps, 0.0..=30.0)
                            .text("Spread (bps)"),
                    );
                    let coaching = self.companion.contextual_coaching(
                        current_trend,
                        current_ci,
                        current_mult,
                        comp_pred.action,
                    );
                    ui.small(coaching);
                    ui.collapsing("Companion Knowledge (12 Rules)", |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (dom, lbl) in [
                                (None, "All"),
                                (Some(KnowledgeDomain::Execution), "Execution"),
                                (Some(KnowledgeDomain::Ratios), "Ratios"),
                                (Some(KnowledgeDomain::Accounting), "Accounting"),
                            ] {
                                if ui
                                    .selectable_label(self.companion_kb_domain == dom, lbl)
                                    .clicked()
                                {
                                    self.companion_kb_domain = dom;
                                    self.companion_kb_index = 0;
                                }
                            }
                        });
                        let cards = knowledge_cards(self.companion_kb_domain);
                        if !cards.is_empty() {
                            let idx = self.companion_kb_index % cards.len();
                            let card = cards[idx];
                            ui.strong(format!(
                                "[{}] {} ({}/{})",
                                card.domain.label(),
                                card.title,
                                idx + 1,
                                cards.len()
                            ));
                            ui.small(card.rule);
                            if ui.small_button("Next Tip").clicked() {
                                self.companion_kb_index = (idx + 1) % cards.len();
                            }
                        }
                    });
                    if comp_pred.scores.len() == 3 {
                        ui.small(format!(
                            "Q[B/H/S]: {:+.2} / {:+.2} / {:+.2}",
                            comp_pred.scores[0], comp_pred.scores[1], comp_pred.scores[2]
                        ));
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button("Save Brain").clicked() {
                            match self.companion.save_to_file(Path::new(DEFAULT_BRAIN_PATH)) {
                                Ok(()) => {
                                    self.last_error = None;
                                    self.status_note = Some(format!(
                                        "Saved companion ({} steps)",
                                        self.companion.steps_learned
                                    ));
                                }
                                Err(err) => self.last_error = Some(err),
                            }
                        }
                        if ui.small_button("Load Brain").clicked() {
                            match CompanionAgent::load_from_file(Path::new(DEFAULT_BRAIN_PATH)) {
                                Ok(mut loaded) => {
                                    loaded.reset_shadow_session(price);
                                    self.companion = loaded;
                                    self.last_error = None;
                                    self.status_note = Some(format!(
                                        "Loaded companion ({} steps)",
                                        self.companion.steps_learned
                                    ));
                                }
                                Err(err) => self.last_error = Some(err),
                            }
                        }
                        if ui.small_button("Reset Brain").clicked() {
                            self.companion = CompanionAgent::default();
                            self.companion.reset_shadow_session(price);
                            self.status_note = Some("Reset companion Q-table".to_string());
                        }
                    });

                    ui.separator();
                    ui.strong("Simulation Settings");
                    ui.add(egui::Slider::new(&mut self.ticks_per_sec, 1.0..=30.0).text("Ticks/sec"));
                    if self.data_source == DataSource::SyntheticTick {
                        ui.add(
                            egui::Slider::new(&mut self.volatility, 0.002..=0.04)
                                .text("Volatility"),
                        );
                    }
                    ui.checkbox(&mut self.show_levels, "Show Support / Resistance (30-tick)");
                    ui.checkbox(&mut self.show_sma, "Show SMA (20)");
                    ui.checkbox(&mut self.show_atr_stop, "Show ATR Trailing Stop (14, 2.0x)");
                    ui.checkbox(
                        &mut self.show_trend_fill,
                        "Fill Trend Area (Green / Yellow / Red)",
                    );
                    ui.checkbox(&mut self.show_ci_subplot, "Show CI Value Subplot");
                    ui.checkbox(&mut self.show_mult_subplot, "Show Multiplier Subplot");
                    ui.horizontal(|ui| {
                        ui.label("Chart:");
                        ui.selectable_value(
                            &mut self.chart_style,
                            ChartStyle::Candlestick,
                            "Candles",
                        );
                        ui.selectable_value(&mut self.chart_style, ChartStyle::Line, "Line");
                        ui.selectable_value(&mut self.chart_style, ChartStyle::Both, "Both");
                    });

                    ui.separator();
                    ui.strong("Trade Training Log");
                    ui.checkbox(&mut self.auto_log_trades, "Auto-Log Trades (.trade_training_log.jsonl)")
                        .on_hover_text(
                            "Automatically appends every executed trade with Trend, CI, Multiplier, \
                             SMA/ATR/Support/Resistance, RSI, Companion & API signals, and Realized P&L \
                             to .trade_training_log.jsonl for ML/RL training.",
                        );
                    let log_stats = self.trade_logger.stats();
                    let pnl_color = if log_stats.total_realized_pnl >= 0.0 {
                        egui::Color32::from_rgb(76, 200, 115)
                    } else {
                        egui::Color32::from_rgb(235, 95, 95)
                    };
                    ui.horizontal(|ui| {
                        ui.small(format!(
                            "Logged: {} | Closed: {} | Win: {:.0}%",
                            log_stats.total_trades,
                            log_stats.closed_trades,
                            log_stats.win_rate_pct(),
                        ));
                    });
                    ui.horizontal(|ui| {
                        ui.small("Logged Realized P&L:");
                        ui.colored_label(
                            pnl_color,
                            egui::RichText::new(format!("${:+.2}", log_stats.total_realized_pnl))
                                .small()
                                .strong(),
                        );
                    });
                    ui.horizontal(|ui| {
                        if ui
                            .small_button("Export CSV")
                            .on_hover_text("Export all logged trades to .trade_training_log.csv")
                            .clicked()
                        {
                            match self
                                .trade_logger
                                .export_csv(Path::new(DEFAULT_TRADE_LOG_CSV))
                            {
                                Ok(count) => {
                                    self.last_error = None;
                                    self.status_note = Some(format!(
                                        "Exported {count} training trades to {DEFAULT_TRADE_LOG_CSV}"
                                    ));
                                }
                                Err(err) => self.last_error = Some(err),
                            }
                        }
                        if ui
                            .small_button("Train Companion")
                            .on_hover_text(
                                "Replay all logged trades into the Companion Q-table (weighted by realized P&L)",
                            )
                            .clicked()
                        {
                            let mut trained = 0usize;
                            for rec in &self.trade_logger.records {
                                let trend = TrendRegime::from_label(&rec.trend)
                                    .unwrap_or_else(|| TrendRegime::from_ci(rec.ci));
                                let dir = match rec.action.as_str() {
                                    "BUY" | "COVER" | "COVER/BUY" => SignalDirection::Buy,
                                    "SELL" | "SHORT" | "SELL/SHORT" => SignalDirection::Sell,
                                    _ => SignalDirection::Hold,
                                };
                                self.companion.learn_from_trade_outcome(
                                    trend,
                                    rec.ci,
                                    rec.multiplier,
                                    rec.shares_before > 0,
                                    dir,
                                    rec.realized_pnl,
                                    rec.notional,
                                );
                                trained += 1;
                            }
                            self.last_error = None;
                            self.status_note = Some(format!(
                                "Trained Companion on {trained} logged trades ({} total steps)",
                                self.companion.steps_learned
                            ));
                        }
                        if ui
                            .small_button("Clear Log")
                            .on_hover_text("Clear in-memory log and remove .trade_training_log.jsonl")
                            .clicked()
                        {
                            match self
                                .trade_logger
                                .clear(Path::new(DEFAULT_TRADE_LOG_JSONL))
                            {
                                Ok(()) => {
                                    self.last_error = None;
                                    self.status_note =
                                        Some(format!("Cleared {DEFAULT_TRADE_LOG_JSONL}"));
                                }
                                Err(err) => self.last_error = Some(err),
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.checkbox(
                            &mut self.share_opt_in_telemetry,
                            "Share Anonymized Outcomes (Opt-In)",
                        )
                        .on_hover_text(
                            "Off by default. When enabled, closing a trade sends only 9 anonymized numeric/enum fields (no balances, tickers, paths, or PII) to improve signal analytics.",
                        );
                        if ui.small_button("View JSON").clicked() {
                            self.show_telemetry_json_preview = !self.show_telemetry_json_preview;
                        }
                    });
                    if self.show_telemetry_json_preview {
                        let sample = self.last_telemetry_sample.clone().unwrap_or_else(|| {
                            TradeSamplePayload::sanitized(
                                current_trend.label(),
                                current_ci,
                                current_mult,
                                0.0,
                                None,
                                "BUY",
                                0.0,
                                Some(comp_act),
                                env!("CARGO_PKG_VERSION"),
                            )
                        });
                        if let Ok(json_txt) = serde_json::to_string_pretty(&sample) {
                            ui.group(|ui| {
                                ui.small("Exact 9-field payload sent on trade close (zero PII/tickers):");
                                ui.code(json_txt);
                            });
                        }
                    }

                    ui.separator();
                    ui.strong("Recent Trades");
                    if self.paper.trades.is_empty() {
                        ui.small("No trades yet — use Order Ticket above to start.");
                    } else {
                        for entry in self.paper.trades.iter().rev().take(12) {
                            let cash_delta = entry.cash_after - entry.cash_before;
                            let row_resp = ui.horizontal(|ui| {
                                if entry.verified {
                                    ui.colored_label(
                                        egui::Color32::from_rgb(80, 220, 120),
                                        egui::RichText::new("✓").small(),
                                    );
                                }
                                ui.label(format!(
                                    "#{:<3} {} {} {} @ ${:.2}",
                                    entry.tick, entry.symbol, entry.action, entry.qty, entry.price
                                ));
                                if entry.realized_pnl.abs() > 1e-6 {
                                    let c = if entry.realized_pnl >= 0.0 {
                                        egui::Color32::from_rgb(76, 200, 115)
                                    } else {
                                        egui::Color32::from_rgb(235, 95, 95)
                                    };
                                    ui.colored_label(
                                        c,
                                        egui::RichText::new(format!("(${:+.2})", entry.realized_pnl))
                                            .small(),
                                    );
                                }
                            });
                            row_resp.response.on_hover_text(format!(
                                "Trade #{} ({})\n\
                                 Notional: ${:.2}\n\
                                 Cash:     ${:.2} → ${:.2} ({:+.2})\n\
                                 Shares:   {} → {}\n\
                                 Avg Cost: ${:.4} → ${:.4}\n\
                                 Realized: ${:+.2}",
                                entry.seq_id,
                                if entry.verified { "Audit Verified ✓" } else { "Legacy Entry" },
                                entry.notional,
                                entry.cash_before,
                                entry.cash_after,
                                cash_delta,
                                entry.shares_before,
                                entry.shares_after,
                                entry.avg_cost_before,
                                entry.avg_cost_after,
                                entry.realized_pnl,
                            ));
                        }
                    }

                    let manifest_base = if self.config.profile == ApiProfile::Official {
                        self.config.api_base_url.as_deref()
                    } else {
                        None
                    };
                    self.updater
                        .show_sidebar_footer_control(ui, manifest_base, ctx);
                });
            });

        if let Some(sym) = jump_to_holding {
            self.replay = ReplayStream::default();
            self.switch_symbol(sym, self.data_source);
        }
    }

    fn draw_simulator_charts(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let x_offset = self.tick_offset as f64;
            let price_pts: PlotPoints = self
                .prices
                .iter()
                .enumerate()
                .map(|(i, &p)| [x_offset + i as f64, p])
                .collect();

            let sma_pts: Option<PlotPoints> = if self.show_sma {
                let pts: Vec<[f64; 2]> = analytics::simple_moving_average(&self.prices, 20)
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, v)| v.map(|sma| [x_offset + i as f64, sma]))
                    .collect();
                if pts.is_empty() {
                    None
                } else {
                    Some(PlotPoints::from(pts))
                }
            } else {
                None
            };

            let (trends, atr_stop, y_floor, candles, ci_values, mult_values, sig_mult_values) = {
                let bars = self.bars_for_analytics();
                let trends = if self.show_trend_fill {
                    analytics::classify_bar_trends(bars, 10)
                } else {
                    Vec::new()
                };

                let is_long_pos = self.paper.shares_of(&self.active_symbol) >= 0;
                let atr_stop = if self.show_atr_stop {
                    analytics::average_true_range(bars, 14).map(|atr| {
                        analytics::trailing_stop_level(self.current_price(), atr, 2.0, is_long_pos)
                    })
                } else {
                    None
                };

                let min_p = bars
                    .iter()
                    .map(|b| b.low)
                    .fold(f64::INFINITY, f64::min);
                let max_p = bars
                    .iter()
                    .map(|b| b.high)
                    .fold(f64::NEG_INFINITY, f64::max);
                let y_floor = if min_p.is_finite() && max_p.is_finite() {
                    min_p - (max_p - min_p).max(1.0) * 0.08
                } else {
                    0.0
                };

                let show_candles = matches!(
                    self.chart_style,
                    ChartStyle::Candlestick | ChartStyle::Both
                );
                let candles: Vec<BoxElem> = if show_candles {
                    bars.iter()
                        .enumerate()
                        .map(|(i, bar)| {
                            let is_up = bar.close >= bar.open;
                            let color = if is_up {
                                egui::Color32::from_rgb(70, 210, 120)
                            } else {
                                egui::Color32::from_rgb(240, 90, 90)
                            };
                            let body_low = bar.open.min(bar.close);
                            let body_high = bar.open.max(bar.close);
                            BoxElem::new(
                                x_offset + i as f64,
                                BoxSpread::new(bar.low, body_low, bar.close, body_high, bar.high),
                            )
                            .name(bar.date.clone())
                            .box_width(0.58)
                            .whisker_width(0.0)
                            .stroke(egui::Stroke::new(1.2_f32, color))
                            .fill(color.gamma_multiply(0.8))
                        })
                        .collect()
                } else {
                    Vec::new()
                };

                let ci_values = if self.show_ci_subplot || self.show_mult_subplot {
                    analytics::resolve_ci_series(bars, 10)
                } else {
                    Vec::new()
                };
                let mult_values = if self.show_mult_subplot {
                    analytics::resolve_multiplier_series(bars, &ci_values)
                } else {
                    Vec::new()
                };
                let sig_mult_values = if self.show_mult_subplot {
                    analytics::resolve_sig_mult_series(bars, &mult_values)
                } else {
                    Vec::new()
                };

                (
                    trends,
                    atr_stop,
                    y_floor,
                    candles,
                    ci_values,
                    mult_values,
                    sig_mult_values,
                )
            };

            let levels = support_resistance(&self.prices, 30);

            ui.horizontal(|ui| {
                ui.strong("Price Chart & Technical Overlays");
                ui.separator();
                ui.selectable_value(
                    &mut self.chart_style,
                    ChartStyle::Candlestick,
                    "Candlestick",
                );
                ui.selectable_value(&mut self.chart_style, ChartStyle::Line, "Line");
                ui.selectable_value(&mut self.chart_style, ChartStyle::Both, "Both");
                ui.separator();
                let status = if self.playing {
                    format!(
                        "LIVE ({:.0} ticks/sec) — Drag chart to pan, scroll to zoom",
                        self.ticks_per_sec
                    )
                } else {
                    "PAUSED — Click Play or Step +1 in the top bar".to_string()
                };
                ui.small(status);
            });

            let total_h = ui.available_height();
            let extra_subplots =
                usize::from(self.show_ci_subplot) + usize::from(self.show_mult_subplot);
            let (price_h, subplot_h) = match extra_subplots {
                2 => ((total_h * 0.38).max(150.0), (total_h * 0.18).max(105.0)),
                1 => ((total_h * 0.48).max(170.0), (total_h * 0.21).max(115.0)),
                _ => ((total_h * 0.60).max(190.0), 0.0),
            };

            let show_line = matches!(self.chart_style, ChartStyle::Line | ChartStyle::Both);

            Plot::new("price_plot")
                .height(price_h)
                .y_axis_min_width(48.0)
                .link_axis("sim_x", [true, false])
                .link_cursor("sim_x", [true, false])
                .legend(Legend::default())
                .show(ui, |plot_ui| {
                    if self.show_trend_fill && self.prices.len() >= 2 {
                        for i in 0..(self.prices.len() - 1) {
                            let regime = trends
                                .get(i + 1)
                                .copied()
                                .unwrap_or(TrendRegime::Congested);
                            let base = trend_color(regime);
                            let fill = egui::Color32::from_rgba_unmultiplied(
                                base.r(),
                                base.g(),
                                base.b(),
                                55,
                            );
                            let x0 = x_offset + i as f64;
                            let x1 = x_offset + (i + 1) as f64;
                            let quad = PlotPoints::from(vec![
                                [x0, y_floor],
                                [x0, self.prices[i]],
                                [x1, self.prices[i + 1]],
                                [x1, y_floor],
                            ]);
                            plot_ui.polygon(
                                Polygon::new(quad)
                                    .name(regime.label())
                                    .stroke(egui::Stroke::new(0.0_f32, base))
                                    .fill_color(fill)
                                    .allow_hover(false),
                            );
                        }
                    }

                    if !candles.is_empty() {
                        plot_ui.box_plot(
                            BoxPlot::new(candles)
                                .name(&self.active_symbol)
                                .element_formatter(Box::new(|elem, _| {
                                    format!(
                                        "{}\nHigh:  ${:.2}\nUpper: ${:.2}\nClose: ${:.2}\nLower: ${:.2}\nLow:   ${:.2}",
                                        elem.name,
                                        elem.spread.upper_whisker,
                                        elem.spread.quartile3,
                                        elem.spread.median,
                                        elem.spread.quartile1,
                                        elem.spread.lower_whisker,
                                    )
                                })),
                        );
                    }

                    if show_line {
                        let line_name = if self.chart_style == ChartStyle::Both {
                            format!("{} (Close)", self.active_symbol)
                        } else {
                            self.active_symbol.clone()
                        };
                        plot_ui.line(
                            Line::new(price_pts)
                                .name(line_name)
                                .width(2.0_f32)
                                .color(egui::Color32::from_rgb(80, 210, 255)),
                        );
                    }
                    if let Some(pts) = sma_pts {
                        plot_ui.line(
                            Line::new(pts)
                                .name("SMA (20)")
                                .width(1.6_f32)
                                .color(egui::Color32::from_rgb(255, 165, 60)),
                        );
                    }
                    if self.show_levels
                        && let Some((sup, res)) = levels {
                            plot_ui.hline(
                                HLine::new(sup)
                                    .name("Support")
                                    .color(egui::Color32::from_rgb(70, 210, 120)),
                            );
                            plot_ui.hline(
                                HLine::new(res)
                                    .name("Resistance")
                                    .color(egui::Color32::from_rgb(240, 95, 95)),
                            );
                        }
                    if let Some(stop) = atr_stop {
                        plot_ui.hline(
                            HLine::new(stop)
                                .name("ATR Stop (2.0x)")
                                .color(egui::Color32::from_rgb(210, 130, 255)),
                        );
                    }
                });

            if self.show_ci_subplot {
                ui.add_space(4.0);
                let latest_ci = ci_values.last().copied();
                ui.horizontal(|ui| {
                    ui.strong("CI Value (+20 Bullish | -20..+20 Congested | -20 Bearish)");
                    if let Some(v) = latest_ci {
                        ui.separator();
                        ui.colored_label(
                            trend_color(TrendRegime::from_ci(v)),
                            format!("Current: {v:+.1}"),
                        );
                    }
                });
                let ci_pts: PlotPoints = ci_values
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| [x_offset + i as f64, v])
                    .collect();

                Plot::new("ci_plot")
                    .height(subplot_h)
                    .y_axis_label("CI")
                    .y_axis_min_width(48.0)
                    .y_grid_spacer(|input: GridInput| {
                        let (lo, hi) = input.bounds;
                        let step = 20.0_f64;
                        let start = (lo / step).floor() as i64;
                        let end = (hi / step).ceil() as i64;
                        let mark_step = input.base_step_size.max(step);
                        (start..=end)
                            .map(|k| GridMark {
                                value: k as f64 * step,
                                step_size: mark_step,
                            })
                            .collect()
                    })
                    .y_axis_formatter(|mark, _range| {
                        let v = mark.value.round() as i64;
                        if v > 0 {
                            format!("+{v}")
                        } else {
                            format!("{v}")
                        }
                    })
                    .label_formatter(|name, value| {
                        if name.is_empty() {
                            format!("CI: {:+.1}", value.y)
                        } else {
                            format!("{name}: {:+.1}", value.y)
                        }
                    })
                    .include_y(analytics::CI_BULLISH_THRESHOLD + 5.0)
                    .include_y(analytics::CI_BEARISH_THRESHOLD - 5.0)
                    .link_axis("sim_x", [true, false])
                    .link_cursor("sim_x", [true, false])
                    .legend(Legend::default())
                    .show(ui, |plot_ui| {
                        plot_ui.hline(
                            HLine::new(analytics::CI_BULLISH_THRESHOLD)
                                .name("Bullish (+20)")
                                .width(1.4_f32)
                                .color(egui::Color32::from_rgb(70, 210, 120)),
                        );
                        plot_ui.hline(
                            HLine::new(0.0)
                                .name("Zero (Congested Mid)")
                                .color(egui::Color32::from_gray(110)),
                        );
                        plot_ui.hline(
                            HLine::new(analytics::CI_BEARISH_THRESHOLD)
                                .name("Bearish (-20)")
                                .width(1.4_f32)
                                .color(egui::Color32::from_rgb(240, 95, 95)),
                        );
                        plot_ui.line(
                            Line::new(ci_pts)
                                .name("CI")
                                .width(1.8_f32)
                                .color(egui::Color32::from_rgb(90, 195, 255)),
                        );
                        if let Some(last_v) = latest_ci {
                            let last_x = x_offset + ci_values.len().saturating_sub(1) as f64;
                            plot_ui.text(
                                Text::new(
                                    PlotPoint::new(last_x, last_v),
                                    egui::RichText::new(format!(" {last_v:+.1}"))
                                        .strong()
                                        .size(11.0),
                                )
                                .color(trend_color(TrendRegime::from_ci(last_v)))
                                .anchor(egui::Align2::LEFT_CENTER),
                            );
                        }
                    });
            }

            if self.show_mult_subplot {
                ui.add_space(4.0);
                let latest_mult = mult_values.last().copied();
                let latest_sig = sig_mult_values.last().copied();
                ui.horizontal(|ui| {
                    ui.strong("Multiplier (-8 to +8) & Mult Sig (±1)");
                    if let Some(m) = latest_mult {
                        ui.separator();
                        let m_col = if m > 0.0 {
                            egui::Color32::from_rgb(70, 210, 120)
                        } else if m < 0.0 {
                            egui::Color32::from_rgb(240, 90, 90)
                        } else {
                            egui::Color32::from_rgb(245, 200, 65)
                        };
                        ui.colored_label(m_col, format!("Mult: {m:+.0}"));
                    }
                    if let Some(s) = latest_sig {
                        ui.separator();
                        let s_col = if s > 0.0 {
                            egui::Color32::from_rgb(70, 210, 120)
                        } else if s < 0.0 {
                            egui::Color32::from_rgb(240, 90, 90)
                        } else {
                            egui::Color32::from_rgb(245, 200, 65)
                        };
                        ui.colored_label(s_col, format!("Mult Sig: {s:+.0}"));
                    }
                });
                let mult_pts: PlotPoints = mult_values
                    .iter()
                    .enumerate()
                    .map(|(i, &m)| [x_offset + i as f64, m])
                    .collect();
                let sig_mult_pts: PlotPoints = sig_mult_values
                    .iter()
                    .enumerate()
                    .map(|(i, &s)| [x_offset + i as f64, s])
                    .collect();
                let (raw_up, raw_down) =
                    analytics::sig_mult_markers(&mult_values, &sig_mult_values);
                let up_markers: Vec<[f64; 2]> =
                    raw_up.into_iter().map(|[x, y]| [x_offset + x, y]).collect();
                let down_markers: Vec<[f64; 2]> =
                    raw_down.into_iter().map(|[x, y]| [x_offset + x, y]).collect();

                Plot::new("multiplier_plot")
                    .height(subplot_h)
                    .y_axis_label("Mult")
                    .y_axis_min_width(48.0)
                    .y_grid_spacer(|input: GridInput| {
                        let major_step = input.base_step_size.max(4.0);
                        [-8.0, -4.0, 0.0, 4.0, 8.0]
                            .into_iter()
                            .map(|value| GridMark {
                                value,
                                step_size: major_step,
                            })
                            .collect()
                    })
                    .y_axis_formatter(|mark, _range| {
                        let v = mark.value.round() as i64;
                        if v > 0 {
                            format!("+{v}")
                        } else {
                            format!("{v}")
                        }
                    })
                    .label_formatter(|name, value| {
                        if name.is_empty() {
                            format!("Y: {:+.1}", value.y)
                        } else {
                            format!("{name}: {:+.1}", value.y)
                        }
                    })
                    .include_y(analytics::MULTIPLIER_MAX + 0.5)
                    .include_y(analytics::MULTIPLIER_MIN - 0.5)
                    .link_axis("sim_x", [true, false])
                    .link_cursor("sim_x", [true, false])
                    .legend(Legend::default())
                    .show(ui, |plot_ui| {
                        plot_ui.hline(
                            HLine::new(analytics::MULTIPLIER_MAX)
                                .name("+8 Max")
                                .color(egui::Color32::from_rgba_unmultiplied(70, 210, 120, 95)),
                        );
                        plot_ui.hline(
                            HLine::new(0.0)
                                .name("Zero")
                                .color(egui::Color32::from_gray(110)),
                        );
                        plot_ui.hline(
                            HLine::new(analytics::MULTIPLIER_MIN)
                                .name("-8 Min")
                                .color(egui::Color32::from_rgba_unmultiplied(240, 95, 95, 95)),
                        );
                        plot_ui.line(
                            Line::new(mult_pts)
                                .name("Multiplier (-8..+8)")
                                .width(2.0_f32)
                                .color(egui::Color32::from_rgb(185, 145, 255)),
                        );
                        plot_ui.line(
                            Line::new(sig_mult_pts)
                                .name("Mult Sig (±1)")
                                .width(1.3_f32)
                                .color(egui::Color32::from_rgb(245, 200, 65)),
                        );
                        if !up_markers.is_empty() {
                            plot_ui.points(
                                Points::new(up_markers)
                                    .name("Mult Sig +1 (^)")
                                    .shape(MarkerShape::Up)
                                    .filled(true)
                                    .radius(5.5_f32)
                                    .color(egui::Color32::from_rgb(70, 210, 120)),
                            );
                        }
                        if !down_markers.is_empty() {
                            plot_ui.points(
                                Points::new(down_markers)
                                    .name("Mult Sig -1 (v)")
                                    .shape(MarkerShape::Down)
                                    .filled(true)
                                    .radius(5.5_f32)
                                    .color(egui::Color32::from_rgb(240, 90, 90)),
                            );
                        }
                        if let Some(last_m) = latest_mult {
                            let last_x = x_offset + mult_values.len().saturating_sub(1) as f64;
                            plot_ui.text(
                                Text::new(
                                    PlotPoint::new(last_x, last_m),
                                    egui::RichText::new(format!(" {last_m:+.0}"))
                                        .strong()
                                        .size(11.0),
                                )
                                .color(egui::Color32::from_rgb(185, 145, 255))
                                .anchor(egui::Align2::LEFT_CENTER),
                            );
                        }
                    });
            }

            ui.add_space(4.0);
            ui.strong("Portfolio Equity ($)");
            let eq_pts: PlotPoints = self
                .equity_history
                .iter()
                .enumerate()
                .map(|(i, &e)| [x_offset + i as f64, e])
                .collect();

            Plot::new("equity_plot")
                .y_axis_min_width(48.0)
                .link_axis("sim_x", [true, false])
                .link_cursor("sim_x", [true, false])
                .legend(Legend::default())
                .show(ui, |plot_ui| {
                    plot_ui.line(
                        Line::new(eq_pts)
                            .name("Equity")
                            .width(2.0_f32)
                            .color(egui::Color32::from_rgb(255, 200, 70)),
                    );
                    if self.show_companion_equity && !self.companion.equity_history.is_empty() {
                        let comp_len = self.companion.equity_history.len();
                        let start_idx = self.equity_history.len().saturating_sub(comp_len);
                        let comp_pts: PlotPoints = self
                            .companion
                            .equity_history
                            .iter()
                            .enumerate()
                            .map(|(i, &e)| [x_offset + (start_idx + i) as f64, e])
                            .collect();
                        plot_ui.line(
                            Line::new(comp_pts)
                                .name("Companion Equity")
                                .width(1.8_f32)
                                .color(egui::Color32::from_rgb(100, 215, 255)),
                        );
                    }
                });
        });
    }
    fn draw_brand_footer(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("brand_footer")
            .exact_height(26.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.add(egui::Image::new((
                        self.logo_texture.id(),
                        egui::vec2(14.0, 14.0),
                    )));
                    ui.label(
                        egui::RichText::new("QuantInvests")
                            .small()
                            .strong()
                            .color(egui::Color32::WHITE),
                    );
                    ui.label(
                        egui::RichText::new("· Where The Quant Invests For You")
                            .small()
                            .color(BRAND_MUTED),
                    );
                    ui.separator();

                    let sym = self.active_symbol.trim().to_ascii_uppercase();
                    ui.hyperlink_to(
                        egui::RichText::new("Web App").small().color(BRAND_TEAL),
                        format!("{WEB_APP_BASE_URL}/"),
                    );
                    if !sym.is_empty() {
                        ui.hyperlink_to(
                            egui::RichText::new(format!("Analyze {sym}"))
                                .small()
                                .color(BRAND_TEAL),
                            format!("{WEB_APP_BASE_URL}/analysis/{sym}"),
                        );
                    }
                    ui.hyperlink_to(
                        egui::RichText::new("Screener").small(),
                        format!("{WEB_APP_BASE_URL}/screener"),
                    );
                    ui.hyperlink_to(
                        egui::RichText::new("Breadth").small(),
                        format!("{WEB_APP_BASE_URL}/breadth"),
                    );
                    ui.hyperlink_to(
                        egui::RichText::new("Recaps").small(),
                        format!("{WEB_APP_BASE_URL}/recap"),
                    );
                    ui.hyperlink_to(
                        egui::RichText::new("AI Companion").small(),
                        format!("{WEB_APP_BASE_URL}/companion"),
                    );
                    ui.hyperlink_to(
                        egui::RichText::new("Downloads & API Key").small(),
                        format!("{WEB_APP_BASE_URL}/downloads"),
                    );
                    ui.hyperlink_to(
                        egui::RichText::new("API Plans").small(),
                        format!("{WEB_APP_BASE_URL}/pricing#data-api"),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.hyperlink_to(
                            egui::RichText::new("Educational & Paper Simulation Only")
                                .small()
                                .color(egui::Color32::from_rgb(245, 195, 90)),
                            format!("{WEB_APP_BASE_URL}/disclaimer"),
                        )
                        .on_hover_text("Read the full QuantInvests educational & risk disclaimer");
                    });
                });
            });
    }
}

impl eframe::App for QuantApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_worker_events();
        self.updater.poll();
        if self.updater.should_close_for_restart {
            let _ = self
                .paper
                .save_to_file(Path::new(DEFAULT_PAPER_ACCOUNT_PATH));
            let _ = self.companion.save_to_file(Path::new(DEFAULT_BRAIN_PATH));
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        let now = Instant::now();
        let dt = now.duration_since(self.last_step).as_secs_f64();
        self.last_step = now;

        if self.mode == AppMode::Simulator && self.playing && self.pending_api_order.is_none() {
            self.tick_accum += dt * self.ticks_per_sec as f64;
            while self.tick_accum >= 1.0 {
                self.advance_one_step();
                self.tick_accum -= 1.0;
            }
            ctx.request_repaint();
        }

        self.draw_top_bar(ctx);
        self.draw_brand_footer(ctx);

        let mut settings_action = SettingsTabAction::None;
        let lab_action = match self.mode {
            AppMode::Lessons => {
                self.lessons.show(ctx);
                QuantLabAction::None
            }
            AppMode::Settings => {
                settings_action = draw_settings_tab(ctx, &self.config, &mut self.settings_tab);
                QuantLabAction::None
            }
            AppMode::Screener => {
                self.draw_screener(ctx);
                QuantLabAction::None
            }
            AppMode::Portfolio => draw_portfolio_tab(
                ctx,
                self.config.profile,
                &self.config.signup_url,
                &self.config.pricing_url,
                &self.paper,
                &self.active_symbol,
                self.current_price(),
                self.portfolio_intel.as_ref(),
                &self.screener_items,
                self.portfolio_loading,
                &mut self.quant_lab_ui,
            ),
            AppMode::QuantLab => draw_quant_lab_tab(
                ctx,
                self.config.profile,
                &self.active_symbol,
                self.market_overview.as_ref(),
                self.market_loading,
                self.risk_lab.as_ref(),
                self.risk_loading,
                self.microstructure.as_ref(),
                self.micro_loading,
                &mut self.quant_lab_ui,
            ),
            AppMode::Simulator => {
                self.draw_simulator_sidebar(ctx);
                self.draw_simulator_charts(ctx);
                QuantLabAction::None
            }
        };

        match lab_action {
            QuantLabAction::None => {}
            QuantLabAction::RefreshPortfolio => {
                let _ = self.worker.send(ApiCommand::ClearCache);
                self.request_portfolio_intel();
            }
            QuantLabAction::RefreshMacro => {
                let _ = self.worker.send(ApiCommand::ClearCache);
                self.request_market_overview();
            }
            QuantLabAction::RefreshRisk => {
                let _ = self.worker.send(ApiCommand::ClearCache);
                self.request_risk_lab();
            }
            QuantLabAction::RefreshMicrostructure(sym) => {
                let _ = self.worker.send(ApiCommand::ClearCache);
                self.request_microstructure(sym);
            }
            QuantLabAction::OpenSymbolInSimulator(sym) => {
                self.mode = AppMode::Simulator;
                self.playing = false;
                self.replay = ReplayStream::default();
                self.switch_symbol(sym, DataSource::HistoricalReplay);
            }
        }

        match settings_action {
            SettingsTabAction::None => {}
            SettingsTabAction::ApplyInMemory(next_cfg) => {
                self.config = *next_cfg;
                self.login_dialog.sync_from_config(&self.config);
                self.settings_tab.sync_from_config(&self.config);
                let msg = format!(
                    "Applied settings in memory ({})",
                    self.config.profile.label()
                );
                self.settings_tab.feedback = Some((msg.clone(), false));
                self.reconnect_worker(msg);
            }
            SettingsTabAction::SaveToEnvAndApply(next_cfg) => {
                let env_path = AppConfig::resolve_default_env_path();
                let save_res = next_cfg.save_to_env_file(&env_path);
                self.config = *next_cfg;
                self.login_dialog.sync_from_config(&self.config);
                self.settings_tab.sync_from_config(&self.config);
                match save_res {
                    Ok(()) => {
                        let msg = format!(
                            "Saved to {} and applied ({})",
                            env_path.display(),
                            self.config.profile.label()
                        );
                        self.settings_tab.feedback = Some((msg.clone(), false));
                        self.reconnect_worker(msg);
                    }
                    Err(err) => {
                        self.settings_tab.feedback = Some((
                            format!("Applied in memory, but failed to save: {err}"),
                            true,
                        ));
                        self.reconnect_worker(format!(
                            "Applied settings in memory ({})",
                            self.config.profile.label()
                        ));
                    }
                }
            }
            SettingsTabAction::ReloadFromEnv => {
                let env_path = AppConfig::discover_env_file()
                    .unwrap_or_else(AppConfig::resolve_default_env_path);
                match AppConfig::reload_from_env_file(&env_path) {
                    Ok(reloaded) => {
                        self.config = reloaded;
                        self.login_dialog.sync_from_config(&self.config);
                        self.settings_tab.sync_from_config(&self.config);
                        let msg = format!(
                            "Reloaded configuration from {} ({})",
                            env_path.display(),
                            self.config.profile.label()
                        );
                        self.settings_tab.feedback = Some((msg.clone(), false));
                        self.reconnect_worker(msg);
                    }
                    Err(err) => {
                        self.settings_tab.feedback = Some((err, true));
                    }
                }
            }
            SettingsTabAction::ClearCredentials => {
                self.config.api_username = None;
                self.config.api_password = None;
                self.config.api_token = None;
                self.config.api_key = None;
                self.config.byo_history_provider = ByoHistoryProvider::None;
                self.config.byo_history_key = None;
                self.login_dialog.sync_from_config(&self.config);
                self.settings_tab.sync_from_config(&self.config);
                let msg = "Cleared in-memory API & BYO credentials".to_string();
                self.settings_tab.feedback = Some((msg.clone(), false));
                self.reconnect_worker(msg);
            }
        }

        // In-memory API Key / Connection settings modal
        match show_login_dialog(
            ctx,
            self.config.profile,
            &self.config.signup_url,
            &self.config.settings_url,
            &self.config.pricing_url,
            &mut self.login_dialog,
        ) {
            LoginDialogAction::None => {}
            LoginDialogAction::Apply {
                official_url,
                allow_insecure_http,
                username,
                password,
                bearer_token,
                api_key,
                byo_history_provider,
                byo_history_key,
                connect_official,
            } => {
                if !official_url.is_empty() {
                    self.config.official_base_url = official_url;
                }
                self.config.allow_insecure_http = allow_insecure_http;
                if connect_official {
                    self.config.profile = ApiProfile::Official;
                }
                match self.config.profile {
                    ApiProfile::Official => {
                        self.config.api_base_url = Some(self.config.official_base_url.clone());
                    }
                    ApiProfile::OfflineMock => {}
                }
                self.config.api_username = username;
                self.config.api_password = password;
                self.config.api_token = bearer_token;
                self.config.api_key = api_key;
                self.config.byo_history_provider = byo_history_provider;
                self.config.byo_history_key = byo_history_key;
                self.settings_tab.sync_from_config(&self.config);
                self.reconnect_worker(format!(
                    "Applied in-memory credentials ({})",
                    self.config.profile.label()
                ));
            }
            LoginDialogAction::ClearCredentials => {
                self.config.api_username = None;
                self.config.api_password = None;
                self.config.api_token = None;
                self.config.api_key = None;
                self.config.byo_history_provider = ByoHistoryProvider::None;
                self.config.byo_history_key = None;
                self.settings_tab.sync_from_config(&self.config);
                self.reconnect_worker("Cleared in-memory API credentials".to_string());
            }
            LoginDialogAction::OpenFullSettings => {
                self.settings_tab.sync_from_config(&self.config);
                self.mode = AppMode::Settings;
                self.playing = false;
            }
        }

        // Quick Help & Indicator Legend modal
        show_help_dialog(ctx, &mut self.help_dialog_open);

        // Local CSV / TSV drag-and-drop & modal import
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(file) = dropped.into_iter().next() {
            self.csv_dialog.open = true;
            if let Some(path) = file.path {
                self.csv_dialog.scan_file_path(&path);
            } else if let Some(bytes) = file.bytes {
                self.csv_dialog.file_path = file.name;
                self.csv_dialog.loaded_file_text = None;
                self.csv_dialog.pasted_csv = String::from_utf8_lossy(&bytes).into_owned();
                self.csv_dialog.rescan_loaded();
            }
        }
        if let CsvImportDialogAction::Load(imported) =
            show_csv_import_dialog(ctx, &mut self.csv_dialog, &self.active_symbol)
        {
            self.apply_local_csv(*imported);
        }

        // API Paper Order confirmation modal (when Sync Orders to API is checked)
        if let Some(pending) = self.pending_api_order.clone() {
            let endpoint_desc = self
                .config
                .build_url(&self.config.path_paper_order, None)
                .unwrap_or_else(|_| self.config.path_paper_order.clone());
            match show_order_confirm_dialog(ctx, &pending, &endpoint_desc) {
                OrderConfirmAction::None => {}
                OrderConfirmAction::ConfirmLocalAndApi => {
                    self.pending_api_order = None;
                    self.execute_trade(
                        &pending.symbol,
                        pending.side,
                        pending.quantity,
                        pending.price,
                        true,
                    );
                }
                OrderConfirmAction::ExecuteLocalOnly => {
                    self.pending_api_order = None;
                    self.execute_trade(
                        &pending.symbol,
                        pending.side,
                        pending.quantity,
                        pending.price,
                        false,
                    );
                }
                OrderConfirmAction::Cancel => {
                    self.pending_api_order = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_portfolio_buy_and_sell() {
        let mut p = PaperAccount::new(1_000.0);
        p.buy("NVDA", 4, 100.0, 1).unwrap();
        assert_eq!(p.shares_of("NVDA"), 4);
        assert!((p.cash - 600.0).abs() < 1e-9);
        assert!((p.total_equity("NVDA", 125.0) - 1_100.0).abs() < 1e-9);
        assert!((p.symbol_unrealized_pnl("NVDA", 125.0) - 100.0).abs() < 1e-9);

        p.sell("NVDA", 4, 125.0, 2).unwrap();
        assert_eq!(p.shares_of("NVDA"), 0);
        assert!((p.cash - 1_100.0).abs() < 1e-9);
    }

    #[test]
    fn test_support_resistance() {
        let prices = [10.0, 14.0, 9.0, 12.0, 16.0, 11.0];
        assert_eq!(support_resistance(&prices, 4), Some((9.0, 16.0)));
        assert_eq!(support_resistance(&[], 4), None);
    }
}
