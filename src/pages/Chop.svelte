<script lang="ts">
  import { onMount } from 'svelte';
  import NoProject from '../components/NoProject.svelte';
  import Swatches from '../components/Swatches.svelte';
  import Waveform from '../components/Waveform.svelte';
  import { detectTempo } from '../lib/analysis';
  import { engine } from '../lib/audio';
  import { DIVISORS, snap as snapTo, step } from '../lib/grid';
  import { hex } from '../lib/palette';
  import { app } from '../lib/state.svelte';
  import { clamp, plural, time } from '../lib/util';

  const p = $derived(app.project);
  let sourceId = $state<string>();
  const source = $derived(p?.sources.find((s) => s.id === sourceId) ?? p?.sources[0]);
  const clips = $derived(p?.clips.filter((c) => c.source === source?.id) ?? []);
  const selected = $derived(clips.find((c) => c.id === app.selectedClips.at(-1)));
  const unplaced = $derived(p?.clips.filter((c) => !app.placed.has(c.id)) ?? []);

  let cursor = $state(0);
  let playing = $state(false);
  let range = $state<{ start: number; end: number }>();
  let snap = $state(true);
  let tool = $state<'cut' | 'select'>('cut');
  /** The first cut, waiting for a second one to make a clip. */
  let mark = $state<number>();
  let adder = $state() as HTMLInputElement;
  let taps: number[] = [];

  const beat = $derived(60 / (p?.bpm ?? 120));
  const divisor = $derived(app.settings.divisor);

  function setDivisor(n: number) {
    app.settings.divisor = n;
    app.saveSettings();
  }
  function finer(by: number) {
    const i = DIVISORS.findIndex((d) => d.n === divisor);
    setDivisor(DIVISORS[clamp(i + by, 0, DIVISORS.length - 1)].n);
  }

  // Clip colours come from how each part sounds, so have that ready.
  $effect(() => {
    void app.audioVersion;
    if (source) void app.analysisOf(source.id);
  });
  $effect(() => {
    void source?.id;
    mark = undefined;
  });

  function toggle() {
    if (playing) {
      cursor = engine.position ?? cursor;
      engine.stopPreview();
      playing = false;
    } else if (source) {
      if (cursor >= source.duration - 0.05) cursor = 0;
      playing = true;
      engine.play(source.id, cursor, undefined, () => (playing = false));
    }
  }

  function hear(start: number, end: number) {
    if (!source) return;
    playing = true;
    cursor = start;
    engine.play(source.id, start, end, () => { playing = false; cursor = start; });
  }

  function seek(t: number) {
    cursor = clamp(t, 0, source?.duration ?? 0);
    if (playing && source) engine.play(source.id, cursor, undefined, () => (playing = false));
  }

  const near = (t: number) => (snap && p ? snapTo(p, divisor, t) : t);

  function cutAt(t: number) {
    if (!source) return;
    const at = clamp(t, 0, source.duration);
    mark = app.cutAt(source.id, at, mark);
    // Space then plays from the new cut.
    if (!playing) cursor = at;
  }

  function uncut(t: number) {
    if (!source) return;
    if (t === mark) mark = undefined;
    else app.uncut(source.id, t);
  }

  const cutHere = () => cutAt(near(playing ? (engine.position ?? cursor) : cursor));

  /** Slides the grid under the song, in milliseconds. */
  function nudge(ms: number) {
    if (!p) return;
    const bar = beat * 4;
    p.offset = (((p.offset + ms / 1000) % bar) + bar) % bar;
    app.commit();
  }

  function makeClip() {
    if (!source || !range) return;
    app.addClip(source.id, range.start, range.end);
    range = undefined;
  }

  function tapTempo() {
    const now = performance.now();
    if (taps.length && now - taps[taps.length - 1] > 2000) taps = [];
    taps.push(now);
    if (taps.length < 4 || !p) return;
    p.bpm = clamp(Math.round((60000 * (taps.length - 1)) / (now - taps[0])), 30, 300);
  }

  async function findBeat() {
    const a = source && (await app.analysisOf(source.id));
    if (!a || !p) return;
    Object.assign(p, await detectTempo(a));
    app.commit();
  }

  function setBpm(v: number) {
    if (!p || !Number.isFinite(v)) return;
    p.bpm = clamp(v, 30, 300);
    app.commit();
  }

  async function add(files: FileList | null) {
    if (!files?.length) return;
    const id = await app.addFiles([...files]);
    if (id) sourceId = id;
  }

  function keydown(e: KeyboardEvent) {
    if (!source || app.busy || app.confirm || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.target instanceof HTMLInputElement && e.target.type !== 'range') return;
    if ((e.target as HTMLElement).matches?.('button:focus-visible') && (e.code === 'Space' || e.code === 'Enter')) return;
    if (e.code === 'Space') toggle();
    else if (e.code === 'KeyC') cutHere();
    else if (e.code === 'Enter' && range) makeClip();
    else if (e.code === 'Escape') { range = undefined; mark = undefined; }
    else if (e.code === 'Digit1') tool = 'cut';
    else if (e.code === 'Digit2') tool = 'select';
    else if (e.code === 'BracketLeft') finer(-1);
    else if (e.code === 'BracketRight') finer(1);
    else if ((e.code === 'Delete' || e.code === 'Backspace') && app.selectedClips.length) app.deleteClips(app.selectedClips);
    else if ((e.code === 'ArrowLeft' || e.code === 'ArrowRight') && p) {
      const by = e.code === 'ArrowLeft' ? -1 : 1;
      seek(e.shiftKey ? cursor + by * beat * 4 : step(p, divisor, cursor, by));
    }
    else return;
    e.preventDefault();
  }

  onMount(() => () => engine.stopPreview());
</script>

<svelte:window onkeydown={keydown} />

{#if !p}
  <NoProject what="Chop is where you cut a song into clips." />
{:else}
  <div
    class="page" role="region" aria-label="Chop"
    ondragover={(e) => e.preventDefault()}
    ondrop={(e) => { e.preventDefault(); void add(e.dataTransfer?.files ?? null); }}
  >
    <div class="bar">
      <div class="files scroll">
        {#each p.sources as s (s.id)}
          <button class="btn small" aria-pressed={s.id === source?.id} onclick={() => { engine.stopPreview(); playing = false; sourceId = s.id; cursor = 0; range = undefined; }}>
            <span class="cut" style="max-width: 180px">{s.name}</span>
          </button>
        {/each}
        <button class="btn flat small" onclick={() => adder.click()}>Add audio</button>
        {#if source && p.sources.length > 1}
          <button class="btn flat small bad" onclick={() => app.removeSource(source.id)}>Remove this file</button>
        {/if}
        <input bind:this={adder} type="file" multiple hidden accept="audio/*,.mp3,.wav,.flac,.ogg,.m4a,.aac" onchange={() => { void add(adder.files); adder.value = ''; }} />
      </div>
      <div class="row tempo">
        <label class="row">Tempo
          <input class="field num" type="number" min="30" max="300" step="0.01" value={p.bpm} onchange={(e) => setBpm(e.currentTarget.valueAsNumber)} />
        </label>
        <button class="btn small" onclick={() => setBpm(p.bpm / 2)} aria-label="Half the tempo">÷2</button>
        <button class="btn small" onclick={() => setBpm(p.bpm * 2)} aria-label="Double the tempo">×2</button>
        <button class="btn small" title="Click along with the song, at least four times" onclick={tapTempo} onpointerleave={() => { if (taps.length > 3) app.commit(); taps = []; }}>Tap</button>
        <button class="btn small" onclick={findBeat}>Find the beat</button>
      </div>
    </div>

    {#if source}
      <Waveform
        source={source.id} duration={source.duration} {clips} bpm={p.bpm} offset={p.offset} {divisor} {tool} {mark}
        {playing} bind:cursor bind:range snapTo={near} onseek={seek} onhear={hear} oncut={cutAt} onuncut={uncut}
      />
    {/if}

    <div class="transport">
      <div class="seg" role="group" aria-label="What a click does">
        <button aria-pressed={tool === 'cut'} title="1" onclick={() => (tool = 'cut')}>Cut</button>
        <button aria-pressed={tool === 'select'} title="2" onclick={() => (tool = 'select')}>Select</button>
      </div>
      <button class="btn main play" onclick={toggle}>{playing ? 'Pause' : 'Play'}</button>
      <span class="num clock">{time(cursor, 2)}</span>
      <button class="btn" onclick={cutHere}>Cut here <kbd>C</kbd></button>
      {#if range}
        <button class="btn" onclick={() => range && hear(range.start, range.end)}>Hear selection</button>
        <button class="btn" onclick={makeClip}>Make a clip <kbd>Enter</kbd></button>
        <button class="btn flat" onclick={() => (range = undefined)}>Clear selection</button>
      {/if}
      <span class="grow"></span>
      <button class="btn flat" disabled={!app.canUndo} onclick={() => app.undo()}>Undo</button>
      <label class="row"><input type="checkbox" bind:checked={snap} /> Snap to the grid</label>
    </div>

    <div class="lower">
      <section class="panel">
        <div class="row"><h2 class="grow">Grid</h2><span class="quiet small">Lines per beat <kbd>[</kbd> <kbd>]</kbd></span></div>
        <div class="grid" role="group" aria-label="Lines per beat">
          {#each DIVISORS as d (d.n)}
            <button class="btn small" aria-pressed={divisor === d.n} style:--line={d.color || 'var(--ink)'} onclick={() => setDivisor(d.n)}><i></i>1/{d.n}</button>
          {/each}
        </div>
        <div class="shift">
          <span class="grow">Move grid, ms</span>
          {#each [-10, -1, 1, 10] as ms (ms)}<button class="btn small num" aria-label="Move the grid {ms} milliseconds" onclick={() => nudge(ms)}>{ms > 0 ? '+' : '−'}{Math.abs(ms)}</button>{/each}
        </div>
        <button class="btn small" title="Lines the grid up with the playhead" onclick={() => { p.offset = cursor % (beat * 4); app.commit(); }}>Start bar 1 at the playhead</button>
      </section>

      <section class="panel clips">
        <div class="row">
          <h2 class="grow">{clips.length ? plural(clips.length, 'clip') : 'No clips yet'}</h2>
          {#if unplaced.length}
            <button class="btn main" onclick={() => { app.fill(unplaced.map((c) => c.id)); app.chain = 0; app.page = 'map'; }}>Put {plural(unplaced.length, 'clip')} on keys</button>
          {:else if clips.length}
            <button class="btn" onclick={() => (app.page = 'map')}>See them on the keyboard</button>
          {/if}
        </div>
        {#if clips.length}
          <ul class="scroll">
            {#each clips as c (c.id)}
              <li>
                <button
                  class="chip" style:--c={hex(c.color)} aria-pressed={app.selectedClips.includes(c.id)}
                  onclick={(e) => { app.selectedClips = e.shiftKey ? [...app.selectedClips, c.id] : [c.id]; hear(c.start, c.end); }}
                >{c.name}</button>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="quiet">
            {#if mark === undefined}
              Click the waveform where the first clip should start. Clicks land on the grid lines. Hold Alt to cut anywhere.
            {:else}
              Now click where it should end. Every click after that makes the next clip.
            {/if}
          </p>
          <p class="quiet">You can also press <kbd>C</kbd> along with the song while it plays. Right-click a cut to remove it, or drag it to move it.</p>
        {/if}
      </section>

      {#if selected}
        <section class="panel one">
          <input class="field name" value={selected.name} maxlength="60" aria-label="Clip name" onchange={(e) => { selected.name = e.currentTarget.value.trim() || selected.name; app.commit(); }} />
          <p class="quiet num">{time(selected.start, 2)} to {time(selected.end, 2)}, {(selected.end - selected.start).toFixed(2)} s</p>
          <Swatches label="Clip colour" value={selected.color} onpick={(i) => { selected.color = i; app.commit(); }} />
          <div class="row">
            <button class="btn small" onclick={() => hear(selected.start, selected.end)}>Hear it</button>
            <button class="btn small bad" onclick={() => app.deleteClips(app.selectedClips)}>Delete {app.selectedClips.length > 1 ? plural(app.selectedClips.length, 'clip') : ''}</button>
          </div>
        </section>
      {/if}
    </div>
  </div>
{/if}

<style>
  .page { height: 100%; display: flex; flex-direction: column; gap: 12px; padding: 10px 24px 22px; }
  .bar { display: flex; justify-content: space-between; gap: 20px; }
  .files { display: flex; gap: 8px; padding: 2px 2px 5px; }
  .tempo { gap: 7px; }
  .tempo .field { width: 88px; }
  .transport { display: flex; align-items: center; gap: 10px; }
  .play { min-width: 84px; }
  .clock { width: 74px; font-size: 18px; font-weight: 700; }
  .lower { display: flex; gap: 14px; flex: 1; min-height: 246px; }
  .panel { background: var(--panel); border-radius: 14px; padding: 16px 18px; display: flex; flex-direction: column; gap: 12px; }
  .panel:first-child { width: 310px; flex: none; }
  .grid { display: grid; grid-template-columns: repeat(4, 1fr); gap: 8px 6px; }
  .grid .btn { padding-inline: 4px; gap: 6px; }
  .grid i { width: 4px; height: 15px; border-radius: 2px; background: var(--line); }
  .grid [aria-pressed='true'] i { background: currentColor; }
  .shift { display: flex; align-items: center; gap: 5px; font-weight: 600; }
  .shift .btn { padding-inline: 8px; }
  .small { font-size: 14px; }
  .clips { flex: 1; min-width: 0; }
  .clips ul { display: flex; flex-wrap: wrap; align-content: flex-start; gap: 6px; flex: 1; min-height: 0; padding: 3px; }
  .chip { border: 0; border-radius: 7px; padding: 5px 10px; min-width: 48px; background: var(--c); color: #0a0c26; font-weight: 650; font-size: 14px; }
  .chip[aria-pressed='true'] { box-shadow: 0 0 0 2px var(--panel), 0 0 0 4.5px var(--ink); }
  .one { width: 280px; flex: none; }
  .one .name { font-weight: 700; }
  input[type='checkbox'] { width: 17px; height: 17px; accent-color: var(--ink); }
</style>
