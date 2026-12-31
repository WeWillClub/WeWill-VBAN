param(
    [string]$Version = "1.0.0",
    [switch]$SkipInstaller
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$distDir = Join-Path $repoRoot "dist"
$appStage = Join-Path $distDir "app"
$pluginStage = Join-Path $distDir "plugin"
$portableStage = Join-Path $distDir "portable-tmp"
$sdPkgStage = Join-Path $distDir "sdpkg-tmp"
$pluginFolderName = "com.wewill.vban.sdPlugin"

Write-Host "=== Packaging WeWill VBAN v$Version (Pure Rust win-x64) ===" -ForegroundColor Cyan

if (Test-Path $distDir) {
    Remove-Item $distDir -Recurse -Force
}
New-Item -ItemType Directory -Path $appStage, $pluginStage -Force | Out-Null

# 1. Build pure-Rust workspace (WeWillVBAN.exe + WeWillVbanPlugin.exe)
Write-Host "[1/5] Building Rust workspace (Release)..." -ForegroundColor Green
Push-Location $repoRoot
try {
    cargo build --release --workspace
    if ($LASTEXITCODE -ne 0) { throw "Cargo release build failed." }
} finally {
    Pop-Location
}

$targetRelease = Join-Path $repoRoot "target\release"
Copy-Item (Join-Path $targetRelease "WeWillVBAN.exe") -Destination $appStage -Force
Copy-Item (Join-Path $repoRoot "SafeStart.bat") -Destination $appStage -Force
Copy-Item (Join-Path $repoRoot "LICENSE") -Destination $appStage -Force
Copy-Item (Join-Path $repoRoot "THIRD_PARTY_NOTICES.md") -Destination $appStage -Force

# 2. Stage Stream Deck / StreamDock Plugin (Pure Rust + web UI assets)
Write-Host "[2/5] Staging Stream Deck plugin..." -ForegroundColor Green
$pluginAssets = Join-Path $repoRoot "plugin\assets\sdPlugin"
Copy-Item (Join-Path $targetRelease "WeWillVbanPlugin.exe") -Destination $pluginStage -Force
Copy-Item (Join-Path $pluginAssets "*") -Destination $pluginStage -Recurse -Force

# Sync manifest version to match release tag
$manifestPath = Join-Path $pluginStage "manifest.json"
$manifest = Get-Content $manifestPath -Raw | ConvertFrom-Json
$manifest.Version = $Version
$manifestJson = $manifest | ConvertTo-Json -Depth 10
[System.IO.File]::WriteAllText($manifestPath, $manifestJson, [System.Text.UTF8Encoding]::new($false))

# 3. Build standalone .streamDeckPlugin package
Write-Host "[3/5] Building com.wewill.vban.streamDeckPlugin..." -ForegroundColor Green
$sdInner = Join-Path $sdPkgStage $pluginFolderName
New-Item -ItemType Directory -Path $sdInner -Force | Out-Null
Copy-Item (Join-Path $pluginStage "*") -Destination $sdInner -Recurse -Force
$sdZipTemp = Join-Path $distDir "com.wewill.vban.streamDeckPlugin.zip"
$sdPkgOut = Join-Path $distDir "com.wewill.vban.streamDeckPlugin"
Compress-Archive -Path $sdInner -DestinationPath $sdZipTemp -Force
Move-Item $sdZipTemp $sdPkgOut -Force
Remove-Item $sdPkgStage -Recurse -Force

# 4. Build Portable ZIP
Write-Host "[4/5] Building Portable ZIP..." -ForegroundColor Green
$portableRoot = Join-Path $portableStage "WeWill-VBAN"
New-Item -ItemType Directory -Path (Join-Path $portableRoot "plugin") -Force | Out-Null
Copy-Item (Join-Path $appStage "*") -Destination $portableRoot -Recurse -Force
Copy-Item (Join-Path $pluginStage "*") -Destination (Join-Path $portableRoot "plugin") -Recurse -Force
$portableZipOut = Join-Path $distDir "WeWillVBAN-Portable-v$Version.zip"
Compress-Archive -Path $portableRoot -DestinationPath $portableZipOut -Force
Remove-Item $portableStage -Recurse -Force

# 5. Build Inno Setup installer (.exe)
if (-not $SkipInstaller) {
    $iscc = $null
    $isccCmd = Get-Command iscc -ErrorAction SilentlyContinue
    if ($isccCmd) {
        $iscc = $isccCmd.Source
    } elseif (Test-Path "C:\Program Files (x86)\Inno Setup 6\ISCC.exe") {
        $iscc = "C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
    }

    if ($iscc) {
        Write-Host "[5/5] Compiling Inno Setup installer..." -ForegroundColor Green
        & $iscc "/DAppVersion=$Version" "/DDistDir=$distDir" (Join-Path $repoRoot "installer\WeWillVBAN.iss")
        if ($LASTEXITCODE -ne 0) { throw "Inno Setup compilation failed." }
    } else {
        Write-Host "[5/5] SKIPPED: Inno Setup 6 (ISCC.exe) not found on this machine." -ForegroundColor Yellow
    }
}

# Generate SHA256SUMS.txt for release artifacts
$assets = Get-ChildItem $distDir -File | Where-Object { $_.Name -ne "SHA256SUMS.txt" }
$checksumLines = foreach ($f in $assets) {
    $h = (Get-FileHash -Path $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "$h  $($f.Name)"
}
$checksumLines | Set-Content (Join-Path $distDir "SHA256SUMS.txt") -Encoding UTF8

Write-Host "=== Release artifacts ready in $distDir ===" -ForegroundColor Cyan
Get-ChildItem $distDir -File | Select-Object Name, @{N='SizeMB';E={[math]::Round($_.Length/1MB,2)}}
