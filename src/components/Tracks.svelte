<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { Peaks } from '../lib/analysis';
  import { engine } from '../lib/audio';
  import type { Timing } from '../lib/grid';
  import { fit, paintGrid } from '../lib/paint';
  import { hex } from '../lib/palette';
  import { app } from '../lib/state.svelte';
  import type { Clip, Source } from '../lib/types';
  import { clamp } from '../lib/util';
  import { View } from '../lib/view.svelte';
  import Waveform from './Waveform.svelte';

  interface Props {
    sources: Source[];
    clips: Clip[];
    /** The lane that keys and buttons work on. */
    active?: string;
    /** The track itself is picked, not something in it. */
    held: boolean;
    timing: Timing;
    divisor: number;
    tool: 'cut' | 'select';
    mark?: number;
    playing: boolean;
    cursor: number;
    range?: { start: number; end: number };
    snapTo: (t: number) => number;
    /** Something in this lane was clicked. */
    onpick: (source: string) => void;
    /** The track itself was, by its name. */
    onhold: (source: string) => void;
    onadd: () => void;
    /** Right click, on a track or next to them. */
    onmenu: (e: MouseEvent, source?: string, clip?: Clip) => void;
    /** The track whose name is being typed. */
    naming?: string;
    onseek: (t: number) => void;
    onhear: (clip: Clip) => void;
    oncut: (t: number) => void;
    onuncut: (t: number) => void;
  }
  let {
    sources, clips, active, held, timing, divisor, tool, mark, playing,
    cursor = $bindable(), range = $bindable(), naming = $bindable(), snapTo, onpick, onhold, onadd, onmenu, onseek, onhear, oncut, onuncut,
  }: Props = $props();

  const COLORS = [6, 11, 1, 7, 4, 9, 2, 10, 5, 0, 8, 3];
  /** The ruler and the gap under it, which stay in place above the lanes. */
  const RULER = 29;
  const colorOf = (i: number) => hex(COLORS[i % COLORS.length]);

  const length = $derived(Math.max(1, ...sources.map((s) => s.duration)));
  const view = new View(() => length);
  view.show(0, untrack(() => (16 * 60) / timing.bpm));
  /** Where the playhead is across the lanes, 0 to 1. */
  const at = $derived((cursor - view.start) / view.span);

  let list: HTMLElement;
  let ruler: HTMLCanvasElement;
  let overview: HTMLCanvasElement;
  let peaks = $state.raw<Record<string, Peaks>>({});
  let dirty = true;

  $effect(() => {
    void app.audioVersion;
    for (const s of sources) void app.peaksOf(s.id).then((p) => { if (p && peaks[s.id] !== p) peaks = { ...peaks, [s.id]: p }; });
  });
  $effect(() => {
    void [peaks, length, view.start, view.span, cursor, divisor, app.settings.keyset, app.settings.room, timing.bpm, timing.offset, sources.map((s) => app.hears(s.id)).join()];
    for (const c of timing.changes) void [c.at, c.bpm];
    dirty = true;
  });
  // The keys can reach a lane that is out of sight.
  $effect(() => {
    const row = active && list.querySelector<HTMLElement>(`[data-lane="${active}"]`);
    if (!row) return;
    const [top, tall] = [row.offsetTop, row.offsetHeight + RULER];
    if (top < list.scrollTop) list.scrollTop = top;
    else if (top + tall > list.scrollTop + list.clientHeight) list.scrollTop = top + tall - list.clientHeight;
  });

  function paint() {
    const css = getComputedStyle(ruler);
    const ink = css.getPropertyValue('--ink');
    const danger = css.getPropertyValue('--danger');
    const { g, w, h } = fit(ruler);
    const X = (t: number) => ((t - view.start) / view.span) * w;
    g.clearRect(0, 0, w, h);
    paintGrid(g, { timing, divisor, start: view.start, span: view.span, end: length, w, h, top: h, ruler: true, ink, X });
    g.fillStyle = danger;
    g.beginPath();
    g.arc(X(cursor), 7, 5, 0, 7);
    g.fill();
    g.fillRect(X(cursor) - 1, 7, 2, h);

    // Everything that can be heard, as one shape.
    const o = fit(overview);
    o.g.clearRect(0, 0, o.w, o.h);
    o.g.fillStyle = ink;
    o.g.globalAlpha = 0.5;
    const heard = sources.filter((s) => app.hears(s.id) && peaks[s.id]).map((s) => ({ p: peaks[s.id], per: ((engine.buffers.get(s.id)?.sampleRate ?? 44100) * length) / o.w / peaks[s.id].block }));
    for (let x = 0; x < o.w; x++) {
      let top = 0;
      for (const { p, per } of heard) {
        const end = Math.min(p.max.length, Math.ceil((x + 1) * per));
        for (let i = Math.floor(x * per); i < end; i++) top = Math.max(top, p.max[i], -p.min[i]);
      }
      const tall = Math.max(1, Math.min(1, top) * (o.h - 6));
      o.g.fillRect(x, (o.h - tall) / 2, 1, tall);
    }
    o.g.globalAlpha = 0.16;
    o.g.beginPath();
    o.g.roundRect((view.start / length) * o.w, 0, Math.max(6, (view.span / length) * o.w), o.h, 6);
    o.g.fill();
    o.g.globalAlpha = 1;
    o.g.fillStyle = danger;
    o.g.fillRect((cursor / length) * o.w - 1, 0, 2, o.h);
  }

  /** Dragging along one of the two strips. */
  function drag(e: PointerEvent, to: (part: number) => void) {
    if (!(e.buttons & 1)) return;
    const strip = e.currentTarget as HTMLElement;
    if (e.type === 'pointerdown') {
      strip.setPointerCapture(e.pointerId);
      view.held = true;
    }
    const r = strip.getBoundingClientRect();
    to((e.clientX - r.left) / r.width);
  }
  const seek = (e: PointerEvent) => drag(e, (x) => onseek(clamp(view.start + x * view.span, 0, length)));
  const pan = (e: PointerEvent) => drag(e, (x) => view.show(x * length - view.span / 2, view.span));
  const release = () => (view.held = false);
  const scrolls = () => list.scrollHeight > list.clientHeight + 1;

  // Started before the lanes start theirs, so in every frame the view moves first and all of them draw the same moment.
  let last = performance.now();
  let raf = requestAnimationFrame(function loop(now) {
    raf = requestAnimationFrame(loop);
    const to = view.tick(cursor, playing, clamp((now - last) / 1000, 0, 0.1));
    last = now;
    if (to !== cursor) cursor = to;
    if (!dirty) return;
    dirty = false;
    paint();
  });

  onMount(() => {
    const watch = new ResizeObserver(() => (dirty = true));
    watch.observe(ruler);
    void document.fonts?.ready.then(() => (dirty = true));
    return () => {
      cancelAnimationFrame(raf);
      watch.disconnect();
    };
  });
</script>

<div class="tracks">
  <div class="list scroll" role="presentation" bind:this={list} oncontextmenu={(e) => { e.preventDefault(); onmenu(e); }}><div class="all">
    <div class="ruler">
      <canvas bind:this={ruler} aria-label="Bars. Click to move the playhead." onpointerdown={seek} onpointermove={seek} onlostpointercapture={release}></canvas>
    </div>
    <div class="lanes">
    {#each sources as s, i (s.id)}
      {@const on = app.hears(s.id)}
      <div class="lane" class:off={!on} class:active={s.id === active} class:held={held && s.id === active} data-lane={s.id} role="group" aria-label={s.name} style:--c={colorOf(i)}
        oncontextmenu={(e) => { e.preventDefault(); e.stopPropagation(); onmenu(e, s.id); }}>
        <div class="head">
          {#if naming === s.id}
            <input
              class="field" type="text" maxlength="80" aria-label="Name of the track" value={s.name} {@attach (el) => el.select()}
              onkeydown={(e) => { if (e.key === 'Escape') e.currentTarget.value = s.name; if (e.key === 'Enter' || e.key === 'Escape') e.currentTarget.blur(); }}
              onblur={(e) => { app.renameSource(s.id, e.currentTarget.value); naming = undefined; }}
            />
          {:else}
            <button class="name" title="{s.name}. Right-click for more, double-click to rename" onclick={() => onhold(s.id)} ondblclick={() => (naming = s.id)}><i></i><span class="cut">{s.name}</span></button>
          {/if}
          <div class="ways">
            <button class="mute" aria-pressed={app.muted.includes(s.id)} title="Turn this one off or on (M)" onclick={() => app.toggleMute(s.id)}>Mute</button>
            <button class="solo" aria-pressed={app.solo.includes(s.id)} title="Hear only this one (S). Ctrl-click to add it to another" onclick={(e) => app.toggleSolo(s.id, e.ctrlKey || e.metaKey)}>Solo</button>
          </div>
        </div>
        <div class="sound" onpointerdowncapture={() => onpick(s.id)}>
          <Waveform
            source={s.id} duration={s.duration} clips={clips.filter((c) => c.source === s.id)} {timing} {divisor} {tool}
            mark={s.id === active ? mark : undefined}
            bind:range={() => (s.id === active ? range : undefined), (v) => { if (s.id === active) range = v; }}
            {snapTo} {onseek} {onhear} {oncut} {onuncut} onmenu={(e, clip) => onmenu(e, s.id, clip)}
            {view} color={colorOf(i)} tempos={i === 0} {scrolls}
          />
        </div>
      </div>
    {/each}
    <div class="over" aria-hidden="true">{#if at >= 0 && at <= 1}<i style:left="{at * 100}%"></i>{/if}</div>
    </div>
    <button class="more" onclick={onadd}>Add audio, or drop it here</button>
  </div></div>
  <div class="row under">
    <canvas bind:this={overview} onpointerdown={pan} onpointermove={pan} onlostpointercapture={release} aria-hidden="true"></canvas>
    <button class="btn small" onclick={() => view.show(view.start + view.span / 4, view.span / 2)} aria-label="Zoom in">+</button>
    <button class="btn small" onclick={() => view.show(view.start - view.span / 2, view.span * 2)} aria-label="Zoom out">−</button>
    <button class="btn small" onclick={() => view.show(0, length)}>Show all</button>
    <button class="btn small" aria-pressed={app.tools} onclick={() => (app.tools = !app.tools)}>Timing and clips</button>
  </div>
</div>

<style>
  .tracks { --head: 200px; flex: 1.2; min-height: 170px; background: var(--raised); border-radius: 14px; padding: 6px 14px 12px; display: flex; flex-direction: column; gap: 10px; }
  .list { flex: 1; min-height: 0; scrollbar-width: auto; scrollbar-color: color-mix(in srgb, var(--ink) 48%, transparent) color-mix(in srgb, var(--ink) 9%, transparent); }
  .all { min-height: 100%; display: flex; flex-direction: column; gap: 5px; }
  .ruler { position: sticky; top: 0; z-index: 2; flex: none; padding-left: var(--head); background: var(--raised); box-shadow: 0 5px 0 var(--raised); }
  .ruler canvas { height: 24px; }
  canvas { display: block; width: 100%; touch-action: none; }
  .lanes { position: relative; display: flex; flex-direction: column; gap: 5px; }
  .lane { flex: none; height: 68px; display: grid; grid-template-columns: var(--head) minmax(0, 1fr); }
  .head { display: flex; flex-direction: column; justify-content: center; gap: 6px; min-width: 0; padding: 2px 10px 2px 8px; border-radius: 9px 0 0 9px; }
  .active .head { background: color-mix(in srgb, var(--ink) 9%, transparent); }
  .held .head { box-shadow: inset 0 0 0 2.5px var(--ink); }
  .name { display: flex; align-items: center; gap: 7px; border: 0; padding: 0; background: none; font-weight: 650; text-align: left; min-width: 0; }
  .name i { flex: none; width: 10px; height: 16px; border-radius: 3px; background: var(--c); }
  .head .field { min-height: 24px; height: 24px; padding: 0 7px; font-weight: 600; }
  .ways { display: flex; gap: 5px; }
  .ways button { flex: 1; min-height: 28px; padding: 2px 6px; border: 0; border-radius: 7px; font-size: 14px; font-weight: 600; background: color-mix(in srgb, var(--ink) 11%, transparent); }
  .ways button:hover { background: color-mix(in srgb, var(--ink) 18%, transparent); }
  .ways .mute[aria-pressed='true'] { background: var(--ink); color: var(--raised); }
  .ways .solo[aria-pressed='true'] { background: var(--accent); color: var(--on-accent); }
  .sound { min-width: 0; min-height: 0; position: relative; }
  .off .sound { opacity: 0.3; }
  .off .name { color: var(--ink-2); }
  .off .name i { opacity: 0.4; }
  .over { position: absolute; inset: 0 0 0 var(--head); pointer-events: none; overflow: hidden; }
  .over i { position: absolute; top: 0; bottom: 0; width: 2px; margin-left: -1px; background: var(--danger); }
  .more { flex: none; height: 40px; margin-left: var(--head); border: 2px dashed color-mix(in srgb, var(--ink) 26%, transparent); border-radius: 8px; background: none; color: var(--ink-2); font-size: 14px; font-weight: 600; }
  .more:hover { border-color: var(--ink); color: var(--ink); }
  .under canvas { height: 34px; flex: 1; min-width: 0; border-radius: 6px; background: color-mix(in srgb, var(--ink) 6%, transparent); }
</style>
