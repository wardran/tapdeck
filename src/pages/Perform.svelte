<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onMount } from 'svelte';
  import Chains from '../components/Chains.svelte';
  import Keyboard from '../components/Keyboard.svelte';
  import NoProject from '../components/NoProject.svelte';
  import { player } from '../lib/player.svelte';
  import { CHAINS } from '../lib/keys';
  import { metronome } from '../lib/metronome.svelte';
  import { SNAPS } from '../lib/snap';
  import { app } from '../lib/state.svelte';
  import { canExport, desktop } from '../lib/storage';
  import type { Take } from '../lib/types';
  import { time } from '../lib/util';

  const p = $derived(app.project);
  const takes = $derived<Take[]>([...(player.song ? [player.song] : []), ...(p?.takes ?? [])]);
  const mapped = $derived(p?.chains.some((c) => Object.keys(c).length));
  let elapsed = $state(0);
  /** The take whose snap choices are open. */
  let snapping = $state<string>();

  $effect(() => {
    if (!player.recording) return;
    const from = performance.now();
    elapsed = 0;
    const t = setInterval(() => (elapsed = (performance.now() - from) / 1000), 200);
    return () => clearInterval(t);
  });

  // Undo can take away the take that is playing, and its Stop button with it.
  $effect(() => {
    if (player.playing && !takes.some((t) => t.id === player.playing)) player.stopTake();
  });

  function remove(take: Take) {
    p!.takes = p!.takes.filter((t) => t.id !== take.id);
    app.commit();
    app.toast(`Deleted "${take.name}". Undo brings it back.`);
  }

  /** Changes how a take snaps, and plays it so the difference can be heard. */
  function snap(take: Take, lines?: number) {
    take.snap = lines;
    app.commit();
    if (!player.recording) player.playTake(take);
  }

  /** Brings a whole take into view. Moves only the row. */
  function reveal(el: Element) {
    const card = el.closest('li')!;
    const row = card.parentElement!;
    const over = card.getBoundingClientRect().right - row.getBoundingClientRect().right;
    if (over > 0) row.scrollLeft += over + 4;
  }

  async function fullscreen(on: boolean) {
    app.full = on;
    try {
      if (desktop) await getCurrentWindow().setFullscreen(on);
      else if (on) await document.documentElement.requestFullscreen();
      else if (document.fullscreenElement) await document.exitFullscreen();
    } catch {
      /* the stage still fills the window */
    }
  }

  onMount(() => {
    player.updateHint();
    const changed = () => { if (!desktop && !document.fullscreenElement) app.full = false; };
    document.addEventListener('fullscreenchange', changed);
    return () => {
      document.removeEventListener('fullscreenchange', changed);
      if (app.full) void fullscreen(false);
      metronome.off();
    };
  });

  function keydown(e: KeyboardEvent) {
    if (e.target instanceof HTMLInputElement) return;
    if (e.code === 'Escape' && app.full) void fullscreen(false);
    if (e.code === 'Enter' && p && !(e.target as HTMLElement).matches?.('button:focus-visible')) {
      e.preventDefault();
      if (player.recording) player.finish();
      else player.record();
    }
  }
</script>

<svelte:window onkeydown={keydown} />

{#if !p}
  <NoProject what="Perform is where you play." />
{:else}
  <div class="stage" class:full={app.full}>
    <div class="row bar">
      {#if player.recording}
        <button class="btn rec on" onclick={() => player.finish()}><i></i>Stop recording <span class="num">{time(elapsed)}</span></button>
      {:else}
        <button class="btn rec" disabled={!mapped} onclick={() => player.record()}><i></i>Record <kbd>Enter</kbd></button>
      {/if}
      <button class="btn" aria-pressed={player.showHint} disabled={!player.song} onclick={() => { player.showHint = !player.showHint; player.updateHint(); }}>Show the next key</button>
      <button class="btn metro" aria-pressed={metronome.on} disabled={player.recording} title="Clicks at {Math.round(p.bpm * 100) / 100} BPM, the tempo from Chop. It isn't recorded" onclick={() => metronome.toggle()}>
        Metronome <span aria-hidden="true">{#each [0, 1, 2, 3] as i}<i class:lit={metronome.beat === i}></i>{/each}</span>
      </button>
      <span class="grow"></span>
      {#if p.numberRow === 'pads' || p.chains.length > CHAINS}<Chains line />{/if}
      <button class="btn" disabled={!app.canUndo || player.recording} onclick={() => app.undo()}>Undo</button>
      <button class="btn" onclick={() => fullscreen(!app.full)}>{app.full ? 'Leave full screen' : 'Full screen'}</button>
    </div>

    <div class="board">
      <Keyboard board={player.board} pads={p.chains[app.chain]} dimEmpty names={app.settings.legends === 'names'} down={player.down} space
        hint={player.showHint ? player.hint : undefined}
        ondown={(code) => player.press(code)} onup={(code) => player.release(code)} onspace={() => player.stopKey()}
      />
      {#if !mapped}
        <div class="empty"><h1>No clips on the keys yet</h1><button class="btn main" onclick={() => (app.page = p.clips.length ? 'map' : 'chop')}>{p.clips.length ? 'Go to Map' : 'Go to Chop'}</button></div>
      {/if}
    </div>

    <ul class="takes scroll" aria-label="Takes">
      {#each takes as t (t.id)}
        {@const on = player.playing === t.id}
        <li class:on style:--done={on ? Math.min(1, player.position / t.duration) : 0}>
          <button class="btn small" onclick={() => (on ? player.stopTake() : player.playTake(t))}>{on ? 'Stop' : 'Play'}</button>
          <div class="about">
            {#if t.id === 'song'}
              <span class="cut">{t.name}</span>
            {:else}
              <input value={t.name} maxlength="40" aria-label="Take name" onchange={(e) => { t.name = e.currentTarget.value.trim() || t.name; app.commit(); }} onkeydown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }} />
            {/if}
            <span class="quiet num">{on ? `${time(player.position)} of ` : ''}{time(t.duration)}</span>
          </div>
          {#if snapping === t.id}
            <div class="seg" role="group" aria-label="Snap {t.name} to the beat" {@attach reveal}>
              <button aria-pressed={!t.snap} onclick={() => snap(t)}>As played</button>
              {#each SNAPS as n (n)}<button aria-pressed={t.snap === n} title={n === 1 ? 'To every beat' : `To ${n} lines a beat, like 1/${n} in Chop`} onclick={() => snap(t, n)}>1/{n}</button>{/each}
            </div>
            <button class="btn small" onclick={() => (snapping = undefined)}>Done</button>
          {:else}
            {#if t.id !== 'song'}<button class="btn small flat" title="Moves what you played onto the beat. You can always go back" onclick={() => (snapping = t.id)}>{t.snap ? `Snap 1/${t.snap}` : 'Snap'}</button>{/if}
            {#if canExport}<button class="btn small flat" onclick={() => player.exportTake(t)}>Save as WAV</button>{/if}
            {#if t.id !== 'song'}<button class="btn small flat bad" onclick={() => remove(t)}>Delete</button>{/if}
          {/if}
        </li>
      {/each}
    </ul>
  </div>
{/if}

<style>
  .stage { height: 100%; display: flex; flex-direction: column; gap: 14px; padding: 10px 24px 18px; background: var(--desk); transition: background 500ms; }
  .full { position: fixed; inset: 0; z-index: 20; }
  .board { flex: 1; min-height: 0; display: grid; place-items: center; position: relative; container-type: size; }
  .board > :global(.wrap) { width: min(96cqw, 238cqh); }
  .rec i { width: 12px; height: 12px; border-radius: 50%; background: #ff2b48; }
  .rec.on { background: #ff2b48; color: #240007; }
  .rec.on i { background: #240007; border-radius: 3px; }
  .metro span { display: flex; gap: 4px; }
  .metro i { width: 7px; height: 7px; border-radius: 50%; background: currentColor; opacity: 0.3; }
  .metro i.lit { opacity: 1; }
  /* It can't change while recording, but its beats have to stay easy to see. */
  .metro:disabled[aria-pressed='true'] { opacity: 1; }
  .empty { position: absolute; display: grid; gap: 14px; justify-items: center; padding: 28px 40px; border-radius: 16px; background: var(--panel); }
  .takes { display: flex; gap: 12px; padding: 4px 2px 6px; }
  li { flex: none; display: flex; align-items: center; gap: 12px; padding: 10px 10px 10px 12px; border-radius: 12px; position: relative; overflow: hidden; background: var(--panel); }
  li::after { content: ''; position: absolute; left: 0; bottom: 0; height: 3px; width: 100%; background: var(--accent); transform: scaleX(var(--done)); transform-origin: left; }
  .takes .seg button { padding-inline: 8px; font-size: 14px; }
  .about { display: grid; min-width: 96px; max-width: 170px; line-height: 1.25; font-weight: 650; }
  .about input { width: 120px; border: 0; background: none; padding: 0; font-weight: 650; border-radius: 3px; user-select: text; -webkit-user-select: text; }
  .about .quiet { font-weight: 500; font-size: 14px; }
</style>
