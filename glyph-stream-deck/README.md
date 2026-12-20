# Glyph for Stream Deck

Control [Glyph](https://glyph.my) with an Elgato Stream Deck (Windows and macOS, Stream Deck 7.1 or newer).

| Key | What it does |
| --- | --- |
| Song | shows the cover and progress, press to play or pause |
| Play / Pause, Next, Previous | playback |
| Like | adds the song to Liked Songs or removes it |
| Volume up, Volume down, Mute | volume in Glyph, hold to keep going |
| Sound output | switches between two outputs you pick, or goes through all of them |
| Shuffle, Repeat | on, off, one song |
| Playlist | plays a playlist, shuffled if you like |

## Setup

1. In Glyph, turn on **Settings > Integrations > Stream Deck**.
2. Download `glyph-<version>-stream-deck.streamDeckPlugin` from the
   [releases](https://github.com/glyphmusic/apps/releases) and open it.
3. Drag the keys from the **Glyph** group onto your Stream Deck.

Grey keys mean that Glyph is closed or the switch is off.

## How it works

While the switch is on, Glyph opens a small server on `127.0.0.1` with a random
port and writes port and token to `stream-deck.json` in its data folder. The
plugin reads that file. Nothing goes through the Glyph server. The other side
lives in `crates/glyph-app/src/deck.rs`.

## Development

Every desktop release of Glyph packs this folder (`.github/workflows/release.yml`)
with the version of the app.

Plain JavaScript without dependencies or a build step.

```bash
npx @elgato/cli link my.glyph.streamdeck.sdPlugin     # use this folder in Stream Deck
npx @elgato/cli restart my.glyph.streamdeck           # after a change
npx @elgato/cli validate my.glyph.streamdeck.sdPlugin
npx @elgato/cli pack my.glyph.streamdeck.sdPlugin     # makes the .streamDeckPlugin file
```
