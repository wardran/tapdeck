import { invoke } from '@tauri-apps/api/core';
import type { Frame } from './lights';
import { KEYS as PADS, chainOf } from './keys';
import { player } from './player.svelte';
import { app } from './state.svelte';
import { desktop } from './storage';

/** Same keys, same order as KEYS in src-tauri/src/keylights/mod.rs. */
const KEYS = [
  'Escape', 'Digit1', 'Digit2', 'Digit3', 'Digit4', 'Digit5', 'Digit6', 'Digit7', 'Digit8', 'Digit9', 'Digit0', 'Minus', 'Equal', 'Backspace',
  'Tab', 'KeyQ', 'KeyW', 'KeyE', 'KeyR', 'KeyT', 'KeyY', 'KeyU', 'KeyI', 'KeyO', 'KeyP', 'BracketLeft', 'BracketRight', 'Backslash',
  'CapsLock', 'KeyA', 'KeyS', 'KeyD', 'KeyF', 'KeyG', 'KeyH', 'KeyJ', 'KeyK', 'KeyL', 'Semicolon', 'Quote', 'Enter',
  'ShiftLeft', 'KeyZ', 'KeyX', 'KeyC', 'KeyV', 'KeyB', 'KeyN', 'KeyM', 'Comma', 'Period', 'Slash', 'ShiftRight',
  'ControlLeft', 'MetaLeft', 'AltLeft', 'Space', 'AltRight', 'Fn', 'ContextMenu', 'ControlRight',
];
const PLACE = PADS.map((k) => KEYS.indexOf(k.code));
const ENTER = KEYS.indexOf('Enter');
const SPACE = KEYS.indexOf('Space');
const GAP = 33;

export interface Status {
  phase: 'off' | 'looking' | 'on' | 'failed';
  device: string;
  message: string;
  rate: number;
}

const off: Status = { phase: 'off', device: '', message: '', rate: 0 };

/** Copies the lights on screen to the real keyboard. */
class KeyLights {
  status = $state<Status>(off);
  private last = 0;
  private timer?: ReturnType<typeof setTimeout>;
  private waiting?: Uint8Array;
  private sending = false;
  private poll?: ReturnType<typeof setInterval>;

  /** Call once at launch, and whenever the switch in Settings moves. */
  async apply() {
    if (!desktop) return;
    clearInterval(this.poll);
    try {
      if (app.settings.keylights) {
        await invoke('keylights_start', { route: app.settings.keyRoute });
        this.rest();
        await this.refresh();
        this.poll = setInterval(() => void this.refresh(), 1000);
      } else {
        await invoke('keylights_stop');
        this.status = off;
      }
    } catch (e) {
      this.status = { ...off, phase: 'failed', message: String(e) };
    }
  }

  private async refresh() {
    const s = await invoke<Status>('keylights_status');
    this.status = s;
    if (s.phase !== 'failed') return;
    clearInterval(this.poll);
    app.toast(s.message, true);
    // Off for good, or the keyboard would drop out again every time Tapdeck opens.
    app.settings.keylights = false;
    app.saveSettings();
  }

  get active() {
    return desktop && app.settings.keylights;
  }

  /** Shows one frame from the on-screen keyboard. */
  push(frame: Frame, chainKeys: boolean) {
    if (!this.active) return;
    const { keyBrightness, keyBase } = app.settings;
    const out = new Uint8Array(KEYS.length * 3).fill(Math.round(keyBase * 255));
    const set = (i: number, r: number, g: number, b: number) => {
      out[i * 3] = r * 255;
      out[i * 3 + 1] = g * 255;
      out[i * 3 + 2] = b * 255;
    };
    PLACE.forEach((at, i) => {
      const [r, g, b] = [frame[i * 3], frame[i * 3 + 1], frame[i * 3 + 2]];
      const level = Math.max(r, g, b);
      if (level < 0.01) return;
      // Same curve as the keys on screen, melting into the resting light as it fades.
      const a = Math.min(1, level ** 0.45 * 1.08);
      const mix = (v: number) => (v / level) * a * keyBrightness + keyBase * (1 - a);
      set(at, mix(r), mix(g), mix(b));
    });
    const p = app.project;
    const accent = (i: number) => set(i, keyBrightness, 0.7 * keyBrightness, 0.12 * keyBrightness);
    if (chainKeys && p?.numberRow === 'chains') {
      const at = PADS.findIndex((k) => chainOf(k.code) === app.chain);
      if (at >= 0) accent(PLACE[at]);
    }
    if (player.stopping) accent(SPACE);
    if (player.recording) set(ENTER, keyBrightness, 0, 0);
    this.queue(out);
  }

  /** An even light, for pages without a keyboard. */
  rest() {
    if (this.active) this.queue(new Uint8Array(KEYS.length * 3).fill(Math.round(app.settings.keyBase * 255)));
  }

  /** Sends at most 30 a second, and always the last one. */
  private queue(frame: Uint8Array) {
    this.waiting = frame;
    if (this.timer) return;
    this.timer = setTimeout(() => void this.flush(), Math.max(0, this.last + GAP - performance.now()));
  }

  private async flush() {
    this.timer = undefined;
    if (this.sending || !this.waiting) return;
    const frame = this.waiting;
    this.waiting = undefined;
    this.sending = true;
    this.last = performance.now();
    try {
      await invoke('keylights_frame', frame);
    } catch {
      /* the status line says what is wrong */
    }
    this.sending = false;
    if (this.waiting) this.queue(this.waiting);
  }
}

export const keylights = new KeyLights();
