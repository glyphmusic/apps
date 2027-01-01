# Develop Glyph

Glyph uses Rust, Tauri and Svelte. See the [app architecture](TAURI.md)
for the desktop and Android interfaces and [web guide](WEB.md) for browser development.

## Build from source

Install stable Rust (1.85 or newer), Node.js and npm. On Debian or Ubuntu,
install the Linux dependencies first.

```bash
sudo apt-get install libwebkit2gtk-4.1-dev libsoup-3.0-dev librsvg2-dev libayatana-appindicator3-dev libgtk-3-dev libasound2-dev libdbus-1-dev libssl-dev pkg-config
```

From the repository root, build the frontend and desktop binary.

```bash
npm --prefix glyph-ui install
npm --prefix glyph-ui run build
cargo build --release -p glyph-tauri
```

## Fast Windows development

| Command | Purpose |
|---|---|
| `./scripts/run-dev.ps1` | Build and open the desktop app |
| `./scripts/run-dev.ps1 -NoBuild` | Restart the existing debug binary |
| `./scripts/dev-watch.ps1` | Rebuild on edits and restart after successful builds |
| `./scripts/run-dev.ps1 -Check` | Check Rust without linking or launching |
| `./scripts/run-dev.ps1 -Timings` | Collect HTML reports in `target/cargo-timings/` |

The scripts share the Cargo cache and one `glyph-run.exe`. They use half the
logical CPUs, capped at four jobs. Set `CARGO_BUILD_JOBS` to override the limit.
For a cross-platform check, run `cargo check -p glyph-tauri`.

Windows builds use rust-lld. The dev profile optimizes workspace crates at
level 1 and codecs and FFT at level 3. To enable source-level debugging, run
`cargo build -p glyph-tauri --config 'profile.dev.package.glyph-tauri.debug=1'`.

With Glyph closed, run `./scripts/measure-startup.ps1` for three process-to-window measurements. This opens and closes only its own test instances and reports the median. It does not measure server/feed readiness. Startup logs separately mark platform, font, window, library and audio initialization. Settings load once alongside platform initialization, translations load per language, and library/audio initialize independently. The optional splash preserves its original 2.9-second animation.

The `fast` profile is for local tests with release-level optimization but without LTO (`cargo build --profile fast -p glyph-tauri`). Own workspace crates inherit incremental code generation. Third-party dependencies use compact non-incremental artifacts. LTO is explicitly `"off"` so local ThinLTO is disabled as well. It uses `target/fast`, separate from `target/debug`. Use one profile consistently for an edit cycle instead of alternating and rebuilding both. Normal `dev` uses less optimization for frequently edited code and is preferable for UI iteration.

## Automatic build retention

Launch, check and watch scripts run `scripts/clean-builds.ps1` automatically.
Cleanup waits while a compiler is active. The watcher retries once a minute.
After direct Cargo commands on Windows, run
`./scripts/clean-builds.ps1 -KeepProfile debug`, substituting `fast` or
`release` for the profile you used.

The script keeps build profiles, active caches, running apps and the five
latest timing reports. It removes stale artifacts and the obsolete `target/ui`
directory. Use `-Plan` to list candidates or `-WhatIf` to simulate cleanup.
The script rejects linked directories and paths outside this checkout's target directory.

## Project layout

| Path | Contents |
|---|---|
| `crates/glyph-tauri/` | The Tauri desktop shell (binary `glyph`) |
| `crates/glyph-app/` | Shared commands and application state |
| `crates/glyph-android/` | Android bridge |
| `crates/glyph-ios/` | iOS bridge |
| `mobile/ios/` | iPhone and iPad WKWebView app |
| `glyph-ui/` | The Svelte frontend shared across desktop, web, Android and iOS |
| `crates/glyph-core` | Providers, search, library, config, sync |
| `crates/glyph-audio` | Playback engine, crossfade, equalizer, loudness |
| `crates/glyph-protocol` | Types shared with the server |
| `assets/` | Fonts, icons, translations |
| `docs/` | Interfaces, account docs, and screenshots |

## License

Dual-licensed under [MIT](../LICENSE-MIT) or [Apache-2.0](../LICENSE-APACHE), at your option.
