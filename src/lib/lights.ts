import { KEYS, KEY_INDEX, BOARD_W, type KeyPos } from './keys';
import { RGB } from './palette';
import type { DrawnEffect, EffectId, Light } from './types';

export const EFFECTS: { id: EffectId; name: string }[] = [
  { id: 'glow', name: 'Glow' },
  { id: 'ripple', name: 'Ripple' },
  { id: 'burst', name: 'Burst' },
  { id: 'cross', name: 'Cross' },
  { id: 'diagonals', name: 'Diagonals' },
  { id: 'row', name: 'Row' },
  { id: 'column', name: 'Column' },
  { id: 'sweep', name: 'Sweep' },
  { id: 'swirl', name: 'Swirl' },
  { id: 'sparkle', name: 'Sparkle' },
  { id: 'flash', name: 'Flash' },
];

const bump = (x: number, width: number) => Math.exp(-(x * x) / (2 * width * width));
const fade = (age: number, life: number) => Math.max(0, 1 - age / life);
const noise = (n: number) => {
  const s = Math.sin(n * 127.1 + 311.7) * 43758.5453;
  return s - Math.floor(s);
};

/** How long each effect lasts at speed 1, in seconds. */
const LIFE: Record<EffectId, number> = {
  glow: 0.5, ripple: 1.0, burst: 0.7, cross: 0.8, diagonals: 0.8, row: 0.7,
  column: 0.6, sweep: 0.9, swirl: 1.0, sparkle: 0.9, flash: 0.45,
};

/** A let-go key fades instead of snapping off. */
const RELEASE = 0.25;

/** Brightness of key k, and how far it has moved from the first colour to the second. */
function sample(effect: EffectId, k: KeyPos, o: KeyPos, age: number, index: number, seed: number): [number, number] {
  const life = LIFE[effect];
  const f = fade(age, life);
  const dx = k.cx - o.cx;
  const dy = (k.cy - o.cy) * 1.15;
  const d = Math.hypot(dx, dy);
  const own = k === o ? 1 : 0;
  switch (effect) {
    case 'glow':
      return [own * f, 1 - f];
    case 'ripple': {
      const r = age * 13;
      return [Math.max(bump(d - r, 0.75) * f, own * fade(age, 0.3)), Math.min(1, d / 7)];
    }
    case 'burst': {
      const r = 1 + 4.2 * (1 - (1 - Math.min(1, age / 0.25)) ** 3);
      return [d < r ? f * f * (1 - d / (r * 1.6)) : 0, Math.min(1, d / 4)];
    }
    case 'cross': {
      const r = age * 16;
      const arm = k.row === o.row ? Math.abs(dx) : Math.abs(dx) <= 0.55 ? Math.abs(dy) * 2.2 : Infinity;
      return [arm <= r ? f * bump(Math.min(0, arm - r + 1.5), 3) : 0, Math.min(1, arm / 7)];
    }
    case 'diagonals': {
      const off = Math.abs(Math.abs(dx) - Math.abs(dy) * 1.1);
      return [off < 0.62 && d <= age * 14 + 0.5 ? f : 0, Math.min(1, d / 4)];
    }
    case 'row': {
      const r = age * 18;
      return [k.row === o.row && Math.abs(dx) <= r + 0.5 ? f : 0, Math.min(1, Math.abs(dx) / 8)];
    }
    case 'column':
      return [Math.abs(dx) <= 0.55 && Math.abs(dy) <= age * 14 + 0.5 ? f : 0, Math.min(1, Math.abs(dy) / 3)];
    case 'sweep': {
      const dir = o.cx < BOARD_W / 2 ? 1 : -1;
      const head = dir > 0 ? age * 17 : BOARD_W - age * 17;
      const behind = (head - k.cx) * dir;
      return [behind < -0.4 ? 0 : fade(Math.max(0, behind), 4.5) * Math.min(1, f * 2.5), k.cx / BOARD_W];
    }
    case 'swirl': {
      const turn = (Math.atan2(dy, dx) / (2 * Math.PI) + 1.25 + d * 0.05) % 1;
      const behind = (age * 1.9 - turn + 4) % 1;
      const reached = age * 1.9 > turn ? 1 : 0;
      return [own ? f : reached * Math.max(0, 1 - behind * 2.2) * Math.min(1, f * 2), Math.min(1, d / 6)];
    }
    case 'sparkle': {
      const at = noise(index + seed) * 0.55;
      const lit = noise(index * 3.7 + seed) > 0.45;
      return [own ? f : lit && age > at ? fade(age - at, 0.3) : 0, noise(index * 9.1 + seed)];
    }
    case 'flash':
      return [f * f, 1 - f];
  }
}

interface Running {
  light: Light;
  origin: number;
  start: number;
  seed: number;
  held: boolean;
  releasedAt: number;
  drawn?: DrawnEffect;
}

/** Colour per key as r, g, b from 0 to 1, in KEYS order. */
export type Frame = Float32Array;

/**
 * Mixes every running effect into one colour per key.
 * Each on-screen keyboard has its own board; the previews do too.
 */
export class LightBoard {
  readonly frame: Frame = new Float32Array(KEYS.length * 3);
  private running: Running[] = [];
  private now = 0;
  private soft = 0;
  private smooth = new Float32Array(KEYS.length * 3);

  strike(code: string, light: Light, drawn?: DrawnEffect, now = performance.now() / 1000) {
    const origin = KEY_INDEX.get(code);
    if (origin === undefined) return;
    if (this.running.length > 40) this.running.shift();
    this.running.push({ light, origin, drawn, start: now, seed: Math.floor(now * 1000) % 997, held: true, releasedAt: 0 });
  }

  release(code: string) {
    const origin = KEY_INDEX.get(code);
    for (const r of this.running) {
      if (r.origin === origin && r.held) {
        r.held = false;
        r.releasedAt = performance.now() / 1000;
      }
    }
  }

  clear() {
    this.running = [];
  }

  get busy() {
    return this.running.length > 0 || this.soft > 0.004;
  }

  /** fixed: a palette index per key (or -1) that stays lit, for drawing light shows. */
  render(now: number, gentle: boolean, fixed?: Int8Array): Frame {
    const { frame } = this;
    const dt = Math.min(0.1, Math.max(0, now - this.now));
    this.now = now;
    frame.fill(0);
    fixed?.forEach((c, i) => {
      if (c >= 0) frame.set(RGB[c], i * 3);
    });

    this.running = this.running.filter((r) => {
      const age = now - r.start;
      if (r.drawn) return age * r.drawn.fps * r.light.speed < r.drawn.frames.length;
      return r.held || now - r.releasedAt < RELEASE || age * r.light.speed < LIFE[r.light.effect as EffectId];
    });

    for (const r of this.running) {
      const age = Math.max(0, now - r.start) * r.light.speed;
      if (r.drawn) {
        const cells = r.drawn.frames[Math.floor(age * r.drawn.fps)] ?? {};
        for (const code in cells) {
          const i = KEY_INDEX.get(code);
          if (i !== undefined) this.add(i, RGB[cells[code]], RGB[cells[code]], 0, 1);
        }
        continue;
      }
      const effect = r.light.effect as EffectId;
      const a = RGB[r.light.color];
      const b = RGB[r.light.color2];
      const o = KEYS[r.origin];
      if (age < LIFE[effect]) {
        for (let i = 0; i < KEYS.length; i++) {
          const [level, mix] = sample(effect, KEYS[i], o, age, i, r.seed);
          if (level > 0.01) this.add(i, a, b, mix, level);
        }
      }
      const hold = r.held ? 1 : fade(Math.max(0, now - r.releasedAt), RELEASE);
      if (hold > 0) this.add(r.origin, a, a, 0, 0.85 * hold);
    }

    if (gentle) {
      // Caps how fast a key can change, for people sensitive to flashing.
      const k = 1 - Math.exp(-dt * 7);
      let peak = 0;
      for (let i = 0; i < frame.length; i++) {
        this.smooth[i] += (frame[i] * 0.75 - this.smooth[i]) * k;
        frame[i] = this.smooth[i];
        peak = Math.max(peak, Math.abs(frame[i]));
      }
      this.soft = this.running.length ? 1 : peak;
    } else {
      this.soft = 0;
    }
    return frame;
  }

  private add(i: number, a: readonly number[], b: readonly number[], mix: number, level: number) {
    const { frame } = this;
    for (let j = 0; j < 3; j++) {
      const v = (a[j] + (b[j] - a[j]) * mix) * level;
      const at = i * 3 + j;
      // Overlapping lights add up a little, but never wash straight to white.
      frame[at] = Math.min(1, Math.max(frame[at], v) + Math.min(frame[at], v) * 0.35);
    }
  }
}
