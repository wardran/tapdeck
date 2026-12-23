import { Channel, invoke } from '@tauri-apps/api/core';
import { player } from './player.svelte';
import { app } from './state.svelte';
import { desktop } from './storage';

const HOURS = 3_600_000;

type Phase = 'idle' | 'checking' | 'latest' | 'found' | 'loading' | 'ready' | 'closing';

/** Looks for new versions on GitHub, and installs one when the user says so. */
class Updater {
  /** This version. Empty in a browser. */
  current = $state('');
  /** Only the Windows app can replace itself. */
  can = $state(false);
  phase = $state<Phase>('idle');
  version = $state('');
  notes = $state('');
  /** 0 to 1, while it downloads. */
  done = $state(0);
  problem = $state('');
  /** The user said later. It stays in Settings, and asks again next time the app opens. */
  later = $state(false);

  /** Call once at launch. */
  async start() {
    if (!desktop) return;
    [this.current, this.can] = await invoke<[string, boolean]>('update_about');
    if (!this.can) return;
    // Let the app settle first.
    setTimeout(() => void this.look(), 3000);
    setInterval(() => void this.look(), 4 * HOURS);
  }

  /** The quiet look: no word when offline or up to date. */
  private async look() {
    if (!app.settings.updates || (this.phase !== 'idle' && this.phase !== 'latest')) return;
    await this.check();
    this.problem = '';
  }

  async check() {
    if (this.phase === 'checking' || this.phase === 'loading' || this.phase === 'closing') return;
    this.phase = 'checking';
    this.problem = '';
    try {
      const found = await invoke<{ version: string; notes: string } | null>('update_check');
      if (found) {
        if (found.version !== this.version) this.later = false;
        this.version = found.version;
        this.notes = found.notes;
      }
      this.phase = found ? 'found' : 'latest';
    } catch (e) {
      this.phase = 'idle';
      this.problem = String(e);
    }
  }

  /** Something that closing the app would cut short. */
  get inTheMiddle() {
    return player.recording || !!app.splitting || !!app.busy;
  }

  async install() {
    if (this.phase === 'ready') return this.restart();
    if (this.phase !== 'found') return;
    this.phase = 'loading';
    this.later = false;
    this.done = 0;
    this.problem = '';
    const progress = new Channel<number>();
    progress.onmessage = (p) => (this.done = p);
    try {
      await invoke('update_download', { progress });
    } catch (e) {
      this.phase = 'found';
      this.problem = String(e);
      return;
    }
    this.phase = 'ready';
    if (!this.inTheMiddle) await this.restart();
  }

  private async restart() {
    this.phase = 'closing';
    this.problem = '';
    player.stopAll();
    if (player.recording) player.finish();
    await app.flush();
    if (app.saving === 'failed') {
      this.phase = 'ready';
      this.problem = 'Your project could not be saved, so the update is waiting. Save it first, then try again.';
      return;
    }
    try {
      await invoke('update_install');
    } catch (e) {
      // Fetch it again from the start.
      this.phase = 'found';
      this.problem = String(e);
    }
  }
}

export const updater = new Updater();
