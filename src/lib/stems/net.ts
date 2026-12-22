import type { Stems } from './index';
import NetWorker from './net.worker?worker&inline';

const SECONDS = 11;
/** Neighbouring stretches share a tenth, faded from one into the other. */
const SHARED = 0.1;

export interface Progress {
  done: number;
  /** Seconds to go, once there is something to judge by. */
  left?: number;
}

/** The preview page can only carry the model as text: a list of base64 pieces. */
function fromText(file: ArrayBuffer): ArrayBuffer {
  const pieces = (JSON.parse(new TextDecoder().decode(file)) as string[]).map(atob);
  const bytes = new Uint8Array(pieces.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of pieces) for (let i = 0; i < p.length; i++) bytes[at++] = p.charCodeAt(i);
  return bytes.buffer;
}

let files: Promise<[ArrayBuffer, ArrayBuffer]> | undefined;
/** The model and the program that runs it. They come with the app. */
function load() {
  const get = async (name: string) => {
    const r = await fetch(`./stems/${name}`);
    if (!r.ok) throw new Error(`${name}: ${r.status}`);
    return r.arrayBuffer();
  };
  files ??= Promise.all([get('engine.wasm'), import.meta.env.MODE === 'preview-page' ? get('scnet.json').then(fromText) : get('scnet.bin')]);
  files.catch(() => (files = undefined));
  return files;
}

/** How many stretches to work on at once. Each takes about 1.5 GB and one core. */
function crew(): number {
  const cores = navigator.hardwareConcurrency || 2;
  const memory = (navigator as { deviceMemory?: number }).deviceMemory ?? 8;
  return Math.max(1, Math.min(4, Math.floor(cores / 2), memory >= 8 ? 4 : 1));
}

const aborted = () => new DOMException('Stopped', 'AbortError');

export async function splitWithModel(buffer: AudioBuffer, signal: AbortSignal, progress: (p: Progress) => void): Promise<Stems> {
  const [engine, model] = await load();
  if (signal.aborted) throw aborted();
  const { length, sampleRate: rate } = buffer;
  const mix = [buffer.getChannelData(0), buffer.getChannelData(Math.min(1, buffer.numberOfChannels - 1))];

  // The model expects every song at the same loudness.
  let sum = 0;
  let square = 0;
  for (let i = 0; i < length; i++) {
    const v = (mix[0][i] + mix[1][i]) / 2;
    sum += v;
    square += v * v;
  }
  const mean = sum / length;
  const size = Math.sqrt(Math.max(1e-12, square / length - mean * mean));

  const piece = Math.floor(SECONDS * rate);
  const fade = Math.floor(piece * SHARED);
  const step = piece - fade;
  const starts = [0];
  while (starts[starts.length - 1] + piece < length) starts.push(starts[starts.length - 1] + step);

  const blank = () => new AudioBuffer({ length, numberOfChannels: 2, sampleRate: rate });
  const stems: Stems = { vocals: blank(), drums: blank(), bass: blank(), other: blank() };
  const parts = ['vocals', 'drums', 'bass'] as const;

  const place = (at: number, made: Record<string, Float32Array[]>) => {
    const first = at === 0;
    const last = at + piece >= length;
    for (const s of parts) {
      for (let c = 0; c < 2; c++) {
        const to = stems[s].getChannelData(c);
        const from = made[s][c];
        const n = Math.min(piece, length - at);
        for (let i = 0; i < n; i++) {
          let g = 1;
          if (!first && i < fade) g = (i + 0.5) / fade;
          else if (!last && i >= step) g = 1 - (i - step + 0.5) / fade;
          to[at + i] += from[i] * g * size;
        }
      }
    }
  };

  const began = performance.now();
  let next = 0;
  let done = 0;
  progress({ done: 0 });
  const crewSize = Math.min(crew(), starts.length);
  const workers: Worker[] = [];
  try {
    await new Promise<void>((resolve, reject) => {
      signal.addEventListener('abort', () => reject(aborted()), { once: true });
      let alive = 0;
      const lost: number[] = [];
      const hire = () => {
        const worker = new NetWorker();
        workers.push(worker);
        alive++;
        let job: number | undefined;
        const give = () => {
          job = lost.pop() ?? (next < starts.length ? next++ : undefined);
          if (job === undefined) return worker.terminate();
          const at = starts[job];
          const [left, right] = mix.map((m) => {
            const x = new Float32Array(piece);
            const n = Math.min(piece, length - at);
            for (let i = 0; i < n; i++) x[i] = (m[at + i] - mean) / size;
            return x;
          });
          worker.postMessage({ left, right, rate }, [left.buffer, right.buffer]);
        };
        // Usually out of memory. The others take over its stretch.
        const fail = (why: string) => {
          worker.terminate();
          if (job !== undefined) lost.push(job);
          if (--alive === 0) reject(new Error(why));
        };
        worker.onerror = (e) => fail(e.message);
        worker.onmessage = ({ data }) => {
          if (data.error) return fail(data.error);
          if (data.stems) {
            place(starts[job!], data.stems);
            job = undefined;
            done++;
            const spent = (performance.now() - began) / 1000;
            progress({ done: done / starts.length, left: (spent / done) * (starts.length - done) });
            if (done === starts.length) return resolve();
          }
          give();
        };
        worker.postMessage({ engine, model });
      };
      for (let i = 0; i < crewSize; i++) hire();
    });
  } finally {
    workers.forEach((w) => w.terminate());
  }

  // The rest is what the other parts leave, so together they are exactly the song.
  for (let c = 0; c < 2; c++) {
    const o = stems.other.getChannelData(c);
    const [v, d, b] = parts.map((s) => stems[s].getChannelData(c));
    for (let i = 0; i < length; i++) o[i] = mix[c][i] - v[i] - d[i] - b[i];
  }
  return stems;
}
