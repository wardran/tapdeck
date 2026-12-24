<script module lang="ts">
  /** Songs that were already muted for their stems once. */
  const eased = new Set<string>();
</script>

<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import NoProject from '../components/NoProject.svelte';
  import Stems from '../components/Stems.svelte';
  import Fades from '../components/Fades.svelte';
  import Swatches from '../components/Swatches.svelte';
  import Tracks from '../components/Tracks.svelte';
  import { detectTempo, part, skipSilence } from '../lib/analysis';
  import { engine } from '../lib/audio';
  import { reveal, stepIn } from '../lib/cliplist';
  import { beats, DIVISORS, sectionAt, sections, snap as snapTo, step, type Section, type Timing } from '../lib/grid';
  import { metronome } from '../lib/metronome.svelte';
  import { hex } from '../lib/palette';
  import { app } from '../lib/state.svelte';
  import type { Clip } from '../lib/types';
  import { clamp, plural, time } from '../lib/util';

  const p = $derived(app.project);
  let sourceId = $state<string>();
  const source = $derived(p?.sources.find((s) => s.id === sourceId) ?? p?.sources[0]);
  const clips = $derived(p?.clips.filter((c) => c.source === source?.id) ?? []);
  const picked = $derived(clips.filter((c) => app.selectedClips.includes(c.id)));
  const selected = $derived(picked.length === 1 ? picked[0] : undefined);
  /** At least two picked clips touch, so joining does something. */
  const joinable = $derived(picked.some((c, i) => i > 0 && c.start <= picked[i - 1].end + 0.002));
  const unplaced = $derived(p?.clips.filter((c) => !app.placed.has(c.id)) ?? []);

  let cursor = $state(0);
  let playing = $state(false);
  let range = $state<{ start: number; end: number }>();
  let snap = $state(true);
  let tool = $state<'cut' | 'select'>('cut');
  /** The first cut, waiting for a second one to make a clip. */
  let mark = $state<number>();
  let adder = $state() as HTMLInputElement;
  let list = $state<HTMLElement>();
  /** The clip last picked in the list. While it stays selected, or after deleting it, the arrow keys go through the list instead of moving the playhead. */
  let listed = $state<string>();
  const browsing = $derived(listed !== undefined && (app.selectedClips.includes(listed) || !app.clipById.has(listed)));
  let taps: number[] = [];
  let speed = $state(1);
  let stemming = $state(false);
  /** The track itself was picked, by its name or with the arrow keys, not something in it. Only then does Delete remove it. */
  let held = $state(false);
  let naming = $state<string>();
  $effect(() => {
    if (app.selectedClips.length) held = false;
  });
  const length = $derived(Math.max(0, ...(p?.sources.map((s) => s.duration) ?? [])));
  const levels = () => p?.sources.map((s) => (app.hears(s.id) ? 1 : 0)) ?? [];
  $effect(() => {
    engine.fade(levels());
  });
  // Audio that comes or goes while playing joins in or drops out.
  let was = '';
  $effect(() => {
    const now = p?.sources.map((s) => s.id).join() ?? '';
    untrack(() => {
      if (was && now !== was && playing) seek(engine.position ?? cursor);
      was = now;
    });
  });

  /** The timing point in charge at the playhead. The timing tools work on it. */
  const here = $derived(p ? sectionAt(p, cursor) : undefined);
  const points = $derived(p ? sections(p) : []);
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

  /** Goes up each time something starts to play, also from another place or at another speed. */
  let starts = $state(0);
  // The metronome clicks on the grid, so a wrong tempo or start can be heard. It follows every change to them at once.
  $effect(() => {
    if (!metronome.on || !p) return;
    const t = { bpm: p.bpm, offset: p.offset, changes: p.changes.map((c) => ({ at: c.at, bpm: c.bpm })) };
    void starts;
    const on = playing;
    untrack(() => {
      const now = engine.previewing;
      // A little past the end, so the pulse goes on when it stops.
      if (on && now) metronome.follow(beats(t, now.from, now.to + 2).map((b) => ({ ...b, at: (b.at - now.from) / now.speed })), now.at);
    });
  });
  // With nothing playing, it goes on by itself at the tempo of the playhead.
  $effect(() => {
    if (metronome.on && !playing) untrack(() => metronome.alone(() => here?.bpm ?? 120, true));
  });

  function toggle() {
    if (playing) {
      cursor = engine.position ?? cursor;
      engine.stopPreview();
      playing = false;
    } else if (source) {
      start(cursor >= length - 0.05 ? 0 : cursor);
    }
  }
  function start(from: number) {
    if (!source || !p) return;
    cursor = from;
    playing = true;
    const over = () => (playing = false);
    engine.playTracks(p.sources.map((s) => s.id), levels(), from, over, speed);
    starts++;
  }

  function setSpeed(v: number) {
    const at = playing ? engine.position : undefined;
    speed = v;
    if (at !== undefined) seek(at);
  }

  const hearClips = (list: Clip[]) => hear(list[0].start, Math.max(...list.map((c) => c.end)), list);
  function hear(start: number, end: number, faded: Clip[] = []) {
    if (!source) return;
    playing = true;
    cursor = start;
    engine.play(source.id, start, end, () => { playing = false; cursor = start; }, speed, faded);
    starts++;
  }

  function seek(t: number) {
    cursor = clamp(t, 0, length);
    if (playing) start(cursor);
  }

  /** The playhead was moved by hand, so the arrow keys are for it again. */
  function goTo(t: number) {
    listed = undefined;
    seek(t);
  }

  /** Selects the clip an arrow key leads to in the list, and plays it. */
  function browse(code: string): boolean {
    if (!list) return false;
    const from = clips.findIndex((c) => c.id === (browsing ? listed : selected?.id));
    // With nothing selected, or after deleting a clip, start at the playhead.
    const to = from < 0 && code.startsWith('Arrow') ? Math.max(0, clips.findIndex((c) => c.end > cursor + 0.002)) : stepIn(list, from, code);
    if (to === undefined) return false;
    if (to === from && browsing) return true;
    pick(clips[to]);
    reveal(list, to);
    return true;
  }

  function pick(c: Clip, add = false) {
    listed = c.id;
    app.selectedClips = add ? [...app.selectedClips, c.id] : [c.id];
    hearClips([c]);
  }

  const near = (t: number) => (snap && p ? snapTo(p, divisor, t) : t);

  function cutAt(t: number) {
    if (!source) return;
    held = false;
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

  const MS = 1000;
  const setBpm = (s: Section, v: number) => {
    if (Number.isFinite(v)) app.retime((t) => void (own(t, s).bpm = clamp(v, 30, 300)));
  };
  const setAt = (s: Section, v: number) => {
    if (!Number.isFinite(v) || !source) return;
    const at = clamp(v, 0, source.duration);
    app.retime((t) => {
      if (s.change < 0) t.offset = at;
      else t.changes[s.change].at = Math.max(at, t.offset + 0.02);
    });
  };
  /** What holds a section's tempo: the project itself, or one of its changes. */
  const own = (t: Timing, s: Section): { bpm: number } => (s.change < 0 ? t : t.changes[s.change]);

  function addPoint() {
    if (!p || !here) return;
    const at = playing ? (engine.position ?? cursor) : cursor;
    if (at <= p.offset + 0.02) {
      app.toast('Move the playhead to where the tempo changes, after bar 1.');
      return;
    }
    if (points.some((s) => Math.abs(s.at - at) < 0.02)) {
      app.toast('There is already a timing point here.');
      return;
    }
    const { bpm } = here;
    app.retime((t) => void t.changes.push({ at, bpm }));
  }

  function makeClip() {
    if (!source || !range) return;
    app.addClip(source.id, range.start, range.end);
    range = undefined;
  }

  function tapTempo() {
    const now = performance.now();
    if (taps.length && now - taps[taps.length - 1] > 2500) taps = [];
    taps.push(now);
    if (taps.length < 4 || !p || !here) return;
    // Tapping along with a slowed song still gives the real tempo.
    const slow = playing ? speed : 1;
    own(p, here).bpm = clamp(Math.round((60000 * (taps.length - 1)) / (now - taps[0]) / slow), 30, 300);
  }

  async function findBeat() {
    const a = source && (await app.analysisOf(source.id));
    if (!a || !p || !here) return;
    const s = here;
    const from = s.change < 0 ? 0 : s.at;
    const found = await detectTempo(part(a, from, Math.min(s.end, source.duration)));
    app.retime((t) => {
      if (s.change < 0) {
        Object.assign(t, skipSilence(a, found));
        return;
      }
      // Keep the point where it was put, moved only to the nearest bar line.
      const bar = 240 / found.bpm;
      const off = found.offset - Math.round(found.offset / bar) * bar;
      Object.assign(t.changes[s.change], { bpm: found.bpm, at: s.at + off });
    });
  }

  async function add(files: FileList | null) {
    if (!files?.length) return;
    const id = await app.addFiles([...files]);
    if (!id) return;
    stemming = false;
    toTrack(id);
  }

  $effect(() => {
    if (p?.sources.length) untrack(ease);
  });
  function ease() {
    // A song and its stems are the same sound twice, which is loud and hides what muting does.
    for (const s of p?.sources ?? []) {
      const stems = p!.sources.filter((o) => o !== s && o.duration === s.duration && o.name.endsWith(`, ${s.name.slice(0, 44)}`));
      if (stems.length < 2 || eased.has(s.id)) continue;
      eased.add(s.id);
      if (!app.muted.includes(s.id)) app.toggleMute(s.id);
      app.toast(`${s.name} starts muted, because its stems play the same sound.`);
    }
  }
  /** Goes to another track. What was selected stays behind, so nothing out of view gets deleted. */
  function toTrack(id: string) {
    held = false;
    if (id === source?.id) return;
    app.selectedClips = [];
    listed = undefined;
    range = undefined;
    sourceId = id;
  }
  function hold(id: string) {
    toTrack(id);
    app.selectedClips = [];
    listed = undefined;
    held = true;
  }
  function nextTrack(by: number) {
    const i = p!.sources.findIndex((s) => s.id === source?.id);
    hold(p!.sources[clamp(i + by, 0, p!.sources.length - 1)].id);
  }

  function removeTrack(id: string) {
    const all = p!.sources;
    const i = all.findIndex((s) => s.id === id);
    if (all.length < 2) {
      app.toast('This is the only track. Add another one before you remove it.');
      return;
    }
    const { name } = all[i];
    if (id === source?.id) toTrack((all[i + 1] ?? all[i - 1]).id);
    app.removeSource(id);
    app.toast(`Removed ${name}. Ctrl Z brings it back.`);
  }

  /** The menu of a track, with its clip on top if the click was on one. */
  function menu(e: MouseEvent, id?: string, clip?: Clip) {
    const addAudio = { name: 'Add audio', key: 'A', run: () => adder.click() };
    const at = { x: e.clientX, y: e.clientY };
    if (!id) {
      app.menu = { ...at, title: 'Tracks', items: [addAudio] };
      return;
    }
    if (!clip) hold(id);
    else if (!app.selectedClips.includes(clip.id)) app.selectedClips = [clip.id];
    const what = picked.length > 1 ? plural(picked.length, 'clip') : 'clip';
    app.menu = {
      ...at, title: source?.name ?? '',
      items: [
        ...(clip ? [
          { name: `Play ${what}`, key: 'Enter', run: () => hearClips(picked) },
          { name: `Delete ${what}`, key: 'Delete', bad: true, run: () => app.deleteClips(app.selectedClips) },
        ] : []),
        { name: app.muted.includes(id) ? 'Unmute' : 'Mute', key: 'M', apart: !!clip, run: () => app.toggleMute(id) },
        { name: app.solo.includes(id) ? 'Stop solo' : 'Solo', key: 'S', run: () => app.toggleSolo(id) },
        { name: 'Rename', run: () => (naming = id) },
        { name: 'Split into stems', run: openStems },
        { ...addAudio, apart: true },
        // With a clip selected, the Delete key is for the clip.
        { name: 'Remove track', key: clip ? undefined : 'Delete', bad: true, run: () => removeTrack(id) },
      ],
    };
  }

  function openStems() {
    engine.stopPreview();
    metronome.off();
    playing = false;
    stemming = true;
  }

  function keydown(e: KeyboardEvent) {
    if (!source || stemming || app.busy || app.confirm || e.altKey) return;
    if (e.target instanceof HTMLInputElement && e.target.type !== 'range') return;
    if ((e.ctrlKey || e.metaKey) && e.code === 'KeyA') {
      e.preventDefault();
      range = undefined;
      app.selectedClips = clips.map((c) => c.id);
      return;
    }
    if (e.ctrlKey || e.metaKey) return;
    if ((e.target as HTMLElement).matches?.('button:focus-visible') && (e.code === 'Space' || e.code === 'Enter')) return;
    if (e.code === 'Space') toggle();
    else if (e.code === 'KeyC') cutHere();
    else if (e.code === 'Enter' && range) makeClip();
    else if (e.code === 'Enter' && selected) hearClips([selected]);
    else if (e.code === 'Escape') { range = undefined; mark = undefined; app.selectedClips = []; held = false; }
    else if (e.code === 'Digit1') tool = 'cut';
    else if (e.code === 'Digit2') tool = 'select';
    else if (e.code === 'BracketLeft') finer(-1);
    else if (e.code === 'BracketRight') finer(1);
    else if ((e.code === 'Delete' || e.code === 'Backspace') && picked.length) app.deleteClips(app.selectedClips);
    // Not while the key is held down: a track takes its clips along.
    else if ((e.code === 'Delete' || e.code === 'Backspace') && held && !e.repeat) removeTrack(source.id);
    else if (e.code === 'KeyA' && !e.repeat) adder.click();
    else if (e.code === 'KeyT' && !e.repeat) metronome.toggle();
    else if (e.code === 'KeyM') app.toggleMute(source.id);
    else if (e.code === 'KeyS') app.toggleSolo(source.id);
    // With a clip selected they go through the clips instead, below.
    else if (p!.sources.length > 1 && !browsing && !app.selectedClips.length && !(e.target instanceof HTMLInputElement) && (e.code === 'ArrowUp' || e.code === 'ArrowDown')) nextTrack(e.code === 'ArrowUp' ? -1 : 1);
    else if (e.code === 'KeyJ' && joinable) app.joinClips(app.selectedClips);
    else if (!e.shiftKey && !(e.target instanceof HTMLInputElement) && (browsing || !/^Arrow(Left|Right)$/.test(e.code)) && browse(e.code)) { /* went to another clip */ }
    else if ((e.code === 'ArrowLeft' || e.code === 'ArrowRight') && p) {
      const by = e.code === 'ArrowLeft' ? -1 : 1;
      seek(e.shiftKey ? cursor + by * (here?.beat ?? 0.5) * 4 : step(p, divisor, cursor, by));
    }
    else return;
    e.preventDefault();
  }

  onMount(() => () => {
    engine.stopPreview();
    metronome.off();
    metronome.alone();
  });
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
      <div class="row grow">
        {#if !stemming}
          <button class="btn small tight" title="You can also drop files on the tracks" onclick={() => adder.click()}>Add audio <kbd>A</kbd></button>
          {#if source}
            <button class="btn small num split" title="Takes {source.name} apart into vocals, drums, bass and the rest" onclick={openStems}>
              {#if app.splitting?.source === source.id}Splitting {Math.round(app.splitting.done * 100)}%{:else}Split <span class="cut">{source.name}</span> into stems{/if}
            </button>
          {/if}
        {/if}
        <input bind:this={adder} type="file" multiple hidden accept="audio/*,.mp3,.wav,.flac,.ogg,.m4a,.aac" onchange={() => { void add(adder.files); adder.value = ''; }} />
      </div>
      {#if !stemming}<div class="row">
        <span class="label">Grid <kbd>[</kbd> <kbd>]</kbd></span>
        <div class="grid" role="group" aria-label="Lines per beat">
          {#each DIVISORS as d (d.n)}
            <button class="btn small" aria-pressed={divisor === d.n} style:--line={d.color || 'var(--ink)'} onclick={() => setDivisor(d.n)}><i></i>1/{d.n}</button>
          {/each}
        </div>
      </div>{/if}
    </div>

    {#if source && stemming}
      {#key source.id}<Stems {source} onclose={() => (stemming = false)} onmade={(id) => { stemming = false; toTrack(id); }} />{/key}
    {:else}
    {#if source}
      <Tracks
        sources={p.sources} clips={p.clips} active={source.id} {held} timing={p} {divisor} {tool} {mark}
        {playing} bind:cursor bind:range bind:naming snapTo={near} onpick={toTrack} onhold={hold} onadd={() => adder.click()} onmenu={menu} onseek={goTo} onhear={(c) => hearClips([c])} oncut={cutAt} onuncut={uncut}
      />
    {/if}

    <div class="transport">
      <div class="seg" role="group" aria-label="What a click does">
        <button aria-pressed={tool === 'cut'} title="1" onclick={() => (tool = 'cut')}>Cut</button>
        <button aria-pressed={tool === 'select'} title="2" onclick={() => (tool = 'select')}>Select</button>
      </div>
      <button class="btn main play" onclick={toggle}>{playing ? 'Pause' : 'Play'}</button>
      <span class="num clock">{time(cursor, 2)}</span>
      <div class="seg speed" role="group" aria-label="Speed">
        {#each [0.25, 0.5, 0.75, 1] as v (v)}<button aria-pressed={speed === v} title="Play at {v * 100}% speed. The pitch stays the same" onclick={() => setSpeed(v)}>{v * 100}%</button>{/each}
      </div>
      <button class="btn metro" aria-pressed={metronome.on} aria-label="Metronome" title="Metronome, on the beats of your grid (T)" onclick={() => metronome.toggle()}>
        <svg viewBox="0 0 20 20" width="20" height="20" aria-hidden="true"><path d="M7.2 2.5h5.6l3.2 15H4z" /><path d="M5.2 12.5h9.6" /><path class="hand" style:rotate="{metronome.beat < 0 ? 0 : metronome.beat % 2 ? 24 : -24}deg" d="M10 13V4.5" /></svg><span>Metronome</span>
      </button>
      {#if picked.length > 1}
        <button class="btn" onclick={() => hearClips(picked)}>Hear them</button>
        <button class="btn bad" onclick={() => app.deleteClips(app.selectedClips)}>Delete {plural(picked.length, 'clip')}</button>
        {#if joinable}<button class="btn" onclick={() => app.joinClips(app.selectedClips)} title="J">Join</button>{/if}
      {:else if range}
        <button class="btn" onclick={() => range && hear(range.start, range.end)}>Hear it</button>
        <button class="btn" onclick={makeClip}>Make a clip <kbd>Enter</kbd></button>
      {:else}
        <button class="btn" onclick={cutHere}>Cut here <kbd>C</kbd></button>
      {/if}
      <span class="grow"></span>
      <button class="btn flat" disabled={!app.canUndo} onclick={() => app.undo()}>Undo</button>
      <label class="row"><input type="checkbox" bind:checked={snap} /> Snap</label>
    </div>

    {#if app.tools}<div class="lower">
      <section class="panel timing">
        <div class="row"><h2 class="grow">Timing</h2><button class="btn small" title="Starts a new tempo at the playhead" onclick={addPoint}>Add timing point</button></div>
        <ul class="points scroll">
          {#each points as s (s.change)}
            <li class:here={s.change === here?.change && points.length > 1}>
              <button class="go num" title="Go there" onclick={() => goTo(s.at)}>Bar {s.first / 4 + 1}</button>
              <label><input class="field num" type="number" min="0" step="1" aria-label="Offset of bar {s.first / 4 + 1} in milliseconds" value={Math.round(s.at * MS)} onchange={(e) => setAt(s, e.currentTarget.valueAsNumber / MS)} /> ms</label>
              <label><input class="field num" type="number" min="30" max="300" step="0.01" aria-label="Tempo from bar {s.first / 4 + 1}" value={Math.round(s.bpm * 100) / 100} onchange={(e) => setBpm(s, e.currentTarget.valueAsNumber)} /> BPM</label>
              {#if s.change >= 0}<button class="btn flat small bad" aria-label="Remove this timing point" title="Remove" onclick={() => app.retime((t) => void t.changes.splice(s.change, 1))}>×</button>{/if}
            </li>
          {/each}
        </ul>
        {#if here}
          <div class="tools">
            <button class="btn small" onclick={() => setBpm(here, here.bpm / 2)} aria-label="Half the tempo">÷2</button>
            <button class="btn small" onclick={() => setBpm(here, here.bpm * 2)} aria-label="Double the tempo">×2</button>
            <button class="btn small" title="Click along with the song, at least four times" onclick={tapTempo} onpointerleave={() => { if (taps.length > 3) app.retime(() => {}); taps = []; }}>Tap</button>
            <button class="btn small" onclick={findBeat}>Find</button>
            {#each [-10, -1, 1, 10] as ms (ms)}<button class="btn small num" aria-label="Move the grid {ms} milliseconds" title="Move the grid, in milliseconds" onclick={() => setAt(here, here.at + ms / MS)}>{ms > 0 ? '+' : '−'}{Math.abs(ms)}</button>{/each}
          </div>
        {/if}
        <button class="btn small" title="Lines the grid up with the playhead" onclick={() => app.retime((t) => void (t.offset = cursor))}>Start bar 1 at the playhead</button>
      </section>

      <section class="panel clips">
        <div class="row">
          <h2 class="grow cut">{clips.length ? plural(clips.length, 'clip') : 'No clips yet'}{p.sources.length > 1 ? ` in ${source?.name}` : ''}</h2>
          {#if unplaced.length}
            <button class="btn main" onclick={() => { app.fill(unplaced.map((c) => c.id)); app.chain = 0; app.page = 'map'; }}>Put {plural(unplaced.length, 'clip')} on keys</button>
          {:else if clips.length}
            <button class="btn" onclick={() => (app.page = 'map')}>See them on the keyboard</button>
          {/if}
        </div>
        {#if clips.length}
          <ul class="scroll" bind:this={list}>
            {#each clips as c (c.id)}
              <li>
                <button
                  class="chip" style:--c={hex(c.color)} aria-pressed={app.selectedClips.includes(c.id)}
                  onclick={(e) => pick(c, e.shiftKey)}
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
          <p class="quiet">You can also press <kbd>C</kbd> along with the song while it plays. Right-click a cut to remove it, or drag it to move it. Drag across several clips to select them.</p>
        {/if}
      </section>

      {#if selected}
        <section class="panel one">
          <input class="field name" value={selected.name} maxlength="60" aria-label="Clip name" onchange={(e) => { selected.name = e.currentTarget.value.trim() || selected.name; app.commit(); }} />
          <p class="quiet num">{time(selected.start, 2)} to {time(selected.end, 2)}, {(selected.end - selected.start).toFixed(2)} s</p>
          <Swatches label="Clip colour" value={selected.color} onpick={(i) => { selected.color = i; app.commit(); }} />
          <Fades clips={picked} />
          <div class="row">
            <button class="btn small" onclick={() => hearClips([selected])}>Hear it</button>
            <button class="btn small bad" onclick={() => app.deleteClips(app.selectedClips)}>Delete</button>
          </div>
        </section>
      {:else if picked.length}
        <section class="panel one">
          <h2>{plural(picked.length, 'clip')}</h2>
          <Fades clips={picked} />
          <p class="quiet">The fades go on all of them.</p>
        </section>
      {/if}
    </div>{/if}
    {/if}
  </div>
{/if}

<style>
  .page { height: 100%; display: flex; flex-direction: column; gap: 12px; padding: 10px 24px 22px; }
  .bar { display: flex; justify-content: space-between; gap: 20px; }
  .bar .row { gap: 6px; }
  .tight { flex: none; }
  .split { min-width: 0; gap: 5px; }
  .split .cut { max-width: 210px; }
  .label { font-weight: 600; white-space: nowrap; }
  .transport { display: flex; align-items: center; gap: 8px; }
  .speed button { padding-inline: 7px; font-size: 14px; }
  .play { min-width: 84px; }
  .metro { padding-inline: 7px; }
  .metro svg { fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .hand { transform-origin: 10px 13px; transition: rotate 120ms ease-out; }
  @media (max-width: 1180px) { .metro span { display: none; } }
  .clock { width: 70px; font-size: 18px; font-weight: 700; }
  .lower { display: flex; gap: 14px; flex: 1; min-height: 246px; }
  .panel { background: var(--panel); border-radius: 14px; padding: 16px 18px; display: flex; flex-direction: column; gap: 12px; }
  .timing { width: 336px; flex: none; gap: 10px; }
  .points { flex: 1; min-height: 40px; margin: 0 -8px; padding: 0 2px; }
  .points li { display: grid; grid-template-columns: 1fr auto auto 24px; align-items: center; gap: 7px; padding: 3px 4px 3px 8px; border-radius: 9px; }
  .points .here { background: color-mix(in srgb, var(--ink) 10%, transparent); }
  .points label { display: flex; align-items: center; gap: 5px; font-weight: 600; font-size: 14px; }
  .points .field { width: 76px; appearance: textfield; -moz-appearance: textfield; min-height: 32px; padding-inline: 8px; }
  .go { border: 0; background: none; padding: 4px 0; font-weight: 650; text-align: left; white-space: nowrap; }
  .go:hover { text-decoration: underline; }
  .points .field::-webkit-inner-spin-button { display: none; }
  .points .btn { padding-inline: 0; }
  .tools { display: grid; grid-template-columns: repeat(8, auto); gap: 5px; }
  .tools .btn { padding-inline: 5px; }
  .grid { display: flex; gap: 5px; }
  .grid .btn { padding-inline: 8px; gap: 6px; }
  .grid i { width: 4px; height: 15px; border-radius: 2px; background: var(--line); }
  .grid [aria-pressed='true'] i { background: currentColor; }
  .small { font-size: 14px; }
  .clips { flex: 1; min-width: 0; }
  .clips ul { display: flex; flex-wrap: wrap; align-content: flex-start; gap: 6px; flex: 1; min-height: 0; padding: 3px; }
  .chip { border: 0; border-radius: 7px; padding: 5px 10px; min-width: 48px; background: var(--c); color: #0a0c26; font-weight: 650; font-size: 14px; }
  .chip[aria-pressed='true'] { box-shadow: 0 0 0 2px var(--panel), 0 0 0 4.5px var(--ink); }
  .one { width: 280px; flex: none; gap: 9px; }
  .one .name { font-weight: 700; }
  input[type='checkbox'] { width: 17px; height: 17px; accent-color: var(--ink); }
</style>
