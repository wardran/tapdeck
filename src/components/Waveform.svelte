<script lang="ts">
  import { onMount } from 'svelte';
  import type { Peaks } from '../lib/analysis';
  import { engine } from '../lib/audio';
  import { hex } from '../lib/palette';
  import { app } from '../lib/state.svelte';
  import type { Clip } from '../lib/types';
  import { clamp } from '../lib/util';

  interface Props {
    source: string;
    duration: number;
    clips: Clip[];
    /** Where automatic cuts would land. */
    cuts: number[];
    bpm: number;
    offset: number;
    playing: boolean;
    cursor: number;
    range?: { start: number; end: number };
    snapTo: (t: number) => number;
    onseek: (t: number) => void;
    onhear: (start: number, end: number) => void;
  }
  let { source, duration, clips, cuts, bpm, offset, playing, cursor = $bindable(), range = $bindable(), snapTo, onseek, onhear }: Props = $props();

  let canvas: HTMLCanvasElement;
  let overview: HTMLCanvasElement;
  let peaks = $state.raw<Peaks>();
  let start = $state(0);
  let span = $state(1);
  let hover = $state('text');
  let dirty = true;

  $effect(() => {
    void app.audioVersion;
    const id = source;
    start = 0;
    span = duration;
    peaks = undefined;
    void app.peaksOf(id).then((p) => { if (id === source) peaks = p; });
  });
  $effect(() => {
    void [peaks, start, span, cursor, range?.start, range?.end, cuts, bpm, offset, app.selectedClips.length, app.settings.keyset, app.settings.room];
    for (const c of clips) void [c.start, c.end, c.color, c.name];
    dirty = true;
  });

  function view(s: number, w: number) {
    span = clamp(w, Math.min(0.25, duration), duration);
    start = clamp(s, 0, duration - span);
  }

  function fit(c: HTMLCanvasElement) {
    const dpr = devicePixelRatio || 1;
    const w = Math.round(c.clientWidth * dpr);
    const h = Math.round(c.clientHeight * dpr);
    if (c.width !== w || c.height !== h) {
      c.width = w;
      c.height = h;
      dirty = true;
    }
    const g = c.getContext('2d')!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    return { g, w: c.clientWidth, h: c.clientHeight };
  }

  function wave(g: CanvasRenderingContext2D, w: number, mid: number, amp: number, from: number, len: number) {
    const buffer = engine.buffers.get(source);
    if (!peaks || !buffer) return;
    const perPx = (len * buffer.sampleRate) / w;
    const data = perPx < peaks.block ? buffer.getChannelData(0) : undefined;
    g.beginPath();
    for (let x = 0; x < w; x++) {
      const a = from * buffer.sampleRate + x * perPx;
      let lo = 0;
      let hi = 0;
      if (data) {
        const end = Math.min(data.length, Math.ceil(a + perPx) + 1);
        for (let i = Math.floor(a); i < end; i++) {
          if (data[i] < lo) lo = data[i];
          if (data[i] > hi) hi = data[i];
        }
      } else {
        const end = Math.min(peaks.max.length, Math.ceil((a + perPx) / peaks.block));
        for (let i = Math.floor(a / peaks.block); i < end; i++) {
          if (peaks.min[i] < lo) lo = peaks.min[i];
          if (peaks.max[i] > hi) hi = peaks.max[i];
        }
      }
      g.rect(x, mid - hi * amp - 0.5, 1, (hi - lo) * amp + 1);
    }
    g.fill();
  }

  const TOP = 24;

  function paint() {
    const { g, w, h } = fit(canvas);
    const css = getComputedStyle(canvas);
    const ink = css.getPropertyValue('--ink');
    const desk = css.getPropertyValue('--raised');
    const accent = css.getPropertyValue('--accent');
    const X = (t: number) => ((t - start) / span) * w;
    g.clearRect(0, 0, w, h);
    g.font = "600 12px 'National Park Variable'";
    g.textBaseline = 'middle';

    // Beat grid
    const beat = 60 / bpm;
    const px = (beat / span) * w;
    const unit = px > 14 ? 1 : px * 4 > 14 ? 4 : px * 16 > 14 ? 16 : 64;
    for (let n = Math.ceil((start - offset) / (beat * unit)) * unit; offset + n * beat < start + span; n += unit) {
      const x = X(offset + n * beat);
      const bar = n % 4 === 0;
      g.fillStyle = ink;
      g.globalAlpha = bar ? 0.28 : 0.11;
      g.fillRect(x, TOP, 1, h - TOP);
      if (bar && n >= 0 && px * Math.max(4, unit) > 34) {
        g.globalAlpha = 0.75;
        g.fillText(String(n / 4 + 1), x + 4, TOP / 2);
      }
    }
    g.globalAlpha = 1;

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
    }

    g.fillStyle = ink;
    wave(g, w, TOP + (h - TOP) / 2, (h - TOP) / 2 - 14, start, span);

    for (const c of clips) {
      const a = Math.max(0, X(c.start));
      const width = X(c.end) - a;
      const size = g.measureText(c.name).width;
      if (width < size + 14 || a > w) continue;
      g.fillStyle = desk;
      g.globalAlpha = 0.88;
      g.beginPath();
      g.roundRect(a + 4, h - 22, size + 8, 17, 4);
      g.fill();
      g.globalAlpha = 1;
      g.fillStyle = ink;
      g.fillText(c.name, a + 8, h - 13);
    }

    if (cuts.length) {
      g.strokeStyle = ink;
      g.globalAlpha = Math.min(0.8, (w / cuts.length) * (duration / span) * 0.1);
      g.setLineDash([4, 4]);
      g.lineWidth = 1.5;
      g.beginPath();
      for (const t of cuts) {
        const x = X(t);
        if (x < 0 || x > w) continue;
        g.moveTo(x, TOP);
        g.lineTo(x, h);
      }
      g.stroke();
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

    const x = X(cursor);
    if (x >= -2 && x <= w + 2) {
      g.fillStyle = css.getPropertyValue('--danger');
      g.fillRect(x - 1, 6, 2, h);
      g.beginPath();
      g.arc(x, 7, 5, 0, 7);
      g.fill();
    }

    const o = fit(overview);
    o.g.clearRect(0, 0, o.w, o.h);
    o.g.fillStyle = ink;
    o.g.globalAlpha = 0.5;
    wave(o.g, o.w, o.h / 2, o.h / 2 - 3, 0, duration);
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

  function pointerdown(e: PointerEvent) {
    if (e.button !== 0) return;
    canvas.setPointerCapture(e.pointerId);
    const t0 = at(e);
    const y = e.clientY - canvas.getBoundingClientRect().top;
    const x0 = e.clientX;
    const edge = y > TOP ? edges(t0) : undefined;
    let moved = false;
    const move = (ev: PointerEvent) => {
      if (!moved && Math.abs(ev.clientX - x0) < 4) return;
      moved = true;
      const t = clamp(at(ev), 0, duration);
      if (y <= TOP) {
        onseek(t);
      } else if (edge) {
        const lo = Math.max(0, ...edge.ends.map((c) => c.start + 0.02));
        const hi = Math.min(duration, ...edge.starts.map((c) => c.end - 0.02));
        const v = clamp(ev.altKey ? t : snapTo(t), lo, hi);
        for (const c of edge.starts) c.start = v;
        for (const c of edge.ends) c.end = v;
      } else {
        const a = ev.altKey ? t0 : snapTo(t0);
        const b = ev.altKey ? t : snapTo(t);
        range = Math.abs(a - b) > 0.02 ? { start: Math.max(0, Math.min(a, b)), end: Math.min(duration, Math.max(a, b)) } : undefined;
      }
    };
    const up = () => {
      canvas.removeEventListener('pointermove', move);
      canvas.removeEventListener('pointerup', up);
      canvas.removeEventListener('pointercancel', up);
      if (moved) {
        if (edge) app.commit();
        return;
      }
      if (y <= TOP) {
        onseek(t0);
        return;
      }
      const hit = clips.filter((c) => t0 >= c.start && t0 < c.end).sort((a, b) => a.end - a.start - (b.end - b.start))[0];
      range = undefined;
      app.selectedClips = hit ? (e.shiftKey ? [...app.selectedClips, hit.id] : [hit.id]) : [];
      onseek(t0);
    };
    canvas.addEventListener('pointermove', move);
    canvas.addEventListener('pointerup', up);
    canvas.addEventListener('pointercancel', up);
  }

  function wheel(e: WheelEvent) {
    e.preventDefault();
    if (e.ctrlKey || e.metaKey || Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
      const t = at(e);
      const next = clamp(span * Math.exp(clamp(e.deltaY, -120, 120) * 0.0035), 0.25, duration);
      view(t - ((t - start) / span) * next, next);
    } else {
      view(start + (e.deltaX / canvas.clientWidth) * span, span);
    }
  }

  function pan(e: PointerEvent) {
    if (!(e.buttons & 1)) return;
    if (e.type === 'pointerdown') overview.setPointerCapture(e.pointerId);
    const r = overview.getBoundingClientRect();
    view(((e.clientX - r.left) / r.width) * duration - span / 2, span);
  }

  onMount(() => {
    let raf = 0;
    const loop = () => {
      raf = requestAnimationFrame(loop);
      if (playing) {
        const pos = engine.position;
        if (pos !== undefined) {
          cursor = Math.min(pos, duration);
          if (span < duration && (cursor > start + span * 0.92 || cursor < start)) view(cursor - span * 0.08, span);
        }
      }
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

<div class="wave">
  <canvas
    bind:this={canvas} class="big" style:cursor={hover} aria-label="Waveform. Drag to select, scroll to zoom."
    onpointerdown={pointerdown}
    onpointermove={(e) => { const y = e.offsetY; hover = y <= TOP ? 'pointer' : edges(at(e)) ? 'ew-resize' : 'text'; }}
    ondblclick={(e) => { const t = at(e); const c = clips.find((c) => t >= c.start && t < c.end); if (c) onhear(c.start, c.end); }}
  ></canvas>
  <div class="row under">
    <canvas bind:this={overview} class="small" onpointerdown={pan} onpointermove={pan} aria-hidden="true"></canvas>
    <button class="btn small" onclick={() => view(start + span / 4, span / 2)} aria-label="Zoom in">+</button>
    <button class="btn small" onclick={() => view(start - span / 2, span * 2)} aria-label="Zoom out">−</button>
    <button class="btn small" onclick={() => view(0, duration)}>Show all</button>
  </div>
</div>

<style>
  .wave { background: var(--raised); border-radius: 14px; padding: 6px 14px 12px; flex: 1.2; min-height: 170px; display: flex; flex-direction: column; gap: 8px; }
  canvas { display: block; width: 100%; touch-action: none; }
  .big { flex: 1; min-height: 0; }
  .under .small:is(canvas) { height: 34px; flex: 1; min-width: 0; border-radius: 6px; background: color-mix(in srgb, var(--ink) 6%, transparent); }
</style>
