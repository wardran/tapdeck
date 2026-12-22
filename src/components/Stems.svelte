<script lang="ts">
  import { onMount } from 'svelte';
  import { engine } from '../lib/audio';
  import { hex } from '../lib/palette';
  import { app } from '../lib/state.svelte';
  import { mix, STEM_NAME, STEMS, type StemId, type Stems } from '../lib/stems';
  import type { Source } from '../lib/types';
  import { clamp, plural, time } from '../lib/util';

  let { source, onclose, onmade }: { source: Source; onclose: () => void; onmade: (id: string) => void } = $props();

  const COLOR: Record<StemId, number> = { vocals: 11, drums: 1, bass: 7, other: 5 };
  const PRESETS: { name: string; on: StemId[] }[] = [
    { name: 'Vocals only', on: ['vocals'] },
    { name: 'No vocals', on: ['drums', 'bass', 'other'] },
    { name: 'Drums and bass', on: ['drums', 'bass'] },
    { name: 'No drums', on: ['vocals', 'bass', 'other'] },
  ];

  let stems = $state.raw<Stems>();
  /** These came from the quick splitter. */
  let rough = $state(false);
  let on = $state<Record<StemId, boolean>>({ vocals: true, drums: false, bass: false, other: false });
  let level = $state<Record<StemId, number>>({ vocals: 1, drums: 1, bass: 1, other: 1 });
  let playing = $state(false);
  let cursor = $state(0);
  let typed = $state('');
  let copyCuts = $state(true);

  const chosen = $derived(STEMS.filter((s) => on[s] && level[s] > 0));
  const whole = $derived(STEMS.every((s) => on[s] && level[s] === 1));
  const isPreset = (set: StemId[]) => STEMS.every((s) => on[s] === set.includes(s));
  const suggestion = $derived(
    isPreset(['drums', 'bass', 'other']) ? 'No vocals' : isPreset(['vocals', 'bass', 'other']) ? 'No drums'
      : chosen.map((s, i) => (i ? STEM_NAME[s].toLowerCase() : STEM_NAME[s])).join(' + '));
  const cuts = $derived(app.project?.clips.filter((c) => c.source === source.id).length ?? 0);
  const work = $derived(app.splitting?.source === source.id ? app.splitting : undefined);
  const wait = $derived.by(() => {
    if (!work || work.quick) return '';
    if (work.left === undefined) return 'Working out how long this will take';
    return work.left < 50 ? 'Less than a minute left' : `About ${plural(Math.round(work.left / 60) || 1, 'minute')} left`;
  });

  const levels = () => STEMS.map((s) => (on[s] ? level[s] : 0));
  $effect(() => engine.fade(levels()));

  let here = false;
  function take(made: { parts: Stems; quick: boolean }) {
    stems = made.parts;
    rough = made.quick;
  }
  async function begin(quick: boolean) {
    engine.stopPreview();
    playing = false;
    stems = undefined;
    await app.split(source.id, quick);
  }
  // It may have been started before this screen was opened, so watch for the result instead of waiting for it.
  let busy = false;
  $effect(() => {
    const now = !!work;
    if (busy && !now && here && !stems) {
      const made = app.stems.get(source.id);
      if (made) take(made);
      else onclose();
    }
    busy = now;
  });

  onMount(() => {
    here = true;
    let raf = 0;
    const tick = () => {
      if (playing) cursor = engine.position ?? cursor;
      raf = requestAnimationFrame(tick);
    };
    tick();
    const ready = app.stems.get(source.id);
    if (ready) take(ready);
    else if (!work) void begin(false);
    return () => {
      here = false;
      cancelAnimationFrame(raf);
      engine.stopPreview();
    };
  });

  function start(from: number) {
    if (!stems) return;
    cursor = from >= source.duration - 0.05 ? 0 : from;
    playing = true;
    engine.playTogether(STEMS.map((s) => stems![s]), levels(), cursor, () => (playing = false));
  }
  function toggle() {
    if (!playing) return start(cursor);
    cursor = engine.position ?? cursor;
    engine.stopPreview();
    playing = false;
  }
  function seek(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const t = clamp((e.clientX - r.left) / r.width, 0, 1) * source.duration;
    if (playing) start(t);
    else cursor = t;
  }
  function pick(set: readonly StemId[]) {
    for (const s of STEMS) on[s] = set.includes(s);
  }

  async function add(apart: boolean) {
    if (!stems || !chosen.length || whole) return;
    const all = stems;
    const short = source.name.slice(0, 44);
    const made = apart
      ? chosen.map((s) => ({ name: `${STEM_NAME[s]}, ${short}`, make: () => mix([{ buffer: all[s], level: level[s] }]) }))
      : [{ name: typed.trim().slice(0, 80) || `${suggestion}, ${short}`, make: () => mix(chosen.map((s) => ({ buffer: all[s], level: level[s] }))) }];
    engine.stopPreview();
    playing = false;
    const id = await app.addStems(source.id, made, cuts > 0 && copyCuts);
    if (!id) return;
    app.toast(made.length > 1 ? `Added ${plural(made.length, 'stem')}` : 'Stem added');
    onmade(id);
  }

  /** The shape of a sound, drawn once per size. */
  const shape = (buffer: AudioBuffer, color: string) => (canvas: HTMLCanvasElement) => {
    const draw = () => {
      const w = Math.round(canvas.clientWidth * devicePixelRatio);
      const h = Math.round(canvas.clientHeight * devicePixelRatio);
      if (!w || !h) return;
      canvas.width = w;
      canvas.height = h;
      const g = canvas.getContext('2d')!;
      g.fillStyle = color;
      const [l, r] = [buffer.getChannelData(0), buffer.getChannelData(1)];
      const step = buffer.length / w;
      const skip = Math.max(1, Math.floor(step / 160));
      for (let x = 0; x < w; x++) {
        let top = 0;
        for (let i = Math.floor(x * step); i < (x + 1) * step && i < buffer.length; i += skip) top = Math.max(top, Math.abs(l[i]), Math.abs(r[i]));
        const tall = Math.max(devicePixelRatio, Math.min(1, top) ** 0.8 * h);
        g.fillRect(x, (h - tall) / 2, 1, tall);
      }
    };
    const watch = new ResizeObserver(draw);
    watch.observe(canvas);
    return () => watch.disconnect();
  };

  function keydown(e: KeyboardEvent) {
    if (app.busy || app.confirm || e.altKey || e.ctrlKey || e.metaKey) return;
    if (e.target instanceof HTMLInputElement && e.target.type === 'text') return;
    const n = ['Digit1', 'Digit2', 'Digit3', 'Digit4'].indexOf(e.code);
    if (e.code === 'Escape') onclose();
    else if (!stems) return;
    else if ((e.target as HTMLElement).matches?.('button:focus-visible') && (e.code === 'Space' || e.code === 'Enter')) return;
    else if (n >= 0) on[STEMS[n]] = !on[STEMS[n]];
    else if (e.code === 'Space') toggle();
    else return;
    e.preventDefault();
  }
</script>

<svelte:window onkeydown={keydown} />

<div class="stems">
  <div class="row top">
    <h2 class="cut">Stems from {source.name}</h2>
    <span class="grow"></span>
    {#if stems}
      {#each PRESETS as set (set.name)}
        <button class="btn small" aria-pressed={isPreset(set.on)} onclick={() => pick(set.on)}>{set.name}</button>
      {/each}
      {#if rough}<button class="btn small" title="These came from the quick splitter" onclick={() => begin(false)}>Split it properly</button>{/if}
    {/if}
    <button class="btn flat small" onclick={onclose}>Back to cutting</button>
  </div>

  {#if stems}
    <ul class="parts">
      {#each STEMS as s, i (s)}
        <li class:off={!on[s]} style:--c={hex(COLOR[s])}>
          <button class="key" aria-pressed={on[s]} onclick={() => (on[s] = !on[s])}>
            <span class="num">{i + 1}</span>{STEM_NAME[s]}
          </button>
          <button class="wave" aria-label="Move the playhead in {STEM_NAME[s].toLowerCase()}" tabindex="-1" onclick={seek}>
            <canvas {@attach shape(stems[s], hex(COLOR[s]))}></canvas>
            <i style:left="{(cursor / source.duration) * 100}%"></i>
          </button>
          <label class="level">
            <span class="num">{Math.round(level[s] * 100)}%</span>
            <input type="range" min="0" max="1" step="0.05" aria-label="Level of {STEM_NAME[s].toLowerCase()}" bind:value={level[s]} />
          </label>
          <button class="btn small" onclick={() => pick([s])}>Only this</button>
        </li>
      {/each}
    </ul>

    <div class="row foot">
      <button class="btn main play" onclick={toggle}>{playing ? 'Pause' : 'Play'}</button>
      <span class="num clock">{time(cursor, 1)}</span>
      <input class="field grow" type="text" maxlength="80" aria-label="Name of the stem" placeholder={chosen.length ? `${suggestion}, ${source.name}` : ''} bind:value={typed} />
      {#if cuts}<label class="row"><input type="checkbox" bind:checked={copyCuts} /> Copy my {plural(cuts, 'cut')}</label>{/if}
      {#if chosen.length > 1}<button class="btn" onclick={() => add(true)}>Add {chosen.length} separately</button>{/if}
      <button class="btn main" disabled={!chosen.length || whole} onclick={() => add(false)}>{chosen.length > 1 ? 'Add as one stem' : 'Add this stem'}</button>
    </div>
    <p class="quiet">
      {#if !chosen.length}Turn on at least one part.
      {:else if whole}That is the whole song again. Turn a part off or down first.
      {:else}You hear exactly what you will get. Turn parts on and off with keys 1 to 4 while it plays.{/if}
    </p>
  {:else}
    <div class="wait" role="status">
      <h2>Splitting the song, {Math.round((work?.done ?? 0) * 100)}%</h2>
      <div class="track"><div style:width="{(work?.done ?? 0) * 100}%"></div></div>
      <p class="quiet">{#if wait}{wait}.{/if} It carries on if you go back to cutting.</p>
      <div class="row">
        <button class="btn" onclick={() => app.stopSplit()}>Stop</button>
        {#if work && !work.quick}<button class="btn flat" title="Takes seconds, but the parts bleed into each other" onclick={() => begin(true)}>Use the quick, rougher splitter</button>{/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .stems { flex: 1; min-height: 0; display: flex; flex-direction: column; gap: 14px; }
  .top h2 { max-width: 380px; }
  .parts { flex: 1; min-height: 0; display: grid; grid-template-rows: repeat(4, 1fr); gap: 10px; }
  .parts li { display: grid; grid-template-columns: 132px 1fr 130px auto; align-items: center; gap: 16px; min-height: 0; max-height: 128px; padding: 8px 16px 8px 8px; border-radius: 14px; background: var(--panel); }
  .key {
    align-self: stretch; display: flex; flex-direction: column; align-items: flex-start; justify-content: space-between; padding: 8px 12px 9px;
    border: 0; border-radius: 10px; background: var(--c); color: #0a0c26; font-weight: 700; font-size: 17px; line-height: 1.1;
    transform: translateY(3px); box-shadow: 0 1px 0 color-mix(in srgb, var(--c) 55%, #000); transition: transform 60ms, box-shadow 60ms;
  }
  .key .num { font-size: 13px; font-weight: 600; }
  .off .key { background: linear-gradient(var(--cap), var(--cap-low)); color: var(--cap-ink); transform: none; box-shadow: 0 4px 0 var(--cap-side); }
  .wave { position: relative; align-self: stretch; min-width: 0; border: 0; padding: 0; background: none; cursor: text; }
  .wave canvas { position: absolute; inset: 0; width: 100%; height: 100%; }
  .wave i { position: absolute; top: 0; bottom: 0; width: 2px; margin-left: -1px; background: var(--ink); }
  .off canvas { opacity: 0.25; }
  .off .level { opacity: 0.45; }
  .level { display: flex; flex-direction: column; font-weight: 600; font-size: 14px; }
  .play { min-width: 84px; }
  .clock { width: 62px; font-size: 18px; font-weight: 700; }
  .foot label { gap: 7px; white-space: nowrap; }
  input[type='checkbox'] { width: 17px; height: 17px; accent-color: var(--ink); }
  .wait { margin: auto; width: 420px; display: flex; flex-direction: column; align-items: center; gap: 14px; text-align: center; }
  .track { width: 100%; height: 12px; border-radius: 6px; overflow: hidden; background: color-mix(in srgb, var(--ink) 16%, transparent); }
  .track div { height: 100%; background: var(--accent); transition: width 300ms; }
</style>
