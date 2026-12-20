import { backend } from "../api/backend";

function base64(bytes: Uint8Array) {
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(text);
}

/** Shared by drag and drop and mobile file choosers. Desktop's native
 * picker passes the file straight to the decoder without making a copy. */
export async function stageFile(file: File, job: number, signal: AbortSignal, progress: (fraction: number) => void) {
  if (file.size > 2 ** 31) throw "size";
  if (!file.size) throw "media";
  const step = 1024 * 1024;
  for (let i = 0; i < file.size; i += step) {
    const bytes = new Uint8Array(await file.slice(i, i + step).arrayBuffer());
    signal.throwIfAborted();
    await backend().call("identify_file_chunk", { job, first: i === 0, chunk: base64(bytes) });
    signal.throwIfAborted();
    progress((i + bytes.length) / file.size);
  }
}

/** Record only the selected audio track. Never pass video to MediaRecorder. */
export async function capture(system: boolean, signal: AbortSignal, progress: (fraction: number) => void) {
  const stream = await (system
    ? navigator.mediaDevices.getDisplayMedia({ video: true, audio: true })
    : navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: false, noiseSuppression: false } }));
  const stop = () => stream.getTracks().forEach(track => track.stop());
  try {
    signal.throwIfAborted();
    const [audio] = stream.getAudioTracks();
    if (!audio) throw "capture";
    const recorder = new MediaRecorder(new MediaStream([audio]));
    const pieces: Blob[] = [];
    recorder.ondataavailable = e => pieces.push(e.data);
    await new Promise<void>((resolve, reject) => {
      const finish = () => { if (recorder.state === "recording") recorder.stop(); };
      recorder.start();
      const started = performance.now();
      const tick = window.setInterval(() => progress(Math.min(1, (performance.now() - started) / 12000)), 200);
      const timer = window.setTimeout(finish, 12000);
      signal.addEventListener("abort", finish, { once: true });
      const cleanup = () => {
        clearTimeout(timer);
        clearInterval(tick);
        signal.removeEventListener("abort", finish);
      };
      recorder.onstop = () => { cleanup(); resolve(); };
      recorder.onerror = () => { cleanup(); reject("capture"); };
    });
    stop();
    signal.throwIfAborted();
    const ctx = new OfflineAudioContext(1, 12 * 16000, 16000);
    const decoded = await ctx.decodeAudioData(await new Blob(pieces).arrayBuffer());
    const samples = new Int16Array(Math.min(decoded.length, 12 * 16000));
    for (let c = 0; c < decoded.numberOfChannels; c++) {
      const channel = decoded.getChannelData(c);
      for (let i = 0; i < samples.length; i++) {
        samples[i] += Math.round(Math.max(-1, Math.min(1, channel[i])) * 32767 / decoded.numberOfChannels);
      }
    }
    return base64(new Uint8Array(samples.buffer));
  } finally { stop(); }
}
