import { engine } from './audio';
import type { Beat } from './grid';
import { app } from './state.svelte';

const LOOKAHEAD = 0.12;

const beatLength = () => 60 / (app.project?.bpm ?? 120);

/** Clicks at the project's tempo, or along with a take. It's for the player only: recordings and WAV files never have it. */
class Metronome {
  on = $state(false);
  /** The beat of the bar heard now, 0 to 3. -1 when it's quiet. */
  beat = $state(-1);
  /** When it counted one, on the audio clock. Only while it keeps its own time. */
  first?: number;
  private run?: { out: GainNode; timer?: ReturnType<typeof setInterval> };
  private along?: { beats: Beat[]; from: number };

  toggle() {
    this.on = !this.on;
    this.start();
  }

  off() {
    this.on = false;
    this.rest();
  }

  /** Clicks on these beats from now on, counted from a time on the audio clock. Without any, it keeps its own time again. */
  follow(beats?: Beat[], from = 0) {
    this.along = beats && { beats, from };
    this.start();
  }

  /** Counts from one again, if it's on. */
  start() {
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
    let count = 0;
    let own = ctx.currentTime + 0.1;
    if (!along) this.first = own;
    const next = (): Beat | undefined => {
      if (!along) return { at: own, beat: count % 4 };
      const b = along.beats[count];
      return b && { at: along.from + b.at, beat: b.beat };
    };
    const tick = () => {
      for (let b = next(); b && b.at < ctx.currentTime + LOOKAHEAD; b = next()) {
        // Late ones are left out: the window was hidden for a while, or the take is already playing.
        if (b.at >= ctx.currentTime) click(out, b.at, b.beat === 0);
        coming.push(b);
        count++;
        own += beatLength();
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

/** High and full enough to be heard through a loud song. */
function click(out: AudioNode, at: number, strong: boolean) {
  const { ctx } = engine;
  for (const [ratio, level] of [[1, 0.7], [1.5, 0.3]]) {
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.frequency.value = (strong ? 2400 : 1800) * ratio;
    gain.gain.setValueAtTime(0, at);
    gain.gain.linearRampToValueAtTime(level * (strong ? 0.9 : 0.75), at + 0.0005);
    gain.gain.setTargetAtTime(0, at + 0.0005, 0.03);
    osc.connect(gain).connect(out);
    osc.start(at);
    osc.stop(at + 0.2);
  }
}

export const metronome = new Metronome();
