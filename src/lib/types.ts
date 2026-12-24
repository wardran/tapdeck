export type PageId = 'library' | 'chop' | 'map' | 'lights' | 'perform' | 'settings';

/** An audio file that belongs to a project: the song, or an extra sample. */
export interface Source {
  id: string;
  name: string;
  file: string;
  duration: number;
  /** How much louder it is than its file. A file can't hold the peaks of some stems, so those are stored quieter. */
  gain?: number;
}

/** A stretch of a source, in seconds. This is what a key plays. */
export interface Clip {
  id: string;
  source: string;
  name: string;
  start: number;
  end: number;
  color: number;
  /** Seconds of fade at each end. */
  fadeIn: number;
  fadeOut: number;
}

/** once: plays to its end. hold: stops on release. loop: press to start, press to stop. */
export type PlayMode = 'once' | 'hold' | 'loop';

export type EffectId =
  | 'glow' | 'ripple' | 'burst' | 'cross' | 'diagonals' | 'row'
  | 'column' | 'sweep' | 'swirl' | 'sparkle' | 'flash';

export interface Light {
  /** A built-in effect, or the id of one the user drew. */
  effect: EffectId | (string & {});
  color: number;
  color2: number;
  /** 0.4 slow to 2.5 fast. */
  speed: number;
}

/** How a key plays and lights up, whichever clips it holds. */
export interface PadStyle {
  mode: PlayMode;
  /** Pads in the same cut group silence each other. 0 is none. */
  cut: number;
  gain: number;
  light: Light;
}

export interface Pad extends PadStyle {
  /** Several clips play one after another, one per press. */
  clips: string[];
  /** The chain a press leads to. Without it the chain stays. A key with this may have no clips. */
  go?: number;
}

/** A light show drawn frame by frame: key code to palette index. */
export interface DrawnEffect {
  id: string;
  name: string;
  fps: number;
  frames: Record<string, number>[];
}

/** d: key down, u: key up, c: chain change. t is seconds from the start. */
export interface TakeEvent {
  t: number;
  k: 'd' | 'u' | 'c';
  code: string;
  chain: number;
  /** The clip a press played or, for a loop, stopped. Empty if there was none. Older takes lack it and play what the key holds now. */
  clip?: string;
}

export interface Take {
  id: string;
  name: string;
  duration: number;
  events: TakeEvent[];
  /** Keys kept their place in turn across chains. Takes from before that lack it. */
  keepsTurn?: boolean;
  /** When the metronome started a bar, in seconds from the first key. Only if it was on. */
  click?: number;
  /** How each clip was played, by clip id. Used once a clip is on no key any more. */
  styles?: Record<string, PadStyle>;
}

/** Where the tempo changes. */
export interface TimingPoint {
  /** Seconds into the song. */
  at: number;
  bpm: number;
}

export interface Project {
  version: 1;
  id: string;
  name: string;
  createdAt: number;
  updatedAt: number;
  bpm: number;
  /** Seconds into the song where bar 1 starts. */
  offset: number;
  /** Later tempo changes, in order. */
  changes: TimingPoint[];
  /** What keys 1 to 8 do: change chain, or play like every other key. */
  numberRow: 'chains' | 'pads';
  sources: Source[];
  clips: Clip[];
  /** One entry per chain: key code to pad. */
  chains: Record<string, Pad>[];
  effects: DrawnEffect[];
  takes: Take[];
}

/** How to reach the real keyboard. */
export type KeyRoute = 'auto' | 'redragon' | 'wooting' | 'keychron' | 'vial' | 'standard' | 'razer' | 'steelseries' | 'openrgb';

export interface Settings {
  keyset: string;
  room: 'auto' | 'day' | 'dark';
  volume: number;
  legends: 'letters' | 'names';
  glow: number;
  soft: boolean;
  /** Parts per beat on the Chop grid. */
  divisor: number;
  /** Copy the lights to the real keyboard. */
  keylights: boolean;
  keyRoute: KeyRoute;
  keyBrightness: number;
  /** The even light under keys that are not playing. */
  keyBase: number;
  /** Look for a new version when the app opens. */
  updates: boolean;
}
