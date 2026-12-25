// Account sign-in, E2E keyring, library/stats sync, and public profiles for the
// browser player (/web). Mirrors glyph-core::{account, sync, e2e, e2e_sync} and
// glyph-tauri::account commands.
import { encodePicture, pictureCanvas } from "../picture";
import type {
  Account, BackendEvents, CollabList, CollabPlaylist, CollabRef, Config, Library, LibraryFolder, ListKey, Playlist, Profile, RecentItem, SearchItem, Track,
} from "./types";
import type { ProfileSettingsData } from "../settings/types";
import { listId, normalizeProfileSections, sameList, trackKey } from "./types";
import { adminPathOk } from "../admin/api";
import {
  b64url, DataKey, deriveLoginKey, derivePasswordKey, DeviceKey, openFromDevice, randomBytes,
  sealToDevice, splitPairCode, suspiciousSignInSalt, SYNC_KIND, type SyncItem, unwrapWithPassword, wrapWithPassword,
} from "./web-e2e";
import {
  ApiError, server, serverOrigin, setOptionalAuth, wireTrack,
  type AccountSession, type DeviceInfo, type ProfileSettingsWire, type PublicProfile,
} from "./web-server";
import type { MonthStats, WebStats } from "./web-stats";
import { installId, load, loadBig, remove, save } from "./web-store";
import { computeTasteProfile } from "./web-taste";
import type { MatchSummary } from "./types";
import { emptyLibrary } from "./web-library";
import { positiveShares } from "../taste-match";
import { TASTE_SYNC_KEYS, applyTasteItem, isServerTaste, tasteSyncItems, type LocalTasteStore } from "./web-taste-sync";
import { SYNCED_SECTIONS, applySyncedSection, syncSectionValue } from "./settings-share";
import { clearWebDiscordToken, loadWebDiscordToken, saveWebDiscordToken } from "./web-discord";

const isSyncedSection = (k: string) => (SYNCED_SECTIONS as readonly string[]).includes(k);
const isPlainObj = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object" && !Array.isArray(v);

const MAX_PUSH_ITEMS = 500;
const MAX_PUSH_BYTES = 1_500_000;
const MAX_SINGLE_ITEM_BYTES = 980_000;

interface PushEntry {
  sealed: SyncItem;
  plain?: SyncItem;
  /** `readable`: `sealed` is the readable copy of a playlist the server may read.
   *  `plain_gone`: retires a readable copy. */
  mode?: "readable" | "plain_gone";
}

/** Library id of a joined playlist. */
const collabLibId = (ownerId: string, id: string) => `collab:${ownerId}:${id}`;
const isMemberCollab = (p: Playlist) => p.collab?.role === "member" || p.id.startsWith("collab:");

function chunkPushEntries(entries: PushEntry[]): PushEntry[][] {
  const enc = new TextEncoder();
  const chunks: PushEntry[][] = [];
  let cur: PushEntry[] = [];
  let curBytes = 12; // `{"items":[]}` overhead
  for (const entry of entries) {
    const itemBytes = enc.encode(JSON.stringify(entry.sealed)).length;
    if (itemBytes > MAX_SINGLE_ITEM_BYTES) {
      console.warn("[sync] skipping oversized sync item:", entry.sealed.kind, itemBytes);
      continue;
    }
    const nextBytes = curBytes + (cur.length > 0 ? 1 : 0) + itemBytes;
    if (cur.length > 0 && (cur.length >= MAX_PUSH_ITEMS || nextBytes > MAX_PUSH_BYTES)) {
      chunks.push(cur);
      cur = [];
      curBytes = 12;
    }
    cur.push(entry);
    curBytes += (cur.length > 1 ? 1 : 0) + itemBytes;
  }
  if (cur.length > 0) chunks.push(cur);
  return chunks;
}

interface StoredAccountSession {
  access_token: string;
  refresh_token: string;
  expires_at: number; // unix seconds
  device_id: string;
  account: {
    id: string;
    handle: string;
    device_limit: number;
    created_at: number;
    has_password: boolean;
  };
}

interface SyncJournal {
  rev: number;
  /** `${kind}\0${key}` -> { hash, rev, updated_at } */
  known: Record<string, { hash: string; rev: number; updated_at: number }>;
  /** blinded hex -> [plainKind, plainKey] */
  blind: Record<string, [string, string]>;
  /** keyring items from server: key -> value */
  keyring: Record<string, any>;
  /** Settings sections as the account last had them (fields the web does
   *  not know are sent back unchanged). */
  settings?: Record<string, Record<string, unknown>>;
  /** Playlist id -> rev of its readable server copy (readable playlists only). */
  plainRevs?: Record<string, number>;
}

interface KeyStore {
  device_key: string; // base64url 32-byte secret
  data_key?: string | null; // base64url 32-byte DataKey
  pw_key?: string | null; // base64url 32-byte vault key
}

interface GuestSnapshot {
  library: Library;
  stats: Record<string, MonthStats>;
}

const norm = (s: string) => s.trim().toLowerCase();
const nowSec = () => Math.floor(Date.now() / 1000);

export function detectPlatform(): string {
  const ua = typeof navigator !== "undefined" ? navigator.userAgent.toLowerCase() : "";
  if (ua.includes("android")) return "android";
  if (ua.includes("iphone") || ua.includes("ipad") || ua.includes("ipod")) return "ios";
  if (ua.includes("win")) return "windows";
  if (ua.includes("mac")) return "macos";
  if (ua.includes("linux")) return "linux";
  return "other";
}

export function detectDeviceName(): string {
  const ua = typeof navigator !== "undefined" ? navigator.userAgent : "";
  const nav = typeof navigator !== "undefined" ? (navigator as Navigator & { standalone?: boolean }) : undefined;
  const standalone = nav?.standalone === true
    || (typeof window !== "undefined" && window.matchMedia?.("(display-mode: standalone)").matches);
  if (standalone) {
    if (/iPhone|iPod/i.test(ua)) return "Glyph (iPhone)";
    if (/iPad/i.test(ua) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1)) return "Glyph (iPad)";
    if (/Android/i.test(ua)) return "Glyph (Android)";
    return "Glyph Web App";
  }
  const browser = ua.includes("Firefox/")
    ? "Firefox"
    : ua.includes("Edg/")
      ? "Edge"
      : ua.includes("Chrome/")
        ? "Chrome"
        : ua.includes("Safari/")
          ? "Safari"
          : "Browser";
  return `Glyph Web (${browser})`;
}

function trackSyncId(t: Track): string {
  return `${t.source}:${t.id}`;
}

function canonicalTrack(t: Track): Track {
  const w = wireTrack(t);
  const out: Track = { id: w.id, source: w.source, title: w.title, artist: w.artist };
  if (w.album != null) out.album = w.album;
  if (w.duration_ms != null) out.duration_ms = w.duration_ms;
  if (w.cover_url != null) out.cover_url = w.cover_url;
  if (w.isrc != null) out.isrc = w.isrc;
  if (w.permalink != null) out.permalink = w.permalink;
  if (w.external_ids && Object.keys(w.external_ids).length > 0) out.external_ids = w.external_ids;
  if (w.explicit) out.explicit = true;
  return out;
}

function playlistSyncValue(p: Playlist) {
  const out: Record<string, unknown> = {
    id: p.id,
    name: p.name,
    origin: p.origin ?? null,
    shared_by: p.shared_by ?? null,
    description: p.description ?? "",
    tracks: p.tracks.map(canonicalTrack),
    created_at: p.created_at ?? 0,
  };
  if (p.track_added_at && Object.keys(p.track_added_at).length > 0) {
    out.track_added_at = p.track_added_at;
  }
  if (p.track_added_by && Object.keys(p.track_added_by).length > 0) {
    out.track_added_by = p.track_added_by;
  }
  return out;
}

function likedInsertPos(lib: Library, id: string, ts: number): number {
  const map = lib.liked_at ?? {};
  const idx = lib.liked.findIndex((t) => {
    const tid = trackSyncId(t);
    const tTs = map[tid] ?? 0;
    return tTs < ts || (tTs === ts && tid > id);
  });
  return idx >= 0 ? idx : lib.liked.length;
}

function listSyncKey(l: ListKey): string {
  return listId(l);
}

function searchSyncKey(s: SearchItem): string {
  if (s.kind === "query") return `query:${norm(s.text)}`;
  if (s.kind === "artist") return `artist:${norm(s.name)}`;
  return `song:${trackSyncId(s.track)}`;
}

function legacySearchSyncKey(s: SearchItem): string {
  if (s.kind === "query") return `q:${norm(s.text)}`;
  if (s.kind === "artist") return `a:${norm(s.name)}`;
  return `t:${trackKey(s.track)}`;
}

function canonicalValue(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(canonicalValue);
  if (v && typeof v === "object") {
    const out: Record<string, unknown> = {};
    for (const k of Object.keys(v as Record<string, unknown>).sort()) {
      const val = (v as Record<string, unknown>)[k];
      if (val !== undefined) out[k] = canonicalValue(val);
    }
    return out;
  }
  return v;
}

function quickHash(v: unknown): string {
  return JSON.stringify(canonicalValue(v));
}

function pickJournalKey(journal: SyncJournal, kind: string, primary: string, fallback?: string): string {
  if (journal.known[`${kind}\0${primary}`]) return primary;
  if (fallback && journal.known[`${kind}\0${fallback}`]) return fallback;
  return primary;
}

const normalizeSections = normalizeProfileSections;

async function wireToProfileSettings(handle: string, token: string, w: Partial<ProfileSettingsWire>, fallback?: string[]): Promise<ProfileSettingsData> {
  const av = w.avatar ?? null;
  const bn = w.banner ?? null;
  const [avatar_url, banner_url] = await Promise.all([
    server.profileImageUrl(handle, av, token), server.profileImageUrl(handle, bn, token),
  ]);
  return {
    display_name: w.display_name,
    setup_done: w.setup_done,
    public: Boolean(w.public),
    show_recent: w.show_recent ?? true,
    show_top: Boolean(w.show_top),
    show_now: Boolean(w.show_now),
    show_artists: Boolean(w.show_artists),
    taste_match: w.taste_match,
    follow_requests: Boolean(w.follow_requests),
    blocked: w.blocked ?? [],
    playlists: w.playlists ?? [],
    sections: normalizeSections(w.sections?.length ? w.sections : fallback),
    avatar: av,
    banner: bn,
    avatar_url, banner_url,
    supporter_tier: w.supporter_tier ?? null,
    links: w.links ?? [],
    color: w.color ?? null,
  };
}

export interface WebAccountHost {
  getConfig: () => Config;
  setConfig: (c: Config) => void;
  getLibrary: () => Library;
  editLibrary: (edit: (lib: Library) => boolean | Library) => Promise<void>;
  getLyricsOffsets: () => Record<string, number>;
  setLyricsOffsets: (o: Record<string, number>) => void;
  /** Taste Profile (synced with the account while the server Taste Engine is on). */
  getTaste?: () => LocalTasteStore;
  setTaste?: (t: LocalTasteStore) => void;
  stats: WebStats;
  emit: <K extends keyof BackendEvents>(ev: K, p: BackendEvents[K]) => void;
  toast: (key: string, kind?: "ok" | "info", vars?: Record<string, string | number>) => void;
  onSessionChange?: () => void;
  onDiscordTokenChanged?: () => void;
  onBeforeAccountSwitch?: (prevAccountId: string | null) => void;
  onAfterAccountSwitch?: (nextAccountId: string | null, signOut: boolean) => void;
}

/** The same rules as the apps (glyph-core password_problem). The server only
 *  sees a derived key, so it cannot check the length. */
function checkNewPassword(pw: string) {
  if ([...pw].length < 10) throw new Error("password_too_short");
  if (new TextEncoder().encode(pw).length > 256) throw new Error("password_too_long");
}

export class WebAccountManager {
  private session: StoredAccountSession | null;
  private devices: DeviceInfo[] = [];
  /** login_id -> poll_secret of running browser / pairing sign-ins. */
  private pollSecrets = new Map<string, string>();
  /** Space the account uses on the server (null: unknown or no limit there). */
  private storage: { used_bytes: number; limit_bytes: number } | null = null;
  private syncing = false;
  /** Own playlist ids the server may read: shown on the profile, or shared with people. */
  private readable = new Set<string>();
  /** Last answer of `GET /v1/collab`. */
  private collabState: CollabList | null = null;
  private syncError: string | null = null;
  private lastSyncedAt: number | null = null;
  private keysLocked = false;
  private accountsAvailable = true;
  private syncTimer: ReturnType<typeof setTimeout> | null = null;
  private recentTimer: ReturnType<typeof setTimeout> | null = null;
  private syncCooldownUntil = 0;
  private resyncPending = false;
  private webLogins: { domain: string; at: number }[] = [];
  private refreshing: Promise<string | null> | null = null;

  /** Website icons by host (object URLs; null = none). */
  private favicons = new Map<string, string | null>();

  constructor(private host: WebAccountHost) {
    this.session = load<StoredAccountSession>("account") ?? null;
    this.webLogins = load<{ domain: string; at: number }[]>("web_logins") ?? [];
    setOptionalAuth(() => this.optionalToken());
    if (this.session) {
      this.rememberAccountOnDevice(this.session.account.id);
      // Load cached devices and kick off an initial refresh + sync
      this.devices = load<DeviceInfo[]>(`devices.${this.session.account.id}`) ?? [];
      setTimeout(() => {
        void this.refreshAccountAndSync();
      }, 150);
    }
  }

  /** Cached non-expired access token for public/member requests (never blocks on refresh). */
  optionalToken(): string | undefined {
    if (!this.accountsAvailable || !this.session) return undefined;
    if (this.session.expires_at - nowSec() <= 15) return undefined;
    return this.session.access_token;
  }

  setAccountsAvailable(ok: boolean) {
    this.accountsAvailable = ok;
  }

  isSignedIn(): boolean {
    return this.session !== null;
  }

  uiAccount(): Account | null {
    if (!this.session) return null;
    return {
      handle: this.session.account.handle,
      syncing: this.syncing,
    };
  }

  /** Refreshes the access token once (deduped) or clears a revoked session cleanly. */
  private async refreshSessionToken(failedAccessToken?: string): Promise<string | null> {
    // Another browser tab may already have refreshed the session in storage.
    const fromStorage = load<StoredAccountSession>("account");
    if (
      fromStorage &&
      this.session &&
      fromStorage.device_id === this.session.device_id &&
      fromStorage.access_token !== failedAccessToken &&
      fromStorage.expires_at - nowSec() > 60
    ) {
      this.session = fromStorage;
      return fromStorage.access_token;
    }
    if (this.refreshing) {
      const pending = await this.refreshing;
      if (pending && pending !== failedAccessToken) return pending;
      if (this.session && this.session.access_token !== failedAccessToken && this.session.expires_at - nowSec() > 60) {
        return this.session.access_token;
      }
      if (!this.session) return null;
    }
    const job = (async () => {
      const s = this.session;
      if (!s) return null;
      if (failedAccessToken && s.access_token !== failedAccessToken && s.expires_at - nowSec() > 60) {
        return s.access_token;
      }
      const attempt = async (refreshToken: string) => {
        const next = await server.tokenRefresh(refreshToken);
        this.saveSession(next);
        return next.access_token;
      };
      try {
        return await attempt(s.refresh_token);
      } catch (e) {
        if (this.isUnauthorized(e)) {
          const latest = load<StoredAccountSession>("account");
          if (latest && latest.device_id === s.device_id && latest.refresh_token !== s.refresh_token) {
            this.session = latest;
            if (latest.access_token !== failedAccessToken && latest.expires_at - nowSec() > 60) {
              return latest.access_token;
            }
            try {
              return await attempt(latest.refresh_token);
            } catch (e2) {
              if (!this.isUnauthorized(e2)) throw e2;
            }
          }
          await this.clearSessionAndRestoreGuest();
          return null;
        }
        throw e;
      } finally {
        this.refreshing = null;
      }
    })();
    this.refreshing = job;
    return job;
  }

  /** Valid access token, refreshing automatically when within 60s of expiry. */
  async validToken(): Promise<string> {
    const s = this.session;
    if (!s) throw new Error("signed_out");
    if (s.expires_at - nowSec() > 60) return s.access_token;
    const next = await this.refreshSessionToken();
    if (!next || !this.session) throw new Error("signed_out");
    return next;
  }

  /** Runs `fn` with a valid access token, refreshing once on 401. */
  withToken<T>(fn: (token: string) => Promise<T>): Promise<T> {
    return this.runAuthed(fn);
  }

  private isUnauthorized(e: unknown): boolean {
    return e instanceof ApiError && e.status === 401 && e.code !== "server_auth_required";
  }

  private async runAuthed<T>(fn: (token: string) => Promise<T>): Promise<T> {
    const token = await this.validToken();
    try {
      return await fn(token);
    } catch (e) {
      if (!this.isUnauthorized(e)) throw e;
      const fresh = await this.refreshSessionToken(token);
      if (!fresh || !this.session) throw new Error("signed_out");
      try {
        return await fn(fresh);
      } catch (e2) {
        if (!this.isUnauthorized(e2)) throw e2;
        const fresh2 = await this.refreshSessionToken(fresh);
        if (!fresh2 || !this.session) throw new Error("signed_out");
        return await fn(fresh2);
      }
    }
  }

  private saveSession(ws: AccountSession) {
    this.session = {
      access_token: ws.access_token,
      refresh_token: ws.refresh_token,
      expires_at: nowSec() + (ws.access_expires_in_s || 3600),
      device_id: ws.device_id,
      account: {
        id: ws.account.id,
        handle: ws.account.handle,
        device_limit: ws.account.device_limit ?? 3,
        created_at: ws.account.created_at,
        has_password: Boolean(ws.account.has_password),
      },
    };
    save("account", this.session);
  }

  private getKeyStore(accountId: string): { store: KeyStore; dk: DeviceKey; dataKey: DataKey | null } {
    let store = load<KeyStore>(`keys.${accountId}`);
    let dk = store?.device_key ? DeviceKey.fromB64(store.device_key) : null;
    if (!dk) {
      dk = DeviceKey.generate();
      store = { ...store, device_key: dk.toB64() };
      save(`keys.${accountId}`, store);
    }
    const dataKey = store?.data_key ? DataKey.fromB64(store.data_key) : null;
    return { store: store!, dk, dataKey };
  }

  private saveDataKey(accountId: string, k: DataKey, pwKey?: Uint8Array) {
    const { store } = this.getKeyStore(accountId);
    store.data_key = k.toB64();
    if (pwKey) store.pw_key = b64url(pwKey);
    save(`keys.${accountId}`, store);
    this.keysLocked = false;
  }

  private getJournal(accountId: string): SyncJournal {
    return (
      load<SyncJournal>(`sync.${accountId}`) ?? {
        rev: 0,
        known: {},
        blind: {},
        keyring: {},
      }
    );
  }

  private saveJournal(accountId: string, j: SyncJournal) {
    save(`sync.${accountId}`, j);
  }

  // ---- Guest library backup & switch ----

  private stashGuestBeforeSignIn(lib: Library) {
    const stats = this.host.stats.ownMonths();
    if (lib.liked.length || lib.playlists.length || lib.folders?.length || lib.saved_albums.length || lib.followed.length || Object.keys(stats).length) {
      save("guest_backup", { library: lib, stats });
    }
  }

  private guestBackup() {
    return load<GuestSnapshot>("guest_backup") ?? loadBig<GuestSnapshot>("guest_backup");
  }

  private async clearSessionAndRestoreGuest(accountDeleted = false) {
    const backup = await this.guestBackup();
    await this.host.editLibrary((lib) => this.restoreGuest(lib, accountDeleted, backup));
    if (backup) remove("guest_backup");
    this.host.emit("account", null);
    this.host.emit("account_reset", { signed_in: false });
    this.host.onSessionChange?.();
  }

  private restoreGuest(lib: Library, accountDeleted: boolean, backup: GuestSnapshot | null): Library {
    const prevId = this.session?.account.id ?? null;
    if (!accountDeleted) {
      this.host.onBeforeAccountSwitch?.(prevId);
    }
    if (prevId && !accountDeleted) {
      save(`account_lib.${prevId}`, lib);
    }
    this.session = null;
    this.devices = [];
    this.syncing = false;
    this.syncError = null;
    this.keysLocked = false;
    remove("account");
    this.host.onAfterAccountSwitch?.(null, true);
    return backup?.library ?? emptyLibrary();
  }

  private hasOtherAccountOnDevice(accountId: string): boolean {
    const seen = load<string[]>("seen_accounts") ?? [];
    return seen.some((id) => id !== accountId);
  }

  private rememberAccountOnDevice(accountId: string) {
    const seen = load<string[]>("seen_accounts") ?? [];
    if (!seen.includes(accountId)) {
      save("seen_accounts", [...seen, accountId]);
    }
  }

  private async mergeGuestBackup() {
    const owner = this.myUserId();
    const backup = await this.guestBackup();
    if (!backup || !owner || this.myUserId() !== owner) return;
    await this.host.editLibrary((lib) => {
      const haveLiked = new Set(lib.liked.map(trackKey));
      for (const t of backup.library.liked) {
        if (!haveLiked.has(trackKey(t))) lib.liked.push(t);
      }
      const havePl = new Set(lib.playlists.map((p) => p.id));
      for (const p of backup.library.playlists) {
        if (!havePl.has(p.id)) lib.playlists.push({ ...p, local_only: false });
      }
      for (const folder of backup.library.folders ?? []) {
        if (!lib.folders?.some((f) => f.id === folder.id)) (lib.folders ??= []).push(folder);
      }
      for (const al of backup.library.saved_albums) {
        if (!lib.saved_albums.some((x) => sameList(x, al))) lib.saved_albums.push(al);
      }
      for (const f of backup.library.followed) {
        if (!lib.followed.some((x) => norm(x) === norm(f))) lib.followed.push(f);
      }
      return true;
    });
    remove("guest_backup");
    if (backup.stats && Object.keys(backup.stats).length > 0) {
      this.host.stats.mergeGuestMonths(backup.stats);
    }
    await this.syncNow();
  }

  private async finishSignIn(ws: AccountSession, password?: string) {
    const prevId = this.session?.account.id;
    const isNewSignIn = prevId !== ws.account.id;
    const autoMerge = !this.hasOtherAccountOnDevice(ws.account.id);
    this.rememberAccountOnDevice(ws.account.id);
    if (isNewSignIn) {
      const key = `account_lib.${ws.account.id}`;
      const cached = load<Library>(key) ?? await loadBig<Library>(key);
      await this.host.editLibrary((lib) => {
        this.host.onBeforeAccountSwitch?.(prevId ?? null);
        if (!prevId) this.stashGuestBeforeSignIn(lib);
        else save(`account_lib.${prevId}`, lib);
        this.saveSession(ws);
        this.host.onAfterAccountSwitch?.(ws.account.id, false);
        return cached ?? emptyLibrary();
      });
    } else {
      this.saveSession(ws);
    }
    this.host.emit("account", this.uiAccount());
    this.host.emit("account_reset", { signed_in: true });
    if (password) {
      try {
        const pwKey = await derivePasswordKey(password, ws.account.id);
        const { store } = this.getKeyStore(ws.account.id);
        store.pw_key = b64url(pwKey);
        save(`keys.${ws.account.id}`, store);
      } catch { /* non-fatal */ }
    }
    this.host.onSessionChange?.();
    await this.refreshAccountAndSync();
    if (isNewSignIn && this.myUserId() === ws.account.id) {
      if (autoMerge) {
        await this.mergeGuestBackup();
      } else if (await this.guestBackup()) {
        this.host.emit("account_merge", { needed: true });
      }
    }
  }

  async refreshAccountAndSync() {
    if (!this.session) return;
    try {
      const acc = await this.runAuthed((t) => server.accountGet(t)).catch((e) => {
        if (String((e as Error)?.message ?? e) === "signed_out") throw e;
        return null;
      });
      if (!this.session || (acc && this.session.account.id !== acc.id)) return;
      if (acc) {
        this.session.account = {
          id: acc.id,
          handle: acc.handle,
          device_limit: acc.device_limit ?? this.session.account.device_limit,
          created_at: acc.created_at,
          has_password: Boolean(acc.has_password),
        };
        save("account", this.session);
      }
      const devs = await this.runAuthed((t) => server.devicesList(t)).catch(() => null);
      if (devs && this.session) {
        this.devices = devs.devices;
        this.session.account.device_limit = devs.limit || this.session.account.device_limit;
        save(`devices.${this.session.account.id}`, this.devices);
      }
      this.storage = await this.runAuthed((t) => server.accountStorage(t)).catch(() => null);
      if (this.session) await this.syncNow();
    } catch { /* offline or signed out cleanly */ }
  }

  // ---- E2E Keyring Resolution & Sync ----

  private async resolveDataKey(accountId: string, deviceId: string, hasPassword: boolean, keyring: Record<string, any>): Promise<DataKey | null> {
    const { store, dk, dataKey: existing } = this.getKeyStore(accountId);
    const main = keyring.main;

    if (existing) {
      if (!main || !main.kid || (await existing.kid()) === main.kid) {
        this.keysLocked = false;
        return existing;
      }
    }

    // 1. Check `env:<deviceId>` sealed to our device's X25519 key
    const envVal = keyring[`env:${deviceId}`];
    if (envVal) {
      const opened = await openFromDevice(deviceId, dk, envVal);
      if (opened && (!main?.kid || (await opened.kid()) === main.kid)) {
        this.saveDataKey(accountId, opened);
        return opened;
      }
    }

    // 2. Check `main.escrow` (passkey-only accounts without password)
    if (main?.escrow && typeof main.escrow === "string") {
      const opened = DataKey.fromB64(main.escrow);
      if (opened && (!main.kid || (await opened.kid()) === main.kid)) {
        this.saveDataKey(accountId, opened);
        return opened;
      }
    }

    // 3. Check `main.pw` with cached `pw_key`
    if (main?.pw && main?.kid && store.pw_key) {
      const pwKeyBytes = DataKey.fromB64(store.pw_key)?.raw;
      if (pwKeyBytes) {
        const opened = await unwrapWithPassword(pwKeyBytes, accountId, main.kid, main.pw);
        if (opened) {
          this.saveDataKey(accountId, opened);
          return opened;
        }
      }
    }

    // 4. Brand-new account with no `main` entry yet: create DataKey
    if (!main) {
      const created = existing ?? DataKey.generate();
      this.saveDataKey(accountId, created);
      return created;
    }

    // Otherwise, the account has an E2E key we need the password (or device approval) to unlock
    if (hasPassword || main.pw) {
      this.keysLocked = true;
    }
    return null;
  }

  private async buildKeyringOutbox(accountId: string, deviceId: string, hasPassword: boolean, k: DataKey, journal: SyncJournal): Promise<SyncItem[]> {
    const { store, dk } = this.getKeyStore(accountId);
    const out: SyncItem[] = [];
    const now = Date.now();
    const kid = await k.kid();

    const pushKeyring = (key: string, val: any) => {
      const prev = journal.keyring[key];
      if (JSON.stringify(prev) === JSON.stringify(val)) return;
      journal.keyring[key] = val;
      const kKey = `${SYNC_KIND.KEYRING}\0${key}`;
      out.push({
        kind: SYNC_KIND.KEYRING,
        key,
        value: val,
        updated_at: now,
        deleted: false,
        rev: journal.known[kKey]?.rev ?? 0,
      });
    };

    // Publish our device public key `dev:<deviceId>`
    const pubB64 = dk.publicB64();
    const mac = await k.deviceMac(deviceId, dk.pub);
    pushKeyring(`dev:${deviceId}`, { v: 1, pk: pubB64, kid, mac });

    // Ensure `main` exists
    const main = journal.keyring.main;
    if (!main || main.kid !== kid) {
      if (hasPassword && store.pw_key) {
        const pwKeyBytes = DataKey.fromB64(store.pw_key)?.raw;
        if (pwKeyBytes) {
          const pwBox = await wrapWithPassword(pwKeyBytes, accountId, k);
          pushKeyring("main", { v: 1, kid, pw: pwBox });
        }
      } else if (!hasPassword) {
        pushKeyring("main", { v: 1, kid, escrow: k.toB64() });
      }
    }

    // Seal DataKey to any other device that published `dev:<otherId>` without a current `env:<otherId>`
    for (const [kName, devVal] of Object.entries(journal.keyring)) {
      if (!kName.startsWith("dev:")) continue;
      const otherId = kName.slice(4);
      if (!otherId || typeof devVal?.pk !== "string") continue;
      const existingEnv = journal.keyring[`env:${otherId}`];
      if (existingEnv && existingEnv.kid === kid) continue;
      const sealedEnv = await sealToDevice(otherId, devVal.pk, k, deviceId);
      if (sealedEnv) pushKeyring(`env:${otherId}`, sealedEnv);
    }

    return out;
  }

  private async withSyncRetry<T>(fn: () => Promise<T>): Promise<T> {
    for (let attempt = 0; ; attempt++) {
      try {
        return await fn();
      } catch (e) {
        if (!this.session) throw new Error("signed_out");
        if (e instanceof ApiError && e.status === 429) {
          if (e.code === "temporarily_blocked") {
            const waitMs = Math.min(900_000, Math.max(5_000, (e.retryAfter ?? 60) * 1000));
            this.syncCooldownUntil = Math.max(this.syncCooldownUntil, Date.now() + waitMs);
            throw e;
          }
          if (attempt < 4) {
            const waitMs = Math.min(65_000, Math.max(1_000, (e.retryAfter ?? 5) * 1000));
            await new Promise((r) => setTimeout(r, waitMs));
            if (!this.session) throw new Error("signed_out");
            continue;
          }
          this.syncCooldownUntil = Math.max(
            this.syncCooldownUntil,
            Date.now() + Math.min(65_000, Math.max(2_000, (e.retryAfter ?? 10) * 1000)),
          );
          throw e;
        }
        if (e instanceof ApiError && (e.status === 502 || e.status === 503 || e.status === 504) && attempt < 3) {
          await new Promise((r) => setTimeout(r, (1 << attempt) * 1500));
          if (!this.session) throw new Error("signed_out");
          continue;
        }
        throw e;
      }
    }
  }

  scheduleSync(delayMs = 1500) {
    if (!this.session) return;
    if (this.syncing) {
      this.resyncPending = true;
      return;
    }
    if (this.syncTimer) clearTimeout(this.syncTimer);
    const wait = Math.max(delayMs, this.syncCooldownUntil - Date.now());
    this.syncTimer = setTimeout(() => {
      this.syncTimer = null;
      void this.syncNow();
    }, wait);
  }

  scheduleRecentUpdate() {
    if (!this.session) return;
    if (this.recentTimer) clearTimeout(this.recentTimer);
    this.recentTimer = setTimeout(async () => {
      this.recentTimer = null;
      if (!this.session) return;
      try {
        const songs = this.host
          .getLibrary()
          .recent.flatMap((r) => (r.kind === "song" ? [r.track] : []))
          .slice(0, 12);
        await this.runAuthed((token) => server.profilePutRecent(token, songs));
      } catch { /* ignore */ }
    }, 2500);
  }

  async syncNow(): Promise<void> {
    if (!this.session) return;
    if (this.syncing) {
      this.resyncPending = true;
      return;
    }
    this.syncing = true;
    this.syncError = null;
    const s = this.session;
    const accountId = s.account.id;
    try {
      const journal = this.getJournal(accountId);

      // 1. Pull remote changes since journal.rev
      let pull = await this.runAuthed((t) => this.withSyncRetry(() => server.syncPull(t, journal.rev, 1000)));
      if (pull.reset) {
        journal.rev = 0;
        journal.known = {};
        pull = await this.runAuthed((t) => this.withSyncRetry(() => server.syncPull(t, 0, 1000)));
      }
      const allPulled: SyncItem[] = [...pull.items];
      let latestRev = pull.rev;
      let guard = 0;
      while (pull.more && guard++ < 200) {
        pull = await this.runAuthed((t) => this.withSyncRetry(() => server.syncPull(t, latestRev, 1000)));
        allPulled.push(...pull.items);
        latestRev = pull.rev;
      }

      // First collect keyring updates
      for (const it of allPulled) {
        if (it.kind === SYNC_KIND.KEYRING) {
          if (it.deleted || it.value == null) delete journal.keyring[it.key];
          else journal.keyring[it.key] = it.value;
          journal.known[`${it.kind}\0${it.key}`] = {
            hash: quickHash(it.value),
            rev: it.rev ?? latestRev,
            updated_at: it.updated_at,
          };
        }
      }

      const dataKey = await this.resolveDataKey(accountId, s.device_id, s.account.has_password, journal.keyring);

      // Decrypt and apply remote non-keyring items
      const plainRemote: SyncItem[] = [];
      for (const it of allPulled) {
        if (it.kind === SYNC_KIND.KEYRING) continue;
        if (it.kind === SYNC_KIND.E2E || it.kind === SYNC_KIND.E2E_PLAYLIST) {
          if (!dataKey) continue;
          const opened = await dataKey.openItem(it, (b) => journal.blind[b] ?? null);
          if (opened.ok && opened.item) {
            journal.blind[it.key] = [opened.item.kind, opened.item.key];
            plainRemote.push({ ...opened.item, rev: it.rev });
          }
        } else {
          if (it.kind === SYNC_KIND.PLAYLIST) {
            const pr = (journal.plainRevs ??= {});
            if (it.deleted || it.value == null) delete pr[it.key];
            else pr[it.key] = it.rev ?? latestRev;
          }
          plainRemote.push(it);
        }
      }

      if (plainRemote.length > 0) {
        if (this.myUserId() !== accountId) return;
        await this.host.editLibrary(() => this.applyRemoteItems(plainRemote, journal, latestRev));
        // Handle E2E-encrypted Discord token (`secret/discord_token`) if present.
        if (dataKey) {
          let discordChanged = false;
          for (const it of plainRemote) {
            if (it.kind !== SYNC_KIND.SECRET || it.key !== "discord_token") continue;
            const kKey = `${SYNC_KIND.SECRET}\0discord_token`;
            if (it.deleted || it.value == null) {
              delete journal.known[kKey];
              if (this.host.getConfig().integrations.discord_sync_token && loadWebDiscordToken()) {
                clearWebDiscordToken();
                discordChanged = true;
              }
            } else {
              const plain = await dataKey.vaultOpen(it.value);
              if (plain) {
                try {
                  const tok = JSON.parse(new TextDecoder().decode(plain));
                  if (typeof tok === "string" && tok.trim() && loadWebDiscordToken() !== tok.trim()) {
                    saveWebDiscordToken(tok);
                    discordChanged = true;
                  }
                } catch {
                  // ignore malformed payload
                }
                journal.known[kKey] = { hash: quickHash(it.value), rev: it.rev ?? latestRev, updated_at: it.updated_at };
              }
            }
          }
          if (discordChanged) this.host.onDiscordTokenChanged?.();
        }
      }
      journal.rev = latestRev;

      // Joined playlists, and which of mine have people in them (the server reads those).
      await this.refreshCollab().catch(() => null);
      await this.refreshReadable().catch(() => null);

      // 2. Build local outbox (only if we have DataKey)
      if (dataKey) {
        const keyringOut = await this.buildKeyringOutbox(accountId, s.device_id, s.account.has_password, dataKey, journal);
        if (this.myUserId() !== accountId) return;
        const plainDiff = this.collectLocalDiff(journal);
        // Optional E2E-encrypted Discord token sync (`secret/discord_token`).
        const cfgNow = this.host.getConfig();
        const dKey = `${SYNC_KIND.SECRET}\0discord_token`;
        const prevDiscord = journal.known[dKey];
        const localDiscordTok = cfgNow.integrations.discord_sync_token ? loadWebDiscordToken() : null;
        if (localDiscordTok) {
          const sealedTok = await dataKey.vaultSeal(new TextEncoder().encode(JSON.stringify(localDiscordTok)));
          const h = quickHash(sealedTok);
          if (!prevDiscord || prevDiscord.hash !== h) {
            plainDiff.push({
              kind: SYNC_KIND.SECRET,
              key: "discord_token",
              value: sealedTok,
              updated_at: Date.now(),
              deleted: false,
              rev: prevDiscord?.rev ?? 0,
            });
          }
        } else if (prevDiscord) {
          plainDiff.push({
            kind: SYNC_KIND.SECRET,
            key: "discord_token",
            deleted: true,
            updated_at: Date.now(),
            rev: prevDiscord.rev,
          });
        }
        this.addReadableForced(plainDiff, journal);
        const pushEntries: PushEntry[] = keyringOut.map((sealed) => ({ sealed }));
        const plainRevs = (journal.plainRevs ??= {});

        for (const pItem of plainDiff) {
          if (pItem.kind === SYNC_KIND.PLAYLIST) {
            const hasPlain = plainRevs[pItem.key] !== undefined;
            if (!pItem.deleted && this.readable.has(pItem.key)) {
              // The server reads this playlist (shared with people or shown on the profile).
              const value = { ...(pItem.value as Record<string, unknown>), public: true };
              pushEntries.push({
                sealed: { ...pItem, value, rev: plainRevs[pItem.key] ?? 0 },
                plain: pItem,
                mode: "readable",
              });
              const blind = await dataKey.blind(pItem.kind, pItem.key);
              const sealedKnown = journal.known[`${SYNC_KIND.E2E_PLAYLIST}\0${blind}`];
              if (sealedKnown) {
                const gone = await dataKey.sealItem({ ...pItem, deleted: true, value: undefined });
                gone.rev = sealedKnown.rev;
                pushEntries.push({ sealed: gone });
              }
              continue;
            }
            if (hasPlain) {
              // No longer readable (or deleted): retire the readable copy.
              pushEntries.push({
                sealed: { kind: SYNC_KIND.PLAYLIST, key: pItem.key, value: undefined, updated_at: pItem.updated_at, deleted: true, rev: plainRevs[pItem.key] },
                mode: "plain_gone",
              });
            }
          }
          const sealed = await dataKey.sealItem(pItem);
          journal.blind[sealed.key] = [pItem.kind, pItem.key];
          const blindKnown = journal.known[`${sealed.kind}\0${sealed.key}`];
          sealed.rev = blindKnown?.rev ?? pItem.rev ?? 0;
          pushEntries.push({ sealed, plain: pItem });
        }

        for (const chunk of chunkPushEntries(pushEntries)) {
          const pushed = await this.runAuthed((t) => this.withSyncRetry(() => server.syncPush(t, chunk.map((e) => e.sealed))));
          journal.rev = pushed.rev;
          for (const entry of chunk) {
            if (entry.mode === "plain_gone") {
              delete (journal.plainRevs ??= {})[entry.sealed.key];
              continue;
            }
            if (entry.mode === "readable" && entry.plain) {
              (journal.plainRevs ??= {})[entry.plain.key] = pushed.rev;
              journal.known[`${entry.plain.kind}\0${entry.plain.key}`] = {
                hash: quickHash(entry.plain.value), rev: pushed.rev, updated_at: entry.plain.updated_at,
              };
              continue;
            }
            if (entry.plain) {
              const pItem = entry.plain;
              if (pItem.kind === SYNC_KIND.LIKED_CLEAR && !pItem.deleted) {
                const likedPrefix = `${SYNC_KIND.LIKED}\0`;
                for (const k of Object.keys(journal.known)) {
                  if (k.startsWith(likedPrefix)) delete journal.known[k];
                }
              }
              const kKey = `${pItem.kind}\0${pItem.key}`;
              if (pItem.deleted) delete journal.known[kKey];
              else journal.known[kKey] = { hash: quickHash(pItem.value), rev: pushed.rev, updated_at: pItem.updated_at };
            }
            const sItem = entry.sealed;
            const kKey = `${sItem.kind}\0${sItem.key}`;
            if (sItem.deleted) delete journal.known[kKey];
            else journal.known[kKey] = { hash: quickHash(sItem.value), rev: pushed.rev, updated_at: sItem.updated_at };
          }
          this.saveJournal(accountId, journal);
        }
      }

      if (this.myUserId() !== accountId) return;
      this.saveJournal(accountId, journal);
      save(`account_lib.${accountId}`, this.host.getLibrary());
      this.lastSyncedAt = nowSec();
      this.storage = await this.runAuthed((t) => server.accountStorage(t)).catch(() => this.storage);
    } catch (e) {
      this.syncError = String((e as Error)?.message ?? e);
    } finally {
      this.syncing = false;
      if (this.resyncPending && this.session) {
        this.resyncPending = false;
        this.scheduleSync(1500);
      }
    }
  }

  private applyRemoteItems(items: SyncItem[], journal: SyncJournal, pullRev: number) {
    const lib = this.host.getLibrary();
    const offsets = this.host.getLyricsOffsets();
    const devId = installId();
    let libChanged = false;
    let offsetsChanged = false;
    const taste = this.host.getTaste?.();
    let tasteChanged = false;
    const addedLikedKeys = new Set<string>();
    let cfg: Config | null = null;
    let cfgChanged = false;

    const recordKnown = (it: SyncItem, hashSource: unknown) => {
      const kKey = `${it.kind}\0${it.key}`;
      if (it.deleted || it.value == null) {
        delete journal.known[kKey];
      } else {
        journal.known[kKey] = {
          hash: quickHash(hashSource),
          rev: it.rev ?? pullRev,
          updated_at: it.updated_at,
        };
      }
    };

    for (const it of items) {
      let hashSource: unknown = it.value;

      switch (it.kind) {
        case SYNC_KIND.LIKED_CLEAR: {
          if (it.deleted) continue;
          const at = Number(it.value?.at) || it.updated_at || 0;
          const curCleared = lib.liked_cleared_at ?? 0;
          if (at > curCleared) {
            lib.liked_cleared_at = at;
            lib.liked = [];
            lib.liked_at = {};
            const likedPrefix = `${SYNC_KIND.LIKED}\0`;
            for (const k of Object.keys(journal.known)) {
              if (k.startsWith(likedPrefix)) delete journal.known[k];
            }
            addedLikedKeys.clear();
            hashSource = { at };
            libChanged = true;
          } else if (at === curCleared) {
            if (addedLikedKeys.size > 0) {
              lib.liked = lib.liked.filter((t) => !addedLikedKeys.has(trackSyncId(t)) && !addedLikedKeys.has(trackKey(t)));
              for (const k of addedLikedKeys) {
                delete journal.known[`${SYNC_KIND.LIKED}\0${k}`];
                if (lib.liked_at) delete lib.liked_at[k];
              }
              addedLikedKeys.clear();
              libChanged = true;
            }
            hashSource = { at };
          } else {
            continue;
          }
          break;
        }
        case SYNC_KIND.LIKED: {
          const clearedAt = lib.liked_cleared_at ?? 0;
          if (!it.deleted && clearedAt > 0 && it.updated_at <= clearedAt) {
            delete journal.known[`${SYNC_KIND.LIKED}\0${it.key}`];
            continue;
          }
          const remoteLikedAt = typeof it.value?.liked_at === "number" && it.value.liked_at > 0 ? it.value.liked_at : 0;
          const pos = lib.liked.findIndex((t) => trackSyncId(t) === it.key || trackKey(t) === it.key);
          lib.liked = lib.liked.filter((t) => trackSyncId(t) !== it.key && trackKey(t) !== it.key);
          if (!it.deleted && it.value?.id && it.value?.title) {
            const tr = canonicalTrack(it.value as Track);
            const tid = trackSyncId(tr);
            if (remoteLikedAt > 0) {
              lib.liked_at = lib.liked_at ?? {};
              lib.liked_at[tid] = remoteLikedAt;
              lib.liked.splice(likedInsertPos(lib, tid, remoteLikedAt), 0, tr);
              hashSource = { ...tr, liked_at: remoteLikedAt };
            } else {
              if (pos >= 0) lib.liked.splice(pos, 0, tr);
              else lib.liked.unshift(tr);
              hashSource = tr;
            }
            addedLikedKeys.add(it.key);
          } else {
            if (lib.liked_at) delete lib.liked_at[it.key];
            addedLikedKeys.delete(it.key);
          }
          libChanged = true;
          break;
        }
        case SYNC_KIND.PLAYLIST: {
          // Update in place so a changed playlist keeps its spot in the library.
          const at = lib.playlists.findIndex((p) => p.id === it.key);
          const prevAddedAt = at >= 0 ? lib.playlists[at].track_added_at : undefined;
          const prevAddedBy = at >= 0 ? lib.playlists[at].track_added_by : undefined;
          const prevCollab = at >= 0 ? lib.playlists[at].collab : undefined;
          lib.playlists = lib.playlists.filter((p) => p.id !== it.key);
          if (!it.deleted && it.value?.name) {
            const tracks = Array.isArray(it.value.tracks) ? it.value.tracks.map(canonicalTrack) : [];
            const present = new Set(tracks.map(trackSyncId));
            const mergedAdded: Record<string, number> = { ...(prevAddedAt ?? {}) };
            if (it.value.track_added_at && typeof it.value.track_added_at === "object") {
              for (const [k, v] of Object.entries(it.value.track_added_at as Record<string, unknown>)) {
                if (typeof v === "number" && v > 0) mergedAdded[k] = v;
              }
            }
            for (const k of Object.keys(mergedAdded)) {
              if (!present.has(k)) delete mergedAdded[k];
            }
            const mergedBy: Record<string, string> = { ...(prevAddedBy ?? {}) };
            if (it.value.track_added_by && typeof it.value.track_added_by === "object") {
              for (const [k, v] of Object.entries(it.value.track_added_by as Record<string, unknown>)) {
                if (typeof v === "string" && v) mergedBy[k] = v;
              }
            }
            for (const k of Object.keys(mergedBy)) {
              if (!present.has(k)) delete mergedBy[k];
            }
            const pl: Playlist = {
              id: it.key,
              name: String(it.value.name),
              origin: it.value.origin ?? null,
              shared_by: it.value.shared_by ?? null,
              description: it.value.description ?? "",
              tracks,
              created_at: Number(it.value.created_at) || (at >= 0 ? lib.playlists[at].created_at : undefined),
              local_only: false,
              ...(Object.keys(mergedAdded).length > 0 ? { track_added_at: mergedAdded } : {}),
              ...(Object.keys(mergedBy).length > 0 ? { track_added_by: mergedBy } : {}),
              ...(prevCollab ? { collab: prevCollab } : {}),
            };
            if (at >= 0) lib.playlists.splice(at, 0, pl);
            else lib.playlists.push(pl);
            hashSource = playlistSyncValue(pl);
          }
          libChanged = true;
          break;
        }
        case SYNC_KIND.ALBUM: {
          lib.saved_albums = lib.saved_albums.filter(
            (a) => !(a.kind === "album" && (a.playlistSource ? a.playlistSource === it.key : `${norm(a.title)}|${norm(a.artist)}` === it.key || `${norm(a.artist)}|${norm(a.title)}` === it.key)),
          );
          if (!it.deleted && it.value?.title && it.value?.artist) {
            const title = String(it.value.title);
            const artist = String(it.value.artist);
            const source = it.value.playlistSource === it.key ? { playlistSource: it.key } : {};
            lib.saved_albums.push({ kind: "album", title, artist, ...source, tracks: [] });
            hashSource = { title, artist, ...source };
          }
          libChanged = true;
          break;
        }
        case SYNC_KIND.FOLLOWED: {
          const name = typeof it.value === "string" ? it.value : it.value?.name;
          lib.followed = lib.followed.filter((a) => norm(a) !== it.key);
          if (!it.deleted && typeof name === "string" && name.trim()) {
            const clean = name.trim();
            lib.followed.push(clean);
            hashSource = { name: clean };
          }
          libChanged = true;
          break;
        }
        case SYNC_KIND.RECENT: {
          const trRaw: Track | null = it.value?.track ?? (it.value?.id ? it.value : null);
          lib.recent = lib.recent.filter(
            (r) => !(r.kind === "song" && (`song:${trackSyncId(r.track)}` === it.key || trackSyncId(r.track) === it.key || trackKey(r.track) === it.key)),
          );
          if (!it.deleted && trRaw?.id && trRaw?.title) {
            const tr = canonicalTrack(trRaw);
            const playedAt = Number(it.value?.played_at) || 0;
            lib.recent.unshift({ kind: "song", track: tr, at: playedAt || it.updated_at * 1000 });
            lib.recent = lib.recent.slice(0, 1000);
            hashSource = { track: tr, played_at: playedAt || it.updated_at * 1000 };
          }
          libChanged = true;
          break;
        }
        case SYNC_KIND.PINNED: {
          lib.pinned = lib.pinned.filter((l) => listSyncKey(l) !== it.key);
          if (!it.deleted && it.value?.kind) {
            lib.pinned.push(it.value as ListKey);
          }
          libChanged = true;
          break;
        }
        case SYNC_KIND.RECENT_LIST: {
          lib.recent_lists = lib.recent_lists.filter((l) => listSyncKey(l) !== it.key);
          if (!it.deleted && it.value?.kind) {
            lib.recent_lists.unshift(it.value as ListKey);
            lib.recent_lists = lib.recent_lists.slice(0, 20);
          }
          libChanged = true;
          break;
        }
        case SYNC_KIND.SEARCH: {
          lib.search_history = lib.search_history.filter((s) => searchSyncKey(s) !== it.key && legacySearchSyncKey(s) !== it.key);
          if (!it.deleted && it.value?.kind) {
            lib.search_history.unshift(it.value as SearchItem);
            lib.search_history = lib.search_history.slice(0, 20);
          }
          libChanged = true;
          break;
        }
        case SYNC_KIND.HIDDEN_SIDEBAR: {
          lib.hidden_sidebar = lib.hidden_sidebar.filter((id) => id !== it.key);
          if (!it.deleted) lib.hidden_sidebar.push(it.key);
          libChanged = true;
          break;
        }
        case SYNC_KIND.HIDDEN_ARTIST: {
          const ha = typeof it.value === "string" ? it.value : it.value?.name;
          lib.hidden_artists = (lib.hidden_artists ?? []).filter((a) => norm(a) !== it.key);
          if (!it.deleted && typeof ha === "string" && ha.trim()) {
            const clean = ha.trim();
            lib.hidden_artists.push(clean);
            hashSource = clean;
          }
          libChanged = true;
          break;
        }
        case SYNC_KIND.LYRICS_OFFSET: {
          if (it.deleted || typeof it.value !== "number") delete offsets[it.key];
          else offsets[it.key] = it.value;
          offsetsChanged = true;
          break;
        }
        case SYNC_KIND.STATS: {
          this.host.stats.applyRemote(devId, it.key, it.deleted ? null : it.value);
          break;
        }
        case SYNC_KIND.LIBRARY_PREF: {
          if (it.key === "folders") {
            lib.folders = !it.deleted && Array.isArray(it.value) ? (it.value as LibraryFolder[]) : [];
            libChanged = true;
          }
          break;
        }
        case SYNC_KIND.TASTE:
        case SYNC_KIND.TASTE_TRACK:
        case SYNC_KIND.TASTE_ARTIST:
        case SYNC_KIND.TASTE_VERSION: {
          if (taste && applyTasteItem(taste, it.kind, it.key, it.deleted ? undefined : it.value)) tasteChanged = true;
          break;
        }
        case SYNC_KIND.SETTING: {
          // Settings are never deleted; a tombstone just ends the agreement.
          if (it.deleted || !isPlainObj(it.value)) {
            if (journal.settings) delete journal.settings[it.key];
            break;
          }
          if (!isSyncedSection(it.key)) break;
          (journal.settings ??= {})[it.key] = it.value;
          cfg ??= structuredClone(this.host.getConfig());
          if (applySyncedSection(cfg, it.key, it.value)) cfgChanged = true;
          break;
        }
      }

      recordKnown(it, hashSource);
    }

    if (offsetsChanged) this.host.setLyricsOffsets(offsets);
    if (taste && tasteChanged) this.host.setTaste?.(taste);
    if (cfg && cfgChanged) this.host.setConfig(cfg);
    return libChanged;
  }

  private collectLocalDiff(journal: SyncJournal): SyncItem[] {
    const lib = this.host.getLibrary();
    const cfg = this.host.getConfig();
    const offsets = this.host.getLyricsOffsets();
    const devId = installId();
    const now = Date.now();
    const current = new Map<string, { kind: string; key: string; value: any }>();

    const put = (kind: string, key: string, value: any) => {
      if (!key) return;
      current.set(`${kind}\0${key}`, { kind, key, value });
    };

    const clearedAt = lib.liked_cleared_at ?? 0;
    const clearKey = `${SYNC_KIND.LIKED_CLEAR}\0all`;
    if (clearedAt > 0) {
      put(SYNC_KIND.LIKED_CLEAR, "all", { at: clearedAt });
    }
    const likedCleared = clearedAt > 0 && (!journal.known[clearKey] || journal.known[clearKey].hash !== quickHash({ at: clearedAt }));

    // Oldest first, like the apps: other devices put each new liked song on
    // top in arrival order, so newest-first would flip the list there.
    for (const t of [...lib.liked].reverse()) {
      const tid = trackSyncId(t);
      const k = pickJournalKey(journal, SYNC_KIND.LIKED, tid, trackKey(t));
      const at = lib.liked_at?.[tid];
      const val = at && at > 0 ? { ...canonicalTrack(t), liked_at: at } : canonicalTrack(t);
      put(SYNC_KIND.LIKED, k, val);
    }
    for (const p of lib.playlists) {
      if (p.local_only || isMemberCollab(p)) continue;
      put(SYNC_KIND.PLAYLIST, p.id, playlistSyncValue(p));
    }
    for (const a of lib.saved_albums) {
      if (a.kind !== "album") continue;
      const k = a.playlistSource ?? pickJournalKey(journal, SYNC_KIND.ALBUM, `${norm(a.title)}|${norm(a.artist)}`, `${norm(a.artist)}|${norm(a.title)}`);
      put(SYNC_KIND.ALBUM, k, {
        ...(a.playlistSource ? { playlistSource: a.playlistSource } : {}),
        title: a.title,
        artist: a.artist,
      });
    }
    for (const f of lib.followed) put(SYNC_KIND.FOLLOWED, norm(f), { name: f });
    for (const r of lib.recent.slice(0, 1000)) {
      if (r.kind === "song") {
        const k = pickJournalKey(journal, SYNC_KIND.RECENT, `song:${trackSyncId(r.track)}`, trackKey(r.track));
        put(SYNC_KIND.RECENT, k, {
          track: canonicalTrack(r.track),
          played_at: r.at ?? 0,
        });
      }
    }
    for (const p of lib.pinned) put(SYNC_KIND.PINNED, listSyncKey(p), p);
    if (lib.folders?.length) put(SYNC_KIND.LIBRARY_PREF, "folders", lib.folders);
    for (const rl of lib.recent_lists) put(SYNC_KIND.RECENT_LIST, listSyncKey(rl), rl);
    for (const s of lib.search_history) {
      const k = pickJournalKey(journal, SYNC_KIND.SEARCH, searchSyncKey(s), legacySearchSyncKey(s));
      put(SYNC_KIND.SEARCH, k, s);
    }
    for (const h of lib.hidden_sidebar) put(SYNC_KIND.HIDDEN_SIDEBAR, h, h);
    for (const ha of lib.hidden_artists ?? []) put(SYNC_KIND.HIDDEN_ARTIST, norm(ha), ha);
    for (const [tk, off] of Object.entries(offsets)) put(SYNC_KIND.LYRICS_OFFSET, tk, off);

    // Taste Profile: only with the server Taste Engine. Local-only Taste
    // keeps it here and pushes what changed once switched back.
    const holdTaste = !isServerTaste(cfg);
    const taste = this.host.getTaste?.();
    if (taste && !holdTaste) {
      for (const [tKey, tValue] of tasteSyncItems(taste)) put(SYNC_KIND.TASTE, tKey, tValue);
    }

    if (cfg.stats.enabled) {
      for (const [sKey, mStats] of this.host.stats.syncItems(devId)) {
        put(SYNC_KIND.STATS, sKey, mStats);
      }
    }

    // Settings, one item per section like the apps: the account's value with
    // this browser's values on top, so app-only fields stay as they are.
    for (const sec of SYNCED_SECTIONS) {
      put(SYNC_KIND.SETTING, sec, { ...(journal.settings?.[sec] ?? {}), ...syncSectionValue(cfg, sec) });
    }

    const diff: SyncItem[] = [];
    for (const [kKey, item] of current.entries()) {
      const h = quickHash(item.value);
      const prev = journal.known[kKey];
      const forceLiked = likedCleared && item.kind === SYNC_KIND.LIKED;
      if (forceLiked || !prev || prev.hash !== h) {
        const updated_at = item.kind === SYNC_KIND.LIKED_CLEAR
          ? clearedAt
          : item.kind === SYNC_KIND.LIKED && clearedAt > 0
            ? Math.max(now, clearedAt + 1)
            : now;
        diff.push({
          kind: item.kind,
          key: item.key,
          value: item.value,
          updated_at,
          deleted: false,
          rev: prev?.rev ?? 0,
        });
      }
    }

    for (const [kKey, prev] of Object.entries(journal.known)) {
      const sep = kKey.indexOf("\0");
      if (sep < 0) continue;
      const kind = kKey.slice(0, sep);
      const key = kKey.slice(sep + 1);
      if (kind === SYNC_KIND.KEYRING || kind === SYNC_KIND.E2E || kind === SYNC_KIND.E2E_PLAYLIST || kind === SYNC_KIND.SETTINGS || kind === SYNC_KIND.SETTING || kind === SYNC_KIND.SECRET || kind === SYNC_KIND.FEED_NEW_SEEN) {
        continue;
      }
      // Taste signals belong to the apps; held or app-only taste values stay.
      if (kind === SYNC_KIND.TASTE_TRACK || kind === SYNC_KIND.TASTE_ARTIST || kind === SYNC_KIND.TASTE_VERSION) continue;
      if (kind === SYNC_KIND.TASTE && (holdTaste || !taste || !TASTE_SYNC_KEYS.includes(key))) continue;
      if (likedCleared && kind === SYNC_KIND.LIKED) continue;
      // App library choices the web does not keep must not be deleted.
      if (kind === SYNC_KIND.LIBRARY_PREF && key !== "folders") continue;
      // For stats, only delete our own device's stats when stats are disabled
      if (kind === SYNC_KIND.STATS && !key.startsWith(`${devId}:`)) continue;
      if (!current.has(kKey)) {
        diff.push({
          kind,
          key,
          value: undefined,
          updated_at: now,
          deleted: true,
          rev: prev.rev,
        });
      }
    }

    return diff;
  }

  // ---- Collaborative playlists ----

  private lastTop = "";

  private async publishTop(w: ProfileSettingsWire, owner: string) {
    if (!w.public || !w.taste_match || this.session?.account.id !== owner) {
      this.lastTop = "";
      return;
    }
    const tracks = w.show_top ? this.host.stats.summary("all").top_tracks.slice(0, 10).map((s) => s.track) : [];
    const cfg = this.host.getConfig();
    const store = this.host.getTaste?.();
    let summary: MatchSummary | undefined;
    if (w.taste_match !== "nobody" && isServerTaste(cfg) && store && cfg.taste) {
      const taste = computeTasteProfile(this.host.getLibrary(), store, cfg.taste, true);
      summary = positiveShares(taste);
    }
    if (!tracks.length && !summary) return;
    const key = JSON.stringify([owner, tracks.map(trackKey), summary]);
    if (this.lastTop === key) return;
    const token = await this.validToken();
    if (this.session?.account.id !== owner) return;
    await server.profilePutTop(token, tracks, summary);
    this.lastTop = key;
  }

  /** The readable set: `profile.playlists` plus `profile.collab`. */
  private async refreshReadable(): Promise<void> {
    if (!this.session) return;
    const owner = this.session.account.id;
    const w = await this.runAuthed((t) => server.profileSettingsGet(t));
    void this.publishTop(w, owner).catch(() => { /* retry on next sync */ });
    this.readable = new Set([...(w.playlists ?? []), ...(w.collab ?? [])]);
  }

  /** Playlists that just became readable (or stopped being) need a push even if unchanged. */
  private addReadableForced(diff: SyncItem[], journal: SyncJournal) {
    const lib = this.host.getLibrary();
    const plainRevs = journal.plainRevs ?? {};
    const have = new Set(diff.filter((d) => d.kind === SYNC_KIND.PLAYLIST).map((d) => d.key));
    const now = Date.now();
    for (const p of lib.playlists) {
      if (p.local_only || isMemberCollab(p) || have.has(p.id)) continue;
      const wantPlain = this.readable.has(p.id);
      const hasPlain = plainRevs[p.id] !== undefined;
      if (wantPlain === hasPlain) continue;
      // Only once the playlist is on the server at all (a changed one is in the diff anyway).
      if (!journal.known[`${SYNC_KIND.PLAYLIST}\0${p.id}`] && !hasPlain) continue;
      diff.push({
        kind: SYNC_KIND.PLAYLIST,
        key: p.id,
        value: playlistSyncValue(p),
        updated_at: now,
        deleted: false,
        rev: journal.known[`${SYNC_KIND.PLAYLIST}\0${p.id}`]?.rev ?? 0,
      });
    }
  }

  /** My user id on the server (null when signed out). */
  myUserId(): string | null {
    return this.session?.account.id ?? null;
  }

  private myRef(p: Playlist): CollabRef | null {
    if (p.collab) return p.collab;
    const acc = this.session?.account;
    if (!acc) return null;
    return { owner: acc.handle, owner_id: acc.id, id: p.id, role: "owner" };
  }

  /** Puts what the server knows about a joined playlist into the library mirror. */
  private async mirrorCollab(cp: CollabPlaylist, ownerId = cp.owner.id) {
    const accountId = this.myUserId();
    const cover = cp.cover ? await server.profileImageUrl(cp.owner.handle, cp.cover, await this.validToken()) : null;
    const id = collabLibId(ownerId, cp.id);
    const pl: Playlist = {
      id,
      name: cp.name,
      description: cp.description ?? "",
      tracks: cp.tracks ?? [],
      cover,
      owner: cp.owner.handle,
      created_at: cp.created_at || undefined,
      track_added_at: cp.added_at ?? {},
      track_added_by: cp.added_by ?? {},
      collab: { owner: cp.owner.handle, owner_id: ownerId, id: cp.id, role: "member" },
    };
    if (!accountId || this.myUserId() !== accountId) return;
    await this.host.editLibrary((lib) => {
      const at = lib.playlists.findIndex((x) => x.id === id);
      if (at >= 0 && quickHash(lib.playlists[at]) === quickHash(pl)) return false;
      if (at >= 0) lib.playlists.splice(at, 1, pl);
      else lib.playlists.push(pl);
      return true;
    });
  }

  /** Mirrors joined playlists and marks my shared ones. Also what `collab_refresh` answers. */
  async refreshCollab(): Promise<CollabList | null> {
    if (!this.session) return null;
    const acc = this.session.account;
    const list = await this.runAuthed((t) => server.collabList(t));
    if (this.myUserId() !== acc.id) return null;
    this.collabState = list;
    const keep = new Set<string>();
    for (const sum of list.playlists ?? []) {
      keep.add(collabLibId(sum.owner.id, sum.id));
      try {
        const cp = await this.runAuthed((t) => server.collabGet(t, sum.owner.handle, sum.id));
        if (this.myUserId() !== acc.id) return null;
        await this.mirrorCollab(cp, sum.owner.id);
      } catch { /* keep the old copy */ }
    }
    if (this.myUserId() !== acc.id) return null;
    await this.host.editLibrary((lib) => {
      let changed = false;
      const owned = new Set(list.owned ?? []);
      for (const p of lib.playlists) {
        if (isMemberCollab(p)) continue;
        if (owned.has(p.id)) {
          if (p.collab?.role !== "owner") {
            p.collab = { owner: acc.handle, owner_id: acc.id, id: p.id, role: "owner" };
            changed = true;
          }
        } else if (p.collab) {
          p.collab = null;
          changed = true;
        }
      }
      const before = lib.playlists.length;
      lib.playlists = lib.playlists.filter((p) => !p.id.startsWith("collab:") || keep.has(p.id));
      if (lib.playlists.length !== before) changed = true;
      return changed;
    });
    return list;
  }

  /** A member added or removed songs: the library changed at once, now tell the server. */
  async collabEdit(libId: string, add: Track[], removeIds: string[], details: { name?: string; order?: string[] } = {}): Promise<void> {
    if (!this.session) return;
    const pl = this.host.getLibrary().playlists.find((p) => p.id === libId);
    const ref = pl?.collab;
    if (!pl || !ref || ref.role !== "member") return;
    try {
      const body: { add?: Track[]; remove?: string[]; name?: string; order?: string[] } = { ...details };
      if (add.length) body.add = add.map(wireTrack);
      if (removeIds.length) body.remove = removeIds;
      const owner = this.myUserId();
      const cp = await this.runAuthed((t) => server.collabEdit(t, ref.owner, ref.id, body));
      if (this.myUserId() === owner) await this.mirrorCollab(cp, ref.owner_id);
    } catch {
      this.host.toast("toast.collab_failed", "info");
      await this.refreshCollab().catch(() => null);
    }
  }

  /** Leaves a joined playlist (what deleting it means). */
  async collabLeave(libId: string): Promise<void> {
    if (!this.session) return;
    const lib = this.host.getLibrary();
    const pl = lib.playlists.find((p) => p.id === libId);
    const ref = pl?.collab;
    if (!pl || !ref || ref.role !== "member") return;
    await this.host.editLibrary((current) => {
      current.playlists = current.playlists.filter((p) => p.id !== libId);
      return true;
    });
    try {
      await this.runAuthed((t) => server.collabRemoveMember(t, ref.owner, ref.id, this.session!.account.handle));
    } catch {
      this.host.toast("toast.collab_failed", "info");
    }
    await this.refreshCollab().catch(() => null);
  }

  private collabTarget(id: string): { handle: string; id: string; pl: Playlist } | null {
    const pl = this.host.getLibrary().playlists.find((p) => p.id === id);
    if (!pl || !this.session) return null;
    const ref = this.myRef(pl);
    return ref ? { handle: ref.owner, id: ref.id, pl } : null;
  }

  // ---- Handlers for WebBackend ----

  handlers(): Record<string, (a: Record<string, any>) => unknown> {
    return {
      account_status: async () => {
        if (!this.session) {
          return {
            signed_in: false,
            available: this.accountsAvailable,
            syncing: false,
          };
        }
        this.storage = await this.runAuthed((t) => server.accountStorage(t)).catch(() => this.storage);
        return {
          signed_in: true,
          available: true,
          handle: this.session.account.handle,
          account_id: this.session.account.id,
          device_id: this.session.device_id,
          device_limit: this.session.account.device_limit,
          created_at: this.session.account.created_at,
          has_password: this.session.account.has_password,
          keys_locked: this.keysLocked,
          syncing: this.syncing,
          last_synced_at: this.lastSyncedAt,
          sync_error: this.syncError,
          devices: this.devices,
          storage: this.storage,
        };
      },

      account_login_start: async () => {
        const res = await server.loginStart(detectDeviceName(), detectPlatform());
        const url = res.url.startsWith("http")
          ? res.url
          : `${serverOrigin()}${res.url.startsWith("/") ? "" : "/"}${res.url}`;
        this.pollSecrets.set(res.login_id, res.poll_secret);
        return {
          login_id: res.login_id,
          user_code: res.user_code,
          url,
          expires_in_s: res.expires_in_s,
        };
      },

      account_login_poll: async (a) => {
        const id = String(a.login_id);
        const secret = this.pollSecrets.get(id);
        if (!secret) return { state: "expired" };
        const res = await server.loginPoll(id, secret);
        if (res.status === "done") {
          this.pollSecrets.delete(id);
          await this.finishSignIn(res.session);
          return { state: "done", handle: res.session.account.handle };
        }
        if (res.status === "expired") this.pollSecrets.delete(id);
        return { state: res.status };
      },

      account_password_submit: async (a) => {
        const handle = String(a.handle ?? "").trim().replace(/^@/, "");
        const password = String(a.password ?? "");
        const create = Boolean(a.register ?? a.create);
        const device_name = detectDeviceName();
        const platform = detectPlatform();

        if (create) {
          checkNewPassword(password);
          const salt = b64url(randomBytes(16));
          const key = await deriveLoginKey(password, salt);
          const reg = await server.passwordRegister({ handle, salt, key, device_name, platform });
          const session = "session" in reg ? reg.session : reg;
          await this.finishSignIn(session, password);
          return { handle: session.account.handle, recovery_code: "recovery_code" in reg ? reg.recovery_code : null };
        }

        const saltRes = await server.passwordSalt(handle);
        const key = await deriveLoginKey(password, saltRes.salt);
        const session = await server.passwordLogin({ handle, key, device_name, platform });
        if (await suspiciousSignInSalt(saltRes.salt, session.account.id)) {
          throw new Error("suspicious_salt");
        }
        await this.finishSignIn(session, password);
        return { handle: session.account.handle, recovery_code: null };
      },

      account_unlock_keys: async (a) => {
        if (!this.session) throw new Error("signed_out");
        const password = String(a.password ?? "");
        const accountId = this.session.account.id;
        const journal = this.getJournal(accountId);
        const main = journal.keyring.main;
        const pwKey = await derivePasswordKey(password, accountId);
        if (main?.pw && main?.kid) {
          const opened = await unwrapWithPassword(pwKey, accountId, main.kid, main.pw);
          if (!opened) throw new Error("invalid_credentials");
          this.saveDataKey(accountId, opened, pwKey);
        } else {
          const { store } = this.getKeyStore(accountId);
          store.pw_key = b64url(pwKey);
          save(`keys.${accountId}`, store);
          this.keysLocked = false;
        }
        await this.syncNow();
      },

      account_change_password: async (a) => {
        if (!this.session) throw new Error("signed_out");
        const token = await this.validToken();
        const currentPassword = String(a.current_password ?? "");
        const newPassword = String(a.password ?? "");
        checkNewPassword(newPassword);
        const handle = this.session.account.handle;
        const accountId = this.session.account.id;

        if (this.session.account.has_password && currentPassword) {
          const saltRes = await server.passwordSalt(handle);
          const currentKey = await deriveLoginKey(currentPassword, saltRes.salt);
          await server.passwordCheck(token, currentKey);
        }

        const newSalt = b64url(randomBytes(16));
        const newLoginKey = await deriveLoginKey(newPassword, newSalt);
        const updated = await server.passwordSet(token, { salt: newSalt, key: newLoginKey });
        this.session.account.has_password = Boolean(updated.has_password ?? true);
        save("account", this.session);

        // Re-wrap E2E DataKey with new password
        const newPwKey = await derivePasswordKey(newPassword, accountId);
        const { dataKey } = this.getKeyStore(accountId);
        const k = dataKey ?? DataKey.generate();
        this.saveDataKey(accountId, k, newPwKey);
        const journal = this.getJournal(accountId);
        const kid = await k.kid();
        const pwBox = await wrapWithPassword(newPwKey, accountId, k);
        const mainVal = { v: 1, kid, pw: pwBox };
        journal.keyring.main = mainVal;
        await server.syncPush(token, [
          {
            kind: SYNC_KIND.KEYRING,
            key: "main",
            value: mainVal,
            updated_at: Date.now(),
            deleted: false,
            rev: journal.known[`${SYNC_KIND.KEYRING}\0main`]?.rev ?? 0,
          },
        ]);
        this.saveJournal(accountId, journal);
      },

      account_link_passkey: async () => {
        const token = await this.validToken();
        const res = await server.passkeyLink(token);
        const url = res.url.startsWith("http")
          ? res.url
          : `${serverOrigin()}${res.url.startsWith("/") ? "" : "/"}${res.url}`;
        return { url };
      },

      account_rename: async (a) => {
        if (!this.session) throw new Error("signed_out");
        const token = await this.validToken();
        const handle = String(a.handle ?? "").trim().replace(/^@/, "");
        const info = await server.accountPatch(token, handle);
        this.session.account.handle = info.handle;
        save("account", this.session);
        this.host.emit("account", this.uiAccount());
      },

      account_approve: async (a) => {
        const token = await this.validToken();
        const parsed = splitPairCode(String(a.code ?? ""));
        const serverCode = parsed ? parsed[0] : String(a.code ?? "").trim().toUpperCase();
        await server.loginApprove(token, serverCode);
        await this.refreshAccountAndSync();
      },

      account_redeem: async (a) => {
        const token = await this.validToken();
        const res = await server.accountRedeem(token, String(a.code ?? "").trim());
        this.host.emit("account", { ...this.uiAccount()!, supporter_tier: res.tier });
        return res;
      },

      account_recovery: async () => {
        const token = await this.validToken();
        const res = await server.recoveryCode(token);
        return res.recovery_code;
      },

      admin_call: async (a) => {
        if (!this.session) throw new Error("signed_out");
        const path = String(a.path ?? "").replace(/^\/+/, "");
        const method = String(a.method ?? "GET").toUpperCase();
        if (!adminPathOk(path)) throw new Error("bad_path");
        if (method !== "GET" && method !== "POST" && method !== "PUT") throw new Error("bad_method");
        try {
          return await this.runAuthed((t) => server.admin(t, method as "GET" | "POST" | "PUT", path, a.body ?? undefined));
        } catch (e) {
          if (e instanceof ApiError) throw new Error(e.status === 400 ? e.message : e.code);
          throw e;
        }
      },

      account_remove_device: async (a) => {
        if (!this.session) throw new Error("signed_out");
        const token = await this.validToken();
        await server.deviceRemove(token, String(a.id));
        const devs = await server.devicesList(token).catch(() => null);
        if (devs) {
          this.devices = devs.devices;
          save(`devices.${this.session.account.id}`, this.devices);
        }
      },

      account_sign_out: async () => {
        if (this.session) {
          try {
            const token = await this.validToken();
            await server.deviceSignOut(token);
          } catch { /* ignore network error on sign out */ }
        }
        await this.clearSessionAndRestoreGuest();
      },

      account_sign_out_all: async () => {
        if (!this.session) throw new Error("signed_out");
        const token = await this.validToken();
        try {
          await server.deviceSignOutAll(token);
        } catch (e: any) {
          if (e?.status !== 404 && e?.status !== 405) throw e;
          const devs = await server.devicesList(token);
          for (const d of devs.devices) {
            if (!d.current) {
              try {
                await server.deviceRemove(token, d.id);
              } catch (rmErr: any) {
                if (rmErr?.status !== 404) throw rmErr;
              }
            }
          }
          await server.deviceSignOut(token);
        }
        await this.clearSessionAndRestoreGuest();
      },

      account_delete: async () => {
        if (!this.session) throw new Error("signed_out");
        const token = await this.validToken();
        const prevId = this.session.account.id;
        await server.accountDelete(token);
        remove(`account_lib.${prevId}`);
        remove(`playback.${prevId}`);
        remove(`sync.${prevId}`);
        remove(`keys.${prevId}`);
        remove(`devices.${prevId}`);
        await this.clearSessionAndRestoreGuest(true);
      },

      account_sync_now: async () => {
        await this.refreshAccountAndSync();
      },

      account_merge: async (a) => {
        if (a.yes ?? a.merge) {
          await this.mergeGuestBackup();
        } else {
          remove("guest_backup");
        }
      },

      // ---- Collaborative playlists ----
      collab_refresh: async () => {
        const list = await this.refreshCollab();
        return list ?? { playlists: [], invites: [], owned: [] };
      },

      collab_get: async (a) => {
        const t = this.collabTarget(String(a.id ?? ""));
        if (!t) return null;
        const owner = this.myUserId();
        try {
          const cp = await this.runAuthed((tok) => server.collabGet(tok, t.handle, t.id));
          if (this.myUserId() !== owner) return null;
          if (t.pl.collab?.role === "member") {
            await this.mirrorCollab(cp, t.pl.collab.owner_id);
          } else if (cp.ready) {
            const localIds = t.pl.tracks.map((tr) => `${tr.source}:${tr.id}`);
            const remoteIds = cp.tracks.map((tr) => `${tr.source}:${tr.id}`);
            const tracksDiffer = localIds.length !== remoteIds.length || localIds.some((k, i) => k !== remoteIds[i]);
            const nameDiffers = !!cp.name.trim() && t.pl.name !== cp.name.trim();
            if (tracksDiffer || nameDiffers) this.scheduleSync(50);
          }
          return cp;
        } catch (e) {
          if (e instanceof ApiError && (e.status === 404 || e.status === 409)) return null;
          throw e;
        }
      },

      collab_invite: async (a) => {
        const t = this.collabTarget(String(a.id ?? ""));
        if (!t) throw new Error("not_found");
        const handle = typeof a.handle === "string" ? a.handle.trim().replace(/^@/, "") : "";
        const res = await this.runAuthed((tok) => server.collabInvite(tok, t.handle, t.id, handle ? { handle, name: t.pl.name } : { name: t.pl.name }));
        // Keep this playlist readable for the server at once and send it up.
        this.readable.add(t.id);
        this.scheduleSync(200);
        void this.refreshCollab().catch(() => null);
        return handle ? {} : { code: res?.code, url: res?.url };
      },

      collab_revoke_link: async (a) => {
        const t = this.collabTarget(String(a.id ?? ""));
        if (!t) return;
        await this.runAuthed((tok) => server.collabRevokeLink(tok, t.handle, t.id));
        void this.refreshCollab().catch(() => null);
      },

      collab_remove_member: async (a) => {
        const t = this.collabTarget(String(a.id ?? ""));
        if (!t) return;
        const member = String(a.member ?? "").trim().replace(/^@/, "");
        if (!member) return;
        const mine = norm(member) === norm(this.session!.account.handle);
        if (mine && t.pl.collab?.role === "member") {
          await this.collabLeave(t.pl.id);
          return;
        }
        await this.runAuthed((tok) => server.collabRemoveMember(tok, t.handle, t.id, member));
        void this.refreshCollab().catch(() => null);
      },

      collab_invite_info: async (a) => this.runAuthed((tok) => server.collabInviteInfo(tok, String(a.code ?? ""))),

      collab_accept: async (a) => {
        const sum = await this.runAuthed((tok) => server.collabAccept(tok, String(a.code ?? "")));
        await this.refreshCollab().catch(() => null);
        this.scheduleSync(200);
        return sum;
      },

      collab_decline: async (a) => {
        await this.runAuthed((tok) => server.collabDecline(tok, String(a.code ?? "")));
        void this.refreshCollab().catch(() => null);
      },

      playlist_saves: (a) => this.session
        ? this.runAuthed((tok) => server.playlistSaves(a.keys, a.on, tok))
        : server.playlistSaves(a.keys, a.on),
      playlist_search: async (a) => {
        const q = String(a.q ?? "").trim().slice(0, 100);
        if (!q) return { profiles: [], playlists: [] };
        return this.session
          ? this.runAuthed((tok) => server.playlistSearch(tok, q))
          : server.playlistSearch(undefined, q);
      },

      // ---- Profile ----
      profile: async (a) => {
        const handle = String(a.handle ?? "").trim().replace(/^@/, "");
        if (!handle) return null;
        const token = this.session ? await this.validToken() : undefined;
        let pub: PublicProfile;
        try {
          pub = await server.publicProfile(handle, token);
        } catch (e) {
          if (e instanceof ApiError && e.status === 404) return null;
          throw e;
        }
        const is_me = Boolean(pub.own || (this.session && norm(this.session.account.handle) === norm(pub.handle)));
        const playlists: Playlist[] = (pub.playlists ?? []).map((pl) => ({
          id: pl.id,
          name: pl.name,
          owner_id: pl.owner_id,
          created_at: pl.created_at || undefined,
          cover: pl.cover ?? pl.preview?.[0]?.cover_url ?? null,
          tracks: pl.preview?.length
            ? pl.preview
            : Array.from({ length: pl.songs || 0 }, (_, i) => ({
                id: `${pl.id}-${i}`,
                source: "deezer" as const,
                title: pl.name,
                artist: `@${pub.handle}`,
              })),
        }));
        const [avatar, banner] = await Promise.all([
          server.profileImageUrl(pub.handle, pub.avatar, token), server.profileImageUrl(pub.handle, pub.banner, token),
        ]);
        const out: Profile & { private?: boolean; recent?: Track[] } = {
          handle: pub.handle,
          name: pub.display_name || pub.handle,
          bio: "",
          avatar, banner,
          created_at: pub.created_at,
          followers: pub.followers ?? 0,
          following: pub.following ?? 0,
          follows: Boolean(pub.follows),
          requested: Boolean(pub.requested),
          follow_requests: Boolean(pub.follow_requests),
          mutual_friends: await Promise.all((pub.mutual_friends ?? []).map(async (m) => ({ handle: m.handle, avatar: await server.profileImageUrl(m.handle, m.avatar, token) }))),
          mutual_count: pub.mutual_count ?? 0,
          can_match: pub.can_match === true,
          match_percent: pub.can_match ? pub.match_percent : null,
          badges: pub.badges ?? [],
          badge_info: pub.badge_info ?? [],
          supporter_tier: pub.supporter_tier ?? null,
          now: pub.now ?? null,
          links: pub.links ?? [],
          color: pub.color ?? null,
          is_me,
          top_artists: pub.artists ?? [],
          top_tracks: pub.top ?? [],
          playlists,
          recent: pub.recent ?? [],
          sections: normalizeSections(pub.sections?.length ? pub.sections : is_me ? this.host.getConfig().sharing.profile_sections : undefined),
          private: Boolean(pub.private),
        };
        return out;
      },

      profile_playlist: async (a) => {
        const handle = String(a.handle ?? "").trim().replace(/^@/, "");
        const id = String(a.id ?? "");
        const token = this.session ? await this.validToken() : undefined;
        const full = await server.publicProfilePlaylist(handle, id, token);
        return { tracks: full.tracks ?? [], avatar: full.avatar ?? null, members: full.members ?? [], added_by: full.added_by ?? {} };
      },

      profile_image: async (a) => {
        const handle = String(a.handle ?? "").trim().replace(/^@/, "");
        const sha = String(a.sha ?? "").trim();
        if (!handle || !/^[0-9a-fA-F]{64}$/.test(sha)) return null;
        return server.profileImageUrl(handle, sha, this.session ? await this.validToken() : undefined);
      },

      profile_favicon: async (a) => {
        const host = String(a.host ?? "").trim().replace(/\.+$/, "").toLowerCase();
        if (!/^[a-z0-9.-]+\.[a-z]{2,}$/.test(host) || host.includes("..")) return null;
        const hit = this.favicons.get(host);
        if (hit !== undefined) return hit;
        const cached = await readCachedFavicon(host);
        if (cached && cached.fresh) {
          const url = URL.createObjectURL(cached.blob);
          this.favicons.set(host, url);
          return url;
        }
        try {
          const blob = await this.runAuthed((token) => server.favicon(host, token));
          if (blob) {
            await writeCachedFavicon(host, blob);
            const url = URL.createObjectURL(blob);
            this.favicons.set(host, url);
            return url;
          }
          if (cached) await deleteCachedFavicon(host);
          this.favicons.set(host, null);
          return null;
        } catch (err) {
          if (cached) {
            const url = URL.createObjectURL(cached.blob);
            this.favicons.set(host, url);
            return url;
          }
          throw err;
        }
      },

      profile_block: async (a) => {
        const handle = String(a.handle ?? "").trim().replace(/^@/, "");
        return this.runAuthed((token) => server.profileBlock(handle, Boolean(a.on), token));
      },

      profile_activity: async () => this.runAuthed((token) => server.profileActivity(token)),
      profile_discover: async (a) => this.runAuthed((token) => server.profileDiscover(a.targets, token)),

      share_match: async (a) => {
        const png = Uint8Array.from(atob(String(a.image ?? "")), (c) => c.charCodeAt(0));
        return this.runAuthed((token) => server.shareMatch(token, String(a.with ?? ""), Number(a.score ?? 0), png));
      },

      follow_requests: async () => this.runAuthed(async (token) => {
        const r = await server.followRequests(token);
        const person = async (p: { handle: string; avatar?: string | null; at: number }) => ({ handle: p.handle, avatar: await server.profileImageUrl(p.handle, p.avatar, token), at: p.at });
        return { incoming: await Promise.all((r.incoming ?? []).map(person)), sent: await Promise.all((r.sent ?? []).map(person)) };
      }),

      follow_request_answer: async (a) => {
        const handle = String(a.handle ?? "").trim().replace(/^@/, "");
        return this.runAuthed((token) => server.followRequestAnswer(handle, Boolean(a.accept), token));
      },

      profile_follow: async (a) => {
        const handle = String(a.handle ?? "").trim().replace(/^@/, "");
        return this.runAuthed((token) => server.profileFollow(handle, Boolean(a.on), token));
      },

      profile_settings: async () => {
        const token = await this.validToken();
        const handle = this.session!.account.handle;
        const w = await server.profileSettingsGet(token);
        return wireToProfileSettings(handle, token, w, this.host.getConfig().sharing.profile_sections);
      },

      profile_update: async (a) => {
        const token = await this.validToken();
        const handle = this.session!.account.handle;
        const patch: { display_name?: string; setup_done?: boolean; public?: boolean; show_recent?: boolean; show_top?: boolean; show_now?: boolean; show_artists?: boolean; taste_match?: ProfileSettingsWire["taste_match"]; follow_requests?: boolean; playlists?: string[]; sections?: string[]; links?: { kind: string; value: string }[]; color?: string } = {};
        if (Array.isArray(a.links)) patch.links = a.links as { kind: string; value: string }[];
        if (typeof a.display_name === "string") patch.display_name = a.display_name;
        if (a.setup_done === true) patch.setup_done = true;
        if (typeof a.color === "string") patch.color = a.color;
        if (typeof a.public === "boolean") patch.public = a.public;
        if (typeof a.show_recent === "boolean") patch.show_recent = a.show_recent;
        if (typeof a.show_top === "boolean") patch.show_top = a.show_top;
        if (typeof a.show_now === "boolean") patch.show_now = a.show_now;
        if (typeof a.show_artists === "boolean") patch.show_artists = a.show_artists;
        if (a.taste_match === "everyone" || a.taste_match === "mutual" || a.taste_match === "nobody") patch.taste_match = a.taste_match;
        if (typeof a.follow_requests === "boolean") patch.follow_requests = a.follow_requests;
        if (Array.isArray(a.playlists)) patch.playlists = a.playlists;
        if (Array.isArray(a.sections)) {
          const sec = normalizeSections(a.sections as string[]);
          patch.sections = sec;
          const cfg = this.host.getConfig();
          cfg.sharing.profile_sections = sec;
          this.host.setConfig(cfg);
          this.scheduleSync();
        }
        const w = await server.profileSettingsPatch(token, patch);
        if (patch.show_top !== undefined || patch.public !== undefined || patch.taste_match !== undefined) {
          this.lastTop = "";
          this.scheduleSync(200);
        }
        return wireToProfileSettings(handle, token, w, this.host.getConfig().sharing.profile_sections);
      },

      profile_reorder_playlist: async (a) => {
        const token = await this.validToken();
        const cur = await server.profileSettingsGet(token);
        const shown = new Set(cur.playlists ?? []);
        const order = Array.isArray(a.order) ? (a.order as string[]).filter((id) => shown.has(id)) : cur.playlists ?? [];
        await server.profileSettingsPatch(token, { playlists: order });
      },

      profile_toggle_playlist: async (a) => {
        const token = await this.validToken();
        const id = String(a.id ?? "");
        const lib = this.host.getLibrary();
        const pl = lib.playlists.find((p) => p.id === id);
        if (pl && pl.local_only) {
          await this.host.editLibrary((current) => {
            const target = current.playlists.find((p) => p.id === id);
            if (!target?.local_only) return false;
            target.local_only = false;
            return true;
          });
          await this.syncNow();
        }
        const cur = await server.profileSettingsGet(token);
        const list = [...(cur.playlists ?? [])];
        const idx = list.indexOf(id);
        if (idx >= 0) list.splice(idx, 1);
        else list.push(id);
        await server.profileSettingsPatch(token, { playlists: list });
      },

      profile_pick_image: async (a) => {
        const token = await this.validToken();
        const banner = Boolean(a.banner);
        let mime = "image/webp";
        const bytes = await new Promise<Uint8Array | null>((resolve, reject) => {
          const input = document.createElement("input");
          input.type = "file";
          input.accept = "image/jpeg,image/png,image/webp";
          input.onchange = () => {
            const file = input.files?.[0];
            if (!file) { resolve(null); return; }
            const url = URL.createObjectURL(file);
            const im = new Image();
            im.onload = () => {
              try {
                const [ow, oh] = banner ? [1500, 500] : [512, 512];
                const aspect = ow / oh;
                const w = im.naturalWidth, h = im.naturalHeight;
                const [cw, ch] = w >= h * aspect ? [h * aspect, h] : [w, w / aspect];
                const sx = Math.floor((w - cw) / 2);
                const sy = Math.floor((h - ch) / 2);
                const [cv, g] = pictureCanvas(ow, oh);
                g.drawImage(im, sx, sy, cw, ch, 0, 0, ow, oh);
                const dataUrl = encodePicture(cv, 0.86);
                mime = dataUrl.slice(5, dataUrl.indexOf(";"));
                const b64 = dataUrl.slice(dataUrl.indexOf(",") + 1);
                const bin = atob(b64);
                const out = new Uint8Array(bin.length);
                for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
                resolve(out);
              } catch (err) {
                reject(err);
              } finally {
                URL.revokeObjectURL(url);
              }
            };
            im.onerror = () => { URL.revokeObjectURL(url); reject(new Error("image")); };
            im.src = url;
          };
          input.oncancel = () => resolve(null);
          input.click();
        });
        if (!bytes) return;
        await server.profilePutImage(token, banner ? "banner" : "avatar", mime, bytes);
      },

      profile_set_image: async (a) => {
        const token = await this.validToken();
        const kind = a.banner ? "banner" : "avatar";
        if (!a.image) {
          await server.profileDeleteImage(token, kind);
          return;
        }
        const dataUrl = String(a.image);
        const comma = dataUrl.indexOf(",");
        const meta = comma >= 0 ? dataUrl.slice(0, comma) : "";
        const b64 = comma >= 0 ? dataUrl.slice(comma + 1) : dataUrl;
        const mime = /data:([^;]+);/.exec(meta)?.[1] ?? "image/jpeg";
        const bin = atob(b64);
        const bytes = new Uint8Array(bin.length);
        for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
        await server.profilePutImage(token, kind, mime, bytes);
      },

      profile_remove_image: async (a) => {
        const token = await this.validToken();
        await server.profileDeleteImage(token, a.banner ? "banner" : "avatar");
      },

      // ---- Privacy report ----
      privacy_report: () => {
        const cfg = this.host.getConfig();
        return {
          mode: "Server (/web)",
          account: this.session ? `@${this.session.account.handle}` : null,
          install_id: installId(),
          direct_domains: ["api.audius.co", "api.jamendo.com", "archive.org", "www.youtube.com"],
          web_logins: this.webLogins,
          discord_on: false,
          last_synced_at: this.lastSyncedAt,
          data_dir: "localStorage (glyph.web.*)",
          files: [],
          total_bytes: 0,
          keys_in_keychain: 0,
          keys_in_config: Object.keys(cfg.keys ?? {}).length,
        };
      },

      privacy_clear: (a) => {
        const what = String(a.what ?? "");
        if (what === "search_history" || what === "recent") {
          return this.host.editLibrary((lib) => {
            if (what === "search_history") lib.search_history = [];
            else {
              lib.recent = [];
              lib.recent_lists = [];
            }
            return true;
          });
        } else if (what === "web_logins") {
          this.webLogins = [];
          remove("web_logins");
        }
      },

      privacy_record_web_login: (a) => {
        const domain = String(a.domain ?? "");
        if (!domain) return;
        this.webLogins = [{ domain, at: nowSec() }, ...this.webLogins.filter((x) => x.domain !== domain)].slice(0, 20);
        save("web_logins", this.webLogins);
      },
    };
  }
}

const FAVICON_CACHE_NAME = "glyph-favicons-v1";
const FAVICON_TTL_MS = 7 * 24 * 3600 * 1000;
const faviconCacheUrl = (host: string) => `https://glyph-favicons.invalid/${encodeURIComponent(host)}`;

async function readCachedFavicon(host: string): Promise<{ blob: Blob; fresh: boolean } | null> {
  if (typeof caches === "undefined") return null;
  try {
    const cache = await caches.open(FAVICON_CACHE_NAME);
    const resp = await cache.match(faviconCacheUrl(host));
    if (!resp) return null;
    const blob = await resp.blob();
    if (!blob.size) return null;
    const at = Number(resp.headers.get("x-glyph-cached-at") ?? "0");
    const fresh = Number.isFinite(at) && at > 0 && Date.now() - at < FAVICON_TTL_MS;
    return { blob, fresh };
  } catch {
    return null;
  }
}

async function writeCachedFavicon(host: string, blob: Blob): Promise<void> {
  if (typeof caches === "undefined" || !blob.size) return;
  try {
    const cache = await caches.open(FAVICON_CACHE_NAME);
    const headers = new Headers({
      "content-type": blob.type || "image/webp",
      "x-glyph-cached-at": String(Date.now()),
    });
    await cache.put(faviconCacheUrl(host), new Response(blob, { headers }));
  } catch {}
}

async function deleteCachedFavicon(host: string): Promise<void> {
  if (typeof caches === "undefined") return;
  try {
    const cache = await caches.open(FAVICON_CACHE_NAME);
    await cache.delete(faviconCacheUrl(host));
  } catch {}
}
