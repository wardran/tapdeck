import { beats, type Beat } from './grid';
import { CHAINS, isKey, MAX_CHAINS } from './keys';
import { PALETTE } from './palette';
import type { Clip, DrawnEffect, Light, Pad, PadStyle, Project, Source, Take, TakeEvent } from './types';
import { EFFECTS } from './lights';
import { clamp, uid } from './util';

export function blankProject(name: string): Project {
  const now = Date.now();
  return {
    version: 1, id: uid('p'), name, createdAt: now, updatedAt: now, bpm: 120, offset: 0, changes: [],
    numberRow: 'chains', sources: [], clips: [],
    chains: Array.from({ length: CHAINS }, () => ({})), effects: [], takes: [],
  };
}

export const defaultLight = (color: number): Light => ({
  effect: 'ripple', color, color2: (color + 3) % 12, speed: 1,
});

export const newPad = (clip: Clip, light?: Partial<Light>): Pad => ({
  clips: [clip.id], mode: 'once', cut: 1, gain: 1, light: { ...defaultLight(clip.color), ...light },
});

// Project files can come from other people, so every field is checked on the way in.
type Loose = Record<string, unknown>;
const obj = (v: unknown): Loose => (v && typeof v === 'object' && !Array.isArray(v) ? (v as Loose) : {});
const list = (v: unknown, max: number): Loose[] => (Array.isArray(v) ? v.slice(0, max).map(obj) : []);
const str = (v: unknown, or: string) => (typeof v === 'string' ? v.slice(0, 120) : or);
const num = (v: unknown, or: number, lo: number, hi: number) =>
  typeof v === 'number' && Number.isFinite(v) ? clamp(v, lo, hi) : or;
const one = <T extends string>(v: unknown, options: readonly T[], or: T) => (options.includes(v as T) ? (v as T) : or);
const color = (v: unknown) => Math.round(num(v, 7, 0, PALETTE.length - 1));
const FILE = /^[A-Za-z0-9_-][A-Za-z0-9._-]{0,79}$/;

export function readProject(raw: unknown): Project {
  const p = obj(raw);
  if (p.version !== 1 || typeof p.id !== 'string' || !FILE.test(p.id)) {
    throw new Error('This is not a Tapdeck project, or it was made with a newer version.');
  }
  const sources: Source[] = list(p.sources, 500)
    .filter((s) => typeof s.id === 'string' && typeof s.file === 'string' && FILE.test(s.file))
    .map((s) => ({ id: s.id as string, name: str(s.name, 'Audio'), file: s.file as string, duration: num(s.duration, 0, 0, 1e5), ...(num(s.gain, 1, 1, 16) > 1 ? { gain: num(s.gain, 1, 1, 16) } : {}) }));
  const sourceIds = new Set(sources.map((s) => s.id));
  const clips: Clip[] = list(p.clips, 5000)
    .filter((c) => typeof c.id === 'string' && sourceIds.has(c.source as string))
    .map((c) => {
      const start = num(c.start, 0, 0, 1e5);
      return {
        id: c.id as string, source: c.source as string, name: str(c.name, 'Clip'),
        start, end: num(c.end, start + 0.1, start + 0.01, 1e5), color: color(c.color),
        fadeIn: num(c.fadeIn, 0, 0, 1e5), fadeOut: num(c.fadeOut, 0, 0, 1e5),
      };
    });
  const clipIds = new Set(clips.map((c) => c.id));
  const effects: DrawnEffect[] = list(p.effects, 200)
    .filter((e) => typeof e.id === 'string')
    .map((e) => ({
      id: e.id as string, name: str(e.name, 'Light show'), fps: num(e.fps, 12, 1, 60),
      frames: list(e.frames, 64).map((f) =>
        Object.fromEntries(Object.entries(f).filter(([k]) => isKey(k)).map(([k, v]) => [k, color(v)]))),
    }));
  const effectIds = new Set<string>([...EFFECTS.map((e) => e.id), ...effects.map((e) => e.id)]);
  const rawChains = list(p.chains, MAX_CHAINS);
  while (rawChains.length < CHAINS) rawChains.push({});
  const readStyle = (raw: unknown): PadStyle => {
    const d = obj(raw);
    const l = obj(d.light);
    return {
      mode: one(d.mode, ['once', 'hold', 'loop'], 'once'),
      cut: Math.round(num(d.cut, 0, 0, 4)),
      gain: num(d.gain, 1, 0, 2),
      light: {
        effect: effectIds.has(l.effect as string) ? (l.effect as string) : 'glow',
        color: color(l.color), color2: color(l.color2), speed: num(l.speed, 1, 0.4, 2.5),
      },
    };
  };
  const readPad = (raw: unknown, chain: number): Pad => {
    const d = obj(raw);
    return {
      clips: (Array.isArray(d.clips) ? d.clips : []).filter((id): id is string => clipIds.has(id)).slice(0, 64),
      ...readStyle(d),
      ...(Number.isInteger(d.go) && (d.go as number) >= 0 && (d.go as number) < rawChains.length && d.go !== chain ? { go: d.go as number } : {}),
    };
  };
  return {
    version: 1,
    id: p.id,
    name: str(p.name, 'Untitled'),
    createdAt: num(p.createdAt, Date.now(), 0, 1e15),
    updatedAt: num(p.updatedAt, Date.now(), 0, 1e15),
    bpm: num(p.bpm, 120, 30, 300),
    offset: num(p.offset, 0, 0, 1e5),
    changes: list(p.changes, 500)
      .map((c) => ({ at: num(c.at, 0, 0, 1e5), bpm: num(c.bpm, 120, 30, 300) }))
      .sort((a, b) => a.at - b.at),
    numberRow: one(p.numberRow, ['chains', 'pads'], 'chains'),
    sources,
    clips,
    chains: rawChains.map((pads, i) =>
      Object.fromEntries(Object.entries(pads).filter(([k]) => isKey(k)).map(([k, v]) => [k, readPad(v, i)]))),
    effects,
    takes: list(p.takes, 200).map((t): Take => ({
      id: str(t.id, uid('t')), name: str(t.name, 'Take'), duration: num(t.duration, 0, 0, 1e5), keepsTurn: t.keepsTurn === true,
      ...(typeof t.click === 'number' ? { click: num(t.click, 0, 0, 60) } : {}),
      events: list(t.events, 100_000)
        .filter((e) => (e.k === 'd' || e.k === 'u' || e.k === 'c') && (e.k === 'c' || isKey(e.code as string)))
        .map((e): TakeEvent => ({
          t: num(e.t, 0, 0, 1e5), k: e.k as TakeEvent['k'], code: str(e.code, ''),
          chain: Math.round(num(e.chain, 0, 0, MAX_CHAINS - 1)),
          ...(typeof e.clip === 'string' ? { clip: e.clip } : {}),
        }))
        .sort((a, b) => a.t - b.t),
      styles: Object.fromEntries(Object.entries(obj(t.styles)).slice(0, 5000).map(([id, s]) => [id, readStyle(s)])),
    })),
  };
}

/** What can still be told about a project that `readProject` refused. */
export function aboutUnread(raw: unknown): { name: string; newer: boolean } {
  const p = obj(raw);
  return { name: str(p.name, ''), newer: typeof p.version === 'number' && p.version > 1 };
}

/** The beats of a take, for the metronome. The song's own beats, or those it was recorded to. */
export function takeBeats(project: Project, take: Take): Beat[] {
  const first = take.id === 'song' ? take.events.find((e) => e.k === 'd') : undefined;
  const clip = first && project.clips.find((c) => c.id === first.clip);
  if (!clip) return beats({ bpm: project.bpm, offset: take.click ?? 0, changes: [] }, 0, take.duration);
  const zero = clip.start - first.t;
  return beats(project, zero, zero + take.duration).map((b) => ({ ...b, at: b.at - zero }));
}

/** The song played back from its own pads, in the order the clips were cut. */
export function songTake(project: Project): Take | undefined {
  const where = new Map<string, { chain: number; code: string }>();
  project.chains.forEach((pads, chain) => {
    for (const code in pads) {
      for (const id of pads[code].clips) if (!where.has(id)) where.set(id, { chain, code });
    }
  });
  const mapped = project.clips.filter((c) => where.has(c.id));
  if (mapped.length < 2) return;
  const count = (id: string) => mapped.filter((c) => c.source === id).length;
  const main = project.sources.reduce((a, b) => (count(b.id) > count(a.id) ? b : a));
  const clips = mapped.filter((c) => c.source === main.id).sort((a, b) => a.start - b.start);
  if (clips.length < 2) return;
  const zero = clips[0].start;
  const events: TakeEvent[] = [];
  let chain = -1;
  for (const c of clips) {
    const at = where.get(c.id)!;
    const t = c.start - zero;
    if (at.chain !== chain) {
      chain = at.chain;
      events.push({ t: Math.max(0, t - 0.04), k: 'c', code: '', chain });
    }
    events.push({ t, k: 'd', code: at.code, chain, clip: c.id });
    events.push({ t: Math.max(t + 0.03, c.end - zero - 0.03), k: 'u', code: at.code, chain });
  }
  events.sort((a, b) => a.t - b.t);
  return { id: 'song', name: 'The song, in order', duration: clips[clips.length - 1].end - zero, events };
}
