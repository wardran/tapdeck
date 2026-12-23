<script lang="ts">
  import { onMount } from 'svelte';
  import Chains from '../components/Chains.svelte';
  import Keyboard from '../components/Keyboard.svelte';
  import NoProject from '../components/NoProject.svelte';
  import { engine } from '../lib/audio';
  import { reveal, stepIn } from '../lib/cliplist';
  import { drag } from '../lib/drag.svelte';
  import { KEYS } from '../lib/keys';
  import { hex } from '../lib/palette';
  import { player } from '../lib/player.svelte';
  import { app } from '../lib/state.svelte';
  import type { Clip } from '../lib/types';
  import { plural } from '../lib/util';

  const p = $derived(app.project);
  const pad = $derived(app.selectedKey ? app.pad(app.selectedKey) : undefined);
  let show = $state<'all' | 'free'>('all');
  const unplaced = $derived(p?.clips.filter((c) => !app.placed.has(c.id)) ?? []);
  const shown = $derived(show === 'free' ? unplaced : (p?.clips ?? []));
  const armed = $derived(app.selectedClips.map((id) => app.clipById.get(id)).filter((c): c is Clip => !!c));
  const legend = (code: string) => app.legends[code] ?? KEYS.find((k) => k.code === code)?.label ?? '';
  const hear = (c: Clip) => engine.play(c.source, c.start, c.end, undefined, 1, [c]);

  let bin = $state<HTMLElement>();
  let turns = $state<HTMLElement>();
  /** Where the arrow keys are in the list of clips. It stays when the clip is put on a key. */
  let last = $state<string>();
  /** Set while the arrow keys go through the clips of the selected key instead. */
  let turn = $state<number>();
  $effect(() => {
    void [app.selectedKey, app.chain, pad?.clips.length];
    turn = undefined;
  });

  function hearTurn(i: number) {
    const c = app.clipById.get(pad?.clips[i] ?? '');
    if (!c) return;
    turn = i;
    hear(c);
  }

  /** Goes to the clip an arrow key leads to, and plays it. */
  function browse(code: string): boolean {
    if (turn !== undefined && turns) {
      const to = stepIn(turns, turn, code);
      if (to === undefined) return false;
      if (to !== turn) hearTurn(to);
      reveal(turns, to);
      return true;
    }
    if (!bin) return false;
    const at = app.selectedClips.at(-1) ?? last;
    const from = shown.findIndex((c) => c.id === at);
    let to = stepIn(bin, from, code);
    if (from < 0 && at && code.startsWith('Arrow')) {
      // It was put on a key and left the list, so carry on with the one after it.
      const order = p!.clips.findIndex((c) => c.id === at);
      to = shown.findIndex((c) => p!.clips.indexOf(c) > order);
      if (to < 0) to = shown.length - 1;
    }
    if (to === undefined || !shown[to]) return false;
    const c = shown[to];
    if (to === from && app.selectedClips.includes(c.id)) return true;
    last = c.id;
    app.selectedClips = [c.id];
    hear(c);
    reveal(bin, to);
    return true;
  }

  const modes = [
    { id: 'once', name: 'Play through', help: 'Plays to the end of the clip.' },
    { id: 'hold', name: 'While held', help: 'Stops when you let go.' },
    { id: 'loop', name: 'Loop', help: 'Repeats until you press the key again.' },
  ] as const;

  /** Puts the armed clips on a key, then lines up the next free one. */
  function place(code: string, add: boolean) {
    const ids = app.selectedClips;
    const last = p!.clips.findIndex((c) => c.id === ids.at(-1));
    app.assign(code, ids, add);
    const next = p!.clips.slice(last + 1).find((c) => !app.placed.has(c.id));
    app.selectedClips = next && ids.length === 1 ? [next.id] : [];
    document.querySelector(`[data-clip="${next?.id}"]`)?.scrollIntoView({ block: 'nearest' });
  }

  function tap(code: string, shift: boolean): boolean {
    if (player.isChainKey(code)) return false;
    if (armed.length) {
      place(code, shift);
      player.press(code);
      return true;
    }
    app.selectedKey = code;
    return false;
  }

  function keydown(e: KeyboardEvent) {
    if (e.target instanceof HTMLInputElement && e.target.type !== 'range') return;
    if (e.code === 'Escape') {
      app.selectedClips = [];
      turn = undefined;
    }
    if (!(e.target instanceof HTMLInputElement) && !app.busy && !app.confirm && !e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey) {
      if (browse(e.code)) e.preventDefault();
      else if (e.code === 'Enter' && !(e.target as HTMLElement).matches?.('button:focus-visible')) {
        if (turn !== undefined) hearTurn(turn);
        else if (armed.length === 1) hear(armed[0]);
      }
    }
    if ((e.code === 'Delete' || e.code === 'Backspace') && app.selectedKey && pad) app.clearPad(app.selectedKey);
  }

  onMount(() => {
    app.selectedClips = [];
    app.keyTap = tap;
    return () => {
      app.keyTap = undefined;
      engine.stopPreview();
    };
  });
</script>

<svelte:window onkeydown={keydown} />

{#if !p}
  <NoProject what="Map is where you decide which key plays what." />
{:else}
  <div class="page">
    <aside class="panel bin">
      <div class="row"><h2 class="grow">Clips</h2>
        <div class="seg" role="group" aria-label="Which clips to list">
          <button aria-pressed={show === 'all'} onclick={() => (show = 'all')}>All</button>
          <button aria-pressed={show === 'free'} onclick={() => (show = 'free')}>Not on a key</button>
        </div>
      </div>
      {#if !p.clips.length}
        <p class="quiet">Cut the song into clips first.</p>
        <button class="btn main" onclick={() => (app.page = 'chop')}>Go to Chop</button>
      {:else if !shown.length}
        <p class="quiet">Every clip is on a key.</p>
      {/if}
      <ul class="scroll" bind:this={bin}>
        {#each shown as c (c.id)}
          {@const at = app.placed.get(c.id)}
          <li data-clip={c.id}>
            <button
              class="clip" aria-pressed={app.selectedClips.includes(c.id)} style:--c={hex(c.color)}
              onpointerdown={(e) => drag.start(e, c.name, c.color, (code, add) => { app.assign(code, app.selectedClips.includes(c.id) ? app.selectedClips : [c.id], add); app.selectedClips = []; })}
              onclick={(e) => {
                const has = app.selectedClips.includes(c.id);
                last = c.id;
                turn = undefined;
                if (e.shiftKey) app.selectedClips = has ? app.selectedClips.filter((x) => x !== c.id) : [...app.selectedClips, c.id];
                else app.selectedClips = has && app.selectedClips.length === 1 ? [] : [c.id];
                if (!has) hear(c);
              }}
            >
              <i></i><span class="grow cut">{c.name}</span>
              {#if at}<span class="quiet at">{legend(at.code)}{at.chain !== app.chain ? `, chain ${at.chain + 1}` : ''}</span>{/if}
            </button>
          </li>
        {/each}
      </ul>
      {#if unplaced.length}
        <button class="btn" onclick={() => app.fill(unplaced.map((c) => c.id))}>{unplaced.length === 1 ? 'Place it for me' : `Place all ${unplaced.length} for me`}</button>
      {/if}
    </aside>

    <div class="centre">
      <div class="row top">
        <Chains add />
        <div class="row acts">
        <button class="btn small" disabled={!app.canUndo} onclick={() => app.undo()}>Undo</button>
        <button class="btn small" disabled={!app.canRedo} onclick={() => app.redo()}>Redo</button>
        {#if app.canRemoveChain && !Object.keys(p.chains[app.chain]).length}
          <button class="btn small flat bad" onclick={() => app.removeChain()}>Remove chain {app.chain + 1}</button>
        {:else}
          <button class="btn small flat bad" disabled={!Object.keys(p.chains[app.chain]).length} onclick={() => app.clearChain()}>Clear chain {app.chain + 1}</button>
        {/if}
        </div>
      </div>
      <Keyboard
        board={player.board} pads={p.chains[app.chain]} names dimEmpty down={player.down}
        selected={app.selectedKey ? [app.selectedKey] : []}
        ondown={(code, e) => {
          if (!tap(code, e.shiftKey)) player.press(code);
          const from = app.pad(code);
          const clip = from?.clips.length ? app.clipById.get(from.clips[0]) : undefined;
          if (from) drag.start(e, clip?.name ?? `Chain ${(from.go ?? 0) + 1}`, from.light.color, (to) => app.movePad(code, to));
        }}
        onup={(code) => player.release(code)}
      />
      <p class="tip" class:live={armed.length > 0} aria-live="polite">
        {#if armed.length === 1}
          Press the key that should play <b>{armed[0].name}</b>. Hold Shift to add it after what is already there. <button class="btn small" onclick={() => (app.selectedClips = [])}>Cancel</button>
        {:else if armed.length}
          Press a key to play these {plural(armed.length, 'clip')} one after another. <button class="btn small" onclick={() => (app.selectedClips = [])}>Cancel</button>
        {:else}
          Pick a clip, then press the key you want it on. Or drag clips onto keys, and keys onto each other to swap them.
        {/if}
      </p>
    </div>

    <aside class="panel side">
      {#if app.selectedKey}
        <div class="row"><span class="bigkey">{legend(app.selectedKey)}</span>
          <h2 class="grow">{pad?.clips.length ? (pad.clips.length > 1 ? `${pad.clips.length} clips in turn` : 'Plays this clip') : pad ? 'Only changes chain' : 'Nothing here yet'}</h2>
        </div>
        {#if pad?.clips.length}
          <ol bind:this={turns}>
            {#each pad.clips as id, i (`${id}-${i}`)}
              {@const c = app.clipById.get(id)}
              {#if c}
                <li class="row" style:--c={hex(c.color)}>
                  <button class="btn small grow play" aria-pressed={turn === i} onclick={() => hearTurn(i)}><i></i><span class="cut">{c.name}</span></button>
                  {#if i > 0}<button class="btn small flat" aria-label="Move {c.name} earlier" onclick={() => { pad.clips.splice(i - 1, 2, pad.clips[i], pad.clips[i - 1]); app.commit(); }}>Up</button>{/if}
                  {#if pad.clips.length > 1}<button class="btn small flat" onclick={() => { pad.clips.splice(i, 1); app.commit(); }} aria-label="Remove {c.name}">Remove</button>{/if}
                </li>
              {/if}
            {/each}
          </ol>
          <div class="group">
            <div class="seg fill" role="group" aria-label="How it plays">
              {#each modes as m (m.id)}<button aria-pressed={pad.mode === m.id} onclick={() => { pad.mode = m.id; app.commit(); }}>{m.name}</button>{/each}
            </div>
            <p class="quiet">{modes.find((m) => m.id === pad.mode)?.help}</p>
          </div>
          <div class="group">
            <span>Cut group</span>
            <div class="seg fill" role="group" aria-label="Cut group">
              {#each [0, 1, 2, 3, 4] as g (g)}<button aria-pressed={pad.cut === g} onclick={() => { pad.cut = g; app.commit(); }}>{g || 'None'}</button>{/each}
            </div>
            <p class="quiet">{pad.cut ? `Silences other keys in group ${pad.cut} when pressed.` : 'Rings on over other keys. Good for drums.'}</p>
          </div>
          <label class="group">Volume {Math.round(pad.gain * 100)}%
            <input type="range" min="0" max="2" step="0.01" bind:value={pad.gain} onchange={() => app.commit()} />
          </label>
        {:else}
          <p class="quiet">Pick a clip on the left and press <kbd>{legend(app.selectedKey)}</kbd> to put it here.</p>
        {/if}
        <div class="group">
          <span>{pad?.clips.length ? 'Then go to chain' : 'Go to chain'}</span>
          <div class="seg fill go" role="group" aria-label="Go to chain">
            <button aria-pressed={pad?.go === undefined} onclick={() => app.setGo(app.selectedKey!, undefined)}>Stay</button>
            {#each p.chains as _, i}
              <button aria-label="Chain {i + 1}" aria-pressed={pad?.go === i} disabled={i === app.chain} onclick={() => app.setGo(app.selectedKey!, i)}>{i + 1}</button>
            {/each}
            {#if app.canAddChain}<button aria-label="A new chain" title="Add a chain and go there" onclick={() => app.setGo(app.selectedKey!, 'new')}>+</button>{/if}
          </div>
          {#if pad?.go !== undefined}<p class="quiet">Works on the Perform page. Here the chain stays, so you can edit the key.</p>{/if}
        </div>
        {#if pad}
          <div class="row">
            <button class="btn small" onclick={() => (app.page = 'lights')}>Edit its light</button>
            <button class="btn small bad" onclick={() => app.selectedKey && app.clearPad(app.selectedKey)}>Clear key</button>
          </div>
        {/if}
      {:else}
        <h2>No key selected</h2>
        <p class="quiet">Press a key to hear it and change how it plays.</p>
      {/if}
      <div class="grow"></div>
      <div class="group">
        <span>Keys 1 to 8</span>
        <div class="seg fill" role="group" aria-label="Keys 1 to 8">
          <button aria-pressed={p.numberRow === 'chains'} onclick={() => { p.numberRow = 'chains'; app.commit(); }}>Change chain</button>
          <button aria-pressed={p.numberRow === 'pads'} onclick={() => { p.numberRow = 'pads'; app.commit(); }}>Play clips</button>
        </div>
      </div>
    </aside>
  </div>
{/if}

<style>
  .page { height: 100%; display: grid; grid-template-columns: 236px minmax(0, 1fr) 274px; gap: 20px; padding: 10px 24px 22px; }
  .panel { background: var(--panel); border-radius: 14px; padding: 16px; display: flex; flex-direction: column; gap: 14px; min-height: 0; }
  .bin .seg button { padding-inline: 8px; font-size: 13.5px; }
  .bin ul { flex: 1; min-height: 0; margin: 0 -8px; padding: 0 8px; }
  .clip { width: 100%; display: flex; align-items: center; gap: 9px; border: 0; background: none; border-radius: 7px; padding: 5px 8px; text-align: left; font-weight: 600; touch-action: none; }
  .clip:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); }
  .clip[aria-pressed='true'] { background: var(--ink); color: var(--desk); }
  .clip[aria-pressed='true'] .at { color: inherit; }
  i { flex: none; width: 13px; height: 16px; border-radius: 4px; background: var(--c); box-shadow: inset 0 0 0 1px rgb(0 0 0 / 0.14); }
  .at { font-size: 13px; font-weight: 500; white-space: nowrap; }
  .centre { display: flex; flex-direction: column; gap: 20px; min-width: 0; justify-content: center; }
  .top { gap: 10px 8px; flex-wrap: wrap; }
  .acts { gap: 8px; margin-left: auto; }
  .tip { min-height: 48px; padding: 9px 14px; border-radius: 10px; text-align: center; color: var(--ink-2); text-wrap: balance; }
  .tip.live { background: var(--accent); color: var(--on-accent); }
  .tip .btn { margin-left: 6px; }
  .side { overflow: auto; }
  .bigkey { display: grid; place-items: center; width: 46px; height: 42px; border-radius: 9px; font-size: 21px; font-weight: 700; background: linear-gradient(var(--cap), var(--cap-low)); color: var(--cap-ink); box-shadow: 0 4px 0 var(--cap-side); }
  ol { display: grid; gap: 8px; }
  ol .row { gap: 4px; }
  .play { justify-content: flex-start; min-width: 0; }
  .group { display: grid; gap: 6px; font-weight: 600; }
  .group p { font-weight: 500; font-size: 14px; }
  .side .seg button { font-size: 14px; }
  .side .go { display: grid; grid-template-columns: repeat(8, minmax(0, 1fr)); }
  .side .go button { padding-inline: 0; }
  .side .go button:first-child { grid-column: span 2; }
  .side .go button:disabled { opacity: 0.3; }
</style>
