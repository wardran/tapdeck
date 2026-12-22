<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onMount } from 'svelte';

  const win = getCurrentWindow();
  let big = $state(false);

  onMount(() => {
    let gone = false;
    let unlisten: (() => void) | undefined;
    const check = async () => (big = await win.isMaximized());
    void check();
    void win.onResized(() => void check()).then((u) => (gone ? u() : (unlisten = u)));
    return () => {
      gone = true;
      unlisten?.();
    };
  });
</script>

<div class="buttons">
  <button aria-label="Minimise" title="Minimise" tabindex="-1" onclick={() => win.minimize()}>
    <svg viewBox="0 0 12 12"><path d="M2 6h8" /></svg>
  </button>
  <button aria-label={big ? 'Restore' : 'Maximise'} title={big ? 'Restore' : 'Maximise'} tabindex="-1" onclick={() => win.toggleMaximize()}>
    <svg viewBox="0 0 12 12">
      {#if big}<rect x="1.5" y="3.8" width="6.7" height="6.7" rx="1.6" /><path d="M4.4 1.5h4.5a1.6 1.6 0 0 1 1.6 1.6v4.5" />{:else}<rect x="1.8" y="1.8" width="8.4" height="8.4" rx="2" />{/if}
    </svg>
  </button>
  <button class="close" aria-label="Close" title="Close" tabindex="-1" onclick={() => win.close()}>
    <svg viewBox="0 0 12 12"><path d="M2.4 2.4l7.2 7.2M9.6 2.4l-7.2 7.2" /></svg>
  </button>
</div>

<style>
  /* Above the "working" cover, so the window can always be closed. */
  .buttons { position: relative; z-index: 80; display: flex; gap: 4px; margin-left: 14px; }
  button {
    display: grid; place-items: center; width: 34px; height: 34px; padding: 0; border: 0; border-radius: 9px; background: none; color: var(--ink-2);
    transition: background 100ms, color 100ms, transform 60ms;
  }
  button:hover { background: color-mix(in srgb, var(--ink) 12%, transparent); color: var(--ink); }
  button:active { transform: translateY(1px); }
  .close:hover { background: #d92045; color: #fff; }
  svg { width: 13px; height: 13px; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; }
</style>
