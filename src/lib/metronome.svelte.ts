import { engine } from './audio';
import type { Beat } from './grid';
import { app } from './state.svelte';

const LOOKAHEAD = 0.12;

/** Clicks at the project's tempo, or along with a take or with what plays in Chop. It's for the player only: recordings and WAV files never have it. */
class Metronome {
  on = $state(false);
  /** The beat of the bar heard now, 0 to 3. -1 when it's quiet. */
  beat = $state(-1);
  /** When it counted one, on the audio clock. Only while it keeps its own time. */
  first?: number;
  private run?: { out: GainNode; timer?: ReturnType<typeof setInterval> };
  private along?: { beats: Beat[]; from: number };
  /** Beats a minute while it keeps its own time. It may change as it goes. */
  private tempo?: () => number;
  /** The last beat it got ready, on the audio clock. */
  private last?: Beat;

  toggle() {
    this.on = !this.on;
    this.start();
  }

  off() {
    this.on = false;
    this.rest();
  }

  /** Clicks on these beats from now on, counted from a time on the audio clock. */
  follow(beats: Beat[], from: number) {
    this.along = { beats, from };
    this.start();
  }

  /** Keeps its own time again, at the project's tempo unless told otherwise. It can go on in the pulse it had. */
  alone(tempo?: () => number, goOn = false) {
    this.along = undefined;
    this.tempo = tempo;
    this.start(goOn);
  }

  /** Counts from one again, if it's on. */
  start(goOn = false) {
    this.rest();
    if (!this.on) return;
    engine.wake();
    const { ctx } = engine;
    const { along } = this;
    const out = ctx.createGain();
    out.connect(engine.master);
    const run: NonNullable<Metronome['run']> = { out };
    this.run = run;
    const coming: Beat[] = [];
    const length = () => 60 / (this.tempo?.() ?? app.project?.bpm ?? 120);
    let count = 0;
    let own = ctx.currentTime + 0.1;
    const { last } = this;
    if (goOn && last && last.at > ctx.currentTime - 2 * length()) {
      [own, count] = [last.at, last.beat];
      for (; own < ctx.currentTime; count++) own += length();
    }
    if (!along) this.first = own;
    const next = (): Beat | undefined => {
      if (!along) return { at: own, beat: count % 4 };
      const b = along.beats[count];
      return b && { at: along.from + b.at, beat: b.beat };
    };
    const tick = () => {
      for (let b = next(); b && b.at < ctx.currentTime + LOOKAHEAD; b = next()) {
        // Late ones are left out: the window was hidden for a while, or it's already playing. A hair late still counts.
        if (b.at > ctx.currentTime - 0.02) click(out, Math.max(b.at, ctx.currentTime), b.beat === 0);
        coming.push(b);
        this.last = b;
        count++;
        own += length();
      }
    };
    run.timer = setInterval(tick, 25);
    tick();
    const show = () => {
      if (this.run !== run) return;
      while (coming.length && coming[0].at <= ctx.currentTime - engine.lag) this.beat = coming.shift()!.beat;
      requestAnimationFrame(show);
    };
    requestAnimationFrame(show);
  }

  /** Quiet for now, but still switched on. */
  rest() {
    clearInterval(this.run?.timer);
    this.run?.out.disconnect();
    this.run = undefined;
    this.first = undefined;
    this.beat = -1;
  }
}

/** The parts of the sound of a struck block of wood: how high, how loud, and how quickly gone, in seconds. */
const WOOD = [[1, 1, 0.022], [2.42, 0.55, 0.011], [3.9, 0.3, 0.006]];

/** The tick of a wooden metronome. High enough to be heard through a loud song. */
function makeTick(ctx: BaseAudioContext, pitch: number): AudioBuffer {
  const { sampleRate } = ctx;
  const buffer = ctx.createBuffer(1, Math.round(sampleRate * 0.15), sampleRate);
  const data = buffer.getChannelData(0);
  let seed = 1;
  let peak = 0;
  for (let i = 0; i < data.length; i++) {
    const t = i / sampleRate;
    seed = (seed * 16807) % 2147483647;
    // The knock itself is a very short hiss.
    let v = 0.35 * (seed / 1073741824 - 1) * Math.exp(-t / 0.0012);
    for (const [high, loud, gone] of WOOD) v += loud * Math.sin(2 * Math.PI * pitch * high * t) * Math.exp(-t / gone);
    data[i] = v * Math.min(1, t / 0.0003);
    peak = Math.max(peak, Math.abs(data[i]));
  }
  for (let i = 0; i < data.length; i++) data[i] *= 0.9 / peak;
  return buffer;
}

let ticks: { one: AudioBuffer; other: AudioBuffer } | undefined;

/** The one sound for a beat, everywhere in the app. The first of a bar is higher. */
function click(out: AudioNode, at: number, strong: boolean) {
  const { ctx } = engine;
  ticks ??= { one: makeTick(ctx, 2000), other: makeTick(ctx, 1500) };
  const src = ctx.createBufferSource();
  src.buffer = strong ? ticks.one : ticks.other;
  src.connect(out);
  src.start(at);
}

export const metronome = new Metronome();
