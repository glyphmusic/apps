import type { Frame } from "../acoustics";

// Read a copy of the media stream. Never reroute playback or request microphone access.
let element: HTMLAudioElement | null = null;
export function setSoundElement(audio: HTMLAudioElement) { element = audio; }

export function webFrames(push: (frame: Frame) => void): () => void {
  const audio = element as (HTMLAudioElement & { captureStream?(): MediaStream }) | null;
  if (!audio?.captureStream || audio.paused) return () => {};
  let ctx: AudioContext | undefined;
  let timer = 0;
  let stream: MediaStream | undefined;
  function stop() {
    window.clearInterval(timer);
    stream?.getTracks().forEach((t) => t.stop());
    void ctx?.close().catch(() => {});
  }
  try {
    stream = audio.captureStream();
    ctx = new AudioContext();
    const fft = ctx.createAnalyser();
    ctx.createMediaStreamSource(stream).connect(fft);
    fft.fftSize = 2048;
    fft.minDecibels = -60;
    fft.maxDecibels = 0;
    fft.smoothingTimeConstant = 0.35;
    const bins = new Uint8Array(fft.frequencyBinCount);
    const rate = ctx.sampleRate;
    const edges = Array.from({ length: 33 }, (_, i) =>
      Math.max(1, Math.floor(40 * Math.pow(Math.min(16000, rate * 0.475) / 40, i / 32) * 2048 / rate)));
    const src = audio.currentSrc;
    timer = window.setInterval(() => {
      if (audio.paused || audio.currentSrc !== src) return;
      fft.getByteFrequencyData(bins);
      const bands = edges.slice(0, 32).map((lo, i) => Math.max(...bins.subarray(lo, Math.max(lo + 1, edges[i + 1]))));
      push([Math.round(audio.currentTime * 1000), bands]);
    }, 20);
  } catch { stop(); } // Protected streams and embeds have no readable audio.
  return stop;
}
