<script lang="ts">
  import { CHAINS } from '../lib/keys';
  import { player } from '../lib/player.svelte';
  import { app } from '../lib/state.svelte';
</script>

<div class="chains" role="group" aria-label="Chain">
  <span title="Each chain gives every key a new set of sounds">Chain</span>
  {#each { length: CHAINS } as _, i}
    <button
      aria-pressed={app.chain === i}
      class:used={Object.keys(app.project?.chains[i] ?? {}).length > 0}
      onclick={() => player.setChain(i)}>{i + 1}</button>
  {/each}
</div>

<style>
  .chains { display: flex; align-items: center; gap: 6px; font-weight: 600; }
  span { margin-right: 4px; }
  button {
    width: 32px; height: 32px; border-radius: 50%; border: 0; font-weight: 700; padding: 0;
    background: color-mix(in srgb, var(--ink) 9%, transparent); color: var(--ink-2);
  }
  button.used { background: var(--raised); color: var(--ink); }
  button[aria-pressed='true'] { background: var(--accent); color: var(--on-accent); }
</style>
