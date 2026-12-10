use crate::config::{
    ApiProfile, AppConfig, ByoHistoryProvider, DEFAULT_MASSIVE_API_URL, DEFAULT_TIINGO_API_URL,
    validate_api_base_url,
};
use crate::csv_import::{
    CsvImportOptions, CsvImportResult, MAX_CSV_FILE_BYTES, infer_symbol_from_path, parse_ohlcv_csv,
};
use crate::models::SignalDirection;
use crate::paper_account::OrderPreview;
use eframe::egui;
use std::fs;
use std::path::Path;

/// Pending order awaiting explicit user confirmation before committing locally
/// (and optionally syncing to a REST API).
#[derive(Debug, Clone)]
pub struct PendingApiOrder {
    pub symbol: String,
    pub side: SignalDirection,
    pub quantity: u32,
    pub price: f64,
    pub sync_to_api: bool,
    pub preview: OrderPreview,
}

/// Editable in-memory fields for the API Connection & Key settings dialog.
#[derive(Debug, Clone, Default)]
pub struct LoginDialogState {
    pub open: bool,
    pub official_url: String,
    pub allow_insecure_http: bool,
    pub error: Option<String>,
    pub username: String,
    pub password: String,
    pub bearer_token: String,
    pub api_key: String,
    pub byo_history_provider: ByoHistoryProvider,
    pub byo_history_key: String,
}

impl LoginDialogState {
    pub fn sync_from_config(&mut self, cfg: &AppConfig) {
        self.official_url = cfg.official_base_url.clone();
        self.allow_insecure_http = cfg.allow_insecure_http;
        self.error = None;
        self.username = cfg.api_username.clone().unwrap_or_default();
        self.password = cfg.api_password.clone().unwrap_or_default();
        self.bearer_token = cfg.api_token.clone().unwrap_or_default();
        self.api_key = cfg.api_key.clone().unwrap_or_default();
        self.byo_history_provider = cfg.byo_history_provider;
        self.byo_history_key = cfg.byo_history_key.clone().unwrap_or_default();
    }
}

pub enum LoginDialogAction {
    None,
    Apply {
        official_url: String,
        allow_insecure_http: bool,
        username: Option<String>,
        password: Option<String>,
        bearer_token: Option<String>,
        api_key: Option<String>,
        byo_history_provider: ByoHistoryProvider,
        byo_history_key: Option<String>,
        connect_official: bool,
    },
    ClearCredentials,
    OpenFullSettings,
}

pub enum OrderConfirmAction {
    None,
    ConfirmLocalAndApi,
    ExecuteLocalOnly,
    Cancel,
}

#[derive(Debug, Clone)]
pub struct CsvImportDialogState {
    pub open: bool,
    pub file_path: String,
    pub symbol_override: String,
    pub pasted_csv: String,
    pub adjust_splits: bool,
    pub loaded_file_text: Option<String>,
    pub preview: Option<Result<CsvImportResult, String>>,
}

impl Default for CsvImportDialogState {
    fn default() -> Self {
        Self {
            open: false,
            file_path: String::new(),
            symbol_override: String::new(),
            pasted_csv: String::new(),
            adjust_splits: true,
            loaded_file_text: None,
            preview: None,
        }
    }
}

impl CsvImportDialogState {
    fn options(&self) -> CsvImportOptions {
        let hint = self.symbol_override.trim();
        let file_hint = if hint.is_empty() && !self.file_path.trim().is_empty() {
            infer_symbol_from_path(Path::new(self.file_path.trim()))
        } else {
            None
        };
        CsvImportOptions {
            adjust_splits_using_adj_close: self.adjust_splits,
            symbol_hint: if !hint.is_empty() {
                Some(hint.to_ascii_uppercase())
            } else {
                file_hint
            },
        }
    }

    pub fn scan_file_path(&mut self, path: &Path) {
        self.file_path = path.display().to_string();
        if self.symbol_override.trim().is_empty()
            && let Some(sym) = infer_symbol_from_path(path)
        {
            self.symbol_override = sym;
        }
        match fs::metadata(path) {
            Ok(meta) if meta.len() > MAX_CSV_FILE_BYTES => {
                self.loaded_file_text = None;
                self.preview = Some(Err(format!(
                    "File {} exceeds maximum allowed CSV size ({} MiB)",
                    path.display(),
                    MAX_CSV_FILE_BYTES / (1024 * 1024)
                )));
                return;
            }
            Err(err) => {
                self.loaded_file_text = None;
                self.preview = Some(Err(format!("Failed to inspect {}: {err}", path.display())));
                return;
            }
            Ok(_) => {}
        }
        match fs::read_to_string(path) {
            Ok(text) => {
                self.loaded_file_text = Some(text);
                self.pasted_csv.clear();
                self.rescan_loaded();
            }
            Err(err) => {
                self.loaded_file_text = None;
                self.preview = Some(Err(format!("Failed to read {}: {err}", path.display())));
            }
        }
    }

    pub fn rescan_loaded(&mut self) {
        let opts = self.options();
        if !self.pasted_csv.trim().is_empty() {
            self.preview = Some(parse_ohlcv_csv(&self.pasted_csv, &opts));
        } else if let Some(ref text) = self.loaded_file_text {
            self.preview = Some(parse_ohlcv_csv(text, &opts));
        } else if !self.file_path.trim().is_empty() {
            let p = Path::new(self.file_path.trim()).to_path_buf();
            self.scan_file_path(&p);
        }
    }
}

pub enum CsvImportDialogAction {
    None,
    Load(Box<CsvImportResult>),
}

pub fn show_login_dialog(
    ctx: &egui::Context,
    profile: ApiProfile,
    signup_url: &str,
    settings_url: &str,
    pricing_url: &str,
    state: &mut LoginDialogState,
) -> LoginDialogAction {
    if !state.open {
        return LoginDialogAction::None;
    }

    let mut action = LoginDialogAction::None;
    let mut keep_open = state.open;

    egui::Window::new("API Key & Connection (In-Memory)")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .default_width(470.0)
        .show(ctx, |ui| {
            ui.small(format!("Active Profile: {}", profile.label()));
            ui.colored_label(
                egui::Color32::from_rgb(130, 195, 255),
                "Credentials stay strictly in memory for this session and are never written to disk.",
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("API Keys:");
                ui.hyperlink_to("Free Sign Up ->", signup_url)
                    .on_hover_text(format!("Create a free account at {signup_url}"));
                ui.separator();
                ui.hyperlink_to("Get / Rotate Key ->", settings_url)
                    .on_hover_text(format!("Copy or rotate your qi_... key at {settings_url}"));
                ui.separator();
                ui.hyperlink_to("Plans & Quotas ->", pricing_url)
                    .on_hover_text(format!("View Free Trial (25/day) & paid tiers at {pricing_url}"));
            });
            ui.small("Free registered accounts include a self-serve qi_... trial key (25 calls/day, 14-day history, top 5 targets). Live feeds use public EOD closing market data; educational & research use only.");
            ui.separator();

            egui::Grid::new("api_login_grid")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label("API Base URL:");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.official_url)
                            .desired_width(275.0)
                            .hint_text("https://quant-api.quantinvests.com (or custom URL)"),
                    );
                    ui.end_row();

                    ui.label("X-API-KEY:");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.api_key)
                            .password(true)
                            .desired_width(260.0)
                            .hint_text("Paste your QuantInvests API key (qi_...)"),
                    );
                    ui.end_row();

                    ui.label("Username (optional):");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.username)
                            .desired_width(260.0)
                            .hint_text("Optional account username"),
                    );
                    ui.end_row();

                    ui.label("Password (optional):");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.password)
                            .password(true)
                            .desired_width(260.0),
                    );
                    ui.end_row();

                    ui.label("Bearer JWT (optional):");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.bearer_token)
                            .password(true)
                            .desired_width(260.0)
                            .hint_text("Leave blank to fetch via login"),
                    );
                    ui.end_row();
                });

            ui.separator();
            ui.strong("BYO Historical OHLCV Key (Optional — 0 QuantInvests Calls)");
            ui.small("Fetch raw daily OHLCV bars directly with your own third-party key (45m EOD cache; subject to your provider's personal-use terms). Connect Official API for CI & Multiplier.");
            ui.horizontal_wrapped(|ui| {
                ui.label("BYO Keys:");
                ui.hyperlink_to("Get Tiingo Token ->", DEFAULT_TIINGO_API_URL)
                    .on_hover_text(format!("Get a free Tiingo API token at {DEFAULT_TIINGO_API_URL}"));
                ui.separator();
                ui.hyperlink_to("Get Massive / Polygon Key ->", DEFAULT_MASSIVE_API_URL)
                    .on_hover_text(format!("Get a Massive / Polygon.io key at {DEFAULT_MASSIVE_API_URL}"));
            });
            egui::Grid::new("byo_history_grid")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label("History Provider:");
                    egui::ComboBox::from_id_salt("byo_history_provider_combo")
                        .selected_text(state.byo_history_provider.label())
                        .width(260.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut state.byo_history_provider,
                                ByoHistoryProvider::None,
                                ByoHistoryProvider::None.label(),
                            );
                            ui.selectable_value(
                                &mut state.byo_history_provider,
                                ByoHistoryProvider::Tiingo,
                                "Tiingo (Free: 500 sym/mo, 30y EOD)",
                            );
                            ui.selectable_value(
                                &mut state.byo_history_provider,
                                ByoHistoryProvider::Massive,
                                "Massive / Polygon.io (Free: 5 req/min)",
                            );
                        });
                    ui.end_row();

                    ui.label("BYO History Key:");
                    ui.add_enabled(
                        state.byo_history_provider != ByoHistoryProvider::None,
                        egui::TextEdit::singleline(&mut state.byo_history_key)
                            .password(true)
                            .desired_width(260.0)
                            .hint_text("Paste your Tiingo or Massive/Polygon API key"),
                    );
                    ui.end_row();
                });

            if state
                .official_url
                .trim()
                .to_ascii_lowercase()
                .starts_with("http://")
            {
                ui.add_space(4.0);
                ui.colored_label(
                    egui::Color32::from_rgb(245, 200, 65),
                    "Plaintext http:// is blocked by default to protect credentials; use https:// for production keys.",
                );
                ui.checkbox(
                    &mut state.allow_insecure_http,
                    "Allow insecure http:// (local development only — sends credentials in plaintext)",
                );
            }
            if let Some(ref err) = state.error {
                ui.add_space(4.0);
                ui.colored_label(egui::Color32::from_rgb(240, 95, 95), err);
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let apply_label = if profile == ApiProfile::OfflineMock {
                    "Apply & Connect Official API"
                } else {
                    "Apply & Reconnect"
                };
                if ui.button(apply_label).clicked() {
                    let clean = |s: &str| {
                        let t = s.trim();
                        if t.is_empty() {
                            None
                        } else {
                            Some(t.to_string())
                        }
                    };
                    let api_key = clean(&state.api_key);
                    let bearer_token = clean(&state.bearer_token);
                    let username = clean(&state.username);
                    let password = clean(&state.password);
                    let byo_history_key = clean(&state.byo_history_key);
                    let has_creds = api_key.is_some()
                        || bearer_token.is_some()
                        || (username.is_some() && password.is_some());
                    let has_byo = state.byo_history_provider != ByoHistoryProvider::None
                        && byo_history_key.is_some();
                    let connect_official = profile == ApiProfile::OfflineMock
                        && (has_creds || (!has_byo && !state.official_url.trim().is_empty()));
                    let trimmed_url = state.official_url.trim().trim_end_matches('/').to_string();
                    let url_validation = if !trimmed_url.is_empty()
                        && (profile == ApiProfile::Official || connect_official)
                    {
                        validate_api_base_url(&trimmed_url, state.allow_insecure_http)
                    } else {
                        Ok(trimmed_url.clone())
                    };
                    match url_validation {
                        Ok(valid_url) => {
                            state.error = None;
                            action = LoginDialogAction::Apply {
                                official_url: valid_url,
                                allow_insecure_http: state.allow_insecure_http,
                                username,
                                password,
                                bearer_token,
                                api_key,
                                byo_history_provider: state.byo_history_provider,
                                byo_history_key,
                                connect_official,
                            };
                        }
                        Err(err) => {
                            state.error = Some(err);
                        }
                    }
                }
                if ui.button("Clear Credentials").clicked() {
                    state.username.clear();
                    state.password.clear();
                    state.bearer_token.clear();
                    state.api_key.clear();
                    state.byo_history_provider = ByoHistoryProvider::None;
                    state.byo_history_key.clear();
                    action = LoginDialogAction::ClearCredentials;
                }
                if ui
                    .button("Full Settings Tab ->")
                    .on_hover_text(
                        "Open the full Settings tab to edit all .env.example fields, route overrides, or save/copy .env",
                    )
                    .clicked()
                {
                    action = LoginDialogAction::OpenFullSettings;
                }
            });
        });

    if !matches!(action, LoginDialogAction::None) {
        keep_open = false;
    }
    state.open = keep_open;
    action
}

fn format_position_label(shares: i64, avg_cost: f64) -> String {
    if shares > 0 {
        format!("LONG {shares} sh @ ${avg_cost:.4}")
    } else if shares < 0 {
        format!("SHORT {} sh @ ${avg_cost:.4}", shares.unsigned_abs())
    } else {
        "FLAT (0 sh)".to_string()
    }
}

pub fn show_order_confirm_dialog(
    ctx: &egui::Context,
    pending: &PendingApiOrder,
    endpoint_desc: &str,
) -> OrderConfirmAction {
    let mut action = OrderConfirmAction::None;
    let p = &pending.preview;
    let title = if pending.sync_to_api {
        "Confirm Verified Execution & API Sync"
    } else {
        "Confirm Verified Paper Execution"
    };

    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            let action_color = match p.action.as_str() {
                "BUY" | "COVER" | "COVER/BUY" => egui::Color32::from_rgb(80, 220, 120),
                _ => egui::Color32::from_rgb(245, 165, 75),
            };
            ui.horizontal(|ui| {
                ui.colored_label(
                    action_color,
                    egui::RichText::new(&p.action).strong().size(15.0),
                );
                ui.strong(format!("{} {} @ ${:.4}", p.qty, p.symbol, p.price));
            });
            ui.separator();

            egui::Grid::new("order_confirm_preview_grid")
                .num_columns(2)
                .spacing([14.0, 4.0])
                .show(ui, |ui| {
                    ui.label("Notional (Qty × Price):");
                    ui.strong(format!("${:.2}", p.notional));
                    ui.end_row();

                    ui.label("Cash Impact:");
                    let cash_col = if p.cash_delta >= 0.0 {
                        egui::Color32::from_rgb(80, 220, 120)
                    } else {
                        egui::Color32::from_rgb(245, 185, 80)
                    };
                    ui.colored_label(
                        cash_col,
                        format!(
                            "${:.2} → ${:.2} ({:+.2})",
                            p.cash_before, p.cash_after, p.cash_delta
                        ),
                    );
                    ui.end_row();

                    ui.label("Position Before:");
                    ui.label(format_position_label(p.shares_before, p.avg_cost_before));
                    ui.end_row();

                    ui.label("Position After:");
                    ui.strong(format_position_label(p.shares_after, p.avg_cost_after));
                    ui.end_row();

                    ui.label("Realized P&L:");
                    if p.realized_pnl.abs() > 1e-6 {
                        let pnl_col = if p.realized_pnl >= 0.0 {
                            egui::Color32::from_rgb(80, 220, 120)
                        } else {
                            egui::Color32::from_rgb(240, 90, 90)
                        };
                        ui.colored_label(pnl_col, format!("${:+.2}", p.realized_pnl));
                    } else {
                        ui.label("$0.00 (opening / adding)");
                    }
                    ui.end_row();

                    ui.label("Total Equity:");
                    ui.label(format!("${:.2} → ${:.2}", p.equity_before, p.equity_after));
                    ui.end_row();

                    ui.label("Double-Entry Audit:");
                    if p.audit_ok {
                        ui.colored_label(
                            egui::Color32::from_rgb(80, 220, 120),
                            format!("Verified ✓ (Δ${:.4})", p.audit_discrepancy),
                        );
                    } else {
                        ui.colored_label(
                            egui::Color32::from_rgb(240, 90, 90),
                            format!("AUDIT FAILED (Δ${:.4})", p.audit_discrepancy),
                        );
                    }
                    ui.end_row();
                });

            if pending.sync_to_api {
                ui.add_space(4.0);
                ui.small(format!("Target API Endpoint: {endpoint_desc}"));
            }

            ui.separator();
            ui.horizontal(|ui| {
                if pending.sync_to_api {
                    if ui
                        .add_enabled(p.audit_ok, egui::Button::new("Confirm & Sync to API"))
                        .clicked()
                    {
                        action = OrderConfirmAction::ConfirmLocalAndApi;
                    }
                    if ui
                        .add_enabled(p.audit_ok, egui::Button::new("Execute Local Only"))
                        .clicked()
                    {
                        action = OrderConfirmAction::ExecuteLocalOnly;
                    }
                } else if ui
                    .add_enabled(p.audit_ok, egui::Button::new("Confirm Execution"))
                    .clicked()
                {
                    action = OrderConfirmAction::ExecuteLocalOnly;
                }
                if ui.button("Cancel").clicked() {
                    action = OrderConfirmAction::Cancel;
                }
            });
        });

    action
}

pub fn show_help_dialog(ctx: &egui::Context, open: &mut bool) {
    if !*open {
        return;
    }

    egui::Window::new("Quick Help & Indicator Legend")
        .open(open)
        .resizable(true)
        .default_width(520.0)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
                ui.strong("1. Price Chart, Trend Fill & CI ±20 Thresholds");
                ui.label("• Trend Fill: Green = BULLISH, Yellow = CONGESTED, Red = BEARISH.");
                ui.label("• CI Value Subplot: Horizontal lines mark +20 (Bullish) and -20 (Bearish); between -20 and +20 is the Congested middle zone.");
                ui.label("• Multiplier (-8 to +8) & Mult Sig (±1): Purple line shows composite Multiplier (-8..+8); Amber line & ^ / v markers show the separate Mult Sig (+1 / -1) direction.");
                ui.add_space(6.0);

                ui.strong("2. Custom Order Ticket, Cash Funding & Multi-Symbol Account");
                ui.label("• Use the Order Ticket to enter any quantity or click quick-size presets (1% Risk, 10, 25%, 50%, Max affordable).");
                ui.label("• Your local paper account holds multiple symbols simultaneously and can be saved/loaded via .paper_account.json.");
                ui.label("• Use Deposit / Withdraw (+5k, +10k, or custom) to adjust paper cash without wiping open positions.");
                ui.label("• When 'Sync Orders to API' is checked, a confirmation guard protects against accidental API order posts.");
                ui.add_space(6.0);

                ui.strong("3. Quick Symbol Jump, Local CSV Import & Screener");
                ui.label("• Type any ticker in the Simulator top-bar Jump box (e.g., TSLA, MSFT, AMZN) and press Enter/Go to load 250-bar Historical Replay + Symbol Intel.");
                ui.label("• Local CSV (Zero API Pings): Drag & drop any OHLCV .csv file onto the window or click 'Load CSV' in Simulator to structurally audit and replay your own dataset offline.");
                ui.label("• Click any ticker in Screener or Portfolio to jump straight into Simulator Historical Replay.");
                ui.add_space(6.0);

                ui.strong("4. Official API, Settings Tab, API Keys & Offline Mode");
                ui.label("• Offline Mock mode makes zero outbound network calls and runs 100% locally.");
                ui.label("• Open the 'Settings' tab to click all onboarding/API-key links directly, fill out every .env.example field, apply strictly in memory, or optionally save/copy a local gitignored .env file.");
                ui.label("• Top-right selector switches live between Official API (https://quant-api.quantinvests.com) and built-in Offline Mock, and 'API Key / Login' opens a quick in-memory dialog.");
                ui.add_space(6.0);

                ui.strong("5. Learning Companion Agent, Trade Training Log & Quant Lab");
                ui.label("• Companion Agent: Online Q-learner observing (Trend, CI ±20 bucket, Multiplier sign, Position). Save/load via .companion_memory.json.");
                ui.label("• Trade Training Log: Every executed trade is automatically appended to .trade_training_log.jsonl with full market features (Trend, CI, Multiplier, Mult Sig, SMA, ATR, Support/Resistance, RSI, Companion/API signals) and Realized P&L. Use 'Export CSV' (.trade_training_log.csv) for external ML/RL training or 'Train Companion' to replay into the Q-table.");
                ui.label("• Quant Lab: Explore Macro & Breadth waves, VaR Monte Carlo, Efficient Frontier, Fama-French 5-Factor, Kelly sizing, Multi-Window Sweep, L2 Orderbook Depth, and IV Smile.");
                ui.add_space(6.0);

                ui.strong("6. Educational & Simulation Disclaimer");
                ui.label("• quant-visualizer is strictly for educational, quantitative research, and local paper-simulation purposes — nothing in this app constitutes investment, financial, or trading advice, and it does not execute live brokerage orders.");
                ui.label("• Built-in Offline Mock data is synthetic. Official API signals and historical series (May/June 2025+) are derived nightly post-close from public end-of-day (EOD) closing prices; intraday previews are display-only.");
                ui.add_space(6.0);

                ui.strong("7. QuantInvests Web App Reference Links");
                ui.label("Open the companion QuantInvests web platform in your browser:");
                ui.horizontal_wrapped(|ui| {
                    ui.hyperlink_to("Dashboard", "https://app.quantinvests.com/");
                    ui.label("·");
                    ui.hyperlink_to("Signal Screener", "https://app.quantinvests.com/screener");
                    ui.label("·");
                    ui.hyperlink_to("NYSE Breadth", "https://app.quantinvests.com/breadth");
                    ui.label("·");
                    ui.hyperlink_to("Daily Recaps", "https://app.quantinvests.com/recap");
                    ui.label("·");
                    ui.hyperlink_to("AI Companion", "https://app.quantinvests.com/companion");
                    ui.label("·");
                    ui.hyperlink_to("Neural Chat", "https://app.quantinvests.com/chat");
                    ui.label("·");
                    ui.hyperlink_to("Downloads & API Key", "https://app.quantinvests.com/downloads");
                    ui.label("·");
                    ui.hyperlink_to("Data API Plans", "https://app.quantinvests.com/pricing#data-api");
                    ui.label("·");
                    ui.hyperlink_to("Disclaimer", "https://app.quantinvests.com/disclaimer");
                });
            });
        });
}

pub fn show_csv_import_dialog(
    ctx: &egui::Context,
    state: &mut CsvImportDialogState,
    default_symbol: &str,
) -> CsvImportDialogAction {
    if !state.open {
        return CsvImportDialogAction::None;
    }

    let mut action = CsvImportDialogAction::None;
    let mut is_open = state.open;
    let mut close_clicked = false;

    egui::Window::new("Load Local Historical CSV (0 API Calls)")
        .open(&mut is_open)
        .resizable(true)
        .default_width(560.0)
        .show(ctx, |ui| {
            ui.small(
                "Import any local OHLCV CSV/TSV (or drag & drop a .csv file onto the window). Runs 100% locally with structural & accuracy auditing.",
            );
            ui.add_space(6.0);

            egui::Grid::new("csv_import_form")
                .num_columns(2)
                .spacing([10.0, 6.0])
                .show(ui, |ui| {
                    ui.label("CSV File Path:");
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut state.file_path)
                                .desired_width(320.0)
                                .hint_text("e.g. C:\\data\\NVDA.csv"),
                        );
                        let enter =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ui.button("Scan File").clicked() || enter {
                            let p = Path::new(state.file_path.trim()).to_path_buf();
                            if !p.as_os_str().is_empty() {
                                state.scan_file_path(&p);
                            }
                        }
                    });
                    ui.end_row();

                    ui.label("Symbol Label:");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut state.symbol_override)
                                .desired_width(140.0)
                                .hint_text(default_symbol),
                        );
                        if ui
                            .checkbox(
                                &mut state.adjust_splits,
                                "Split-adjust O/H/L/C proportionally via Adj Close",
                            )
                            .changed()
                        {
                            state.rescan_loaded();
                        }
                    });
                    ui.end_row();
                });

            ui.add_space(4.0);
            egui::CollapsingHeader::new("Or Paste CSV Text Directly")
                .default_open(state.loaded_file_text.is_none() && !state.pasted_csv.is_empty())
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("csv_paste_scroll")
                        .max_height(120.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut state.pasted_csv)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(5)
                                    .code_editor()
                                    .hint_text("Date,Open,High,Low,Close,Volume\n2026-12-01,100,102,99,101,1000000"),
                            );
                        });
                    if ui.small_button("Scan Pasted CSV").clicked() {
                        state.loaded_file_text = None;
                        state.rescan_loaded();
                    }
                });

            ui.separator();
            ui.strong("Structure & Accuracy Audit");
            match &state.preview {
                None => {
                    ui.small("Scan a file or paste CSV data to inspect row quality, splits, gaps, and OHLC bounds.");
                }
                Some(Err(err)) => {
                    ui.colored_label(egui::Color32::from_rgb(240, 95, 95), err);
                }
                Some(Ok(res)) => {
                    let a = &res.audit;
                    let badge_col = if a.is_clean() {
                        egui::Color32::from_rgb(80, 220, 120)
                    } else {
                        egui::Color32::from_rgb(245, 200, 65)
                    };
                    let badge_text = if a.is_clean() {
                        "Structure & Accuracy: Verified ✓"
                    } else {
                        "Structure & Accuracy: Loaded with Warnings (review below)"
                    };
                    ui.colored_label(badge_col, badge_text);

                    let range_txt = a
                        .date_range
                        .as_ref()
                        .map(|(s, e)| format!("{s} -> {e}"))
                        .unwrap_or_else(|| "-".to_string());
                    ui.label(format!(
                        "Valid Bars: {} / {} rows | Range: {} | Delimiter: '{}' | Symbol: {}",
                        a.valid_bars,
                        a.total_data_rows,
                        range_txt,
                        if a.detected_delimiter == '\t' {
                            't'
                        } else {
                            a.detected_delimiter
                        },
                        a.inferred_symbol.as_deref().unwrap_or(default_symbol),
                    ));
                    ui.small(format!(
                        "Order: {} | Skipped: {} | Duplicates: {} | OHLC Fixed: {} | AdjClose Diff Rows: {} ({}) | Signals: {}",
                        if a.was_reversed_order {
                            "Normalized oldest-first"
                        } else {
                            "Oldest-first"
                        },
                        a.skipped_rows,
                        a.duplicate_dates,
                        a.ohlc_anomalies_fixed,
                        a.adj_close_events,
                        if a.adj_close_applied { "scaled" } else { "raw" },
                        if a.has_quant_signals {
                            "Included"
                        } else {
                            "OHLCV-only (local SMA/ATR/Trend)"
                        },
                    ));
                    for warn in &a.warnings {
                        ui.colored_label(
                            egui::Color32::from_rgb(245, 200, 65),
                            format!("• {warn}"),
                        );
                    }
                }
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let can_load = matches!(state.preview, Some(Ok(_)));
                if ui
                    .add_enabled(can_load, egui::Button::new("Load into Historical Replay"))
                    .clicked()
                    && let Some(Ok(res)) = state.preview.clone()
                {
                    action = CsvImportDialogAction::Load(Box::new(res));
                }
                if ui.button("Close").clicked() {
                    close_clicked = true;
                }
            });
        });

    if matches!(action, CsvImportDialogAction::Load(_)) || close_clicked {
        state.open = false;
    } else {
        state.open = is_open;
    }
    action
}
