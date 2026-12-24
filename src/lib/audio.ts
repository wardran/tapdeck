import { Stretcher } from './stretch';
import type { Clip, Pad, PadStyle, Project, Take, TakeEvent } from './types';
import { fadesOf } from './util';

/** Soft ceiling: untouched up to 0.8, then rounds off instead of clipping. Adds no delay. */
function ceilingCurve(): Float32Array<ArrayBuffer> {
  const n = 4097;
  const curve = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    const x = ((i / (n - 1)) * 2 - 1) * 4;
    const a = Math.abs(x);
    const y = a < 0.8 ? a : 0.8 + 0.19 * Math.tanh((a - 0.8) / 0.19);
    curve[i] = Math.sign(x) * y;
  }
  return curve;
}

export function masterChain(ctx: BaseAudioContext, volume: number) {
  const input = ctx.createGain();
  input.gain.value = volume / 4;
  const ceiling = ctx.createWaveShaper();
  ceiling.curve = ceilingCurve();
  input.connect(ceiling).connect(ctx.destination);
  return input;
}

interface Voice {
  clip: Clip;
  code: string;
  cut: number;
  loop: boolean;
  /** The clip's own fade out, for a gentle stop. */
  fadeOut: number;
  /** Fading out after a release. */
  ending: boolean;
  /** When it falls silent. A loop goes on until it is stopped. */
  until: number;
  /** Quick by default. `over` is a longer fade, in seconds. */
  stop(at: number, over?: number): void;
}

/** What a press did: start this clip or, for a loop, stop it. */
export interface Press {
  clip: Clip;
  stopped: boolean;
}

/** Overlap between neighbouring clips, so cutting a song up leaves no gaps or clicks. */
const TAIL = 0.006;

/** The longest a take rings on after its end, in seconds, and how much of that is a fade. */
const RING = 10;
const RING_FADE = 2;

/**
 * Plays pads: keeps track of which clip each pad is up to, what is ringing,
 * and which chain is active. Live playing, take playback and WAV export each
 * use their own deck, so they never disturb each other.
 */
export class Deck {
  chain = 0;
  private voices = new Set<Voice>();
  /** Which clip is next on every key, chain by chain. Keys keep their place while other chains play. */
  private turn = new Map<string, number>();
  /** Older takes were played with keys that started over at every change of chain. */
  private startsOver = false;
  private held = new Map<string, Voice>();

  constructor(
    private ctx: BaseAudioContext,
    private out: AudioNode,
    private buffers: Map<string, AudioBuffer>,
  ) {}

  /** Silence, and every key back to its first clip. */
  reset(chain = 0, startsOver = false) {
    this.stopAll();
    this.turn.clear();
    this.chain = chain;
    this.startsOver = startsOver;
  }

  setChain(chain: number) {
    if (chain === this.chain) return;
    this.chain = chain;
    if (this.startsOver) this.turn.clear();
  }

  /** The clip this press of a pad plays. The one after it is up next. */
  private next(pad: Pad, place: string): string {
    const turn = (this.turn.get(place) ?? 0) % pad.clips.length;
    this.turn.set(place, (turn + 1) % pad.clips.length);
    return pad.clips[turn];
  }

  press(project: Project, code: string, at = 0): Press | undefined {
    const pad = project.chains[this.chain]?.[code];
    if (!pad?.clips.length) return;
    return this.play(project, code, pad, () => this.next(pad, `${this.chain} ${code}`), at);
  }

  /** Plays a clip as if this key held it. `pick` is only asked when the press starts a clip. */
  play(project: Project, code: string, style: PadStyle, pick: () => string, at = 0): Press | undefined {
    if (style.mode === 'loop') {
      const ringing = [...this.voices].find((v) => v.loop && !v.ending && v.code === code);
      if (ringing) {
        ringing.stop(at, ringing.fadeOut);
        return { clip: ringing.clip, stopped: true };
      }
    }

    const id = pick();
    const clip = project.clips.find((c) => c.id === id);
    if (!clip) return;

    for (const v of this.voices) {
      if (v.code === code || (style.cut > 0 && v.cut === style.cut)) v.stop(at);
    }
    const voice = this.start(clip, code, style, at);
    if (voice && style.mode === 'hold') this.held.set(code, voice);
    return { clip, stopped: false };
  }

  release(code: string, at = 0) {
    const voice = this.held.get(code);
    voice?.stop(at, voice.fadeOut);
    this.held.delete(code);
  }

  /** The take is over: loops stop, and the rest rings out. Very long clips fade away. Returns when it is silent. */
  ringOut(at: number): number {
    for (const v of [...this.voices]) {
      if (v.loop && !v.ending) v.stop(at, Math.min(RING, v.fadeOut));
      else if (v.until > at + RING) v.stop(at + RING - RING_FADE, RING_FADE);
    }
    return Math.max(at + TAIL, ...[...this.voices].map((v) => v.until));
  }

  stopAll() {
    for (const v of this.voices) v.stop(0);
    this.held.clear();
  }

  private start(clip: Clip, code: string, pad: PadStyle, at: number): Voice | undefined {
    const buffer = this.buffers.get(clip.source);
    if (!buffer) return;
    const { ctx } = this;
    const t = Math.max(at, ctx.currentTime);
    const length = Math.max(0.01, clip.end - clip.start);

    const src = ctx.createBufferSource();
    src.buffer = buffer;
    const shape = ctx.createGain();
    const gate = ctx.createGain();
    src.connect(shape).connect(gate).connect(this.out);

    const loop = pad.mode === 'loop';
    shape.gain.setValueAtTime(0, t);
    const { fadeIn, fadeOut } = fadesOf(clip);
    shape.gain.linearRampToValueAtTime(pad.gain, t + Math.max(0.002, fadeIn));
    if (loop) {
      src.loop = true;
      src.loopStart = clip.start;
      src.loopEnd = clip.end;
      src.start(t, clip.start);
    } else {
      shape.gain.setValueAtTime(pad.gain, t + Math.max(0.002, fadeIn, length - fadeOut));
      shape.gain.linearRampToValueAtTime(0, t + Math.max(0.002, length) + (fadeOut ? 0 : TAIL));
      src.start(t, clip.start, length + TAIL);
    }

    let easing: { from: number; over: number } | undefined;
    const voice: Voice = {
      clip,
      code,
      cut: pad.cut,
      loop,
      fadeOut,
      ending: false,
      until: loop ? Infinity : t + length + TAIL,
      stop: (when, fade = 0) => {
        const s = Math.max(when, ctx.currentTime);
        // It may already be fading. Go on from the level it has reached.
        const level = easing ? Math.max(0, 1 - (s - easing.from) / easing.over) : 1;
        const over = Math.max(TAIL, fade);
        gate.gain.cancelScheduledValues(s);
        if (easing) gate.gain.linearRampToValueAtTime(level, s);
        else gate.gain.setValueAtTime(1, s);
        gate.gain.linearRampToValueAtTime(0, s + over);
        try {
          src.stop(s + over + 0.002);
        } catch {
          /* already ended */
        }
        voice.ending = true;
        voice.until = Math.min(voice.until, s + over);
        easing = { from: s, over };
        // Kept while it fades out, so another pad can still cut it off.
        if (over === TAIL) this.voices.delete(voice);
      },
    };
    src.onended = () => {
      this.voices.delete(voice);
      gate.disconnect();
    };
    this.voices.add(voice);
    return voice;
  }
}

/** Owns the live audio output and the decoded files of the open project. */
class Engine {
  ctx = new AudioContext({ latencyHint: 'interactive' });
  buffers = new Map<string, AudioBuffer>();
  readonly master = masterChain(this.ctx, 1);
  live = new Deck(this.ctx, this.master, this.buffers);
  tape = new Deck(this.ctx, this.master, this.buffers);
  private preview?: { from: number; to: number; at: number; speed: number; stop: () => void };
  private faders: GainNode[] = [];

  set volume(v: number) {
    this.master.gain.setTargetAtTime(v / 4, this.ctx.currentTime, 0.01);
  }

  /** Browsers start audio suspended until the first click or key. */
  wake() {
    if (this.ctx.state !== 'running') void this.ctx.resume();
  }

  /** Seconds between the audio clock and the ear. */
  get lag() {
    return this.ctx.outputLatency || this.ctx.baseLatency;
  }

  /** Milliseconds between a press and the sound, as far as the system reports it. */
  get latency() {
    return Math.round((this.ctx.baseLatency + (this.ctx.outputLatency || 0)) * 1000);
  }

  async decode(bytes: ArrayBuffer): Promise<AudioBuffer> {
    return this.ctx.decodeAudioData(bytes);
  }

  /** Plays part of a source, for the chop page. Slower speeds keep the pitch. Clips given along are heard with their fades. */
  play(source: string, from: number, to?: number, onended?: () => void, speed = 1, clips: Clip[] = []) {
    this.stopPreview();
    const buffer = this.buffers.get(source);
    if (!buffer) return;
    this.wake();
    const until = Math.min(buffer.duration, to ?? Infinity);
    const at = this.ctx.currentTime + (speed === 1 ? 0 : 0.03);
    const over = () => {
      if (this.preview !== mine) return;
      this.preview = undefined;
      onended?.();
    };
    const out = this.ctx.createGain();
    out.connect(this.master);
    const T = (t: number) => at + Math.max(0, t - from) / speed;
    for (const c of clips) {
      const { fadeIn, fadeOut } = fadesOf(c);
      out.gain.setValueAtTime(fadeIn ? 0 : 1, T(c.start));
      if (fadeIn) out.gain.linearRampToValueAtTime(1, T(c.start + fadeIn));
      if (fadeOut) {
        out.gain.setValueAtTime(1, T(c.end - fadeOut));
        out.gain.linearRampToValueAtTime(0, T(c.end));
      }
    }
    const stop = speed === 1 ? this.playPlain(out, buffer, from, until, at, over) : this.playSlow(out, buffer, from, until, at, speed, over);
    const mine = { from, to: until, at, speed, stop };
    this.preview = mine;
  }

  /** Plays several sounds of the same length as one, each with its own level. */
  playTogether(buffers: AudioBuffer[], levels: number[], from: number, onended?: () => void) {
    this.stopPreview();
    this.wake();
    const at = this.ctx.currentTime + 0.03;
    const to = buffers[0].duration;
    this.faders = levels.map((v) => {
      const g = this.ctx.createGain();
      g.gain.value = v;
      g.connect(this.master);
      return g;
    });
    const srcs = buffers.map((buffer, i) => {
      const src = this.ctx.createBufferSource();
      src.buffer = buffer;
      src.connect(this.faders[i]);
      src.start(at, from);
      return src;
    });
    const stop = () => srcs.forEach((s) => s.stop());
    const mine = { from, to, at, speed: 1, stop };
    this.preview = mine;
    srcs[0].onended = () => {
      if (this.preview !== mine) return;
      this.preview = undefined;
      onended?.();
    };
  }

  /** Plays whole sources at once, each with its own level. Shorter ones just end sooner. */
  playTracks(sources: string[], levels: number[], from: number, onended?: () => void, speed = 1) {
    this.stopPreview();
    this.wake();
    const at = this.ctx.currentTime + 0.03;
    const to = Math.max(0, ...sources.map((id) => this.buffers.get(id)?.duration ?? 0));
    const over = () => {
      if (this.preview !== mine) return;
      this.preview = undefined;
      onended?.();
    };
    this.faders = levels.map((v) => {
      const g = this.ctx.createGain();
      g.gain.value = v;
      g.connect(this.master);
      return g;
    });
    const stops = sources.map((id, i) => {
      const buffer = this.buffers.get(id);
      if (!buffer || from >= buffer.duration) return;
      const last = () => { if (buffer.duration === to) over(); };
      return speed === 1 ? this.playPlain(this.faders[i], buffer, from, buffer.duration, at, last) : this.playSlow(this.faders[i], buffer, from, buffer.duration, at, speed, last);
    });
    const mine = { from, to, at, speed, stop: () => stops.forEach((stop) => stop?.()) };
    this.preview = mine;
  }

  /** Changes the levels while they play. */
  fade(levels: number[]) {
    this.faders.forEach((g, i) => g.gain.setTargetAtTime(levels[i] ?? 0, this.ctx.currentTime, 0.015));
  }

  private playPlain(out: AudioNode, buffer: AudioBuffer, from: number, to: number, at: number, over: () => void) {
    const src = this.ctx.createBufferSource();
    src.buffer = buffer;
    src.connect(out);
    src.start(at, from, Math.max(0.01, to - from));
    src.onended = over;
    return () => src.stop();
  }

  /** Makes the slowed sound a little ahead of what is heard, piece by piece. */
  private playSlow(out: AudioNode, buffer: AudioBuffer, from: number, to: number, at: number, speed: number, over: () => void) {
    const { ctx } = this;
    const stretch = new Stretcher(buffer, from, speed);
    const end = at + Math.max(0.01, to - from) / speed;
    const gate = ctx.createGain();
    gate.connect(out);
    gate.gain.setValueAtTime(1, Math.max(ctx.currentTime, end - 0.004));
    gate.gain.linearRampToValueAtTime(0, end);
    let next = at;
    const fill = () => {
      while (next < ctx.currentTime + 0.35 && next < end && !stretch.done) {
        const sound = stretch.next(5);
        const piece = ctx.createBuffer(sound.length, sound[0].length, buffer.sampleRate);
        sound.forEach((data, c) => piece.copyToChannel(data as Float32Array<ArrayBuffer>, c));
        const src = ctx.createBufferSource();
        src.buffer = piece;
        src.connect(gate);
        src.start(next);
        next += piece.duration;
      }
      if (ctx.currentTime >= end) {
        clearInterval(timer);
        gate.disconnect();
        over();
      }
    };
    const timer = setInterval(fill, 60);
    fill();
    return () => {
      clearInterval(timer);
      gate.disconnect();
    };
  }

  stopPreview() {
    const p = this.preview;
    this.preview = undefined;
    p?.stop();
  }

  /** What the preview is playing: how fast, from where to where in the file, and when it began on the audio clock. */
  get previewing(): { speed: number; from: number; to: number; at: number } | undefined {
    return this.preview;
  }

  /** Where the preview is in the file, matched to what is audible now. */
  get position(): number | undefined {
    const p = this.preview;
    if (!p) return;
    const heard = this.ctx.currentTime - this.lag;
    return Math.min(p.to, p.from + Math.max(0, heard - p.at) * p.speed);
  }
}

export const engine = new Engine();

/** Plays a take faster than real time into a buffer, for the WAV export. */
export async function renderTake(project: Project, take: Take, buffers: Map<string, AudioBuffer>): Promise<AudioBuffer> {
  const rate = 44100;
  const play = (ctx: BaseAudioContext) => {
    const deck = new Deck(ctx, masterChain(ctx, 1), buffers);
    deck.reset(0, !take.keepsTurn);
    for (const e of take.events) runEvent(deck, project, take, e, e.t);
    return deck.ringOut(take.duration);
  };
  // The length has to be known up front, so the first run only finds out when the last sound ends.
  const end = play(new OfflineAudioContext(2, 1, rate));
  const ctx = new OfflineAudioContext(2, Math.ceil((end + 0.05) * rate), rate);
  play(ctx);
  return ctx.startRendering();
}

export function runEvent(deck: Deck, project: Project, take: Take, e: TakeEvent, at: number): Press | undefined {
  if (e.k === 'u') {
    deck.release(e.code, at);
    return;
  }
  deck.setChain(e.chain);
  if (e.k === 'c') return;
  const { clip } = e;
  if (clip === undefined) return deck.press(project, e.code, at);
  const style = clip && styleOf(project, take, e);
  if (style) return deck.play(project, e.code, style, () => clip, at);
}

/**
 * How a press in a take plays and lights up. The key may hold something else by
 * now, so this looks where the clip is today, and then at how it was back then.
 */
export function styleOf(project: Project, take: Take, { chain, code, clip }: TakeEvent): PadStyle | undefined {
  const here = project.chains[chain]?.[code];
  if (!clip || here?.clips.includes(clip)) return here;
  for (const pads of project.chains) {
    for (const key in pads) if (pads[key].clips.includes(clip)) return pads[key];
  }
  return take.styles?.[clip];
}

/** The highest peak of a sound. A file can hold up to 1. */
export function peakOf(buffer: AudioBuffer): number {
  let peak = 0;
  for (let c = 0; c < buffer.numberOfChannels; c++) for (const v of buffer.getChannelData(c)) peak = Math.max(peak, Math.abs(v));
  return peak;
}

export function amplify(buffer: AudioBuffer, gain: number): AudioBuffer {
  for (let c = 0; c < buffer.numberOfChannels; c++) {
    const data = buffer.getChannelData(c);
    for (let i = 0; i < data.length; i++) data[i] *= gain;
  }
  return buffer;
}

/** A sound as a WAV file, at a level of its own if it needs one to fit. */
export function encodeWav(buffer: AudioBuffer, level = 1): Uint8Array<ArrayBuffer> {
  const channels = Math.min(2, buffer.numberOfChannels);
  const data = Array.from({ length: channels }, (_, i) => buffer.getChannelData(i));
  const bytes = new Uint8Array(44 + buffer.length * channels * 2);
  const view = new DataView(bytes.buffer);
  const text = (at: number, s: string) => [...s].forEach((c, i) => view.setUint8(at + i, c.charCodeAt(0)));
  text(0, 'RIFF');
  view.setUint32(4, bytes.length - 8, true);
  text(8, 'WAVEfmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, channels, true);
  view.setUint32(24, buffer.sampleRate, true);
  view.setUint32(28, buffer.sampleRate * channels * 2, true);
  view.setUint16(32, channels * 2, true);
  view.setUint16(34, 16, true);
  text(36, 'data');
  view.setUint32(40, bytes.length - 44, true);
  const pcm = new Int16Array(bytes.buffer, 44);
  for (let i = 0; i < buffer.length; i++) {
    for (let c = 0; c < channels; c++) {
      pcm[i * channels + c] = Math.round(Math.max(-1, Math.min(1, data[c][i] * level)) * 32767);
    }
  }
  return bytes;
}
