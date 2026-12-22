export const uid = (prefix: string) =>
  `${prefix}-${crypto.getRandomValues(new Uint32Array(2)).reduce((s, n) => s + n.toString(36), '')}`;

export const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** The fades a clip really has: they never overlap, however short it was cut. */
export function fadesOf(c: { start: number; end: number; fadeIn: number; fadeOut: number }) {
  const length = c.end - c.start;
  const fadeIn = clamp(c.fadeIn, 0, length);
  return { fadeIn, fadeOut: clamp(c.fadeOut, 0, length - fadeIn) };
}

export function time(sec: number, decimals = 0): string {
  const s = Math.max(0, sec);
  const m = Math.floor(s / 60);
  const rest = (s - m * 60).toFixed(decimals);
  return `${m}:${rest.padStart(decimals ? decimals + 3 : 2, '0')}`;
}

export const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? '' : 's'}`;

export const baseName = (file: string) => file.replace(/\.[^.]+$/, '');

/** Lets the page paint between chunks of heavy work. */
export const breathe = () => new Promise<void>((r) => setTimeout(r, 0));
