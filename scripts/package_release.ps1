param(
    [switch]$SkipChecks
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
Add-Type -AssemblyName System.IO.Compression.FileSystem
$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot

try {
    # Extract package version cleanly from Cargo.toml
    $cargoLines = Get-Content (Join-Path $RepoRoot "Cargo.toml")
    $version = "0.1.0"
    foreach ($line in $cargoLines) {
        if ($line -match '^\s*version\s*=\s*"([^"]+)"') {
            $version = $matches[1]
            break
        }
    }

    $env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=/build --remap-path-prefix=$RepoRoot=/src"
    $vcvars = "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat"
    if (-not $SkipChecks) {
        if (Test-Path $vcvars) {
            cmd /c "`"$vcvars`" > nul && cargo fmt --check && cargo clippy --all-targets --offline -- -D warnings && cargo test --offline && cargo build --release --offline"
        } else {
            cargo fmt --check
            if ($LASTEXITCODE -ne 0) { throw "cargo fmt --check failed" }
            cargo clippy --all-targets --offline -- -D warnings
            if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed" }
            cargo test --offline
            if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }
            cargo build --release --offline
            if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }
        }
        if ($LASTEXITCODE -ne 0) { throw "Build/check pipeline failed with exit code $LASTEXITCODE" }
    } else {
        if (Test-Path $vcvars) {
            cmd /c "`"$vcvars`" > nul && cargo build --release --offline"
        } else {
            cargo build --release --offline
        }
        if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed with exit code $LASTEXITCODE" }
    }

    $exePath = Join-Path $RepoRoot "target\release\quant-visualizer.exe"
    if (-not (Test-Path $exePath)) {
        throw "Expected release binary missing at $exePath"
    }

    $distDir = Join-Path $RepoRoot "dist"
    $stageDir = Join-Path $distDir "staging-windows-x86_64"
    if (Test-Path $stageDir) { Remove-Item $stageDir -Recurse -Force }
    New-Item -ItemType Directory -Path $stageDir -Force | Out-Null

    # Copy ONLY clean redistributable files (never .env or runtime user logs)
    Copy-Item $exePath (Join-Path $stageDir "quant-visualizer.exe") -Force
    foreach ($doc in @("LICENSE", "README.md", "API_CONTRACT.md", "PRIVACY.md", ".env.example")) {
        $src = Join-Path $RepoRoot $doc
        if (Test-Path $src) {
            Copy-Item $src (Join-Path $stageDir $doc) -Force
        }
    }

    $quickstart = @"
QuantInvests Visualizer v$version (Windows x86_64)
==================================================
Where The Quant Invests For You  |  https://app.quantinvests.com

Quick Start (1 Minute)
----------------------
1. Extract ALL files from this zip into a folder (for example: %USERPROFILE%\quant-visualizer).
2. Double-click "Create Desktop Shortcut.bat" to add the branded QuantInvests Visualizer icon
   to your Desktop and Start Menu (and launch the app), or double-click quant-visualizer.exe.
   - Starts in Offline Mock mode out of the box (0 outbound network calls).
   - Drag & drop any local OHLCV .csv onto the window, or open Settings for API keys.
3. Connect Your QuantInvests Account (Optional):
   - Sign in at https://app.quantinvests.com/downloads to download your personalized .env
     (pre-filled with your free qi_... Data API key: 25 calls/day, 14-day history, top 5 targets).
   - Drop .env right next to quant-visualizer.exe, OR open the in-app "Settings" tab (or
     "API Key / Login" top-right), paste your X-API-KEY, and click "Save to .env & Apply".
   - Alternatively, copy .env.example to .env next to quant-visualizer.exe and set:
       QUANT_API_PROFILE=official
       QUANT_API_KEY=qi_your_key_here

QuantInvests Web App Reference Links
------------------------------------
- Live Dashboard & Portfolio : https://app.quantinvests.com/
- Signal Screener (44 names) : https://app.quantinvests.com/screener
- NYSE Market Breadth        : https://app.quantinvests.com/breadth
- Daily Market Recaps        : https://app.quantinvests.com/recap
- AI Companion               : https://app.quantinvests.com/companion
- Neural Chat                : https://app.quantinvests.com/chat
- Downloads & Free API Key   : https://app.quantinvests.com/downloads
- Data API Plans & Pricing   : https://app.quantinvests.com/pricing#data-api
- Risk & Edu Disclaimer      : https://app.quantinvests.com/disclaimer
- Open-Source GitHub (MIT)   : https://github.com/Buddha23-RGB/quant-visualizer

Important Disclaimer
--------------------
QuantInvests Visualizer (quant-visualizer) is strictly for educational, quantitative research,
and local paper-trading simulation purposes only. Nothing displayed in this software constitutes
financial, investment, tax, or legal advice, and it does not place live brokerage orders. Live
Official API signals and history (May/June 2025+) are derived nightly post-close from public
end-of-day (EOD) closing prices; intraday previews are display-only. MIT License (see LICENSE).
"@
    Set-Content -Path (Join-Path $stageDir "QUICKSTART.txt") -Value $quickstart -Encoding UTF8

    $webUrlShortcut = @'
[InternetShortcut]
URL=https://app.quantinvests.com/downloads
'@
    Set-Content -Path (Join-Path $stageDir "QuantInvests Web App.url") -Value $webUrlShortcut -Encoding ASCII

    $shortcutBat = @'
@echo off
setlocal
set "APP_DIR=%~dp0"
if "%APP_DIR:~-1%"=="\" set "APP_DIR=%APP_DIR:~0,-1%"
set "EXE_PATH=%APP_DIR%\quant-visualizer.exe"
if not exist "%EXE_PATH%" (
  echo Could not find quant-visualizer.exe in %APP_DIR%
  pause
  exit /b 1
)
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$ws = New-Object -ComObject WScript.Shell; " ^
  "$desk = [Environment]::GetFolderPath('Desktop'); " ^
  "$start = Join-Path ([Environment]::GetFolderPath('Programs')) 'QuantInvests Visualizer.lnk'; " ^
  "foreach ($lnkPath in @((Join-Path $desk 'QuantInvests Visualizer.lnk'), $start)) { " ^
  "  $s = $ws.CreateShortcut($lnkPath); " ^
  "  $s.TargetPath = '%EXE_PATH%'; " ^
  "  $s.WorkingDirectory = '%APP_DIR%'; " ^
  "  $s.IconLocation = '%EXE_PATH%,0'; " ^
  "  $s.Description = 'QuantInvests Visualizer - Market Replay & Paper-Trading Workbench'; " ^
  "  $s.Save(); " ^
  "}"
echo.
echo Created branded Desktop and Start Menu shortcuts: "QuantInvests Visualizer"
echo Launching QuantInvests Visualizer...
start "" /D "%APP_DIR%" "%EXE_PATH%"
'@
    Set-Content -Path (Join-Path $stageDir "Create Desktop Shortcut.bat") -Value $shortcutBat -Encoding ASCII

    # Safety check: make sure no .env or real key slipped into staging
    if (Test-Path (Join-Path $stageDir ".env")) {
        throw "ABORT: .env must never be packaged into release archive!"
    }
    $leakedKey = Get-ChildItem $stageDir -File |
        Select-String -Pattern "qi_[A-Za-z0-9_-]{16,}" -ErrorAction SilentlyContinue |
        Where-Object { $_.Line -notmatch 'qi_your_api_key_here|qi_your_key_here|qi_example' }
    if ($leakedKey) {
        throw "ABORT: Potential real API key detected in staged package!"
    }

    $versionedZip = Join-Path $distDir "quant-visualizer-v$version-windows-x86_64.zip"
    $stableZip = Join-Path $distDir "quant-visualizer-windows-x86_64.zip"
    if (Test-Path $versionedZip) { Remove-Item $versionedZip -Force }
    if (Test-Path $stableZip) { Remove-Item $stableZip -Force }

    [System.IO.Compression.ZipFile]::CreateFromDirectory(
        $stageDir,
        $versionedZip,
        [System.IO.Compression.CompressionLevel]::Optimal,
        $false
    )
    Copy-Item $versionedZip $stableZip -Force

    foreach ($zip in @($versionedZip, $stableZip)) {
        $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
        $name = Split-Path -Leaf $zip
        Set-Content -Path "$zip.sha256" -Value "$hash  $name" -Encoding ASCII
        $sizeMb = [Math]::Round((Get-Item $zip).Length / 1MB, 2)
        Write-Host "Packaged: $zip ($sizeMb MB) | SHA256: $hash"
    }

    Remove-Item $stageDir -Recurse -Force
}
finally {
    Pop-Location
}
