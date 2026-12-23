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

export type Timing = Pick<Project, 'bpm' | 'offset' | 'changes'>;

/** A stretch of the song with one steady tempo. */
export interface Section {
  at: number;
  end: number;
  bpm: number;
  beat: number;
  /** Beats counted from bar 1 to where this section starts. Always a whole bar. */
  first: number;
  /** Which of `changes` starts it, or -1 for the first section. */
  change: number;
}

const EPS = 1e-4;
const gcd = (a: number, b: number): number => (b ? gcd(b, a % b) : a);
const wrap = (a: number, n: number) => ((a % n) + n) % n;

/** Each timing point starts a new bar, like in a rhythm game's editor. */
export function sections(t: Timing): Section[] {
  const out: Section[] = [{ at: t.offset, end: Infinity, bpm: t.bpm, beat: 60 / t.bpm, first: 0, change: -1 }];
  t.changes.forEach((c, change) => {
    const last = out[out.length - 1];
    if (c.at <= last.at + 0.01) return;
    last.end = c.at;
    const bars = Math.ceil((c.at - last.at) / last.beat / 4 - 0.02);
    out.push({ at: c.at, end: Infinity, bpm: c.bpm, beat: 60 / c.bpm, first: last.first + Math.max(1, bars) * 4, change });
  });
  return out;
}

export interface Beat {
  at: number;
  /** Which beat of the bar, 0 to 3. */
  beat: number;
}

/** Every beat between two times. */
export function beats(t: Timing, from: number, to: number): Beat[] {
  const out: Beat[] = [];
  for (const s of sections(t)) {
    // Bar 1 may start later than the song does, so the first section counts back too.
    const start = s.change < 0 ? from : Math.max(from, s.at);
    for (let k = Math.ceil((start - s.at) / s.beat - 0.001); ; k++) {
      const at = s.at + k * s.beat;
      // A beat right before a new section would sound twice.
      if (at >= to || at > s.end - s.beat * 0.1) break;
      out.push({ at, beat: wrap(k, 4) });
    }
  }
  return out;
}

/** The section playing at a time. Before bar 1, that is the first one. */
export function sectionAt(t: Timing, time: number): Section {
  const all = sections(t);
  return all.findLast((s) => s.at <= time + EPS) ?? all[0];
}

export function snap(t: Timing, divisor: number, time: number): number {
  const s = sectionAt(t, time);
  const size = s.beat / divisor;
  const line = s.at + Math.round((time - s.at) / size) * size;
  // The next section's start is a line too, and nothing lies past it.
  return line > s.end || Math.abs(s.end - time) < Math.abs(line - time) ? s.end : line;
}

/** The next line before (-1) or after (1) a time. */
export function step(t: Timing, divisor: number, time: number, by: -1 | 1): number {
  const s = sectionAt(t, time);
  const size = s.beat / divisor;
  if (by < 0 && s.change >= 0 && time <= s.at + 0.001) {
    // Back over a timing point: the last line of the section before.
    const before = sections(t).findLast((o) => o.at < s.at)!;
    const part = before.beat / divisor;
    return before.at + (Math.ceil((s.at - before.at) / part - 0.02) - 1) * part;
  }
  const at = (time - s.at) / size;
  const near = Math.round(at);
  const from = Math.abs(at - near) < 0.02 ? near : by > 0 ? Math.floor(at) : Math.ceil(at);
  return Math.min(s.at + (from + by) * size, s.end);
}

/** The colour of line k, by the coarsest grid it belongs to. Empty means a whole beat. */
export function lineColor(k: number, divisor: number): string {
  const part = divisor / gcd(wrap(k, divisor), divisor);
  return DIVISORS.find((d) => d.n === part)?.color ?? '';
}

/** A place in the song, such as 5.2 for bar 5 beat 2, or 5.2+1/3. */
export function placeName(t: Timing, time: number): string {
  const s = sectionAt(t, time);
  const beats = s.first + (time - s.at) / s.beat;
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
