// Real-time playback effects state: master on/off, speed, pitch, tape link,
// reverb, per-song saved presets (local + synced via config.audio.fx_tracks),
// and auto-search for official slowed / sped up releases.
import { backend } from "./api/backend";
import { inSideWindow } from "./window";
import { primaryArtist, trackKey, type AudioFxWire, type SearchResults, type Track } from "./api/types";

export const MIN_SPEED = 0.5;
export const MAX_SPEED = 2.0;
export const MIN_PITCH = -12.0;
export const MAX_PITCH = 12.0;

export type FxPreset = "normal" | "slowed" | "sped_up";

export interface TrackAudioFx {
  speed: number;
  pitch: number;
  link: boolean;
  reverb: number;
  version?: Track;
}

export interface FoundVersion {
  label: string;
  kind: "slowed" | "sped_up";
  track: Track;
  picks?: number;
}

const STORAGE_KEY = "glyph.audio_fx.v1";

interface SavedFx {
  enabled?: boolean;
  speed?: number;
  pitch?: number;
  linkSpeedPitch?: boolean;
  keepAcrossTracks?: boolean;
  preferRealVersions?: boolean;
  reverbMix?: number;
  tracks?: Record<string, TrackAudioFx>;
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v));
}

function round2(v: number): number {
  return Math.round(v * 100) / 100;
}

function round1(v: number): number {
  return Math.round(v * 10) / 10;
}

function speedToSemitones(speed: number): number {
  return clamp(round1(12 * Math.log2(clamp(speed, MIN_SPEED, MAX_SPEED))), MIN_PITCH, MAX_PITCH);
}

function semitonesToSpeed(st: number): number {
  return clamp(round2(Math.pow(2, clamp(st, MIN_PITCH, MAX_PITCH) / 12)), MIN_SPEED, MAX_SPEED);
}

function loadSaved(): SavedFx {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as SavedFx;
    return parsed && typeof parsed === "object" ? parsed : {};
  } catch {
    return {};
  }
}

/** Strips trailing `(Slowed)`, `- Super Slowed`, `(Sped Up)`, etc. to get the base title. */
export function stripVariantSuffix(title: string): string {
  return title
    .replace(/\s*[\(\[\-–—]\s*(ultra\s+slowed|super\s+slowed|slowed(\s*\+\s*reverb|\s*&\s*reverb)?|sped\s*up|speed\s*up|nightcore)[\)\]]?\s*$/i, "")
    .replace(/\s+-\s*$/, "")
    .trim();
}

function normText(s: string): string {
  return s
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9\p{L}\p{N}]+/gu, " ")
    .trim();
}

function classifyVariant(title: string): { kind: "slowed" | "sped_up"; label: string; rank: number } | null {
  const low = title.toLowerCase();
  if (/ultra\s+slowed/.test(low)) return { kind: "slowed", label: "Ultra Slowed", rank: 3 };
  if (/super\s+slowed/.test(low)) return { kind: "slowed", label: "Super Slowed", rank: 2 };
  if (/slowed/.test(low)) return { kind: "slowed", label: "Slowed", rank: 1 };
  if (/sped\s*up|speed\s*up/.test(low)) return { kind: "sped_up", label: "Sped Up", rank: 1 };
  if (/nightcore/.test(low)) return { kind: "sped_up", label: "Nightcore", rank: 2 };
  return null;
}

class AudioFxState {
  enabled = $state(true);
  speed = $state(1.0);
  pitch = $state(0.0);
  linkSpeedPitch = $state(true);
  keepAcrossTracks = $state(true);
  preferRealVersions = $state(false);
  reverbMix = $state(0);
  menu = $state<{ x: number; y: number } | null>(null);

  /** Local mirror of per-song saved FX (also synced via `config.audio.fx_tracks`). */
  savedTracks = $state<Record<string, TrackAudioFx>>({});

  /** Official slowed / sped up versions discovered for the current track. */
  searchingVersions = $state(false);
  foundVersions = $state<FoundVersion[]>([]);
  baseTrack = $state<Track | null>(null);
  private versionForKey = "";
  private searchSeq = 0;

  private lastTrackKey = "";
  private readonly mirrorOnly = inSideWindow();
  private hydrated = false;
  private remoteMode = false;
  private localSnapshot: {
    enabled: boolean;
    speed: number;
    pitch: number;
    linkSpeedPitch: boolean;
    reverbMix: number;
  } | null = null;
  private suppressSyncUntil = 0;
  private saveTimer = 0;
  private pushRaf = 0;

  constructor() {
    // Secondary windows only mirror playback. The main window owns saved effects.
    if (this.mirrorOnly) return;
    const s = loadSaved();
    if (typeof s.enabled === "boolean") this.enabled = s.enabled;
    if (typeof s.linkSpeedPitch === "boolean") this.linkSpeedPitch = s.linkSpeedPitch;
    if (typeof s.keepAcrossTracks === "boolean") this.keepAcrossTracks = s.keepAcrossTracks;
    if (typeof s.preferRealVersions === "boolean") this.preferRealVersions = s.preferRealVersions;
    if (s.tracks && typeof s.tracks === "object") {
      this.savedTracks = { ...s.tracks };
    }
    if (this.keepAcrossTracks) {
      if (typeof s.speed === "number" && Number.isFinite(s.speed)) {
        this.speed = round2(clamp(s.speed, MIN_SPEED, MAX_SPEED));
      }
      if (typeof s.pitch === "number" && Number.isFinite(s.pitch)) {
        this.pitch = round1(clamp(s.pitch, MIN_PITCH, MAX_PITCH));
      }
      if (this.linkSpeedPitch) {
        this.pitch = speedToSemitones(this.speed);
      }
      if (typeof s.reverbMix === "number" && Number.isFinite(s.reverbMix)) {
        this.reverbMix = Math.round(clamp(s.reverbMix, 0, 100));
      }
    }
  }

  get reverbEnabled(): boolean {
    return this.reverbMix > 0;
  }

  /** True when user has non-neutral values configured (even if temporarily toggled off). */
  get hasChanges(): boolean {
    return (
      Math.abs(this.speed - 1.0) > 0.005 ||
      Math.abs(this.pitch) > 0.05 ||
      this.reverbMix > 0
    );
  }

  /** True when audio effects are actively modifying playback right now. */
  get active(): boolean {
    return this.enabled && this.hasChanges;
  }

  /** Actual playback speed currently heard (1.0 when master toggle is off). */
  get effectiveSpeed(): number {
    return this.enabled ? this.speed : 1.0;
  }

  get activePreset(): FxPreset | null {
    if (!this.active) return "normal";
    if (this.linkSpeedPitch && Math.abs(this.speed - 0.85) < 0.01 && Math.abs(this.reverbMix - 40) <= 2) {
      return "slowed";
    }
    if (this.linkSpeedPitch && Math.abs(this.speed - 1.25) < 0.01 && this.reverbMix === 0) {
      return "sped_up";
    }
    return null;
  }

  /** Merges account-synced `config.audio.fx_tracks` into local state. */
  syncFromConfig(remote: Record<string, TrackAudioFx> | undefined) {
    if (!remote) return;
    const merged: Record<string, TrackAudioFx> = { ...this.savedTracks, ...remote };
    if (Object.keys(merged).length !== Object.keys(this.savedTracks).length ||
        Object.entries(remote).some(([k, v]) => {
          const cur = this.savedTracks[k];
          return !cur || cur.speed !== v.speed || cur.pitch !== v.pitch || cur.link !== v.link || cur.reverb !== v.reverb;
        })) {
      this.savedTracks = merged;
      this.scheduleSave();
    }
  }

  /** Pushes current state to the active audio backend once connected. */
  hydrate() {
    if (this.mirrorOnly || this.hydrated || this.remoteMode) return;
    this.hydrated = true;
    if (this.active) this.pushNow();
  }

  /**
   * Switches between controlling this device and controlling another account
   * device. Local settings are preserved while remote mode mirrors the target.
   */
  setRemoteMode(remote: boolean) {
    if (this.remoteMode === remote) return;
    this.remoteMode = remote;
    this.suppressSyncUntil = 0;
    if (this.pushRaf) {
      cancelAnimationFrame(this.pushRaf);
      this.pushRaf = 0;
    }
    if (remote) {
      this.localSnapshot = {
        enabled: this.enabled,
        speed: this.speed,
        pitch: this.pitch,
        linkSpeedPitch: this.linkSpeedPitch,
        reverbMix: this.reverbMix,
      };
    } else if (this.localSnapshot) {
      const s = this.localSnapshot;
      this.localSnapshot = null;
      this.enabled = s.enabled;
      this.speed = s.speed;
      this.pitch = s.pitch;
      this.linkSpeedPitch = s.linkSpeedPitch;
      this.reverbMix = s.reverbMix;
    }
  }

  /** Mirrors backend/remote AudioFx state into the UI without echoing back. */
  syncFromBackend(fx: AudioFxWire | null | undefined) {
    // An omitted field leaves effects alone. Explicit null clears them.
    if (fx === undefined) return;
    if (this.pushRaf || performance.now() < this.suppressSyncUntil) return;
    const incomingActive = !!fx && (
      Math.abs(fx.speed - 1.0) > 0.005 ||
      Math.abs(fx.pitch_st) > 0.05 ||
      (fx.reverb_enabled && fx.reverb_mix > 0.005)
    );
    const inSpeed = incomingActive ? round2(clamp(fx!.speed, MIN_SPEED, MAX_SPEED)) : 1.0;
    const inPitch = incomingActive ? round1(clamp(fx!.pitch_st, MIN_PITCH, MAX_PITCH)) : 0.0;
    const inReverb = incomingActive && fx!.reverb_enabled
      ? Math.round(clamp(fx!.reverb_mix * 100, 0, 100))
      : 0;
    const curEffSpeed = this.enabled ? this.speed : 1.0;
    const curEffPitch = this.enabled ? this.pitch : 0.0;
    const curEffReverb = this.enabled ? this.reverbMix : 0;
    if (
      Math.abs(curEffSpeed - inSpeed) <= 0.005 &&
      Math.abs(curEffPitch - inPitch) <= 0.05 &&
      curEffReverb === inReverb &&
      (!incomingActive || fx!.link_speed_pitch === this.linkSpeedPitch)
    ) {
      return;
    }
    if (incomingActive) {
      this.enabled = true;
      this.linkSpeedPitch = fx!.link_speed_pitch;
      this.speed = inSpeed;
      this.pitch = this.linkSpeedPitch ? speedToSemitones(inSpeed) : inPitch;
      this.reverbMix = inReverb;
    } else {
      this.speed = 1.0;
      this.pitch = 0.0;
      this.reverbMix = 0;
      this.enabled = true;
    }
    if (!this.remoteMode) this.scheduleSave();
  }

  openMenu(x: number, y: number) {
    this.menu = { x, y };
  }

  closeMenu() {
    this.menu = null;
  }

  setEnabled(on: boolean) {
    if (this.enabled === on) return;
    this.enabled = on;
    this.scheduleSave();
    this.pushNow();
  }

  applyPreset(preset: FxPreset) {
    if (preset === "normal") {
      this.speed = 1.0;
      this.pitch = 0.0;
      this.reverbMix = 0;
      this.enabled = true;
    } else if (preset === "slowed") {
      this.enabled = true;
      this.linkSpeedPitch = true;
      this.speed = 0.85;
      this.pitch = speedToSemitones(0.85);
      this.reverbMix = 40;
    } else if (preset === "sped_up") {
      this.enabled = true;
      this.linkSpeedPitch = true;
      this.speed = 1.25;
      this.pitch = speedToSemitones(1.25);
      this.reverbMix = 0;
    }
    this.scheduleSave();
    this.pushNow();
  }

  setSpeed(v: number) {
    let next = round2(clamp(Number.isFinite(v) ? v : 1.0, MIN_SPEED, MAX_SPEED));
    if (Math.abs(next - 1.0) < 0.015) next = 1.0;
    if (next === this.speed && this.enabled) return;
    this.enabled = true;
    this.speed = next;
    if (this.linkSpeedPitch) {
      this.pitch = speedToSemitones(next);
    }
    this.scheduleSave();
    this.schedulePush();
  }

  stepSpeed(delta: number) {
    this.setSpeed(round2(this.speed + delta));
  }

  setPitch(st: number) {
    let next = round1(clamp(Number.isFinite(st) ? st : 0.0, MIN_PITCH, MAX_PITCH));
    if (Math.abs(next) < 0.15) next = 0.0;
    if (next === this.pitch && this.enabled) return;
    this.enabled = true;
    this.pitch = next;
    if (this.linkSpeedPitch) {
      this.speed = semitonesToSpeed(this.pitch);
    }
    this.scheduleSave();
    this.schedulePush();
  }

  stepPitch(delta: number) {
    this.setPitch(round1(this.pitch + delta));
  }

  setLinkSpeedPitch(on: boolean) {
    this.linkSpeedPitch = on;
    if (on) {
      this.pitch = speedToSemitones(this.speed);
    }
    this.scheduleSave();
    this.pushNow();
  }

  setKeepAcrossTracks(on: boolean) {
    this.keepAcrossTracks = on;
    this.scheduleSave();
  }

  setPreferRealVersions(on: boolean) {
    this.preferRealVersions = on;
    this.scheduleSave();
  }

  setReverbAmount(pct: number) {
    const next = Math.round(clamp(Number.isFinite(pct) ? pct : 0, 0, 100));
    if (next === this.reverbMix && this.enabled) return;
    this.enabled = true;
    this.reverbMix = next;
    this.scheduleSave();
    this.schedulePush();
  }

  stepReverbMix(delta: number) {
    this.setReverbAmount(this.reverbMix + delta);
  }

  resetEffects() {
    this.speed = 1.0;
    this.pitch = 0.0;
    this.reverbMix = 0;
    this.enabled = true;
    this.scheduleSave();
    this.pushNow();
  }

  // ---- Per-song saved settings (local + account sync) ----

  savedFor(track: Track | null): TrackAudioFx | null {
    if (!track) return null;
    return this.savedTracks[trackKey(track)] ?? null;
  }

  matchesSaved(track: Track | null): boolean {
    const saved = this.savedFor(track);
    if (!saved) return false;
    return (
      Math.abs(saved.speed - this.speed) < 0.005 &&
      Math.abs(saved.pitch - this.pitch) < 0.05 &&
      saved.link === this.linkSpeedPitch &&
      saved.reverb === this.reverbMix
    );
  }

  saveForTrack(track: Track, updateConfig: (next: Record<string, TrackAudioFx>) => void) {
    const key = trackKey(track);
    const entry: TrackAudioFx = {
      speed: this.speed,
      pitch: this.pitch,
      link: this.linkSpeedPitch,
      reverb: this.reverbMix,
    };
    const next = { ...this.savedTracks, [key]: entry };
    this.savedTracks = next;
    this.scheduleSave();
    updateConfig(next);
  }

  removeForTrack(track: Track, updateConfig: (next: Record<string, TrackAudioFx>) => void) {
    const key = trackKey(track);
    if (!(key in this.savedTracks)) return;
    const next = { ...this.savedTracks };
    delete next[key];
    this.savedTracks = next;
    this.scheduleSave();
    updateConfig(next);
  }

  onTrackKey(key: string, remoteMap?: Record<string, TrackAudioFx>) {
    if (this.mirrorOnly) return;
    if (remoteMap) this.syncFromConfig(remoteMap);
    if (key === this.lastTrackKey) return;

    // Clear discovered versions if we switched to an unrelated song.
    const isDiscoveredVariant = this.foundVersions.some((v) => trackKey(v.track) === key) ||
      (this.baseTrack != null && trackKey(this.baseTrack) === key);
    if (!isDiscoveredVariant) {
      this.foundVersions = [];
      this.baseTrack = null;
      this.versionForKey = "";
    }

    const prevKey = this.lastTrackKey;
    this.lastTrackKey = key;
    if (!prevKey || !key || this.remoteMode || !this.enabled) return;

    const saved = this.savedTracks[key];
    if (saved) {
      this.linkSpeedPitch = saved.link;
      this.speed = round2(clamp(saved.speed, MIN_SPEED, MAX_SPEED));
      this.pitch = round1(clamp(saved.pitch, MIN_PITCH, MAX_PITCH));
      this.reverbMix = Math.round(clamp(saved.reverb, 0, 100));
      this.scheduleSave();
      this.pushNow();
      return;
    }

    if (!this.keepAcrossTracks && this.active) {
      this.resetEffects();
    }
  }

  // ---- Official slowed / sped up version resolution & server cache ----

  async resolveAllVersions(track: Track): Promise<FoundVersion[]> {
    const src = this.baseTrack ?? track;
    const key = `all:${trackKey(src)}`;
    if (this.versionForKey === key && this.foundVersions.length) {
      return this.foundVersions;
    }
    const seq = ++this.searchSeq;
    this.searchingVersions = true;
    try {
      const resp = await backend()
        .call<{ versions?: FoundVersion[]; cached?: boolean }>("resolve_versions", { track: src })
        .catch(() => null);
      if (seq !== this.searchSeq) return [];
      const list = (resp?.versions ?? []).filter((v) => v && v.track && v.label);
      if (list.length) {
        this.baseTrack = src;
        this.foundVersions = list;
        this.versionForKey = key;
        return list;
      }
      return [];
    } finally {
      if (seq === this.searchSeq) this.searchingVersions = false;
    }
  }

  recordVersionPick(
    version: FoundVersion,
    updateConfig?: (next: Record<string, TrackAudioFx>) => void,
  ) {
    const base = this.baseTrack;
    if (!base) return;
    // Cache the user's pick on glyph-server so other listeners benefit too.
    void backend()
      .call<{ ok?: boolean; versions?: FoundVersion[] }>("pick_version", {
        base,
        version: version.track,
        label: version.label,
        kind: version.kind,
      })
      .then((res) => {
        if (res?.versions?.length) this.foundVersions = res.versions;
      })
      .catch(() => {});

    // Remember the picked version for this song locally & in account config.
    const key = trackKey(base);
    const prev = this.savedTracks[key];
    const entry: TrackAudioFx = {
      speed: prev?.speed ?? this.speed,
      pitch: prev?.pitch ?? this.pitch,
      link: prev?.link ?? this.linkSpeedPitch,
      reverb: prev?.reverb ?? this.reverbMix,
      version: version.track,
    };
    const next = { ...this.savedTracks, [key]: entry };
    this.savedTracks = next;
    this.scheduleSave();
    updateConfig?.(next);
  }

  async findRealVersions(track: Track, kind: "slowed" | "sped_up"): Promise<FoundVersion[]> {
    // Try server-cached versions first.
    const all = await this.resolveAllVersions(track);
    const matching = all.filter((v) => v.kind === kind);
    if (matching.length) return matching;

    const src = this.baseTrack ?? track;
    const key = `${trackKey(src)}:${kind}`;
    if (this.versionForKey === key && this.foundVersions.length) {
      return this.foundVersions.filter((v) => v.kind === kind);
    }
    const seq = ++this.searchSeq;
    this.searchingVersions = true;
    try {
      const baseTitle = stripVariantSuffix(src.title);
      const artist = primaryArtist(src.artist);
      const query = `${baseTitle} ${artist} ${kind === "slowed" ? "slowed" : "sped up"}`.trim();
      const res = await backend().call<SearchResults>("search", { query });
      if (seq !== this.searchSeq) return [];
      const tracks = res?.tracks ?? [];
      const wantTitle = normText(baseTitle);
      const wantArtist = normText(artist);
      const curKey = trackKey(track);

      const byLabel = new Map<string, { item: FoundVersion; rank: number }>();
      for (const cand of tracks) {
        if (trackKey(cand) === curKey) continue;
        const cls = classifyVariant(cand.title);
        if (!cls || cls.kind !== kind) continue;
        const cTitle = normText(stripVariantSuffix(cand.title));
        const cArtist = normText(cand.artist);
        const titleOk = cTitle === wantTitle || cTitle.includes(wantTitle) || wantTitle.includes(cTitle);
        const artistOk = !wantArtist || cArtist.includes(wantArtist) || wantArtist.includes(cArtist);
        if (!titleOk || !artistOk) continue;
        if (!byLabel.has(cls.label)) {
          byLabel.set(cls.label, {
            item: { label: cls.label, kind: cls.kind, track: cand },
            rank: cls.rank,
          });
        }
      }
      const list = [...byLabel.values()]
        .sort((a, b) => a.rank - b.rank)
        .map((x) => x.item);
      this.baseTrack = src;
      this.foundVersions = list;
      this.versionForKey = key;
      return list;
    } catch {
      return [];
    } finally {
      if (seq === this.searchSeq) this.searchingVersions = false;
    }
  }

  private scheduleSave() {
    if (this.mirrorOnly) return;
    clearTimeout(this.saveTimer);
    this.saveTimer = window.setTimeout(() => {
      try {
        const base = this.remoteMode && this.localSnapshot ? this.localSnapshot : this;
        const payload: SavedFx = {
          enabled: base.enabled,
          speed: base.speed,
          pitch: base.pitch,
          linkSpeedPitch: base.linkSpeedPitch,
          keepAcrossTracks: this.keepAcrossTracks,
          preferRealVersions: this.preferRealVersions,
          reverbMix: base.reverbMix,
          tracks: this.savedTracks,
        };
        localStorage.setItem(STORAGE_KEY, JSON.stringify(payload));
      } catch {
        // ignore storage quota errors
      }
    }, 300);
  }

  private schedulePush() {
    if (this.pushRaf) return;
    this.pushRaf = requestAnimationFrame(() => {
      this.pushRaf = 0;
      this.pushNow();
    });
  }

  private pushNow() {
    if (this.mirrorOnly) return;
    if (this.pushRaf) {
      cancelAnimationFrame(this.pushRaf);
      this.pushRaf = 0;
    }
    this.suppressSyncUntil = performance.now() + 400;
    const on = this.enabled;
    void backend()
      .call("set_audio_fx", {
        speed: on ? this.speed : 1.0,
        pitch_st: on ? this.pitch : 0.0,
        link_speed_pitch: this.linkSpeedPitch,
        reverb_enabled: on && this.reverbMix > 0,
        reverb_mix: on ? this.reverbMix / 100 : 0,
      })
      .catch(() => {});
  }
}

export const audioFx = new AudioFxState();
