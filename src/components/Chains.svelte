<script lang="ts">
  import { player } from '../lib/player.svelte';
  import { app } from '../lib/state.svelte';

  /** `add` offers another chain. `line` keeps many of them on one line that scrolls. */
  /** Moves only this row. scrollIntoView would drag the page along. */
  function centre(el: HTMLElement) {
    const row = el.parentElement!;
    row.scrollLeft = el.offsetLeft - (row.clientWidth - el.offsetWidth) / 2;
  }

  let { add = false, line = false }: { add?: boolean; line?: boolean } = $props();
</script>

<div class="chains" class:line role="group" aria-label="Chain">
  <span title="Each chain gives every key a new set of sounds">Chain</span>
  <div class="all">
    {#each app.project?.chains ?? [] as pads, i}
      <button
        {@attach (el) => { if (line && app.chain === i) centre(el as HTMLElement); }}
        aria-pressed={app.chain === i}
        class:used={Object.keys(pads).length > 0}
        onclick={() => player.setChain(i)}>{i + 1}</button>
    {/each}
    {#if add && app.canAddChain}
      <button class="add" aria-label="Add a chain" title="Add a chain. Keys can lead to it with Go to chain" onclick={() => app.addChain()}>+</button>
    {/if}
  </div>
</div>

<style>
  .chains { display: flex; align-items: baseline; gap: 10px; font-weight: 600; min-width: 0; }
  .all { position: relative; display: flex; flex-wrap: wrap; gap: 6px; min-width: 0; }
  .line .all { flex-wrap: nowrap; overflow-x: auto; scrollbar-width: none; }
  button {
    flex: none; width: 32px; height: 32px; border-radius: 50%; border: 0; font-weight: 700; padding: 0;
    background: color-mix(in srgb, var(--ink) 9%, transparent); color: var(--ink-2);
  }
  button.used { background: var(--raised); color: var(--ink); }
  button[aria-pressed='true'] { background: var(--accent); color: var(--on-accent); }
  .add { background: none; box-shadow: inset 0 0 0 2px color-mix(in srgb, var(--ink) 26%, transparent); font-size: 18px; line-height: 1; }
</style>
