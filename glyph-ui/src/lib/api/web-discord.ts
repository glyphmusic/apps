// Direct Discord Gateway Rich Presence client for the web player.
// Connects from the browser to wss://gateway.discord.gg/?v=10&encoding=json
// using a user token stored locally in the browser or synced end-to-end
// encrypted through the user's Glyph account.
import { svc } from "../service";
import type { Track } from "./types";

export const DISCORD_APP_ID = "1561796441783935017";
const GATEWAY_URL = "wss://gateway.discord.gg/?v=10&encoding=json";
const TOKEN_KEY = "glyph-discord-token";
const MAX_TEXT = 128;
const MAX_URL = 512;

export interface WebDiscordGatewayStatus {
  state: "disconnected" | "connecting" | "connected" | "auth_failed";
  username: string | null;
  error: string | null;
}

export function cleanDiscordToken(raw: string): string | null {
  const s = raw.trim().replace(/^["']+|["']+$/g, "").trim();
  if (!s || s.length > 512 || /[\x00-\x1f\x7f]/.test(s)) return null;
  return s;
}

export function loadWebDiscordToken(): string | null {
  try {
    const raw = localStorage.getItem(TOKEN_KEY);
    return raw ? cleanDiscordToken(raw) : null;
  } catch {
    return null;
  }
}

export function saveWebDiscordToken(raw: string): string | null {
  const tok = cleanDiscordToken(raw);
  if (!tok) return null;
  try {
    localStorage.setItem(TOKEN_KEY, tok);
  } catch {
    // ignore storage errors
  }
  return tok;
}

export function clearWebDiscordToken(): void {
  try {
    localStorage.removeItem(TOKEN_KEY);
  } catch {
    // ignore
  }
}

function clip(s: string): string {
  const chars = Array.from(s);
  return chars.length <= MAX_TEXT ? s : `${chars.slice(0, MAX_TEXT - 1).join("")}…`;
}

function listenUrl(track: Track): string {
  const artist = track.artist.trim();
  const title = track.title.trim();
  const query = artist && title ? `${artist} ${title}` : artist || title;
  if (!query) return svc("/web/");
  const url = `${svc("/web/search?q=")}${encodeURIComponent(query)}`;
  return url.length <= MAX_URL ? url : svc("/web/");
}

function buildActivity(clientId: string, track: Track, playing: boolean, positionSec: number) {
  const album = track.album?.trim();
  const state = album ? `${track.artist} · ${album}` : track.artist;
  const act: Record<string, any> = {
    name: "Glyph",
    application_id: clientId,
    type: 2,
    details: clip(track.title),
    state: clip(state),
    buttons: ["Listen on Glyph", "Download Glyph"],
    metadata: { button_urls: [listenUrl(track), svc("/download")] },
  };
  if (playing) {
    const durMs = track.duration_ms && track.duration_ms > 0 ? track.duration_ms : null;
    const posMs = Math.max(0, Math.round(positionSec * 1000));
    const clamped = durMs ? Math.min(posMs, durMs) : posMs;
    const start = Math.max(0, Date.now() - clamped);
    const ts: Record<string, number> = { start };
    if (durMs) ts.end = start + durMs;
    act.timestamps = ts;
  }
  return act;
}

export class WebDiscordGateway {
  private ws: WebSocket | null = null;
  private hbTimer: ReturnType<typeof setInterval> | null = null;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private seq: number | null = null;
  private ready = false;
  private backoffMs = 3000;
  private clientId = DISCORD_APP_ID;
  private token = "";
  private active = false;
  private now: { track: Track | null; playing: boolean; positionSec: number; capturedAt: number } | null = null;
  private lastSentKey = "";
  private status: WebDiscordGatewayStatus = { state: "disconnected", username: null, error: null };
  private onStatus: (s: WebDiscordGatewayStatus) => void;

  constructor(onStatus: (s: WebDiscordGatewayStatus) => void) {
    this.onStatus = onStatus;
  }

  getStatus(): WebDiscordGatewayStatus {
    return { ...this.status };
  }

  private setStatus(state: WebDiscordGatewayStatus["state"], username?: string | null, error?: string | null) {
    const next: WebDiscordGatewayStatus = {
      state,
      username: username !== undefined ? username : state === "connected" ? this.status.username : null,
      error: error ?? null,
    };
    if (
      next.state === this.status.state &&
      next.username === this.status.username &&
      next.error === this.status.error
    ) {
      return;
    }
    this.status = next;
    this.onStatus(this.getStatus());
  }

  start(clientId: string, token: string) {
    const cid = clientId.trim() || DISCORD_APP_ID;
    if (this.active && this.clientId === cid && this.token === token) return;
    this.stop();
    this.clientId = cid;
    this.token = token;
    this.active = true;
    this.backoffMs = 3000;
    this.connect();
  }

  stop() {
    this.active = false;
    this.clearTimers();
    if (this.ws) {
      try {
        if (this.ready && this.ws.readyState === WebSocket.OPEN) {
          this.ws.send(JSON.stringify({ op: 3, d: { since: 0, activities: [], status: "online", afk: false } }));
        }
        this.ws.close(1000);
      } catch {
        // ignore
      }
      this.ws = null;
    }
    this.ready = false;
    this.seq = null;
    this.lastSentKey = "";
    this.setStatus("disconnected", null, null);
  }

  set(track: Track | null, playing: boolean, positionSec: number) {
    this.now = { track, playing, positionSec, capturedAt: Date.now() };
    const step = Math.floor(Math.max(0, positionSec) / 15);
    const key = `${track ? `${track.source}:${track.id}` : ""}|${playing ? 1 : 0}|${step}`;
    if (key === this.lastSentKey) return;
    this.lastSentKey = key;
    if (this.ready) this.pushPresence();
  }

  private clearTimers() {
    if (this.hbTimer) { clearInterval(this.hbTimer); this.hbTimer = null; }
    if (this.reconnectTimer) { clearTimeout(this.reconnectTimer); this.reconnectTimer = null; }
  }

  private connect() {
    if (!this.active) return;
    this.clearTimers();
    this.ready = false;
    this.seq = null;
    this.setStatus("connecting", null, null);

    let ws: WebSocket;
    try {
      ws = new WebSocket(GATEWAY_URL);
    } catch (e) {
      this.setStatus("disconnected", null, String(e));
      this.scheduleReconnect();
      return;
    }
    this.ws = ws;

    ws.onmessage = (ev) => {
      if (this.ws !== ws || typeof ev.data !== "string") return;
      let msg: any;
      try { msg = JSON.parse(ev.data); } catch { return; }
      if (typeof msg.s === "number") this.seq = msg.s;
      switch (msg.op) {
        case 10: {
          const interval = Math.max(5000, Math.min(120000, Number(msg.d?.heartbeat_interval) || 41250));
          if (this.hbTimer) clearInterval(this.hbTimer);
          this.hbTimer = setInterval(() => this.sendJson({ op: 1, d: this.seq }), interval);
          this.sendJson({
            op: 2,
            d: {
              token: this.token,
              intents: 0,
              properties: { os: "Web", browser: "Glyph Web", device: "Glyph Web" },
              presence: { status: "online", since: 0, activities: [], afk: false },
            },
          });
          break;
        }
        case 1:
          this.sendJson({ op: 1, d: this.seq });
          break;
        case 0:
          if (msg.t === "READY") {
            this.ready = true;
            this.backoffMs = 3000;
            const user = (msg.d?.user?.global_name || msg.d?.user?.username || null) as string | null;
            this.setStatus("connected", user, null);
            this.pushPresence();
          }
          break;
        case 7:
        case 9:
          try { ws.close(); } catch { /* ignore */ }
          break;
      }
    };

    ws.onerror = () => {
      // onclose handles reconnect
    };

    ws.onclose = (ev) => {
      if (this.ws !== ws) return;
      this.ws = null;
      this.ready = false;
      this.clearTimers();
      if (!this.active) return;
      if (ev.code === 4004) {
        this.setStatus("auth_failed", null, "Authentication failed");
        return;
      }
      this.setStatus("disconnected", null, null);
      this.scheduleReconnect();
    };
  }

  private scheduleReconnect() {
    if (!this.active || this.reconnectTimer) return;
    const delay = this.backoffMs;
    this.backoffMs = Math.min(30000, this.backoffMs * 2);
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      this.connect();
    }, delay);
  }

  private sendJson(payload: unknown) {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) {
      try { this.ws.send(JSON.stringify(payload)); } catch { /* ignore */ }
    }
  }

  private pushPresence() {
    if (!this.ready) return;
    const n = this.now;
    const activities = n?.track
      ? [
          buildActivity(
            this.clientId,
            n.track,
            n.playing,
            n.playing ? n.positionSec + (Date.now() - n.capturedAt) / 1000 : n.positionSec,
          ),
        ]
      : [];
    this.sendJson({
      op: 3,
      d: { since: 0, activities, status: "online", afk: false },
    });
  }
}
