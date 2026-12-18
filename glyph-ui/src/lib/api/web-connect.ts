// Account-scoped remote playback for the browser player (/web): mirrors
// glyph-app::account remote playback over /v1/devices/playback/* so users on
// web can see their signed-in PC/phone devices, transfer playback to/from
// them, and control them from the Connect sidebar.
import type { AudioFxWire, BackendEvents, PlayerState, QueueState, Track } from "./types";
import type { DeviceX } from "../connect";
import { t } from "../i18n.svelte";
import {
  server,
  wireTrack,
  type PlaybackCommandWire,
  type PlaybackOutputWire,
  type PlaybackStateWire,
} from "./web-server";

const OUTPUT_GRACE_MS = 20_000;
const OPTIMISTIC_MS = 6_000;
const POSITION_RUN_ON_MS = 40_000;
const POLL_FAILURES = 3;
const MAX_SYNC_UPCOMING = 50;
const VOLUME_COALESCE_MS = 80;

export interface WebConnectHost {
  isSignedIn: () => boolean;
  withToken: <T>(fn: (token: string) => Promise<T>) => Promise<T>;
  getLocalPlayer: () => PlayerState;
  getLocalQueue: () => QueueState;
  isLocalPlaying: () => boolean;
  getUpcoming: (limit: number) => Track[];
  emit: <K extends keyof BackendEvents>(ev: K, p: BackendEvents[K]) => void;
  onApplyCommand: (cmd: PlaybackCommandWire) => Promise<void>;
  onResumeLocal: (track: Track, upcoming: Track[], context: string | null, positionSec: number, playing: boolean) => void;
  pauseLocal: () => void;
}

function isNeutralFx(fx: AudioFxWire | null | undefined): boolean {
  if (!fx) return true;
  return (
    Math.abs(fx.speed - 1.0) <= 0.005 &&
    Math.abs(fx.pitch_st) <= 0.05 &&
    (!fx.reverb_enabled || fx.reverb_mix <= 0.005)
  );
}

function sameFx(a: AudioFxWire | null | undefined, b: AudioFxWire | null | undefined): boolean {
  const na = isNeutralFx(a) ? null : a!;
  const nb = isNeutralFx(b) ? null : b!;
  if (!na && !nb) return true;
  if (!na || !nb) return false;
  return (
    Math.abs(na.speed - nb.speed) <= 0.005 &&
    Math.abs(na.pitch_st - nb.pitch_st) <= 0.05 &&
    na.link_speed_pitch === nb.link_speed_pitch &&
    na.reverb_enabled === nb.reverb_enabled &&
    Math.abs(na.reverb_mix - nb.reverb_mix) <= 0.005
  );
}

export class WebConnectManager {
  private outputs: PlaybackOutputWire[] = [];
  private targetId: string | null = null;
  private transferToId: string | null = null;
  private error: string | null = null;
  private errorAt: string | null = null;
  private playingHint: { playing: boolean; at: number } | null = null;
  private optimisticPos: { ms: number; at: number } | null = null;
  private optimisticVol: { volume: number; at: number } | null = null;
  private optimisticFx: { fx: AudioFxWire | null; at: number } | null = null;
  private stateAt = 0;
  private missingSince: number | null = null;
  private failures = 0;
  private panelOpen = false;
  private seenAck = new Map<string, string | null>();
  private pollTimer: ReturnType<typeof setTimeout> | null = null;
  private polling = false;
  private pollQueued = false;
  private volumeTimer: ReturnType<typeof setTimeout> | null = null;
  private pendingVolume: { target: string; volume: number } | null = null;
  private lastVolumeSentAt = 0;
  private fxTimer: ReturnType<typeof setTimeout> | null = null;
  private pendingFx: { target: string; fx: AudioFxWire } | null = null;
  private lastFxSentAt = 0;
  private ws: WebSocket | null = null;
  private wsReady = false;
  private wsStates = false;
  private wsConnecting = false;
  private wsFailures = 0;
  private wsRetryAt = 0;
  private wsPingTimer: ReturnType<typeof setInterval> | null = null;
  private receiptWaiters = new Map<string, (r: { id: string; done: boolean; error?: string | null }) => void>();

  constructor(private host: WebConnectHost) {}

  isControlling(): boolean {
    return this.targetId !== null;
  }

  devicesJson(): DeviceX[] {
    return this.outputs
      .filter((o) => {
        if (o.device.current) return false;
        const p = o.device.platform.trim().toLowerCase();
        if (p === "wearos") return false;
        if (o.online) return true;
        const svc = (o.device.service ?? "").trim().toLowerCase();
        if (svc && svc !== "music") return false;
        const n = o.device.name.trim().toLowerCase();
        return !n.startsWith("glyph id") && !n.startsWith("glyph browser");
      })
      .map((o) => {
        const p = o.device.platform.trim().toLowerCase();
        const svc = (o.device.service ?? "").trim().toLowerCase();
        const n = o.device.name.trim().toLowerCase();
        const canDownload =
          (!svc || svc === "music") &&
          p !== "wearos" && p !== "web" && p !== "browser" &&
          !n.startsWith("glyph web") && !n.startsWith("glyph id") && !n.startsWith("glyph browser");
        return {
          id: o.device.id,
          name: o.device.name,
          kind: "account" as const,
          active: this.targetId === o.device.id,
          offline: !o.online,
          platform: p,
          can_download: canDownload,
          playing: o.online && o.state.playing,
          track: o.state.track ? `${o.state.track.artist} · ${o.state.track.title}` : null,
          busy: !o.state.available,
          connecting: this.transferToId === o.device.id,
          error: this.errorAt === o.device.id ? this.error : null,
        };
      });
  }

  sync() {
    if (!this.host.isSignedIn()) {
      this.clearTimer();
      this.clearVolumeTimer();
      this.clearFxTimer();
      this.closeLive();
      const had = this.outputs.length > 0 || this.targetId !== null;
      this.outputs = [];
      this.targetId = null;
      this.transferToId = null;
      this.error = null;
      this.errorAt = null;
      this.playingHint = null;
      this.optimisticPos = null;
      this.optimisticVol = null;
      this.optimisticFx = null;
      this.missingSince = null;
      this.failures = 0;
      if (had) {
        this.host.emit("devices", []);
        this.host.emit("player", { ...this.host.getLocalPlayer() });
        this.host.emit("queue", { ...this.host.getLocalQueue() });
      }
      return;
    }
    this.schedulePoll(100);
    this.connectLive();
  }

  setPanelOpen(open: boolean) {
    this.panelOpen = open;
    if (open && this.host.isSignedIn()) {
      this.schedulePoll(0);
    }
  }

  async rescan(): Promise<DeviceX[]> {
    if (this.host.isSignedIn()) {
      await this.pollOnce();
    }
    return this.devicesJson();
  }

  async connect(id: string): Promise<DeviceX[]> {
    if (!this.host.isSignedIn()) return this.devicesJson();
    if (this.transferToId || this.targetId === id) return this.devicesJson();
    const o = this.outputs.find((x) => x.device.id === id);
    if (!o || o.device.current || !o.online || !o.state.available) return this.devicesJson();

    const theirs = o.state.playing && o.state.track != null;
    const localCur = this.host.getLocalPlayer().current;
    const localPlaying = this.host.isLocalPlaying();
    if ((!this.targetId && !localCur) || (theirs && !localPlaying)) {
      this.selectOutput(id);
    } else {
      await this.transferOutput(id);
    }
    return this.devicesJson();
  }

  useLocal(): DeviceX[] {
    if (!this.targetId) return this.devicesJson();
    const id = this.targetId;
    const o = this.outputs.find((x) => x.device.id === id) ?? null;
    const track = o?.state.track ?? null;
    const upcoming = o?.state.upcoming ? [...o.state.upcoming] : [];
    const context = o?.state.context ?? null;
    const posSec = o ? this.outputPositionMs(o) / 1000 : 0;
    const playing = o ? this.effectivePlaying(o) : false;

    void this.fireCommand(id, { action: "stop" });
    this.targetId = null;
    this.missingSince = null;
    this.playingHint = null;
    this.optimisticPos = null;
    this.optimisticVol = null;
    this.optimisticFx = null;
    this.clearVolumeTimer();
    this.clearFxTimer();
    this.error = null;
    this.errorAt = null;
    this.emitDevices();

    if (track) {
      this.host.onResumeLocal(track, upcoming, context, posSec, playing);
    } else {
      this.host.emit("player", { ...this.host.getLocalPlayer() });
      this.host.emit("queue", { ...this.host.getLocalQueue() });
    }
    this.schedulePoll(300);
    return this.devicesJson();
  }

  sendCommand(cmd: PlaybackCommandWire): boolean {
    if (!this.targetId) return false;
    const target = this.targetId;
    const now = Date.now();
    const o = this.outputs.find((x) => x.device.id === target);
    if (cmd.action === "play") this.playingHint = { playing: true, at: now };
    else if (cmd.action === "pause" || cmd.action === "stop") this.playingHint = { playing: false, at: now };
    else if (cmd.action === "seek") this.optimisticPos = { ms: cmd.position_ms, at: now };
    else if (cmd.action === "volume") this.optimisticVol = { volume: cmd.volume, at: now };
    else if (cmd.action === "audio_fx") {
      const fx: AudioFxWire = {
        speed: cmd.speed,
        pitch_st: cmd.pitch_st,
        link_speed_pitch: cmd.link_speed_pitch,
        reverb_enabled: cmd.reverb_enabled,
        reverb_mix: cmd.reverb_mix,
      };
      const opt = isNeutralFx(fx) ? null : fx;
      this.optimisticFx = { fx: opt, at: now };
      if (o) o.state.audio_fx = opt;
    }
    else if (o) {
      if (cmd.action === "shuffle") o.state.shuffle = cmd.on;
      else if (cmd.action === "repeat") o.state.repeat = cmd.mode;
      else if (cmd.action === "queue_clear") {
        o.state.upcoming = [];
        o.state.manual_len = 0;
      } else if (cmd.action === "queue_remove") {
        const up = o.state.upcoming ?? [];
        if (cmd.index >= 0 && cmd.index < up.length) {
          up.splice(cmd.index, 1);
          o.state.upcoming = up;
          if (cmd.index < (o.state.manual_len ?? 0)) {
            o.state.manual_len = Math.max(0, (o.state.manual_len ?? 0) - 1);
          }
        }
      } else if (cmd.action === "queue_move") {
        const up = o.state.upcoming ?? [];
        if (cmd.from >= 0 && cmd.from < up.length && cmd.to >= 0 && cmd.to < up.length && cmd.from !== cmd.to) {
          const [it] = up.splice(cmd.from, 1);
          up.splice(cmd.to, 0, it);
          o.state.upcoming = up;
        }
      } else if (cmd.action === "queue_add") {
        const up = o.state.upcoming ? [...o.state.upcoming] : [];
        const manual = Math.min(o.state.manual_len ?? 0, up.length);
        const at = cmd.next ? 0 : manual;
        up.splice(at, 0, ...cmd.tracks);
        o.state.upcoming = up.slice(0, MAX_SYNC_UPCOMING);
        o.state.manual_len = Math.min(manual + cmd.tracks.length, o.state.upcoming.length);
      }
    }

    this.emitRemotePlayer();
    this.emitRemoteQueue();
    if (cmd.action === "volume") {
      const elapsed = now - this.lastVolumeSentAt;
      if (elapsed < VOLUME_COALESCE_MS) {
        this.pendingVolume = { target, volume: cmd.volume };
        if (this.volumeTimer == null) {
          this.volumeTimer = setTimeout(() => {
            this.volumeTimer = null;
            const pending = this.pendingVolume;
            this.pendingVolume = null;
            if (!pending || this.targetId !== pending.target) return;
            this.lastVolumeSentAt = Date.now();
            this.dispatchControl(pending.target, { action: "volume", volume: pending.volume });
          }, VOLUME_COALESCE_MS - elapsed);
        }
        return true;
      }
      this.clearVolumeTimer();
      this.lastVolumeSentAt = now;
    }
    if (cmd.action === "audio_fx") {
      const fx: AudioFxWire = {
        speed: cmd.speed,
        pitch_st: cmd.pitch_st,
        link_speed_pitch: cmd.link_speed_pitch,
        reverb_enabled: cmd.reverb_enabled,
        reverb_mix: cmd.reverb_mix,
      };
      const elapsed = now - this.lastFxSentAt;
      if (elapsed < VOLUME_COALESCE_MS) {
        this.pendingFx = { target, fx };
        if (this.fxTimer == null) {
          this.fxTimer = setTimeout(() => {
            this.fxTimer = null;
            const pending = this.pendingFx;
            this.pendingFx = null;
            if (!pending || this.targetId !== pending.target) return;
            this.lastFxSentAt = Date.now();
            this.dispatchControl(pending.target, { action: "audio_fx", ...pending.fx });
          }, VOLUME_COALESCE_MS - elapsed);
        }
        return true;
      }
      this.clearFxTimer();
      this.lastFxSentAt = now;
    }
    const wireCmd: PlaybackCommandWire = cmd.action === "queue_add"
      ? { action: "queue_add", tracks: cmd.tracks.map(wireTrack), next: cmd.next }
      : cmd;
    this.dispatchControl(target, wireCmd);
    return true;
  }

  private dispatchControl(target: string, wireCmd: PlaybackCommandWire) {
    const o = this.outputs.find((x) => x.device.id === target);
    if (
      wireCmd.action !== "transfer"
      && this.wsReady
      && this.ws?.readyState === WebSocket.OPEN
      && o?.online
      && o.state.available
      && o.state.live_commands
    ) {
      try {
        this.ws.send(JSON.stringify({ t: "send", target, command: wireCmd }));
        return;
      } catch { /* fall back to HTTP */ }
    }
    void this.fireCommand(target, wireCmd).then(() => {
      if (!this.isLiveHealthy()) this.schedulePoll(350);
    });
  }

  remoteUpcomingIndex(uiIndex: number): number | null {
    if (!this.targetId) return null;
    const o = this.outputs.find((x) => x.device.id === this.targetId);
    if (!o) return null;
    const first = o.state.track ? 1 : 0;
    const idx = uiIndex - first;
    const up = o.state.upcoming ?? [];
    return idx >= 0 && idx < up.length ? idx : null;
  }

  transferTracks(tracks: Track[], index: number): boolean {
    if (!this.targetId) return false;
    const target = this.targetId;
    const list = tracks.slice(index, index + 100);
    if (!list.length) return false;
    void this.fireCommand(target, {
      action: "transfer",
      tracks: list.map(wireTrack),
      index: 0,
      position_ms: 0,
      playing: true,
    }).then(() => {
      this.schedulePoll(350);
    });
    return true;
  }

  remoteVolume(): number | null {
    if (!this.targetId) return null;
    if (this.optimisticVol && Date.now() - this.optimisticVol.at < OPTIMISTIC_MS) {
      return this.optimisticVol.volume;
    }
    const o = this.outputs.find((x) => x.device.id === this.targetId);
    return o ? o.state.volume : null;
  }

  private clearTimer() {
    if (this.pollTimer != null) {
      clearTimeout(this.pollTimer);
      this.pollTimer = null;
    }
  }

  private clearVolumeTimer() {
    if (this.volumeTimer != null) {
      clearTimeout(this.volumeTimer);
      this.volumeTimer = null;
    }
    this.pendingVolume = null;
  }

  private clearFxTimer() {
    if (this.fxTimer != null) {
      clearTimeout(this.fxTimer);
      this.fxTimer = null;
    }
    this.pendingFx = null;
  }

  private isLiveHealthy(): boolean {
    return this.ws?.readyState === WebSocket.OPEN && (this.wsReady || this.wsStates);
  }

  private closeLive() {
    if (this.wsPingTimer != null) {
      clearInterval(this.wsPingTimer);
      this.wsPingTimer = null;
    }
    const ws = this.ws;
    this.ws = null;
    this.wsReady = false;
    this.wsStates = false;
    this.wsConnecting = false;
    if (ws) {
      try { ws.close(1000); } catch { /* ignore */ }
    }
  }

  private connectLive() {
    if (!this.host.isSignedIn() || typeof WebSocket === "undefined") return;
    if (this.ws || this.wsConnecting || Date.now() < this.wsRetryAt) return;
    this.wsConnecting = true;
    void this.host
      .withToken((token) => server.playbackLiveTicket(token))
      .then(({ ticket }) => {
        if (!this.host.isSignedIn() || !ticket) {
          this.wsConnecting = false;
          return;
        }
        const ws = new WebSocket(server.playbackLiveUrl(ticket));
        this.ws = ws;
        ws.onopen = () => {
          if (this.ws !== ws) return;
          this.wsConnecting = false;
          this.wsFailures = 0;
          this.wsRetryAt = 0;
          this.reportLiveState();
          this.wsPingTimer = setInterval(() => {
            if (this.ws === ws && ws.readyState === WebSocket.OPEN) {
              try { ws.send("ping"); } catch { /* ignore */ }
            }
          }, 45_000);
        };
        ws.onmessage = (ev) => {
          if (this.ws !== ws || typeof ev.data !== "string" || ev.data === "pong") return;
          try {
            const msg = JSON.parse(ev.data) as Record<string, unknown>;
            this.onLiveMessage(msg);
          } catch { /* ignore non-JSON */ }
        };
        const onDrop = () => {
          if (this.ws !== ws) return;
          this.closeLive();
          this.wsFailures++;
          const backoff = this.wsFailures === 1 ? 3_000 : this.wsFailures === 2 ? 8_000 : 15_000;
          this.wsRetryAt = Date.now() + backoff;
          if (this.host.isSignedIn()) this.schedulePoll(1_000);
        };
        ws.onclose = onDrop;
        ws.onerror = onDrop;
      })
      .catch(() => {
        this.wsConnecting = false;
        this.wsFailures++;
        const backoff = this.wsFailures === 1 ? 5_000 : 15_000;
        this.wsRetryAt = Date.now() + backoff;
      });
  }

  reportLiveState() {
    if (this.ws?.readyState !== WebSocket.OPEN || !this.host.isSignedIn()) return;
    try {
      this.ws.send(JSON.stringify({ t: "report", state: this.ownState() }));
    } catch { /* ignore */ }
  }

  private onLiveMessage(msg: Record<string, unknown>) {
    const t = msg.t;
    if (t === "ready") {
      this.wsReady = true;
      return;
    }
    if (t === "state") {
      this.wsStates = true;
      const devId = msg.device as string | undefined;
      const state = msg.state as PlaybackStateWire | undefined;
      if (!devId || !state) return;
      const o = this.outputs.find((x) => x.device.id === devId);
      if (!o) {
        this.schedulePoll(0);
        return;
      }
      if (o.device.current) return;
      o.online = true;
      o.state = state;
      this.stateAt = Date.now();
      if (this.targetId === devId) {
        this.missingSince = null;
        if (this.playingHint && this.playingHint.playing === state.playing) this.playingHint = null;
        if (this.optimisticPos && Math.abs(this.optimisticPos.ms - state.position_ms) < 2500) this.optimisticPos = null;
        if (this.optimisticVol && Math.abs(this.optimisticVol.volume - state.volume) < 0.02) this.optimisticVol = null;
        if (this.optimisticFx && sameFx(this.optimisticFx.fx, state.audio_fx)) this.optimisticFx = null;
        this.emitRemotePlayer();
        this.emitRemoteQueue();
      }
      this.emitDevices();
      return;
    }
    if (t === "command") {
      const cmd = msg.command as PlaybackCommandWire | undefined;
      if (cmd && !this.targetId) {
        void this.host.onApplyCommand(cmd).then(() => this.reportLiveState());
      }
      return;
    }
    if (t === "receipt") {
      const rc = msg.receipt as { id: string; done: boolean; error?: string | null } | undefined;
      if (rc?.id) {
        const waiter = this.receiptWaiters.get(rc.id);
        if (waiter) {
          this.receiptWaiters.delete(rc.id);
          waiter(rc);
        }
      }
      return;
    }
    if (t === "wake" || t === "gone") {
      this.schedulePoll(0);
    }
  }

  private nextIntervalMs(): number {
    if (this.transferToId) return 2_000;
    if (this.isLiveHealthy()) return 30_000;
    if (this.panelOpen || this.targetId) return 2_000;
    const hasPeers = this.outputs.some((o) => !o.device.current);
    if (!hasPeers && this.stateAt > 0) return 30_000;
    if (this.host.isLocalPlaying()) return 5_000;
    return 15_000;
  }

  private schedulePoll(delayMs = this.nextIntervalMs()) {
    if (!this.host.isSignedIn()) return;
    this.clearTimer();
    this.pollTimer = setTimeout(() => {
      this.pollTimer = null;
      void this.pollOnce();
    }, delayMs);
  }

  private ownState(): PlaybackStateWire {
    const controlling = this.targetId !== null;
    const p = this.host.getLocalPlayer();
    const q = this.host.getLocalQueue();
    const playing = !controlling && (p.status === "playing" || p.status === "loading");
    const upcoming = controlling ? [] : this.host.getUpcoming(MAX_SYNC_UPCOMING).map(wireTrack);
    return {
      acknowledgements: true,
      live_commands: true,
      track: controlling ? null : (p.current ? wireTrack(p.current) : null),
      playing,
      position_ms: controlling ? 0 : Math.max(0, Math.round((p.position || 0) * 1000)),
      duration_ms: controlling ? null : (p.duration != null ? Math.round(p.duration * 1000) : null),
      volume: Math.max(0, Math.min(1, p.volume ?? 0.8)),
      available: !controlling,
      upcoming,
      manual_len: controlling ? 0 : Math.min(q.user ?? 0, upcoming.length),
      context: controlling ? null : (q.context ?? null),
      shuffle: controlling ? false : Boolean(p.shuffle),
      repeat: controlling ? "off" : (p.repeat ?? "off"),
      audio_fx: controlling || isNeutralFx(p.audio_fx) ? null : p.audio_fx!,
    };
  }

  private effectivePlaying(o: PlaybackOutputWire): boolean {
    if (this.playingHint && Date.now() - this.playingHint.at < OPTIMISTIC_MS) {
      return this.playingHint.playing;
    }
    return o.state.playing;
  }

  private outputPositionMs(o: PlaybackOutputWire): number {
    if (this.optimisticPos && Date.now() - this.optimisticPos.at < OPTIMISTIC_MS) {
      return this.optimisticPos.ms;
    }
    const playing = this.effectivePlaying(o);
    const fx = this.optimisticFx && Date.now() - this.optimisticFx.at < OPTIMISTIC_MS ? this.optimisticFx.fx : (o.state.audio_fx ?? null);
    const speed = fx ? Math.max(0.5, Math.min(2.0, fx.speed)) : 1.0;
    const elapsed = playing && this.stateAt > 0 ? Math.min(POSITION_RUN_ON_MS, Math.max(0, Date.now() - this.stateAt)) * speed : 0;
    const raw = (o.state.position_ms ?? 0) + elapsed;
    return o.state.duration_ms != null ? Math.min(raw, o.state.duration_ms) : raw;
  }

  remotePlayerDto(): Partial<PlayerState> | null {
    if (!this.targetId) return null;
    const o = this.outputs.find((x) => x.device.id === this.targetId);
    if (!o) return null;
    const playing = this.effectivePlaying(o);
    const vol = this.remoteVolume() ?? o.state.volume;
    const rep = o.state.repeat === "all" || o.state.repeat === "one" ? o.state.repeat : "off";
    return {
      status: playing ? "playing" : "paused",
      current: o.state.track,
      position: this.outputPositionMs(o) / 1000,
      duration: o.state.duration_ms != null ? o.state.duration_ms / 1000 : null,
      volume: vol,
      muted: vol <= 0.001,
      shuffle: Boolean(o.state.shuffle),
      repeat: rep,
      source: o.state.track?.source ?? null,
      preview: false,
      error: this.error,
      audio_fx: this.optimisticFx && Date.now() - this.optimisticFx.at < OPTIMISTIC_MS ? this.optimisticFx.fx : (o.state.audio_fx ?? null),
    };
  }

  remoteQueueDto(): QueueState | null {
    if (!this.targetId) return null;
    const o = this.outputs.find((x) => x.device.id === this.targetId);
    if (!o) return null;
    const up = o.state.upcoming ?? [];
    const items = o.state.track ? [o.state.track, ...up] : [...up];
    return {
      items,
      index: o.state.track ? 0 : null,
      user: Math.min(o.state.manual_len ?? 0, up.length),
      context: o.state.context ?? null,
    };
  }

  private emitDevices() {
    this.host.emit("devices", this.devicesJson());
  }

  private emitRemotePlayer() {
    const dto = this.remotePlayerDto();
    if (dto) this.host.emit("player", dto);
  }

  private emitRemoteQueue() {
    const dto = this.remoteQueueDto();
    if (dto) this.host.emit("queue", dto);
  }

  private selectOutput(id: string) {
    const o = this.outputs.find((x) => x.device.id === id);
    if (!o || o.device.current || !o.online || !o.state.available) return;
    this.targetId = id;
    this.error = null;
    this.errorAt = null;
    this.missingSince = null;
    this.playingHint = null;
    this.optimisticPos = null;
    this.optimisticVol = null;
    this.optimisticFx = null;
    this.clearVolumeTimer();
    this.clearFxTimer();
    this.host.pauseLocal();
    this.emitRemotePlayer();
    this.emitRemoteQueue();
    this.emitDevices();
    this.schedulePoll(200);
  }

  private async transferOutput(id: string) {
    const o = this.outputs.find((x) => x.device.id === id);
    if (!o) return;
    const previous = this.targetId;
    let tracks: Track[] = [];
    let positionMs = 0;
    let playing = false;

    if (previous) {
      const prevOut = this.outputs.find((x) => x.device.id === previous);
      if (prevOut?.state.track) {
        tracks = [prevOut.state.track, ...(prevOut.state.upcoming ?? []).slice(0, 99)];
        positionMs = Math.round(this.outputPositionMs(prevOut));
        playing = this.effectivePlaying(prevOut);
      }
    } else {
      const lp = this.host.getLocalPlayer();
      if (lp.current) {
        tracks = [lp.current, ...this.host.getUpcoming(99)];
        positionMs = Math.max(0, Math.round((lp.position || 0) * 1000));
        playing = this.host.isLocalPlaying();
      }
    }

    if (!tracks.length) {
      this.selectOutput(id);
      return;
    }

    this.transferToId = id;
    this.error = null;
    this.errorAt = null;
    this.emitDevices();

    try {
      const confirm = Boolean(o.state.acknowledgements);
      await this.host.withToken(async (token) => {
        const res = await server.playbackCommand(
          token,
          {
            target: id,
            command: {
              action: "transfer",
              tracks: tracks.map(wireTrack),
              index: 0,
              position_ms: positionMs,
              playing,
            },
          },
          confirm,
        );
        if (confirm && res?.id) {
          const rid = res.id;
          let wsReceipt: { id: string; done: boolean; error?: string | null } | null = null;
          const wsWait = new Promise<{ id: string; done: boolean; error?: string | null }>((resolve) => {
            this.receiptWaiters.set(rid, (r) => { wsReceipt = r; resolve(r); });
          });
          try {
            const deadline = Date.now() + 18_000;
            while (Date.now() < deadline) {
              const rc = wsReceipt ?? await Promise.race([
                wsWait,
                new Promise<null>((r) => setTimeout(() => r(null), 400)),
              ]);
              const resolved = rc ?? await server.playbackReceipt(token, rid).catch(() => null);
              if (resolved?.done) {
                if (resolved.error) throw new Error(resolved.error);
                return;
              }
            }
            throw new Error("Transfer confirmation timed out");
          } finally {
            this.receiptWaiters.delete(rid);
          }
        }
      });

      this.transferToId = null;
      if (previous && previous !== id) {
        void this.fireCommand(previous, { action: "stop" });
      }
      // Ensure target shows online/available in local cache before selecting
      o.online = true;
      o.state.available = true;
      o.state.track = tracks[0];
      o.state.playing = playing;
      o.state.position_ms = positionMs;
      this.stateAt = Date.now();
      this.selectOutput(id);
    } catch (e) {
      this.transferToId = null;
      this.error = String((e as Error)?.message ?? e);
      this.errorAt = id;
      this.emitDevices();
    }
  }

  private async fireCommand(target: string, cmd: PlaybackCommandWire) {
    try {
      await this.host.withToken((token) =>
        server.playbackCommand(token, { target, command: cmd }, false),
      );
    } catch (e) {
      if (this.targetId === target) {
        this.playingHint = null;
        this.error = String((e as Error)?.message ?? e);
        this.errorAt = target;
        this.emitRemotePlayer();
        this.emitDevices();
      }
    }
  }

  private async ack(id: string, error: string | null) {
    this.seenAck.set(id, error);
    if (this.seenAck.size > 64) {
      const first = this.seenAck.keys().next().value;
      if (first !== undefined) this.seenAck.delete(first);
    }
    try {
      await this.host.withToken((token) =>
        server.playbackAck(token, { id, done: true, error }),
      );
    } catch { /* best-effort ack */ }
  }

  private async pollOnce() {
    if (!this.host.isSignedIn()) return;
    if (this.polling) {
      this.pollQueued = true;
      return;
    }
    this.polling = true;
    try {
      this.connectLive();
      const poll = await this.host.withToken((token) =>
        server.playbackPoll(token, this.ownState()),
      );
      if (!this.host.isSignedIn()) return;

      if (this.failures >= POLL_FAILURES) {
        this.error = null;
      }
      this.failures = 0;

      const devices = poll.devices ?? [];
      if (this.targetId) {
        const nextOut = devices.find((o) => o.device.id === this.targetId);
        const oldOut = this.outputs.find((o) => o.device.id === this.targetId);
        if (nextOut && !nextOut.online && oldOut) {
          nextOut.state = oldOut.state;
        }
      }
      this.outputs = devices;
      this.stateAt = Date.now();

      if (this.targetId) {
        const cur = devices.find((o) => o.device.id === this.targetId);
        if (cur && cur.online) {
          this.missingSince = null;
          if (this.playingHint && this.playingHint.playing === cur.state.playing) {
            this.playingHint = null;
          }
          if (this.optimisticPos && Math.abs(this.optimisticPos.ms - cur.state.position_ms) < 2500) {
            this.optimisticPos = null;
          }
          if (this.optimisticVol && Math.abs(this.optimisticVol.volume - cur.state.volume) < 0.02) {
            this.optimisticVol = null;
          }
          if (this.optimisticFx && sameFx(this.optimisticFx.fx, cur.state.audio_fx)) {
            this.optimisticFx = null;
          }
          this.emitRemotePlayer();
          this.emitRemoteQueue();
        } else {
          this.missingSince ??= Date.now();
          if (!cur || Date.now() - this.missingSince > OUTPUT_GRACE_MS) {
            this.targetId = null;
            this.missingSince = null;
            this.playingHint = null;
            this.optimisticPos = null;
            this.optimisticVol = null;
            this.optimisticFx = null;
            this.clearVolumeTimer();
            this.clearFxTimer();
            this.error = t("connect.account.offline");
            this.errorAt = null;
            this.host.emit("player", { ...this.host.getLocalPlayer(), error: this.error });
            this.host.emit("queue", { ...this.host.getLocalQueue() });
          }
        }
      }

      this.emitDevices();

      const commands = poll.commands ?? [];
      for (const cmd of commands) {
        if (!this.targetId) {
          await this.host.onApplyCommand(cmd);
        }
      }
      const deliveries = poll.deliveries ?? [];
      for (const d of deliveries) {
        if (this.seenAck.has(d.id)) {
          await this.ack(d.id, this.seenAck.get(d.id) ?? null);
          continue;
        }
        if (this.targetId) {
          await this.ack(d.id, "Currently controlling another device");
          continue;
        }
        let err: string | null = null;
        try {
          await this.host.onApplyCommand(d.command);
        } catch (e) {
          err = String((e as Error)?.message ?? e);
        }
        await this.ack(d.id, err);
      }
    } catch (e) {
      this.failures++;
      if (this.failures >= POLL_FAILURES) {
        this.error = String((e as Error)?.message ?? e);
        this.errorAt = null;
        this.outputs = [];
        this.emitDevices();
      }
    } finally {
      this.polling = false;
      if (this.pollQueued) {
        this.pollQueued = false;
        this.schedulePoll(100);
      } else {
        this.schedulePoll();
      }
    }
  }
}
