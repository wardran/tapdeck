import type { Project } from './types';

/** How many parts a beat is split into, and the colour of the lines each one adds. */
export const DIVISORS = [
  { n: 1, color: '' },
  { n: 2, color: '#e0263f' },
  { n: 3, color: '#a13be0' },
  { n: 4, color: '#2a6bf2' },
  { n: 6, color: '#d63fae' },
  { n: 8, color: '#d99100' },
  { n: 12, color: '#12998c' },
  { n: 16, color: '#7a7f95' },
];

type Beat = Pick<Project, 'bpm' | 'offset'>;

const gcd = (a: number, b: number): number => (b ? gcd(b, a % b) : a);
const wrap = (a: number, n: number) => ((a % n) + n) % n;

export const beatOf = (p: Beat) => 60 / p.bpm;

export function snap(p: Beat, divisor: number, t: number): number {
  const step = beatOf(p) / divisor;
  return p.offset + Math.round((t - p.offset) / step) * step;
}

/** The next line before or after a time. */
export function step(p: Beat, divisor: number, t: number, by: number): number {
  const size = beatOf(p) / divisor;
  const at = (t - p.offset) / size;
  const near = Math.round(at);
  const from = Math.abs(at - near) < 0.02 ? near : by > 0 ? Math.floor(at) : Math.ceil(at);
  return p.offset + (from + by) * size;
}

/** The colour of line k, by the coarsest grid it belongs to. Empty means a whole beat. */
export function lineColor(k: number, divisor: number): string {
  const part = divisor / gcd(wrap(k, divisor), divisor);
  return DIVISORS.find((d) => d.n === part)?.color ?? '';
}

/** A place in the song, such as 5.2 for bar 5 beat 2, or 5.2+1/3. */
export function placeName(p: Beat, t: number): string {
  const beats = (t - p.offset) / beatOf(p);
  let best = { off: Infinity, n: 0, d: 1 };
  for (const { n: d } of DIVISORS) {
    const n = Math.round(beats * d);
    const off = Math.abs(beats - n / d);
    // A finer fraction has to be clearly closer to win.
    if (off < best.off - 0.004) best = { off, n, d };
  }
  const whole = Math.floor(best.n / best.d);
  const rest = wrap(best.n, best.d);
  const name = `${Math.floor(whole / 4) + 1}.${wrap(whole, 4) + 1}`;
  return rest ? `${name}+${rest}/${best.d}` : name;
}
