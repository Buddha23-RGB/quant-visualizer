//! Server-side release checker & SHA-256-verified self-updater for `quant-visualizer`.
//!
//! Privacy & Security invariants:
//! - Strictly offline-first: never contacts any network host automatically when running
//!   in Offline mode; only checks automatically on startup when configured for the
//!   Official QuantInvests API profile, or manually when the user clicks "Check for Updates".
//! - Pinned HTTPS allowlist on both the manifest URL and every HTTP redirect hop:
//!   never follows plaintext `http://` or untrusted external hosts.
//! - Bounded download (`MAX_UPDATE_ZIP_BYTES = 50 MiB`) + pure-Rust FIPS-180-4 SHA-256
//!   verification against the server manifest before staging or swapping any binary.
//! - Rollback-safe Windows `.exe` swap: preserves `.env`, `.paper_account.json`,
//!   `.trade_training_log.jsonl`, `.learning_graph.json`, and `.companion_memory.json`
//!   untouched, backs up the old `.exe` to `.bak`, restores on failure, and relaunches.

use eframe::egui;
use serde::Deserialize;
use std::fs;
use std::io::Read;
#[cfg(target_os = "windows")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

pub const DEFAULT_RELEASE_MANIFEST_URL: &str =
    "https://quant-api.quantinvests.com/api/v1/releases/quant-visualizer/latest";
pub const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
pub const MAX_UPDATE_ZIP_BYTES: u64 = 50 * 1024 * 1024;
const ALLOWED_GITHUB_PREFIX: &str = "/Buddha23-RGB/quant-visualizer/releases/";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ReleaseManifest {
    #[serde(default)]
    pub app: String,
    pub latest_version: String,
    #[serde(default)]
    pub min_supported_version: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub size_bytes: u64,
    pub sha256: String,
    #[serde(default)]
    pub release_notes: Vec<String>,
    #[serde(default)]
    pub web_downloads_url: String,
    #[serde(default)]
    pub github_release_url: String,
    #[serde(default)]
    pub direct_zip_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

/// Parses `vX.Y.Z` or `X.Y.Z` (ignoring optional `-prerelease` / `+build` suffixes).
pub fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
    })
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

pub fn is_below_min_supported(current: &str, min_supported: &str) -> bool {
    if min_supported.trim().is_empty() {
        return false;
    }
    match (parse_semver(current), parse_semver(min_supported)) {
        (Some(cur), Some(min_v)) => cur < min_v,
        _ => false,
    }
}

pub fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Strict pinned-HTTPS allowlist for release manifests and update archives.
pub fn validate_pinned_update_url(raw: &str, allow_cdn_redirect: bool) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("Update URL is empty or too long.".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Update URL contains invalid whitespace or control characters.".to_string());
    }
    let rest = trimmed
        .strip_prefix("https://")
        .ok_or_else(|| "Update URL must use HTTPS (plaintext HTTP is blocked).".to_string())?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.contains('@') || authority.is_empty() {
        return Err("Update URL authority is invalid.".to_string());
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if path.contains("..") {
        return Err("Update URL path traversal is not allowed.".to_string());
    }

    match host.as_str() {
        "quant-api.quantinvests.com" | "app.quantinvests.com" => Ok(()),
        "github.com" => {
            if path.starts_with(ALLOWED_GITHUB_PREFIX) {
                Ok(())
            } else {
                Err(format!(
                    "GitHub update URL must live under {ALLOWED_GITHUB_PREFIX}."
                ))
            }
        }
        "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
            if allow_cdn_redirect =>
        {
            Ok(())
        }
        _ => Err(format!("Untrusted update host '{host}' rejected.")),
    }
}

/// Pure-Rust FIPS-180-4 SHA-256 returning lowercase 64-char hex (zero external crates).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for (&k_i, &w_i) in K.iter().zip(w.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k_i)
                .wrapping_add(w_i);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

fn constant_time_eq_ascii(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x.to_ascii_lowercase() ^ y.to_ascii_lowercase();
    }
    diff == 0
}

fn build_manifest_url(api_base_url: Option<&str>) -> String {
    if let Some(base) = api_base_url {
        let trimmed = base.trim().trim_end_matches('/');
        if trimmed.starts_with("https://") {
            let candidate = format!("{trimmed}/api/v1/releases/quant-visualizer/latest");
            if validate_pinned_update_url(&candidate, false).is_ok() {
                return candidate;
            }
        }
    }
    DEFAULT_RELEASE_MANIFEST_URL.to_string()
}

fn fetch_manifest_blocking(url: &str) -> Result<ReleaseManifest, String> {
    validate_pinned_update_url(url, false)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(6)))
        .timeout_global(Some(Duration::from_secs(12)))
        .max_redirects(0)
        .build()
        .into();

    let ua = format!("quant-visualizer/{}", env!("CARGO_PKG_VERSION"));
    let mut resp = agent
        .get(url)
        .header("User-Agent", &ua)
        .header("Accept", "application/json")
        .call()
        .map_err(|e| format!("Release check failed: {e}"))?;

    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("Release server returned HTTP {status}."));
    }

    let mut buf = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Failed reading release manifest: {e}"))?;
    if buf.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("Release manifest exceeded size limit.".to_string());
    }

    let manifest: ReleaseManifest =
        serde_json::from_slice(&buf).map_err(|e| format!("Invalid release manifest JSON: {e}"))?;
    if parse_semver(&manifest.latest_version).is_none() {
        return Err(format!(
            "Invalid version in release manifest: '{}'.",
            manifest.latest_version
        ));
    }
    if !is_valid_sha256_hex(&manifest.sha256) {
        return Err("Release manifest carries an invalid SHA-256 checksum.".to_string());
    }
    Ok(manifest)
}

fn download_verified_zip_blocking(manifest: &ReleaseManifest) -> Result<Vec<u8>, String> {
    if !is_valid_sha256_hex(&manifest.sha256) {
        return Err("Release manifest SHA-256 is invalid.".to_string());
    }
    let mut current_url = manifest.direct_zip_url.clone();
    validate_pinned_update_url(&current_url, false)?;

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(90)))
        .max_redirects(0)
        .build()
        .into();

    let ua = format!("quant-visualizer/{}", env!("CARGO_PKG_VERSION"));
    let mut final_resp = None;

    for hop in 0..=2 {
        let resp = agent
            .get(&current_url)
            .header("User-Agent", &ua)
            .header("Accept", "application/octet-stream, application/zip")
            .call()
            .map_err(|e| format!("Download failed: {e}"))?;

        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop == 2 {
                return Err("Too many redirects while downloading update.".to_string());
            }
            let loc = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| "Redirect missing Location header.".to_string())?
                .to_string();
            validate_pinned_update_url(&loc, true)?;
            current_url = loc;
            continue;
        }
        if status != 200 {
            return Err(format!("Update archive download returned HTTP {status}."));
        }
        final_resp = Some(resp);
        break;
    }

    let mut resp = final_resp.ok_or_else(|| "Update download did not complete.".to_string())?;
    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(MAX_UPDATE_ZIP_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed reading update archive: {e}"))?;
    if bytes.is_empty() {
        return Err("Downloaded update archive was empty.".to_string());
    }
    if bytes.len() as u64 > MAX_UPDATE_ZIP_BYTES {
        return Err("Downloaded update archive exceeded 50 MiB safety limit.".to_string());
    }

    let actual_sha = sha256_hex(&bytes);
    if !constant_time_eq_ascii(&actual_sha, &manifest.sha256) {
        return Err(format!(
            "SHA-256 verification FAILED! Expected {}..., got {}... — update aborted.",
            &manifest.sha256[..12],
            &actual_sha[..12]
        ));
    }

    Ok(bytes)
}

#[cfg(target_os = "windows")]
fn ps_single_quote(p: &Path) -> String {
    let s = p.to_string_lossy();
    format!("'{}'", s.replace('\'', "''"))
}

/// Builds the auditable PowerShell swap-and-relaunch script (Windows).
/// Only swaps the executable and static launcher/docs; NEVER touches `.env` or `.*` state files.
#[cfg(target_os = "windows")]
fn build_windows_swap_script(
    old_pid: u32,
    zip_path: &Path,
    staging_dir: &Path,
    install_dir: &Path,
    target_exe: &Path,
) -> String {
    let zip_q = ps_single_quote(zip_path);
    let stage_q = ps_single_quote(staging_dir);
    let inst_q = ps_single_quote(install_dir);
    let exe_q = ps_single_quote(target_exe);
    let bak_q = ps_single_quote(&target_exe.with_extension("exe.bak"));

    format!(
        r#"$ErrorActionPreference = 'Stop'
$OldPid = {old_pid}
$ZipPath = {zip_q}
$StageDir = {stage_q}
$InstallDir = {inst_q}
$TargetExe = {exe_q}
$BackupExe = {bak_q}
$ExtractDir = Join-Path $StageDir 'extracted'

try {{ Wait-Process -Id $OldPid -Timeout 30 -ErrorAction SilentlyContinue }} catch {{}}
Start-Sleep -Milliseconds 400

if (Test-Path $ExtractDir) {{ Remove-Item -Recurse -Force $ExtractDir }}
Expand-Archive -LiteralPath $ZipPath -DestinationPath $ExtractDir -Force

$NewExe = Get-ChildItem -Path $ExtractDir -Recurse -Filter 'quant-visualizer.exe' -File | Select-Object -First 1
if (-not $NewExe) {{ throw 'quant-visualizer.exe not found inside verified zip archive.' }}
try {{ Unblock-File -LiteralPath $NewExe.FullName -ErrorAction SilentlyContinue }} catch {{}}

$Swapped = $false
try {{
    if (Test-Path $BackupExe) {{ Remove-Item -Force $BackupExe -ErrorAction SilentlyContinue }}
    if (Test-Path $TargetExe) {{ Move-Item -LiteralPath $TargetExe -Destination $BackupExe -Force }}
    Copy-Item -LiteralPath $NewExe.FullName -Destination $TargetExe -Force
    $Swapped = $true
    foreach ($helper in @('Launch QuantInvests Visualizer.bat', 'README.md', 'CHANGELOG.md')) {{
        $found = Get-ChildItem -Path $ExtractDir -Recurse -Filter $helper -File | Select-Object -First 1
        if ($found) {{
            Copy-Item -LiteralPath $found.FullName -Destination (Join-Path $InstallDir $helper) -Force
            try {{ Unblock-File -LiteralPath (Join-Path $InstallDir $helper) -ErrorAction SilentlyContinue }} catch {{}}
        }}
    }}
}} catch {{
    if ((-not $Swapped) -and (Test-Path $BackupExe) -and (-not (Test-Path $TargetExe))) {{
        Move-Item -LiteralPath $BackupExe -Destination $TargetExe -Force -ErrorAction SilentlyContinue
    }}
    throw
}}

Start-Process -FilePath $TargetExe -WorkingDirectory $InstallDir
Start-Sleep -Seconds 2
try {{ Remove-Item -Recurse -Force $StageDir -ErrorAction SilentlyContinue }} catch {{}}
"#
    )
}

#[derive(Debug)]
enum UpdaterEvent {
    CheckOk(Box<ReleaseManifest>),
    CheckErr(String),
    InstallReadyToClose(String),
    InstallStagedManual(PathBuf),
    InstallErr(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate(String),
    Available,
    Installing,
    ReadyToRestart(String),
    StagedManual(PathBuf),
    Error(String),
}

pub struct UpdaterState {
    pub status: UpdateStatus,
    pub manifest: Option<ReleaseManifest>,
    pub should_close_for_restart: bool,
    rx: Option<Receiver<UpdaterEvent>>,
}

impl Default for UpdaterState {
    fn default() -> Self {
        Self {
            status: UpdateStatus::Idle,
            manifest: None,
            should_close_for_restart: false,
            rx: None,
        }
    }
}

impl UpdaterState {
    pub fn current_version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    pub fn has_update(&self) -> bool {
        self.manifest
            .as_ref()
            .is_some_and(|m| is_newer_version(self.current_version(), &m.latest_version))
    }

    pub fn is_below_min(&self) -> bool {
        self.manifest.as_ref().is_some_and(|m| {
            is_below_min_supported(self.current_version(), &m.min_supported_version)
        })
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.status,
            UpdateStatus::Checking | UpdateStatus::Installing
        )
    }

    pub fn check_for_updates(&mut self, api_base_url: Option<&str>, ctx: egui::Context) {
        if self.is_busy() {
            return;
        }
        let url = build_manifest_url(api_base_url);
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.status = UpdateStatus::Checking;
        thread::spawn(move || {
            let ev = match fetch_manifest_blocking(&url) {
                Ok(m) => UpdaterEvent::CheckOk(Box::new(m)),
                Err(e) => UpdaterEvent::CheckErr(e),
            };
            let _ = tx.send(ev);
            ctx.request_repaint();
        });
    }

    pub fn start_download_and_install(&mut self, ctx: egui::Context) {
        if self.is_busy() {
            return;
        }
        let Some(manifest) = self.manifest.clone() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.status = UpdateStatus::Installing;

        thread::spawn(move || {
            let ev = match stage_and_launch_update(&manifest) {
                Ok(InstallOutcome::Relaunching(ver)) => UpdaterEvent::InstallReadyToClose(ver),
                Ok(InstallOutcome::StagedManual(path)) => UpdaterEvent::InstallStagedManual(path),
                Err(e) => UpdaterEvent::InstallErr(e),
            };
            let _ = tx.send(ev);
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        let Some(rx) = self.rx.as_ref() else {
            return;
        };
        let Ok(ev) = rx.try_recv() else {
            return;
        };
        self.rx = None;
        match ev {
            UpdaterEvent::CheckOk(m) => {
                let m = *m;
                let newer = is_newer_version(self.current_version(), &m.latest_version);
                let latest = m.latest_version.clone();
                self.manifest = Some(m);
                self.status = if newer {
                    UpdateStatus::Available
                } else {
                    UpdateStatus::UpToDate(latest)
                };
            }
            UpdaterEvent::CheckErr(e) => {
                self.status = UpdateStatus::Error(e);
            }
            UpdaterEvent::InstallReadyToClose(ver) => {
                self.status = UpdateStatus::ReadyToRestart(ver);
                self.should_close_for_restart = true;
            }
            UpdaterEvent::InstallStagedManual(path) => {
                self.status = UpdateStatus::StagedManual(path);
            }
            UpdaterEvent::InstallErr(e) => {
                self.status = UpdateStatus::Error(e);
            }
        }
    }

    /// Renders a highlighted sidebar banner when a newer release is available.
    pub fn show_sidebar_banner(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if !self.has_update() {
            return;
        }
        let Some(manifest) = self.manifest.clone() else {
            return;
        };

        let urgent = self.is_below_min();
        let accent = if urgent {
            egui::Color32::from_rgb(245, 158, 11)
        } else {
            egui::Color32::from_rgb(56, 189, 128)
        };

        egui::Frame::group(ui.style())
            .stroke(egui::Stroke::new(1.5_f32, accent))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        accent,
                        egui::RichText::new(if urgent {
                            format!("Update Required: v{}", manifest.latest_version)
                        } else {
                            format!("Update Available: v{}", manifest.latest_version)
                        })
                        .strong(),
                    );
                    ui.small(format!("(you have v{})", self.current_version()));
                });

                if !manifest.release_notes.is_empty() {
                    ui.collapsing("What's new", |ui| {
                        for note in &manifest.release_notes {
                            ui.small(format!("• {note}"));
                        }
                    });
                }

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| match &self.status {
                    UpdateStatus::Installing => {
                        ui.spinner();
                        ui.small("Downloading & verifying SHA-256...");
                    }
                    UpdateStatus::ReadyToRestart(ver) => {
                        ui.colored_label(
                            accent,
                            format!("Verified v{ver} — swapping & relaunching..."),
                        );
                    }
                    _ => {
                        let btn_label = if cfg!(target_os = "windows") {
                            format!("Update to v{} & Relaunch", manifest.latest_version)
                        } else {
                            format!("Download & Verify v{}", manifest.latest_version)
                        };
                        if ui
                            .add(egui::Button::new(
                                egui::RichText::new(btn_label).strong().color(accent),
                            ))
                            .clicked()
                        {
                            self.start_download_and_install(ctx.clone());
                        }
                        if !manifest.web_downloads_url.is_empty() {
                            ui.hyperlink_to("Downloads Page", &manifest.web_downloads_url);
                        }
                    }
                });

                match &self.status {
                    UpdateStatus::StagedManual(path) => {
                        ui.small(format!(
                            "SHA-256 verified archive saved to: {}",
                            path.display()
                        ));
                    }
                    UpdateStatus::Error(err) => {
                        ui.colored_label(egui::Color32::from_rgb(239, 68, 68), err);
                    }
                    _ => {}
                }
            });
        ui.add_space(6.0);
    }

    /// Compact sidebar footer control so users can check for updates manually in any mode.
    pub fn show_sidebar_footer_control(
        &mut self,
        ui: &mut egui::Ui,
        api_base_url: Option<&str>,
        ctx: &egui::Context,
    ) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.small(format!("Release v{}", self.current_version()));
            if self.is_busy() {
                ui.spinner();
                ui.small(match self.status {
                    UpdateStatus::Checking => "Checking...",
                    UpdateStatus::Installing => "Updating...",
                    _ => "",
                });
            } else if ui.small_button("Check for Updates").clicked() {
                self.check_for_updates(api_base_url, ctx.clone());
            }
        });
        match &self.status {
            UpdateStatus::UpToDate(v) => {
                ui.colored_label(
                    egui::Color32::from_rgb(56, 189, 128),
                    egui::RichText::new(format!("Up to date (latest v{v})")).small(),
                );
            }
            UpdateStatus::Error(err) if !self.has_update() => {
                ui.colored_label(
                    egui::Color32::from_rgb(239, 68, 68),
                    egui::RichText::new(err).small(),
                );
            }
            _ => {}
        }
    }
}

#[allow(dead_code)]
enum InstallOutcome {
    Relaunching(String),
    StagedManual(PathBuf),
}

fn stage_and_launch_update(manifest: &ReleaseManifest) -> Result<InstallOutcome, String> {
    let zip_bytes = download_verified_zip_blocking(manifest)?;
    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Could not resolve current executable path: {e}"))?;
    let install_dir = exe_path
        .parent()
        .ok_or_else(|| "Could not resolve executable directory.".to_string())?
        .to_path_buf();

    let staging_dir = install_dir.join(".quant-visualizer-update");
    fs::create_dir_all(&staging_dir)
        .map_err(|e| format!("Could not create update staging directory: {e}"))?;

    let ver = parse_semver(&manifest.latest_version)
        .ok_or_else(|| "Invalid semantic version in release manifest.".to_string())?;
    let zip_name = format!(
        "quant-visualizer-v{}.{}.{}.zip",
        ver.major, ver.minor, ver.patch
    );
    let zip_path = staging_dir.join(&zip_name);
    fs::write(&zip_path, &zip_bytes)
        .map_err(|e| format!("Could not write verified update zip: {e}"))?;

    #[cfg(target_os = "windows")]
    {
        let script = build_windows_swap_script(
            std::process::id(),
            &zip_path,
            &staging_dir,
            &install_dir,
            &exe_path,
        );
        let script_path = staging_dir.join("apply_update.ps1");
        fs::write(&script_path, script)
            .map_err(|e| format!("Could not write update helper script: {e}"))?;

        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;

        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
            ])
            .arg(&script_path)
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
            .map_err(|e| format!("Failed to launch Windows update helper: {e}"))?;

        Ok(InstallOutcome::Relaunching(manifest.latest_version.clone()))
    }

    #[cfg(not(target_os = "windows"))]
    {
        Ok(InstallOutcome::StagedManual(zip_path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_parsing_and_comparison() {
        assert_eq!(
            parse_semver("v0.1.6"),
            Some(SemVer {
                major: 0,
                minor: 1,
                patch: 6
            })
        );
        assert_eq!(
            parse_semver("0.2.0-rc1"),
            Some(SemVer {
                major: 0,
                minor: 2,
                patch: 0
            })
        );
        assert!(parse_semver("bad").is_none());
        assert!(is_newer_version("0.1.5", "0.1.6"));
        assert!(is_newer_version("0.1.9", "0.2.0"));
        assert!(!is_newer_version("0.1.6", "0.1.6"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
        assert!(is_below_min_supported("0.1.2", "0.1.3"));
        assert!(!is_below_min_supported("0.1.3", "0.1.3"));
    }

    #[test]
    fn test_sha256_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn test_pinned_update_url_allowlist_and_rejection() {
        assert!(validate_pinned_update_url(DEFAULT_RELEASE_MANIFEST_URL, false).is_ok());
        assert!(
            validate_pinned_update_url(
                "https://github.com/Buddha23-RGB/quant-visualizer/releases/download/v0.1.6/quant-visualizer-windows-x86_64.zip",
                false
            )
            .is_ok()
        );
        // CDN redirect allowed only when allow_cdn_redirect=true
        assert!(
            validate_pinned_update_url(
                "https://release-assets.githubusercontent.com/github-production-release-asset/123",
                false
            )
            .is_err()
        );
        assert!(
            validate_pinned_update_url(
                "https://release-assets.githubusercontent.com/github-production-release-asset/123",
                true
            )
            .is_ok()
        );
        // Plaintext HTTP, wrong repo, untrusted host, traversal all rejected
        assert!(
            validate_pinned_update_url(
                "http://quant-api.quantinvests.com/api/v1/releases/quant-visualizer/latest",
                false
            )
            .is_err()
        );
        assert!(
            validate_pinned_update_url(
                "https://github.com/evil/quant-visualizer/releases/download/v0.1.6/a.zip",
                false
            )
            .is_err()
        );
        assert!(validate_pinned_update_url("https://evil.example/a.zip", true).is_err());
        assert!(
            validate_pinned_update_url("https://quant-api.quantinvests.com/api/../evil", false)
                .is_err()
        );
    }
}
