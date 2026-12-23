import { sectionAt } from './grid';
import type { Project, Take, TakeEvent } from './types';

/** Lines per beat a take can snap to. */
export const SNAPS = [1, 2, 3, 4, 6, 8];

/**
 * How far the lines move along with a player who is early or late, from 0 to 1.
 * Someone playing to the metronome comes back to it by themselves. Without it
 * every press follows from the one before, so small errors add up over a take.
 */
const FOLLOW_CLICK = 0.1;
const FOLLOW_FREE = 0.75;

/** The take with its presses on the beat, if it's set to snap. What was played stays as it is. */
export function snapTake(project: Project, take: Take): Take {
  const { snap, beat } = take;
  const first = take.events.find((e) => e.k === 'd');
  if (!snap || !first) return take;

  const follow = beat ? FOLLOW_CLICK : FOLLOW_FREE;
  let step = 60 / (beat?.bpm ?? project.bpm) / snap;
  /** The same line twice: where the player had it, and where it comes out. */
  let played = beat?.at ?? first.t;
  let out = first.t - Math.round((first.t - played) / step) * step;
  const lines = (t: number) => Math.max(0, Math.round((t - played) / step));
  const press = (e: TakeEvent) => {
    const n = Math.round((e.t - played) / step);
    const off = e.t - played - n * step;
    played += n * step + off * follow;
    out += n * step;
    const bpm = !beat && e.clip ? tempoOf(project, e.clip) : undefined;
    if (bpm) step = 60 / bpm / snap;
    return out;
  };

  const events = take.events.map((e) => (e.k === 'd' ? { ...e, t: press(e) } : { ...e }));

  // Letting go moves along with its press, and a change of chain with the press before it.
  const moved = new Map<string, number>();
  let last = 0;
  events.forEach((e, i) => {
    const { t } = take.events[i];
    if (e.k === 'd') moved.set(e.code, (last = e.t - t));
    else e.t = t + ((e.k === 'u' ? moved.get(e.code) : undefined) ?? last);
  });
  // Neither may end up behind the press that came after it.
  const next = new Map<string, number>();
  let after = Infinity;
  for (const e of events.toReversed()) {
    if (e.k === 'd') next.set(e.code, (after = e.t));
    else e.t = Math.max(0, Math.min(e.t, e.k === 'u' ? (next.get(e.code) ?? Infinity) : after));
  }

  // The end snaps too, so a loop stops on the beat.
  const duration = Math.max(out + lines(take.duration) * step, ...events.map((e) => e.t));
  // Events at the same time keep their order.
  return { ...take, events: events.sort((a, b) => a.t - b.t), duration };
}

/** The tempo at the place a clip was cut from. Only matters if the song changes tempo. */
function tempoOf(project: Project, id: string): number | undefined {
  const last = project.changes.at(-1);
  if (!last) return;
  const clip = project.clips.find((c) => c.id === id);
  const source = project.sources.find((s) => s.id === clip?.source);
  // A file too short to reach the last timing point is a sample, not the song or a stem of it.
  if (clip && source && source.duration > last.at) return sectionAt(project, clip.start).bpm;
}
