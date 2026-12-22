<script lang="ts">
  import { onMount } from 'svelte';
  import NoProject from '../components/NoProject.svelte';
  import Swatches from '../components/Swatches.svelte';
  import Waveform from '../components/Waveform.svelte';
  import { findHits, detectTempo, type Analysis } from '../lib/analysis';
  import { engine } from '../lib/audio';
  import { CHAINS, fillOrder } from '../lib/keys';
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
  let how = $state<'beats' | 'hits'>('beats');
  let every = $state(1);
  let sensitivity = $state(0.5);
  let analysis = $state.raw<Analysis>();
  let adder = $state() as HTMLInputElement;
  let taps: number[] = [];

  const beat = $derived(60 / (p?.bpm ?? 120));
  const from = $derived(range?.start ?? 0);
  const to = $derived(range?.end ?? source?.duration ?? 0);
  const steps = [{ v: 0.5, n: 'Half a beat' }, { v: 1, n: '1 beat' }, { v: 2, n: '2 beats' }, { v: 4, n: '1 bar' }, { v: 8, n: '2 bars' }, { v: 16, n: '4 bars' }];

  // Start with a cut length that fits on the keyboard.
  let sized = '';
  $effect(() => {
    if (!p || !source || sized === p.id) return;
    sized = p.id;
    const room = fillOrder(p.numberRow).length * CHAINS;
    every = steps.find((s) => s.v >= 1 && source.duration / (s.v * (60 / p.bpm)) <= room)?.v ?? 16;
  });

  $effect(() => {
    void app.audioVersion;
    const id = source?.id;
    analysis = undefined;
    if (id) void app.analysisOf(id).then((a) => { if (source?.id === id) analysis = a; });
  });

  const cuts = $derived.by(() => {
    if (!p || !source) return [];
    if (how === 'hits') {
      if (!analysis) return [];
      return [from, ...findHits(analysis, sensitivity, from + 0.05, to - 0.05), to];
    }
    const step = every * beat;
    const out: number[] = [];
    let n = Math.ceil((from - p.offset - 0.01) / step);
    for (; p.offset + n * step < to - 0.05; n++) out.push(Math.max(0, p.offset + n * step));
    out.push(Math.min(to, source.duration));
    return out.filter((t, i) => i === 0 || t - out[i - 1] > 0.03);
  });

  function cutNow() {
    if (!p || !source || cuts.length < 2) return;
    const { offset } = p;
    const label = (t: number, i: number) => {
      if (how === 'hits') return `Hit ${i + 1}`;
      const b = Math.round(((t - offset) / beat) * 2) / 2;
      const bar = Math.floor(b / 4) + 1;
      return every >= 4 ? `Bar ${bar}` : `${bar}.${(b - (bar - 1) * 4 + 1).toString().replace('.5', '+')}`;
    };
    app.cutInto(source.id, cuts.slice(0, -1).map((start, i) => ({ start, end: cuts[i + 1], name: label(start, i) })), from, to);
  }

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

  const nearBeat = (t: number) => (snap && p ? Math.max(0, p.offset + Math.round((t - p.offset) / (beat / 4)) * (beat / 4)) : t);

  /** Splits the clip under the playhead, or ends a new clip there. */
  function cutHere() {
    if (!source) return;
    const at = nearBeat(playing ? (engine.position ?? cursor) : cursor);
    const inside = clips.filter((c) => at > c.start + 0.02 && at < c.end - 0.02).sort((a, b) => a.end - a.start - (b.end - b.start))[0];
    if (inside) {
      app.splitClip(inside.id, at);
      return;
    }
    const before = Math.max(0, ...clips.filter((c) => c.end <= at + 0.02).map((c) => c.end));
    if (at - before > 0.05) app.addClip(source.id, before, at);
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
    else if (e.code === 'Escape') range = undefined;
    else if ((e.code === 'Delete' || e.code === 'Backspace') && app.selectedClips.length) app.deleteClips(app.selectedClips);
    else if (e.code === 'ArrowLeft') seek(cursor - beat);
    else if (e.code === 'ArrowRight') seek(cursor + beat);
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
        source={source.id} duration={source.duration} {clips} cuts={clips.length ? [] : cuts} bpm={p.bpm} offset={p.offset}
        {playing} bind:cursor bind:range snapTo={nearBeat} onseek={seek} onhear={hear}
      />
    {/if}

    <div class="transport">
      <button class="btn main play" onclick={toggle}>{playing ? 'Pause' : 'Play'}</button>
      <span class="num clock">{time(cursor, 2)}</span>
      <button class="btn" onclick={cutHere}>Cut here <kbd>C</kbd></button>
      {#if range}
        <button class="btn" onclick={() => range && hear(range.start, range.end)}>Hear selection</button>
        <button class="btn" onclick={makeClip}>Make a clip <kbd>Enter</kbd></button>
        <button class="btn flat" onclick={() => (range = undefined)}>Clear selection</button>
      {:else}
        <button class="btn flat" onclick={() => { p.offset = cursor % (beat * 4); app.commit(); }} title="Lines the beat grid up with the playhead">Start bar 1 here</button>
      {/if}
      <span class="grow"></span>
      <button class="btn flat" disabled={!app.canUndo} onclick={() => app.undo()}>Undo</button>
      <label class="row"><input type="checkbox" bind:checked={snap} /> Snap to the beat</label>
    </div>

    <div class="lower">
      <section class="panel">
        <h2>{range ? 'Cut the selection' : 'Cut the whole song'}</h2>
        <div class="seg fill" role="group" aria-label="Where to cut">
          <button aria-pressed={how === 'beats'} onclick={() => (how = 'beats')}>On the beat</button>
          <button aria-pressed={how === 'hits'} onclick={() => (how = 'hits')}>On each hit</button>
        </div>
        {#if how === 'beats'}
          <div class="steps" role="group" aria-label="Clip length">
            {#each steps as s (s.v)}<button class="btn small" aria-pressed={every === s.v} onclick={() => (every = s.v)}>{s.n}</button>{/each}
          </div>
        {:else}
          <label>Fewer cuts or more
            <input type="range" min="0" max="1" step="0.01" bind:value={sensitivity} />
          </label>
        {/if}
        <button class="btn" class:main={!clips.length} disabled={cuts.length < 2} onclick={cutNow}>Cut into {plural(Math.max(0, cuts.length - 1), 'clip')}</button>
        {#if clips.length}<p class="quiet small">This replaces the clips that are there now.</p>{/if}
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
          <p class="quiet">Cut the song automatically, or drag across the waveform to pick a part and make a clip from it.</p>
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
  .steps { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px 6px; }
  .steps .btn { padding-inline: 4px; }
  .small { font-size: 14px; }
  .clips { flex: 1; min-width: 0; }
  .clips ul { display: flex; flex-wrap: wrap; align-content: flex-start; gap: 6px; flex: 1; min-height: 0; padding: 3px; }
  .chip { border: 0; border-radius: 7px; padding: 5px 10px; min-width: 48px; background: var(--c); color: #0a0c26; font-weight: 650; font-size: 14px; }
  .chip[aria-pressed='true'] { box-shadow: 0 0 0 2px var(--panel), 0 0 0 4.5px var(--ink); }
  .one { width: 280px; flex: none; }
  .one .name { font-weight: 700; }
  input[type='checkbox'] { width: 17px; height: 17px; accent-color: var(--ink); }
</style>
