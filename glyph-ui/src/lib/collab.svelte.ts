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
});

const asked = new Set<string>();
const fetching = new Set<string>();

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

/** Load (once, or again with `force`) what the server knows about a playlist. */
export async function loadInfo(id: string, force = false): Promise<CollabPlaylist | null> {
  if (!app.account) return null;
  if (!force && asked.has(id)) return collab.info[id] ?? null;
  asked.add(id);
  try {
    const info = await backend().call<CollabPlaylist | null>("collab_get", { id });
    collab.info[id] = info ?? null;
    return info ?? null;
  } catch {
    collab.info[id] = collab.info[id] ?? null;
    return null;
  }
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
  const same = () => app.openList?.kind === "album" && app.openList.artist === `@${h}` && app.openList.title === hit.name;
  app.openListView({ kind: "album", title: hit.name, artist: `@${h}`, tracks: [], loading: true }, false);
  try {
    const full = await backend().call<Track[] | null>("profile_playlist", { handle: h, id: hit.id });
    if (same() && app.openList?.kind === "album") app.openList = { ...app.openList, tracks: full ?? [], loading: false };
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
