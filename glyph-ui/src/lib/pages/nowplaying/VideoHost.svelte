<script lang="ts">
  // Persistent media engine for Music Video mode. Mounted once at the app root
  // so <video> and optional dual-stream <audio> stay alive and keep playing
  // when the mobile NowPlayingSheet is minimized to the MiniBar or when
  // desktop navigates away from Now Playing.
  //
  // When VideoPlayer.svelte is mounted, it attaches its viewport slot and
  // `hostEl` (wrapping <video>) moves synchronously into that slot without
  // tearing down the stream; when VideoPlayer unmounts, `hostEl` parks back in
  // the invisible root container and playback continues uninterrupted.
  import { onDestroy, untrack } from "svelte";
  import { app } from "../../state.svelte";
  import { animateUi } from "../../ui.svelte";
  import { activity } from "../../window-activity.svelte";
  import { t } from "../../i18n.svelte";
  import { videoState } from "./video-state.svelte";
  import { applySink, canPickSink, sinkIdFor } from "./audio-sink";

  let parkEl: HTMLDivElement | undefined = $state();
  let hostEl: HTMLDivElement | undefined = $state();
  let videoEl: HTMLVideoElement | undefined = $state();
  let audioEl: HTMLAudioElement | undefined = $state();

  let activeSlot: HTMLElement | null = null;
  let pendingRestore: { pos: number; resume: boolean } | null = null;
  let resumeOnFallback = false;
  let autoRetriedFor = "";
  let lastStreamId = "";
  let lastStreamKey = "";
  let wasActive = false;
  let reparenting = false;
  let releasing = false;
  let destroyed = false;

  const cur = $derived(app.player.current);
  const active = $derived(app.videoMode && !!cur);
  const qualities = $derived(videoState.qualities);
  const srcUrl = $derived(videoState.srcUrl);
  const audioUrl = $derived(videoState.audioUrl);
  const isDemo = $derived(videoState.isDemo);
  const sel = $derived(videoState.selected);

  function moveHost(target: HTMLElement) {
    if (!hostEl || hostEl.parentElement === target) return;
    const v = videoEl;
    const a = audioEl;
    const wasPlaying =
      videoState.playing &&
      ((!!v && !v.paused && !v.ended) || (!!a && !a.paused && !a.ended));
    reparenting = true;
    target.appendChild(hostEl);
    if (wasPlaying && v) {
      if (a && audioUrl && !a.paused && Math.abs(v.currentTime - a.currentTime) > 0.15) {
        v.currentTime = a.currentTime;
      }
      if (v.paused) void v.play().catch(() => {});
    }
    queueMicrotask(() => {
      if (wasPlaying && v && !destroyed && videoState.playing) {
        if (a && audioUrl && !a.paused && Math.abs(v.currentTime - a.currentTime) > 0.15) {
          v.currentTime = a.currentTime;
        }
        if (v.paused) void v.play().catch(() => {});
      }
      reparenting = false;
    });
  }

  function attachViewport(slot: HTMLElement) {
    activeSlot = slot;
    if (hostEl) moveHost(slot);
  }

  function detachViewport(slot: HTMLElement) {
    if (activeSlot !== slot) return;
    activeSlot = null;
    if (parkEl && hostEl) moveHost(parkEl);
  }

  // If a viewport was registered before `hostEl` bound, attach it now.
  $effect(() => {
    if (hostEl && activeSlot && hostEl.parentElement !== activeSlot) {
      moveHost(activeSlot);
    }
  });

  function releaseMedia(el: HTMLMediaElement | undefined) {
    if (!el) return;
    const prev = releasing;
    releasing = true;
    try {
      el.pause();
      el.removeAttribute("src");
      el.load();
    } finally {
      releasing = prev;
    }
  }

  const unregisterController = videoState.registerController({
    pause: () => pausePlayback(),
    play: () => { void startPlayback(); },
    togglePlay: () => togglePlay(),
    seek: (sec) => seekSeconds(sec),
    retry: () => retry(),
    attachViewport,
    detachViewport,
  });

  app.videoPlayback = {
    get playing() {
      return videoState.playing;
    },
    get loading() {
      return videoState.loading || videoState.resolving || videoState.buffering;
    },
    get position() {
      return videoState.position;
    },
    get duration() {
      return videoState.duration;
    },
    togglePlay: () => togglePlay(),
    seek: (sec: number) => seekSeconds(sec),
    restart: () => restartPlayback(),
  };

  // Clear video mode automatically when playback has no current track.
  $effect(() => {
    if (!cur && app.videoMode) {
      app.videoMode = false;
    }
  });

  // Track persistent video-mode activation and clean teardown when explicitly left.
  $effect(() => {
    const nowActive = active;
    untrack(() => {
      if (nowActive && !wasActive) {
        wasActive = true;
        videoState.setActive(true);
      } else if (!nowActive && wasActive) {
        wasActive = false;
        releaseMedia(videoEl);
        releaseMedia(audioEl);
        lastStreamKey = "";
        pendingRestore = null;
        if (parkEl && hostEl && hostEl.parentElement !== parkEl) {
          parkEl.appendChild(hostEl);
        }
        videoState.leave(!!app.player.current);
        videoState.setActive(false);
      }
    });
  });

  // Search & resolve videos whenever active and the current track changes
  // (works both when fullscreen player is open and when minimized).
  $effect(() => {
    if (!active || !cur) return;
    const track = cur;
    untrack(() => {
      videoState.setActive(true);
      void videoState.ensureForTrack(track);
    });
  });

  // Clear per-stream fallback failures whenever a new video is resolved.
  $effect(() => {
    const id = videoState.stream?.id ?? "";
    untrack(() => {
      if (id !== lastStreamId) {
        lastStreamId = id;
        videoState.failedUrls = [];
      }
    });
  });

  // Load or switch stream / quality on the persistent <video>/<audio> elements.
  $effect(() => {
    const isActive = active;
    const streamId = videoState.stream?.id ?? "";
    const url = srcUrl;
    const aUrl = audioUrl;
    const demo = isDemo;
    const v = videoEl;
    const a = audioEl;

    untrack(() => {
      if (!isActive || !url) {
        lastStreamKey = "";
        pendingRestore = null;
        videoState.buffering = false;
        if (!isActive) return;
        videoState.playing = false;
        videoState.position = 0;
        videoState.duration = 0;
        if (v) v.pause();
        if (a) a.pause();
        videoState.notifyVideoPaused();
        return;
      }

      // Wait until the real <video> element is actually mounted before consuming
      // the stream transition so metadata & autoplay hooks can never be missed.
      if (!demo && !v) return;

      const key = `${streamId}|${url}|${aUrl ?? ""}`;
      if (key === lastStreamKey) return;
      const sameVideo = !!streamId && lastStreamKey.startsWith(`${streamId}|`);
      const keepPos = sameVideo ? videoState.position : 0;
      const shouldResume = sameVideo ? (videoState.playing || resumeOnFallback) : true;
      resumeOnFallback = false;
      lastStreamKey = key;
      videoState.mediaError = null;

      if (demo) {
        pendingRestore = null;
        const total = (videoState.stream?.duration_ms ?? sel?.duration_ms ?? 228_000) / 1000;
        videoState.duration = total;
        videoState.position = sameVideo ? keepPos : Math.min(total * 0.18, 42);
        videoState.buffering = false;
        videoState.playing = shouldResume;
        if (shouldResume) videoState.notifyVideoPlaying();
        return;
      }

      // Real <video> element load & optional quality-switch position restore.
      pendingRestore = { pos: keepPos, resume: shouldResume };
      videoState.buffering = true;
      videoState.playing = false;
      if (!sameVideo) {
        videoState.position = 0;
        videoState.duration = (videoState.stream?.duration_ms ?? sel?.duration_ms ?? 0) / 1000;
      }
      if (v) {
        v.volume = videoState.muted ? 0 : videoState.volume;
        v.muted = !!aUrl || videoState.muted;
        if (a) {
          a.volume = videoState.muted ? 0 : videoState.volume;
          a.muted = videoState.muted;
        }
        if (v.currentSrc === url && v.readyState >= 1) {
          onVideoLoadedMetadata();
        } else {
          v.load();
          a?.load();
        }
      }
    });
  });

  // Always pause & release detached <video>/<audio> elements when switching between
  // dual-stream HD and muxed qualities or when leaving video mode.
  $effect(() => {
    const el = videoEl;
    return () => releaseMedia(el);
  });
  $effect(() => {
    const el = audioEl;
    return () => releaseMedia(el);
  });

  // Sync volume & mute to real media elements.
  $effect(() => {
    const muted = videoState.muted;
    const vol = videoState.volume;
    const demo = isDemo;
    const v = videoEl;
    const a = audioEl;
    if (demo) return;
    if (a) {
      a.volume = muted ? 0 : vol;
      a.muted = muted;
      if (v) v.muted = true;
    } else if (v) {
      v.volume = muted ? 0 : vol;
      v.muted = muted;
    }
  });

  // Play video sound on the same output the user picked for songs (#96).
  $effect(() => {
    const dev = app.platform === "android" || app.platform === "web" ? null : (app.config?.audio.output_device ?? null);
    const v = videoEl;
    const a = audioEl;
    if (isDemo || (!v && !a) || !canPickSink()) return;
    let stale = false;
    void sinkIdFor(dev).then((id) => {
      if (!stale) void applySink([v, a], id);
    });
    return () => { stale = true; };
  });

  // The host keeps time even when the demo canvas is minimized.
  $effect(() => {
    if (!active || !isDemo || !videoState.playing) return;
    let last = performance.now();
    const advance = () => {
      const now = performance.now();
      const dt = (now - last) / 1000;
      last = now;
      if (videoState.playing && videoState.duration > 0) {
        videoState.position = (videoState.position + dt) % videoState.duration;
      }
    };
    if (!activity.hidden) return animateUi(advance);
    // Browsers suspend animation frames in a hidden window.
    const timer = window.setInterval(advance, 250);
    return () => clearInterval(timer);
  });

  function onVideoLoadedMetadata() {
    if (destroyed) return;
    const v = videoEl;
    if (!v || isDemo) return;
    // Reject streams without a video track (e.g., audio-only MP4 returned by an outdated server).
    if (v.videoWidth === 0 && v.videoHeight === 0) {
      onVideoError();
      return;
    }
    const dur =
      Number.isFinite(v.duration) && v.duration > 0
        ? v.duration
        : (videoState.stream?.duration_ms ?? sel?.duration_ms ?? 0) / 1000;
    videoState.duration = dur;
    const restore = pendingRestore;
    pendingRestore = null;
    if (restore && restore.pos > 0 && restore.pos < dur) {
      v.currentTime = restore.pos;
      if (audioEl && audioUrl) audioEl.currentTime = restore.pos;
    }
    videoState.buffering = false;
    if (restore?.resume) {
      void startPlayback();
    }
  }

  function onVideoCanPlay() {
    if (destroyed) return;
    const v = videoEl;
    if (!v || isDemo) return;
    if (v.videoWidth === 0 && v.videoHeight === 0) return;
    if (Number.isFinite(v.duration) && v.duration > 0) videoState.duration = v.duration;
    videoState.buffering = false;
  }

  async function startPlayback() {
    if (destroyed || !active) return;
    if (isDemo) {
      videoState.playing = true;
      videoState.notifyVideoPlaying();
      return;
    }
    const v = videoEl;
    if (!v) return;
    videoState.mediaError = null;
    try {
      await v.play();
      if (destroyed || !active) {
        v.pause();
        return;
      }
      if (audioEl && audioUrl) {
        audioEl.currentTime = v.currentTime;
        try {
          await audioEl.play();
        } catch {
          // Browser autoplay policy blocked unmuted audio: pause video cleanly
          // so one click starts both video and audio together instead of silent video.
          v.pause();
          videoState.playing = false;
          videoState.notifyVideoPaused();
          return;
        }
      }
      if (destroyed || !active) {
        v.pause();
        audioEl?.pause();
        return;
      }
      videoState.playing = true;
      videoState.notifyVideoPlaying();
    } catch {
      videoState.playing = false;
      videoState.notifyVideoPaused();
    }
  }

  function pausePlayback() {
    videoState.playing = false;
    videoState.notifyVideoPaused();
    if (!isDemo) {
      videoEl?.pause();
      audioEl?.pause();
    }
  }

  function togglePlay() {
    if (videoState.playing) pausePlayback();
    else void startPlayback();
  }

  function seekSeconds(sec: number) {
    const dur = videoState.duration;
    if (!dur) return;
    const target = Math.max(0, Math.min(dur, sec));
    videoState.position = target;
    if (!isDemo && videoEl) {
      videoEl.currentTime = target;
      if (audioEl && audioUrl) audioEl.currentTime = target;
    }
  }

  function restartPlayback() {
    seekSeconds(0);
    if (videoState.playing) {
      videoState.notifyVideoPlaying();
    } else {
      void startPlayback();
    }
  }

  function onVideoTimeUpdate() {
    if (destroyed) return;
    const v = videoEl;
    if (!v || isDemo) return;
    videoState.position = v.currentTime || 0;
    if (Number.isFinite(v.duration) && v.duration > 0) videoState.duration = v.duration;
    // Keep adaptive HD audio stream tightly locked to video clock.
    if (audioEl && audioUrl && !v.paused) {
      if (Math.abs(audioEl.currentTime - v.currentTime) > 0.22) {
        audioEl.currentTime = v.currentTime;
      }
      if (audioEl.paused && audioEl.readyState >= 2) {
        void audioEl.play().catch(() => {});
      }
    }
  }

  function onAudioTimeUpdate() {
    if (destroyed || !audioEl || isDemo) return;
    if (!activeSlot && videoEl?.paused && !audioEl.paused && videoState.playing) {
      videoState.position = audioEl.currentTime || 0;
      if (Number.isFinite(audioEl.duration) && audioEl.duration > 0 && videoState.duration <= 0) {
        videoState.duration = audioEl.duration;
      }
    }
  }

  function onVideoWaiting() {
    if (destroyed) return;
    videoState.buffering = true;
    if (audioEl && audioUrl) audioEl.pause();
  }

  function onVideoPlaying() {
    if (destroyed) return;
    videoState.buffering = false;
    videoState.playing = true;
    videoState.notifyVideoPlaying();
    if (audioEl && audioUrl && audioEl.paused) {
      audioEl.currentTime = videoEl?.currentTime ?? 0;
      void audioEl.play().catch(() => {});
    }
  }

  function onVideoPause() {
    if (destroyed || releasing || reparenting || !videoEl?.isConnected) return;
    // While minimized in dual-stream HD, some mobile WebViews pause muted hidden
    // <video> frames while keeping <audio> running; preserve background audio.
    if (!activeSlot && audioEl && audioUrl && !audioEl.paused && videoState.playing) {
      return;
    }
    videoState.playing = false;
    audioEl?.pause();
    videoState.notifyVideoPaused();
  }

  function onMediaEnded() {
    if (destroyed || releasing) return;
    if (app.player.repeat === "one") {
      seekSeconds(0);
      void startPlayback();
      return;
    }
    if (app.upNext.length > 0 || app.player.repeat === "all") {
      void app.next();
      return;
    }
    videoState.playing = false;
    videoEl?.pause();
    audioEl?.pause();
    videoState.notifyVideoPaused();
  }

  function onVideoEnded() {
    if (destroyed || releasing || !videoEl?.isConnected) return;
    onMediaEnded();
  }

  function onAudioEnded() {
    if (destroyed || releasing || !audioEl?.isConnected || !audioUrl || isDemo) return;
    if (!activeSlot && videoEl?.paused) {
      onMediaEnded();
    }
  }

  function onAudioError() {
    if (destroyed || releasing || !audioEl?.isConnected || !audioUrl || isDemo) return;
    onVideoError();
  }

  function onVideoError() {
    if (destroyed || releasing || !videoEl?.isConnected) return;
    const wantsResume = videoState.playing || !!pendingRestore?.resume;
    videoState.buffering = false;
    videoState.playing = false;
    pendingRestore = null;
    videoEl?.pause();
    audioEl?.pause();
    videoState.notifyVideoPaused();
    // Mark current quality URL as failed for this stream and try the next untried quality.
    if (srcUrl && !videoState.failedUrls.includes(srcUrl)) {
      const nextFailed = [...videoState.failedUrls, srcUrl];
      if (qualities.some((q) => !nextFailed.includes(q.url))) {
        resumeOnFallback = wantsResume;
        videoState.failedUrls = nextFailed;
        return;
      }
      videoState.failedUrls = nextFailed;
    }
    // Stream links expire (or the first try hit a hiccup): resolve fresh links
    // once, silently, before showing the error card.
    const streamId = videoState.stream?.id ?? "";
    if (sel && streamId && autoRetriedFor !== streamId) {
      autoRetriedFor = streamId;
      resumeOnFallback = wantsResume;
      lastStreamKey = "";
      void videoState.resolve(sel);
      return;
    }
    videoState.mediaError = t("video.error.sub");
  }

  function retry() {
    videoState.mediaError = null;
    videoState.failedUrls = [];
    lastStreamKey = "";
    if (sel) void videoState.resolve(sel);
  }

  onDestroy(() => {
    destroyed = true;
    unregisterController();
    app.videoPlayback = null;
    releaseMedia(videoEl);
    releaseMedia(audioEl);
    if (parkEl && hostEl && hostEl.parentElement !== parkEl) {
      parkEl.appendChild(hostEl);
    }
  });
</script>

<div class="video-park" aria-hidden="true" bind:this={parkEl}>
  <div class="vmedia-host" bind:this={hostEl}>
    {#if active && srcUrl && !isDemo}
      <!-- svelte-ignore a11y_media_has_caption -->
      <video
        class="media"
        bind:this={videoEl}
        src={srcUrl}
        muted={!!audioUrl || videoState.muted}
        playsinline
        preload="auto"
        onloadedmetadata={onVideoLoadedMetadata}
        oncanplay={onVideoCanPlay}
        ontimeupdate={onVideoTimeUpdate}
        onwaiting={onVideoWaiting}
        onplaying={onVideoPlaying}
        onpause={onVideoPause}
        onended={onVideoEnded}
        onerror={onVideoError}
      ></video>
    {/if}
  </div>
  {#if active && srcUrl && !isDemo && audioUrl}
    <audio
      bind:this={audioEl}
      src={audioUrl}
      preload="auto"
      ontimeupdate={onAudioTimeUpdate}
      onended={onAudioEnded}
      onerror={onAudioError}
    ></audio>
  {/if}
</div>

<style>
  .video-park {
    position: fixed;
    left: 0;
    top: 0;
    width: 2px;
    height: 2px;
    opacity: 0;
    pointer-events: none;
    overflow: hidden;
    z-index: -1;
  }
  .vmedia-host {
    width: 100%;
    height: 100%;
  }
  .media {
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
    background: #050506;
  }
</style>
