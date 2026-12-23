<script lang="ts">
  import { player } from '../lib/player.svelte';
  import { app } from '../lib/state.svelte';
  import { updater as u } from '../lib/updater.svelte';

  const lines = $derived(u.notes.split('\n').map((l) => l.replace(/^[-*#\s]+/, '').trim()).filter(Boolean).slice(0, 8));
  const asking = $derived(u.phase === 'found' || u.phase === 'loading' || u.phase === 'ready' || u.phase === 'closing');
  // Never in the way of playing. Settings has its own button.
  const show = $derived(asking && !u.later && app.page !== 'perform' && app.page !== 'settings' && !player.recording);
</script>

{#if show}
  <section class="card" aria-label="Update">
    <h2>{u.phase === 'ready' ? 'Ready to restart' : `Tapdeck ${u.version} is here`}</h2>
    {#if u.phase === 'found' && lines.length}
      <ul class="scroll">{#each lines as l}<li>{l}</li>{/each}</ul>
    {/if}
    {#if u.problem}<p class="problem" role="alert">{u.problem}</p>{/if}
    {#if u.phase === 'loading'}
      <div class="track" role="progressbar" aria-label="Downloading" aria-valuenow={Math.round(u.done * 100)}><div style:width="{u.done * 100}%"></div></div>
      <p class="quiet">Downloading, {Math.round(u.done * 100)}%. You can keep working.</p>
    {:else if u.phase === 'closing'}
      <p class="quiet">Saving, then restarting.</p>
    {:else}
      <p class="quiet">Your work is saved first. Tapdeck closes for a moment and opens again by itself.</p>
      <div class="row">
        <button class="btn main" onclick={() => u.install()}>{u.phase === 'ready' ? 'Restart now' : u.problem ? 'Try again' : 'Update now'}</button>
        <button class="btn flat" onclick={() => (u.later = true)}>Later</button>
      </div>
    {/if}
  </section>
{/if}

<style>
  .card {
    position: fixed; z-index: 55; right: 24px; bottom: 24px; width: 340px; display: grid; gap: 12px; padding: 18px 20px 20px; border-radius: 14px;
    background: var(--raised); color: var(--ink); box-shadow: 0 10px 34px rgb(0 0 0 / 0.32);
  }
  ul { max-height: 190px; margin: 0; padding-left: 18px; list-style: disc; display: grid; gap: 5px; }
  .problem { color: #b8173f; font-weight: 600; }
  :global([data-room='dark']) .problem { color: #ff8fa5; }
  .track { height: 12px; border-radius: 6px; overflow: hidden; background: color-mix(in srgb, var(--ink) 16%, transparent); }
  .track div { height: 100%; background: var(--accent); transition: width 200ms; }
</style>
