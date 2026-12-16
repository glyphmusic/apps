# Builds "Glyph Test" for the desktop: talks only to the test copy
# (debug.glyph.my, Worker `server-debug`), keeps its own data/config folder
# (glyph-test) and runs next to the normal app.
#   ./scripts/build-desktop-test.ps1
#   ./scripts/build-desktop-test.ps1 -WithAndroid  # one UI build, parallel EXE and APK in dist
param([switch]$WithAndroid)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -and (Test-Path $cargoBin)) { $env:PATH = "$cargoBin;$env:PATH" }
$env:GLYPH_DEBUG = "1"
$env:VITE_GLYPH_DEBUG = "1"
$env:GLYPH_APP_DIR = "glyph-test"
# The test server only lets in builds with this key.
$keyFile = Join-Path $env:USERPROFILE ".config\glyph\debug-access-token"
if (-not (Test-Path $keyFile)) { throw "missing $keyFile (the test server's access key)" }
$env:GLYPH_DEBUG_TOKEN = (Get-Content $keyFile -Raw).Trim()
# Own app id and name (tauri-build merges TAURI_CONFIG into tauri.conf.json).
# Icons: the blueprint test set (python scripts/make-test-icons.py).
$env:TAURI_CONFIG = '{"productName":"Glyph Test","identifier":"com.glyphmusic.glyph.test","bundle":{"icon":["../../assets/icons/test/icon-32.png","../../assets/icons/test/icon-128.png","../../assets/icons/test/icon-256.png","../../assets/icons/test/glyph.ico"]}}'
$androidJob = $null
Push-Location $root
try {
    npm --prefix glyph-ui run build
    if ($LASTEXITCODE -ne 0) { throw "glyph-ui build failed" }
    $version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    $target = Join-Path $root "target"
    if ($WithAndroid) {
        # Cross-compilation also locks the host profile for build scripts.
        # Preserve both Android caches and give Windows a reusable target.
        $target = Join-Path $target "windows-test"
        $androidJob = Start-Job -ArgumentList $root, $version -ScriptBlock {
            param($root, $version)
            $ErrorActionPreference = "Stop"
            Set-Location -LiteralPath $root
            Remove-Item Env:GLYPH_APP_DIR, Env:TAURI_CONFIG -ErrorAction SilentlyContinue
            & ./scripts/build-android.ps1 -Test -Abi arm64-v8a,x86_64 -SkipUi 2>&1 | ForEach-Object { "$_" }
            $apk = Join-Path $root "dist\glyph-test-$version-android.apk"
            New-Item -ItemType Directory -Force (Split-Path -Parent $apk) | Out-Null
            Copy-Item mobile\android\app\build\outputs\apk\preview\app-preview.apk $apk -Force
            Write-Output $apk
        }
        Write-Host "Building Windows and Android in parallel"
    }
    cargo build --profile fast -p glyph-tauri --target-dir $target
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    $name = "glyph-test-$version-windows-x64"
    $out = Join-Path $root "dist\$name"
    New-Item -ItemType Directory -Force $out | Out-Null
    $exe = Join-Path $out "glyph-test.exe"
    Copy-Item (Join-Path $target "fast\glyph.exe") $exe -Force
    Write-Output $exe
} finally {
    Pop-Location
    Remove-Item Env:GLYPH_DEBUG, Env:VITE_GLYPH_DEBUG, Env:GLYPH_APP_DIR, Env:TAURI_CONFIG, Env:GLYPH_DEBUG_TOKEN -ErrorAction SilentlyContinue
    if ($androidJob) {
        # Let Android finish even if Windows failed. Cargo sends progress to stderr.
        Receive-Job $androidJob -Wait -ErrorAction Continue
        $state = $androidJob.State
        Remove-Job $androidJob
        if ($state -ne "Completed") { throw "Android test build failed" }
    }
}
