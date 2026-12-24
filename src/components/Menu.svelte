<script lang="ts">
  import { app } from '../lib/state.svelte';
  import { clamp } from '../lib/util';

  /** The menu under a right click. It sits outside the page, so it's never cut off. */
  const menu = $derived(app.menu!);
  let wide = $state(0);
  let tall = $state(0);

  const close = () => (app.menu = undefined);

  function keydown(e: KeyboardEvent) {
    // The page behind it has its own use for most keys.
    e.stopPropagation();
    const items = [...(e.currentTarget as HTMLElement).querySelectorAll('button')];
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.code === 'Escape' || e.code === 'Tab') close();
    else if (e.code === 'ArrowDown') items[(at + 1) % items.length].focus();
    else if (e.code === 'ArrowUp') items.at(at < 0 ? -1 : at - 1)!.focus();
    else return;
    e.preventDefault();
  }
</script>

<svelte:window onblur={close} onresize={close} />

<div class="behind" role="presentation" onpointerdown={close} onwheel={close} oncontextmenu={(e) => { e.preventDefault(); close(); }}></div>
<div
  class="menu" role="menu" aria-label={menu.title} tabindex="-1" bind:offsetWidth={wide} bind:offsetHeight={tall} onkeydown={keydown}
  style:left="{clamp(menu.x, 8, innerWidth - wide - 8)}px" style:top="{clamp(menu.y, 8, innerHeight - tall - 8)}px" {@attach (el) => el.focus()}
>
  {#each menu.items as i (i.name)}
    <button role="menuitem" class:bad={i.bad} class:apart={i.apart} onclick={() => { close(); i.run(); }}><span>{i.name}</span>{#if i.key}<kbd>{i.key}</kbd>{/if}</button>
  {/each}
</div>

<style>
  .behind { position: fixed; inset: 0; z-index: 50; }
  .menu {
    position: fixed; z-index: 51; min-width: 210px; padding: 5px; border-radius: 11px; background: var(--raised); color: var(--ink); outline: 0;
    box-shadow: 0 0 0 1.5px color-mix(in srgb, var(--ink) 22%, transparent), 0 10px 28px rgb(0 0 0 / 0.28);
  }
  button { display: flex; align-items: center; justify-content: space-between; gap: 22px; width: 100%; min-height: 34px; padding: 4px 9px; border: 0; border-radius: 7px; background: none; font-weight: 600; text-align: left; }
  button:hover, button:focus { background: color-mix(in srgb, var(--ink) 10%, transparent); outline: 0; }
  .bad { color: var(--danger); }
  .apart { position: relative; margin-top: 11px; }
  .apart::before { content: ''; position: absolute; inset: -6px 4px auto; height: 1.5px; background: color-mix(in srgb, var(--ink) 16%, transparent); }
</style>
