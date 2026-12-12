/** FFT snapshots with media time in ms. Both engines use 32 log bands, 40 Hz to 16 kHz. */
export type Frame = [number, number[]];
export interface AcousticProfile {
  vector: number[];
  vocal: number;
  percussion: number;
  bass: number;
}

const clamp = (x: number) => Math.min(1, Math.max(0, x));

// Find periodic onsets in a 50 Hz envelope. Use media time rather than
// assuming the player or the webview ticks at exactly the requested rate.
function rhythm(onsets: number[]) {
  const mean = onsets.reduce((s, v) => s + v, 0) / onsets.length;
  const x = onsets.map((v) => v - mean);
  function correlation(lag: number) {
    let n = 0, aa = 0, bb = 0;
    for (let i = lag; i < x.length; i++) {
      n += x[i] * x[i - lag];
      aa += x[i] ** 2;
      bb += x[i - lag] ** 2;
    }
    return n / (Math.sqrt(aa * bb) || 1);
  }
  // Check integer BPMs, not just integer sample lags. At 140 BPM a beat
  // lasts 21.43 bins. Rounding that lag favours a false match at 70 BPM.
  // Phase coherence distinguishes a full pulse train from every other beat.
  const peaks = x.map((v, i) => v > 0 && v >= x[i - 1] && v > x[i + 1] ? v : 0);
  const weight = peaks.reduce((sum, p) => sum + p, 0);
  if (!weight) return { pulse: 0, bpm: 0 };
  const correlations = Array.from({ length: 96 }, (_, i) => correlation(i));
  const at = (lag: number) => {
    const n = Math.floor(lag);
    return correlations[n] + (lag - n) * (correlations[n + 1] - correlations[n]);
  };
  let best = 0, tempo = 0;
  for (let bpm = 64; bpm <= 186; bpm++) {
    const step = 2 * Math.PI * bpm / 3000;
    let re = 0, im = 0;
    for (let i = 0; i < peaks.length; i++) {
      if (!peaks[i]) continue;
      re += peaks[i] * Math.cos(i * step);
      im += peaks[i] * Math.sin(i * step);
    }
    const coherence = Math.hypot(re, im) / weight;
    const lag = 3000 / bpm;
    const score = 0.45 * coherence + 0.35 * at(lag) + 0.2 * at(2 * lag);
    if (score > best) { best = score; tempo = bpm; }
  }
  return { pulse: best, bpm: best > 0.18 ? tempo : 0 };
}

export function analyse(frames: Frame[]): AcousticProfile | null {
  if (frames.length < 240) return null;
  let count = 0, total = 0, square = 0, sustained = 0, percussion = 0, bass = 0;
  const bands = Array(16).fill(0) as number[];
  const envelope: number[] = [];
  let previous: number[] | undefined;
  for (const [ms, bytes] of frames) {
    const bin = Math.round((ms - frames[0][0]) / 20);
    if (bin < 0 || bin > 1500 || bytes.length !== 32) continue;
    const spectrum = bytes.map((b) => b / 255);
    let flux = 0, level = 0, low = 0, mid = 0, air = 0;
    for (let i = 0; i < spectrum.length; i++) {
      const v = spectrum[i];
      flux += Math.max(0, v - (previous?.[i] ?? v));
      level += v;
      if (i < 7) low += v;
      else if (i < 23) mid += v;
      else air += v;
    }
    while (envelope.length <= bin) envelope.push(0);
    envelope[bin] = Math.max(envelope[bin], flux);
    previous = spectrum;
    if (level < 0.8) continue;
    for (let i = 0; i < 32; i++) bands[i >> 1] += spectrum[i] * 8 / level;
    level /= 32;
    total += level;
    square += level ** 2;
    // Broad acoustic proxies only. Sustained midrange can also be instrumental.
    if (mid / 16 > 0.25 && mid / 16 > air / 9 * 1.5 && flux < 0.7) sustained++;
    if (flux > 0.55 && air > 0.5) percussion++;
    bass += low / 7;
    count++;
  }
  if (count < 160 || envelope.length < 350) return null;
  const { bpm, pulse } = rhythm(envelope);
  const energy = total / count;
  const dynamics = Math.sqrt(Math.max(0, square / count - energy ** 2));
  const vector = [...bands.map((v) => v / count), energy * 1.8, dynamics * 6, pulse, bpm / 200]
    .map((v) => Math.round(clamp(v) * 1000) / 1000);
  return { vector, vocal: sustained / count, percussion: percussion / count, bass: bass / count };
}

export function acousticScore(a: number[], b: number[]): number {
  let distance = 0;
  for (let i = 0; i < 20; i++) {
    if (i === 19 && (!a[i] || !b[i])) continue;
    distance += (a[i] - b[i]) ** 2 * (i < 16 ? 1 : 0.5);
  }
  return Math.exp(-3 * distance);
}
