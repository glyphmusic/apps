// Playlist links in the web player. A browser cannot read other music sites
// itself, so the Glyph server reads the list: up to 100 songs. Longer lists
// are read by the apps on the device.
import { t } from "../i18n.svelte";
import { server } from "./web-server";
import type { Track } from "./types";

const ID = /^[\w-]{1,64}$/;

/** What the link is (`spotify/playlist`), or null when the server cannot read it (server import.rs parse_url). */
export function parseImportLink(text: string): string | null {
  const raw = text.trim();
  if (raw.startsWith("spotify:playlist:")) return ID.test(raw.slice(17)) ? "spotify/playlist" : null;
  let url: URL;
  try { url = new URL(raw); } catch { return null; }
  if (!/^https?:$/.test(url.protocol)) return null;
  const segs = url.pathname.split("/").filter(Boolean);
  const after = (name: string) => { const i = segs.indexOf(name); return i >= 0 ? segs[i + 1] ?? "" : ""; };
  switch (url.hostname.replace(/^www\./, "").toLowerCase()) {
    case "open.spotify.com":
    case "play.spotify.com": return ID.test(after("playlist")) ? "spotify/playlist" : null;
    case "music.apple.com": {
      const id = segs[segs.length - 1] ?? "";
      if (segs.length < 3 || segs.length > 4 || segs[0].length !== 2) return null;
      if (segs[1] === "playlist" && /^pl\.[\w-]{1,64}$/.test(id)) return "apple/playlist";
      return segs[1] === "album" && /^\d{1,20}$/.test(id) ? "apple/album" : null;
    }
    case "deezer.com":
      if (/^\d+$/.test(after("playlist"))) return "deezer/playlist";
      return /^\d+$/.test(after("profile") || after("user")) ? "deezer/favorites" : null;
    case "youtube.com":
    case "m.youtube.com":
    case "music.youtube.com":
    case "youtu.be": return ID.test(url.searchParams.get("list") ?? "") ? "youtube/playlist" : null;
    case "soundcloud.com":
    case "m.soundcloud.com": return segs.length >= 1 && segs.length <= 3 && !["discover", "search", "you", "stream", "upload", "settings", "charts", "pages"].includes(segs[0]) ? "soundcloud" : null;
    case "last.fm":
    case "lastfm.de":
    case "lastfm.com": return ID.test(after("user")) ? "lastfm/loved" : null;
    default: return null;
  }
}

/** Reads a list of up to 100 songs. Errors are texts for people. */
export async function readImportLink(link: string): Promise<{ name: string; tracks: Track[]; cover: string | null }> {
  if (!parseImportLink(link)) throw new Error(t("import.web_unknown"));
  const page = await server.importList(link.trim());
  if (page.next_offset != null) throw new Error(t("import.web_limit"));
  if (!page.tracks?.length) throw new Error(t("import.empty"));
  return { name: page.name, tracks: page.tracks, cover: page.cover ?? null };
}
