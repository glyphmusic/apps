import type { BackendEvents, PlayerState, ProviderId, Track } from "./types";
import { trackKey } from "./types";
import type { Handler } from "./web";
import { server } from "./web-server";
import { direct } from "./web-tracks";

interface PreviewHost {
  priority(): ProviderId[];
  player(): PlayerState;
  pause(): void;
  start(track: Track, play: boolean): Promise<void>;
  emit<K extends "wrong_song_preview" | "toast">(event: K, value: BackendEvents[K]): void;
}

/** Alternative matches have their own preview player, separate from the queue. */
export function webPreviewHandlers(host: PreviewHost): Record<string, Handler> {
  let previewAudio: HTMLAudioElement | null = null;
  let previewKey: string | null = null;
  let previewDuration = 0;
  const previewUrlCache = new Map<string, string>();

  function stopWrongSongPreview() {
    if (previewAudio) {
      previewAudio.pause();
      previewAudio.src = "";
      previewAudio = null;
    }
    previewKey = null;
    previewDuration = 0;
    host.emit("wrong_song_preview", { key: null, status: "stopped", position: 0, duration: 0, error: null });
  }

  return {
    wrong_song_alternatives: async (a) => {
      const track = a.track as Track;
      const query = (a.query as string | null) ?? null;
      return server.matchAlternatives(track, query, host.priority());
    },
    wrong_song_preview: async (a) => {
      const track = a.track as Track;
      const previewUrl = (a.preview_url as string | null) ?? null;
      stopWrongSongPreview();
      if (host.player().status === "playing") host.pause();
      const k = `${track.source}:${track.id}`;
      const fallbackDur = (track.duration_ms ?? 0) / 1000;
      previewKey = k;
      previewDuration = fallbackDur;
      host.emit("wrong_song_preview", { key: k, status: "loading", position: 0, duration: fallbackDur, error: null });
      let url = previewUrlCache.get(k) ?? previewUrl;
      if (!url) {
        try {
          const res = await server.resolve(track, [track.source]);
          const src = direct(res.source);
          if (src && (src.kind === "stream" || src.kind === "preview")) url = src.url;
        } catch { /* handled below */ }
      }
      if (previewKey !== k) return;
      if (!url) {
        host.emit("wrong_song_preview", { key: k, status: "error", position: 0, duration: fallbackDur, error: "Preview unavailable in browser for this source" });
        return;
      }
      if (previewUrlCache.size >= 48) previewUrlCache.clear();
      previewUrlCache.set(k, url);
      const audio = new Audio(url);
      audio.preload = "auto";
      audio.volume = host.player().muted ? 0 : host.player().volume;
      previewAudio = audio;
      const currentDur = () => (Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : fallbackDur);
      audio.onloadedmetadata = () => {
        if (previewAudio !== audio) return;
        previewDuration = currentDur();
        host.emit("wrong_song_preview", { key: k, status: audio.paused ? "loading" : "playing", position: audio.currentTime || 0, duration: previewDuration, error: null });
      };
      audio.ontimeupdate = () => {
        if (previewAudio !== audio) return;
        const dur = currentDur();
        previewDuration = dur;
        host.emit("wrong_song_preview", { key: k, status: "playing", position: audio.currentTime || 0, duration: dur, error: null });
      };
      audio.onended = () => {
        if (previewAudio === audio) stopWrongSongPreview();
      };
      audio.onerror = () => {
        if (previewAudio === audio) host.emit("wrong_song_preview", { key: k, status: "error", position: 0, duration: fallbackDur, error: "Preview failed to load" });
      };
      await audio.play().catch(() => {
        if (previewAudio === audio) host.emit("wrong_song_preview", { key: k, status: "error", position: 0, duration: fallbackDur, error: "Playback blocked" });
      });
    },
    wrong_song_preview_stop: () => stopWrongSongPreview(),
    wrong_song_preview_seek: (a) => {
      const audio = previewAudio;
      const k = previewKey;
      const pos = Number(a.position ?? 0);
      if (!audio || !k || !Number.isFinite(pos)) return;
      const dur = Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : previewDuration;
      const clamped = dur > 0 ? Math.min(dur, Math.max(0, pos)) : Math.max(0, pos);
      try { audio.currentTime = clamped; } catch { /* ignore while unbuffered */ }
      host.emit("wrong_song_preview", { key: k, status: audio.paused ? "paused" : "playing", position: clamped, duration: dur, error: null });
    },
    wrong_song_select: async (a) => {
      stopWrongSongPreview();
      const original = a.original as Track;
      const chosen = a.chosen as Track;
      const wrongProvider = (a.wrong_provider as ProviderId | null) ?? null;
      const wrongId = (a.wrong_id as string | null) ?? null;
      const report = await server.reportWrongMatch(original, chosen, wrongProvider, wrongId).catch(() => ({
        recorded: false, promoted: false, votes: 0, threshold: 3,
      }));
      const current = host.player().current;
      if (current && trackKey(current) === trackKey(original)) {
        void host.start({ ...original, source: chosen.source, id: chosen.id }, true);
      }
      host.emit("toast", {
        text: "",
        key: report.promoted ? "toast.wrong_song_promoted" : "toast.wrong_song_saved",
        sub: original.title,
        kind: "ok",
      });
      return report;
    },
  };
}
