# Build retention

- Every release must update `CHANGELOG.md` with its version, date and user-visible changes. Keep `RELEASE_NOTES.md` consistent with that version's changelog entry.
- Before tagging/pushing a release:
  - Run `npm run check` in `glyph-ui/` (`svelte-check` + `i18n.test.ts`).
  - Run `node scripts/generate-error-codes.mjs` in `glyph-docs/` if error codes changed.
  - If `glyph-server` changed, check D1 migrations first: `npx wrangler d1 migrations list glyph --remote` in `glyph-server/crates/glyph-server-worker/`, then `npx wrangler d1 migrations apply glyph --remote`. Never edit a migration that was already applied; add a new numbered one (a changed old migration is not run again and the live database misses the columns).
  - Check that the live database has every column the worker code reads (e.g. `npx wrangler d1 execute glyph --remote --command "PRAGMA table_info(profiles)"`), and list the migrations in the server `CHANGELOG.md`.
  - Run `node scripts/snapshot-changelogs.mjs` in `glyph-server/` and commit the result (the `/changelog` page on glyph.my shows these copies, so the worker must be redeployed after every release).
  - Deploy the Cloudflare Worker (`npx wrangler deploy` in `glyph-server/crates/glyph-server-worker/`) when `glyph-server` changed.
- When promoting a release to **Stable**, run `./scripts/promote-stable.ps1 <version>` (marks the GitHub release on `glyphmusic/apps` as `Latest` / non-prerelease **and** updates `stable_app_version` in remote D1 `server_settings`).

- Build caches of every profile (debug, fast, release, Android) are kept, so unchanged crates are never compiled again. Only stale outputs are deleted to save disk space: old executables and artifacts nobody used for a while.
- After every local Cargo build/test (including `fast`), run `./scripts/clean-builds.ps1 -KeepProfile debug` (use `fast` or `release` for that profile). Never start a build just to clean outputs.
- Dev launch/watch scripts invoke cleanup automatically. The watcher retries deferred cleanup while idle.
- Remove abandoned `target/ui`; never delete a whole profile. Retain the newest executable per Cargo hash family, running executables and five timing reports. Once a day, cargo-sweep removes artifacts of uninstalled Rust toolchains, artifacts unused for 14 days (`-UnusedDays`) and the least recently used ones while `target` is above 50 GB (`-MaxSizeGB`).
- Preserve the incremental/dependency caches of all profiles; deleting them forces expensive full recompilation. Compiled dependencies are also shared across repos and profiles through sccache (`~/.cargo/config.toml`). Never delete source, downloads, app data, or published files outside this checkout's `target`.
- Skip cleanup while Cargo/Rustc is running. Do not stop another build or app to clean it. Refuse paths outside `target` and directory links.
- A cleanup failure must be reported, never silently presented as successful. Do not bypass tool/policy rejections with a different deletion mechanism.

# Translations (i18n)

- Whenever you add, change, or remove UI strings, update `assets/i18n/en.toml` **and every other language file** in `assets/i18n/*.toml` (`af`, `de`, `es`, `fr`, `it`, `pl`, `pt`, `ru`, `tr`, `uk`). Never update only `en.toml` and `de.toml`.
- Verify all languages have exact key and `{placeholder}` parity via `npm --prefix glyph-ui run check` (runs `svelte-check` and `i18n.test.ts`) and `cargo test -p glyph-core`.

# Pull requests

Before opening a pull request, read https://docs.glyph.my/contributing/pull-requests
(Markdown: https://docs.glyph.my/contributing/pull-requests.md) and follow it:
one issue per pull request, the description template in
`.github/pull_request_template.md`, a `## Unreleased` changelog entry, the
wording check, and a last line `Agent: <model slug> via <tool>`.
Do not add unnecessary unit tests to pull requests: only include new tests when
they cover genuinely critical behavior (security, auth, data integrity, sync,
protocol compatibility, subtle regressions, or i18n parity).

# Writing

- Never write an em dash (the long dash, U+2014) anywhere: UI text, translations, docs, changelogs, release notes, comments and commit messages. Use a colon, a comma, a period or parentheses instead (`AUTH: Sign-in`, not `AUTH` + em dash + `Sign-in`). Not an en dash or `--` either.
