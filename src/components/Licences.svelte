<script lang="ts">
  let { onclose }: { onclose: () => void } = $props();
  let box: HTMLDialogElement;
  let text = $state('');
  let failed = $state(false);

  $effect(() => {
    box.showModal();
    // Made by scripts/licences.mjs.
    fetch('./licences.txt')
      .then((r) => (r.ok ? r.text() : Promise.reject()))
      .then((t) => (text = t), () => (failed = true));
  });
</script>

<dialog bind:this={box} {onclose} aria-labelledby="licences-title">
  <h2 id="licences-title">Licences</h2>
  {#if failed}
    <p role="alert">The licences didn't open. Close this and try again. They're also on Tapdeck's GitHub page, in public/licences.txt.</p>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (so the keyboard can scroll it) -->
    <pre class="scroll" tabindex="0">{text || 'Opening'}</pre>
  {/if}
  <div class="row"><button class="btn main" onclick={() => box.close()}>Close</button></div>
</dialog>

<style>
  dialog { border: 0; border-radius: 14px; padding: 24px; width: min(760px, 92vw); background: var(--raised); color: var(--ink); }
  dialog::backdrop { background: rgb(8 10 34 / 0.55); }
  p { margin: 12px 0 20px; }
  pre {
    height: min(56vh, 560px); margin: 14px 0 20px; padding: 14px 16px; border-radius: 9px; background: var(--panel);
    font: inherit; font-size: 14px; white-space: pre-wrap; overflow-wrap: anywhere; -webkit-user-select: text; user-select: text;
  }
  .row { justify-content: flex-end; }
</style>
