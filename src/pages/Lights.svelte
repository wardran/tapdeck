<script lang="ts">
  import Chains from '../components/Chains.svelte';
  import EffectTile from '../components/EffectTile.svelte';
  import Keyboard from '../components/Keyboard.svelte';
  import NoProject from '../components/NoProject.svelte';
  import Swatches from '../components/Swatches.svelte';
  import { onMount } from 'svelte';
  import { EFFECTS } from '../lib/lights';
  import { KEYS } from '../lib/keys';
  import { player } from '../lib/player.svelte';
  import { app } from '../lib/state.svelte';
  import type { DrawnEffect, Light } from '../lib/types';
  import { clamp, plural, uid } from '../lib/util';

  const p = $derived(app.project);
  const pads = $derived(p?.chains[app.chain] ?? {});
  let picked = $state<string[]>([]);
  const targets = $derived(picked.filter((c) => pads[c]));
  const first = $derived(targets.length ? pads[targets[targets.length - 1]] : undefined);
  const look = $derived<Light>(first?.light ?? { effect: 'ripple', color: 7, color2: 10, speed: 1 });
  const legend = (code: string) => app.legends[code] ?? KEYS.find((k) => k.code === code)?.label ?? '';

  function change(part: Partial<Light>, save = true) {
    for (const code of targets) Object.assign(pads[code].light, part);
    if (part.effect || part.speed) app.lastLight = { effect: part.effect ?? look.effect, speed: part.speed ?? look.speed };
    if (save) app.commit();
    if (save && targets.length) demo();
  }

  /** Shows the look on the board without playing the sound. */
  function demo() {
    const code = targets[targets.length - 1];
    const drawn = p!.effects.find((e) => e.id === pads[code].light.effect);
    player.board.strike(code, $state.snapshot(pads[code].light), drawn);
    player.board.release(code);
  }

  function shuffle() {
    const effects = [...EFFECTS.map((e) => e.id as string), ...p!.effects.map((e) => e.id)].filter((e) => e !== 'flash' && e !== 'glow');
    const codes = targets.length > 1 ? targets : Object.keys(pads);
    const base = Math.floor(Math.random() * 12);
    for (const code of codes) {
      const color = (base + Math.floor(Math.random() * 5)) % 12;
      Object.assign(pads[code].light, { effect: effects[Math.floor(Math.random() * effects.length)], color, color2: (color + 2 + Math.floor(Math.random() * 4)) % 12 });
    }
    app.commit();
  }

  function tap(code: string, shift: boolean) {
    if (player.isChainKey(code) || editing) return false;
    picked = shift ? (picked.includes(code) ? picked.filter((c) => c !== code) : [...picked, code]) : [code];
    app.selectedKey = code;
    return false;
  }

  // Drawing a light show
  let editing = $state<string>();
  const show = $derived(p?.effects.find((e) => e.id === editing));
  let at = $state(0);
  let brush = $state(7);
  let erase = false;
  let rolling = $state(false);

  function draw(e?: DrawnEffect) {
    player.stopAll();
    if (e) {
      editing = e.id;
    } else {
      const made = { id: uid('e'), name: `Show ${p!.effects.length + 1}`, fps: 12, frames: [{}, {}, {}, {}] };
      p!.effects.push(made);
      editing = made.id;
      if (targets.length) change({ effect: made.id });
      else app.commit();
    }
    at = 0;
  }

  function paint(code: string, begin: boolean) {
    const frame = show?.frames[at];
    if (!frame) return;
    if (begin) erase = frame[code] === brush;
    if (erase) delete frame[code];
    else frame[code] = brush;
  }

  $effect(() => {
    if (!rolling || !show) return;
    const t = setInterval(() => (at = (at + 1) % show.frames.length), 1000 / show.fps);
    return () => clearInterval(t);
  });

  function removeShow(e: DrawnEffect) {
    for (const chain of p!.chains) for (const code in chain) if (chain[code].light.effect === e.id) chain[code].light.effect = 'glow';
    p!.effects = p!.effects.filter((x) => x.id !== e.id);
    editing = undefined;
    app.commit();
  }

  onMount(() => {
    if (app.selectedKey) picked = [app.selectedKey];
    app.keyTap = (code, shift) => {
      if (editing) return true;
      return tap(code, shift);
    };
    const up = () => { if (painting) { painting = false; app.commit(); } };
    addEventListener('pointerup', up);
    return () => {
      app.keyTap = undefined;
      removeEventListener('pointerup', up);
    };
  });
  let painting = false;
</script>

{#if !p}
  <NoProject what="Lights is where you choose what each key does to the board." />
{:else if show}
  <div class="page">
    <div class="centre">
      <Keyboard cells={show.frames[at]} chainKeys={false}
        ondown={(code) => { rolling = false; painting = true; paint(code, true); }}
        onenter={(code) => { if (painting) paint(code, false); }}
      />
      <div class="frames scroll" role="group" aria-label="Frames">
        {#each show.frames as f, i (i)}
          <button class="frame" aria-pressed={i === at} aria-label="Frame {i + 1}" onclick={() => { rolling = false; at = i; }}>
            <svg viewBox="0 0 12.5 4" aria-hidden="true">{#each KEYS as k (k.code)}<rect x={k.x + 0.06} y={k.row + 0.06} width="0.88" height="0.88" rx="0.2" fill={f[k.code] === undefined ? '#2b3164' : `var(--p${f[k.code]})`} />{/each}</svg>
            {i + 1}
          </button>
        {/each}
      </div>
      <div class="row mid">
        <button class="btn main" onclick={() => (rolling = !rolling)}>{rolling ? 'Stop' : 'Play'}</button>
        <button class="btn" disabled={show.frames.length >= 64} onclick={() => { show.frames.splice(at + 1, 0, {}); at++; app.commit(); }}>Add frame</button>
        <button class="btn" disabled={show.frames.length >= 64} onclick={() => { show.frames.splice(at + 1, 0, { ...show.frames[at] }); at++; app.commit(); }}>Copy frame</button>
        <button class="btn" onclick={() => { show.frames[at] = {}; app.commit(); }}>Empty frame</button>
        <button class="btn bad" disabled={show.frames.length < 2} onclick={() => { show.frames.splice(at, 1); at = clamp(at, 0, show.frames.length - 1); app.commit(); }}>Delete frame</button>
      </div>
    </div>
    <aside class="panel scroll">
      <h2>Draw a light show</h2>
      <p class="quiet">Click or drag across keys to colour them. Click a key again to turn it off. Frames play in order when the key is pressed.</p>
      <label class="group">Name <input class="field" maxlength="40" value={show.name} onchange={(e) => { show.name = e.currentTarget.value.trim() || show.name; app.commit(); }} /></label>
      <div class="group"><span>Colour</span><Swatches label="Colour" value={brush} onpick={(i) => (brush = i)} /></div>
      <label class="group">{show.fps} frames a second
        <input type="range" min="2" max="30" step="1" bind:value={show.fps} onchange={() => app.commit()} />
      </label>
      <button class="btn main" onclick={() => { rolling = false; editing = undefined; }}>Done</button>
      <button class="btn flat bad" onclick={() => { rolling = false; removeShow(show); }}>Delete this light show</button>
    </aside>
  </div>
{:else}
  <div class="page">
    <div class="centre">
      <div class="row top">
        <Chains />
        <div class="row acts">
        <button class="btn small" disabled={!Object.keys(pads).length} onclick={() => (picked = Object.keys(pads))}>Select every key</button>
        <button class="btn small" disabled={!Object.keys(pads).length} onclick={shuffle}>Shuffle lights</button>
        <button class="btn small" disabled={!app.canUndo} onclick={() => app.undo()}>Undo</button>
        </div>
      </div>
      <Keyboard board={player.board} {pads} dimEmpty down={player.down} selected={picked}
        ondown={(code, e) => { tap(code, e.shiftKey); if (!e.shiftKey) player.press(code); }}
        onup={(code) => player.release(code)}
      />
    </div>
    <aside class="panel scroll">
      {#if targets.length}
        <h2>{targets.length === 1 ? `Light for ${legend(targets[0])}` : `Light for ${plural(targets.length, 'key')}`}</h2>
      {:else}
        <h2>{picked.length ? `${legend(picked[picked.length - 1])} has no clip yet` : 'Press a key to light it'}</h2>
        <p class="quiet">{picked.length ? 'Put a clip on it in Map, then choose its light here.' : 'Hold Shift to choose more than one.'}</p>
      {/if}
      <fieldset disabled={!targets.length}>
        <div class="tiles">
          {#each EFFECTS as e (e.id)}
            <EffectTile name={e.name} light={{ ...look, effect: e.id }} on={targets.length > 0 && look.effect === e.id} onpick={() => change({ effect: e.id })} />
          {/each}
          {#each p.effects as e (e.id)}
            <EffectTile name={e.name} light={{ ...look, effect: e.id }} drawn={e} on={targets.length > 0 && look.effect === e.id} onpick={() => change({ effect: e.id })} />
          {/each}
        </div>
        <div class="group"><span>Starts as</span><Swatches label="First colour" value={look.color} onpick={(i) => change({ color: i })} /></div>
        <div class="group"><span>Fades to</span><Swatches label="Second colour" value={look.color2} onpick={(i) => change({ color2: i })} /></div>
        <label class="group">Speed
          <input type="range" min="0.4" max="2.5" step="0.05" value={look.speed} onchange={(e) => change({ speed: e.currentTarget.valueAsNumber })} />
        </label>
      </fieldset>
      <div class="row">
        <button class="btn grow" onclick={() => draw()}>Draw your own</button>
        {#if p.effects.find((e) => e.id === look.effect)}
          <button class="btn grow" onclick={() => draw(p.effects.find((e) => e.id === look.effect))}>Edit this show</button>
        {/if}
      </div>
    </aside>
  </div>
{/if}

<style>
  .page { height: 100%; display: grid; grid-template-columns: minmax(0, 1fr) 360px; gap: 26px; padding: 10px 24px 22px; }
  .panel { background: var(--panel); border-radius: 14px; padding: 18px; display: flex; flex-direction: column; gap: 14px; min-height: 0; }
  .centre { display: flex; flex-direction: column; justify-content: center; gap: 22px; min-width: 0; }
  .top { gap: 10px 8px; flex-wrap: wrap; }
  .acts { gap: 8px; margin-left: auto; }
  .mid { justify-content: center; flex-wrap: wrap; }
  fieldset { border: 0; margin: 0; padding: 0; display: grid; gap: 14px; }
  fieldset:disabled { opacity: 0.45; }
  .tiles { display: grid; grid-template-columns: repeat(3, 1fr); gap: 4px; margin: 0 -6px; }
  .group { display: grid; gap: 6px; font-weight: 600; }
  .frames { display: flex; gap: 8px; padding: 4px 4px 8px; }
  .frame { flex: none; width: 104px; border: 0; border-radius: 9px; padding: 6px 6px 3px; background: var(--raised); font-weight: 600; font-size: 13px; }
  .frame svg { display: block; width: 100%; background: #0b0d2a; border-radius: 5px; padding: 3px; margin-bottom: 2px; }
  .frame[aria-pressed='true'] { background: var(--accent); color: var(--on-accent); }
  .frame {
    --p0: #ff2b48; --p1: #ff7a1c; --p2: #ffb414; --p3: #ffe636; --p4: #9df23a; --p5: #1cdc6a; --p6: #27f0bd;
    --p7: #1fcbff; --p8: #2f6dff; --p9: #7d42ff; --p10: #dc35ff; --p11: #ff4fa4; --p12: #ffffff;
  }
</style>
