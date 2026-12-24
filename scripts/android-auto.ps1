# Opens Android Auto as a window on this PC, no phone or car needed: starts the
# virtual phone "Glyph_Auto" and connects Google's Desktop Head Unit (DHU) to it.
#   ./scripts/android-auto.ps1                 # start (or reconnect) the car window
#   ./scripts/android-auto.ps1 -Apk <path>     # also install this Glyph APK (x86_64)
#   ./scripts/android-auto.ps1 -Command "screenshot C:/tmp/car.png"  # DHU console command
#   ./scripts/android-auto.ps1 -Screen default_wide   # another car: default_1080p, default_6in, rotary, ...
#   ./scripts/android-auto.ps1 -Stop           # close the window and the virtual phone
#
# Set up once (already done on the maintainer's PC):
#   sdkmanager "system-images;android-36;google_apis_playstore;x86_64"
#   sdkmanager --channel=1 "extras;google;auto"        # DHU 2.1
#   avdmanager create avd -n Glyph_Auto -k "system-images;android-36;google_apis_playstore;x86_64" -d pixel_2
#   Android Auto itself (x86_64 bundle, adb install-multiple), in its settings: tap
#   "Version" ten times, then Developer settings > Unknown sources.
# "Communication error 14": the certificate inside Android Auto has expired.
# Install a newer Android Auto (18.2 works until 2027-03-18).
param([string]$Apk, [string]$Command, [switch]$Stop, [int]$Port = 5570,
    [string]$Screen = "default_720p")
$ErrorActionPreference = "Stop"
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android\Sdk" }
$adb = Join-Path $sdk "platform-tools\adb.exe"
$dhuDir = Join-Path $sdk "extras\google\auto"
$state = Join-Path $env:LOCALAPPDATA "glyph-auto"
$commands = Join-Path $state "commands.txt"
$serial = "emulator-$Port"
$gearhead = "com.google.android.projection.gearhead"
New-Item -ItemType Directory -Force $state | Out-Null

function Invoke-Phone([string]$Line) { & $adb -s $serial shell $Line 2>$null }
function Test-Booted { "$(Invoke-Phone 'getprop sys.boot_completed')".Trim() -eq "1" }
function Test-Server { [bool](Invoke-Phone "netstat -ltn | grep ':5277 .*LISTEN'") }
# The DHU writes its own log late, so the phone says whether a car connected.
function Test-Connected([string]$Since) { [bool](Invoke-Phone "logcat -d -T '$Since' | grep SSL_SUCCESS") }
function Close-Window {
    Get-Process desktop-head-unit -ErrorAction SilentlyContinue | Stop-Process -Force
    Get-CimInstance Win32_Process -Filter "Name='pwsh.exe' OR Name='powershell.exe'" |
        Where-Object { $_.CommandLine -match 'glyph-auto\\run-dhu\.ps1' -and $_.ProcessId -ne $PID } |
        ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
}
# Taps the element with this text; its place comes from the screen's own layout.
function Invoke-Tap([string]$Text) {
    foreach ($try in 1..15) {
        Invoke-Phone "uiautomator dump /sdcard/glyph-auto.xml" | Out-Null
        $xml = "$(Invoke-Phone 'cat /sdcard/glyph-auto.xml')"
        $node = [regex]::Match($xml, "<node [^>]*(?:text|content-desc)=`"$([regex]::Escape($Text))`"[^>]*bounds=`"\[(\d+),(\d+)\]\[(\d+),(\d+)\]`"")
        if ($node.Success) {
            $b = 1..4 | ForEach-Object { [int]$node.Groups[$_].Value }
            Invoke-Phone "input tap $([int](($b[0] + $b[2]) / 2)) $([int](($b[1] + $b[3]) / 2))" | Out-Null
            return
        }
        Start-Sleep 1
    }
    throw "'$Text' is not on the virtual phone's screen"
}

if ($Command) { Add-Content $commands $Command; return }
if ($Stop) { Close-Window; & $adb -s $serial emu kill | Out-Null; return }

if (-not (Test-Booted)) {
    if (-not ((& $adb devices) -match $serial)) {
        Write-Host "Starting the virtual phone (takes a few minutes)..."
        Start-Process (Join-Path $sdk "emulator\emulator.exe") -ArgumentList "-avd", "Glyph_Auto", "-no-snapshot", "-feature", "-QuickbootFileBacked", "-no-boot-anim", "-port", $Port -WindowStyle Hidden
    }
    $until = (Get-Date).AddMinutes(8)
    while (-not (Test-Booted)) {
        if ((Get-Date) -gt $until) { throw "The virtual phone did not start within 8 minutes" }
        Start-Sleep 3
    }
    Start-Sleep 20 # Android still starts its own apps.
}
# "... isn't responding" would cover the page the script taps on.
Invoke-Phone "settings put global hide_error_dialogs 1; svc power stayon true" | Out-Null
if ("$(Invoke-Phone 'dumpsys window windows | grep -c -E "Application (Not Responding|Error)"')".Trim() -notin "", "0") { Invoke-Tap "Wait" }
if ($Apk) {
    & $adb -s $serial install -r -t (Resolve-Path $Apk).Path
    if ($LASTEXITCODE -ne 0) { throw "Installing $Apk failed" }
}
function Start-Server {
    if (-not (Test-Server)) {
        Invoke-Phone "am start -n $gearhead/.companion.settings.DefaultSettingsActivity" | Out-Null
        Invoke-Tap "More options"
        Invoke-Tap "Start head unit server"
        foreach ($i in 1..10) { if (Test-Server) { break }; Start-Sleep 1 }
        if (-not (Test-Server)) { throw "Android Auto's head unit server did not start" }
        Invoke-Phone "input keyevent KEYCODE_HOME" | Out-Null
    }
    & $adb -s $serial forward tcp:5277 tcp:5277 | Out-Null
}

# The DHU reads its console from commands.txt, so scripts can send it commands (-Command).
Set-Content $commands ""
$runner = Join-Path $state "run-dhu.ps1"
Set-Content $runner @"
Set-Location '$dhuDir'
Get-Content '$commands' -Wait -Tail 0 | & '$dhuDir\desktop-head-unit.exe' -c '$dhuDir\config\$Screen.ini' *> '$state\dhu.log'
"@
$shell = (Get-Process -Id $PID).Path
foreach ($attempt in 1..2) {
    Close-Window
    # A connection that hangs only recovers with Android Auto started anew.
    if ($attempt -eq 2) { Invoke-Phone "am force-stop $gearhead" | Out-Null; Start-Sleep 2 }
    Start-Server
    Set-Content "$state\dhu.log" ""
    $since = "$(Invoke-Phone "date '+%m-%d %H:%M:%S.000'")".Trim()
    Start-Process $shell -ArgumentList "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$runner`"" -WindowStyle Hidden
    foreach ($i in 1..20) {
        Start-Sleep 2
        if (Test-Connected $since) { Write-Host "Android Auto is connected."; return }
    }
}
Write-Warning "The window is open but not connected: see $state\dhu.log and the virtual phone's screen."
