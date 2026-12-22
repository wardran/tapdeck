import type { Clip, Pad, Project, TakeEvent } from './types';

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
  code: string;
  cut: number;
  loop: boolean;
  stop(at: number): void;
}

/** Overlap between neighbouring clips, so cutting a song up leaves no gaps or clicks. */
const TAIL = 0.006;

/**
 * Plays pads: keeps track of which clip each pad is up to, what is ringing,
 * and which chain is active. Live playing, take playback and WAV export each
 * use their own deck, so they never disturb each other.
 */
export class Deck {
  chain = 0;
  private voices = new Set<Voice>();
  private turn = new Map<string, number>();
  private held = new Map<string, Voice>();

  constructor(
    private ctx: BaseAudioContext,
    private out: AudioNode,
    private buffers: Map<string, AudioBuffer>,
  ) {}

  reset(chain = 0) {
    this.stopAll();
    this.turn.clear();
    this.chain = chain;
  }

  setChain(chain: number) {
    if (chain === this.chain) return;
    this.chain = chain;
    this.turn.clear();
  }

  /** The clip the next press of this pad will play. */
  peek(pad: Pad, code: string): string | undefined {
    return pad.clips[(this.turn.get(code) ?? 0) % pad.clips.length];
  }

  press(project: Project, code: string, at = 0, forced?: string): Clip | undefined {
    const pad = project.chains[this.chain]?.[code];
    if (!pad?.clips.length) return;

    if (pad.mode === 'loop') {
      const ringing = [...this.voices].find((v) => v.loop && v.code === code);
      if (ringing) {
        ringing.stop(at);
        return;
      }
    }

    const id = forced ?? this.peek(pad, code);
    this.turn.set(code, ((this.turn.get(code) ?? 0) + 1) % pad.clips.length);
    const clip = project.clips.find((c) => c.id === id);
    if (!clip) return;

    for (const v of this.voices) {
      if (v.code === code || (pad.cut > 0 && v.cut === pad.cut)) v.stop(at);
    }
    const voice = this.start(clip, code, pad, at);
    if (voice && pad.mode === 'hold') this.held.set(code, voice);
    return clip;
  }

  release(code: string, at = 0) {
    this.held.get(code)?.stop(at);
    this.held.delete(code);
  }

  stopAll() {
    for (const v of this.voices) v.stop(0);
    this.held.clear();
  }

  private start(clip: Clip, code: string, pad: Pad, at: number): Voice | undefined {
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
    shape.gain.linearRampToValueAtTime(pad.gain, t + 0.002);
    if (loop) {
      src.loop = true;
      src.loopStart = clip.start;
      src.loopEnd = clip.end;
      src.start(t, clip.start);
    } else {
      shape.gain.setValueAtTime(pad.gain, t + Math.max(0.002, length));
      shape.gain.linearRampToValueAtTime(0, t + Math.max(0.002, length) + TAIL);
      src.start(t, clip.start, length + TAIL);
    }

    const voice: Voice = {
      code,
      cut: pad.cut,
      loop,
      stop: (when) => {
        const s = Math.max(when, ctx.currentTime);
        gate.gain.cancelScheduledValues(s);
        gate.gain.setValueAtTime(1, s);
        gate.gain.linearRampToValueAtTime(0, s + TAIL);
        try {
          src.stop(s + TAIL + 0.002);
        } catch {
          /* already ended */
        }
        this.voices.delete(voice);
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
  private master = masterChain(this.ctx, 1);
  live = new Deck(this.ctx, this.master, this.buffers);
  tape = new Deck(this.ctx, this.master, this.buffers);
  private preview?: { src: AudioBufferSourceNode; from: number; at: number };

  set volume(v: number) {
    this.master.gain.setTargetAtTime(v / 4, this.ctx.currentTime, 0.01);
  }

  /** Browsers start audio suspended until the first click or key. */
  wake() {
    if (this.ctx.state !== 'running') void this.ctx.resume();
  }

  /** Milliseconds between a press and the sound, as far as the system reports it. */
  get latency() {
    return Math.round((this.ctx.baseLatency + (this.ctx.outputLatency || 0)) * 1000);
  }

  async decode(bytes: ArrayBuffer): Promise<AudioBuffer> {
    return this.ctx.decodeAudioData(bytes);
  }

  /** Plays a source as is, for the chop page. */
  play(source: string, from: number, to?: number, onended?: () => void) {
    this.stopPreview();
    const buffer = this.buffers.get(source);
    if (!buffer) return;
    this.wake();
    const src = this.ctx.createBufferSource();
    src.buffer = buffer;
    src.connect(this.master);
    const at = this.ctx.currentTime;
    src.start(at, from, to === undefined ? undefined : Math.max(0.01, to - from));
    const mine = { src, from, at };
    this.preview = mine;
    src.onended = () => {
      if (this.preview !== mine) return;
      this.preview = undefined;
      onended?.();
    };
  }

  stopPreview() {
    const p = this.preview;
    this.preview = undefined;
    p?.src.stop();
  }

  /** Where the preview is in the file, matched to what is audible now. */
  get position(): number | undefined {
    if (!this.preview) return;
    const heard = this.ctx.currentTime - (this.ctx.outputLatency || this.ctx.baseLatency);
    return this.preview.from + Math.max(0, heard - this.preview.at);
  }
}

export const engine = new Engine();

/** Plays a take faster than real time into a buffer, for the WAV export. */
export async function renderTake(
  project: Project,
  events: TakeEvent[],
  duration: number,
  buffers: Map<string, AudioBuffer>,
): Promise<AudioBuffer> {
  const rate = 44100;
  const ctx = new OfflineAudioContext(2, Math.ceil((duration + 1) * rate), rate);
  const deck = new Deck(ctx, masterChain(ctx, 1), buffers);
  for (const e of events) runEvent(deck, project, e, e.t);
  return ctx.startRendering();
}

export function runEvent(deck: Deck, project: Project, e: TakeEvent, at: number) {
  if (e.k === 'c') {
    deck.setChain(e.chain);
  } else if (e.k === 'u') {
    deck.release(e.code, at);
  } else {
    deck.setChain(e.chain);
    return deck.press(project, e.code, at, e.clip);
  }
}

export function encodeWav(buffer: AudioBuffer): Uint8Array<ArrayBuffer> {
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
      pcm[i * channels + c] = Math.round(Math.max(-1, Math.min(1, data[c][i])) * 32767);
    }
  }
  return bytes;
}
