import { encodeWav, engine, renderTake, runEvent, styleOf, type Press } from './audio';
import { chainOf, isKey } from './keys';
import { LightBoard } from './lights';
import { metronome } from './metronome.svelte';
import { songTake, takeBeats } from './project';
import { app, fileSafe } from './state.svelte';
import { store } from './storage';
import type { PadStyle, Take, TakeEvent } from './types';
import { clamp, uid } from './util';

const LOOKAHEAD = 0.12;

interface Run {
  take: Take;
  next: number;
  startAt: number;
  timer?: ReturnType<typeof setInterval>;
  /** Played, but not heard yet. The board waits for the sound. */
  shown: { at: number; e: TakeEvent; hit?: Press }[];
  /** When the last sound is gone, once that is known. */
  end?: number;
}

/** Turns key presses into sound, light and recordings, and plays takes back. */
class Player {
  /** The board shown on Map, Lights and Perform. */
  board = new LightBoard();
  /** Keys currently down, by hand or by a take. */
  down = $state<Record<string, boolean>>({});
  /** The stop key is held. It's kept apart from `down`, as takes don't record it. */
  stopping = $state(false);
  recording = $state(false);
  playing = $state<string>();
  position = $state(0);
  /** The key to press next to follow the song. */
  hint = $state<{ code: string; chain: number }>();
  showHint = $state(false);

  private events: TakeEvent[] = [];
  private styles: Record<string, PadStyle> = {};
  private zero = 0;
  private run?: Run;

  /** The song built from its own clips, if enough of them are mapped. */
  song = $derived(app.project ? songTake(app.project) : undefined);

  isChainKey(code: string) {
    return app.project?.numberRow === 'chains' && chainOf(code) >= 0;
  }

  press(code: string) {
    const p = app.project;
    if (!p || !isKey(code)) return;
    engine.wake();
    if (this.isChainKey(code)) {
      this.setChain(chainOf(code));
      return;
    }
    this.down[code] = true;
    engine.live.setChain(app.chain);
    const hit = engine.live.press(p, code);
    const pad = app.pad(code);
    this.light(code, pad);
    this.note({ t: 0, k: 'd', code, chain: app.chain, clip: hit?.clip.id ?? '' });
    if (hit && !hit.stopped) {
      if (this.recording && pad) {
        const { mode, cut, gain, light } = pad;
        this.styles[hit.clip.id] = { mode, cut, gain, light: { ...light } };
      }
      this.updateHint(hit.clip.id);
    }
    // Only on stage. On the other pages a key has to stay in view to be edited.
    if (pad?.go !== undefined && app.page === 'perform') this.setChain(pad.go);
  }

  release(code: string) {
    if (code === 'Space') this.stopping = false;
    if (!this.down[code]) return;
    delete this.down[code];
    engine.live.release(code);
    this.board.release(code);
    this.note({ t: 0, k: 'u', code, chain: app.chain });
  }

  releaseAll() {
    this.stopping = false;
    for (const code of Object.keys(this.down)) this.release(code);
  }

  setChain(chain: number) {
    if (chain === app.chain) return;
    app.chain = chain;
    engine.live.setChain(chain);
    this.note({ t: 0, k: 'c', code: '', chain });
  }

  /** Silence, lights off, take stopped. */
  stopAll() {
    if (this.playing) this.stopTake();
    this.releaseAll();
    engine.live.stopAll();
    engine.tape.stopAll();
    this.board.clear();
  }

  /** The stop key: also takes every key back to its first clip. A recording can't hear that, so it leaves them. */
  stopKey() {
    this.stopAll();
    this.stopping = true;
    if (!this.recording) engine.live.reset(app.chain);
  }

  private light(code: string, pad?: PadStyle) {
    if (!pad) {
      this.board.strike(code, { effect: 'glow', color: 12, color2: 12, speed: 2 });
      return;
    }
    this.board.strike(code, pad.light, app.project?.effects.find((e) => e.id === pad.light.effect));
  }

  /** Works out which key holds the clip that follows in the song. */
  updateHint(after?: string) {
    const events = this.song?.events.filter((e) => e.k === 'd') ?? [];
    if (!events.length) {
      this.hint = undefined;
      return;
    }
    const at = after ? events.findIndex((e) => e.clip === after) : -1;
    if (after && at < 0) return;
    const next = events[at + 1];
    this.hint = next && { code: next.code, chain: next.chain };
  }

  // Recording

  record() {
    this.stopAll();
    engine.wake();
    engine.live.reset(app.chain);
    this.events = [{ t: 0, k: 'c', code: '', chain: app.chain }];
    this.styles = {};
    this.zero = 0;
    this.recording = true;
    metronome.start();
  }

  private note(e: TakeEvent) {
    if (!this.recording) return;
    const now = engine.ctx.currentTime;
    // The take starts at the first key press, so there is no silence to trim.
    if (!this.zero) {
      if (e.k === 'u') return;
      if (e.k === 'c') {
        this.events[0].chain = e.chain;
        return;
      }
      this.zero = now;
    }
    this.events.push({ ...e, t: Math.max(0, now - this.zero) });
  }

  finish() {
    if (!this.recording) return;
    const notes = this.events.filter((e) => e.k === 'd').length;
    this.releaseAll();
    this.recording = false;
    if (!notes) {
      app.toast('Nothing was recorded, because no key was pressed.');
      return;
    }
    const p = app.project!;
    const bar = 240 / p.bpm;
    const one = metronome.first;
    const numbers = p.takes.map((t) => Number(/^Take (\d+)$/.exec(t.name)?.[1] ?? 0));
    p.takes.push({
      id: uid('t'),
      name: `Take ${Math.max(0, ...numbers) + 1}`,
      duration: Math.max(engine.ctx.currentTime - this.zero, 0.2),
      events: this.events,
      keepsTurn: true,
      ...(one === undefined ? {} : { click: (((one - this.zero) % bar) + bar) % bar }),
      styles: this.styles,
    });
    app.commit();
  }

  // Playing takes

  playTake(take: Take) {
    const p = app.project;
    if (!p) return;
    if (this.recording) this.finish();
    this.stopAll();
    engine.wake();
    engine.tape.reset(take.events.find((e) => e.k !== 'u')?.chain ?? 0, !take.keepsTurn);
    this.playing = take.id;
    this.position = 0;
    const startAt = engine.ctx.currentTime + 0.15;
    const run: Run = { take, next: 0, startAt, shown: [] };
    this.run = run;
    metronome.follow(takeBeats(p, take), startAt);
    const tick = () => {
      const until = engine.ctx.currentTime + LOOKAHEAD - startAt;
      while (run.next < take.events.length && take.events[run.next].t <= until) {
        const e = take.events[run.next++];
        run.shown.push({ at: startAt + e.t, e, hit: runEvent(engine.tape, p, take, e, startAt + e.t) });
      }
      if (run.end === undefined && run.next === take.events.length && until >= take.duration) run.end = engine.tape.ringOut(startAt + take.duration);
    };
    run.timer = setInterval(tick, 25);
    tick();
    const show = () => {
      if (this.run !== run) return;
      const now = engine.ctx.currentTime;
      while (run.shown.length && run.shown[0].at <= now) {
        const { e, hit } = run.shown.shift()!;
        this.show(take, e, hit);
      }
      this.position = clamp(now - startAt, 0, take.duration);
      if (run.end !== undefined && now > run.end + 0.05 && !run.shown.length) this.stopTake();
      else requestAnimationFrame(show);
    };
    requestAnimationFrame(show);
  }

  private show(take: Take, e: TakeEvent, hit?: Press) {
    if (e.k === 'u') {
      delete this.down[e.code];
      this.board.release(e.code);
      return;
    }
    // The take may be older than the removal of a chain.
    app.chain = Math.min(e.chain, (app.project?.chains.length ?? 1) - 1);
    if (e.k === 'd') {
      this.down[e.code] = true;
      this.light(e.code, app.project && styleOf(app.project, take, e));
      if (hit && !hit.stopped) this.updateHint(hit.clip.id);
    }
  }

  stopTake() {
    if (!this.run) return;
    clearInterval(this.run.timer);
    this.run = undefined;
    this.playing = undefined;
    this.position = 0;
    engine.tape.stopAll();
    for (const code of Object.keys(this.down)) this.board.release(code);
    this.down = {};
    metronome.follow();
  }

  async exportTake(take: Take) {
    const p = app.project;
    if (!p || app.busy) return;
    app.busy = 'Rendering the audio';
    try {
      const wav = encodeWav(await renderTake($state.snapshot(p) as typeof p, take, engine.buffers));
      app.busy = 'Saving';
      if (await store.exportFile(`${fileSafe(`${p.name} - ${take.name}`)}.wav`, 'WAV audio', wav)) app.toast('Saved the WAV file');
    } catch (e) {
      app.toast(`The WAV file could not be saved: ${e instanceof Error ? e.message : e}`, true);
    } finally {
      app.busy = undefined;
    }
  }
}

export const player = new Player();
