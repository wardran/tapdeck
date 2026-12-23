import { clamp } from '../util';

/** The parts a song comes apart into, in the order they are shown. Together they add up to the song. */
export const STEMS = ['vocals', 'drums', 'bass', 'other'] as const;
export type StemId = (typeof STEMS)[number];

export const N = 4096;
const HOP = 1024;
const BINS = N / 2 + 1;

/** Radix-2 transform, in place. One stereo frame fits in one call: left as real, right as imaginary. */
export class Fft {
  private rev = new Uint32Array(N);
  private cos = new Float64Array(N / 2);
  private sin = new Float64Array(N / 2);
  constructor() {
    const bits = Math.log2(N);
    for (let i = 0; i < N; i++) {
      let r = 0;
      for (let b = 0; b < bits; b++) r |= ((i >> b) & 1) << (bits - 1 - b);
      this.rev[i] = r;
    }
    for (let i = 0; i < N / 2; i++) {
      this.cos[i] = Math.cos((2 * Math.PI * i) / N);
      this.sin[i] = Math.sin((2 * Math.PI * i) / N);
    }
  }
  run(re: Float64Array, im: Float64Array) {
    const { rev, cos, sin } = this;
    for (let i = 0; i < N; i++) {
      const j = rev[i];
      if (j > i) {
        let t = re[i]; re[i] = re[j]; re[j] = t;
        t = im[i]; im[i] = im[j]; im[j] = t;
      }
    }
    for (let size = 2; size <= N; size *= 2) {
      const half = size / 2;
      const stride = N / size;
      for (let from = 0; from < N; from += size) {
        for (let k = 0, w = 0; k < half; k++, w += stride) {
          const a = from + k;
          const b = a + half;
          const xr = re[b] * cos[w] + im[b] * sin[w];
          const xi = im[b] * cos[w] - re[b] * sin[w];
          re[b] = re[a] - xr; im[b] = im[a] - xi;
          re[a] += xr; im[a] += xi;
        }
      }
    }
  }
}

const hann = Float64Array.from({ length: N }, (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / N));

/** The k-th smallest of the first n values. Reorders them. */
function kth(a: Float32Array, n: number, k: number): number {
  let lo = 0;
  let hi = n - 1;
  while (lo < hi) {
    const mid = a[(lo + hi) >> 1];
    let i = lo;
    let j = hi;
    while (i <= j) {
      while (a[i] < mid) i++;
      while (a[j] > mid) j--;
      if (i <= j) {
        const t = a[i]; a[i] = a[j]; a[j] = t;
        i++; j--;
      }
    }
    if (k <= j) hi = j;
    else if (k >= i) lo = i;
    else break;
  }
  return a[k];
}

/** Running median along one line of a table, written to `out`. */
function median(src: Float32Array, out: Float32Array, at: number, stride: number, n: number, reach: number) {
  const width = 2 * reach + 1;
  const w = new Float32Array(width);
  const get = (i: number) => src[at + clamp(i, 0, n - 1) * stride];
  for (let i = -reach; i <= reach; i++) w[i + reach] = get(i);
  w.sort();
  for (let i = 0; ; i++) {
    out[at + i * stride] = w[reach];
    if (i + 1 >= n) return;
    // Swap the value that leaves for the one that comes in, keeping the order.
    const gone = get(i - reach);
    const v = get(i + 1 + reach);
    let p = 0;
    while (w[p] < gone) p++;
    while (p + 1 < width && w[p + 1] < v) { w[p] = w[p + 1]; p++; }
    while (p > 0 && w[p - 1] > v) { w[p] = w[p - 1]; p--; }
    w[p] = v;
  }
}

/** 0 below a, 1 above b, smooth on a pitch scale in between. */
const rise = (f: number, a: number, b: number) => {
  const x = clamp(Math.log(Math.max(f, 1) / a) / Math.log(b / a), 0, 1);
  return x * x * (3 - 2 * x);
};

/**
 * Takes a stereo song apart without any trained model.
 * Drums are what is short and spread over many pitches. The voice is what stands in the middle
 * and differs from other moments where the backing is the same. The bass is what is left down low.
 */
export function split(
  left: Float32Array, right: Float32Array, rate: number, progress: (done: number) => void = () => {},
): Record<StemId, [Float32Array, Float32Array]> {
  const length = left.length;
  const frames = Math.ceil(length / HOP) + 3;
  const fft = new Fft();
  const re = new Float64Array(N);
  const im = new Float64Array(N);
  const hz = rate / N;

  const load = (t: number) => {
    const from = (t - 3) * HOP;
    for (let i = 0; i < N; i++) {
      const at = from + i;
      const on = at >= 0 && at < length;
      re[i] = on ? left[at] * hann[i] : 0;
      im[i] = on ? right[at] * hann[i] : 0;
    }
    fft.run(re, im);
  };

  // How loud every pitch is at every moment, and how much of it sits in the middle.
  const mag = new Float32Array(frames * BINS);
  const mid = new Uint8Array(frames * BINS);
  for (let t = 0; t < frames; t++) {
    load(t);
    for (let k = 0; k < BINS; k++) {
      const m = (N - k) % N;
      const lr = (re[k] + re[m]) / 2, li = (im[k] - im[m]) / 2;
      const rr = (im[k] + im[m]) / 2, ri = (re[m] - re[k]) / 2;
      const power = lr * lr + li * li + rr * rr + ri * ri;
      mag[t * BINS + k] = Math.sqrt(power);
      mid[t * BINS + k] = power > 0 ? 255 * Math.max(0, (2 * (lr * rr + li * ri)) / power) : 0;
    }
    if (t % 64 === 0) progress((0.15 * t) / frames);
  }

  // Drums: tall in pitch, short in time.
  const steady = new Float32Array(mag.length);
  const burst = new Float32Array(mag.length);
  for (let k = 0; k < BINS; k++) median(mag, steady, k, BINS, frames, 8);
  progress(0.25);
  for (let t = 0; t < frames; t++) median(mag, burst, t * BINS, 1, BINS, 12);
  progress(0.35);
  const drum = new Float32Array(mag.length);
  for (let i = 0; i < mag.length; i++) {
    const p = burst[i] * burst[i];
    const h = steady[i] * steady[i];
    drum[i] = p / (p + 1.6 * h + 1e-12);
  }

  // The backing: at each moment, the middle value over the moments most like it.
  const TOP = Math.min(BINS, Math.round(11000 / hz));
  const LOW = Math.floor(110 / hz);
  const back = backing(mag, drum, frames, hz, LOW, TOP, (x) => progress(0.35 + 0.35 * x));

  const lowpass = Float32Array.from({ length: BINS }, (_, k) => 1 - rise(k * hz, 170, 300));
  const voiced = Float32Array.from({ length: BINS }, (_, k) => rise(k * hz, 110, 200) * (1 - rise(k * hz, 9000, 11000)));

  const share = { vocals: new Float32Array(BINS), drums: new Float32Array(BINS), bass: new Float32Array(BINS) };
  const made = ['vocals', 'drums', 'bass'] as const;
  const out = Object.fromEntries(STEMS.map((s) => [s, [new Float32Array(length), new Float32Array(length)]])) as unknown as
    Record<StemId, [Float32Array, Float32Array]>;
  const sr = new Float64Array(N);
  const si = new Float64Array(N);
  for (let t = 0; t < frames; t++) {
    const row = t * BINS;
    for (let k = 0; k < BINS; k++) {
      const i = row + k;
      const d = drum[i];
      const rest = 1 - d;
      let v = 0;
      if (k >= LOW && k < TOP && voiced[k] > 0) {
        const tone = mag[i] * rest;
        const over = Math.max(0, tone - back[i]);
        const c = mid[i] / 255;
        v = ((over * over) / (over * over + back[i] * back[i] + 1e-12)) * c * c * c * voiced[k];
      }
      share.drums[k] = d;
      share.vocals[k] = rest * v;
      share.bass[k] = rest * (1 - v) * lowpass[k];
    }
    load(t);
    const from = (t - 3) * HOP;
    for (const s of made) {
      const g = share[s];
      const [l, r] = out[s];
      for (let k = 0; k < N; k++) {
        const a = g[k < BINS ? k : N - k];
        sr[k] = re[k] * a;
        si[k] = -im[k] * a;
      }
      fft.run(sr, si);
      const norm = 1 / (N * 1.5);
      for (let i = Math.max(0, -from), end = Math.min(N, length - from); i < end; i++) {
        l[from + i] += sr[i] * hann[i] * norm;
        r[from + i] -= si[i] * hann[i] * norm;
      }
    }
    if (t % 32 === 0) progress(0.7 + (0.3 * t) / frames);
  }
  // Whatever nobody claimed. This way the stems always add up to the song exactly.
  [left, right].forEach((whole, c) => {
    const o = out.other[c], a = out.vocals[c], b = out.drums[c], d = out.bass[c];
    for (let i = 0; i < length; i++) o[i] = whole[i] - a[i] - b[i] - d[i];
  });
  progress(1);
  return out;
}

function backing(
  mag: Float32Array, drum: Float32Array, frames: number, hz: number, low: number, top: number, progress: (x: number) => void,
): Float32Array {
  // Compare moments by a coarse picture of their pitches: 8 bands an octave.
  const edges: number[] = [];
  for (let f = 110; f < 7000; f *= 2 ** (1 / 8)) edges.push(Math.round(f / hz));
  const bands = [...new Set(edges)];
  const size = bands.length - 1;
  const look = new Float32Array(frames * size);
  for (let t = 0; t < frames; t++) {
    let sum = 0;
    for (let b = 0; b < size; b++) {
      let e = 0;
      for (let k = bands[b]; k < bands[b + 1]; k++) e += mag[t * BINS + k];
      look[t * size + b] = Math.sqrt(e / (bands[b + 1] - bands[b]));
      sum += look[t * size + b] ** 2;
    }
    const n = 1 / Math.sqrt(sum + 1e-9);
    for (let b = 0; b < size; b++) look[t * size + b] *= n;
  }

  const back = new Float32Array(mag.length);
  const COUNT = Math.min(25, Math.max(3, frames >> 3));
  const APART = 20;
  const REACH = 4300;
  const like = new Float32Array(frames);
  const column = new Float32Array(COUNT);
  for (let t = 0; t < frames; t++) {
    const a = Math.max(0, t - REACH);
    const z = Math.min(frames, t + REACH);
    for (let u = a; u < z; u++) {
      let s = 0;
      for (let b = 0, x = t * size, y = u * size; b < size; b++) s += look[x + b] * look[y + b];
      like[u] = s;
    }
    // Best match of every stretch, so they are not all neighbours of each other.
    const picks: { u: number; s: number }[] = [];
    for (let u = a; u < z; u += APART) {
      let best = u;
      for (let w = u + 1; w < Math.min(z, u + APART); w++) if (like[w] > like[best]) best = w;
      picks.push({ u: best, s: like[best] });
    }
    picks.sort((p, q) => q.s - p.s);
    const n = Math.min(COUNT, picks.length);
    const row = t * BINS;
    for (let k = low; k < top; k++) {
      for (let j = 0; j < n; j++) {
        const i = picks[j].u * BINS + k;
        column[j] = mag[i] * (1 - drum[i]);
      }
      back[row + k] = kth(column, n, n >> 1);
    }
    if (t % 64 === 0) progress(t / frames);
  }
  return back;
}
