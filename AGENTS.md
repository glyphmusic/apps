# Releases

- In the Glyph workspace, read [PUBLISH.md](../PUBLISH.md) before any release, deployment or Stable promotion. Start independent tasks together and use CI for routine tests.
- Update the dated `CHANGELOG.md` entry and `RELEASE_NOTES.md` together. Coordinate shared snapshots, D1 and Worker deployment with the Server repo. Use `scripts/promote-stable.ps1` for an explicitly requested Stable promotion.

# Build retention

- Build caches of every profile (debug, fast, release, Android) are kept, so unchanged crates are never compiled again. Only stale outputs are deleted to save disk space: old executables and artifacts nobody used for a while.
- After every local Cargo build/test (including `fast`), run `./scripts/clean-builds.ps1 -KeepProfile debug` (use `fast` or `release` for that profile). Never start a build just to clean outputs.
- Dev launch/watch scripts invoke cleanup automatically. The watcher retries deferred cleanup while idle.
- Remove abandoned `target/ui`; never delete a whole profile. Retain the newest executable per Cargo hash family, running executables and five timing reports. Once a day, cargo-sweep removes artifacts of uninstalled Rust toolchains, artifacts unused for 14 days (`-UnusedDays`) and the least recently used ones while `target` is above 50 GB (`-MaxSizeGB`).
- Preserve the incremental/dependency caches of all profiles; deleting them forces expensive full recompilation. Only incremental folders no build touched for 3 days (`-IncrementalDays`) are removed: rustc never deletes old ones itself and they grow past 100 GB. Compiled dependencies are also shared across repos and profiles through sccache (`~/.cargo/config.toml`). Never delete source, downloads, app data, or published files outside this checkout's `target`.
- Skip cleanup while Cargo/Rustc is running. Do not stop another build or app to clean it. Refuse paths outside `target` and directory links.
- A cleanup failure must be reported, never silently presented as successful. Do not bypass tool/policy rejections with a different deletion mechanism.

# Translations (i18n)

- Whenever you add, change, or remove UI strings, update `assets/i18n/en.toml` **and every other language file** in `assets/i18n/*.toml` (`af`, `de`, `es`, `fr`, `it`, `pl`, `pt`, `ru`, `tr`, `uk`). Never update only `en.toml` and `de.toml`.
- Verify key and `{placeholder}` parity for all languages. CI on main runs `npm --prefix glyph-ui run check` and includes `glyph-core` in the Rust test suite. Use a focused local check when diagnosing a failure.

# Pull requests

Before opening a pull request, read https://docs.glyph.my/contributing/pull-requests
(Markdown: https://docs.glyph.my/contributing/pull-requests.md) and follow it:
one issue per pull request, the description template in
`.github/pull_request_template.md`, a `## Unreleased` changelog entry, the
wording check, and a last line `Agent: <model slug> via <tool>`.
Do not add unnecessary unit tests to pull requests: only include new tests when
they cover genuinely critical behavior (security, auth, data integrity, sync,
protocol compatibility, subtle regressions, or i18n parity).

# Animation quality

- Inspect UI transitions at normal speed and frame by frame in both directions. Compare the first and last moving frames with the actual resting UI. Check position, size, corner radii, artwork, gradients, text, controls and clipping for jumps, duplicate layers or flashes.
- For interactive transitions, check a short drag and return, a longer drag and release, a flick, cancellation and reversal mid-animation. The UI should follow the finger and continue from the release frame. Check reduced motion and the first opening with cold assets.
- Verify frame pacing separately from video playback. State the tested platform, disclose retimed footage and report any unverified cases.

# Corner radii

Use only these four tokens from `glyph-ui/src/app.css` across desktop, compact,
Music and Liquid Glass. Do not add a radius, hardcode pixel corners in a
component, or introduce a different scale for a single screen.

| Token | Size | Use |
| --- | --- | --- |
| `--corner-sm` | 4 px | Small icons, badges, thumbnails up to 48 px |
| `--corner-control` | 6 px | Buttons, inputs, navigation, menu rows |
| `--corner-md` | 8 px | Album covers, cards, menus |
| `--corner-lg` | 12 px | Dialogs, sheets, large panels |

Use `var(...)` in CSS. For numeric props use 4, 6, 8 or 12 via `cornerPx`.
Match placeholders and overlays to their content. Step down for inset
surfaces. Use `0` on flush edges and `inherit` for matching layers.
Keep artist pictures, avatars, play and adjacent save buttons, verified
badges, colour swatches, dots, spinners, switch knobs and rails fully round.
Theme scaling and animation interpolation may vary these values at runtime.

# Writing

- Never write an em dash (the long dash, U+2014) anywhere: UI text, translations, docs, changelogs, release notes, comments and commit messages. Use a colon, a comma, a period or parentheses instead (`AUTH: Sign-in`, not `AUTH` + em dash + `Sign-in`). Not an en dash or `--` either.
