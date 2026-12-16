# Builds the Rust side for Android, packages the APK and (with -Run) installs
# and starts it on the connected device or emulator.
#   ./scripts/build-android.ps1                 # x86_64 (emulator), debug
#   ./scripts/build-android.ps1 -Abi arm64-v8a  # phone
#   ./scripts/build-android.ps1 -Release -Run
#   ./scripts/build-android.ps1 -Abi arm64-v8a -Fast  # release APK, Rust without LTO (test builds)
#   ./scripts/build-android.ps1 -Abi arm64-v8a -Test  # "Glyph Test" app (app.glyph.test) on debug.glyph.my
#   ./scripts/build-android.ps1 -Abi arm64-v8a -HyperOS  # HyperOS rear-screen APK (com.luna.music)
#   ./scripts/build-android.ps1 -Abi arm64-v8a -OriginOS # OriginOS Origin Island APK (com.apple.android.music)
param(
    [string[]]$Abi = @("x86_64"),
    [switch]$Release,
    [switch]$Fast,
    [switch]$Test,
    [switch]$HyperOS,
    [switch]$OriginOS,
    [switch]$Run,
    # build-desktop-test.ps1 -WithAndroid has already built the shared test UI.
    [switch]$SkipUi
)
# -Test: installs next to the real app and sends every glyph.my address to the
# test copy (debug.glyph.my, Worker `server-debug`), Rust and UI alike.
# Only test builds carry the key the test server asks for.
if ($Test) {
    $Fast = $true; $env:GLYPH_DEBUG = "1"; $env:VITE_GLYPH_DEBUG = "1"
    $keyFile = Join-Path $env:USERPROFILE ".config\glyph\debug-access-token"
    if (-not (Test-Path $keyFile)) { throw "missing $keyFile (the test server's access key)" }
    $env:GLYPH_DEBUG_TOKEN = (Get-Content $keyFile -Raw).Trim()
}
else { Remove-Item Env:GLYPH_DEBUG, Env:VITE_GLYPH_DEBUG, Env:GLYPH_DEBUG_TOKEN -ErrorAction SilentlyContinue }
if ($HyperOS -or $OriginOS) { $Fast = $true }
if ($Fast) { $Release = $true }
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android\Sdk" }
if (-not $env:ANDROID_NDK_HOME) {
    $ndk = Get-ChildItem (Join-Path $sdk "ndk") -Directory | Sort-Object Name -Descending | Select-Object -First 1
    $env:ANDROID_NDK_HOME = $ndk.FullName
}
# bindgen (rquickjs-sys) needs libclang: take the pip `libclang` package if
# LIBCLANG_PATH is not set (pip install --user libclang).
if (-not $env:LIBCLANG_PATH) {
    $pipClang = Get-ChildItem (Join-Path $env:APPDATA "Python\Python*\site-packages\clang\native") -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($pipClang) { $env:LIBCLANG_PATH = $pipClang.FullName }
}
# The pip libclang has no clang headers (stdbool.h): use the NDK's.
if (-not $env:C_INCLUDE_PATH) {
    $ndkInc = Get-ChildItem (Join-Path $env:ANDROID_NDK_HOME "toolchains\llvm\prebuilt\windows-x86_64\lib\clang\*\include") -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($ndkInc) { $env:C_INCLUDE_PATH = $ndkInc.FullName }
}
$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -and (Test-Path $cargoBin)) { $env:PATH = "$cargoBin;$env:PATH" }
# Gradle 8 runs on JDK <= 24; Android Studio's runtime fits.
$jbr = "C:\Program Files\Android\Android Studio\jbr"
if (Test-Path $jbr) { $env:JAVA_HOME = $jbr }

$android = Join-Path $root "mobile\android"
$jni = Join-Path $android "app\src\main\jniLibs"
$targets = $Abi | ForEach-Object { @("-t", $_) }
Push-Location $root
try {
    if ($SkipUi) {
        if (-not $Test -or -not (Test-Path "glyph-ui\dist\index.html")) { throw "Missing shared test UI" }
    } else {
        npm --prefix (Join-Path $root "glyph-ui") run build
        if ($LASTEXITCODE -ne 0) { throw "glyph-ui build failed" }
    }
    # Written out per branch: PowerShell mangles a splatted "--release".
    if ($Fast) {
        & cargo ndk @targets -P 26 -o $jni build -p glyph-android --profile fast
    } elseif ($Release) {
        & cargo ndk @targets -P 26 -o $jni build -p glyph-android --release
    } else {
        & cargo ndk @targets -P 26 -o $jni build -p glyph-android
    }
    if ($LASTEXITCODE -ne 0) { throw "cargo ndk failed" }
} finally { Pop-Location }

Push-Location $android
try {
    $task = if ($Test) { "assemblePreview" } elseif ($Release) { "assembleRelease" } else { "assembleDebug" }
    $gradleArgs = @($task)
    if ($HyperOS) { $gradleArgs += "-Phyperos" }
    if ($OriginOS) { $gradleArgs += "-Poriginos" }
    & .\gradlew.bat @gradleArgs
    if ($LASTEXITCODE -ne 0) { throw "gradle failed" }
    $outApk = $null
    if ($HyperOS -or $OriginOS) {
        $ver = ((Get-Content (Join-Path $root "Cargo.toml") -Raw) -match '(?m)^version\s*=\s*"([^"]+)"') | Out-Null
        $verStr = $Matches[1]
        $variantDir = if ($Test) { "preview" } else { "release" }
        $oem = if ($HyperOS) { "hyperos" } else { "originos" }
        $suffix = if ($Test) { "-test" } else { "" }
        $srcApk = Get-ChildItem "app\build\outputs\apk\$variantDir\*.apk" | Where-Object { $_.Name -notlike "glyph-*-android-*.apk" -and $_.Name -notlike "glyph-*-xiaomi-rear*.apk" } | Select-Object -First 1
        $outApk = Join-Path $srcApk.DirectoryName "glyph-$verStr-android-$oem$suffix.apk"
        Copy-Item $srcApk.FullName $outApk -Force
        Write-Host "$oem APK: $outApk"
    }
    if ($Run) {
        $adb = Join-Path $sdk "platform-tools\adb.exe"
        $variant = if ($Test) { "preview" } elseif ($Release) { "release" } else { "debug" }
        $apk = if ($outApk) { Get-Item $outApk } else { Get-ChildItem "app\build\outputs\apk\$variant\*.apk" | Select-Object -First 1 }
        & $adb install -r $apk.FullName
        $id = if ($HyperOS) { "com.luna.music" } elseif ($OriginOS) { "com.apple.android.music" } elseif ($Test) { "app.glyph.test" } else { "app.glyph" }
        & $adb shell am start -n "$id/app.glyph.MainActivity"
    }
} finally { Pop-Location }
