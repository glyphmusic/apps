// Playlists made together: who is in one, who added which song, invites
// and the invite link. The playlists themselves live in the library (a
// joined one has `collab.role === "member"`); this keeps what the server
// knows about the people and the open dialogs.
import { backend } from "./api/backend";
import { app } from "./state.svelte";
import type { CollabList, CollabPlaylist, InviteInfo, Person, Playlist, PlaylistHit, Track } from "./api/types";
import { t } from "./i18n.svelte";

export const collab = $state({
  /** Library playlist id -> what the server says about it. */
  info: {} as Record<string, CollabPlaylist | null>,
  /** Avatar / cover URLs by `handle/sha`. */
  images: {} as Record<string, string | null>,
  /** Invites to me (people who asked me to edit their playlist). */
  invites: [] as InviteInfo[],
  /** Library playlist id whose "Invite people" dialog is open. */
  inviteFor: null as string | null,
  /** Invite code whose "Join playlist" dialog is open (a link was opened). */
  accept: null as string | null,
  /** Who edits a playlist shown on a profile, by `shownKey`: owner first. */
  shown: {} as Record<string, Person[]>,
  /** Who added which song of such a playlist (`source:id` -> handle), by `shownKey`. */
  shownBy: {} as Record<string, Record<string, string>>,
});

/** Key of a profile playlist as the list view knows it (`@handle` + name). */
export function shownKey(author: string, title: string): string {
  return `${author.toLowerCase()}
${title}`;
}

export interface ShownPlaylist { tracks: Track[]; avatar?: string | null; members: { handle: string; avatar?: string | null }[]; added_by?: Record<string, string> }

/** Songs of a playlist shown on `handle`'s profile; keeps who edits it. */
export async function loadShownPlaylist(handle: string, id: string, title: string): Promise<Track[]> {
  const full = await backend().call<ShownPlaylist | Track[] | null>("profile_playlist", { handle, id });
  // Older backends answered with the songs only.
  if (!full || Array.isArray(full)) return full ?? [];
  const people = [{ handle, avatar: full.avatar ?? null }, ...(full.members ?? [])];
  const key = shownKey(`@${handle}`, title);
  collab.shown[key] = people.map((m) => ({ id: "", handle: m.handle, avatar: m.avatar ?? null }));
  collab.shownBy[key] = full.added_by ?? {};
  return full.tracks ?? [];
}

const asked = new Set<string>();
const fetching = new Set<string>();
const inFlight = new Map<string, Promise<CollabPlaylist | null>>();
const lastFetchedAt = new Map<string, number>();

/** Minimum gap between automatic background/focus refreshes of the same playlist. */
const MIN_AUTO_REFRESH_MS = 10_000;

/** The sync id of a song inside a playlist (`source:id`). */
export function songId(t: Track): string {
  return `${t.source}:${t.id}`;
}

/** URL of a picture (avatar or cover) a person has on the server. */
export function imageOf(handle: string | null | undefined, sha: string | null | undefined): string | null {
  if (!handle || !sha) return null;
  const k = `${handle}/${sha}`;
  if (k in collab.images) return collab.images[k];
  // Called from templates: no state change here, only once the answer comes.
  if (fetching.has(k)) return null;
  fetching.add(k);
  backend().call<string | null>("profile_image", { handle, sha })
    .then((url) => { collab.images[k] = url ?? null; })
    .catch(() => {});
  return null;
}

export function avatarOf(p: Person | null | undefined): string | null {
  if (!p) return null;
  if (p.handle === app.account?.handle && app.ownAvatarUrl) return app.ownAvatarUrl;
  return imageOf(p.handle, p.avatar);
}

const handleAvatars = $state<Record<string, string | null>>({});
const fetchingHandles = new Set<string>();

/** Resolves a user's avatar URL when only their handle is known (e.g. shared playlist author). */
export function avatarByHandle(handle: string | null | undefined): string | null {
  const h = handle?.replace(/^@/, "").trim();
  if (!h) return null;
  if (h === app.account?.handle && app.ownAvatarUrl) return app.ownAvatarUrl;
  const key = h.toLowerCase();
  if (key in handleAvatars) return handleAvatars[key] ? imageOf(h, handleAvatars[key]) : null;
  if (fetchingHandles.has(key)) return null;
  fetchingHandles.add(key);
  backend().call<{ avatar?: string | null } | null>("profile", { handle: h })
    .then((p) => { handleAvatars[key] = p?.avatar ?? null; })
    .catch(() => { handleAvatars[key] = null; });
  return null;
}

/** Load (once, or again with `force`) what the server knows about a playlist. */
export async function loadInfo(id: string, force = false): Promise<CollabPlaylist | null> {
  if (!app.account) return null;
  if (!force && asked.has(id)) return collab.info[id] ?? null;
  const pending = inFlight.get(id);
  if (pending) return pending;
  asked.add(id);
  const req = backend().call<CollabPlaylist | null>("collab_get", { id })
    .then((info) => {
      collab.info[id] = info ?? null;
      lastFetchedAt.set(id, Date.now());
      return info ?? null;
    })
    .catch(() => {
      collab.info[id] = collab.info[id] ?? null;
      return null;
    })
    .finally(() => {
      inFlight.delete(id);
    });
  inFlight.set(id, req);
  return req;
}

/** Keeps a collaborative playlist's members, pending invites and songs fresh
 *  while it is open, without aggressively re-syncing the whole playlist. */
export function watchCollab(id: string, intervalMs = 30_000): () => void {
  const refresh = (respectCooldown: boolean) => {
    if (!app.account) return;
    if (typeof document !== "undefined" && document.visibilityState !== "visible") return;
    if (respectCooldown && Date.now() - (lastFetchedAt.get(id) ?? 0) < MIN_AUTO_REFRESH_MS) return;
    void loadInfo(id, true);
  };
  refresh(true);
  const timer = setInterval(() => refresh(true), intervalMs);
  const onVis = () => {
    if (document.visibilityState === "visible") refresh(true);
  };
  if (typeof document !== "undefined") document.addEventListener("visibilitychange", onVis);
  return () => {
    clearInterval(timer);
    if (typeof document !== "undefined") document.removeEventListener("visibilitychange", onVis);
  };
}

/** Ask the server again: joined playlists, invites to me. */
export async function refreshCollab(): Promise<void> {
  if (!app.account) { collab.invites = []; return; }
  try {
    const l = await backend().call<CollabList | null>("collab_refresh");
    collab.invites = l?.invites ?? [];
  } catch { /* offline: keep what we had */ }
}

/** The people of a playlist: owner first, then the others. */
export function peopleOf(p: Playlist | undefined, info: CollabPlaylist | null | undefined): Person[] {
  if (info) return [info.owner, ...info.members];
  if (!p || !app.account) return [];
  // Someone else's playlist, before the server answered: its owner.
  if (p.collab?.role === "member") return [{ id: p.collab.owner_id, handle: p.collab.owner, avatar: null }];
  // An own playlist nobody else edits yet: just me.
  return [{ id: "", handle: app.account.handle, avatar: null }];
}

/** Who added a song, when more than one person edits the playlist. */
export function addedBy(p: Playlist | undefined, info: CollabPlaylist | null | undefined, t: Track): Person | null {
  if (!info || !info.members.length) return null;
  const uid = (p?.track_added_by ?? info.added_by)?.[songId(t)];
  if (!uid) return info.owner;
  return info.people.find((x) => x.id === uid) ?? info.owner;
}

/** The pictures and names of a playlist were clicked: one person opens
 *  their profile, several open a menu to pick whose (like a song with
 *  several artists). */
export function openPeople(e: MouseEvent, people: Person[]) {
  if (people.length <= 1) {
    if (people[0]) app.openProfilePage(people[0].handle);
    return;
  }
  const r = (e.currentTarget as HTMLElement | null)?.getBoundingClientRect();
  app.openCtx({ x: r ? r.left : e.clientX, y: r ? r.bottom + 6 : e.clientY, track: null, people });
}

/** Who added a song of a playlist shown on a profile (owner when nobody else). */
export function shownAddedBy(author: string, title: string, t: Track): Person | null {
  const key = shownKey(author, title);
  const people = collab.shown[key];
  if (!people || people.length < 2) return null;
  const h = collab.shownBy[key]?.[songId(t)];
  if (!h) return people[0];
  return people.find((p) => p.handle === h) ?? { id: "", handle: h, avatar: null };
}

export function openInvite(id: string) {
  app.ctx = null;
  collab.inviteFor = id;
  void loadInfo(id, true);
}

export function openAccept(code: string) {
  app.ctx = null;
  collab.accept = code;
}

/** A playlist someone shows on their public profile (a search hit): its
 *  songs come from the server, like on the profile page. */
export async function openPublicPlaylist(hit: PlaylistHit) {
  const h = hit.owner.handle;
  const same = () => app.openList?.kind === "album" && app.openList.artist === `@${h}` && app.openList.profilePlaylistId === hit.id;
  app.openListView({ kind: "album", title: hit.name, playlistSource: `glyph:${hit.owner.id}:${hit.id}`, profilePlaylistId: hit.id, playlistCreatedAt: hit.created_at, artist: `@${h}`, tracks: [], loading: true }, false);
  try {
    const full = await loadShownPlaylist(h, hit.id, hit.name);
    if (same() && app.openList?.kind === "album") app.openList = { ...app.openList, tracks: full, loading: false };
  } catch {
    if (same() && app.openList?.kind === "album") app.openList = { ...app.openList, loading: false };
    app.toast(t("collab.failed"), "info");
  }
}

/** `https://glyph.my/i/<code>` or `glyph://invite/<code>` -> the code. */
export function inviteCode(text: string): string | null {
  const m = text.trim().match(/^(?:glyph:\/\/invite\/|https?:\/\/[^/\s]+\/i\/)([A-Za-z0-9_-]{6,64})\/?(?:[?#].*)?$/);
  return m ? m[1] : null;
}
