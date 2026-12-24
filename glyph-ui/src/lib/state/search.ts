import { backend } from "../api/backend";
import { trackKey, type Library, type PlayerState, type SearchItem, type SearchResults, type Track } from "../api/types";
import { t } from "../i18n.svelte";
import { syncTrackRatings } from "./cache";
import type { SearchFilter, SettingsPage, View } from "./types";

interface SearchHost {
  readonly view: View;
  readonly library: Library;
  search: SearchResults;
  searchQuery: string;
  searchFilter: SearchFilter;
  searchAll: string | null;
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
  private suspendedQuery = "";
  private pageRequest: Promise<SearchResults> | null = null;
  private searchCache = new Map<string, { at: number; res: SearchResults }>();
  private pendingSearchPick: {
    query: string;
    track: Track;
    key: string;
    listenedMs: number;
    lastTickAt: number | null;
    sent: boolean;
  } | null = null;

  clearSearchState(hard = false) {
    clearTimeout(this.searchTimer);
    const current = this.host.search;
    if (current.query) this.suspendedQuery = current.query;
    if (current.query || current.loading || current.error || current.tracks.length || current.artists.length
        || current.albums.length || current.suggestions.length || current.lyric_hits.length || current.errors.length
        || current.mixes?.length) this.host.search = emptySearch();
    // A paginated result needs the backend's cursor for "More". A new search
    // replaces that cursor. Memory pressure still releases it immediately.
    if (!hard && current.more && !current.loading && !current.error) return;
    this.dropPagedResults();
    backend().call("release_search").catch(() => {});
  }

  resumeSearch(q = this.suspendedQuery) {
    this.suspendedQuery = "";
    // Only resume a submitted search. A draft or pasted link must never run on navigation.
    if (q && q === this.host.searchQuery.trim() && !/^(https?:\/\/|glyph:)/i.test(q)) this.runSearch(q, true);
  }

  private dropPagedResults() {
    this.pageRequest = null;
    for (const [k, entry] of this.searchCache) {
      if (entry.res.more) this.searchCache.delete(k);
    }
  }

  receiveSearch(r: SearchResults) {
    if (this.host.view !== "search" || r.query !== this.host.search.query) return;
    syncTrackRatings(r.tracks);
    this.host.search = r;
    this.scheduleClock();
    this.cacheSearchResult(r);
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
  /** A new search starts with the best matches; adding to the text or
   *  shortening it keeps the full list and its filter. */
  private startShort(q: string, fromElsewhere = false) {
    const all = this.host.searchAll, next = q.trim().toLowerCase();
    if (!fromElsewhere && all != null && next && (next.startsWith(all) || all.startsWith(next))) {
      if (next.startsWith(all)) this.host.searchAll = next;
      return;
    }
    this.host.searchAll = null;
    this.host.searchFilter = "all";
  }
  setQuery(q: string, run = true) {
    this.suspendedQuery = "";
    this.host.searchQuery = q;
    clearTimeout(this.searchTimer);
    if (!run) return;
    if (!q.trim()) { this.startShort(""); this.host.search = emptySearch(); return; }
    if (/^(https?:\/\/|glyph:)/i.test(q.trim())) return;
    // Reusing a finished search never sends a request, so it needn't wait for typing to stop.
    const cached = this.searchCache.get(q.trim().toLowerCase());
    if (cached && Date.now() - cached.at < 300_000) {
      this.runSearch(q);
      return;
    }
    this.searchTimer = window.setTimeout(() => this.runSearch(q), 110);
  }
  refresh() {
    const q = this.host.searchQuery.trim();
    if (!q || /^(https?:\/\/|glyph:)/i.test(q)) return;
    this.searchCache.delete(q.toLowerCase());
    this.runSearch(q, true);
  }
  runSearch(q = this.host.searchQuery, resuming = false) {
    clearTimeout(this.searchTimer);
    this.suspendedQuery = "";
    q = q.trim();
    if (!q) return;
    if (/^(https?:\/\/|glyph:)/i.test(q)) return this.host.importText(q);
    const fromElsewhere = this.host.view !== "search";
    if (fromElsewhere) this.host.navigate("search");
    // Typing already starts a search. Enter can arrive before its first result.
    if (this.host.search.query === q && this.host.search.loading) return;
    if (!resuming) this.startShort(q, fromElsewhere);
    const cached = this.searchCache.get(q.toLowerCase());
    // The backend only accepts the exact spelling for a continuation.
    if (cached && (!cached.res.more || cached.res.query === q) && Date.now() - cached.at < 300_000) {
      this.host.search = { ...cached.res, query: q, loading: false };
      this.scheduleClock();
      return;
    }
    this.dropPagedResults();
    this.host.search = { ...emptySearch(), query: q, loading: true };
    this.scheduleClock();
    backend().call<SearchResults & { paste?: string; text?: string }>("search", { query: q, page: 0 }).then((r) => {
      if (r?.paste) {
        if (this.host.view !== "search" || this.host.search.query !== q) return;
        if (!resuming) return this.pasted(r.paste, r.text ?? q);
        this.host.search = emptySearch();
      } else if (r) this.receiveSearch(r);
    }).catch(() => { if (this.host.view === "search" && this.host.search.query === q) { this.host.search = { ...this.host.search, loading: false, error: t("status.backend_offline") }; this.scheduleClock(); } });
  }
  /** A code or link was pasted into the search field: it is imported instead. */
  private async pasted(kind: string, text: string) {
    this.host.searchQuery = "";
    this.host.search = emptySearch();
    if (kind === "settings") { this.host.pendingSettingsCode = text; this.host.openSettings("transfer"); }
    else if (kind === "eq") { this.host.pendingEqCode = text; this.host.openSettings("audio"); }
    else await this.host.importText(text);
  }

  async searchMore() {
    const { query, more, loading } = this.host.search;
    if (!more || loading || this.pageRequest) return;
    const request = backend().call<SearchResults>("search_more", { query });
    this.pageRequest = request;
    try {
      const r = await request;
      if (!r || r.query !== query || this.pageRequest !== request) return;
      if (this.suspendedQuery === query) this.cacheSearchResult(r);
      else this.receiveSearch(r);
    } catch {
      if (this.pageRequest === request && this.host.search.query === query) {
        this.host.search = { ...this.host.search, loading: false, error: t("status.backend_offline") };
      }
    } finally {
      if (this.pageRequest === request) this.pageRequest = null;
    }
  }
  searchFor(text: string) { this.host.searchQuery = text; this.runSearch(text); }
  removeSearchHistory(i: number) { this.host.library.search_history.splice(i, 1); return backend().call("search_history_remove", { index: i }); }
  pickSearch(item: SearchItem) {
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
