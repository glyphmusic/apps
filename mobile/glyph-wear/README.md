# Glyph for Wear OS

The Glyph app for watches (Galaxy Watch 4 and newer, Pixel Watch and other
Wear OS 3+ watches). It is a remote: it controls Glyph on your phone or
computer. It does not play music itself.

## What it does

- **Sign in with a code.** The watch shows a code. Type it in Glyph on your
  phone or computer under Settings › Account › Devices.
- **Devices.** Lists the Glyph apps of your account and what they play.
- **Player.** Play, pause, next and previous. The song's progress runs around
  the edge of the screen. Turn the bezel or crown to change the volume.
- **Tile.** A tile on the watch face carousel with the song and the buttons.
- English and German.

The watch talks to the Glyph server itself (`api.glyph.my`), over Wi-Fi, LTE
or the phone's Bluetooth link. It uses the same remote playback as the
desktop and phone apps (`/v1/devices/playback/*`). It reports itself with the
platform `wearos`, so the other apps do not offer it as a speaker.

## Build

Needs JDK 17+ and the Android SDK (`local.properties` or `ANDROID_HOME`).

```
./gradlew assembleDebug          # app/build/outputs/apk/debug
./gradlew testDebugUnitTest
./gradlew assembleRelease        # CI signs it with the Glyph release key
```

Icons come from `assets/icons/ui` via `python scripts/wear_icons.py`.

## Install on a Galaxy Watch

1. On the watch: Settings › About watch › Software › tap Software version 5
   times (developer options), then Developer options › ADB debugging and
   Wireless debugging on.
2. Wireless debugging › Pair new device shows an address and a code. On the
   computer: `adb pair <address>` with that code, then
   `adb connect <ip>:<port>` (the port shown on the Wireless debugging page).
3. `adb install glyph-<version>-wearos.apk`

## Test on the emulator without a real account

`tools/mock_server.py` fakes the Glyph server with a few devices.

```
python tools/mock_server.py
./gradlew assembleDebug -PglyphServer=http://10.0.2.2:8799
```

Open `http://127.0.0.1:8799/mock/approve` to approve the code. More switches
are listed at the top of the script. Screenshots of every screen are in
`shots/`.
