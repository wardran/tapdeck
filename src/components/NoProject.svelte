<script lang="ts">
  import { app } from '../lib/state.svelte';
  let { what }: { what: string } = $props();
</script>

<div class="none">
  <h1>Open a project first</h1>
  <p class="quiet">{what}</p>
  <button class="btn main" onclick={() => (app.page = 'library')}>Go to the library</button>
</div>

<style>
  .none { height: 100%; display: grid; place-content: center; justify-items: center; gap: 12px; text-align: center; }
</style>
