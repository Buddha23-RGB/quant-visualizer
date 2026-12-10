use crate::config::{
    ApiProfile, AppConfig, ByoHistoryProvider, DEFAULT_API_PRICING_URL, DEFAULT_API_SETTINGS_URL,
    DEFAULT_API_SIGNUP_URL, DEFAULT_ENV_PATH, DEFAULT_MASSIVE_API_URL,
    DEFAULT_OFFICIAL_API_BASE_URL, DEFAULT_TIINGO_API_URL,
};
use eframe::egui;
use std::path::Path;

/// Editable form state for the in-app Settings tab (covers every `.env.example` field).
#[derive(Debug, Clone)]
pub struct SettingsTabState {
    pub profile: ApiProfile,
    pub official_base_url: String,
    pub allow_insecure_http: bool,
    pub signup_url: String,
    pub settings_url: String,
    pub pricing_url: String,

    pub api_key: String,
    pub api_token: String,
    pub api_username: String,
    pub api_password: String,

    pub byo_history_provider: ByoHistoryProvider,
    pub byo_history_key: String,

    pub path_login: String,
    pub path_screener: String,
    pub path_targets: String,
    pub path_history: String,
    pub path_predict: String,
    pub path_breadth: String,
    pub path_tearsheet: String,
    pub path_portfolio: String,
    pub path_telemetry_sample: String,
    pub path_paper_order: String,

    pub show_secrets: bool,
    pub feedback: Option<(String, bool)>,
}

impl Default for SettingsTabState {
    fn default() -> Self {
        let mut s = Self {
            profile: ApiProfile::OfflineMock,
            official_base_url: DEFAULT_OFFICIAL_API_BASE_URL.to_string(),
            allow_insecure_http: false,
            signup_url: DEFAULT_API_SIGNUP_URL.to_string(),
            settings_url: DEFAULT_API_SETTINGS_URL.to_string(),
            pricing_url: DEFAULT_API_PRICING_URL.to_string(),
            api_key: String::new(),
            api_token: String::new(),
            api_username: String::new(),
            api_password: String::new(),
            byo_history_provider: ByoHistoryProvider::None,
            byo_history_key: String::new(),
            path_login: String::new(),
            path_screener: String::new(),
            path_targets: String::new(),
            path_history: String::new(),
            path_predict: String::new(),
            path_breadth: String::new(),
            path_tearsheet: String::new(),
            path_portfolio: String::new(),
            path_telemetry_sample: String::new(),
            path_paper_order: String::new(),
            show_secrets: false,
            feedback: None,
        };
        s.sync_from_config(&AppConfig::default());
        s
    }
}

impl SettingsTabState {
    pub fn sync_from_config(&mut self, cfg: &AppConfig) {
        self.profile = cfg.profile;
        self.official_base_url = cfg.official_base_url.clone();
        self.allow_insecure_http = cfg.allow_insecure_http;
        self.signup_url = cfg.signup_url.clone();
        self.settings_url = cfg.settings_url.clone();
        self.pricing_url = cfg.pricing_url.clone();
        self.api_key = cfg.api_key.clone().unwrap_or_default();
        self.api_token = cfg.api_token.clone().unwrap_or_default();
        self.api_username = cfg.api_username.clone().unwrap_or_default();
        self.api_password = cfg.api_password.clone().unwrap_or_default();
        self.byo_history_provider = cfg.byo_history_provider;
        self.byo_history_key = cfg.byo_history_key.clone().unwrap_or_default();
        self.path_login = cfg.path_login.clone();
        self.path_screener = cfg.path_screener.clone();
        self.path_targets = cfg.path_targets.clone();
        self.path_history = cfg.path_history.clone();
        self.path_predict = cfg.path_predict.clone();
        self.path_breadth = cfg.path_breadth.clone();
        self.path_tearsheet = cfg.path_tearsheet.clone();
        self.path_portfolio = cfg.path_portfolio.clone();
        self.path_telemetry_sample = cfg.path_telemetry_sample.clone();
        self.path_paper_order = cfg.path_paper_order.clone();
    }

    pub fn reset_advanced_defaults(&mut self) {
        let defaults = AppConfig::default();
        self.signup_url = defaults.signup_url;
        self.settings_url = defaults.settings_url;
        self.pricing_url = defaults.pricing_url;
        self.path_login = defaults.path_login;
        self.path_screener = defaults.path_screener;
        self.path_targets = defaults.path_targets;
        self.path_history = defaults.path_history;
        self.path_predict = defaults.path_predict;
        self.path_breadth = defaults.path_breadth;
        self.path_tearsheet = defaults.path_tearsheet;
        self.path_portfolio = defaults.path_portfolio;
        self.path_telemetry_sample = defaults.path_telemetry_sample;
        self.path_paper_order = defaults.path_paper_order;
    }

    pub fn clear_credentials(&mut self) {
        self.api_key.clear();
        self.api_token.clear();
        self.api_username.clear();
        self.api_password.clear();
        self.byo_history_provider = ByoHistoryProvider::None;
        self.byo_history_key.clear();
    }

    /// Builds an `AppConfig` snapshot from the current form values, preserving
    /// extended route paths from `base_cfg`.
    pub fn build_config(&self, base_cfg: &AppConfig) -> AppConfig {
        let clean = |s: &str| -> Option<String> {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };
        let url_or = |s: &str, fallback: &str| -> String {
            let trimmed = s.trim().trim_end_matches('/');
            if trimmed.is_empty() {
                fallback.to_string()
            } else {
                trimmed.to_string()
            }
        };
        let path_or = |s: &str, fallback: &str| -> String {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                fallback.to_string()
            } else {
                trimmed.to_string()
            }
        };

        let defaults = AppConfig::default();
        let mut next = base_cfg.clone();
        next.profile = self.profile;
        next.official_base_url = url_or(&self.official_base_url, DEFAULT_OFFICIAL_API_BASE_URL);
        next.allow_insecure_http = self.allow_insecure_http;
        next.api_base_url = match self.profile {
            ApiProfile::OfflineMock => None,
            ApiProfile::Official => Some(next.official_base_url.clone()),
        };
        next.signup_url = url_or(&self.signup_url, DEFAULT_API_SIGNUP_URL);
        next.settings_url = url_or(&self.settings_url, DEFAULT_API_SETTINGS_URL);
        next.pricing_url = url_or(&self.pricing_url, DEFAULT_API_PRICING_URL);

        next.api_key = clean(&self.api_key);
        next.api_token = clean(&self.api_token);
        next.api_username = clean(&self.api_username);
        next.api_password = clean(&self.api_password);

        next.byo_history_provider = self.byo_history_provider;
        next.byo_history_key = if self.byo_history_provider == ByoHistoryProvider::None {
            None
        } else {
            clean(&self.byo_history_key)
        };

        next.path_login = path_or(&self.path_login, &defaults.path_login);
        next.path_screener = path_or(&self.path_screener, &defaults.path_screener);
        next.path_targets = path_or(&self.path_targets, &defaults.path_targets);
        next.path_history = path_or(&self.path_history, &defaults.path_history);
        next.path_predict = path_or(&self.path_predict, &defaults.path_predict);
        next.path_breadth = path_or(&self.path_breadth, &defaults.path_breadth);
        next.path_tearsheet = path_or(&self.path_tearsheet, &defaults.path_tearsheet);
        next.path_portfolio = path_or(&self.path_portfolio, &defaults.path_portfolio);
        next.path_telemetry_sample =
            path_or(&self.path_telemetry_sample, &defaults.path_telemetry_sample);
        next.path_paper_order = self.path_paper_order.trim().to_string();

        next
    }

    pub fn has_custom_advanced(&self) -> bool {
        let d = AppConfig::default();
        self.signup_url.trim().trim_end_matches('/') != d.signup_url
            || self.settings_url.trim().trim_end_matches('/') != d.settings_url
            || self.pricing_url.trim().trim_end_matches('/') != d.pricing_url
            || self.path_login.trim() != d.path_login
            || self.path_screener.trim() != d.path_screener
            || self.path_targets.trim() != d.path_targets
            || self.path_history.trim() != d.path_history
            || self.path_predict.trim() != d.path_predict
            || self.path_breadth.trim() != d.path_breadth
            || self.path_tearsheet.trim() != d.path_tearsheet
            || self.path_portfolio.trim() != d.path_portfolio
            || self.path_telemetry_sample.trim() != d.path_telemetry_sample
            || !self.path_paper_order.trim().is_empty()
    }
}

pub enum SettingsTabAction {
    None,
    ApplyInMemory(Box<AppConfig>),
    SaveToEnvAndApply(Box<AppConfig>),
    ReloadFromEnv,
    ClearCredentials,
}

fn draw_link_row(ui: &mut egui::Ui, label: &str, url: &str, description: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.hyperlink_to(label, url)
            .on_hover_text(format!("Open {url} in your browser"));
        ui.weak("—");
        ui.small(description);
        ui.weak(format!("({url})"));
    });
}

pub fn draw_settings_tab(
    ctx: &egui::Context,
    active_config: &AppConfig,
    state: &mut SettingsTabState,
) -> SettingsTabAction {
    let mut action = SettingsTabAction::None;
    let draft = state.build_config(active_config);
    let has_unsaved_changes = draft != *active_config;

    egui::CentralPanel::default().show(ctx, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.heading("Settings & API Configuration");
            ui.separator();

            let (status_text, status_col) = if active_config.is_online_configured() {
                (
                    "Active: Official API",
                    egui::Color32::from_rgb(80, 220, 120),
                )
            } else {
                (
                    "Active: Offline Mock (0 Network Calls)",
                    egui::Color32::from_rgb(130, 195, 255),
                )
            };
            ui.colored_label(status_col, status_text);

            if active_config.has_auth_credentials() {
                ui.separator();
                ui.colored_label(egui::Color32::from_rgb(80, 220, 120), "API Key ✓");
            }
            if active_config.has_byo_history() {
                ui.separator();
                ui.colored_label(
                    egui::Color32::from_rgb(155, 205, 240),
                    format!("BYO: {}", active_config.byo_history_provider.label()),
                );
            }
            if has_unsaved_changes {
                ui.separator();
                ui.colored_label(
                    egui::Color32::from_rgb(245, 200, 65),
                    "● Unapplied edits",
                );
            }
        });

        ui.small("Configure every .env.example setting directly inside the app — click any onboarding link below, paste your keys, apply strictly in memory, or optionally save to your local gitignored .env file.");

        if let Some((ref msg, is_error)) = state.feedback.clone() {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let col = if is_error {
                    egui::Color32::from_rgb(240, 95, 95)
                } else {
                    egui::Color32::from_rgb(80, 220, 120)
                };
                ui.colored_label(col, msg);
                if ui.small_button("Dismiss").clicked() {
                    state.feedback = None;
                }
            });
        }

        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt("settings_tab_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // -----------------------------------------------------------
                // 1. Clickable Quick Links (all .env.example URLs)
                // -----------------------------------------------------------
                egui::Frame::group(ui.style())
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.strong("1. Quick Links (Get API Keys & Onboarding)");
                        ui.small("Click any link to open it in your default browser — no manual URL copying needed.");
                        ui.add_space(4.0);

                        let signup_url = draft.signup_url.as_str();
                        let settings_url = draft.settings_url.as_str();
                        let pricing_url = draft.pricing_url.as_str();
                        let api_url = draft.official_base_url.as_str();

                        draw_link_row(
                            ui,
                            "Free Account Sign Up ->",
                            signup_url,
                            "Create a free account (includes 25 calls/day, 14-day trial key)",
                        );
                        draw_link_row(
                            ui,
                            "Get / Rotate qi_... API Key ->",
                            settings_url,
                            "Copy or rotate your QuantInvests X-API-KEY",
                        );
                        draw_link_row(
                            ui,
                            "Plans & Free Trial Quotas ->",
                            pricing_url,
                            "Compare Free Trial and paid Data API tiers",
                        );
                        draw_link_row(
                            ui,
                            "Official Data API Base ->",
                            api_url,
                            "QuantInvests REST API endpoint",
                        );
                        draw_link_row(
                            ui,
                            "Get Tiingo BYO Token ->",
                            DEFAULT_TIINGO_API_URL,
                            "Optional third-party daily OHLCV bars (Free: 500 sym/mo, 30y EOD)",
                        );
                        draw_link_row(
                            ui,
                            "Get Massive / Polygon BYO Key ->",
                            DEFAULT_MASSIVE_API_URL,
                            "Optional third-party daily OHLCV bars (Free: 5 req/min)",
                        );
                    });

                ui.add_space(8.0);

                // -----------------------------------------------------------
                // 2. Backend Profile & API Base URL
                // -----------------------------------------------------------
                egui::Frame::group(ui.style())
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.strong("2. Backend Profile & Connection (QUANT_API_PROFILE / QUANT_API_BASE_URL)");
                        ui.add_space(4.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Backend Profile:");
                            ui.selectable_value(
                                &mut state.profile,
                                ApiProfile::OfflineMock,
                                "Offline Mock (Default — 0 Network Calls)",
                            );
                            ui.selectable_value(
                                &mut state.profile,
                                ApiProfile::Official,
                                "Official API / Custom REST",
                            );
                        });
                        ui.add_space(4.0);

                        egui::Grid::new("settings_connection_grid")
                            .num_columns(2)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                ui.label("API Base URL:");
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut state.official_base_url)
                                            .desired_width(360.0)
                                            .hint_text(DEFAULT_OFFICIAL_API_BASE_URL),
                                    );
                                    if state.official_base_url.trim().trim_end_matches('/')
                                        != DEFAULT_OFFICIAL_API_BASE_URL
                                        && ui.small_button("Reset Default").clicked()
                                    {
                                        state.official_base_url =
                                            DEFAULT_OFFICIAL_API_BASE_URL.to_string();
                                    }
                                });
                                ui.end_row();
                            });

                        if state
                            .official_base_url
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
                                "Allow insecure http:// (local dev only — sends credentials in plaintext)",
                            );
                        }
                    });

                ui.add_space(8.0);

                // -----------------------------------------------------------
                // 3. Official API Key & Optional Account Auth
                // -----------------------------------------------------------
                egui::Frame::group(ui.style())
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong("3. Official API Key & Optional Account Auth");
                            ui.separator();
                            ui.checkbox(&mut state.show_secrets, "Show secrets");
                        });
                        ui.small("Paste your qi_... key from your QuantInvests account settings. Username/Password/Bearer JWT are optional for custom/self-hosted servers.");
                        ui.add_space(4.0);

                        let mask = !state.show_secrets;
                        egui::Grid::new("settings_auth_grid")
                            .num_columns(2)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                ui.label("QUANT_API_KEY (X-API-KEY):");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.api_key)
                                        .password(mask)
                                        .desired_width(360.0)
                                        .hint_text("qi_..."),
                                );
                                ui.end_row();

                                ui.label("QUANT_API_TOKEN (Bearer JWT):");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.api_token)
                                        .password(mask)
                                        .desired_width(360.0)
                                        .hint_text("Optional — leave blank if using X-API-KEY"),
                                );
                                ui.end_row();

                                ui.label("QUANT_API_USERNAME:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.api_username)
                                        .desired_width(360.0)
                                        .hint_text("Optional account username"),
                                );
                                ui.end_row();

                                ui.label("QUANT_API_PASSWORD:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.api_password)
                                        .password(mask)
                                        .desired_width(360.0)
                                        .hint_text("Optional account password"),
                                );
                                ui.end_row();
                            });

                        if state.profile == ApiProfile::OfflineMock
                            && (!state.api_key.trim().is_empty()
                                || !state.api_token.trim().is_empty())
                        {
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(
                                    egui::Color32::from_rgb(245, 200, 65),
                                    "Profile is currently Offline Mock — switch to Official API to use your key:",
                                );
                                if ui.small_button("Select Official API").clicked() {
                                    state.profile = ApiProfile::Official;
                                }
                            });
                        }
                    });

                ui.add_space(8.0);

                // -----------------------------------------------------------
                // 4. Optional BYO Historical OHLCV Feed (0 QuantInvests Calls)
                // -----------------------------------------------------------
                egui::Frame::group(ui.style())
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.strong(
                            "4. Optional BYO Historical OHLCV Feed (0 QuantInvests Calls)",
                        );
                        ui.small("Fetch raw daily OHLCV bars directly from your own third-party key (45-min local EOD cache; subject to your vendor's personal-use terms). Connect Official API for proprietary CI & Multiplier.");
                        ui.add_space(4.0);

                        let mask = !state.show_secrets;
                        egui::Grid::new("settings_byo_grid")
                            .num_columns(2)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                ui.label("QUANT_BYO_HISTORY_PROVIDER:");
                                ui.horizontal_wrapped(|ui| {
                                    egui::ComboBox::from_id_salt("settings_byo_provider_combo")
                                        .selected_text(state.byo_history_provider.label())
                                        .width(280.0)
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
                                    match state.byo_history_provider {
                                        ByoHistoryProvider::Tiingo => {
                                            ui.hyperlink_to(
                                                "Get Tiingo Token ->",
                                                DEFAULT_TIINGO_API_URL,
                                            );
                                        }
                                        ByoHistoryProvider::Massive => {
                                            ui.hyperlink_to(
                                                "Get Massive Key ->",
                                                DEFAULT_MASSIVE_API_URL,
                                            );
                                        }
                                        ByoHistoryProvider::None => {}
                                    }
                                });
                                ui.end_row();

                                ui.label("QUANT_BYO_HISTORY_KEY:");
                                ui.add_enabled(
                                    state.byo_history_provider != ByoHistoryProvider::None,
                                    egui::TextEdit::singleline(&mut state.byo_history_key)
                                        .password(mask)
                                        .desired_width(360.0)
                                        .hint_text("Paste your Tiingo or Massive / Polygon API key"),
                                );
                                ui.end_row();
                            });
                    });

                ui.add_space(8.0);

                // -----------------------------------------------------------
                // 5. Advanced: Portal URLs & Route Path Overrides
                // -----------------------------------------------------------
                egui::Frame::group(ui.style())
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        let has_custom = state.has_custom_advanced();
                        let header = if has_custom {
                            "5. Advanced: Portal URLs & Route Path Overrides (Customized)"
                        } else {
                            "5. Advanced: Portal URLs & Route Path Overrides (Defaults)"
                        };
                        egui::CollapsingHeader::new(header)
                            .id_salt("settings_advanced_routes")
                            .default_open(has_custom)
                            .show(ui, |ui| {
                                ui.small("Only needed if connecting to a self-hosted or custom REST gateway.");
                                ui.add_space(4.0);

                                egui::Grid::new("settings_advanced_grid")
                                    .num_columns(2)
                                    .spacing([12.0, 5.0])
                                    .show(ui, |ui| {
                                        let rows: [(&str, &mut String, &str); 13] = [
                                            (
                                                "QUANT_API_SIGNUP_URL:",
                                                &mut state.signup_url,
                                                DEFAULT_API_SIGNUP_URL,
                                            ),
                                            (
                                                "QUANT_API_SETTINGS_URL:",
                                                &mut state.settings_url,
                                                DEFAULT_API_SETTINGS_URL,
                                            ),
                                            (
                                                "QUANT_API_PRICING_URL:",
                                                &mut state.pricing_url,
                                                DEFAULT_API_PRICING_URL,
                                            ),
                                            (
                                                "QUANT_PATH_LOGIN:",
                                                &mut state.path_login,
                                                "/auth/login",
                                            ),
                                            (
                                                "QUANT_PATH_SCREENER:",
                                                &mut state.path_screener,
                                                "/api/v1/screener/signals",
                                            ),
                                            (
                                                "QUANT_PATH_TARGETS:",
                                                &mut state.path_targets,
                                                "/api/v1/signals/targets",
                                            ),
                                            (
                                                "QUANT_PATH_HISTORY:",
                                                &mut state.path_history,
                                                "/api/v1/data/historical/{symbol}?days_back=90",
                                            ),
                                            (
                                                "QUANT_PATH_PREDICT:",
                                                &mut state.path_predict,
                                                "/api/v1/live/signal/{symbol}",
                                            ),
                                            (
                                                "QUANT_PATH_BREADTH:",
                                                &mut state.path_breadth,
                                                "/api/v1/data/breadth",
                                            ),
                                            (
                                                "QUANT_PATH_TEARSHEET:",
                                                &mut state.path_tearsheet,
                                                "/api/v1/portfolio/tearsheet",
                                            ),
                                            (
                                                "QUANT_PATH_PORTFOLIO:",
                                                &mut state.path_portfolio,
                                                "/api/v1/portfolio/tearsheet",
                                            ),
                                            (
                                                "QUANT_PATH_TELEMETRY_SAMPLE:",
                                                &mut state.path_telemetry_sample,
                                                "/api/telemetry/trade-sample",
                                            ),
                                            (
                                                "QUANT_PATH_PAPER_ORDER:",
                                                &mut state.path_paper_order,
                                                "(blank = disabled)",
                                            ),
                                        ];
                                        for (label, field, hint) in rows {
                                            ui.label(label);
                                            ui.add(
                                                egui::TextEdit::singleline(field)
                                                    .desired_width(360.0)
                                                    .hint_text(hint),
                                            );
                                            ui.end_row();
                                        }
                                    });

                                ui.add_space(6.0);
                                if ui.small_button("Reset Advanced Defaults").clicked() {
                                    state.reset_advanced_defaults();
                                }
                            });
                    });

                ui.add_space(8.0);

                // -----------------------------------------------------------
                // 6. Apply, Persist (.env), Copy & Preview
                // -----------------------------------------------------------
                egui::Frame::group(ui.style())
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.strong("6. Apply & Optional .env Persistence");
                        ui.colored_label(
                            egui::Color32::from_rgb(130, 195, 255),
                            "Privacy: 'Apply Settings (In-Memory)' never writes keys to disk. Click 'Save to .env & Apply' only if you explicitly want to persist them in the local gitignored .env file.",
                        );
                        ui.add_space(6.0);

                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .button("Apply Settings (In-Memory)")
                                .on_hover_text(
                                    "Activate these settings strictly in memory for this session (0 disk writes).",
                                )
                                .clicked()
                            {
                                match draft.validate_for_use() {
                                    Ok(()) => {
                                        action = SettingsTabAction::ApplyInMemory(Box::new(draft.clone()));
                                    }
                                    Err(err) => {
                                        state.feedback = Some((err, true));
                                    }
                                }
                            }

                            if ui
                                .button("Save to .env & Apply")
                                .on_hover_text(format!(
                                    "Writes plaintext credentials to local gitignored {} (0600 on Unix) and applies immediately.",
                                    DEFAULT_ENV_PATH
                                ))
                                .clicked()
                            {
                                match draft.validate_for_use() {
                                    Ok(()) => {
                                        action =
                                            SettingsTabAction::SaveToEnvAndApply(Box::new(draft.clone()));
                                    }
                                    Err(err) => {
                                        state.feedback = Some((err, true));
                                    }
                                }
                            }

                            if ui
                                .button("Copy .env Snippet")
                                .on_hover_text(
                                    "Copy the generated .env text (including your entered values) to clipboard.",
                                )
                                .clicked()
                            {
                                ctx.copy_text(draft.to_env_string(false));
                                state.feedback = Some((
                                    "Copied .env snippet to clipboard.".to_string(),
                                    false,
                                ));
                            }

                            let env_exists = Path::new(DEFAULT_ENV_PATH).exists();
                            if ui
                                .add_enabled(env_exists, egui::Button::new("Reload from .env"))
                                .on_hover_text(if env_exists {
                                    "Reload fields from local .env file on disk."
                                } else {
                                    "No local .env file found in workspace directory yet."
                                })
                                .clicked()
                            {
                                action = SettingsTabAction::ReloadFromEnv;
                            }

                            if ui
                                .button("Clear Credentials")
                                .on_hover_text(
                                    "Clear API keys, tokens, username, password, and BYO key in memory.",
                                )
                                .clicked()
                            {
                                state.clear_credentials();
                                action = SettingsTabAction::ClearCredentials;
                            }
                        });

                        ui.add_space(6.0);
                        egui::CollapsingHeader::new("Preview Generated .env")
                            .id_salt("settings_env_preview")
                            .default_open(false)
                            .show(ui, |ui| {
                                ui.small(if state.show_secrets {
                                    "Secrets are visible because 'Show secrets' is enabled."
                                } else {
                                    "Secrets are masked in preview (toggle 'Show secrets' above to inspect raw values)."
                                });
                                let mut preview_text = draft.to_env_string(!state.show_secrets);
                                ui.add(
                                    egui::TextEdit::multiline(&mut preview_text)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(12)
                                        .code_editor()
                                        .interactive(false),
                                );
                            });
                    });
            });
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_tab_state_sync_and_build_roundtrip() {
        let cfg = AppConfig {
            profile: ApiProfile::Official,
            official_base_url: "https://api.example.com".to_string(),
            api_base_url: Some("https://api.example.com".to_string()),
            api_key: Some("qi_demo_key_12345".to_string()),
            byo_history_provider: ByoHistoryProvider::Massive,
            byo_history_key: Some("massive_key_999".to_string()),
            path_screener: "/v2/screener".to_string(),
            ..Default::default()
        };

        let mut state = SettingsTabState::default();
        state.sync_from_config(&cfg);
        assert!(state.has_custom_advanced());

        let rebuilt = state.build_config(&cfg);
        assert_eq!(rebuilt, cfg);

        state.reset_advanced_defaults();
        assert!(!state.has_custom_advanced());
    }

    #[test]
    fn test_settings_tab_offline_clears_active_base_url_but_preserves_official_url() {
        let base = AppConfig::default();
        let state = SettingsTabState {
            profile: ApiProfile::OfflineMock,
            official_base_url: "https://custom.quantinvests.com/".to_string(),
            api_key: "  qi_saved_key  ".to_string(),
            ..Default::default()
        };

        let built = state.build_config(&base);
        assert_eq!(built.profile, ApiProfile::OfflineMock);
        assert!(built.api_base_url.is_none());
        assert_eq!(built.official_base_url, "https://custom.quantinvests.com");
        assert_eq!(built.api_key.as_deref(), Some("qi_saved_key"));
    }
}
