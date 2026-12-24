<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onMount } from 'svelte';
  import Menu from './components/Menu.svelte';
  import UpdateCard from './components/UpdateCard.svelte';
  import WindowButtons from './components/WindowButtons.svelte';
  import { engine } from './lib/audio';
  import { drag } from './lib/drag.svelte';
  import { isKey } from './lib/keys';
  import { keylights } from './lib/keylights.svelte';
  import { hex } from './lib/palette';
  import { player } from './lib/player.svelte';
  import { app } from './lib/state.svelte';
  import { desktop } from './lib/storage';
  import type { PageId } from './lib/types';
  import { updater } from './lib/updater.svelte';
  import Chop from './pages/Chop.svelte';
  import Library from './pages/Library.svelte';
  import Lights from './pages/Lights.svelte';
  import MapPage from './pages/Map.svelte';
  import Perform from './pages/Perform.svelte';
  import Settings from './pages/Settings.svelte';

  const pages: { id: PageId; name: string }[] = [
    { id: 'library', name: 'Library' },
    { id: 'chop', name: 'Chop' },
    { id: 'map', name: 'Map' },
    { id: 'lights', name: 'Lights' },
    { id: 'perform', name: 'Perform' },
    { id: 'settings', name: 'Settings' },
  ];
  const views = { library: Library, chop: Chop, map: MapPage, lights: Lights, perform: Perform, settings: Settings };
  const View = $derived(views[app.page]);
  const room = $derived(app.settings.room === 'auto' ? (app.page === 'perform' ? 'dark' : 'day') : app.settings.room);
  // Below the smallest useful width the whole app shrinks to fit instead of breaking.
  let width = $state(innerWidth);
  let height = $state(innerHeight);
  const zoom = $derived(Math.min(1, width / 1040));
  // The app draws its own title bar. A Mac keeps its three buttons, on the left.
  const mac = desktop && navigator.userAgent.includes('Macintosh');
  let confirmBox = $state<HTMLDialogElement>();

  $effect(() => {
    const root = document.documentElement;
    root.dataset.room = room;
    root.dataset.keyset = app.settings.keyset;
  });
  $effect(() => {
    if (app.confirm) confirmBox?.showModal();
  });

  function go(page: PageId) {
    if (page === app.page) return;
    if (player.recording) player.finish();
    player.stopAll();
    engine.stopPreview();
    app.page = page;
  }

  const playable = () => app.project && (app.page === 'map' || app.page === 'lights' || app.page === 'perform');
  const typing = (t: EventTarget | null) =>
    t instanceof HTMLElement && (t.isContentEditable || t instanceof HTMLSelectElement || (t instanceof HTMLInputElement && t.type !== 'range'));

  /** The app runs in a web view, whose own menu has no place here. Text fields keep theirs, for pasting. */
  function contextmenu(e: MouseEvent) {
    if (!typing(e.target)) e.preventDefault();
  }

  /** Browser shortcuts that would reload the app, print it or search in it. */
  function browserKey(e: KeyboardEvent): boolean {
    if (!desktop) return false;
    if (e.ctrlKey || e.metaKey) return ['KeyR', 'KeyP', 'KeyF', 'KeyG', 'KeyS', 'KeyU', 'KeyJ', 'KeyH', 'KeyO'].includes(e.code);
    if (e.altKey) return e.code === 'ArrowLeft' || e.code === 'ArrowRight';
    return ['F3', 'F5', 'F7', 'BrowserBack', 'BrowserForward', 'BrowserRefresh'].includes(e.code);
  }

  function keydown(e: KeyboardEvent) {
    if (browserKey(e)) e.preventDefault();
    if (app.confirm || app.busy) return;
    // Small keyboards have no F keys, so Ctrl or Cmd with a number works too.
    const mod = e.ctrlKey || e.metaKey;
    const f = (mod ? /^Digit([1-6])$/ : /^F([1-6])$/).exec(e.code);
    if (f && !e.altKey) {
      e.preventDefault();
      if (!e.repeat) go(pages[Number(f[1]) - 1].id);
      return;
    }
    if (typing(e.target)) return;
    if (e.ctrlKey || e.metaKey) {
      if (e.code === 'KeyZ' && app.project && !player.recording) {
        e.preventDefault();
        if (e.shiftKey) app.redo();
        else app.undo();
      } else if (e.code === 'KeyY' && app.project && !player.recording) {
        e.preventDefault();
        app.redo();
      }
      return;
    }
    if (e.altKey || !playable()) return;
    if (e.code === 'Space') {
      // A button reached with Tab still answers to Space.
      if ((e.target as HTMLElement).matches?.('button:focus-visible')) return;
      e.preventDefault();
      player.stopKey();
      return;
    }
    if (!isKey(e.code)) return;
    e.preventDefault();
    if (e.repeat) return;
    if (!e.shiftKey) app.learnLegend(e.code, e.key);
    app.keyTap?.(e.code, e.shiftKey) || player.press(e.code);
  }

  onMount(() => {
    engine.volume = app.settings.volume;
    void app.start();
    void updater.start();
    if (app.settings.keylights) void keylights.apply();
    const wake = () => engine.wake();
    addEventListener('pointerdown', wake);
    // A clicked button lets go of focus, so Space and Enter don't click it again while playing.
    const unfocus = (e: MouseEvent) => {
      if (e.detail > 0 && document.activeElement instanceof HTMLButtonElement) document.activeElement.blur();
    };
    addEventListener('click', unfocus);
    // Files dropped outside a drop area must not replace the app.
    const noDrop = (e: DragEvent) => e.preventDefault();
    addEventListener('dragover', noDrop);
    addEventListener('drop', noDrop);
    const hide = () => void app.flush();
    document.addEventListener('visibilitychange', hide);
    let unlisten: (() => void) | undefined;
    if (desktop) {
      const win = getCurrentWindow();
      void win
        .onCloseRequested(async (e) => {
          e.preventDefault();
          if (player.recording) player.finish();
          const lost = await app.leave();
          if (lost.length) {
            app.ask({
              title: 'Close without saving?',
              body: `The latest changes to ${lost.map((n) => `"${n}"`).join(' and ')} could not be saved. Check that your disk isn't full, then close Tapdeck again. If you close it now, those changes are lost.`,
              action: 'Close anyway', run: () => void win.destroy(),
            });
            return;
          }
          await app.tidy();
          await win.destroy();
        })
        .then((u) => (unlisten = u));
    }
    return () => {
      removeEventListener('pointerdown', wake);
      removeEventListener('click', unfocus);
      removeEventListener('dragover', noDrop);
      removeEventListener('drop', noDrop);
      document.removeEventListener('visibilitychange', hide);
      unlisten?.();
    };
  });
</script>

<svelte:window oncontextmenu={contextmenu} bind:innerWidth={width} bind:innerHeight={height} onkeydown={keydown} onkeyup={(e) => player.release(e.code)} onblur={() => player.releaseAll()} />

<div class="app" style:zoom style:height="{height / zoom}px">
  <header class:mac class:desktop data-tauri-drag-region>
    <div class="title" data-tauri-drag-region>
      <span class="mark" data-tauri-drag-region>Tapdeck</span>
      {#if app.project}
        <span class="open cut" title={app.project.name} data-tauri-drag-region>{app.project.name}</span>
        {#if app.saving === 'failed'}<button class="btn small bad" onclick={() => app.commit()}>Not saved. Try again</button>{/if}
      {/if}
    </div>
    <nav aria-label="Pages" data-tauri-drag-region>
      {#each pages as p, i (p.id)}
        <button class="fkey" class:on={app.page === p.id} class:apart={p.id === 'settings'} aria-current={app.page === p.id ? 'page' : undefined} onclick={() => go(p.id)}>
          <span class="f">F{i + 1}</span>{p.name}
        </button>
      {/each}
    </nav>
    {#if desktop && !mac && !app.full}<WindowButtons />{/if}
  </header>
  <main>
    {#if app.ready}<View />{/if}
  </main>
</div>

{#if drag.active}
  <div class="ghost" style:left="{drag.x}px" style:top="{drag.y}px" style:--c={hex(drag.color)}>{drag.label}</div>
{/if}

<div class="toasts" aria-live="polite">
  {#each app.toasts as t (t.id)}<div class="toast" class:bad={t.bad}>{t.text}</div>{/each}
</div>

{#if app.menu}<Menu />{/if}

<UpdateCard />

{#if app.busy}
  <div class="busy" role="status"><div><span class="pulse"><i></i><i></i><i></i></span>{app.busy}</div></div>
{/if}

{#if app.confirm}
  {@const c = app.confirm}
  <dialog bind:this={confirmBox} onclose={() => (app.confirm = undefined)}>
    <h2>{c.title}</h2>
    <p>{c.body}</p>
    <div class="row">
      <button class="btn" onclick={() => confirmBox?.close()}>Cancel</button>
      <button class="btn bad" onclick={() => { confirmBox?.close(); c.run(); }}>{c.action}</button>
    </div>
  </dialog>
{/if}

<style>
  /* Clip, not hidden: nothing may scroll the whole app, not even code. */
  .app { overflow: clip; display: flex; flex-direction: column; background: var(--desk); color: var(--ink); transition: background 500ms, color 300ms; }
  header { display: flex; align-items: center; padding: 14px 24px 12px; }
  header.desktop { padding: 10px 10px 12px 24px; }
  header.mac { padding: 10px 24px 12px 88px; }
  .title { display: flex; align-items: baseline; gap: 14px; min-width: 0; margin-right: auto; padding-right: 24px; }
  .mark { font-size: 23px; font-weight: 800; letter-spacing: -0.015em; }
  .open { color: var(--ink-2); font-weight: 600; max-width: 260px; }
  nav { display: flex; gap: 6px; }
  .fkey {
    position: relative; min-width: 88px; height: 46px; padding: 15px 12px 0; border: 0; border-radius: 9px; font-weight: 650; text-align: left; line-height: 1.3;
    background: linear-gradient(var(--cap), var(--cap-low)); color: var(--cap-ink); box-shadow: 0 5px 0 var(--cap-side);
    transition: transform 70ms, box-shadow 70ms;
  }
  .fkey.apart { margin-left: 18px; }
  .fkey:hover { background: var(--cap); }
  .fkey.on, .fkey:active { transform: translateY(4px); box-shadow: 0 1px 0 var(--cap-side); }
  .fkey.on { background: var(--accent); color: var(--on-accent); }
  .f { position: absolute; left: 12px; top: 5px; font-size: 11px; line-height: 1; opacity: 0.72; }
  main { flex: 1; min-height: 0; }

  .ghost {
    position: fixed; z-index: 50; pointer-events: none; transform: translate(-50%, -115%); padding: 6px 12px; border-radius: 8px; font-weight: 650;
    background: var(--c); color: #0a0c26; box-shadow: 0 6px 16px rgb(0 0 0 / 0.3); max-width: 200px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .toasts { position: fixed; z-index: 60; left: 50%; top: 84px; transform: translateX(-50%); display: grid; gap: 8px; justify-items: center; pointer-events: none; }
  .toast { padding: 9px 16px; border-radius: 9px; background: var(--ink); color: var(--desk); font-weight: 600; max-width: 560px; box-shadow: 0 6px 18px rgb(0 0 0 / 0.25); }
  .toast.bad { background: #b8173f; color: #fff; }
  .busy { position: fixed; inset: 0; z-index: 70; display: grid; place-items: center; background: color-mix(in srgb, var(--desk) 72%, transparent); }
  .busy div { display: flex; align-items: center; gap: 14px; font-size: 19px; font-weight: 700; padding: 18px 26px; border-radius: 14px; background: var(--ink); color: var(--desk); }
  .pulse { display: flex; gap: 4px; }
  .pulse i { width: 9px; height: 20px; border-radius: 3px; background: var(--accent); animation: hop 600ms ease-in-out infinite alternate; }
  .pulse i:nth-child(2) { animation-delay: 150ms; }
  .pulse i:nth-child(3) { animation-delay: 300ms; }
  @keyframes hop { from { transform: scaleY(0.35); } }
  dialog { border: 0; border-radius: 14px; padding: 24px; width: min(420px, 90vw); background: var(--raised); color: var(--ink); }
  dialog::backdrop { background: rgb(8 10 34 / 0.55); }
  dialog p { margin: 8px 0 20px; color: var(--ink-2); }
  dialog .row { justify-content: flex-end; }
</style>
