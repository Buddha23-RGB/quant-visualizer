use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_ENV_PATH: &str = ".env";
pub const DEFAULT_OFFICIAL_API_BASE_URL: &str = "https://quant-api.quantinvests.com";
pub const DEFAULT_PUBLIC_PORTFOLIO_PAGE_PATH: &str = "/api/v1/public/portfolio-page";
pub const DEFAULT_PUBLIC_PIPELINE_MAP_PATH: &str = "/api/v1/public/pipeline-map";
pub const DEFAULT_API_SIGNUP_URL: &str = "https://app.quantinvests.com/welcome";
pub const DEFAULT_API_SETTINGS_URL: &str = "https://app.quantinvests.com/settings";
pub const DEFAULT_API_PRICING_URL: &str = "https://app.quantinvests.com/pricing#data-api";
pub const DEFAULT_TIINGO_API_URL: &str = "https://www.tiingo.com/account/api/token";
pub const DEFAULT_MASSIVE_API_URL: &str = "https://massive.com/dashboard/keys";
pub const DEFAULT_CLIENT_HEADER_VALUE: &str = "quant-visualizer";

/// Validates an API base URL (`https://host[:port][/prefix]`).
///
/// Rejects plaintext `http://` unless `allow_insecure_http` is explicitly enabled,
/// as well as embedded credentials (`user:pass@`), whitespace, control characters,
/// query strings, or fragments.
pub fn validate_api_base_url(raw: &str, allow_insecure_http: bool) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("API base URL cannot be empty".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("API base URL must not contain whitespace or control characters".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = if lower.starts_with("https://") {
        &trimmed[8..]
    } else if lower.starts_with("http://") {
        if !allow_insecure_http {
            return Err(
                "Plaintext http:// is blocked by default to protect API credentials; use https:// or explicitly enable 'Allow insecure http://' (QUANT_ALLOW_INSECURE_HTTP=true) for local dev."
                    .to_string(),
            );
        }
        &trimmed[7..]
    } else {
        return Err(
            "API base URL must start with https:// (or opted-in http:// for local dev)".to_string(),
        );
    };

    if rest.is_empty() || rest.contains('?') || rest.contains('#') {
        return Err("API base URL must contain a valid host without query or fragment".to_string());
    }
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(
            "API base URL must have a valid host and must not embed userinfo (@)".to_string(),
        );
    }

    // Validate host[:port] (supporting IPv6 bracketed hosts like [::1]:8080)
    let (host, port_opt) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some(close_idx) = after_open.find(']') else {
            return Err("API base URL has an unclosed IPv6 host bracket".to_string());
        };
        let host_part = &after_open[..close_idx];
        let rem = &after_open[close_idx + 1..];
        let port = if rem.is_empty() {
            None
        } else if let Some(p) = rem.strip_prefix(':') {
            Some(p)
        } else {
            return Err("API base URL has invalid characters after IPv6 host".to_string());
        };
        (host_part, port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        (h, Some(p))
    } else {
        (authority, None)
    };

    if host.is_empty()
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
    {
        return Err("API base URL contains an invalid host".to_string());
    }
    if let Some(p) = port_opt
        && p.parse::<u16>().ok().filter(|&n| n > 0).is_none()
    {
        return Err("API base URL contains an invalid port number".to_string());
    }

    Ok(trimmed.to_string())
}

/// Validates a relative route path template (must start with `/`, no scheme, no `..`, no control chars).
pub fn validate_route_template(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Route path cannot be empty".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Route path must not contain whitespace or control characters".to_string());
    }
    if trimmed.contains("://") || trimmed.starts_with("//") || trimmed.contains("\\") {
        return Err("Route override must be a relative path, not a full URL".to_string());
    }
    let normalized = if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    };
    let path_only = normalized.split('?').next().unwrap_or(&normalized);
    if path_only.split('/').any(|seg| seg == "..") {
        return Err("Route override must not contain '..' path traversal segments".to_string());
    }
    Ok(normalized)
}

/// Percent-encodes a symbol strictly as a single URL path segment (rejecting traversal/separators).
pub fn encode_path_segment(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return Err("Symbol cannot be empty or a traversal segment".to_string());
    }
    if trimmed.len() > 32
        || trimmed
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | '?' | '#'))
    {
        return Err("Symbol contains invalid URL path characters".to_string());
    }
    let mut out = String::with_capacity(trimmed.len());
    for b in trimmed.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Ok(out)
}

/// Active API backend profile.
///
/// Defaults to `OfflineMock` when no URL is configured (zero outbound network calls).
/// Switching to `Official` connects to `https://quant-api.quantinvests.com` (or a custom URL
/// via `QUANT_API_BASE_URL` or the in-app API Key & Connection dialog).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ApiProfile {
    #[default]
    OfflineMock,
    /// QuantInvests Official REST API (or custom-configured REST endpoint)
    Official,
}

/// Optional Bring-Your-Own-Key (BYO) provider strictly for raw Historical OHLCV bars
/// (0 calls/pings to QuantInvests; subject to the user's chosen vendor terms).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ByoHistoryProvider {
    #[default]
    None,
    Tiingo,
    Massive,
}

impl ByoHistoryProvider {
    pub fn from_str_opt(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "none" | "off" | "disabled" => Some(Self::None),
            "tiingo" => Some(Self::Tiingo),
            "massive" | "polygon" | "polygon.io" => Some(Self::Massive),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Disabled (use active profile)",
            Self::Tiingo => "Tiingo (BYO Key)",
            Self::Massive => "Massive / Polygon.io (BYO Key)",
        }
    }

    pub fn env_value(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Tiingo => "tiingo",
            Self::Massive => "massive",
        }
    }
}

impl ApiProfile {
    pub fn from_str_opt(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "offline" | "mock" | "offline_mock" => Some(Self::OfflineMock),
            "official" | "quantinvests" | "prod" | "production" | "online" | "custom"
            | "generic" => Some(Self::Official),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OfflineMock => "Offline Mock",
            Self::Official => "Official API",
        }
    }

    pub fn env_value(self) -> &'static str {
        match self {
            Self::OfflineMock => "offline",
            Self::Official => "official",
        }
    }
}

/// Runtime configuration loaded from `.env` and environment variables.
///
/// When `profile == ApiProfile::OfflineMock` or `api_base_url` is `None`/empty,
/// the application runs purely in built-in offline mock mode without network calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub profile: ApiProfile,
    pub api_base_url: Option<String>,
    pub official_base_url: String,
    pub allow_insecure_http: bool,
    pub signup_url: String,
    pub settings_url: String,
    pub pricing_url: String,
    pub api_key: Option<String>,
    pub api_token: Option<String>,
    pub api_username: Option<String>,
    pub api_password: Option<String>,

    // Optional BYO third-party historical OHLCV key (0 QuantInvests API calls)
    pub byo_history_provider: ByoHistoryProvider,
    pub byo_history_key: Option<String>,

    // Core Data API routes
    pub path_login: String,
    pub path_screener: String,
    pub path_targets: String,
    pub path_history: String,
    pub path_predict: String,
    pub path_portfolio: String,
    pub path_paper_order: String,

    // Extended Analytics, Macro, Risk & Telemetry routes
    pub path_health: String,
    pub path_symbol_context: String,
    pub path_symbol_signals: String,
    pub path_breadth: String,
    pub path_sentiment: String,
    pub path_ags_weights: String,
    pub path_macro_waves: String,
    pub path_tearsheet: String,
    pub path_rebalance: String,
    pub path_var_mc: String,
    pub path_fama_french: String,
    pub path_efficient_frontier: String,
    pub path_kelly: String,
    pub path_window_sweep: String,
    pub path_orderbook: String,
    pub path_vol_surface: String,
    pub path_telemetry_sample: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self::official_defaults(None)
    }
}

impl AppConfig {
    fn official_defaults(base_url: Option<String>) -> Self {
        let official_url = base_url
            .clone()
            .unwrap_or_else(|| DEFAULT_OFFICIAL_API_BASE_URL.to_string());
        Self {
            profile: if base_url.is_some() {
                ApiProfile::Official
            } else {
                ApiProfile::OfflineMock
            },
            api_base_url: base_url,
            official_base_url: official_url,
            allow_insecure_http: false,
            signup_url: DEFAULT_API_SIGNUP_URL.to_string(),
            settings_url: DEFAULT_API_SETTINGS_URL.to_string(),
            pricing_url: DEFAULT_API_PRICING_URL.to_string(),
            api_key: None,
            api_token: None,
            api_username: None,
            api_password: None,
            byo_history_provider: ByoHistoryProvider::None,
            byo_history_key: None,
            path_login: "/auth/login".to_string(),
            path_screener: "/api/v1/screener/signals".to_string(),
            path_targets: "/api/v1/signals/targets".to_string(),
            path_history: "/api/v1/data/historical/{symbol}?days_back=90".to_string(),
            path_predict: "/api/v1/live/signal/{symbol}".to_string(),
            path_portfolio: "/api/v1/portfolio/tearsheet".to_string(),
            path_paper_order: String::new(),
            path_health: "/health".to_string(),
            path_symbol_context: "/market/{symbol}/context".to_string(),
            path_symbol_signals: "/market/{symbol}/signals".to_string(),
            path_breadth: "/api/v1/data/breadth".to_string(),
            path_sentiment: "/market/sentiment".to_string(),
            path_ags_weights: "/market/weights".to_string(),
            path_macro_waves: "/market/macro-waves".to_string(),
            path_tearsheet: "/api/v1/portfolio/tearsheet".to_string(),
            path_rebalance: "/api/v1/signals/targets".to_string(),
            path_var_mc: "/risk/var-monte-carlo".to_string(),
            path_fama_french: "/factors/fama-french".to_string(),
            path_efficient_frontier: "/risk/efficient-frontier".to_string(),
            path_kelly: "/risk/kelly-criterion".to_string(),
            path_window_sweep: "/analytics/window-sweep".to_string(),
            path_orderbook: "/market/{symbol}/orderbook".to_string(),
            path_vol_surface: "/market/{symbol}/volatility-surface".to_string(),
            path_telemetry_sample: "/api/telemetry/trade-sample".to_string(),
        }
    }

    fn file_looks_like_quant_env(path: &Path) -> bool {
        let Ok(meta) = fs::metadata(path) else {
            return false;
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() > 256 * 1024 {
            return false;
        }
        let Ok(text) = fs::read_to_string(path) else {
            return false;
        };
        text.lines().any(|line| {
            let trimmed = line.trim();
            trimmed.starts_with("QUANT_API_KEY=")
                || trimmed.starts_with("QUANT_API_PROFILE=")
                || trimmed.starts_with("QUANT_OFFICIAL_API_BASE_URL=")
                || trimmed.starts_with("QUANTINVESTS_API_KEY=")
        })
    }

    /// Discovers a local QuantInvests `.env` file across working dir, executable dir,
    /// browser-renamed Windows downloads (`_env`, `.env.txt`), and parent download dir
    /// (for extracted zip subfolders). Non-`.env` and parent candidates are accepted only
    /// when they explicitly declare a `QUANT_*` setting to avoid loading unrelated files.
    pub fn discover_env_file_in(cwd: Option<&Path>, exe_dir: Option<&Path>) -> Option<PathBuf> {
        // 1. Exact `.env` in current working directory or beside the executable
        for dir in [cwd, exe_dir].into_iter().flatten() {
            let exact = dir.join(DEFAULT_ENV_PATH);
            if exact.is_file() {
                return Some(exact);
            }
        }
        // 2. Common Windows browser-renamed downloads in cwd or executable dir
        for dir in [cwd, exe_dir].into_iter().flatten() {
            for name in ["_env", ".env.txt", "env.txt", "env"] {
                let cand = dir.join(name);
                if Self::file_looks_like_quant_env(&cand) {
                    return Some(cand);
                }
            }
        }
        // 3. Parent of executable dir (e.g. Downloads/.env when extracted into Downloads/quant-visualizer/)
        if let Some(parent) = exe_dir.and_then(|d| d.parent()) {
            for name in [DEFAULT_ENV_PATH, "_env", ".env.txt"] {
                let cand = parent.join(name);
                if Self::file_looks_like_quant_env(&cand) {
                    return Some(cand);
                }
            }
        }
        None
    }

    /// Discovers the active `.env` file using the live process working directory and exe directory.
    pub fn discover_env_file() -> Option<PathBuf> {
        let cwd = env::current_dir().ok();
        let exe_dir = env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        Self::discover_env_file_in(cwd.as_deref(), exe_dir.as_deref())
    }

    /// Canonical path to write `.env` when saving from Settings (beside the executable when available).
    pub fn resolve_default_env_path() -> PathBuf {
        if let Some(exe_dir) = env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
        {
            return exe_dir.join(DEFAULT_ENV_PATH);
        }
        PathBuf::from(DEFAULT_ENV_PATH)
    }

    /// Loads `.env` if present (including exe-dir and Windows browser-renamed fallbacks)
    /// and builds configuration from environment variables.
    pub fn from_env() -> Self {
        if let Some(env_path) = Self::discover_env_file() {
            let _ = dotenvy::from_path(&env_path);
        } else {
            dotenvy::dotenv().ok();
        }
        Self::from_lookup(|key| env::var(key).ok())
    }

    /// Builds configuration from a custom key-lookup closure (useful for testing).
    pub fn from_lookup<F>(lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let non_empty = |key: &str| -> Option<String> {
            lookup(key)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let path_or = |key: &str, default: &str| -> String {
            non_empty(key).unwrap_or_else(|| default.to_string())
        };

        let explicit_profile =
            non_empty("QUANT_API_PROFILE").and_then(|v| ApiProfile::from_str_opt(&v));
        let raw_base_url =
            non_empty("QUANT_API_BASE_URL").map(|u| u.trim_end_matches('/').to_string());
        let official_base_url = non_empty("QUANT_OFFICIAL_API_BASE_URL")
            .map(|u| u.trim_end_matches('/').to_string())
            .or_else(|| raw_base_url.clone())
            .unwrap_or_else(|| DEFAULT_OFFICIAL_API_BASE_URL.to_string());
        let signup_url = non_empty("QUANT_API_SIGNUP_URL")
            .map(|u| u.trim_end_matches('/').to_string())
            .unwrap_or_else(|| DEFAULT_API_SIGNUP_URL.to_string());
        let settings_url = non_empty("QUANT_API_SETTINGS_URL")
            .map(|u| u.trim_end_matches('/').to_string())
            .unwrap_or_else(|| DEFAULT_API_SETTINGS_URL.to_string());
        let pricing_url = non_empty("QUANT_API_PRICING_URL")
            .map(|u| u.trim_end_matches('/').to_string())
            .unwrap_or_else(|| DEFAULT_API_PRICING_URL.to_string());

        let profile = match explicit_profile {
            Some(p) => p,
            None => match raw_base_url {
                None => ApiProfile::OfflineMock,
                Some(_) => ApiProfile::Official,
            },
        };

        let effective_base_url = match profile {
            ApiProfile::OfflineMock => None,
            ApiProfile::Official => raw_base_url.or_else(|| Some(official_base_url.clone())),
        };
        let defaults = Self::official_defaults(effective_base_url.clone());
        let allow_insecure_http = non_empty("QUANT_ALLOW_INSECURE_HTTP")
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false);

        let tiingo_key = non_empty("TIINGO_API_KEY");
        let massive_key = non_empty("MASSIVE_API_KEY").or_else(|| non_empty("POLYGON_API_KEY"));
        let byo_explicit = non_empty("QUANT_BYO_HISTORY_PROVIDER")
            .and_then(|v| ByoHistoryProvider::from_str_opt(&v));
        let byo_history_provider = match byo_explicit {
            Some(p) => p,
            None => {
                if tiingo_key.is_some() {
                    ByoHistoryProvider::Tiingo
                } else if massive_key.is_some() {
                    ByoHistoryProvider::Massive
                } else {
                    ByoHistoryProvider::None
                }
            }
        };
        let byo_history_key = non_empty("QUANT_BYO_HISTORY_KEY").or(match byo_history_provider {
            ByoHistoryProvider::None => None,
            ByoHistoryProvider::Tiingo => tiingo_key,
            ByoHistoryProvider::Massive => massive_key,
        });

        Self {
            profile,
            api_base_url: effective_base_url,
            official_base_url,
            allow_insecure_http,
            signup_url,
            settings_url,
            pricing_url,
            api_key: non_empty("QUANT_API_KEY").or_else(|| non_empty("QUANTINVESTS_API_KEY")),
            api_token: non_empty("QUANT_API_TOKEN"),
            api_username: non_empty("QUANT_API_USERNAME"),
            api_password: non_empty("QUANT_API_PASSWORD"),
            byo_history_provider,
            byo_history_key,
            path_login: path_or("QUANT_PATH_LOGIN", &defaults.path_login),
            path_screener: path_or("QUANT_PATH_SCREENER", &defaults.path_screener),
            path_targets: path_or("QUANT_PATH_TARGETS", &defaults.path_targets),
            path_history: path_or("QUANT_PATH_HISTORY", &defaults.path_history),
            path_predict: path_or("QUANT_PATH_PREDICT", &defaults.path_predict),
            path_portfolio: path_or("QUANT_PATH_PORTFOLIO", &defaults.path_portfolio),
            path_paper_order: path_or("QUANT_PATH_PAPER_ORDER", &defaults.path_paper_order),
            path_health: path_or("QUANT_PATH_HEALTH", &defaults.path_health),
            path_symbol_context: path_or(
                "QUANT_PATH_SYMBOL_CONTEXT",
                &defaults.path_symbol_context,
            ),
            path_symbol_signals: path_or(
                "QUANT_PATH_SYMBOL_SIGNALS",
                &defaults.path_symbol_signals,
            ),
            path_breadth: path_or("QUANT_PATH_BREADTH", &defaults.path_breadth),
            path_sentiment: path_or("QUANT_PATH_SENTIMENT", &defaults.path_sentiment),
            path_ags_weights: path_or("QUANT_PATH_AGS_WEIGHTS", &defaults.path_ags_weights),
            path_macro_waves: path_or("QUANT_PATH_MACRO_WAVES", &defaults.path_macro_waves),
            path_tearsheet: path_or("QUANT_PATH_TEARSHEET", &defaults.path_tearsheet),
            path_rebalance: path_or("QUANT_PATH_REBALANCE", &defaults.path_rebalance),
            path_var_mc: path_or("QUANT_PATH_VAR_MC", &defaults.path_var_mc),
            path_fama_french: path_or("QUANT_PATH_FAMA_FRENCH", &defaults.path_fama_french),
            path_efficient_frontier: path_or(
                "QUANT_PATH_EFFICIENT_FRONTIER",
                &defaults.path_efficient_frontier,
            ),
            path_kelly: path_or("QUANT_PATH_KELLY", &defaults.path_kelly),
            path_window_sweep: path_or("QUANT_PATH_WINDOW_SWEEP", &defaults.path_window_sweep),
            path_orderbook: path_or("QUANT_PATH_ORDERBOOK", &defaults.path_orderbook),
            path_vol_surface: path_or("QUANT_PATH_VOL_SURFACE", &defaults.path_vol_surface),
            path_telemetry_sample: path_or(
                "QUANT_PATH_TELEMETRY_SAMPLE",
                &defaults.path_telemetry_sample,
            ),
        }
    }

    /// Creates a new configuration switched to `target` profile at runtime,
    /// preserving credentials, route overrides, signup URL, and saved base URL.
    pub fn switched_to(&self, target: ApiProfile) -> Self {
        let mut next = self.clone();
        next.profile = target;
        next.api_base_url = match target {
            ApiProfile::OfflineMock => None,
            ApiProfile::Official => Some(self.official_base_url.clone()),
        };
        next
    }

    /// Returns `true` only when an online profile is active and `api_base_url` is non-empty.
    pub fn is_online_configured(&self) -> bool {
        self.profile != ApiProfile::OfflineMock
            && self
                .api_base_url
                .as_deref()
                .is_some_and(|u| !u.trim().is_empty())
    }

    /// True when connected to the hosted QuantInvests Official Data API host.
    pub fn is_official_hosted_api(&self) -> bool {
        self.api_base_url
            .as_deref()
            .map(|u| {
                let norm = u.trim().trim_end_matches('/').to_ascii_lowercase();
                norm == DEFAULT_OFFICIAL_API_BASE_URL || norm == "https://app.quantinvests.com"
            })
            .unwrap_or(false)
    }

    /// Returns `true` when an API key, JWT token, or username+password are configured.
    pub fn has_auth_credentials(&self) -> bool {
        self.api_key.is_some()
            || self.api_token.is_some()
            || (self.api_username.is_some() && self.api_password.is_some())
    }

    /// Returns `true` when a third-party BYO historical OHLCV provider & key are configured.
    pub fn has_byo_history(&self) -> bool {
        self.byo_history_provider != ByoHistoryProvider::None
            && self
                .byo_history_key
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty())
    }

    /// Joins a validated `api_base_url` with a validated route path template,
    /// safely percent-encoding `{symbol}` as a URL path segment.
    pub fn build_url(&self, path_template: &str, symbol: Option<&str>) -> Result<String, String> {
        let raw_base = self
            .api_base_url
            .as_deref()
            .filter(|u| !u.trim().is_empty())
            .ok_or_else(|| "QUANT_API_BASE_URL is not configured".to_string())?;
        let base = validate_api_base_url(raw_base, self.allow_insecure_http)?;
        let safe_template = validate_route_template(path_template)?;

        let resolved_path = match symbol {
            Some(sym) => {
                let encoded = encode_path_segment(sym)?;
                safe_template.replace("{symbol}", &encoded)
            }
            None => safe_template,
        };
        Ok(format!("{base}{resolved_path}"))
    }

    /// Formats a value safely for `.env` output, double-quoting when it contains
    /// whitespace, `#` (which dotenv parsers treat as comments), or quotes.
    fn format_env_value(raw: &str) -> String {
        let sanitized: String = raw
            .trim()
            .chars()
            .filter(|c| !matches!(c, '\r' | '\n' | '\0') && !c.is_control())
            .collect();
        if sanitized.is_empty() {
            return String::new();
        }
        let needs_quotes = sanitized
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '#' | '"' | '\'' | '\\'));
        if needs_quotes {
            let escaped = sanitized.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"{escaped}\"")
        } else {
            sanitized
        }
    }

    fn format_secret_value(secret: Option<&str>, redact: bool) -> String {
        match secret.map(str::trim).filter(|s| !s.is_empty()) {
            None => String::new(),
            Some(v) if redact => {
                let char_count = v.chars().count();
                if char_count <= 8 {
                    "********".to_string()
                } else {
                    let prefix: String = v.chars().take(4).collect();
                    let suffix: String = v.chars().skip(char_count - 4).collect();
                    format!("{prefix}...{suffix}")
                }
            }
            Some(v) => Self::format_env_value(v),
        }
    }

    /// Renders this configuration as a clean, valid `.env` file matching `.env.example`.
    /// Set `redact_secrets = true` for safe on-screen previews.
    pub fn to_env_string(&self, redact_secrets: bool) -> String {
        let defaults = Self::official_defaults(None);
        let mut lines = Vec::new();
        lines.push("# Generated by quant-visualizer Settings tab (local & gitignored)".to_string());
        lines.push(format!("QUANT_API_PROFILE={}", self.profile.env_value()));

        let official_url = self.official_base_url.trim().trim_end_matches('/');
        if official_url != DEFAULT_OFFICIAL_API_BASE_URL && !official_url.is_empty() {
            lines.push(format!(
                "QUANT_API_BASE_URL={}",
                Self::format_env_value(official_url)
            ));
        }
        if self.allow_insecure_http {
            lines.push("QUANT_ALLOW_INSECURE_HTTP=true".to_string());
        }
        lines.push(format!(
            "QUANT_OFFICIAL_API_BASE_URL={}",
            Self::format_env_value(if official_url.is_empty() {
                DEFAULT_OFFICIAL_API_BASE_URL
            } else {
                official_url
            })
        ));
        lines.push(format!(
            "QUANT_API_SIGNUP_URL={}",
            Self::format_env_value(&self.signup_url)
        ));
        lines.push(format!(
            "QUANT_API_SETTINGS_URL={}",
            Self::format_env_value(&self.settings_url)
        ));
        lines.push(format!(
            "QUANT_API_PRICING_URL={}",
            Self::format_env_value(&self.pricing_url)
        ));

        lines.push(String::new());
        lines.push("# Official API Credentials".to_string());
        lines.push(format!(
            "QUANT_API_KEY={}",
            Self::format_secret_value(self.api_key.as_deref(), redact_secrets)
        ));
        lines.push(format!(
            "QUANT_API_TOKEN={}",
            Self::format_secret_value(self.api_token.as_deref(), redact_secrets)
        ));
        lines.push(format!(
            "QUANT_API_USERNAME={}",
            self.api_username
                .as_deref()
                .map(Self::format_env_value)
                .unwrap_or_default()
        ));
        lines.push(format!(
            "QUANT_API_PASSWORD={}",
            Self::format_secret_value(self.api_password.as_deref(), redact_secrets)
        ));

        lines.push(String::new());
        lines.push("# Optional BYO Historical OHLCV Feed (0 QuantInvests Calls)".to_string());
        lines.push(format!(
            "QUANT_BYO_HISTORY_PROVIDER={}",
            self.byo_history_provider.env_value()
        ));
        lines.push(format!(
            "QUANT_BYO_HISTORY_KEY={}",
            Self::format_secret_value(self.byo_history_key.as_deref(), redact_secrets)
        ));

        let route_pairs: [(&str, &str, &str); 10] = [
            ("QUANT_PATH_LOGIN", &self.path_login, &defaults.path_login),
            (
                "QUANT_PATH_SCREENER",
                &self.path_screener,
                &defaults.path_screener,
            ),
            (
                "QUANT_PATH_TARGETS",
                &self.path_targets,
                &defaults.path_targets,
            ),
            (
                "QUANT_PATH_HISTORY",
                &self.path_history,
                &defaults.path_history,
            ),
            (
                "QUANT_PATH_PREDICT",
                &self.path_predict,
                &defaults.path_predict,
            ),
            (
                "QUANT_PATH_BREADTH",
                &self.path_breadth,
                &defaults.path_breadth,
            ),
            (
                "QUANT_PATH_TEARSHEET",
                &self.path_tearsheet,
                &defaults.path_tearsheet,
            ),
            (
                "QUANT_PATH_PORTFOLIO",
                &self.path_portfolio,
                &defaults.path_portfolio,
            ),
            (
                "QUANT_PATH_TELEMETRY_SAMPLE",
                &self.path_telemetry_sample,
                &defaults.path_telemetry_sample,
            ),
            (
                "QUANT_PATH_PAPER_ORDER",
                &self.path_paper_order,
                &defaults.path_paper_order,
            ),
        ];

        let mut custom_routes = Vec::new();
        for (env_key, actual, default_val) in route_pairs {
            if actual.trim() != default_val {
                custom_routes.push(format!(
                    "{env_key}={}",
                    Self::format_env_value(actual.trim())
                ));
            }
        }
        if !custom_routes.is_empty() {
            lines.push(String::new());
            lines.push("# Route Path Overrides".to_string());
            lines.extend(custom_routes);
        }

        lines.push(String::new());
        lines.join("\n")
    }

    /// Validates URLs, routes, and control characters before applying or saving.
    pub fn validate_for_use(&self) -> Result<(), String> {
        let check_no_ctrl = |name: &str, val: &str| -> Result<(), String> {
            if val
                .chars()
                .any(|c| matches!(c, '\r' | '\n' | '\0') || c.is_control())
            {
                return Err(format!(
                    "{name} must not contain newline or control characters"
                ));
            }
            Ok(())
        };
        if let Some(ref k) = self.api_key {
            check_no_ctrl("QUANT_API_KEY", k)?;
        }
        if let Some(ref t) = self.api_token {
            check_no_ctrl("QUANT_API_TOKEN", t)?;
        }
        if let Some(ref u) = self.api_username {
            check_no_ctrl("QUANT_API_USERNAME", u)?;
        }
        if let Some(ref p) = self.api_password {
            check_no_ctrl("QUANT_API_PASSWORD", p)?;
        }
        if let Some(ref b) = self.byo_history_key {
            check_no_ctrl("QUANT_BYO_HISTORY_KEY", b)?;
        }
        if self.profile == ApiProfile::Official {
            validate_api_base_url(&self.official_base_url, self.allow_insecure_http)?;
        }
        for route in [
            &self.path_login,
            &self.path_screener,
            &self.path_targets,
            &self.path_history,
            &self.path_predict,
            &self.path_breadth,
            &self.path_tearsheet,
            &self.path_portfolio,
            &self.path_telemetry_sample,
        ] {
            if !route.trim().is_empty() {
                validate_route_template(route)?;
            }
        }
        if !self.path_paper_order.trim().is_empty() {
            validate_route_template(&self.path_paper_order)?;
        }
        Ok(())
    }

    /// Writes this configuration to a local `.env` file on disk (explicit user opt-in)
    /// with restrictive owner-only permissions (`0600`) on Unix systems.
    pub fn save_to_env_file(&self, path: &Path) -> Result<(), String> {
        self.validate_for_use()?;
        let content = self.to_env_string(false);
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(path)
                .map_err(|err| format!("Failed to open {}: {err}", path.display()))?;
            file.write_all(content.as_bytes())
                .map_err(|err| format!("Failed to write {}: {err}", path.display()))?;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
            Ok(())
        }
        #[cfg(not(unix))]
        {
            fs::write(path, content)
                .map_err(|err| format!("Failed to write {}: {err}", path.display()))
        }
    }

    /// Reloads configuration directly from a `.env` file without being shadowed by
    /// stale startup process environment variables.
    pub fn reload_from_env_file(path: &Path) -> Result<Self, String> {
        let iter = dotenvy::from_path_iter(path)
            .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
        let mut vars = HashMap::new();
        for item in iter {
            let (k, v) =
                item.map_err(|err| format!("Invalid line in {}: {err}", path.display()))?;
            vars.insert(k, v);
        }
        Ok(Self::from_lookup(|k| vars.get(k).cloned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_is_offline_mode() {
        let cfg = AppConfig::from_lookup(|_| None);
        assert_eq!(cfg.profile, ApiProfile::OfflineMock);
        assert!(!cfg.is_online_configured());
        assert_eq!(cfg.official_base_url, "https://quant-api.quantinvests.com");
        assert_eq!(cfg.signup_url, "https://app.quantinvests.com/welcome");
        assert_eq!(cfg.settings_url, "https://app.quantinvests.com/settings");
        assert_eq!(
            cfg.pricing_url,
            "https://app.quantinvests.com/pricing#data-api"
        );
        assert_eq!(cfg.path_login, "/auth/login");
        assert_eq!(cfg.path_screener, "/api/v1/screener/signals");
        assert_eq!(cfg.path_targets, "/api/v1/signals/targets");
        assert_eq!(
            cfg.path_history,
            "/api/v1/data/historical/{symbol}?days_back=90"
        );
        assert_eq!(cfg.path_predict, "/api/v1/live/signal/{symbol}");
        assert_eq!(cfg.path_portfolio, "/api/v1/portfolio/tearsheet");
        assert_eq!(cfg.path_telemetry_sample, "/api/telemetry/trade-sample");
        assert!(cfg.build_url(&cfg.path_screener, None).is_err());
    }

    #[test]
    fn test_blank_base_url_stays_offline() {
        let mut vars = HashMap::new();
        vars.insert("QUANT_API_BASE_URL", "   ".to_string());
        let cfg = AppConfig::from_lookup(|k| vars.get(k).cloned());
        assert!(!cfg.is_online_configured());
    }

    #[test]
    fn test_online_config_and_url_overrides() {
        let mut vars = HashMap::new();
        vars.insert("QUANT_API_BASE_URL", "http://127.0.0.1:8080/".to_string());
        vars.insert("QUANT_ALLOW_INSECURE_HTTP", "true".to_string());
        vars.insert("QUANT_API_KEY", "demo-key".to_string());
        vars.insert("QUANT_PATH_HISTORY", "v2/bars/{symbol}".to_string());

        let cfg = AppConfig::from_lookup(|k| vars.get(k).cloned());
        assert_eq!(cfg.profile, ApiProfile::Official);
        assert!(cfg.is_online_configured());
        assert_eq!(cfg.api_key.as_deref(), Some("demo-key"));
        assert_eq!(
            cfg.build_url(&cfg.path_history, Some("NVDA")).unwrap(),
            "http://127.0.0.1:8080/v2/bars/NVDA"
        );
        assert_eq!(
            cfg.build_url(&cfg.path_screener, None).unwrap(),
            "http://127.0.0.1:8080/api/v1/screener/signals"
        );
    }

    #[test]
    fn test_official_profile_custom_url_and_switch_to_offline() {
        let mut vars = HashMap::new();
        vars.insert("QUANT_API_PROFILE", "official".to_string());
        vars.insert(
            "QUANT_API_BASE_URL",
            "https://custom-gateway.example.com/".to_string(),
        );
        vars.insert(
            "QUANT_API_SIGNUP_URL",
            "https://quantinvests.com/signup/".to_string(),
        );
        vars.insert("QUANT_API_KEY", "qi_test_key".to_string());

        let official_cfg = AppConfig::from_lookup(|k| vars.get(k).cloned());
        assert_eq!(official_cfg.profile, ApiProfile::Official);
        assert!(official_cfg.is_online_configured());
        assert!(official_cfg.has_auth_credentials());
        assert_eq!(
            official_cfg.api_base_url.as_deref(),
            Some("https://custom-gateway.example.com")
        );
        assert_eq!(official_cfg.signup_url, "https://quantinvests.com/signup");
        assert_eq!(official_cfg.path_screener, "/api/v1/screener/signals");
        assert_eq!(
            official_cfg.path_history,
            "/api/v1/data/historical/{symbol}?days_back=90"
        );

        let offline_cfg = official_cfg.switched_to(ApiProfile::OfflineMock);
        assert_eq!(offline_cfg.profile, ApiProfile::OfflineMock);
        assert!(!offline_cfg.is_online_configured());
        assert_eq!(
            offline_cfg.official_base_url,
            "https://custom-gateway.example.com"
        );
        assert_eq!(offline_cfg.api_key.as_deref(), Some("qi_test_key"));

        let back_online = offline_cfg.switched_to(ApiProfile::Official);
        assert_eq!(back_online.profile, ApiProfile::Official);
        assert_eq!(
            back_online.api_base_url.as_deref(),
            Some("https://custom-gateway.example.com")
        );
    }

    #[test]
    fn test_quantinvests_api_key_env_fallback() {
        let mut vars = HashMap::new();
        vars.insert("QUANT_API_PROFILE", "official".to_string());
        vars.insert("QUANTINVESTS_API_KEY", "qi_fallback_key".to_string());

        let cfg = AppConfig::from_lookup(|k| vars.get(k).cloned());
        assert_eq!(cfg.api_key.as_deref(), Some("qi_fallback_key"));
        assert!(cfg.has_auth_credentials());

        vars.insert("QUANT_API_KEY", "qi_primary_key".to_string());
        let cfg_primary = AppConfig::from_lookup(|k| vars.get(k).cloned());
        assert_eq!(cfg_primary.api_key.as_deref(), Some("qi_primary_key"));
    }

    #[test]
    fn test_byo_history_config_and_env_fallbacks() {
        let mut tiingo_vars = HashMap::new();
        tiingo_vars.insert("TIINGO_API_KEY", "tiingo_demo_token".to_string());
        let t_cfg = AppConfig::from_lookup(|k| tiingo_vars.get(k).cloned());
        assert_eq!(t_cfg.profile, ApiProfile::OfflineMock);
        assert_eq!(t_cfg.byo_history_provider, ByoHistoryProvider::Tiingo);
        assert_eq!(t_cfg.byo_history_key.as_deref(), Some("tiingo_demo_token"));
        assert!(t_cfg.has_byo_history());

        let mut massive_vars = HashMap::new();
        massive_vars.insert("QUANT_BYO_HISTORY_PROVIDER", "polygon".to_string());
        massive_vars.insert("POLYGON_API_KEY", "poly_demo_key".to_string());
        let m_cfg = AppConfig::from_lookup(|k| massive_vars.get(k).cloned());
        assert_eq!(m_cfg.byo_history_provider, ByoHistoryProvider::Massive);
        assert_eq!(m_cfg.byo_history_key.as_deref(), Some("poly_demo_key"));
        assert!(m_cfg.has_byo_history());

        let mut disabled_vars = HashMap::new();
        disabled_vars.insert("QUANT_BYO_HISTORY_PROVIDER", "none".to_string());
        disabled_vars.insert("TIINGO_API_KEY", "ignored".to_string());
        let d_cfg = AppConfig::from_lookup(|k| disabled_vars.get(k).cloned());
        assert_eq!(d_cfg.byo_history_provider, ByoHistoryProvider::None);
        assert!(!d_cfg.has_byo_history());
    }

    #[test]
    fn test_env_serialization_roundtrip_and_redaction() {
        let mut cfg = AppConfig::default();
        cfg.profile = ApiProfile::Official;
        cfg.official_base_url = "https://custom.quant.local".to_string();
        cfg.api_base_url = Some(cfg.official_base_url.clone());
        cfg.api_key = Some("qi_secret_1234567890".to_string());
        cfg.api_token = Some("eyJ_secret_token_9999".to_string());
        cfg.api_username = Some("quant_user".to_string());
        cfg.api_password = Some("s3cr3t#pass".to_string());
        cfg.byo_history_provider = ByoHistoryProvider::Tiingo;
        cfg.byo_history_key = Some("tiingo_live_key_abcd".to_string());
        cfg.path_history = "/v2/history/{symbol}?days=180".to_string();
        cfg.path_paper_order = "/api/v1/paper/order".to_string();

        let preview = cfg.to_env_string(true);
        assert!(!preview.contains("qi_secret_1234567890"));
        assert!(!preview.contains("eyJ_secret_token_9999"));
        assert!(!preview.contains("s3cr3t#pass"));
        assert!(!preview.contains("tiingo_live_key_abcd"));
        assert!(preview.contains("QUANT_API_KEY=qi_s...7890"));
        assert!(
            preview.contains(
                "QUANT_API_PRICING_URL=\"https://app.quantinvests.com/pricing#data-api\""
            )
        );

        let tmp_path = std::env::temp_dir().join(format!(
            "quant_visualizer_cfg_test_{}.env",
            std::process::id()
        ));
        cfg.save_to_env_file(&tmp_path).expect("save env");
        let reloaded = AppConfig::reload_from_env_file(&tmp_path).expect("reload env");
        let _ = fs::remove_file(&tmp_path);

        assert_eq!(reloaded, cfg);
    }

    #[test]
    fn test_url_validation_rejects_plaintext_http_and_bad_routes_by_default() {
        let mut vars = HashMap::new();
        vars.insert("QUANT_API_BASE_URL", "http://127.0.0.1:8080".to_string());
        let cfg = AppConfig::from_lookup(|k| vars.get(k).cloned());
        assert!(!cfg.allow_insecure_http);
        assert!(cfg.build_url(&cfg.path_screener, None).is_err());

        assert!(validate_api_base_url("https://quant-api.quantinvests.com", false).is_ok());
        assert!(
            validate_api_base_url("https://user:pass@quant-api.quantinvests.com", false).is_err()
        );
        assert!(validate_api_base_url("ftp://quant-api.quantinvests.com", true).is_err());
        assert!(validate_route_template("https://evil.example/steal").is_err());
        assert!(validate_route_template("/api/v1/../admin").is_err());
        assert_eq!(encode_path_segment("BRK.B").unwrap(), "BRK.B");
        assert!(encode_path_segment("../admin").is_err());
        assert!(encode_path_segment("AAPL?evil=1").is_err());
    }

    #[test]
    fn test_env_sanitizes_newlines_and_save_rejects_multiline_secret() {
        let cfg = AppConfig {
            api_key: Some(
                "qi_abc
INJECTED=1"
                    .to_string(),
            ),
            ..Default::default()
        };
        let rendered = cfg.to_env_string(false);
        assert!(!rendered.contains(
            "
INJECTED=1"
        ));
        assert!(cfg.validate_for_use().is_err());
    }

    #[test]
    fn test_discover_env_file_handles_exe_dir_browser_renames_and_parent_downloads() {
        let base = std::env::temp_dir().join(format!(
            "quant_visualizer_env_discover_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let downloads = base.join("Downloads");
        let extracted = downloads.join("quant-visualizer-windows-x86_64");
        let other_cwd = base.join("Desktop");
        fs::create_dir_all(&extracted).expect("mkdir extracted");
        fs::create_dir_all(&other_cwd).expect("mkdir cwd");

        // 1. Unrelated parent .env (no QUANT_ keys) must NOT be picked up
        fs::write(
            downloads.join(".env"),
            "OTHER_APP_KEY=123
",
        )
        .expect("write unrelated");
        assert_eq!(
            AppConfig::discover_env_file_in(Some(&other_cwd), Some(&extracted)),
            None
        );

        // 2. Parent Downloads/_env with QUANT_API_KEY IS discovered from extracted subfolder
        let parent_renamed = downloads.join("_env");
        fs::write(
            &parent_renamed,
            "QUANT_API_PROFILE=official
QUANT_API_KEY=qi_test_parent_key
",
        )
        .expect("write parent _env");
        assert_eq!(
            AppConfig::discover_env_file_in(Some(&other_cwd), Some(&extracted)),
            Some(parent_renamed.clone())
        );

        // 3. Browser-renamed .env.txt beside the exe beats parent Downloads/_env
        let exe_txt = extracted.join(".env.txt");
        fs::write(
            &exe_txt,
            "QUANT_API_KEY=qi_test_exe_txt
",
        )
        .expect("write exe .env.txt");
        assert_eq!(
            AppConfig::discover_env_file_in(Some(&other_cwd), Some(&extracted)),
            Some(exe_txt.clone())
        );

        // 4. Exact exe_dir/.env beats .env.txt
        let exe_exact = extracted.join(".env");
        fs::write(
            &exe_exact,
            "QUANT_API_KEY=qi_test_exe_exact
",
        )
        .expect("write exe .env");
        assert_eq!(
            AppConfig::discover_env_file_in(Some(&other_cwd), Some(&extracted)),
            Some(exe_exact.clone())
        );

        // 5. Exact cwd/.env takes highest priority
        let cwd_exact = other_cwd.join(".env");
        fs::write(
            &cwd_exact,
            "QUANT_API_KEY=qi_test_cwd_exact
",
        )
        .expect("write cwd .env");
        assert_eq!(
            AppConfig::discover_env_file_in(Some(&other_cwd), Some(&extracted)),
            Some(cwd_exact)
        );

        let _ = fs::remove_dir_all(&base);
    }
}
