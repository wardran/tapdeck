<script lang="ts">
  import { PALETTE } from '../lib/palette';
  let { value, label, onpick }: { value?: number; label: string; onpick: (i: number) => void } = $props();
</script>

<div class="swatches" role="group" aria-label={label}>
  {#each PALETTE as c, i (c.name)}
    <button style:--c={c.hex} aria-pressed={value === i} aria-label={c.name} title={c.name} onclick={() => onpick(i)}></button>
  {/each}
</div>

<style>
  .swatches { display: grid; grid-template-columns: repeat(13, 1fr); gap: 3px; }
  button { aspect-ratio: 1 / 1.25; border: 0; border-radius: 5px; background: var(--c); padding: 0; box-shadow: inset 0 0 0 1px rgb(0 0 0 / 0.12); }
  button[aria-pressed='true'] { box-shadow: 0 0 0 2px var(--panel), 0 0 0 4.5px var(--ink); }
</style>
