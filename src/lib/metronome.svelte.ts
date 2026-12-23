import { engine } from './audio';
import { app } from './state.svelte';

const LOOKAHEAD = 0.12;

const beatLength = () => 60 / (app.project?.bpm ?? 120);

/** Clicks along at the project's tempo. It's for the player only: takes and WAV files never have it. */
class Metronome {
  on = $state(false);
  /** The beat of the bar heard now, 0 to 3. -1 when it's quiet. */
  beat = $state(-1);
  private run?: { out: GainNode; timer?: ReturnType<typeof setInterval>; next: number };

  toggle() {
    this.on = !this.on;
    this.start();
  }

  off() {
    this.on = false;
    this.rest();
  }

  /** Counts from one again, if it's on. */
  start() {
    this.rest();
    if (!this.on) return;
    engine.wake();
    const { ctx } = engine;
    const out = ctx.createGain();
    out.connect(engine.master);
    const run: NonNullable<Metronome['run']> = { out, next: ctx.currentTime + 0.1 };
    this.run = run;
    const coming: { at: number; beat: number }[] = [];
    let count = 0;
    const tick = () => {
      while (run.next < ctx.currentTime + LOOKAHEAD) {
        const beat = count++ % 4;
        // Late ones are left out: the window was hidden for a while.
        if (run.next >= ctx.currentTime) click(out, run.next, beat === 0);
        coming.push({ at: run.next, beat });
        run.next += beatLength();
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
    this.beat = -1;
  }

  /** The tempo, and the beat closest to a press, in seconds from it. A player goes by what they hear, so by the click as it reaches the ear. */
  near(press: number): { bpm: number; at: number } | undefined {
    if (!this.run || !app.project) return;
    const length = beatLength();
    const off = this.run.next + engine.lag - press;
    return { bpm: app.project.bpm, at: off - Math.round(off / length) * length };
  }
}

function click(out: AudioNode, at: number, strong: boolean) {
  const { ctx } = engine;
  const osc = ctx.createOscillator();
  const gain = ctx.createGain();
  osc.frequency.value = strong ? 1760 : 1175;
  gain.gain.setValueAtTime(0, at);
  gain.gain.linearRampToValueAtTime(strong ? 0.5 : 0.35, at + 0.001);
  gain.gain.exponentialRampToValueAtTime(0.001, at + 0.05);
  osc.connect(gain).connect(out);
  osc.start(at);
  osc.stop(at + 0.06);
}

export const metronome = new Metronome();
