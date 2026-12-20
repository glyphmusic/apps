// The settings pages (settings/modal.rs page_info, subtabs, OPTIONS and the
// groups of settings/nav.rs). Shared by the desktop modal and the phone
// settings: a page body is a component with an optional `sub` prop (the
// selected sub-tab); on desktop the modal keeps the sub-tab in `sui.sub`.
import type { LazyLoader } from "../lazy.svelte";
import { app, type SettingsPage } from "../state.svelte";
import { t } from "../i18n.svelte";
import { pl } from "./plugins-state.svelte";
import { onWeb } from "../web";
import { isMobile, onPhone } from "./util";
import { adv, pageAdvanced } from "./advanced.svelte";

/** Every page, in the order of the nav (nav.rs groups: preferences, then the app). */
export const PAGES: SettingsPage[] = [
  "overview", "playback", "audio", "appearance", "notifications",
  "account", "server", "integrations",
  "migrate", "transfer", "storage",
  "system", "plugins", "status", "about",
];

/** Nav groups: label key and pages (nav.rs `groups`). */
export const GROUPS: { label: string; pages: SettingsPage[] }[] = [
  { label: "", pages: ["overview"] },
  { label: "sp.group.prefs", pages: ["playback", "audio", "appearance", "notifications"] },
  { label: "sp.group.connect", pages: ["account", "server", "integrations"] },
  { label: "sp.group.data", pages: ["migrate", "transfer", "storage"] },
  { label: "sp.group.app", pages: ["system", "plugins", "status", "about"] },
];

/** Extra words the nav search finds a page by (nav.rs `groups`). */
export const PAGE_WORDS: Record<SettingsPage, string> = {
  overview: "overview übersicht schnell quick wichtig important home allgemein general",
  playback: "sources source quelle youtube soundcloud priority radio quality qualität audio player mausrad wheel zen hotkey taste geschmack mixes recommendations empfehlungen collaborative server",
  audio: "equalizer eq bass treble höhen tiefen klang sound preset teilen share import export code datei file",
  appearance: "language sprache theme ascii cover glow visualizer textgröße text size",
  account: "account konto login sign in anmelden sync devices geräte handle passkey profile profil privacy privatsphäre picture bild banner public öffentlich",
  server: "url api key keys schlüssel",
  system: "system autostart startup start boot tray systray hintergrund background",
  notifications: "notifications benachrichtigungen mitteilungen push update version release releases neu new artist künstler follow folgen",
  integrations: "discord rich presence integration integrations status activity listening mcp ai assistant claude stream deck elgato",
  plugins: "plugin plugins erweiterungen extensions addons themes github community",
  storage: "cache download downloads speicher ordner folder lokal local",
  migrate: "transfer übertragen umzug move import spotify youtube soundcloud deezer last.fm lastfm apple bandcamp tidal library bibliothek playlists",
  transfer: "backup export import share teilen code datei file",
  status: "status störung outage down offline problem problems probleme ausfall works funktioniert github server incident",
  about: "update version support hilfe help",
};

const INFO: Record<SettingsPage, [string, string, string]> = {
  overview: ["sp.overview", "sp.overview.sub", "sliders-horizontal"],
  playback: ["sp.playback", "sp.playback.sub", "play"],
  audio: ["sp.eq", "sp.eq.sub", "volume-2"],
  appearance: ["sp.appearance", "sp.appearance.sub", "palette"],
  account: ["sp.account", "sp.account.sub", "user-round"],
  server: ["sp.server", "sp.server.sub", "server"],
  storage: ["sp.storage", "sp.storage.sub", "database"],
  transfer: ["sp.transfer", "sp.transfer.sub", "copy"],
  migrate: ["sp.migrate", "sp.migrate.sub", "arrow-right-left"],
  integrations: ["sp.integrations", "sp.integrations.sub", "link-2"],
  plugins: ["sp.plugins", "sp.plugins.sub", "puzzle"],
  status: ["sp.status", "sp.status.sub", "activity"],
  about: ["sp.about", "sp.about.sub", "info"],
  system: ["sp.system", "sp.system.sub", "monitor"],
  notifications: ["sp.notify", "sp.notify.sub", "bell"],
};

/** Title, subtitle and nav icon of a page (modal.rs page_info). */
export function pageInfo(p: SettingsPage): { name: string; sub: string; icon: string } {
  const [name, sub, icon] = INFO[p];
  return { name: t(name), sub: t(sub), icon };
}

/** Sub-tabs of a page (label keys); empty: the page has none (modal.rs subtabs). */
/** The icon next to a sub-page's name (phone settings chips). */
const SUBTAB_ICONS: Record<string, string> = {
  "sp.sub.general": "sliders-horizontal",
  "sp.sub.home": "house",
  "sp.sub.beta": "sparkles",
  "sp.sub.content": "list-music",
  "settings.sources": "radio",
  "sp.sub.player": "play",
  "sp.sub.overview": "user-round",
  "sp.sub.profile": "eye",
  "sp.sub.requests": "users",
  "sp.sub.devices": "smartphone",
  "account.security": "lock",
  "sp.sub.connection": "server",
  "settings.keys": "link-2",
  "privacy.tab": "eye-off",
  "sp.discord.section": "discord",
  "sp.mcp.section": "bot",
  "plugins.tab.installed": "puzzle",
  "plugins.tab.browse": "search",
  "sp.sub.version": "info",
  "sp.support": "life-buoy",
  "sp.sub.shortcuts": "monitor",
};
export function subtabIcon(key: string): string {
  return SUBTAB_ICONS[key] ?? (key.startsWith("plugin-page.") ? "puzzle" : "settings");
}

export function subtabs(p: SettingsPage): string[] {
  const mobile = isMobile();
  switch (p) {
    // Web player: sound output is the app's (Playback.svelte maps the tabs back).
    // Mobile: no desktop Now Playing toggles (sidebar lyrics/download/shortcuts).
    case "playback":
      if (onWeb()) return mobile ? ["sp.sub.content", "settings.sources"] : ["sp.sub.content", "settings.sources", "sp.sub.player"];
      return mobile ? ["sp.sub.general", "sp.sub.content", "settings.sources"] : ["sp.sub.general", "sp.sub.content", "settings.sources", "sp.sub.player"];
    case "appearance": return ["sp.sub.general", "sp.sub.home", "sp.sub.beta"];
    case "account": return app.account ? ["sp.sub.overview", "sp.sub.profile", "sp.sub.requests", "sp.sub.devices", "account.security"] : [];
    case "server": return ["sp.sub.connection", "settings.keys", "privacy.tab"];
    // The Stream Deck is plugged into the computer.
    case "integrations": return onWeb() || mobile ? ["sp.discord.section", "sp.mcp.section"] : ["sp.discord.section", "sp.mcp.section", "sp.deck.section"];
    // Installed, Browse, then one tab per plugin with its own page.
    case "plugins": return ["plugins.tab.installed", "plugins.tab.browse", ...pl.ui.pages.map((x) => `plugin-page.${x.id}`)];
    case "about": return mobile ? ["sp.sub.version", "sp.support"] : ["sp.sub.version", "sp.support", "sp.sub.shortcuts"];
    default: return [];
  }
}

/** Lazy loader for a settings page body; the component takes an optional `sub` prop. */
export function pageLoader(p: SettingsPage): LazyLoader<{ sub?: number }> {
  return LOADERS[p];
}
const LOADERS: Record<SettingsPage, LazyLoader<{ sub?: number }>> = {
  overview: () => import("./Overview.svelte"),
  playback: () => import("./Playback.svelte"),
  audio: () => import("./Audio.svelte"),
  appearance: () => import("./Appearance.svelte"),
  server: () => import("./Server.svelte"),
  account: () => import("./Account.svelte"),
  storage: () => import("./Storage.svelte"),
  transfer: () => import("./Transfer.svelte"),
  migrate: () => import("./Migrate.svelte"),
  integrations: () => import("./Integrations.svelte"),
  plugins: () => import("./Plugins.svelte"),
  status: () => import("./Status.svelte"),
  about: () => import("./About.svelte"),
  system: () => import("./System.svelte"),
  notifications: () => import("./Notifications.svelte"),
};

/** A page is shown at all (phones have no autostart/tray or integrations; Web player shows a smaller set). */
export function pageShown(p: SettingsPage): boolean {
  if (!adv.on && pageAdvanced(p)) return false;
  // The web player has no equalizer, server, storage or system settings; its
  // plugins bring looks, themes and texts (web-plugins.ts).
  if (onWeb()) {
    if (p === "integrations") return true;
    return p === "overview" || p === "account" || p === "playback" || p === "appearance" || p === "notifications" || p === "plugins" || p === "transfer" || p === "status" || p === "about";
  }
  // Phones show integrations for the AI assistant settings only.
  if (p === "integrations") return onPhone() || !isMobile();
  if (p === "system") return !isMobile();
  return true;
}

/** Every option the settings search finds on its own: page, sub-tab, label key
 *  (the row's label, so the row can light up), extra search words (modal.rs OPTIONS). */
export const OPTIONS: [SettingsPage, number, string, string][] = [
  ["notifications", 0, "sp.notify.bell", "bell glocke icon topbar titelleiste hide verstecken ausblenden notification center benachrichtigungen"],
  ["notifications", 0, "sp.notify.updates", "update version neue new benachrichtigung notification"],
  ["notifications", 0, "sp.notify.releases", "release releases neu new artist künstler folgen follow benachrichtigung notification"],
  ["notifications", 0, "sp.notify.activity", "activity aktivität joined beigetreten playlist zusammen collab mitglied member benachrichtigung notification"],
  ["notifications", 0, "sp.notify.center", "notification center benachrichtigungen liste list glocke bell zeigen show"],
  ["notifications", 0, "sp.notify.invites", "invite invites einladung einladungen playlist zusammen together benachrichtigung notification"],
  ["playback", 0, "sp.audio.quality", "streaming quality qualität bitrate"],
  ["playback", 0, "sp.playback.mode", "server client device lokal local youtube search suche taste mode modus"],
  ["server", 2, "privacy.title", "privacy datenschutz transparency transparenz encryption verschlüsselung e2e end-to-end ende-zu-ende server sees sieht"],
  ["playback", 0, "sp.audio.dl_quality", "download quality qualität flac"],
  ["playback", 0, "sp.crossfade", "crossfade überblenden fade"],
  ["playback", 0, "sp.output", "output ausgabe device gerät speaker lautsprecher headphones kopfhörer"],
  ["playback", 0, "sp.level", "volume lautstärke level"],
  ["playback", 0, "sp.normalize", "normalize normalisieren loudness lautheit"],
  ["playback", 0, "sp.devices", "network netzwerk devices geräte chromecast cast nest google upnp dlna tv fernseher sonos airplay mpd receiver lautsprecher speaker"],
  ["playback", 0, "sp.audio.channels", "mono stereo spatial surround 5.1 7.1 hrtf binaural 3d räumlich raumklang channels kanäle"],
  ["playback", 1, "sp.shuffle", "shuffle zufall random smart"],
  ["playback", 1, "sp.stats", "stats statistics statistik analytics hörzeit listening time tracking"],
  ["playback", 1, "private.title", "private privat incognito inkognito session geheim secret verlauf history stats statistik taste"],
  ["playback", 2, "sp.extractor", "r-dlp rdlp yt-dlp extractor youtube schneller faster"],
  ["playback", 2, "sp.search.mode", "search suche lokal local server rate limit ban quellen sources"],
  ["playback", 1, "sp.other_apps", "pause pausieren other apps andere youtube spotify video audio focus fokus weiterspielen resume"],
  ["playback", 1, "sp.explicit", "explicit explizit"],
  ["playback", 1, "sp.radio", "radio autoplay"],
  ["playback", 1, "sp.drift", "drift radio autoplay beta glyph endless"],
  ["playback", 1, "sp.taste", "taste geschmack algorithmus algorithm personalization personalisierung mixes daily mix"],
  ["playback", 1, "sp.taste_server", "collaborative server taste geschmack privacy datenschutz opt out local lokal"],
  ["playback", 1, "sp.taste_meta", "genre mood stimmung tags metadata enrichment"],
  ["playback", 1, "sp.hidden", "hidden ausgeblendet blocked artists künstler"],
  ["playback", 2, "settings.sources.fallback", "youtube soundcloud embed fallback"],
  ["playback", 2, "ytdlp.title", "yt-dlp ytdlp youtube"],
  ["playback", 2, "settings.priority", "priority priorität order reihenfolge audius jamendo archive"],
  ["playback", 3, "sp.player.lyrics", "lyrics songtext liedtext now playing hide ausblenden"],
  ["playback", 3, "sp.player.keys", "hotkey shortcut tastenkürzel taste ändern change rebind belegen zen download"],
  ["audio", 0, "sp.eq.bass", "bass boost tiefen low"],
  ["audio", 0, "sp.eq.headroom", "headroom preamp clipping übersteuern verzerrung distortion pegel gain"],
  ["appearance", 2, "sp.video", "video music video musikvideo clip youtube now playing beta watch ansehen"],
  ["appearance", 2, "glass.music", "apple music style stil layout beta plugins navigation radio"],
  ["appearance", 2, "glass.title", "liquid glass glas beta experimental experimentell blur unschärfe refraction lichtbrechung transparency transparenz tint tönung reflexionen rim"],
  ["appearance", 2, "glass.liquidity", "liquidity elasticity elastizität flüssigkeit federung stretch"],
  ["appearance", 0, "sp.appearance.shape", "visualizer visualisierer hintergrund background shape form glow standard default favorite liebling"],
  ["appearance", 0, "sp.appearance.text", "text size schrift größe ui scale skalierung zoom font"],
  ["storage", 0, "sp.storage.dl_dir", "download folder ordner pfad path speicherort location"],
  ["storage", 0, "sp.storage.reveal", "download folder ordner öffnen show reveal explorer finder"],
  ["storage", 0, "sp.storage.local", "local lokal files dateien folder ordner mp3 flac music musik bibliothek library"],
  ["audio", 0, "sp.eq.enable", "equalizer eq"],
  ["audio", 0, "sp.eq.preset", "preset bass treble höhen tiefen"],
  ["audio", 0, "sp.eq.share", "share teilen export import code datei file"],
  ["appearance", 0, "settings.language", "language sprache"],
  ["appearance", 0, "connection.pin", "internet network netzwerk verbindung balken ping latency latenz jitter signal"],
  ["appearance", 0, "mode.pin", "client server device lokal local mixed gemischt modus mode"],
  ["appearance", 1, "home.customize", "home startseite layout order reihenfolge bereiche sections hide ausblenden charts releases"],
  ["appearance", 0, "settings.visuals.music_reactivity", "music musik reaction reaktion beat bass"],
  ["appearance", 0, "settings.visuals.intensity", "background hintergrund glow intensity intensität"],
  ["appearance", 0, "settings.visuals.ascii_covers", "ascii cover"],
  ["appearance", 0, "sp.appearance.startup", "startup start animation splash"],
  ["appearance", 0, "sp.appearance.list_glow", "playlist album mix gradient verlauf farbe color glow oben top header"],
  ["appearance", 0, "sp.appearance.cover_color", "cover color farbe accent akzent glow miniplayer mini player mobile"],
  ["appearance", 0, "np.bg.title", "cover background hintergrund farbe color lyrics songtext now playing bewegt moving animated artist künstler bild image photo foto"],
  ["appearance", 0, "sp.appearance.mini", "mini player miniplayer card karte bar leiste"],
  ["appearance", 0, "sp.appearance.theme", "theme farbe color colour accent akzent farbschema orange blau blue green grün"],
  ["appearance", 0, "sp.appearance.ascii_fx", "ascii animation reveal einblenden skeleton laden loading shimmer"],
  ["appearance", 0, "sp.appearance.throttle", "fps frame rate bildrate background hintergrund akku battery power energie"],
  ["appearance", 0, "sp.render", "gpu cpu graphics grafikkarte processor prozessor render animations animationen"],
  ["account", 0, "account.handle", "handle name rename umbenennen"],
  ["account", 0, "account.library", "sync api keys schlüssel encryption verschlüsselung e2e library bibliothek"],
  ["account", 0, "account.glyph_links", "share teilen link copy kopieren glyph.my yt-dlp browser"],
  ["account", 0, "account.community_charts", "charts community most played listened saved liked opt out privacy privatsphäre beitragen"],
  ["account", 1, "profile.avatar", "profile profil picture bild avatar pfp foto photo"],
  ["account", 1, "profile.banner", "profile profil banner header titelbild"],
  ["account", 1, "match.title", "taste match privacy privatsphäre musikgeschmack mutual follows"],
  ["account", 1, "profile.public", "privacy privatsphäre public öffentlich private privat profile profil"],
  ["account", 1, "profile.show_recent", "privacy privatsphäre recent zuletzt songs history verlauf"],
  ["account", 1, "profile.requests", "follow requests folgeanfragen anfragen private privat accept annehmen"],
  ["account", 2, "profile.requests.sent", "follow requests folgeanfragen gesendete anfragen sent withdraw zurückziehen accept annehmen decline ablehnen"],
  ["account", 3, "account.pair", "pair koppeln code device gerät add hinzufügen"],
  ["account", 4, "account.password.change", "password passwort"],
  ["account", 4, "account.passkey.add", "passkey"],
  ["account", 4, "account.recovery", "recovery wiederherstellung code"],
  ["account", 4, "account.delete", "delete löschen account"],
  ["server", 0, "settings.server.url", "server url adresse"],
  ["server", 1, "settings.keys.lastfm", "api key lastfm last.fm"],
  ["server", 1, "settings.keys.youtube", "api key youtube"],
  ["server", 1, "settings.keys.spotify_client_id", "api key spotify"],
  ["server", 1, "settings.keys.jamendo_client_id", "api key jamendo"],
  ["integrations", 0, "sp.discord", "discord rich presence integration integrations status activity listening"],
  ["integrations", 0, "sp.discord.relay", "discord relay phone mobile desktop other devices andere geräte weiterleiten"],
  ["integrations", 0, "sp.discord.mode", "discord desktop mobile mode modus local lokal relay direct gateway token login"],
  ["integrations", 0, "sp.discord.sync_token", "discord token sync encrypted server e2e verschlüsselt web"],
  ["integrations", 0, "sp.discord.jam", "discord jam join invite button beitreten einladen teilen"],
  ["integrations", 0, "sp.discord.id", "discord application id client id app developer"],
  ["integrations", 1, "sp.mcp", "mcp model context protocol ai claude assistant ki agent"],
  ["integrations", 1, "sp.mcp.access.playback", "mcp ai assistant permissions berechtigungen rechte scopes tools read write lesen schreiben"],
  ["integrations", 1, "sp.mcp.access.settings", "mcp ai assistant settings einstellungen appearance theme equalizer audio playback sync"],
  ["integrations", 1, "sp.mcp.sessions", "mcp ai session sessions sitzungen revoke widerrufen rename umbenennen token connect verbinden"],
  ["integrations", 2, "sp.deck", "stream deck elgato keys tasten buttons knöpfe control steuern"],
  ["plugins", 1, "plugins.catalog", "plugins plugin erweiterungen extensions addons add-ons themes farbschema github topic community"],
  ["plugins", 0, "plugins.publish", "plugin erstellen create publish veröffentlichen developer entwickler github"],
  ["storage", 0, "sp.storage.limit", "cache limit size größe"],
  ["storage", 0, "smart.downloads", "smart downloads offline automatisch"],
  ["storage", 0, "sp.storage.saver", "data saver datensparmodus mobile traffic daten sparen"],
  ["storage", 0, "sp.storage.erase", "reset zurücksetzen delete löschen clear wipe alles everything"],
  ["storage", 0, "sp.storage.usage", "clear leeren cache downloads covers lyrics speicher"],
  ["transfer", 0, "sp.transfer.code", "share teilen export code copy kopieren"],
  ["transfer", 0, "sp.transfer.file", "export file datei save speichern backup"],
  ["transfer", 0, "sp.transfer.import", "import apply übernehmen paste einfügen"],
  ["transfer", 0, "sp.transfer.reset", "reset zurücksetzen delete löschen clear wipe alles everything browser"],
  ["migrate", 0, "migrate.link", "link playlist import einfügen paste spotify soundcloud deezer apple bandcamp"],
  ["migrate", 0, "migrate.file", "file datei csv m3u xspf json export"],
  ["system", 0, "sp.system.autostart", "autostart start startup boot login anmelden hochfahren pc computer windows autorun"],
  ["system", 0, "sp.system.clipboard_links", "clipboard zwischenablage copy kopieren link spotify youtube paste einfügen"],
  ["system", 0, "sp.system.start_mode","tray systray infobereich taskleiste hintergrund background minimized minimiert hidden versteckt window fenster"],
  ["about", 0, "update.auto", "auto update automatisch"],
  ["about", 0, "update.channel", "prerelease beta channel kanal"],
  ["about", 1, "sp.support.issue", "bug issue report melden"],
  ["about", 1, "sp.support.diag", "diagnostics diagnose"],
  ["about", 1, "sp.support.repo", "github repo repository source quellcode"],
  ["about", 1, "sp.support.data", "data daten folder ordner"],
  ["about", 2, "sp.keys.play", "keyboard shortcuts tastenkürzel tastatur hotkeys keys tasten ändern change rebind belegen"],
  ["about", 2, "sp.keys.zen", "zen cover vollbild fullscreen focus hotkey"],
  ["about", 2, "sp.keys.download", "download herunterladen hotkey"],
  ["about", 2, "sp.player.wheel_seek", "mouse maus wheel mausrad scroll scrollen seek spulen vorspulen progress fortschritt"],
  ["about", 2, "sp.player.wheel_volume", "mouse maus wheel mausrad scroll scrollen volume lautstärke"],
];
