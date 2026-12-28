// Provider streams play in an audio element. The YouTube iframe stays
// outside the screen and can fall back to authenticated server audio for account holders.
// Phones stop an iframe as soon as the screen locks or another app opens, so there
// account holders get server audio first: an audio element keeps playing.
import type { PlaybackSource } from "./web-server";
import type { PlaybackStats } from "./types";

export interface EngineHooks {
  /** A phone or tablet: embedded players stop in the background there. */
  phone?: boolean;
  signedIn?(): boolean;
  backupAudio?(id: string, quality: string, signal: AbortSignal): Promise<Blob>;
  /** Seconds. */
  time(position: number, duration: number | null): void;
  playing(on: boolean): void;
  waiting(): void;
  ended(): void;
  error(message: string): void;
}

/** Minimal types of the YouTube IFrame API we use. */
interface YTPlayer {
  loadVideoById(o: { videoId: string; startSeconds?: number }): void;
  cueVideoById(o: { videoId: string; startSeconds?: number }): void;
  playVideo(): void;
  pauseVideo(): void;
  stopVideo(): void;
  seekTo(s: number, allowSeekAhead: boolean): void;
  setVolume(v: number): void;
  mute(): void;
  unMute(): void;
  getCurrentTime(): number;
  getDuration(): number;
  getVideoLoadedFraction?(): number;
  destroy(): void;
}
interface YTNamespace {
  Player: new (el: HTMLElement, o: Record<string, unknown>) => YTPlayer;
}
declare global {
  interface Window { YT?: YTNamespace; onYouTubeIframeAPIReady?: () => void }
}

const YT_API = "https://www.youtube.com/iframe_api";
/** Time the YouTube player gets to start sound before glyph-server takes over. */
const YT_FALLBACK_MS = 15_000;
/** Time glyph-server's backup gets to start sound. */
const SERVER_WAIT_MS = 12_000;
/** Time a phone waits for a whole song from glyph-server before it tries the YouTube player. */
const PHONE_SERVER_WAIT_MS = 30_000;

/** Builds a 1-second silent 16-bit mono PCM WAV Blob URL (allowed by `media-src blob:`). */
function createSilentWavUrl(): string | null {
  if (typeof URL === "undefined" || typeof Blob === "undefined" || typeof URL.createObjectURL !== "function") {
    return null;
  }
  const sampleRate = 8000;
  const numSamples = sampleRate;
  const dataBytes = numSamples * 2;
  const buf = new ArrayBuffer(44 + dataBytes);
  const view = new DataView(buf);
  const writeStr = (off: number, s: string) => {
    for (let i = 0; i < s.length; i++) view.setUint8(off + i, s.charCodeAt(i));
  };
  writeStr(0, "RIFF");
  view.setUint32(4, 36 + dataBytes, true);
  writeStr(8, "WAVE");
  writeStr(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeStr(36, "data");
  view.setUint32(40, dataBytes, true);
  return URL.createObjectURL(new Blob([buf], { type: "audio/wav" }));
}

/** A URL that would stream through glyph-server (same origin, `/v1/audio/...`, a short link's audio). */
export function serverAudio(url: string): boolean {
  try {
    const u = new URL(url, location.href);
    if (u.protocol !== "https:" && u.protocol !== "http:") return true;
    return u.origin === location.origin || /^\/v1\/(audio|download)\//.test(u.pathname) || /^\/p\/[^/]+\/audio\//.test(u.pathname);
  } catch {
    return true;
  }
}

let ytApi: Promise<YTNamespace> | null = null;
function loadYouTubeApi(): Promise<YTNamespace> {
  if (window.YT?.Player) return Promise.resolve(window.YT);
  if (ytApi) return ytApi;
  ytApi = new Promise((resolve, reject) => {
    const prev = window.onYouTubeIframeAPIReady;
    window.onYouTubeIframeAPIReady = () => { prev?.(); if (window.YT) resolve(window.YT); };
    const s = document.createElement("script");
    s.src = YT_API;
    s.async = true;
    s.onerror = () => { ytApi = null; reject(new Error("youtube_unavailable")); };
    document.head.appendChild(s);
  });
  return ytApi;
}

import { setSoundElement } from "./web-sound";

export class WebEngine {
  private audio = new Audio();
  private nextAudio = new Audio();
  private preloadedUrl: string | null = null;
  private dataSaver = false;

  setDataSaver(on: boolean) {
    this.dataSaver = on;
    if (on) this.dropAhead();
    if (on && this.preloadedUrl) {
      this.preloadedUrl = null;
      this.nextAudio.removeAttribute("src");
      this.nextAudio.load();
    }
  }
  private mode: "audio" | "youtube" | null = null;
  private yt: YTPlayer | null = null;
  private ytReady: Promise<YTPlayer> | null = null;
  private box: HTMLDivElement | null = null;
  private poll = 0;
  private volume = 0.8;
  private muted = false;
  /** Bumped on every load, so late events of an old song are dropped. */
  private gen = 0;
  /** Initial seek offset applied once the `<audio>` element has metadata. */
  private pendingStart = 0;
  /** True once `this.audio` has been started by a play request. */
  private audioUnlocked = false;
  /** Silent blob WAV keepalive active while resolving the next track asynchronously. */
  private keepalive = false;
  /** Suppresses transient `<audio>` pause events fired while swapping `src` during load. */
  private loadingAudio = false;
  private silentUrl: string | null = null;
  private ytWantedPlaying = false;
  private ytAutoResumeUsed = false;
  private ytResumeTimer = 0;
  private hiddenAt = 0;
  /** True once YouTube sound has started at least once (the browser let the player play). */
  private ytUnlocked = false;
  /** The browser blocks the YouTube player: YouTube songs play from glyph-server for the rest of the visit. */
  private ytBlocked = false;
  private ytStarted = false;
  private ytBlockTimer = 0;
  private ytSong: { id: string; gen: number; start: number } | null = null;
  /** The `<audio>` element plays the glyph-server backup (so its failure means nothing could play). */
  private fromServer = false;
  private serverTimer = 0;
  private backupRequest?: AbortController;
  private backupUrl?: string;

  /** The next song's server audio, fetched while the current one plays. */
  private ahead: { id: string; controller: AbortController; data: Promise<Blob | null> } | null = null;

  private dropAhead() {
    this.ahead?.controller.abort();
    this.ahead = null;
  }

  private fetchAhead(id: string) {
    if (this.ahead?.id === id || !this.hooks.backupAudio) return;
    this.dropAhead();
    const controller = new AbortController();
    this.ahead = { id, controller, data: this.hooks.backupAudio(id, "standard", controller.signal).catch(() => null) };
  }

  /** Phones with an account play YouTube songs from glyph-server, so they go on in the background. */
  private serverFirst(): boolean {
    return Boolean(this.hooks.phone && this.hooks.backupAudio && this.hooks.signedIn?.());
  }

  private releaseBackup() {
    this.backupRequest?.abort();
    this.backupRequest = undefined;
    if (this.backupUrl) URL.revokeObjectURL(this.backupUrl);
    this.backupUrl = undefined;
    this.fromServer = false;
  }
  private audioWanted = false;
  private knownDuration = 0;
  /** Pauses to buffer since the song started making sound. */
  private stalls = 0;
  private sounded = false;

  private watchAudio(gen: number) {
    clearTimeout(this.serverTimer);
    this.serverTimer = window.setTimeout(() => {
      if (gen === this.gen && this.audioWanted && this.mode === "audio" && !this.keepalive) {
        this.hooks.error("audio_timeout");
      }
    }, SERVER_WAIT_MS);
  }

  constructor(private hooks: EngineHooks) {
    this.bindAudio(this.audio);
    setSoundElement(this.audio);
    this.nextAudio.preload = "auto";
    this.nextAudio.muted = true;
    this.nextAudio.crossOrigin = null;
    this.nextAudio.addEventListener("error", () => {
      if (this.nextAudio.src && this.preloadedUrl === this.nextAudio.src) {
        this.preloadedUrl = null;
      }
    });
    if (hooks.phone) {
      // iOS: this is a music player, so keep the sound on with the screen locked.
      const session = (navigator as Navigator & { audioSession?: { type: string } }).audioSession;
      try { if (session) session.type = "playback"; } catch { /* not supported */ }
    }
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", () => {
        if (document.visibilityState === "hidden") {
          this.hiddenAt = performance.now();
          this.ytAutoResumeUsed = false;
        } else {
          this.ytAutoResumeUsed = false;
          clearTimeout(this.ytResumeTimer);
        }
      });
    }
  }

  private bindAudio(a: HTMLAudioElement) {
    a.preload = "auto";
    a.crossOrigin = null;
    a.setAttribute("playsinline", "");
    a.addEventListener("loadedmetadata", () => {
      if (this.keepalive || this.mode !== "audio" || this.pendingStart <= 0) return;
      const target = Number.isFinite(a.duration) ? Math.min(this.pendingStart, a.duration) : this.pendingStart;
      this.pendingStart = 0;
      try { a.currentTime = target; } catch { /* ignore */ }
    });
    const report = () => {
      if (this.keepalive || this.mode !== "audio" || this.pendingStart > 0) return;
      // Some browsers shorten duration to the buffered prefix on a lost connection.
      if (Number.isFinite(a.duration)) this.knownDuration = Math.max(this.knownDuration, a.duration);
      this.hooks.time(a.currentTime, this.knownDuration || null);
    };
    a.addEventListener("timeupdate", report);
    a.addEventListener("durationchange", report);
    a.addEventListener("playing", () => {
      this.loadingAudio = false;
      clearTimeout(this.serverTimer);
      if (!this.keepalive && this.mode === "audio") { this.sounded = true; this.hooks.playing(true); }
    });
    a.addEventListener("pause", () => !this.keepalive && !this.loadingAudio && this.mode === "audio" && !a.ended && !a.error && this.hooks.playing(false));
    a.addEventListener("waiting", () => {
      if (this.keepalive || this.mode !== "audio" || !this.audioWanted) return;
      // Jumping to another place waits too, but is no dropout.
      if (this.sounded && !a.seeking) this.stalls++;
      this.hooks.waiting();
      this.watchAudio(this.gen);
    });
    a.addEventListener("ended", () => {
      this.loadingAudio = false;
      if (this.keepalive || this.mode !== "audio" || !this.audioWanted || !a.ended) return;
      clearTimeout(this.serverTimer);
      if (Math.max(this.knownDuration, Number.isFinite(a.duration) ? a.duration : 0) > a.currentTime + 3) {
        this.hooks.error("early_end");
      } else this.hooks.ended();
    });
    a.addEventListener("error", () => {
      this.loadingAudio = false;
      if (this.keepalive || this.mode !== "audio" || !a.src || !this.audioWanted || !a.error) return;
      clearTimeout(this.serverTimer);
      if (a.error.code === MediaError.MEDIA_ERR_NETWORK) return this.hooks.error("network_error");
      if (a.error.code === MediaError.MEDIA_ERR_DECODE) return this.hooks.error("decode_error");
      if (this.fromServer) { this.hooks.error("server_failed"); return; }
      this.hooks.error(a.error?.code === MediaError.MEDIA_ERR_SRC_NOT_SUPPORTED ? "format_unsupported" : "playback_failed");
    });
  }

  private getSilentWavUrl(): string | null {
    if (!this.silentUrl) this.silentUrl = createSilentWavUrl();
    return this.silentUrl;
  }

  /** Pre-buffer the next direct audio stream (or warm the YouTube API) without interrupting playback. */
  preload(src: PlaybackSource | null) {
    if (!src || this.dataSaver) return;
    if (src.kind === "embed") {
      if (src.provider !== "youtube") return;
      if (this.serverFirst()) this.fetchAhead(src.embed_id);
      else void loadYouTubeApi().catch(() => {});
      return;
    }
    if (src.provider === "youtube" || serverAudio(src.url) || this.preloadedUrl === src.url) return;
    this.preloadedUrl = src.url;
    this.nextAudio.src = src.url;
    this.nextAudio.load();
  }

  /** Keep (or synchronously unlock on iOS Safari) the `<audio>` session during async track resolution. */
  beginTransition() {
    this.gen++;
    this.releaseBackup();
    this.audioWanted = false;
    clearTimeout(this.serverTimer);
    clearTimeout(this.ytResumeTimer);
    this.stopYouTube();
    if (!this.startKeepalive()) {
      if (this.mode === "audio") {
        if (!this.audio.paused) this.audio.pause();
      } else {
        this.stopAudio();
        this.mode = null;
      }
    }
  }

  /** Loop silence in the `<audio>` element: the browser keeps the page's sound alive. */
  private startKeepalive(): boolean {
    const url = this.getSilentWavUrl();
    if (!url) return false;
    this.mode = "audio";
    this.pendingStart = 0;
    this.keepalive = true;
    const a = this.audio;
    a.loop = true;
    if (a.src !== url) a.src = url;
    this.audioUnlocked = true;
    void a.play().catch(() => {});
    return true;
  }

  /** Play (or only load, `autoplay` false) a resolved source from `start` seconds. */
  async load(src: PlaybackSource, autoplay: boolean, start = 0) {
    const gen = ++this.gen;
    this.releaseBackup();
    this.knownDuration = 0;
    this.stalls = 0;
    this.sounded = false;
    clearTimeout(this.ytResumeTimer);
    if (src.kind === "embed") {
      if (src.provider !== "youtube") throw new Error("embed_unsupported");
      if (this.ytBlocked && this.hooks.signedIn?.()) return this.playFromServer(src.embed_id, autoplay, start, gen);
      if (this.serverFirst()) return this.playFromServer(src.embed_id, autoplay, start, gen, true);
      return this.playYouTube(src.embed_id, autoplay, start, gen);
    }
    // A server audio path: the web player plays server audio only as the YouTube backup.
    if (src.provider === "youtube" || serverAudio(src.url)) throw new Error("server_audio");
    this.fromServer = false;
    return this.startAudio(src.url, autoplay, start, gen);
  }

  private async playYouTube(id: string, autoplay: boolean, start: number, gen: number): Promise<void> {
    this.stopAudio();
    this.mode = "youtube";
    this.ytWantedPlaying = autoplay;
    this.ytAutoResumeUsed = false;
    this.ytSong = { id, gen, start };
    this.ytStarted = false;
    if (autoplay) this.watchYouTubeStart(gen);
    const yt = this.yt ?? await this.youtube().catch(() => null);
    if (gen !== this.gen || this.mode !== "youtube") return;
    if (!yt) return this.playFromServer(id, this.ytWantedPlaying, start, gen);
    this.showBox(true);
    const o = { videoId: id, startSeconds: start || undefined };
    if (this.ytWantedPlaying) yt.loadVideoById(o); else yt.cueVideoById(o);
    this.applyVolume();
  }

  /** The same song as audio from glyph-server. `thenYouTube`: when that fails, try the YouTube player. */
  private async playFromServer(id: string, autoplay: boolean, start: number, gen: number, thenYouTube = false): Promise<void> {
    if (!this.hooks.signedIn?.() || !this.hooks.backupAudio) {
      this.stopYouTube();
      this.hooks.error("embed_unsupported");
      return;
    }
    this.stopYouTube();
    this.mode = "audio";
    this.fromServer = true;
    this.audioWanted = autoplay;
    const ahead = this.ahead?.id === id ? this.ahead : null;
    if (ahead) this.ahead = null;
    const controller = this.backupRequest = ahead?.controller ?? new AbortController();
    let late = false;
    let lateTimer = 0;
    if (autoplay && this.hooks.phone && this.startKeepalive()) {
      clearTimeout(this.serverTimer);
      lateTimer = window.setTimeout(() => { late = true; controller.abort(); }, PHONE_SERVER_WAIT_MS);
    } else if (autoplay) this.watchAudio(gen);
    try {
      const data = (ahead && await ahead.data)
        ?? await this.hooks.backupAudio(id, this.dataSaver ? "low" : "standard", controller.signal);
      clearTimeout(lateTimer);
      if (gen !== this.gen || controller.signal.aborted || !this.hooks.signedIn()) return;
      this.backupUrl = URL.createObjectURL(data);
      await this.startAudio(this.backupUrl, this.audioWanted, start, gen);
    } catch {
      clearTimeout(lateTimer);
      if (gen === this.gen && (late || !controller.signal.aborted)) {
        clearTimeout(this.serverTimer);
        if (thenYouTube) return this.playYouTube(id, this.audioWanted, start, gen);
        this.hooks.error("server_failed");
      }
    }
  }

  private async startAudio(url: string, autoplay: boolean, start: number, gen: number) {
    this.mode = "audio";
    this.stopYouTube();
    this.audioWanted = autoplay;
    if (autoplay) this.watchAudio(gen);
    this.keepalive = false;
    this.loadingAudio = true;
    if (this.preloadedUrl === url) {
      this.preloadedUrl = null;
      this.nextAudio.removeAttribute("src");
      this.nextAudio.load();
    }
    const a = this.audio;
    a.loop = false;
    this.pendingStart = start > 0 ? start : 0;
    if (a.src !== url) {
      a.src = url;
    }
    if (start > 0) {
      try { a.currentTime = start; } catch { /* applied on loadedmetadata */ }
    }
    this.applyVolume();
    if (autoplay) {
      this.audioUnlocked = true;
      await a.play().catch((e: unknown) => {
        if (gen !== this.gen || !this.audioWanted) return;
        this.loadingAudio = false;
        this.autoplayBlocked(e);
      });
    } else {
      this.loadingAudio = false;
    }
  }

  play() {
    if (this.mode === "audio") {
      this.audioWanted = true;
      if (!this.keepalive) this.watchAudio(this.gen);
      this.audioUnlocked = true;
      const gen = this.gen;
      this.audio.play().catch((e: unknown) => {
        if (gen === this.gen && this.audioWanted) this.autoplayBlocked(e);
      });
    } else if (this.mode === "youtube") {
      this.ytWantedPlaying = true;
      this.yt?.playVideo();
      if (!this.ytStarted) this.watchYouTubeStart(this.gen);
    }
  }
  pause() {
    this.audioWanted = false;
    clearTimeout(this.ytResumeTimer);
    clearTimeout(this.serverTimer);
    if (this.mode === "audio") {
      this.keepalive = false;
      this.audio.loop = false;
      this.audio.pause();
    } else if (this.mode === "youtube") {
      this.ytWantedPlaying = false;
      this.yt?.pauseVideo();
    }
  }
  seek(s: number) {
    this.pendingStart = 0;
    if (this.mode === "audio" && !this.keepalive) this.audio.currentTime = s;
    else if (this.mode === "youtube") this.yt?.seekTo(s, true);
  }
  setVolume(v: number, muted: boolean) {
    this.volume = Math.max(0, Math.min(1, v));
    this.muted = muted;
    this.applyVolume();
  }
  setAudioFx(speed: number, linkSpeedPitch: boolean) {
    const rate = Number.isFinite(speed) ? Math.max(0.5, Math.min(2.0, speed)) : 1.0;
    const a = this.audio as HTMLAudioElement & { preservesPitch?: boolean; webkitPreservesPitch?: boolean; mozPreservesPitch?: boolean };
    a.playbackRate = rate;
    const preserve = !linkSpeedPitch;
    if ("preservesPitch" in a) a.preservesPitch = preserve;
    if ("webkitPreservesPitch" in a) a.webkitPreservesPitch = preserve;
    if ("mozPreservesPitch" in a) a.mozPreservesPitch = preserve;
  }
  /** "Stats for nerds": only what a browser tells. Codec, bitrate and output stay unknown. */
  stats(): PlaybackStats | null {
    if (this.mode === "youtube" && this.yt) {
      let buffer: number | null = null;
      try {
        const ahead = (this.yt.getVideoLoadedFraction?.() ?? 0) * this.yt.getDuration() - this.yt.getCurrentTime();
        if (ahead >= 0) buffer = ahead;
      } catch { /* player not ready */ }
      return { player: "embed", stream: { buffer }, output: null };
    }
    const a = this.audio;
    if (this.mode !== "audio" || this.keepalive || !a.src) return null;
    let url: URL | null = null;
    try { url = new URL(a.currentSrc || a.src); } catch { /* not loaded yet */ }
    let buffer = 0;
    for (let i = 0; i < a.buffered.length; i++) {
      if (a.buffered.start(i) <= a.currentTime + 0.1 && a.buffered.end(i) >= a.currentTime) buffer = a.buffered.end(i) - a.currentTime;
    }
    return {
      player: "native",
      stream: { delivery: "network", host: url?.host || null, quality: this.fromServer ? url?.searchParams.get("quality") : null, buffer, stalls: this.stalls },
      output: null,
    };
  }
  stop() {
    this.gen++;
    this.dropAhead();
    this.releaseBackup();
    clearTimeout(this.serverTimer);
    clearTimeout(this.ytResumeTimer);
    this.stopAudio();
    this.stopYouTube();
    this.mode = null;
  }

  private applyVolume() {
    this.audio.volume = this.volume;
    this.audio.muted = this.muted;
    if (this.yt) {
      this.yt.setVolume(Math.round(this.volume * 100));
      if (this.muted) this.yt.mute(); else this.yt.unMute();
    }
  }

  private autoplayBlocked(e: unknown) {
    // Browsers block sound until the visitor clicks once: show "paused".
    if ((e as DOMException)?.name === "NotAllowedError") {
      this.audioWanted = false;
      clearTimeout(this.serverTimer);
      this.hooks.playing(false);
    }
    else if ((e as DOMException)?.name !== "AbortError") this.hooks.error("playback_failed");
  }

  private stopAudio() {
    this.audioWanted = false;
    clearTimeout(this.serverTimer);
    const a = this.audio;
    this.keepalive = false;
    this.loadingAudio = false;
    this.pendingStart = 0;
    a.loop = false;
    if (!a.src) return;
    a.pause();
    a.removeAttribute("src");
    a.load();
  }

  /** No YouTube sound 15 seconds after a play request: play the song from glyph-server instead. */
  private watchYouTubeStart(gen: number) {
    clearTimeout(this.ytBlockTimer);
    this.ytBlockTimer = window.setTimeout(() => {
      if (gen !== this.gen || this.mode !== "youtube" || !this.ytWantedPlaying) return;
      this.fallBackToServer(!this.ytUnlocked);
    }, YT_FALLBACK_MS);
  }

  /** Swap the current YouTube song to glyph-server audio. `blocked`: the browser never let YouTube play, so later songs skip YouTube too. */
  private fallBackToServer(blocked: boolean) {
    const song = this.ytSong;
    if (!song || song.gen !== this.gen || this.mode !== "youtube") return;
    if (!this.hooks.signedIn?.()) {
      // Autoplay may need a tap: show "paused", the play button tries again.
      if (blocked && this.yt) {
        this.ytWantedPlaying = false;
        this.hooks.playing(false);
      } else {
        this.stopYouTube();
        this.hooks.error("embed_unsupported");
      }
      return;
    }
    if (blocked) this.ytBlocked = true;
    let at = 0;
    try { at = this.yt?.getCurrentTime() ?? 0; } catch { /* player not ready */ }
    void this.playFromServer(song.id, true, at > 0 ? at : song.start, this.gen);
  }

  private stopYouTube() {
    this.ytSong = null;
    clearInterval(this.poll);
    clearTimeout(this.ytBlockTimer);
    clearTimeout(this.ytResumeTimer);
    this.ytWantedPlaying = false;
    this.ytAutoResumeUsed = false;
    if (this.yt) { try { this.yt.stopVideo(); } catch { /* player not ready */ } }
    this.showBox(false);
  }

  private showBox(on: boolean) {
    if (!this.box) {
      if (!on) return;
      const b = document.createElement("div");
      b.className = "glyph-embed";
      b.inert = true;
      b.setAttribute("aria-hidden", "true");
      const inner = document.createElement("div");
      b.appendChild(inner);
      document.body.appendChild(b);
      this.box = b;
    }
    this.box.style.display = on ? "block" : "none";
  }

  private youtube(): Promise<YTPlayer> {
    if (this.ytReady) return this.ytReady;
    this.showBox(true);
    const el = this.box!.firstElementChild as HTMLElement;
    this.ytReady = loadYouTubeApi().then((YT) => new Promise<YTPlayer>((resolve) => {
      const p = new YT.Player(el, {
        host: "https://www.youtube-nocookie.com",
        width: "100%", height: "100%",
        playerVars: { playsinline: 1, rel: 0, controls: 1, origin: location.origin },
        events: {
          onReady: () => {
            this.box?.querySelector("iframe")?.setAttribute("title", "YouTube");
            this.yt = p; this.applyVolume(); resolve(p);
          },
          onStateChange: (e: { data: number }) => this.ytState(e.data),
          onError: () => {
            if (this.mode === "youtube" && this.ytWantedPlaying) this.fallBackToServer(false);
          },
        },
      });
    }));
    this.ytReady.catch(() => { this.ytReady = null; });
    return this.ytReady;
  }

  private ytState(s: number) {
    if (this.mode !== "youtube" || !this.yt) return;
    const yt = this.yt;
    const report = () => {
      const d = yt.getDuration();
      if (d > 0 && Number.isFinite(d)) this.knownDuration = d;
      this.hooks.time(yt.getCurrentTime(), d > 0 ? d : null);
    };
    clearInterval(this.poll);
    switch (s) {
      case 1: // playing
        this.ytWantedPlaying = true;
        this.ytAutoResumeUsed = false;
        this.ytUnlocked = true;
        this.ytStarted = true;
        clearTimeout(this.ytBlockTimer);
        report();
        this.poll = window.setInterval(report, 250);
        this.hooks.playing(true);
        break;
      case 2: // paused
        if (
          this.ytWantedPlaying
          && typeof document !== "undefined"
          && document.hidden
          && !this.ytAutoResumeUsed
          && performance.now() - this.hiddenAt < 1500
        ) {
          this.ytAutoResumeUsed = true;
          clearTimeout(this.ytResumeTimer);
          this.ytResumeTimer = window.setTimeout(() => {
            if (this.mode === "youtube" && this.ytWantedPlaying && this.yt) {
              try { this.yt.playVideo(); } catch { /* ignore */ }
            }
          }, 120);
          return;
        }
        // Safari stops a play it did not allow right away: play from glyph-server instead.
        if (this.ytWantedPlaying && !this.ytUnlocked && !document.hidden) { this.fallBackToServer(true); break; }
        this.ytWantedPlaying = false;
        report();
        this.hooks.playing(false);
        break;
      case 3:
        this.hooks.waiting();
        if (this.ytWantedPlaying) this.watchYouTubeStart(this.gen);
        break;
      case 5: // cued (can happen in background tab after loadVideoById)
        if (this.ytWantedPlaying) {
          try { yt.playVideo(); } catch { /* ignore */ }
        }
        break;
      case 0:
        if (!this.ytWantedPlaying || !this.ytStarted) break;
        if (yt.getCurrentTime() + 3 < yt.getDuration()) this.fallBackToServer(false);
        else this.hooks.ended();
        break;
    }
  }
}
