# Pulls the latest code, installs anything missing, and starts the app.
# Run by double-clicking "Update and Run.cmd" in the repository folder.
$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)

# Once eSync is installed (Start menu), that copy updates itself, so just
# open it instead of building a second copy from the code folder. Copies
# from before the rename (Rockbox Sync) are in the old folder until their
# first update moves them. Set RBSYNC_BUILD=1 to build from the code anyway.
$installed = @("eSync", "Rockbox Sync") | ForEach-Object { Join-Path $env:LOCALAPPDATA "$_\rockbox-sync.exe" } | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($installed -and -not $env:RBSYNC_BUILD) {
    Write-Host "eSync is installed and keeps itself up to date. Opening it..." -ForegroundColor Green
    if (-not (Get-Process -Name "rockbox-sync" -ErrorAction SilentlyContinue)) { Start-Process -FilePath $installed }
    exit 0
}

function Have($cmd) { [bool](Get-Command $cmd -ErrorAction SilentlyContinue) }
function Refresh-Path {
    $env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [Environment]::GetEnvironmentVariable("Path", "User")
}
function Winget-Install($id) {
    Write-Host "Installing $id..." -ForegroundColor Cyan
    winget install --id $id -e --silent --accept-source-agreements --accept-package-agreements | Out-Host
    Refresh-Path
}

# Tools the app needs to build.
if (-not (Have git))    { Winget-Install "Git.Git" }
if (-not (Have node))   { Winget-Install "OpenJS.NodeJS.LTS" }
if (-not (Have cargo))  { Winget-Install "Rustlang.Rustup"; & rustup default stable | Out-Host; Refresh-Path }
if (-not (Have ffmpeg)) { Winget-Install "Gyan.FFmpeg" }

Write-Host "Getting the latest version..." -ForegroundColor Cyan
$before = (Get-FileHash package-lock.json -ErrorAction SilentlyContinue).Hash
git pull --ff-only
$after = (Get-FileHash package-lock.json -ErrorAction SilentlyContinue).Hash

# The newest iPod firmware packages (built on GitHub) for the app's Device page.
Write-Host "Getting the latest iPod firmware builds..." -ForegroundColor Cyan
git fetch --quiet origin "+firmware-builds:refs/remotes/origin/firmware-builds" 2>$null
if ($LASTEXITCODE -eq 0) {
    New-Item -ItemType Directory -Force firmware-builds | Out-Null
    foreach ($f in (git ls-tree --name-only origin/firmware-builds)) {
        if ($f -like "*.zip" -or $f -like "*.txt") {
            # cmd keeps the bytes as they are (PowerShell's > would re-encode the zip).
            cmd /c "git show origin/firmware-builds:$f > `"firmware-builds\$f`""
        }
    }
}

if (-not (Test-Path node_modules) -or $before -ne $after) {
    Write-Host "Installing app dependencies..." -ForegroundColor Cyan
    npm install --no-fund --no-audit
}

# The app can't be rebuilt while it's open (Windows locks the .exe), and
# closing it for you could interrupt a sync.
$exe = Join-Path (Get-Location) "target\release\rockbox-sync.exe"
if (Get-Process -Name "rockbox-sync" -ErrorAction SilentlyContinue) {
    Write-Host "eSync is already open. Close it, then double-click Update and Run again." -ForegroundColor Yellow
    exit 1
}

# A release build: full speed for hashing, album art and audio decoding, and
# no dev server. Later updates only rebuild what changed.
Write-Host "Building eSync (the first build takes 5 to 10 minutes)..." -ForegroundColor Green
npm run tauri build -- --no-bundle
if ($LASTEXITCODE -ne 0 -or -not (Test-Path $exe)) {
    Write-Host "The build failed. The messages above say why." -ForegroundColor Red
    exit 1
}
Write-Host "Starting eSync..." -ForegroundColor Green
Start-Process -FilePath $exe -WorkingDirectory (Get-Location)
