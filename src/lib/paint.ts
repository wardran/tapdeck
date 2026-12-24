import type { Peaks } from './analysis';
import { DIVISORS, lineColor, sections, type Timing } from './grid';

/** Matches a canvas to its size on the page. Says if that changed it, which also clears it. */
export function fit(c: HTMLCanvasElement) {
  const dpr = devicePixelRatio || 1;
  const w = Math.round(c.clientWidth * dpr);
  const h = Math.round(c.clientHeight * dpr);
  const resized = c.width !== w || c.height !== h;
  if (resized) {
    c.width = w;
    c.height = h;
  }
  const g = c.getContext('2d')!;
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.font = "600 12px 'National Park Variable'";
  g.textBaseline = 'middle';
  return { g, w: c.clientWidth, h: c.clientHeight, resized };
}

/** The shape of a sound from `from` on, `len` seconds of it over `w` pixels. */
export function paintWave(g: CanvasRenderingContext2D, buffer: AudioBuffer, peaks: Peaks, w: number, mid: number, amp: number, from: number, len: number) {
  // Columns are whole screen pixels wide, which draws fastest.
  const dpr = devicePixelRatio || 1;
  const wide = Math.max(1, Math.round(dpr)) / dpr;
  const perPx = (len * buffer.sampleRate * wide) / w;
  const data = perPx < peaks.block ? buffer.getChannelData(0) : undefined;
  // Each one keeps its own bit of sound while the wave glides by. Otherwise the shape would flicker.
  const first = Math.floor((from * buffer.sampleRate) / perPx + 1e-6);
  const shift = first - (from * buffer.sampleRate) / perPx;
  g.beginPath();
  for (let i = 0; (i + shift) * wide < w; i++) {
    const x = (i + shift) * wide;
    const a = (first + i) * perPx;
    if (a >= buffer.length) break;
    let lo = 0;
    let hi = 0;
    if (data) {
      const end = Math.min(data.length, Math.ceil(a + perPx) + 1);
      for (let i = Math.floor(a); i < end; i++) {
        if (data[i] < lo) lo = data[i];
        if (data[i] > hi) hi = data[i];
      }
    } else {
      const end = Math.min(peaks.max.length, Math.ceil((a + perPx) / peaks.block));
      for (let i = Math.floor(a / peaks.block); i < end; i++) {
        if (peaks.min[i] < lo) lo = peaks.min[i];
        if (peaks.max[i] > hi) hi = peaks.max[i];
      }
    }
    g.rect(x, mid - hi * amp - 0.5, wide, (hi - lo) * amp + 1);
  }
  g.fill();
}

interface Grid {
  timing: Timing;
  divisor: number;
  start: number;
  span: number;
  /** Nothing is drawn after this. */
  end: number;
  w: number;
  h: number;
  /** Lines go from here down. The ruler, if there is one, is above. */
  top: number;
  ruler: boolean;
  ink: string;
  X: (t: number) => number;
}

/** The grid. Finer lines are shorter in the ruler and only drawn when there is room. */
export function paintGrid(g: CanvasRenderingContext2D, { timing, divisor, start, span, end, w, h, top, ruler, ink, X }: Grid) {
  for (const s of sections(timing)) {
    const from = Math.max(start, s.change < 0 ? 0 : s.at);
    const to = Math.min(start + span, end, s.end - 0.002);
    if (from > to) continue;
    const px = (s.beat / span) * w;
    const parts = [divisor, ...DIVISORS.map((d) => d.n).filter((n) => divisor % n === 0).reverse()].find((n) => px / n >= 7);
    if (parts) {
      const size = s.beat / parts;
      for (let k = Math.ceil((from - s.at) / size - 1e-6); s.at + k * size <= to; k++) {
        const x = X(s.at + k * size);
        const color = lineColor(k, parts);
        const bar = k % (parts * 4) === 0;
        const early = k < 0 ? 0.45 : 1;
        g.fillStyle = color || ink;
        g.globalAlpha = (color ? 0.62 : bar ? 0.9 : 0.55) * early;
        const wide = bar ? 2 : 1;
        g.fillRect(x - wide / 2, top, wide, h - top);
        g.globalAlpha = early;
        const tall = bar || !ruler ? 0 : color ? 5 : 9;
        if (tall) g.fillRect(x - 1, top - tall, 2, tall);
      }
      g.globalAlpha = 1;
    }
    const every = px * 4 > 34 ? 4 : px * 16 > 34 ? 16 : px * 64 > 34 ? 64 : 256;
    g.fillStyle = ink;
    for (let n = Math.max(0, Math.ceil((from - s.at) / (s.beat * every) - 1e-6)) * every; s.at + n * s.beat <= to; n += every) {
      const x = X(s.at + n * s.beat);
      if (!parts) {
        g.globalAlpha = 0.4;
        g.fillRect(x, top, 1, h - top);
        g.globalAlpha = 1;
      }
      if (ruler) g.fillText(String((s.first + n) / 4 + 1), x + 4, top / 2 - 1);
    }
  }
}
