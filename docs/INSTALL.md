# Install Glyph

[Download Glyph](https://glyph.my/download) or choose a file from
[GitHub Releases](https://github.com/glyphmusic/apps/releases).
Replace `<version>` with the release number.

| Platform | Install as an app | Portable archive |
|---|---|---|
| Windows x64 | `glyph-<version>-windows-x64-setup.exe` | `glyph-<version>-x86_64-pc-windows-msvc.zip` |
| macOS Apple Silicon | `glyph-<version>-macos-arm64.dmg` | `glyph-<version>-aarch64-apple-darwin.tar.gz` |
| macOS Intel | `glyph-<version>-macos-x64.dmg` | `glyph-<version>-x86_64-apple-darwin.tar.gz` |
| Linux x64 | `glyph-<version>-linux-x64.deb` / `.rpm` / `.AppImage` | `glyph-<version>-x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | `glyph-<version>-linux-arm64.deb` / `.rpm` / `.AppImage` | `glyph-<version>-aarch64-unknown-linux-gnu.tar.gz` |
| Android (preview) | `glyph-<version>-android.apk` | |
| Wear OS | `glyph-<version>-wearos.apk` | |
| iPhone and iPad (preview) | `glyph-<version>-ios.ipa` | |

## Platform notes

- **Windows**. Run the installer or extract the portable archive. Glyph includes an updater and taskbar controls for liking songs and controlling playback.
- **macOS**. Open the disk image and drag Glyph into Applications. If macOS blocks the first launch because the app is not notarized, go to System Settings > Privacy & Security > Open Anyway.
- **Linux**. Install the package with your package manager, for example `sudo apt install ./glyph-<version>-linux-x64.deb` or `sudo dnf install ./glyph-<version>-linux-x64.rpm`. To run the AppImage without installing, make it executable with `chmod +x` first. It updates in place.
- **Android**. Releases may also include APKs with the suffix `-hyperos` or `-originos` for those systems.
- **iPhone and iPad**. Download the IPA and install it with a sideload tool such as AltStore or Sideloadly, using your Apple ID. Glyph is not in the App Store. After install, open Settings, General, VPN & Device Management and trust the developer profile if iOS asks. The Web App on the Home Screen remains available if you prefer the browser.

## Verify a download

The in-app updater installs only signed releases. For manual verification,
download the release's `SHA256SUMS.txt` and `SHA256SUMS.txt.minisig` alongside
the [Glyph release key](../release-key.pub). Verify the signature with Minisign.

```bash
minisign -Vm SHA256SUMS.txt -p release-key.pub
```

Compare the SHA-256 hash of your download with its entry in the verified file.
Older releases provide individual `.sha256` files. Versions before 0.2.2 need
one manual upgrade to read the new manifest.
