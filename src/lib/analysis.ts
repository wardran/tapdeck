import { CLIP_RAMP } from './palette';
import { breathe, clamp } from './util';

/** Loudness changes and tone over time, one value per hop. */
export interface Analysis {
  hop: number;
  /** How strongly a new sound starts at each hop. */
  onset: Float32Array;
  /** The same for deep sounds only: kicks and bass. */
  lowOnset: Float32Array;
  /** The same for sounds that are mid and high at once: snares and claps. */
  snapOnset: Float32Array;
  low: Float32Array;
  high: Float32Array;
}

const HOP = 256;

export async function analyse(buffer: AudioBuffer): Promise<Analysis> {
  const rate = buffer.sampleRate;
  const left = buffer.getChannelData(0);
  const right = buffer.numberOfChannels > 1 ? buffer.getChannelData(1) : left;
  const frames = Math.floor(buffer.length / HOP);
  const low = new Float32Array(frames);
  const mid = new Float32Array(frames);
  const high = new Float32Array(frames);
  const kLow = 1 - Math.exp((-2 * Math.PI * 180) / rate);
  const kHigh = 1 - Math.exp((-2 * Math.PI * 3500) / rate);
  let l1 = 0;
  let h1 = 0;
  for (let f = 0; f < frames; f++) {
    if (f % 6000 === 5999) await breathe();
    let eL = 0;
    let eM = 0;
    let eH = 0;
    for (let i = f * HOP, end = i + HOP; i < end; i++) {
      const x = (left[i] + right[i]) * 0.5;
      l1 += kLow * (x - l1);
      h1 += kHigh * (x - h1);
      const m = h1 - l1;
      const h = x - h1;
      eL += l1 * l1;
      eM += m * m;
      eH += h * h;
    }
    low[f] = eL / HOP;
    mid[f] = eM / HOP;
    high[f] = eH / HOP;
  }

  // Rise in level per band, on a log scale so quiet sections count too.
  const onset = new Float32Array(frames);
  const lowOnset = new Float32Array(frames);
  const snapOnset = new Float32Array(frames);
  const level = (v: number) => Math.log(1 + 2000 * v);
  for (let f = 2; f < frames; f++) {
    const [l, m, h] = [low, mid, high].map((band) => Math.max(0, level(band[f]) - level(band[f - 2])));
    onset[f] = l + m + h;
    lowOnset[f] = l;
    snapOnset[f] = Math.min(m, h);
  }
  return { hop: HOP / rate, onset, lowOnset, snapOnset, low, high };
}

export interface Tempo {
  bpm: number;
  offset: number;
}

// What usually falls on each sixteenth of a bar: kick, snare, anything at all.
const ANY = [0.5, -0.3, 0.1, -0.2, 0.35, -0.3, 0.1, -0.2, 0.45, -0.3, 0.1, -0.2, 0.35, -0.3, 0.1, -0.2];
const GROOVES = [
  // Snare on beats 2 and 4
  [
    [1, -0.2, 0, -0.1, 0.1, -0.2, 0, 0, 0.3, -0.2, 0.1, -0.1, 0.1, -0.2, 0, -0.1],
    [-0.5, -0.2, -0.2, 0, 1, -0.2, -0.2, 0, -0.5, -0.2, -0.2, 0, 1, -0.2, -0.2, 0],
    ANY,
  ],
  // Half time, snare on beat 3
  [
    [1, -0.2, 0, 0, 0, -0.2, 0.2, 0, -0.3, -0.2, 0.2, 0, 0, -0.2, 0, -0.1],
    [-0.5, -0.2, -0.2, 0, -0.1, -0.2, -0.2, 0, 1.7, -0.2, -0.2, 0, -0.1, -0.2, -0.2, 0],
    ANY,
  ],
];

/**
 * Finds the beat in three steps: candidate tempos from how the song repeats,
 * the one whose sixteenth-note grid catches the most hits, then where the bar
 * starts, judged by where kicks and snares usually fall.
 */
export async function detectTempo({ hop, onset, lowOnset, snapOnset }: Analysis): Promise<Tempo> {
  const n = onset.length;
  const fallback = { bpm: 120, offset: 0 };
  if (n * hop < 4) return fallback;
  const hits = smoothed(onset);
  const kicks = smoothed(lowOnset);
  const snaps = smoothed(snapOnset);
  let total = 0;
  for (let i = 0; i < n; i++) total += hits[i];
  if (total <= 0) return fallback;
  const mean = total / n;

  // How well the song lines up with itself, moved by one beat, for each tempo.
  const likeness = (bpm: number) => {
    let score = 0;
    for (const [mult, weight] of [[1, 1], [2, 0.7], [4, 0.9]]) {
      const lag = ((60 / bpm) * mult) / hop;
      const whole = Math.floor(lag);
      const part = lag - whole;
      let sum = 0;
      for (let i = 0; i + whole + 1 < n; i += 2) {
        sum += (hits[i] - mean) * (hits[i + whole] * (1 - part) + hits[i + whole + 1] * part - mean);
      }
      score += (weight * sum) / Math.max(1, n - whole);
    }
    return score;
  };
  const tempos: number[] = [];
  const scores: number[] = [];
  for (let bpm = 65; bpm <= 185; bpm += 0.5) {
    tempos.push(bpm);
    scores.push(likeness(bpm));
  }
  await breathe();
  const peaks = tempos
    .map((bpm, i) => ({ bpm, score: scores[i] }))
    .filter((_, i) => scores[i] >= (scores[i - 1] ?? -Infinity) && scores[i] >= (scores[i + 1] ?? -Infinity))
    .sort((a, b) => b.score - a.score)
    .slice(0, 5);
  const candidates = new Set<number>();
  for (const { bpm } of peaks) {
    for (const ratio of [1, 0.75, 4 / 3, 0.5, 2, 2 / 3, 1.5]) {
      const v = bpm * ratio;
      if (v >= 65 && v <= 185) candidates.add(Math.round(v * 2) / 2);
    }
  }

  /** Average hit strength on a grid of sixteenths, at its best starting point. */
  const fit = (bpm: number) => {
    const step = 15 / bpm / hop;
    const phases = Math.ceil(step);
    let top = { score: -Infinity, phase: 0 };
    for (let p = 0; p < phases; p++) {
      let sum = 0;
      let count = 0;
      for (let at = p; at < n - 1; at += step) {
        const i = Math.floor(at);
        sum += hits[i] + (hits[i + 1] - hits[i]) * (at - i);
        count++;
      }
      if (sum / count > top.score) top = { score: sum / count, phase: p };
    }
    return top;
  };
  /** Climbs to the exact tempo near a guess. Long songs need two decimals. */
  const refine = (guess: number, steps: [number, number][]) => {
    let best = { bpm: guess, ...fit(guess) };
    for (const [span, step] of steps) {
      const centre = best.bpm;
      for (let bpm = centre - span; bpm <= centre + span + 1e-6; bpm += step) {
        const r = fit(bpm);
        if (r.score > best.score) best = { bpm, ...r };
      }
    }
    return best;
  };

  let best = { bpm: 120, phase: 0, score: 0, value: -Infinity };
  for (const guess of candidates) {
    const r = refine(guess, [[0.6, 0.06]]);
    // Share of all hits caught within 25 ms of the grid, less what luck would catch.
    const step = 15 / r.bpm / hop;
    const reach = 0.025 / hop;
    let caught = 0;
    for (let i = 0; i < n; i++) {
      const off = (((i - r.phase) % step) + step) % step;
      if (Math.min(off, step - off) <= reach) caught += hits[i];
    }
    const luck = Math.min(1, (2 * reach) / step);
    const grid = (caught / total - luck) / (1 - luck);
    // A song also repeats every beat and bar, not just every sixteenth.
    const like = Math.max(0, likeness(r.bpm)) / Math.max(1e-9, peaks[0].score);
    const familiar = Math.exp(-0.5 * (Math.log2(r.bpm / 122) / 0.55) ** 2);
    const value = (grid + 0.35 * like) * familiar;
    if (value > best.value) best = { ...r, value };
    await breathe();
  }
  let fine = { ...best, ...refine(best.bpm, [[0.08, 0.01]]) };
  // Most produced music sits on a whole number.
  const whole = Math.round(fine.bpm);
  const round = fit(whole);
  if (Math.abs(whole - fine.bpm) < 0.06 || round.score > fine.score * 0.97) fine = { ...fine, bpm: whole, ...round };

  // Average bar, in sixteenths, then the rotation that looks most like a drum pattern.
  const step = 15 / fine.bpm / hop;
  const sums = [kicks, snaps, hits].map((from) => {
    const v = new Float64Array(16);
    for (let k = 0; fine.phase + k * step < n - 1; k++) v[k % 16] += from[Math.round(fine.phase + k * step)];
    const lowest = Math.min(...v);
    const reach = Math.max(...v) - lowest || 1;
    return v.map((x) => (x - lowest) / reach);
  });
  let turn = { score: -Infinity, by: 0 };
  for (const groove of GROOVES) {
    for (let by = 0; by < 16; by++) {
      let score = 0;
      groove.forEach((weights, g) => {
        for (let k = 0; k < 16; k++) score += weights[k] * sums[g][(k + by) % 16];
      });
      if (score > turn.score) turn = { score, by };
    }
  }
  // The rise peaks just after the hit itself, so step back to the attack.
  const bar = 240 / fine.bpm;
  const start = (fine.phase + turn.by * step) * hop - 0.005;
  const offset = ((start % bar) + bar) % bar;
  return { bpm: Math.round(fine.bpm * 100) / 100, offset: bar - offset < 0.03 ? 0 : offset };
}

/** One stretch of a song, for finding its own tempo. */
export function part(a: Analysis, from: number, to: number): Analysis {
  const [i, j] = [Math.floor(from / a.hop), Math.ceil(to / a.hop)];
  const cut = (v: Float32Array) => v.subarray(i, j);
  return { hop: a.hop, onset: cut(a.onset), lowOnset: cut(a.lowOnset), snapOnset: cut(a.snapOnset), low: cut(a.low), high: cut(a.high) };
}

/** Moves bar 1 off any silence at the start, to the first bar with sound in it. */
export function skipSilence(a: Analysis, t: Tempo): Tempo {
  let peak = 0;
  for (let i = 0; i < a.low.length; i++) peak = Math.max(peak, a.low[i] + a.high[i]);
  let i = 0;
  while (i < a.low.length && a.low[i] + a.high[i] < peak * 0.0005) i++;
  const bar = 240 / t.bpm;
  const bars = Math.floor((i * a.hop - t.offset) / bar + 0.15);
  return { ...t, offset: t.offset + Math.max(0, bars) * bar };
}

function smoothed(v: Float32Array): Float32Array {
  const out = new Float32Array(v.length);
  for (let i = 2; i < v.length - 2; i++) out[i] = (v[i - 2] + 2 * v[i - 1] + 3 * v[i] + 2 * v[i + 1] + v[i + 2]) / 9;
  return out;
}

function tone(a: Analysis, start: number, end: number): number {
  let lo = 1e-7;
  let hi = 1e-7;
  const last = Math.min(a.low.length, Math.ceil(end / a.hop));
  for (let i = Math.floor(start / a.hop); i < last; i++) {
    lo += a.low[i];
    hi += a.high[i];
  }
  return Math.log(hi / lo);
}

const scales = new WeakMap<Analysis, number[]>();

/**
 * Colours a clip by how it sounds next to the rest of the song: deep ones warm,
 * bright ones cool. `beside` is the colour of the clip before it, which is avoided.
 */
export function colorOf(a: Analysis | undefined, start: number, end: number, beside = -1): number {
  let at = 0;
  if (a) {
    let scale = scales.get(a);
    if (!scale) {
      const total = a.low.length * a.hop;
      scale = Array.from({ length: 200 }, (_, i) => tone(a, (i / 200) * total, (i / 200) * total + 0.4)).sort((x, y) => x - y);
      scales.set(a, scale);
    }
    const t = tone(a, start, end);
    at = clamp(Math.floor((scale.filter((v) => v < t).length / scale.length) * CLIP_RAMP.length), 0, CLIP_RAMP.length - 1);
  }
  if (CLIP_RAMP[at] === beside) at = (at + 1) % CLIP_RAMP.length;
  return CLIP_RAMP[at];
}

/** Lowest and highest sample per block, for drawing. */
export interface Peaks {
  block: number;
  min: Float32Array;
  max: Float32Array;
}

export async function makePeaks(buffer: AudioBuffer): Promise<Peaks> {
  const block = 128;
  const n = Math.ceil(buffer.length / block);
  const min = new Float32Array(n);
  const max = new Float32Array(n);
  const data = buffer.getChannelData(0);
  for (let b = 0; b < n; b++) {
    if (b % 40000 === 39999) await breathe();
    let lo = 0;
    let hi = 0;
    const end = Math.min(data.length, (b + 1) * block);
    for (let i = b * block; i < end; i++) {
      const v = data[i];
      if (v < lo) lo = v;
      else if (v > hi) hi = v;
    }
    min[b] = lo;
    max[b] = hi;
  }
  return { block, min, max };
}
