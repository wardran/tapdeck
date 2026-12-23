<script lang="ts">
  import { KEYS } from '../lib/keys';
  import { hex } from '../lib/palette';
  /** A small still picture of a project's keyboard. */
  let { colors = {} }: { colors?: Record<string, number> } = $props();
</script>

<svg viewBox="0 0 13.1 4.75" aria-hidden="true">
  <rect class="edge" x="0" y="0.15" width="13.1" height="4.6" rx="0.4" />
  <rect class="case" x="0" y="0" width="13.1" height="4.6" rx="0.4" />
  {#each KEYS as k (k.code)}
    {@const c = colors[k.code]}
    <rect class="side" x={k.x + 0.35} y={k.row + 0.42} width="0.9" height="0.87" rx="0.17" />
    <rect class="cap" x={k.x + 0.35} y={k.row + 0.34} width="0.9" height="0.84" rx="0.17" style:fill={c === undefined ? undefined : hex(c)} />
  {/each}
</svg>

<style>
  svg { display: block; width: 100%; }
  .case { fill: var(--case); }
  .edge { fill: var(--case-edge); }
  .cap { fill: var(--cap); }
  .side { fill: var(--cap-side); }
</style>
