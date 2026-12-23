<script lang="ts">
  import { onMount } from 'svelte';
  import { drag } from '../lib/drag.svelte';
  import { BOARD_H, BOARD_W, CHAINS, KEYS, chainOf } from '../lib/keys';
  import type { LightBoard } from '../lib/lights';
  import { keylights } from '../lib/keylights.svelte';
  import { player } from '../lib/player.svelte';
  import { app } from '../lib/state.svelte';
  import type { Pad } from '../lib/types';

  interface Props {
    board?: LightBoard;
    pads?: Record<string, Pad>;
    names?: boolean;
    down?: Record<string, boolean>;
    selected?: string[];
    hint?: { code: string; chain: number };
    chainKeys?: boolean;
    space?: boolean;
    /** Fades the letter on keys that play nothing. */
    dimEmpty?: boolean;
    /** Fixed colours, used by the light show editor instead of the board. */
    cells?: Record<string, number>;
    ondown?: (code: string, e: PointerEvent) => void;
    onup?: (code: string) => void;
    onspace?: () => void;
    onenter?: (code: string, e: PointerEvent) => void;
  }
  let {
    board, pads = {}, names = false, down = {}, selected = [], hint, chainKeys = true, space = false, dimEmpty = false, cells,
    ondown, onup, onspace, onenter,
  }: Props = $props();

  const MARGIN = 2;
  const PX = 10;
  let lamps = $state.raw<HTMLElement[]>([]);
  let glow: HTMLCanvasElement;
  const fixed = new Int8Array(KEYS.length);
  let dirty = true;

  const isChain = (code: string) => chainKeys && app.project?.numberRow === 'chains' && chainOf(code) >= 0;
  const label = (k: { code: string; label: string }) => app.legends[k.code] ?? k.label;
  const clipName = (code: string) => {
    const pad = pads[code];
    if (!pad) return '';
    const name = app.clipById.get(pad.clips[0])?.name ?? '';
    return pad.clips.length > 1 ? `${name} +${pad.clips.length - 1}` : name;
  };

  $effect(() => {
    KEYS.forEach((k, i) => {
      fixed[i] = cells?.[k.code] ?? -1;
    });
    void [app.settings.glow, app.settings.room, app.page, app.chain, app.project?.numberRow, player.recording, player.stopping];
    void [keylights.active, app.settings.keyBrightness, app.settings.keyBase];
    dirty = true;
  });

  onMount(() => {
    const g = glow.getContext('2d')!;
    const last = new Float32Array(KEYS.length).fill(-1);
    let raf = 0;
    let was = false;
    const draw = () => {
      raf = requestAnimationFrame(draw);
      const busy = !!board?.busy;
      if (!busy && !dirty && !was) return;
      was = busy;
      dirty = false;
      const now = performance.now() / 1000;
      const frame = (board ?? still).render(now, app.settings.soft && !cells, cells && fixed);
      keylights.push(frame, chainKeys && !cells);
      g.clearRect(0, 0, glow.width, glow.height);
      g.globalCompositeOperation = 'lighter';
      for (let i = 0; i < KEYS.length; i++) {
        const r = frame[i * 3];
        const gr = frame[i * 3 + 1];
        const b = frame[i * 3 + 2];
        const level = Math.max(r, gr, b);
        const code = Math.round(r * 60) * 3721 + Math.round(gr * 60) * 61 + Math.round(b * 60);
        if (code !== last[i]) {
          last[i] = code;
          const el = lamps[i];
          const n = level > 0 ? 255 / level : 0;
          el.style.setProperty('--c', `rgb(${r * n} ${gr * n} ${b * n})`);
          const a = level < 0.01 ? 0 : Math.min(1, level ** 0.45 * 1.08);
          el.style.setProperty('--a', a.toFixed(3));
          // Letters turn dark once the key behind them is bright enough.
          const bright = ((0.3 * r + 0.59 * gr + 0.11 * b) * a) / (level || 1);
          el.style.setProperty('--l', bright > 0.33 ? '100%' : '0%');
        }
        if (level > 0.03) {
          const k = KEYS[i];
          const x = (k.cx + MARGIN) * PX;
          const y = (k.cy + MARGIN) * PX;
          const reach = PX * (0.8 + 1.3 * level);
          const grad = g.createRadialGradient(x, y, 0, x, y, reach);
          const tint = `${(r / level) * 255},${(gr / level) * 255},${(b / level) * 255}`;
          grad.addColorStop(0, `rgba(${tint},${level * 0.85})`);
          grad.addColorStop(0.4, `rgba(${tint},${level * 0.3})`);
          grad.addColorStop(1, `rgba(${tint},0)`);
          g.fillStyle = grad;
          g.fillRect(x - reach, y - reach, reach * 2, reach * 2);
        }
      }
    };
    draw();
    return () => {
      cancelAnimationFrame(raf);
      keylights.rest();
    };
  });
</script>

<script lang="ts" module>
  import { LightBoard as Board } from '../lib/lights';
  /** Only used when no board is given: nothing ever strikes it. */
  const still = new Board();
</script>

<div class="wrap">
  <div class="board" class:space style:--rows={space ? BOARD_H + 1 : BOARD_H}>
    <div class="case"></div>
    <canvas
      bind:this={glow}
      width={(BOARD_W + MARGIN * 2) * PX}
      height={(BOARD_H + MARGIN * 2) * PX}
      style:opacity="calc({app.settings.glow} * var(--glow-mix))"
      style:--m={MARGIN}
      aria-hidden="true"
    ></canvas>
    {#each KEYS as k, i (k.code)}
      {@const chain = isChain(k.code) ? chainOf(k.code) : -1}
      {@const go = chain < 0 && !cells ? pads[k.code]?.go : undefined}
      <button
        {@attach (el) => { lamps[i] = el as HTMLElement; }}
        class="key"
        class:chain={chain >= 0}
        class:on={chain === app.chain}
        class:used={chain >= 0 && Object.keys(app.project?.chains[chain] ?? {}).length > 0}
        class:down={down[k.code]}
        class:empty={dimEmpty && chain < 0 && !pads[k.code]}
        class:selected={selected.includes(k.code)}
        class:over={drag.over === k.code}
        class:hint={hint && (chain >= 0 ? hint.chain === chain && hint.chain !== app.chain : hint.chain === app.chain ? hint.code === k.code : hint.chain >= CHAINS && go === hint.chain)}
        style:--x={k.x}
        style:--y={k.row}
        data-drop={chain >= 0 ? undefined : k.code}
        aria-label={chain >= 0 ? `Chain ${chain + 1}` : [label(k), clipName(k.code), go === undefined ? '' : `then chain ${go + 1}`].filter(Boolean).join(', ')}
        tabindex="-1"
        onpointerdown={(e) => {
          if (e.button !== 0) return;
          (e.currentTarget as HTMLElement).releasePointerCapture?.(e.pointerId);
          ondown?.(k.code, e);
        }}
        onpointerup={() => onup?.(k.code)}
        onpointerleave={() => onup?.(k.code)}
        onpointerenter={(e) => onenter?.(k.code, e)}
      >
        <span class="cap">
          <span class="lamp"></span>
          <span class="legend">{label(k)}</span>
          {#if go !== undefined}<span class="go">{go + 1}</span>{/if}
          {#if names && pads[k.code] && chain < 0}<span class="name">{clipName(k.code)}</span>{/if}
        </span>
      </button>
    {/each}
    {#if space}
      <button
        class="key bar" class:down={player.stopping} style:--x={2.75} style:--y={4} tabindex="-1" aria-label="Stop all sound, space bar"
        onpointerdown={onspace} onpointerup={() => player.release('Space')} onpointerleave={() => player.release('Space')}
      >
        <span class="cap"><span class="lamp"></span><span class="legend">Stop all sound</span></span>
      </button>
    {/if}
  </div>
</div>

<style>
  .wrap { container-type: inline-size; width: 100%; }
  .board { --u: calc((100cqw - 28px) / 12.5); position: relative; width: 100%; height: calc(var(--u) * var(--rows) + 28px); }
  .case {
    position: absolute; inset: 0; border-radius: calc(var(--u) * 0.26); background: var(--case);
    box-shadow: 0 calc(var(--u) * 0.12) 0 var(--case-edge), 0 calc(var(--u) * 0.35) calc(var(--u) * 0.6) rgb(0 0 0 / 0.22);
    transition: background 500ms;
  }
  canvas {
    position: absolute; pointer-events: none;
    left: calc(14px - var(--u) * var(--m)); top: calc(14px - var(--u) * var(--m));
    width: calc(var(--u) * (12.5 + 2 * var(--m))); height: calc(var(--u) * (4 + 2 * var(--m)));
  }
  .key {
    --c: #fff; --a: 0; --l: 0%;
    position: absolute; left: calc(14px + var(--u) * var(--x)); top: calc(14px + var(--u) * var(--y));
    width: var(--u); height: var(--u); padding: calc(var(--u) * 0.045); border: 0; background: none; touch-action: none;
  }
  .cap {
    position: relative; display: block; width: 100%; height: calc(100% - var(--u) * 0.075); border-radius: calc(var(--u) * 0.15);
    background: linear-gradient(var(--cap), var(--cap-low)); box-shadow: 0 calc(var(--u) * 0.075) 0 var(--cap-side); overflow: hidden;
    transition: transform 45ms ease-out, box-shadow 45ms ease-out;
  }
  .down .cap { transform: translateY(calc(var(--u) * 0.05)); box-shadow: 0 calc(var(--u) * 0.025) 0 var(--cap-side); }
  .lamp {
    position: absolute; inset: 0; opacity: var(--a);
    background: radial-gradient(circle at 50% 46%, color-mix(in srgb, #fff calc(var(--a) * var(--a) * 48%), var(--c)) 0%, var(--c) 72%);
  }
  .legend {
    position: absolute; left: 13%; top: 7%; font-size: calc(var(--u) * 0.27); font-weight: 650; line-height: 1.2;
    color: color-mix(in srgb, #0a0c26 var(--l), var(--cap-ink));
  }
  .name {
    position: absolute; left: 10%; right: 6%; bottom: 8%; font-size: clamp(9px, calc(var(--u) * 0.185), 15px); font-weight: 600; line-height: 1.1;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis; text-align: left;
    color: color-mix(in srgb, #0a0c26 var(--l), var(--cap-ink));
  }
  /* A small copy of the chain key it stands in for. */
  .go {
    position: absolute; right: 8%; top: 9%; min-width: calc(var(--u) * 0.27); height: calc(var(--u) * 0.27); padding: 0 calc(var(--u) * 0.05); border-radius: 1em;
    display: grid; place-items: center; font-size: max(9px, calc(var(--u) * 0.17)); font-weight: 700; line-height: 1;
    background: var(--accent); color: var(--on-accent);
  }
  .empty .legend { opacity: 0.4; }
  .selected .cap, .over .cap { outline: calc(var(--u) * 0.055) solid var(--accent); outline-offset: calc(var(--u) * -0.01); }
  .over .cap { transform: translateY(calc(var(--u) * 0.04)); }
  .hint .cap { outline: calc(var(--u) * 0.055) solid #fff; animation: next 480ms ease-in-out infinite alternate; }
  @keyframes next { from { outline-color: rgb(255 255 255 / 0.35); } to { outline-color: #fff; } }

  /* Chain keys are round, like the ones on the edge of a launchpad. */
  .chain .cap { width: 78%; height: 78%; margin: 9% auto 0; border-radius: 50%; background: var(--cap-side); box-shadow: none; }
  .chain .legend { inset: 0; display: grid; place-items: center; color: var(--ink-2); }
  :global([data-room='dark']) .chain .legend { color: var(--ink-2); }
  :global([data-room='day']) .chain .legend { color: var(--cap-ink); }
  .chain:not(.used):not(.on) .cap { opacity: 0.45; }
  .chain.on .cap { background: var(--accent); }
  .chain.on .lamp { display: none; }
  .chain.on .legend { color: var(--on-accent) !important; }
  .bar { width: calc(var(--u) * 6.25); }
  .bar .legend { inset: 0; display: grid; place-items: center; font-size: calc(var(--u) * 0.21); }
  /* Lights up at once and fades when let go, so a quick tap shows as well. */
  .bar .lamp { opacity: 0; background: var(--accent); transition: opacity 320ms ease-out; }
  .bar .legend { transition: color 320ms ease-out; }
  .bar.down .lamp { opacity: 1; transition: none; }
  .bar.down .legend { color: var(--on-accent); transition: none; }
</style>
