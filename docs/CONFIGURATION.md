# Configure Glyph

Everything works without configuration. To change the server, language or add your own
API keys, copy [config.example.toml](../config.example.toml) to:

- Linux: `~/.config/glyph/config.toml`
- macOS: `~/Library/Application Support/glyph/config.toml`
- Windows: `%APPDATA%\glyph\config.toml`

Environment variables (`GLYPH_SERVER_URL`, `GLYPH_YOUTUBE_KEY`, …) override the file and are never written back.

## Listening preferences

- Choose an output device, select a loudness level (Loud, Normal or Quiet) and adjust the equalizer presets.
- Explicit tracks carry an E badge. You can hide them in settings.
- Glyph uses word-level lyrics from Apple Music, Musixmatch or lrc.red when available and falls back to line-synced lyrics from LRCLIB.
- Spotify supplies metadata for search results. Playback depends on the available audio sources.
- Playlist codes start with `glyph:playlist:`. Share the whole code as text. For sync across devices, see [accounts](ACCOUNTS.md).

## Server

Leave `server_url` empty to use the public Glyph server. Set it to the URL of
your own [Glyph server](https://github.com/glyphmusic/server) to use that instance.
Set `server_url = "off"` to query providers directly with your own keys.

## Download concurrency and source enforcement

`config.toml` controls offline download admission across all lists:

```toml
[audio]
download_parallelism = 5 # maximum, clamped to 1..10
download_adaptive = true # slow: 1; unknown/standard: up to 3; fast: configured maximum
```

There are no UI controls for these two limits. Data saver caps admission at one.
Network changes affect new transfers. Running downloads finish normally.

In Playback > Sources, **Use YouTube only** requires the selected Local or Server
method for new lookups. The server receives `youtube_only = true`, searches a
bounded set of variants with extra time, and does not fall back to previews or
other providers when no match is found. The corresponding TOML key is
`providers.youtube_only`. `providers.youtube_mode` selects `"local"` or `"server"`.
