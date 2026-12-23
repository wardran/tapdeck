import * as ort from 'onnxruntime-web/wasm';
import { Fft, N } from './split';

/**
 * Runs SCNet on one stretch of a song at a time. Several of these work side by side.
 * The model hears 11 seconds at 44.1 kHz as a spectrum and answers with the spectrum of each part.
 */
const RATE = 44100;
const HOP = 1024;
const BINS = N / 2 + 1;
const FRAMES = 476;
const LENGTH = 485100;
const PADDED = (FRAMES - 1) * HOP;
/** The model's own order. Its third part, the rest, is worked out from the others instead. */
const PARTS = { vocals: 3, drums: 0, bass: 1 };

export type Job = { left: Float32Array<ArrayBuffer>; right: Float32Array<ArrayBuffer>; rate: number };

let session: ort.InferenceSession;
const fft = new Fft();
const re = new Float64Array(N);
const im = new Float64Array(N);

/** Band-limited change of sample rate. The first sample stays the first sample. */
function resample(x: Float32Array, from: number, to: number, length: number): Float32Array<ArrayBuffer> {
  const out = new Float32Array(length);
  if (from === to) {
    out.set(x.subarray(0, length));
    return out;
  }
  const cut = Math.min(1, to / from) * 0.98;
  const reach = Math.ceil(80 / cut);
  const FINE = 512;
  // The filter, tabled finely and read in a straight line between two entries.
  const table = new Float32Array((reach + 1) * FINE + 2);
  for (let i = 0; i < table.length; i++) {
    const t = i / FINE;
    const w = t < reach ? 0.42 + 0.5 * Math.cos((Math.PI * t) / reach) + 0.08 * Math.cos((2 * Math.PI * t) / reach) : 0;
    table[i] = (t === 0 ? cut : Math.sin(Math.PI * cut * t) / (Math.PI * t)) * w;
  }
  for (let i = 0; i < length; i++) {
    const at = (i * from) / to;
    let sum = 0;
    for (let k = Math.max(0, Math.ceil(at - reach)), end = Math.min(x.length - 1, Math.floor(at + reach)); k <= end; k++) {
      const t = Math.abs(k - at) * FINE;
      const j = t | 0;
      sum += x[k] * (table[j] + (table[j + 1] - table[j]) * (t - j));
    }
    out[i] = sum;
  }
  return out;
}

async function separate({ left, right, rate }: Job) {
  const l = resample(left, rate, RATE, LENGTH);
  const r = resample(right, rate, RATE, LENGTH);
  // Past the end is silence, and the ends are mirrored, the way the model was trained.
  const read = (x: Float32Array, i: number) => {
    const at = i < 0 ? -i : i >= PADDED ? 2 * (PADDED - 1) - i : i;
    return at < LENGTH ? x[at] : 0;
  };
  const input = new Float32Array(4 * BINS * FRAMES);
  const plane = BINS * FRAMES;
  for (let t = 0; t < FRAMES; t++) {
    const from = t * HOP - N / 2;
    for (let i = 0; i < N; i++) {
      re[i] = read(l, from + i);
      im[i] = read(r, from + i);
    }
    fft.run(re, im);
    for (let k = 0; k < BINS; k++) {
      const m = (N - k) % N;
      const at = k * FRAMES + t;
      input[at] = (re[k] + re[m]) / 128;
      input[plane + at] = (im[k] - im[m]) / 128;
      input[2 * plane + at] = (im[k] + im[m]) / 128;
      input[3 * plane + at] = (re[m] - re[k]) / 128;
    }
  }
  const tensor = new ort.Tensor('float32', input, [1, 4, BINS, FRAMES]);
  const result = await session.run({ mix_spec: tensor });
  const y = result.stems_spec.data as Float32Array;

  const stems: Record<string, Float32Array<ArrayBuffer>[]> = {};
  for (const [name, index] of Object.entries(PARTS)) {
    const a = new Float32Array(PADDED + N);
    const b = new Float32Array(PADDED + N);
    const base = index * 4 * plane;
    for (let t = 0; t < FRAMES; t++) {
      // Left and right go back together, as the real and imaginary half of one transform.
      for (let k = 0; k < BINS; k++) {
        const at = base + k * FRAMES + t;
        const edge = k === 0 || k === N / 2;
        const lr = y[at], li = edge ? 0 : y[plane + at];
        const rr = y[2 * plane + at], ri = edge ? 0 : y[3 * plane + at];
        // The transform only runs forwards, so hand it the mirrored values.
        re[k] = lr - ri;
        im[k] = -(li + rr);
        if (!edge) {
          re[N - k] = lr + ri;
          im[N - k] = -(rr - li);
        }
      }
      fft.run(re, im);
      const from = t * HOP;
      for (let i = 0; i < N; i++) {
        a[from + i] += re[i];
        b[from + i] -= im[i];
      }
    }
    // Four frames cover most samples, fewer the very ends.
    const trim = (x: Float32Array) => {
      const out = new Float32Array(LENGTH);
      for (let i = 0; i < LENGTH; i++) {
        const at = i + N / 2;
        const cover = Math.min(FRAMES - 1, Math.floor(at / HOP)) - Math.max(0, Math.floor((at - N) / HOP) + 1) + 1;
        out[i] = x[at] / (64 * cover);
      }
      return out;
    };
    stems[name] = [a, b].map((x) => resample(trim(x), RATE, rate, left.length));
  }
  tensor.dispose();
  result.stems_spec.dispose();
  return stems;
}

self.onmessage = async (e: MessageEvent<{ engine: ArrayBuffer; model: ArrayBuffer } | Job>) => {
  try {
    if ('engine' in e.data) {
      ort.env.wasm.numThreads = 1;
      ort.env.wasm.wasmBinary = e.data.engine;
      session = await ort.InferenceSession.create(new Uint8Array(e.data.model), { executionProviders: ['wasm'], logSeverityLevel: 3 });
      postMessage({ ready: true });
      return;
    }
    const stems = await separate(e.data);
    postMessage({ stems }, { transfer: Object.values(stems).flat().map((x) => x.buffer) });
  } catch (error) {
    postMessage({ error: String(error) });
  }
};
