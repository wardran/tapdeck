<script lang="ts">
  import { onMount } from 'svelte';
  import Licences from '../components/Licences.svelte';
  import type { KeyRoute } from '../lib/types';
  import { engine } from '../lib/audio';
  import { KEYSETS } from '../lib/palette';
  import { keylights } from '../lib/keylights.svelte';
  import { app } from '../lib/state.svelte';
  import { updater } from '../lib/updater.svelte';
  import { desktop, store } from '../lib/storage';

  const s = $derived(app.settings);
  let where = $state('');
  let latency = $state(0);
  let licences = $state(false);
  onMount(() => {
    void store.location().then((w) => (where = w));
    latency = engine.latency;
    const t = setInterval(() => (latency = engine.latency), 1000);
    return () => clearInterval(t);
  });
  const set = <K extends keyof typeof app.settings>(key: K, value: (typeof app.settings)[K]) => {
    app.settings[key] = value;
    app.saveSettings();
  };
  const news = $derived.by(() => {
    if (updater.problem) return ` ${updater.problem}`;
    if (updater.phase === 'latest') return " That's the newest.";
    if (updater.phase === 'checking') return ' Looking for a newer one.';
    if (updater.phase === 'loading') return ` Downloading ${updater.version}, ${Math.round(updater.done * 100)}%.`;
    return '';
  });
  const routes: { id: KeyRoute; name: string; help: string }[] = [
    { id: 'auto', name: 'Find it for me', help: 'Tries each way below in turn.' },
    { id: 'redragon', name: 'Redragon K617, K631 Pro or KS82-B', help: 'Straight over USB. Close the Redragon software first.' },
    { id: 'wooting', name: 'Wooting', help: 'Straight over USB. Nothing else needs to be open.' },
    { id: 'keychron', name: 'Keychron or Lemokey with QMK', help: "Straight over USB, so use the cable. These can't dim single keys, so resting keys are white." },
    { id: 'vial', name: 'Any keyboard with Vial', help: 'Straight over USB, so use the cable. It needs a light under each key.' },
    { id: 'standard', name: 'Windows Dynamic Lighting keyboards', help: 'Straight over USB, for any brand that follows the open standard. If the lights fight, turn off Dynamic Lighting in Windows.' },
    { id: 'razer', name: 'Razer', help: 'Needs Razer Synapse open, with Chroma Connect on.' },
    { id: 'steelseries', name: 'SteelSeries', help: 'Needs SteelSeries GG open.' },
    { id: 'openrgb', name: 'OpenRGB', help: 'For Logitech, Corsair, HyperX, ASUS and many more. Needs OpenRGB open, with its server started on the SDK Server tab.' },
  ];
  const light = $derived.by(() => {
    const l = keylights.status;
    if (l.phase === 'on') return `Lighting up your ${l.device}.${l.rate ? ` ${l.rate} updates a second.` : ''}`;
    return l.message || 'Looking for your keyboard';
  });
  const keys: [string[], string][] = [
    [['F1', 'to', 'F6'], 'Switch page. On a small keyboard, Ctrl and 1 to 6'],
    [['1', 'to', '8'], 'Change chain. Other keys can lead to more, set in Map'],
    [['Space'], 'Stop all sound and start keys from their first clip. In Chop, play or pause'],
    [['Enter'], 'Start or stop recording, in Perform'],
    [['C'], 'Cut at the playhead, in Chop. Works while the song plays'],
    [['←', '→', '↑', '↓'], 'Go through a list of clips and hear each one, in Chop and Map. Enter plays it again'],
    [['M'], 'Mute the chosen track, in Chop. S plays only that one. With no clip selected, ↑ and ↓ go to another track'],
    [['T'], 'Metronome on or off, in Chop'],
    [['A'], 'Add audio, in Chop. Right-click a track for everything you can do with it'],
    [['[', ']'], 'Fewer or more grid lines, in Chop'],
    [['1', '2'], 'Cut or select, in Chop'],
    [['Ctrl', 'A'], 'Select every clip, in Chop. J joins them, Delete removes them'],
    [['Alt'], 'Hold to ignore the grid'],
    [['Shift'], 'Hold to pick several clips or keys'],
    [['Ctrl', 'C'], 'Copy a light, in Lights. Ctrl V pastes it, Ctrl A selects every key'],
    [['Delete'], 'Remove the selected clip or track, or clear the key'],
    [['Ctrl', 'Z'], 'Undo. Add Shift to redo'],
  ];
</script>

<div class="page scroll">
  <div class="cols">
    <section>
      <h2>Keycaps</h2>
      <div class="sets">
        {#each KEYSETS as k (k.id)}
          <button aria-pressed={s.keyset === k.id} onclick={() => set('keyset', k.id)}>
            <span class="trio" style:background={k.caps[0]}><i style:background="#fff"></i><i style:background={k.caps[1]}></i><i style:background={k.caps[2]}></i></span>
            {k.name}
          </button>
        {/each}
      </div>

      <h2>Room</h2>
      <div class="seg" role="group" aria-label="Room">
        <button aria-pressed={s.room === 'auto'} onclick={() => set('room', 'auto')}>Dark on stage</button>
        <button aria-pressed={s.room === 'day'} onclick={() => set('room', 'day')}>Always bright</button>
        <button aria-pressed={s.room === 'dark'} onclick={() => set('room', 'dark')}>Always dark</button>
      </div>

      <h2>On the keys in Perform</h2>
      <div class="seg" role="group" aria-label="On the keys in Perform">
        <button aria-pressed={s.legends === 'letters'} onclick={() => set('legends', 'letters')}>Letters only</button>
        <button aria-pressed={s.legends === 'names'} onclick={() => set('legends', 'names')}>Letters and clip names</button>
      </div>

      <h2>Light</h2>
      <label>Glow around the keys
        <input type="range" min="0" max="1" step="0.01" value={s.glow} oninput={(e) => set('glow', e.currentTarget.valueAsNumber)} />
      </label>
      <label class="check"><input type="checkbox" checked={s.soft} onchange={(e) => set('soft', e.currentTarget.checked)} />
        <span>Gentle lights<br /><span class="quiet">Slows and dims changes for anyone sensitive to flashing.</span></span>
      </label>
    </section>

    <section>
      <h2>Your keyboard's lights</h2>
      {#if desktop}
        <label class="check"><input type="checkbox" checked={s.keylights} onchange={(e) => { set('keylights', e.currentTarget.checked); void keylights.apply(); }} />
          <span>Light up my real keyboard<br /><span class="quiet">For keyboards with a light under each key.</span></span>
        </label>
        {#if s.keylights}
          <label>My keyboard
            <select class="field" value={s.keyRoute} onchange={(e) => { set('keyRoute', e.currentTarget.value as KeyRoute); void keylights.apply(); }}>
              {#each routes as k (k.id)}<option value={k.id}>{k.name}</option>{/each}
            </select>
          </label>
          <p class="quiet">{routes.find((k) => k.id === s.keyRoute)?.help}</p>
          <p class="state" class:on={keylights.status.phase === 'on'} aria-live="polite">{light}</p>
          <label>Brightness of effects
            <input type="range" min="0.2" max="1" step="0.01" value={s.keyBrightness} oninput={(e) => { set('keyBrightness', e.currentTarget.valueAsNumber); keylights.rest(); }} />
          </label>
          <label>Light under resting keys
            <input type="range" min="0" max="0.6" step="0.01" value={s.keyBase} oninput={(e) => { set('keyBase', e.currentTarget.valueAsNumber); keylights.rest(); }} />
          </label>
        {:else if keylights.status.phase === 'failed'}
          <p class="state">{light}</p>
        {/if}
      {:else}
        <p class="quiet">The desktop app can copy the lights to an RGB keyboard. A browser can't.</p>
      {/if}

      <h2>Sound</h2>
      <label>Volume {Math.round(s.volume * 100)}%
        <input type="range" min="0" max="1.2" step="0.01" value={s.volume} oninput={(e) => set('volume', e.currentTarget.valueAsNumber)} />
      </label>
      <p class="quiet">Sound reaches your output about {latency} ms after a key press. Bluetooth headphones add much more, so use wired ones or speakers to play in time.</p>

      <h2>Keyboard</h2>
      <p class="quiet">Letters update to match your layout as you type. If some chords go silent, your keyboard can't report those keys together. Most gaming keyboards can.</p>
      <dl>
        {#each keys as [k, what] (what)}
          <dt>{#each k as part}{#if part === 'to'}{' to '}{:else}<kbd>{part}</kbd>{' '}{/if}{/each}</dt>
          <dd>{what}</dd>
        {/each}
      </dl>

      {#if updater.current}
        <h2>Updates</h2>
        <p aria-live="polite">You have Tapdeck {updater.current}.{news}</p>
        {#if updater.can}
          <div class="row">
            {#if updater.phase === 'found' || updater.phase === 'ready'}
              <button class="btn main" onclick={() => { updater.later = false; void updater.install(); }}>{updater.phase === 'ready' ? 'Restart now' : `Update to ${updater.version}`}</button>
            {:else}
              <button class="btn" disabled={updater.phase !== 'idle' && updater.phase !== 'latest'} onclick={() => updater.check()}>Look for updates</button>
            {/if}
          </div>
          <label class="check"><input type="checkbox" checked={s.updates} onchange={(e) => set('updates', e.currentTarget.checked)} />
            <span>Look by itself<br /><span class="quiet">Asks GitHub when Tapdeck opens and every few hours. Nothing about you or your projects is sent.</span></span>
          </label>
        {:else}
          <p class="quiet">Only the Windows app can update itself.</p>
        {/if}
      {/if}

      <h2>Projects</h2>
      <p class="quiet path">Saved automatically in {where}</p>

      <h2>Licences</h2>
      <p class="quiet">Tapdeck is built with free work by other people, like the stem splitter and the lettering.</p>
      <button class="btn" onclick={() => (licences = true)}>See who made what</button>
    </section>
  </div>
</div>

{#if licences}<Licences onclose={() => (licences = false)} />{/if}

<style>
  .page { height: 100%; padding: 22px 40px 48px; }
  .cols { display: grid; grid-template-columns: repeat(2, minmax(0, 500px)); gap: 72px; }
  section { display: grid; gap: 12px; align-content: start; justify-items: start; }
  h2:not(:first-child) { margin-top: 24px; }
  .sets { display: grid; grid-template-columns: repeat(4, 1fr); gap: 12px; width: 100%; }
  .sets button { border: 0; background: none; padding: 0 0 4px; border-radius: 12px; font-weight: 600; }
  .trio { display: flex; justify-content: center; gap: 5px; padding: 20px 8px; border-radius: 12px; margin-bottom: 6px; box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--ink) 22%, transparent); }
  .trio i { width: 23px; height: 23px; border-radius: 6px; box-shadow: 0 3px 0 rgb(0 0 0 / 0.22); }
  .sets button[aria-pressed='true'] .trio { box-shadow: 0 0 0 3.5px var(--ink); }
  label { width: 100%; font-weight: 600; }
  label .quiet { font-weight: 500; }
  .check { display: flex; gap: 12px; align-items: flex-start; }
  .check input { width: 19px; height: 19px; accent-color: var(--ink); }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 9px 20px; margin: 4px 0 0; }
  dt { white-space: nowrap; }
  dd { margin: 0; }
  select { display: block; width: 100%; margin-top: 4px; font-weight: 600; }
  .state { padding: 9px 14px; border-radius: 9px; background: var(--panel); font-weight: 600; width: 100%; }
  .state.on { background: var(--accent); color: var(--on-accent); }
  .path { -webkit-user-select: text; user-select: text; word-break: break-word; }
</style>
