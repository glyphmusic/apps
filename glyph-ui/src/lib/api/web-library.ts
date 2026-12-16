import type { ArtistPage, Config, HomeTop, Library, ListKey, Track } from "./types";
import { primaryArtist, sameList, trackKey } from "./types";
import type { Handler } from "./web";
import type { WebAccountManager } from "./web-account";
import type { WebStats } from "./web-stats";
import { server } from "./web-server";
import { norm } from "./web-tracks";
import { privateActive } from "./private-listen";
import { folderHandlers } from "../folders";

interface LibraryHost {
  library(): Library;
  config(): Config;
  account: Pick<WebAccountManager, "isSignedIn" | "myUserId" | "collabEdit" | "collabLeave">;
  editLibrary(edit: () => boolean): Promise<void>;
  syncLikesToServer(): void;
  cachedArtist(key: string): ArtistPage | undefined;
  toast(key: string, kind: "ok" | "info"): void;
}

export function computeHomeTop(library: Library, stats: WebStats): HomeTop {
  const sum = stats.summary("all");
  const songMs = new Map<string, { track: Track; ms: number; plays: number }>();
  for (const ts of sum.top_tracks) songMs.set(trackKey(ts.track), { track: ts.track, ms: ts.ms, plays: ts.plays });
  const listUses = new Map<string, number>();
  library.recent_lists.forEach((l, idx) => {
    const id = l.kind === "liked" ? "liked" : l.kind === "playlist" ? `pl:${l.id}` : l.kind === "album" ? `al:${norm(l.title)}|${norm(l.artist)}` : "";
    if (id) listUses.set(id, (library.recent_lists.length - idx) * 20_000);
  });
  const playlists = library.playlists
    .filter((p) => !p.shared_by)
    .map((p) => {
      let ms = 0;
      for (const tr of p.tracks) ms += songMs.get(trackKey(tr))?.ms ?? 0;
      const score = ms + (listUses.get(`pl:${p.id}`) ?? 0);
      return { kind: "list" as const, list: { kind: "playlist" as const, id: p.id }, score, ms };
    })
    .sort((a, b) => b.score - a.score)
    .slice(0, 6);

  const albumMap = new Map<string, { title: string; artist: string; cover: Track | null; ms: number; score: number }>();
  for (const al of library.saved_albums) {
    if (al.kind !== "album") continue;
    const k = `${norm(al.title)}|${norm(al.artist)}`;
    albumMap.set(k, { title: al.title, artist: al.artist, cover: al.cover ?? al.tracks[0] ?? null, ms: 0, score: 30_000 + (listUses.get(`al:${k}`) ?? 0) });
  }
  for (const ts of sum.top_tracks) {
    const al = ts.track.album?.trim();
    const ar = primaryArtist(ts.track.artist);
    if (!al || !ar) continue;
    const k = `${norm(al)}|${norm(ar)}`;
    const cur = albumMap.get(k) ?? { title: al, artist: ar, cover: ts.track, ms: 0, score: listUses.get(`al:${k}`) ?? 0 };
    if (!cur.cover) cur.cover = ts.track;
    cur.ms += ts.ms;
    cur.score += ts.ms;
    albumMap.set(k, cur);
  }
  const albums = [...albumMap.values()]
    .filter((a) => a.score > 0 || a.ms > 0)
    .sort((a, b) => b.score - a.score)
    .slice(0, 6)
    .map((a) => ({ kind: "list" as const, list: { kind: "album" as const, title: a.title, artist: a.artist, tracks: [], cover: a.cover }, score: a.score, ms: a.ms }));

  const artists = sum.top_artists.slice(0, 8).map((a) => {
    const pic = a.track ?? library.recent_artists?.find((x) => norm(x.name) === norm(a.name))?.track ?? library.liked.find((t) => norm(primaryArtist(t.artist)) === norm(a.name)) ?? null;
    return { kind: "artist" as const, name: a.name, track: pic, score: a.ms + a.plays * 30_000, ms: a.ms };
  });
  const songs = sum.top_tracks.slice(0, 8).map((x) => ({
    kind: "song" as const,
    track: x.track,
    score: x.ms + x.plays * 30_000,
    ms: x.ms,
  }));
  return { playlists, albums, artists, songs };
}

export const emptyLibrary = (): Library => ({ liked: [], recent: [], playlists: [], saved_albums: [], pinned: [], recent_lists: [], followed: [], downloads: [], search_history: [], hidden_sidebar: [] });

export function newPlaylistId() {
  return `pl-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

// A row can move while this tab waits for a different tab's transaction.
// Match each occurrence separately because playlists allow duplicate tracks.
function remapRows(name: string, args: Record<string, any>, before: Track[], current: Track[]) {
  const key = (t: Track) => `${t.source}:${t.id}`;
  const positions = new Map<string, number[]>();
  for (let i = current.length - 1; i >= 0; i--) {
    const id = key(current[i]);
    if (!positions.has(id)) positions.set(id, []);
    positions.get(id)!.push(i);
  }
  const rows = before.map((t) => positions.get(key(t))?.pop());
  if (name === "playlist_remove_many") {
    args.indices = (args.indices as number[]).map((i) => rows[i]).filter((i) => i != null);
    return args.indices.length > 0;
  }
  if (name === "playlist_remove") {
    args.index = rows[args.index];
    return args.index != null;
  }
  args.from = rows[args.from];
  args.to = rows[args.to] ?? Math.min(args.to, current.length - 1);
  return args.from != null;
}

export function webLibraryHandlers(host: LibraryHost): Record<string, Handler> {
  const lib = host.library;
  let changed = false;
  const save = () => { changed = true; };
  const playlist = (id: string) => lib().playlists.find((x) => x.id === id);
  const handlers: Record<string, Handler> = {
    like: (a) => {
      const l = lib();
      const k = trackKey(a.track);
      const tid = `${a.track.source}:${a.track.id}`;
      l.liked = a.on ? [a.track, ...l.liked.filter((t) => trackKey(t) !== k)] : l.liked.filter((t) => trackKey(t) !== k);
      l.liked_at = l.liked_at ?? {};
      if (a.on) {
        const maxTs = Object.values(l.liked_at).reduce((m, v) => (v > m ? v : m), 0);
        l.liked_at[tid] = Math.max(Date.now(), maxTs + 1);
      } else {
        delete l.liked_at[tid];
      }
      save();
      if (!a.track.id.startsWith("local:") && host.config().sharing?.community_charts !== false) server.setCommunityLike(a.track, Boolean(a.on)).catch(() => {});
    },
    like_many: (a) => {
      const l = lib();
      const tracks = a.tracks as Track[];
      const ks = new Set(tracks.map(trackKey));
      const rest = l.liked.filter((t) => !ks.has(trackKey(t)));
      l.liked = a.on ? [...tracks, ...rest] : rest;
      l.liked_at = l.liked_at ?? {};
      if (a.on) {
        const maxTs = Object.values(l.liked_at).reduce((m, v) => (v > m ? v : m), 0);
        const top = Math.max(Date.now(), maxTs + tracks.length);
        tracks.forEach((t, i) => { l.liked_at![`${t.source}:${t.id}`] = Math.max(1, top - i); });
      } else {
        for (const t of tracks) delete l.liked_at[`${t.source}:${t.id}`];
      }
      save();
      host.syncLikesToServer();
    },
    clear_liked: () => {
      const l = lib();
      if (!l.liked.length) return;
      l.liked = [];
      l.liked_at = {};
      l.liked_cleared_at = Math.max(Date.now(), (l.liked_cleared_at ?? 0) + 1);
      save();
      host.syncLikesToServer();
    },
    playlist_create: (a) => {
      const id = newPlaylistId();
      const tracks: Track[] = a.tracks ?? [];
      const base = Date.now();
      const track_added_at: Record<string, number> = {};
      tracks.forEach((t, i) => { track_added_at[`${t.source}:${t.id}`] = base + i; });
      lib().playlists.unshift({
        id, name: a.name, tracks, created_at: base, local_only: !host.account.isSignedIn(),
        ...(tracks.length ? { track_added_at } : {}),
      });
      save();
      return id;
    },
    playlist_set_smart_tracks: (a) => {
      const p = playlist(a.id);
      if (!p || p.collab) return false;
      const tracks: Track[] = a.tracks;
      const base = Date.now();
      const dates: Record<string, number> = {};
      tracks.forEach((tr, i) => {
        const key = `${tr.source}:${tr.id}`;
        dates[key] = p.track_added_at?.[key] ?? base + i;
      });
      if (p.track_added_by) for (const key of Object.keys(p.track_added_by)) {
        if (!(key in dates)) delete p.track_added_by[key];
      }
      p.track_added_at = dates;
      p.tracks = tracks;
      save();
      return true;
    },
    playlist_rename: (a) => {
      const x = playlist(a.id);
      if (x) x.name = a.name;
      save();
      if (x?.collab?.role === "member") void host.account.collabEdit(x.id, [], [], { name: a.name });
    },
    playlist_delete: (a) => {
      const x = playlist(a.id);
      if (!x) return;
      // Deleting a joined playlist means leaving it.
      if (x.collab?.role === "member") { void host.account.collabLeave(x.id); return; }
      lib().playlists = lib().playlists.filter((y) => y.id !== a.id);
      lib().playlist_trash = [{ id: x.id, name: x.name, playlist: x, at: Date.now() }, ...(lib().playlist_trash ?? [])].slice(0, 30);
      save();
    },
    playlist_restore: (a) => {
      const it = (lib().playlist_trash ?? []).find((x) => x.id === a.id);
      if (!it?.playlist) return;
      lib().playlist_trash = (lib().playlist_trash ?? []).filter((x) => x.id !== a.id);
      lib().playlists.unshift(it.playlist);
      save();
    },
    playlist_purge: (a) => { lib().playlist_trash = (lib().playlist_trash ?? []).filter((x) => x.id !== a.id); save(); },
    playlist_add: (a) => {
      const x = playlist(a.id);
      if (x) {
        const added = a.tracks as Track[];
        if (x.collab?.role === "member") {
          // Change it here at once, then tell the server (it answers with the real list).
          const have = new Set(x.tracks.map((t) => `${t.source}:${t.id}`));
          const fresh = added.filter((t) => !have.has(`${t.source}:${t.id}`));
          const me = host.account.myUserId();
          x.track_added_at = x.track_added_at ?? {};
          x.track_added_by = x.track_added_by ?? {};
          const base = Date.now();
          fresh.forEach((t, i) => {
            const tid = `${t.source}:${t.id}`;
            x.track_added_at![tid] = base + i;
            if (me) x.track_added_by![tid] = me;
          });
          x.tracks.push(...fresh);
          save();
          if (fresh.length) void host.account.collabEdit(x.id, fresh, []);
          return;
        }
        x.track_added_at = x.track_added_at ?? {};
        const maxTs = Object.values(x.track_added_at).reduce((m, v) => (v > m ? v : m), 0);
        const base = Math.max(Date.now(), maxTs + 1);
        added.forEach((t, i) => { x.track_added_at![`${t.source}:${t.id}`] = base + i; });
        // Added by the owner: no "added by" entry.
        if (x.track_added_by) for (const t of added) delete x.track_added_by[`${t.source}:${t.id}`];
        x.tracks.push(...added);
      }
      save();
    },
    playlist_remove: (a) => {
      const x = playlist(a.id);
      if (x) {
        const [removed] = x.tracks.splice(a.index, 1);
        if (removed) {
          const tid = `${removed.source}:${removed.id}`;
          const gone = !x.tracks.some((t) => `${t.source}:${t.id}` === tid);
          if (gone && x.track_added_at) delete x.track_added_at[tid];
          if (gone && x.track_added_by) delete x.track_added_by[tid];
          if (gone && x.collab?.role === "member") {
            save();
            void host.account.collabEdit(x.id, [], [tid]);
            return;
          }
        }
      }
      save();
    },
    playlist_remove_many: (a) => {
      const x = playlist(a.id);
      if (!x) return;
      const drop = new Set<number>(a.indices);
      const before = x.tracks.map((t) => `${t.source}:${t.id}`);
      x.tracks = x.tracks.filter((_, i) => !drop.has(i));
      const present = new Set(x.tracks.map((t) => `${t.source}:${t.id}`));
      if (x.track_added_at) {
        for (const tid of Object.keys(x.track_added_at)) if (!present.has(tid)) delete x.track_added_at[tid];
      }
      if (x.track_added_by) {
        for (const tid of Object.keys(x.track_added_by)) if (!present.has(tid)) delete x.track_added_by[tid];
      }
      save();
      if (x.collab?.role === "member") {
        const removed = [...new Set(before.filter((tid) => !present.has(tid)))];
        if (removed.length) void host.account.collabEdit(x.id, [], removed);
      }
    },
    playlist_move: (a) => {
      const x = playlist(a.id);
      if (x?.tracks[a.from]) { const [it] = x.tracks.splice(a.from, 1); x.tracks.splice(a.to, 0, it); }
      save();
      if (x?.collab?.role === "member") void host.account.collabEdit(x.id, [], [], { order: x.tracks.map((t) => `${t.source}:${t.id}`) });
    },
    // The UI picks and encodes the picture (lib/picture.ts); it stays in the browser.
    playlist_set_cover: (a) => {
      const x = playlist(a.id);
      if (x?.collab?.role === "member") { host.toast("collab.owner_only", "info"); return; }
      if (x && typeof a.data === "string" && a.data.startsWith("data:image/")) { x.cover = a.data; save(); }
    },
    playlist_remove_cover: (a) => { const x = playlist(a.id); if (x?.collab?.role === "member") { host.toast("collab.owner_only", "info"); return; } if (x) { x.cover = null; save(); } },
    list_insert: (a) => {
      const l = a.list as ListKey, tr = a.track as Track, i = a.index as number;
      if (l.kind === "playlist") playlist(l.id)?.tracks.splice(i, 0, tr);
      else if (l.kind === "liked") lib().liked.splice(i, 0, tr);
      else if (l.kind === "recent") lib().recent.splice(i, 0, { kind: "song", track: tr });
      save();
    },
    pin: (a) => { lib().pinned = a.on ? [...lib().pinned, a.list] : lib().pinned.filter((l) => !sameList(l, a.list)); save(); },
    ...folderHandlers(lib, save),
    save_album: (a) => { const l = { ...a.list, tracks: [] } as ListKey; lib().saved_albums = a.on ? [...lib().saved_albums, l] : lib().saved_albums.filter((x) => !sameList(x, l)); save(); },
    follow: (a) => {
      const wasFollowing = lib().followed.some((x) => norm(x) === norm(a.artist));
      lib().followed = a.on
        ? (wasFollowing ? lib().followed : [...lib().followed, a.artist])
        : lib().followed.filter((x) => norm(x) !== norm(a.artist));
      save();
      if (wasFollowing !== Boolean(a.on)) {
        const cached = host.cachedArtist(norm(a.artist));
        if (cached?.info) {
          const next = Math.max(0, (cached.info.fans ?? 0) + (a.on ? 1 : -1));
          cached.info = { ...cached.info, fans: next > 0 ? next : null };
        }
        server.setArtistFollow(a.artist, Boolean(a.on)).catch(() => {});
      }
    },
    list_opened: (a) => { lib().recent_lists = [a.list, ...lib().recent_lists.filter((l) => !sameList(l, a.list))].slice(0, 20); save(); },
    recent_remove: (a) => { lib().recent.splice(a.index, 1); save(); },
    recent_remove_track: (a) => { const k = trackKey(a.track); lib().recent = lib().recent.filter((r) => !(r.kind === "song" && trackKey(r.track) === k)); save(); },
    hide_sidebar: (a) => { lib().hidden_sidebar.push(a.id); save(); },
    hide_artist: (a) => {
      const n = norm(a.artist);
      const cur = (lib().hidden_artists ?? []).filter((x) => norm(x) !== n);
      lib().hidden_artists = a.on ? [...cur, a.artist] : cur;
      save();
    },
    hidden_artists: () => lib().hidden_artists ?? [],
    toggle_hidden_artist: (a) => handlers.hide_artist({ artist: a.name, on: !(lib().hidden_artists ?? []).some((x) => norm(x) === norm(a.name)) }),
    search_history_add: (a) => { if (privateActive()) return; lib().search_history = [a.item, ...lib().search_history.filter((x) => JSON.stringify(x) !== JSON.stringify(a.item))].slice(0, 20); save(); },
    search_history_remove: (a) => { lib().search_history.splice(a.index, 1); save(); },
  };
  // Only the synchronous mutation runs inside the transaction. Network
  // requests (collaboration, charts) never hold up a different tab's edit.
  return Object.fromEntries(Object.entries(handlers).map(([name, handler]) => [name, async (args: Record<string, any>) => {
    let result: unknown;
    const rows = name === "playlist_remove" || name === "playlist_remove_many" || name === "playlist_move"
      ? playlist(args.id)?.tracks : undefined;
    await host.editLibrary(() => {
      if (rows) {
        const current = playlist(args.id)?.tracks;
        if (!current) return false;
        if (current !== rows && !remapRows(name, args, rows, current)) return false;
      }
      changed = false;
      result = handler(args);
      return changed;
    });
    return result;
  }]));
}
