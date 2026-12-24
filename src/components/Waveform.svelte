<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { Peaks } from '../lib/analysis';
  import { engine } from '../lib/audio';
  import { lineColor, placeName, sectionAt, sections, type Timing } from '../lib/grid';
  import { fit, paintGrid, paintWave } from '../lib/paint';
  import { hex } from '../lib/palette';
  import { app } from '../lib/state.svelte';
  import type { Clip } from '../lib/types';
  import { clamp, fadesOf } from '../lib/util';
  import { View } from '../lib/view.svelte';

  interface Props {
    source: string;
    duration: number;
    clips: Clip[];
    timing: Timing;
    /** Parts per beat. */
    divisor: number;
    /** cut: a click cuts. select: a click picks a clip. A drag selects in both. */
    tool: 'cut' | 'select';
    /** A first cut that has no second one yet. */
    mark?: number;
    playing: boolean;
    cursor: number;
    range?: { start: number; end: number };
    snapTo: (t: number) => number;
    onseek: (t: number) => void;
    onhear: (clip: Clip) => void;
    oncut: (t: number) => void;
    onuncut: (t: number) => void;
    /** One lane of several: they share a view, and the page around them has the ruler and the playhead. */
    lane?: { view: View; color: string; scrolls: () => boolean };
  }
  let {
    source, duration, clips, timing, divisor, tool, mark, playing,
    cursor = $bindable(), range = $bindable(), snapTo, onseek, onhear, oncut, onuncut, lane,
  }: Props = $props();

  let canvas: HTMLCanvasElement;
  let overview = $state<HTMLCanvasElement>();
  let peaks = $state.raw<Peaks>();
  const own = new View(() => duration);
  const view = $derived(lane?.view ?? own);
  const start = $derived(view.start);
  const span = $derived(view.span);
  let hover = $state('default');
  /** Where a click would cut. */
  let ghost = $state<number>();
  /** The stretch being dragged over, before snapping. */
  let box = $state<{ a: number; b: number }>();
  let dirty = true;
  /** Where the mouse is over the wave. The wave can move while the mouse doesn't. */
  let mouse: PointerEvent | undefined;

  // Only another file moves the view. Undo swaps every object in the project, but not what is on show.
  let shown = '';
  $effect(() => {
    const id = source;
    const key = `${id} ${app.audioVersion}`;
    if (key === shown) return;
    shown = key;
    untrack(() => {
      // Four bars fill the screen, close enough to see the lines between beats.
      if (!lane) own.show(0, (16 * 60) / timing.bpm);
      peaks = undefined;
      void app.peaksOf(id).then((p) => { if (id === source) peaks = p; });
    });
  });
  $effect(() => {
    void [peaks, start, span, lane ? 0 : cursor, lane?.color, range?.start, range?.end, box?.a, box?.b, divisor, mark, ghost, tool, app.selectedClips.join(), app.settings.keyset, app.settings.room];
    for (const c of clips) void [c.start, c.end, c.color, c.name, c.fadeIn, c.fadeOut];
    void [timing.bpm, timing.offset];
    for (const c of timing.changes) void [c.at, c.bpm];
    dirty = true;
  });

  /** The height of the ruler. */
  const TOP = $derived(lane ? 0 : 24);
  /** How far down the fade handles sit. */
  const GRIP = $derived(TOP + 13);

  /** The two fade handles of a clip, kept off its edges so those can still be dragged. */
  function handles(c: Clip, X: (t: number) => number) {
    const [a, b] = [X(c.start), X(c.end)];
    if (b - a < 46) return [];
    const { fadeIn, fadeOut } = fadesOf(c);
    return [
      { side: 'fadeIn' as const, x: clamp(X(c.start + fadeIn), a + 13, b - 13) },
      { side: 'fadeOut' as const, x: clamp(X(c.end - fadeOut), a + 13, b - 13) },
    ];
  }

  function paint() {
    const buffer = engine.buffers.get(source);
    const { g, w, h } = fit(canvas);
    const css = getComputedStyle(canvas);
    const ink = css.getPropertyValue('--ink');
    const desk = css.getPropertyValue('--raised');
    const accent = css.getPropertyValue('--accent');
    // Moving by whole screen pixels keeps the lines sharp and the drawing quick.
    const pixel = span / canvas.width;
    const left = Math.round(start / pixel) * pixel;
    const X = (t: number) => ((t - left) / span) * w;
    g.clearRect(0, 0, w, h);

    // A lane shows how long its sound is, cut or not.
    if (lane) {
      g.fillStyle = lane.color;
      g.globalAlpha = 0.3;
      g.beginPath();
      g.roundRect(X(0), TOP, X(duration) - X(0), h - TOP, 6);
      g.fill();
      g.globalAlpha = 1;
    }

    // Clips sit behind the wave as blocks of their own colour.
    for (const c of clips) {
      const a = X(c.start);
      const b = X(c.end);
      if (b < 0 || a > w) continue;
      const on = app.selectedClips.includes(c.id);
      g.fillStyle = hex(c.color);
      g.globalAlpha = on ? 0.95 : 0.55;
      g.beginPath();
      g.roundRect(a + 0.5, TOP, Math.max(1, b - a - 1), h - TOP, Math.min(5, (b - a) / 3));
      g.fill();
      g.globalAlpha = 1;
      if (on) {
        g.strokeStyle = ink;
        g.lineWidth = 2.5;
        g.stroke();
      }
      // A fade takes a corner off the block.
      const { fadeIn, fadeOut } = fadesOf(c);
      for (const [corner, top] of [[a, X(c.start + fadeIn)], [b, X(c.end - fadeOut)]]) {
        if (Math.abs(top - corner) < 1) continue;
        g.fillStyle = desk;
        g.globalAlpha = 0.72;
        g.beginPath();
        g.moveTo(corner, TOP);
        g.lineTo(top, TOP);
        g.lineTo(corner, h);
        g.fill();
        g.globalAlpha = 1;
        g.strokeStyle = ink;
        g.lineWidth = 1.5;
        g.beginPath();
        g.moveTo(top, TOP);
        g.lineTo(corner, h);
        g.stroke();
      }
    }

    g.fillStyle = ink;
    g.globalAlpha = 0.6;
    if (buffer && peaks) paintWave(g, buffer, peaks, w, TOP + (h - TOP) / 2, (h - TOP) / 2 - (lane ? 5 : 14), left, span);
    g.globalAlpha = 1;

    paintGrid(g, { timing, divisor, start, span, end: duration, w, h, top: TOP, ruler: !lane, ink, X });
    const all = sections(timing);
    // Timing points carry their tempo.
    if (all.length > 1) {
      for (const s of all) {
        const x = X(s.at);
        const text = String(Math.round(s.bpm * 100) / 100);
        const wide = g.measureText(text).width + 10;
        if (x < -wide || x > w) continue;
        g.fillStyle = accent;
        g.fillRect(x - 1.5, TOP - 6, 3, h - TOP + 6);
        if (lane) continue;
        g.beginPath();
        g.roundRect(x, TOP + 3, wide, 17, [0, 5, 5, 0]);
        g.fill();
        g.fillStyle = css.getPropertyValue('--on-accent');
        g.fillText(text, x + 5, TOP + 12);
      }
    }

    // Handles for the fades of the clips that are picked.
    for (const c of clips) {
      if (!app.selectedClips.includes(c.id)) continue;
      for (const { x } of handles(c, X)) {
        if (x < -8 || x > w + 8) continue;
        g.beginPath();
        g.arc(x, GRIP, 6, 0, 7);
        g.fillStyle = desk;
        g.fill();
        g.strokeStyle = ink;
        g.lineWidth = 2.5;
        g.stroke();
      }
    }

    const x = X(cursor);
    if (!lane && x >= -2 && x <= w + 2) {
      g.fillStyle = css.getPropertyValue('--danger');
      g.fillRect(x - 1, 6, 2, h);
      g.beginPath();
      g.arc(x, 7, 5, 0, 7);
      g.fill();
    }

    const flag = (t: number, fill: string, text: string) => {
      const x = X(t);
      if (x < -2 || x > w + 2) return;
      g.fillStyle = fill;
      g.fillRect(x - 1.5, TOP - 4, 3, h - TOP + 4);
      const wide = g.measureText(text).width + 12;
      const edge = clamp(x - wide / 2, 0, w - wide);
      g.beginPath();
      g.roundRect(edge, 1, wide, 18, 5);
      g.fill();
      g.fillStyle = desk;
      g.fillText(text, edge + 6, 10.5);
    };
    if (mark !== undefined) flag(mark, ink, 'Start');
    if (ghost !== undefined && !box) {
      const s = sectionAt(timing, ghost);
      const k = Math.round((ghost - s.at) / (s.beat / divisor));
      const on = Math.abs(s.at + (k * s.beat) / divisor - ghost) < 0.001;
      flag(ghost, (on && lineColor(k, divisor)) || ink, placeName(timing, ghost));
    }

    if (box) {
      const [a, b] = [X(Math.min(box.a, box.b)), X(Math.max(box.a, box.b))];
      g.fillStyle = ink;
      g.globalAlpha = 0.14;
      g.fillRect(a, TOP, b - a, h - TOP);
      g.globalAlpha = 0.8;
      g.strokeStyle = ink;
      g.lineWidth = 1.5;
      g.setLineDash([5, 4]);
      g.strokeRect(a, TOP + 1, b - a, h - TOP - 2);
      g.setLineDash([]);
      g.globalAlpha = 1;
    }

    if (range) {
      g.fillStyle = accent;
      g.globalAlpha = 0.32;
      g.fillRect(X(range.start), TOP, X(range.end) - X(range.start), h - TOP);
      g.globalAlpha = 1;
      g.fillRect(X(range.start) - 1, TOP, 2.5, h - TOP);
      g.fillRect(X(range.end) - 1, TOP, 2.5, h - TOP);
    }

    if (!overview) return;
    const o = fit(overview);
    o.g.clearRect(0, 0, o.w, o.h);
    o.g.fillStyle = ink;
    o.g.globalAlpha = 0.5;
    if (buffer && peaks) paintWave(o.g, buffer, peaks, o.w, o.h / 2, o.h / 2 - 3, 0, duration);
    const vx = (start / duration) * o.w;
    const vw = Math.max(6, (span / duration) * o.w);
    o.g.globalAlpha = 0.16;
    o.g.beginPath();
    o.g.roundRect(vx, 0, vw, o.h, 6);
    o.g.fill();
    o.g.globalAlpha = 1;
    o.g.fillStyle = css.getPropertyValue('--danger');
    o.g.fillRect((cursor / duration) * o.w - 1, 0, 2, o.h);
  }

  const at = (e: { clientX: number }) => {
    const r = canvas.getBoundingClientRect();
    return start + ((e.clientX - r.left) / r.width) * span;
  };

  /** The clip edges within reach of the pointer. Touching clips share an edge. */
  function edges(t: number) {
    const reach = (6 / canvas.clientWidth) * span;
    let best = reach;
    let time: number | undefined;
    for (const c of clips) {
      for (const v of [c.start, c.end]) if (Math.abs(v - t) < best) { best = Math.abs(v - t); time = v; }
    }
    if (time === undefined) return;
    const v = time;
    return {
      starts: clips.filter((c) => Math.abs(c.start - v) < 0.002),
      ends: clips.filter((c) => Math.abs(c.end - v) < 0.002),
    };
  }

  /** The fade handle under the pointer. */
  function grip(e: MouseEvent) {
    const r = canvas.getBoundingClientRect();
    const [px, py] = [e.clientX - r.left, e.clientY - r.top];
    if (Math.abs(py - GRIP) > 10) return;
    const X = (t: number) => ((t - start) / span) * r.width;
    for (const clip of clips) {
      if (!app.selectedClips.includes(clip.id)) continue;
      // With both at the same spot, the side the pointer is on decides.
      const near = handles(clip, X).filter((g) => Math.abs(g.x - px) < 10).sort((a, b) => Math.abs(a.x - px) - Math.abs(b.x - px))[0];
      if (near) {
        const { fadeIn, fadeOut } = fadesOf(clip);
        // Where the fade is, if there is one yet, against where it was grabbed.
        const at = near.side === 'fadeIn' ? fadeIn && X(clip.start + fadeIn) : fadeOut && X(clip.end - fadeOut);
        return { clip, side: near.side, off: at ? px - at : 0 };
      }
    }
  }

  const free = (e: MouseEvent, t: number) => clamp(e.altKey ? t : snapTo(t), 0, duration);
  const atMark = (t: number) => mark !== undefined && Math.abs(mark - t) < (6 / canvas.clientWidth) * span;

  function look(e: PointerEvent) {
    mouse = e;
    const t = at(e);
    const ruler = !lane && e.clientY - canvas.getBoundingClientRect().top <= TOP;
    const fade = grip(e);
    const edge = !ruler && !fade && edges(t);
    hover = ruler || fade ? 'pointer' : edge ? 'ew-resize' : tool === 'cut' ? 'crosshair' : 'text';
    ghost = tool === 'cut' && !ruler && !edge && !fade ? free(e, t) : undefined;
  }

  function pointerdown(e: PointerEvent) {
    if (e.button !== 0) return;
    canvas.setPointerCapture(e.pointerId);
    view.held = true;
    const t0 = at(e);
    const x0 = e.clientX;
    const ruler = !lane && e.clientY - canvas.getBoundingClientRect().top <= TOP;
    const fade = grip(e);
    const edge = ruler || fade ? undefined : edges(t0);
    const names = edge?.starts.map((c) => [c.id, c.start] as const) ?? [];
    const picked = [...app.selectedClips];
    let moved = false;
    if (ruler) onseek(clamp(t0, 0, duration));
    const move = (ev: PointerEvent) => {
      if (!moved && Math.abs(ev.clientX - x0) < 5) return;
      moved = true;
      const t = clamp(at(ev), 0, duration);
      if (ruler) {
        onseek(t);
      } else if (fade) {
        const { clip, side, off } = fade;
        const to = t - (off / canvas.clientWidth) * span;
        app.setFade(clips.filter((c) => app.selectedClips.includes(c.id)).map((c) => c.id), side, side === 'fadeIn' ? to - clip.start : clip.end - to);
      } else if (edge) {
        const lo = Math.max(0, ...edge.ends.map((c) => c.start + 0.02));
        const hi = Math.min(duration, ...edge.starts.map((c) => c.end - 0.02));
        const v = clamp(free(ev, t), lo, hi);
        for (const c of edge.starts) c.start = v;
        for (const c of edge.ends) c.end = v;
      } else {
        // Dragging picks every clip it passes over, or a stretch to turn into one.
        box = { a: t0, b: t };
        const [from, to] = [Math.min(t0, t), Math.max(t0, t)];
        const over = clips.filter((c) => c.start < to - 0.004 && c.end > from + 0.004).map((c) => c.id);
        app.selectedClips = ev.shiftKey ? [...new Set([...picked, ...over])] : over;
        const [a, b] = [free(ev, from), free(ev, to)];
        range = !over.length && b - a > 0.02 ? { start: a, end: b } : undefined;
      }
    };
    const up = (ev: PointerEvent) => {
      canvas.removeEventListener('pointermove', move);
      canvas.removeEventListener('pointerup', up);
      canvas.removeEventListener('pointercancel', up);
      const dragged = !!box;
      box = undefined;
      if (fade && moved) app.commit();
      if (ruler || fade || dragged || ev.type === 'pointercancel') return;
      if (edge && (moved || tool === 'cut')) {
        if (!moved) return;
        for (const [id, from] of names) app.moved(id, from);
        app.commit();
      } else if (tool === 'cut') {
        range = undefined;
        oncut(free(ev, at(ev)));
      } else if (!moved) {
        const hit = clips.filter((c) => t0 >= c.start && t0 < c.end).sort((a, b) => a.end - a.start - (b.end - b.start))[0];
        range = undefined;
        app.selectedClips = hit ? (e.shiftKey ? [...app.selectedClips, hit.id] : [hit.id]) : [];
        onseek(t0);
      }
    };
    canvas.addEventListener('pointermove', move);
    canvas.addEventListener('pointerup', up);
    canvas.addEventListener('pointercancel', up);
  }

  /** Right click takes a cut away. */
  function contextmenu(e: MouseEvent) {
    e.preventDefault();
    const t = at(e);
    const edge = edges(t);
    const c = edge?.starts[0] ?? edge?.ends[0];
    if (c) onuncut(edge?.starts.length ? c.start : c.end);
    else if (mark !== undefined && atMark(t)) onuncut(mark);
  }

  function wheel(e: WheelEvent) {
    // With more lanes than fit, the wheel goes through them, and Ctrl makes it zoom.
    if (!e.ctrlKey && !e.metaKey && !e.deltaX && lane?.scrolls()) return;
    e.preventDefault();
    if (e.ctrlKey || e.metaKey || Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
      const t = at(e);
      const next = clamp(span * Math.exp(clamp(e.deltaY, -120, 120) * 0.0035), 0.25, view.length());
      view.show(t - ((t - start) / span) * next, next);
    } else {
      view.show(start + (e.deltaX / canvas.clientWidth) * span, span);
    }
  }

  function pan(e: PointerEvent) {
    if (!(e.buttons & 1)) return;
    if (e.type === 'pointerdown') {
      overview!.setPointerCapture(e.pointerId);
      view.held = true;
    }
    const r = overview!.getBoundingClientRect();
    view.show(((e.clientX - r.left) / r.width) * duration - span / 2, span);
  }

  onMount(() => {
    let raf = 0;
    let last = performance.now();
    let drawn = start;
    const loop = (now: number) => {
      raf = requestAnimationFrame(loop);
      const dt = clamp((now - last) / 1000, 0, 0.1);
      last = now;
      if (!lane) {
        const to = view.tick(cursor, playing, dt);
        if (to !== cursor) cursor = to;
      }
      if (start !== drawn && mouse && !view.held) look(mouse);
      drawn = start;
      if (!dirty) return;
      dirty = false;
      paint();
    };
    raf = requestAnimationFrame(loop);
    const watch = new ResizeObserver(() => (dirty = true));
    watch.observe(canvas);
    canvas.addEventListener('wheel', wheel, { passive: false });
    void document.fonts?.ready.then(() => (dirty = true));
    return () => {
      cancelAnimationFrame(raf);
      watch.disconnect();
    };
  });
</script>

{#snippet big()}
  <canvas
    bind:this={canvas} class="big" class:lane={!!lane} style:cursor={hover} aria-label="Waveform. Click to cut, drag to select, right-click a cut to remove it, scroll to zoom."
    onpointerdown={pointerdown}
    onpointermove={look}
    onpointerleave={() => { ghost = undefined; mouse = undefined; }}
    onlostpointercapture={() => (view.held = false)}
    oncontextmenu={contextmenu}
    ondblclick={(e) => { if (tool === 'cut') return; const t = at(e); const c = clips.find((c) => t >= c.start && t < c.end); if (c) onhear(c); }}
  ></canvas>
{/snippet}

{#if lane}
  {@render big()}
{:else}
  <div class="wave">
    {@render big()}
    <div class="row under">
      <canvas bind:this={overview} class="small" onpointerdown={pan} onpointermove={pan} onlostpointercapture={() => (view.held = false)} aria-hidden="true"></canvas>
      <button class="btn small" onclick={() => view.show(start + span / 4, span / 2)} aria-label="Zoom in">+</button>
      <button class="btn small" onclick={() => view.show(start - span / 2, span * 2)} aria-label="Zoom out">−</button>
      <button class="btn small" onclick={() => view.show(0, duration)}>Show all</button>
    </div>
  </div>
{/if}

<style>
  .wave { background: var(--raised); border-radius: 14px; padding: 6px 14px 12px; flex: 1.2; min-height: 170px; display: flex; flex-direction: column; gap: 8px; }
  canvas { display: block; width: 100%; touch-action: none; }
  .big { flex: 1; min-height: 0; }
  .big.lane { position: absolute; inset: 0; height: 100%; }
  .under .small:is(canvas) { height: 34px; flex: 1; min-width: 0; border-radius: 6px; background: color-mix(in srgb, var(--ink) 6%, transparent); }
</style>
