<script lang="ts">
  import { app } from '../lib/state.svelte';
  import type { Clip } from '../lib/types';
  import { fadesOf } from '../lib/util';

  /** Fade in and fade out for one clip, or for several at once. */
  let { clips }: { clips: Clip[] } = $props();

  const now = $derived(fadesOf(clips[0]));
  const longest = $derived(Math.min(...clips.map((c) => c.end - c.start)));
  const SIDES = [{ id: 'fadeIn', name: 'Fade in' }, { id: 'fadeOut', name: 'Fade out' }] as const;
  const set = (side: 'fadeIn' | 'fadeOut', seconds: number) => app.setFade(clips.map((c) => c.id), side, seconds);
</script>

<div class="fades">
  {#each SIDES as s (s.id)}
    <div>
      <label>{s.name} <span><input class="field num" type="number" min="0" step="10" value={Math.round(now[s.id] * 1000)} onchange={(e) => { set(s.id, e.currentTarget.valueAsNumber / 1000); app.commit(); }} /> ms</span></label>
      <input type="range" min="0" max={longest} step={longest / 100} aria-label={s.name} value={now[s.id]} oninput={(e) => set(s.id, e.currentTarget.valueAsNumber)} onchange={() => app.commit()} />
    </div>
  {/each}
</div>

<style>
  .fades { display: grid; grid-template-columns: 1fr 1fr; gap: 14px; }
  label { display: block; font-weight: 600; font-size: 14px; }
  label span { display: flex; align-items: center; gap: 5px; margin-top: 3px; }
  .field { width: 68px; min-height: 30px; padding-inline: 8px; appearance: textfield; -moz-appearance: textfield; }
  .field::-webkit-inner-spin-button { display: none; }
</style>
