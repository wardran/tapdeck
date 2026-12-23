<script lang="ts">
  import Keyboard from '../components/Keyboard.svelte';
  import MiniBoard from '../components/MiniBoard.svelte';
  import { isKey } from '../lib/keys';
  import { EFFECTS, LightBoard } from '../lib/lights';
  import { app } from '../lib/state.svelte';
  import { canExport, store } from '../lib/storage';
  import type { Project } from '../lib/types';
  import { plural } from '../lib/util';

  let over = $state(false);
  let picker: HTMLInputElement;
  let editing = $state<string>();

  const colors = (p: Project) =>
    Object.fromEntries(Object.entries(p.chains.find((c) => Object.keys(c).length) ?? {}).map(([k, pad]) => [k, pad.light.color]));
  const keys = (p: Project) => p.chains.reduce((n, c) => n + Object.keys(c).length, 0);
  const about = (p: Project) => (keys(p) ? `${plural(keys(p), 'key')} mapped, ${Math.round(p.bpm)} BPM` : p.clips.length ? `${plural(p.clips.length, 'clip')}, none on keys yet` : 'Not cut up yet');

  // With no projects yet, the keyboard is a toy: every key you press lights up.
  const toy = new LightBoard();
  let toyDown = $state<Record<string, boolean>>({});
  let n = 0;
  function strike(code: string) {
    n++;
    toyDown[code] = true;
    toy.strike(code, { effect: EFFECTS[1 + (n % 9)].id, color: (n * 5) % 12, color2: (n * 5 + 3) % 12, speed: 1 });
  }
  function letGo(code: string) {
    delete toyDown[code];
    toy.release(code);
  }
  const playing = (e: KeyboardEvent) => !app.projects.length && !app.busy && isKey(e.code) && !e.ctrlKey && !e.metaKey && !e.altKey;

  function take(files?: FileList | null) {
    const file = files?.[0];
    if (!file) return;
    if (file.name.toLowerCase().endsWith('.tapdeck')) void app.importBundle(file);
    else void app.createFromSong(file);
  }
</script>

<svelte:window
  onkeydown={(e) => { if (playing(e)) { e.preventDefault(); if (!e.repeat) { app.learnLegend(e.code, e.key); strike(e.code); } } }}
  onkeyup={(e) => letGo(e.code)}
/>

<div
  class="page scroll"
  role="region"
  aria-label="Library"
  ondragover={(e) => { e.preventDefault(); over = true; }}
  ondragleave={(e) => { if (e.target === e.currentTarget) over = false; }}
  ondrop={(e) => { e.preventDefault(); over = false; take(e.dataTransfer?.files); }}
>
  <section class="start" class:over>
    <div>
      <h1>Drop a song here</h1>
      <p class="quiet">Tapdeck finds the beat. You cut the song up, put the pieces on your keys and play it.</p>
    </div>
    <div class="row">
      <button class="btn main" onclick={() => picker.click()}>Choose a file</button>
      <button class="btn" onclick={() => app.createDemo()}>Try the demo song</button>
    </div>
    <input bind:this={picker} type="file" accept="audio/*,.mp3,.wav,.flac,.ogg,.m4a,.aac,.tapdeck" hidden onchange={() => { take(picker.files); picker.value = ''; }} />
  </section>

  {#if app.unread.length}
    <section class="unread" aria-label="Projects that can't be opened">
      <h2>{plural(app.unread.length, 'project')} can't be opened</h2>
      {#each app.unread as u}
        <p>{u.name ? `"${u.name}"` : 'One project'} {u.newer ? 'was made with a newer Tapdeck. Update Tapdeck to open it.' : 'is damaged.'}</p>
      {/each}
      <p class="quiet">Nothing was deleted.{#await store.location() then where}{' '}The files are still in <span class="path">{where}</span>.{/await}</p>
    </section>
  {/if}

  {#if app.projects.length}
    <ul>
      {#each app.projects as p (p.id)}
        <li>
          <button class="open" onclick={() => app.open(p.id, keys(p) ? 'perform' : p.clips.length ? 'map' : 'chop')} aria-label="Open {p.name}">
            <MiniBoard colors={colors(p)} />
          </button>
          <div class="info">
            <div class="grow">
              {#if editing === p.id}
                <!-- svelte-ignore a11y_autofocus -->
                <input
                  class="field" value={p.name} maxlength="80" aria-label="Project name" autofocus
                  onfocus={(e) => e.currentTarget.select()}
                  onblur={(e) => { app.rename(p.id, e.currentTarget.value); editing = undefined; }}
                  onkeydown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); if (e.key === 'Escape') { e.currentTarget.value = p.name; e.currentTarget.blur(); } }}
                />
              {:else}
                <h2 class="cut" title={p.name}>{p.name}</h2>
              {/if}
              <p class="quiet">{about(p)}</p>
            </div>
          </div>
          <div class="acts">
            <button class="btn flat small" onclick={() => (editing = p.id)}>Rename</button>
            <button class="btn flat small" onclick={() => app.duplicate(p.id)}>Duplicate</button>
            {#if canExport}<button class="btn flat small" onclick={() => app.exportBundle(p.id)}>Export</button>{/if}
            <button class="btn flat small bad" onclick={() => app.ask({
              title: `Delete "${p.name}"?`, body: 'This removes the project and its copy of the audio. Your original song file stays where it is. You can\'t undo this.',
              action: 'Delete project', run: () => app.remove(p.id),
            })}>Delete</button>
          </div>
        </li>
      {/each}
    </ul>
  {:else}
    <div class="toy">
      <Keyboard board={toy} chainKeys={false} down={toyDown} ondown={strike} onup={letGo} />
      <p class="quiet">Go on, press some keys.</p>
    </div>
  {/if}
</div>

<style>
  .page { height: 100%; padding: 20px 40px 48px; }
  .start {
    display: flex; align-items: center; justify-content: space-between; gap: 32px; padding: 30px 34px; border-radius: 16px;
    border: 2.5px dashed color-mix(in srgb, var(--ink) 38%, transparent); transition: background 120ms;
  }
  .start.over { background: var(--accent); color: var(--on-accent); border-style: solid; }
  .start.over .quiet { color: inherit; }
  .start p { margin-top: 6px; max-width: 54ch; }
  .unread { margin-top: 24px; padding: 16px 20px; border-radius: 14px; background: var(--panel); display: grid; gap: 4px; }
  .path { -webkit-user-select: text; user-select: text; word-break: break-word; }
  .toy { max-width: min(860px, 125vh); margin: 44px auto 0; display: grid; gap: 22px; justify-items: center; }
  ul { display: grid; grid-template-columns: repeat(auto-fill, minmax(330px, 1fr)); gap: 40px 36px; margin-top: 40px; }
  .open { display: block; width: 100%; padding: 0; border: 0; background: none; border-radius: 14px; transition: transform 140ms ease-out; }
  .open:hover { transform: translateY(-4px); }
  .open:active { transform: translateY(1px); }
  .info { display: flex; margin-top: 12px; }
  .info .field { width: 100%; font-weight: 700; }
  .acts { display: flex; gap: 2px; margin: 4px 0 0 -10px; }
</style>
