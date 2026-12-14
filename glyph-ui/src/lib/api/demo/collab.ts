// Demo handlers for playlists made together and the public playlist search.
// Everything here is made up. Commands the Rust / Tauri side implements
// (dispatch.rs; the web player does the same in web-account.ts):
//
//   collab_refresh      {}                                  -> CollabList   (also mirrors joined playlists into the library as `collab:{owner_id}:{id}`)
//   collab_get          { id }                              -> CollabPlaylist | null   (id = library playlist id, own or joined)
//   collab_invite       { id, handle?: string }             -> { code?: string, url?: string }   (with handle: a direct invite, `{}`; without: the open link)
//   collab_revoke_link  { id }                              -> void
//   collab_remove_member { id, member: string }             -> void   (member handle; your own handle = leave)
//   collab_invite_info  { code }                            -> InviteInfo ; errors: not_found
//   collab_accept       { code }                            -> CollabSummary ; errors: not_found, bad_request
//   collab_decline      { code }                            -> void
//   playlist_search     { q: string }                       -> PublicSearch   (playlists people show on their public profile)
//
// Also changed here: playlist_add / playlist_remove / playlist_remove_many keep
// `track_added_by` (a member adds under their own id, the owner removes the
// entry); playlist_rename / playlist_move on a joined playlist do nothing
// (only the owner changes those). Deleting a joined playlist leaves it
// (lists.ts playlist_delete).
//
// Demo data: "Sunday Morning" (pl-2) is shared with two people and has the
// open invite link https://glyph.my/i/demo1234ab; one direct invite
// ("Road Trip Radio" from sol_v, code demoinv001) waits to be accepted.
import { fuzzyMatchText, fuzzyWordEq } from "../../fuzzy";
import type { DemoCtx, DemoHandler } from "../demo";
import type { CollabList, CollabPlaylist, CollabSummary, InviteInfo, PendingInvite, Person, Playlist, PlaylistHit, Track } from "../types";
import { TRACKS, hash } from "../demo-data";

const sha = (seed: string) => "aa" + hash(seed).toString(16).padStart(62, "0");
const person = (handle: string): Person => ({ id: `u-demo-${handle}`, handle, avatar: sha(handle) });

export const DEMO_ME = person("demo_user");
const IDA = person("ida_m");
const TEO = person("teo");
const SOL = person("sol_v");
const PEOPLE = new Map([DEMO_ME, IDA, TEO, SOL].map((p) => [p.handle, p]));
const byId = (id: string) => [...PEOPLE.values()].find((p) => p.id === id);

const LINK_BASE = "https://glyph.my/i/";
const tid = (t: Track) => `${t.source}:${t.id}`;

/** Sharing state of my own playlists (library id -> who is in, open link). */
const shared = new Map<string, { members: Person[]; link: string | null }>([
  ["pl-2", { members: [IDA, TEO], link: `${LINK_BASE}demo1234ab` }],
]);
/** Direct invites for me. */
let invites: InviteInfo[] = [
  { code: "demoinv001", owner: SOL, playlist_id: "pp-sol_v-0", name: "Road Trip Radio", cover: null, songs: 12, direct: true },
];
/** Invites I sent by handle (playlist id -> pending invites). */
const sent = new Map<string, PendingInvite[]>([
  ["pl-2", [{ code: "demosent01", person: SOL }]],
]);

const lib = (ctx: DemoCtx) => ctx.library;
const find = (ctx: DemoCtx, id: unknown) => lib(ctx).playlists.find((p) => p.id === id);
const isJoined = (p: Playlist) => p.collab?.role === "member";
const ownerOf = (p: Playlist) => PEOPLE.get(p.collab?.owner ?? "") ?? { id: p.collab?.owner_id ?? "", handle: p.collab?.owner ?? "", avatar: null };

function ownedIds(): string[] {
  return [...shared.entries()].filter(([, s]) => s.members.length > 0 || s.link).map(([id]) => id);
}

/** Marks my shared playlists in the library (what the real app does on every refresh). */
function sync(ctx: DemoCtx) {
  const owned = new Set(ownedIds());
  for (const p of lib(ctx).playlists) {
    if (isJoined(p)) continue;
    if (owned.has(p.id)) p.collab = { owner: DEMO_ME.handle, owner_id: DEMO_ME.id, id: p.id, role: "owner" };
    else if (p.collab) p.collab = null;
  }
}

function build(ctx: DemoCtx, p: Playlist): CollabPlaylist {
  const joined = isJoined(p);
  const owner = joined ? ownerOf(p) : DEMO_ME;
  const members = joined ? [DEMO_ME, IDA] : shared.get(p.id)?.members ?? [];
  const added_by = { ...(p.track_added_by ?? {}) };
  const seen = new Map<string, Person>([[owner.id, owner]]);
  for (const m of members) seen.set(m.id, m);
  for (const uid of Object.values(added_by)) {
    const x = byId(uid);
    if (x) seen.set(x.id, x);
  }
  const pending = joined ? [] : (sent.get(p.id) ?? []);
  return {
    owner, id: joined ? p.collab!.id : p.id, name: p.name, description: p.description ?? "", cover: null,
    tracks: p.tracks, added_by, added_at: { ...(p.track_added_at ?? {}) }, members, people: [...seen.values()],
    role: joined ? "member" : "owner", link: joined ? null : shared.get(p.id)?.link ?? null, pending, ready: true,
  };
}

function summary(p: Playlist): CollabSummary {
  const owner = ownerOf(p);
  return { owner, id: p.collab!.id, name: p.name, cover: null, songs: p.tracks.length, members: 2, role: "member" };
}

const listOf = (ctx: DemoCtx): CollabList => {
  sync(ctx);
  return { playlists: lib(ctx).playlists.filter(isJoined).map(summary), invites: [...invites], owned: ownedIds() };
};

const pick = (start: number, len: number) => Array.from({ length: len }, (_, i) => TRACKS[(start + i * 3) % TRACKS.length]);

/** Joined playlist from a direct invite. */
function joinSol(ctx: DemoCtx, inv: InviteInfo): CollabSummary {
  const id = `collab:${inv.owner.id}:${inv.playlist_id}`;
  let p = lib(ctx).playlists.find((x) => x.id === id);
  if (!p) {
    const tracks = pick(5, inv.songs);
    const added_by: Record<string, string> = {};
    tracks.forEach((t, i) => { if (i % 3 === 1) added_by[tid(t)] = IDA.id; });
    tracks.forEach((t, i) => { if (i % 4 === 2) added_by[tid(t)] = DEMO_ME.id; });
    const now = Date.now();
    const track_added_at: Record<string, number> = {};
    tracks.forEach((t, i) => { track_added_at[tid(t)] = now - (tracks.length - i) * 3_600_000; });
    p = {
      id, name: inv.name, tracks, owner: inv.owner.handle, created_at: now, track_added_at, track_added_by: added_by,
      collab: { owner: inv.owner.handle, owner_id: inv.owner.id, id: inv.playlist_id, role: "member" },
    };
    lib(ctx).playlists.push(p);
  }
  return summary(p);
}

const NAMES = ["Evening Loop", "Gym Mix", "Slow Mornings"];
const SEARCHABLE = ["rowan", "ida_m", "teo", "nora", "pim", "sol_v", "maria", "mailo"];

function profileRank(handle: string, query: string): number {
  if (handle === query) return 0;
  if (handle.startsWith(query)) return 1;
  if (handle.includes(query)) return 2;
  if (fuzzyMatchText(handle, query)) return 3;
  const needle = query.replaceAll("_", "");
  if (needle.length < 3) return Infinity;
  const compact = handle.replaceAll("_", "");
  if (compact.includes(needle)) return 4;
  const edits = needle.length >= 7 ? 2 : 1;
  for (let end = needle.length - edits; end <= Math.min(compact.length, needle.length + edits); end++) {
    if (fuzzyWordEq(needle, compact.slice(0, end))) return 4;
  }
  return Infinity;
}


export const handlers: Record<string, DemoHandler> = {
  collab_refresh: (ctx) => listOf(ctx),

  collab_get: (ctx, a) => {
    const p = find(ctx, a.id);
    sync(ctx);
    return p && (isJoined(p) || p.collab) ? build(ctx, p) : null;
  },

  collab_invite: (ctx, a) => {
    const p = find(ctx, a.id);
    if (!p || isJoined(p)) throw new Error("not_found");
    const st = shared.get(p.id) ?? { members: [], link: null };
    shared.set(p.id, st);
    const handle = typeof a.handle === "string" ? a.handle.trim().replace(/^@/, "").toLowerCase() : "";
    if (handle) {
      if (handle === DEMO_ME.handle) throw new Error("bad_request: that is you");
      const list = sent.get(p.id) ?? [];
      if (st.members.some((m) => m.handle === handle) || list.some((x) => x.person.handle === handle)) throw new Error("bad_request: already invited");
      if (!SEARCHABLE.includes(handle)) throw new Error("not_found");
      const target = PEOPLE.get(handle) ?? person(handle);
      sent.set(p.id, [...list, { code: `demosent${hash(`${p.id}:${handle}`).toString(36).slice(0, 6)}`, person: target }]);
      sync(ctx);
      ctx.saveLibrary();
      return {};
    }
    if (!st.link) st.link = `${LINK_BASE}demo${hash(`${p.id}${Date.now()}`).toString(36).slice(0, 6)}`;
    sync(ctx);
    ctx.saveLibrary();
    return { code: st.link.slice(LINK_BASE.length), url: st.link };
  },

  collab_revoke_link: (ctx, a) => {
    const st = shared.get(String(a.id));
    if (st) st.link = null;
    sync(ctx);
    ctx.saveLibrary();
  },

  collab_remove_member: (ctx, a) => {
    const p = find(ctx, a.id);
    const member = String(a.member ?? "").replace(/^@/, "").toLowerCase();
    if (!p) return;
    if (isJoined(p)) {
      if (member === DEMO_ME.handle) {
        lib(ctx).playlists = lib(ctx).playlists.filter((x) => x.id !== p.id);
        ctx.saveLibrary();
      }
      return;
    }
    const st = shared.get(p.id);
    if (st) st.members = st.members.filter((m) => m.handle !== member);
    sync(ctx);
    ctx.saveLibrary();
  },

  collab_invite_info: (ctx, a) => {
    const code = String(a.code ?? "");
    const inv = invites.find((i) => i.code === code);
    if (inv) {
      const tracks = pick(5, inv.songs);
      const added_by: Record<string, string> = {};
      tracks.forEach((t, i) => { added_by[tid(t)] = i % 3 === 1 ? IDA.handle : inv.owner.handle; });
      return { ...inv, tracks, members: [IDA], added_by } satisfies InviteInfo;
    }
    for (const [id, st] of shared) {
      if (st.link?.endsWith(`/${code}`)) {
        const p = find(ctx, id);
        if (p) return { code, owner: DEMO_ME, playlist_id: id, name: p.name, cover: null, songs: p.tracks.length, direct: false, tracks: p.tracks, members: st.members } satisfies InviteInfo;
      }
    }
    throw new Error("not_found");
  },

  collab_accept: (ctx, a) => {
    const code = String(a.code ?? "");
    const inv = invites.find((i) => i.code === code);
    if (!inv) {
      for (const st of shared.values()) if (st.link?.endsWith(`/${code}`)) throw new Error("bad_request: you are the owner");
      throw new Error("not_found");
    }
    invites = invites.filter((i) => i.code !== code);
    const sum = joinSol(ctx, inv);
    ctx.saveLibrary();
    return sum;
  },

  collab_decline: (_, a) => {
    const code = String(a.code ?? "");
    invites = invites.filter((i) => i.code !== code);
    for (const [pid, list] of sent) {
      const next = list.filter((x) => x.code !== code);
      if (next.length !== list.length) sent.set(pid, next);
    }
  },

  share_open: (_, a) => {
    const id = String(a.id ?? "AbC123xy");
    return {
      share_kind: "playlist",
      name: "Midnight Drive",
      code: `demo-share-${id}`,
      link: `https://glyph.my/p/${id}`,
      author: SOL.handle,
      tracks: pick(2, 8),
    };
  },

  playlist_search: (_, a) => {
    const q = String(a.q ?? "").trim().toLowerCase();
    if (!q) return { profiles: [], playlists: [] };
    const handle = q.replace(/^@/, "");
    const profiles = /^[a-z0-9_]{3,22}$/.test(handle) && /[a-z0-9]/.test(handle)
      ? SEARCHABLE.map((h) => ({ h, rank: profileRank(h, handle) }))
          .filter(({ rank }) => Number.isFinite(rank))
          .sort((a, b) => a.rank - b.rank)
          .map(({ h }) => person(h)) : [];
    const hits: PlaylistHit[] = [];
    for (const h of SEARCHABLE) {
      const n = hash(h);
      NAMES.slice(0, 1 + (n % 3)).forEach((name, i) => {
        if (fuzzyMatchText(name, q) || fuzzyMatchText(h, q)) {
          hits.push({ owner: person(h), id: `pp-${h}-${i}`, name, cover: null, songs: 4 + i * 2 });
        }
      });
    }
    return { profiles, playlists: hits.slice(0, 30) };
  },

  playlist_add: (ctx, a) => {
    const p = find(ctx, a.id);
    if (!p) return;
    const have = new Set(p.tracks.map(tid));
    const fresh = (a.tracks as Track[]).filter((t) => !have.has(tid(t)));
    const now = Date.now();
    p.track_added_at = p.track_added_at ?? {};
    fresh.forEach((t, i) => {
      p.track_added_at![tid(t)] = now + i;
      if (isJoined(p)) (p.track_added_by ??= {})[tid(t)] = DEMO_ME.id;
      else if (p.track_added_by) delete p.track_added_by[tid(t)];
    });
    p.tracks.push(...(a.tracks as Track[]));
    ctx.saveLibrary();
  },

  playlist_remove: (ctx, a) => {
    const p = find(ctx, a.id);
    if (!p) return;
    const [gone] = p.tracks.splice(a.index, 1);
    if (gone && !p.tracks.some((t) => tid(t) === tid(gone))) prune(p);
    ctx.saveLibrary();
  },

  playlist_remove_many: (ctx, a) => {
    const p = find(ctx, a.id);
    if (!p) return;
    const drop = new Set<number>(a.indices);
    p.tracks = p.tracks.filter((_, i) => !drop.has(i));
    prune(p);
    ctx.saveLibrary();
  },

  playlist_rename: (ctx, a) => {
    const p = find(ctx, a.id);
    if (!p || isJoined(p)) return;
    p.name = a.name;
    ctx.saveLibrary();
  },

  playlist_move: (ctx, a) => {
    const p = find(ctx, a.id);
    if (!p || isJoined(p)) return;
    const [it] = p.tracks.splice(a.from, 1);
    p.tracks.splice(a.to, 0, it);
    ctx.saveLibrary();
  },
};

function prune(p: Playlist) {
  const present = new Set(p.tracks.map(tid));
  for (const m of [p.track_added_at, p.track_added_by]) {
    if (m) for (const k of Object.keys(m)) if (!present.has(k)) delete m[k];
  }
}
