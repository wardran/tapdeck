import { encodeWav, engine } from './audio';
import { analyse, colorOf } from './analysis';
import { fillOrder } from './keys';
import { blankProject, newPad } from './project';
import type { Clip, DrawnEffect, Project, Source } from './types';
import { uid } from './util';

const BPM = 140;
const BEAT = 60 / BPM;
const BARS = 16;
const RATE = 44100;
const hz = (midi: number) => 440 * 2 ** ((midi - 69) / 12);

function noiseBuffer(ctx: BaseAudioContext) {
  const b = ctx.createBuffer(1, RATE, RATE);
  const d = b.getChannelData(0);
  let seed = 7;
  for (let i = 0; i < d.length; i++) {
    seed = (seed * 16807) % 2147483647;
    d[i] = (seed / 1073741824) - 1;
  }
  return b;
}

function env(ctx: BaseAudioContext, out: AudioNode, t: number, peak: number, attack: number, decay: number) {
  const g = ctx.createGain();
  g.gain.setValueAtTime(0.0001, t);
  g.gain.linearRampToValueAtTime(peak, t + attack);
  g.gain.exponentialRampToValueAtTime(0.0001, t + attack + decay);
  g.connect(out);
  return g;
}

/** Holds the note, then lets it go: for chords, bass and voice. */
function note(ctx: BaseAudioContext, out: AudioNode, t: number, peak: number, attack: number, len: number) {
  const g = ctx.createGain();
  g.gain.setValueAtTime(0, t);
  g.gain.linearRampToValueAtTime(peak, t + attack);
  g.gain.linearRampToValueAtTime(peak * 0.62, t + len * 0.72);
  g.gain.linearRampToValueAtTime(0, t + len);
  g.connect(out);
  return g;
}

function osc(ctx: BaseAudioContext, type: OscillatorType, freq: number, t: number, len: number, out: AudioNode, detune = 0) {
  const o = ctx.createOscillator();
  o.type = type;
  o.frequency.setValueAtTime(freq, t);
  o.detune.value = detune;
  o.connect(out);
  o.start(t);
  o.stop(t + len);
  return o;
}

function kick(ctx: BaseAudioContext, out: AudioNode, t: number) {
  const o = osc(ctx, 'sine', 150, t, 0.4, env(ctx, out, t, 0.95, 0.002, 0.4));
  o.frequency.exponentialRampToValueAtTime(44, t + 0.11);
}

function hiss(ctx: BaseAudioContext, noise: AudioBuffer, out: AudioNode, t: number, freq: number, peak: number, decay: number) {
  const n = ctx.createBufferSource();
  n.buffer = noise;
  n.loop = true;
  const f = ctx.createBiquadFilter();
  f.type = 'highpass';
  f.frequency.value = freq;
  n.connect(f).connect(env(ctx, out, t, peak, 0.001, decay));
  n.start(t, (t * 0.37) % 0.8);
  n.stop(t + decay + 0.05);
}

function snare(ctx: BaseAudioContext, noise: AudioBuffer, out: AudioNode, t: number) {
  hiss(ctx, noise, out, t, 1500, 0.42, 0.2);
  const o = osc(ctx, 'triangle', 240, t, 0.15, env(ctx, out, t, 0.4, 0.001, 0.11));
  o.frequency.exponentialRampToValueAtTime(160, t + 0.08);
}

/** A short, voice-like note: a buzz shaped by two vowel resonances. */
function voice(ctx: BaseAudioContext, out: AudioNode, t: number, midi: number, len: number, open: boolean) {
  const mix = note(ctx, out, t, 0.42, 0.012, len);
  const vowel = open ? [800, 1180] : [420, 1950];
  for (const [i, f] of vowel.entries()) {
    const b = ctx.createBiquadFilter();
    b.type = 'bandpass';
    b.frequency.value = f;
    b.Q.value = 5;
    const g = ctx.createGain();
    g.gain.value = i ? 0.9 : 1.6;
    b.connect(g).connect(mix);
    for (const d of [-7, 7]) {
      const o = osc(ctx, 'sawtooth', hz(midi) * 0.94, t, len + 0.05, b, d);
      o.frequency.exponentialRampToValueAtTime(hz(midi), t + 0.045);
    }
  }
}

async function renderSong(): Promise<AudioBuffer> {
  const ctx = new OfflineAudioContext(2, Math.ceil(BARS * 4 * BEAT * RATE), RATE);
  const noise = noiseBuffer(ctx);
  const out = ctx.createGain();
  out.gain.value = 0.5;
  const glue = ctx.createDynamicsCompressor();
  glue.threshold.value = -20;
  glue.ratio.value = 4;
  glue.release.value = 0.12;
  out.connect(glue).connect(ctx.destination);

  const echo = ctx.createDelay(1);
  echo.delayTime.value = BEAT * 0.75;
  const echoBack = ctx.createGain();
  echoBack.gain.value = 0.3;
  echo.connect(echoBack).connect(echo);
  echo.connect(out);
  const lead = ctx.createGain();
  lead.connect(out);
  const send = ctx.createGain();
  send.gain.value = 0.28;
  lead.connect(send).connect(echo);

  // The chords duck under each kick.
  const chords = ctx.createGain();
  const tone = ctx.createBiquadFilter();
  tone.type = 'lowpass';
  tone.Q.value = 1;
  tone.frequency.setValueAtTime(700, 0);
  tone.frequency.exponentialRampToValueAtTime(9500, 8 * 4 * BEAT);
  chords.connect(tone).connect(out);

  const progression = [
    { root: 38, notes: [57, 62, 65, 69, 76] },
    { root: 34, notes: [58, 62, 65, 69, 74] },
    { root: 41, notes: [57, 60, 65, 69, 72] },
    { root: 36, notes: [55, 60, 64, 67, 74] },
  ];
  const stabs = [0, 0.75, 1.5, 2.5, 3.25];
  const tuneA = [[0, 81, 0.4], [0.75, 77, 0.3], [1.5, 79, 0.5], [2.5, 76, 0.3], [3, 77, 0.6]];
  const tuneB = [[0, 74, 0.3], [0.5, 77, 0.3], [1, 81, 0.6], [2, 84, 0.3], [2.75, 82, 0.3], [3.25, 79, 0.5]];

  for (let bar = 0; bar < BARS; bar++) {
    const at = bar * 4 * BEAT;
    const { root, notes } = progression[bar % 4];
    const full = bar >= 8;
    for (const s of stabs) {
      const t = at + s * BEAT;
      const len = full ? 0.42 : 0.3;
      const g = note(ctx, chords, t, full ? 0.075 : 0.085, 0.006, len);
      for (const n of notes) for (const d of [-13, 1, 12]) osc(ctx, 'sawtooth', hz(n), t, len + 0.05, g, d);
      osc(ctx, 'sine', hz(root), t, len + 0.1, note(ctx, out, t, 0.36, 0.008, len));
      osc(ctx, 'triangle', hz(root + 12), t, len, note(ctx, out, t, 0.1, 0.005, len));
    }
    const kicks = full ? [0, 1.5, 2.5] : bar >= 4 ? [0, 2.5] : [0];
    for (const k of kicks) {
      kick(ctx, out, at + k * BEAT);
      chords.gain.setValueAtTime(0.25, at + k * BEAT);
      chords.gain.linearRampToValueAtTime(1, at + (k + 0.55) * BEAT);
    }
    if (bar >= 2) snare(ctx, noise, out, at + 2 * BEAT);
    if (bar % 8 === 7) for (const f of [3, 3.25, 3.5, 3.75]) snare(ctx, noise, out, at + f * BEAT);
    if (bar >= 4) for (let h = 0; h < 8; h++) hiss(ctx, noise, out, at + h * 0.5 * BEAT, 7500, h % 2 ? 0.26 : 0.14, 0.05);
    if (bar % 8 === 0) hiss(ctx, noise, out, at, 3800, 0.2, 1.5);
    for (const [s, n, l] of bar % 2 ? tuneB : tuneA) voice(ctx, lead, at + s * BEAT, n, l, (s * 4) % 3 !== 0);
  }
  return ctx.startRendering();
}

async function renderDrums(): Promise<AudioBuffer> {
  const ctx = new OfflineAudioContext(2, RATE * 3.5, RATE);
  const noise = noiseBuffer(ctx);
  const out = ctx.createGain();
  out.gain.value = 0.7;
  out.connect(ctx.destination);
  kick(ctx, out, 0);
  snare(ctx, noise, out, 0.5);
  hiss(ctx, noise, out, 1, 7500, 0.35, 0.06);
  hiss(ctx, noise, out, 1.5, 3800, 0.4, 1.8);
  return ctx.startRendering();
}

/** Light closing in from both sides, then opening again. */
function curtain(): DrawnEffect {
  const columns = [
    ['KeyQ', 'KeyA', 'KeyZ', 'BracketRight', 'Quote', 'Slash'], ['KeyW', 'KeyS', 'KeyX', 'BracketLeft', 'Semicolon', 'Period'],
    ['KeyE', 'KeyD', 'KeyC', 'KeyP', 'KeyL', 'Comma'], ['KeyR', 'KeyF', 'KeyV', 'KeyO', 'KeyK', 'KeyM'],
    ['KeyT', 'KeyG', 'KeyB', 'KeyI', 'KeyJ', 'KeyN'], ['KeyY', 'KeyU', 'KeyH'],
  ];
  const colors = [9, 10, 11, 1, 2, 3];
  const step = (i: number) => Object.fromEntries([
    ...columns[i].map((k) => [k, colors[i]]),
    ...(columns[i - 1] ?? []).map((k) => [k, colors[i - 1]]),
  ]);
  const inward = columns.map((_, i) => step(i));
  return { id: uid('e'), name: 'Curtain', fps: 16, frames: [...inward, ...inward.slice(0, -1).reverse()] };
}

type Part = [Source, AudioBuffer, Uint8Array<ArrayBuffer>];

export async function makeDemo(): Promise<{ project: Project; song: Part; drums: Part }> {
  const [songAudio, drumAudio] = await Promise.all([renderSong(), renderDrums()]);
  const p = blankProject('Night market');
  p.bpm = BPM;
  const part = async (name: string, audio: AudioBuffer): Promise<Part> => {
    const id = uid('s');
    const wav = encodeWav(audio);
    return [{ id, name, file: `${id}.wav`, duration: audio.duration }, await engine.decode(wav.slice().buffer), wav];
  };
  const song = await part('Night market', songAudio);
  const drums = await part('Drum hits', drumAudio);
  p.sources = [song[0], drums[0]];

  const spans = Array.from({ length: BARS * 4 }, (_, i) => ({
    start: i * BEAT, end: (i + 1) * BEAT, name: `${Math.floor(i / 4) + 1}.${(i % 4) + 1}`,
  }));
  const sound = await analyse(songAudio);
  const colors: number[] = [];
  for (const s of spans) colors.push(colorOf(sound, s.start, s.end, colors.at(-1)));
  const beats: Clip[] = spans.map((s, i) => ({ id: uid('c'), source: song[0].id, color: colors[i], fadeIn: 0, fadeOut: 0, ...s }));
  const hits: Clip[] = [['Kick', 0, 0.45, 0], ['Snare', 0.5, 0.75, 2], ['Hat', 1, 1.15, 7], ['Crash', 1.5, 3.4, 12]]
    .map(([name, start, end, color]) => ({ id: uid('c'), source: drums[0].id, name, start, end, color, fadeIn: 0, fadeOut: 0 }) as Clip);
  p.clips = [...beats, ...hits];
  p.effects = [curtain()];

  const order = fillOrder('chains');
  const looks = ['burst', 'ripple', 'cross', 'sparkle', 'swirl', 'ripple', 'diagonals', 'row'];
  for (const chain of [0, 1]) {
    for (let i = 0; i < 32; i++) {
      const clip = beats[chain * 32 + i];
      p.chains[chain][order[i]] = newPad(clip, { effect: chain && i % 16 === 0 ? 'flash' : looks[i % 8] });
    }
    ['Digit9', 'Digit0', 'Minus', 'Equal'].forEach((code, i) => {
      p.chains[chain][code] = {
        ...newPad(hits[i], { effect: ['burst', 'row', 'glow', p.effects[0].id][i] }), cut: 0,
      };
    });
  }
  return { project: p, song, drums };
}
