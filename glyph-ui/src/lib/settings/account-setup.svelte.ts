import { PROFILE_SECTIONS } from "../api/types";
import type { ProfileSettingsData } from "./types";

export const setupFeeds = {
  cards: "home.quick_access", new_releases: "sp.notify.releases",
  charts: "discover.charts", people: "discover.find",
};

export function untouched(s: ProfileSettingsData) {
  return !s.setup_done && !s.avatar && !s.avatar_url && !s.banner && !s.banner_url &&
    !s.color && !s.display_name && !s.links?.length && !s.playlists?.length &&
    !s.public && !s.show_now && !s.show_recent && !s.show_top && !s.show_artists &&
    (!s.taste_match || s.taste_match === "mutual") &&
    (!s.sections?.length || s.sections.join() === PROFILE_SECTIONS.join());
}

export function makeSetup(kind: "register" | "invite" | "edit", handle: string, profile?: ProfileSettingsData) {
  return {
    kind, handle, pending: kind === "register", later: false, step: 0,
    name: profile?.display_name ?? "", color: profile?.color ?? "",
    avatar: profile?.avatar_url ?? "", banner: profile?.banner_url ?? "",
    // A new account starts with a public profile; existing ones keep their choice.
    profile, public: profile ? !!profile.public : kind === "register", show_top: !!profile?.show_top, show_artists: !!profile?.show_artists,
    feeds: {} as Record<string, boolean>,
  };
}

export type Setup = ReturnType<typeof makeSetup>;
export const setup = $state({
  active: null as Setup | null,
  retry: null as Setup | null,
  offer: null as string | null,
  back: null as (() => void) | null,
});

function key(server: string, handle: string) {
  return "glyph.profile.setup:" + server + ":" + handle;
}

// Local fallback for offline dismissal and servers without setup_done.
export function rememberSetup(server: string, handle: string) {
  setup.offer = null;
  try { localStorage.setItem(key(server, handle), "1"); } catch { /* Storage is optional. */ }
}

export function considerSetup(server: string, handle: string, s: ProfileSettingsData) {
  if (setup.active || !untouched(s)) {
    setup.offer = null;
    return;
  }
  try { if (localStorage.getItem(key(server, handle))) return; } catch { /* Use server state. */ }
  setup.offer = handle;
}
