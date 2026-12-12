import { backend } from "../api/backend";
import { trackKey, type Library, type PlayerState, type SearchResults, type Track } from "../api/types";
import { t } from "../i18n.svelte";
import { syncTrackRatings } from "./cache";
import type { SettingsPage, View } from "./types";

interface SearchHost {
  readonly view: View;
  readonly library: Library;
  search: SearchResults;
  searchQuery: string;
  pendingSettingsCode: string | null;
  pendingEqCode: string | null;
  navigate(view: View): void;
  openSettings(page: SettingsPage): void;
  importText(text: string): Promise<void>;
}

const emptySearch = (): SearchResults => ({ query: "", tracks: [], artists: [], albums: [], suggestions: [], lyric_hits: [], mixes: [], loading: false, more: false, errors: [] });

/** Debounce, result caching and feedback for the current app instance. */
export class SearchController {
  constructor(private host: SearchHost, private scheduleClock: () => void) {}

  private searchTimer = 0;
  private searchCache = new Map<string, { at: number; res: SearchResults }>();
  private pendingSearchPick: {
    query: string;
    track: Track;
    key: string;
    listenedMs: number;
    lastTickAt: number | null;
    sent: boolean;
  } | null = null;

  clearSearchState() {
    clearTimeout(this.searchTimer);
    if (
      this.host.search.query || this.host.search.tracks.length || this.host.search.artists.length
      || this.host.search.albums.length || this.host.search.suggestions.length || this.host.search.lyric_hits.length
      || this.host.search.errors.length || this.host.search.loading || this.host.search.error
    ) {
      this.host.search = emptySearch();
    }
    backend().call("release_search").catch(() => {});
  }

  private cacheSearchResult(r: SearchResults) {
    const key = r.query.trim().toLowerCase();
    if (!key || r.loading || r.error || (!r.tracks.length && !r.artists.length && !r.albums.length)) return;
    this.searchCache.delete(key);
    this.searchCache.set(key, { at: Date.now(), res: r });
    if (this.searchCache.size > 32) {
      const oldest = this.searchCache.keys().next().value;
      if (oldest !== undefined) this.searchCache.delete(oldest);
    }
  }
  setQuery(q: string) {
    this.host.searchQuery = q;
    clearTimeout(this.searchTimer);
    if (!q.trim()) { this.host.search = { ...this.host.search, query: "", tracks: [], artists: [], albums: [], lyric_hits: [], mixes: [], loading: false }; return; }
    if (/^(https?:\/\/|glyph:)/i.test(q.trim())) return;
    // Reusing a finished search never sends a request, so it needn't wait for typing to stop.
    const cached = this.searchCache.get(q.trim().toLowerCase());
    if (cached && Date.now() - cached.at < 300_000) {
      this.runSearch(q);
      return;
    }
    this.searchTimer = window.setTimeout(() => this.runSearch(q), 110);
  }
  runSearch(q = this.host.searchQuery) {
    clearTimeout(this.searchTimer);
    q = q.trim();
    if (!q) return;
    if (/^(https?:\/\/|glyph:)/i.test(q)) return this.host.importText(q);
    if (this.host.view !== "search") this.host.navigate("search");
    const cached = this.searchCache.get(q.toLowerCase());
    if (cached && Date.now() - cached.at < 300_000) {
      this.host.search = { ...cached.res, query: q, loading: false };
      this.scheduleClock();
      return;
    }
    this.host.search = { query: q, tracks: [], artists: [], albums: [], suggestions: [], lyric_hits: [], mixes: [], loading: true, more: false, errors: [] };
    this.scheduleClock();
    backend().call<SearchResults & { paste?: string; text?: string }>("search", { query: q, page: 0 }).then((r) => {
      if (r?.paste) return this.pasted(r.paste, r.text ?? q);
      if (r && this.host.view === "search" && r.query === this.host.search.query) {
        syncTrackRatings(r.tracks);
        this.host.search = r;
        this.cacheSearchResult(r);
        this.scheduleClock();
      }
    }).catch(() => { if (this.host.view === "search" && this.host.search.query === q) { this.host.search = { ...this.host.search, loading: false, error: t("status.backend_offline") }; this.scheduleClock(); } });
  }
  /** A code or link was pasted into the search field: it is imported instead. */
  private async pasted(kind: string, text: string) {
    this.host.searchQuery = "";
    this.host.search = { ...this.host.search, query: "", tracks: [], artists: [], albums: [], lyric_hits: [], mixes: [], loading: false, error: null };
    if (kind === "settings") { this.host.pendingSettingsCode = text; this.host.openSettings("transfer"); }
    else if (kind === "eq") { this.host.pendingEqCode = text; this.host.openSettings("audio"); }
    else await this.host.importText(text);
  }

  searchMore() {
    if (!this.host.search.more || this.host.search.loading) return;
    backend().call<SearchResults>("search_more", { query: this.host.search.query }).then((r) => { if (r && this.host.view === "search" && r.query === this.host.search.query) this.host.search = r; });
  }
  searchFor(text: string) { this.host.searchQuery = text; this.runSearch(text); }
  removeSearchHistory(i: number) { this.host.library.search_history.splice(i, 1); return backend().call("search_history_remove", { index: i }); }
  pickSearch(item: { kind: "song"; track: Track } | { kind: "artist"; name: string; track?: Track | null }) {
    return backend().call("search_history_add", { item });
  }

  /** Remember that `track` was clicked from the current search so we can send
   *  anonymous satisfied-listen (or early-skip) feedback once we know if the
   *  user actually listened to it. */
  noteSearchPick(track: Track, query = this.host.search.query) {
    const q = query.trim();
    if (q.length < 2 || track.id.startsWith("local:")) return;
    // If another search pick was active and got skipped quickly, report it first.
    if (this.pendingSearchPick && !this.pendingSearchPick.sent && this.pendingSearchPick.key !== trackKey(track)) {
      const prev = this.pendingSearchPick;
      if (prev.listenedMs < 12_000) {
        this.sendSearchPick(prev, true);
      }
    }
    this.pendingSearchPick = {
      query: q,
      track,
      key: trackKey(track),
      listenedMs: 0,
      lastTickAt: null,
      sent: false,
    };
  }
  private sendSearchPick(p: NonNullable<typeof this.pendingSearchPick>, skipped: boolean) {
    if (p.sent) return;
    p.sent = true;
    void backend()
      .call("search_pick_feedback", {
        query: p.query,
        track: p.track,
        listened_ms: Math.round(p.listenedMs),
        duration_ms: p.track.duration_ms ?? null,
        skipped,
      })
      .catch(() => {});
  }
  tickSearchPick(p: PlayerState) {
    const cur = this.pendingSearchPick;
    if (!cur || cur.sent) return;
    const playingKey = p.current ? trackKey(p.current) : null;
    const now = performance.now();
    if (playingKey && playingKey !== cur.key) {
      // User switched to a different track: report early skip if < 12 s listened.
      if (cur.listenedMs < 12_000) this.sendSearchPick(cur, true);
      this.pendingSearchPick = null;
      return;
    }
    if (playingKey === cur.key && p.status === "playing") {
      if (cur.lastTickAt !== null) {
        const dt = Math.min(Math.max(0, now - cur.lastTickAt), 2_000);
        cur.listenedMs += dt;
      }
      cur.lastTickAt = now;
      const dur = (p.duration ? p.duration * 1000 : 0) || cur.track.duration_ms || 0;
      if (cur.listenedMs >= 25_000 || (dur >= 10_000 && cur.listenedMs >= dur * 0.3)) {
        this.sendSearchPick(cur, false);
      }
    } else {
      cur.lastTickAt = null;
    }
  }
}
