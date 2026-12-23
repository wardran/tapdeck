<script lang="ts">
  import { onMount } from 'svelte';
  import { BOARD_H, BOARD_W, KEYS } from '../lib/keys';
  import { LightBoard } from '../lib/lights';
  import type { DrawnEffect, Light } from '../lib/types';

  interface Props {
    name: string;
    light: Light;
    drawn?: DrawnEffect;
    on: boolean;
    onpick: () => void;
  }
  let { name, light, drawn, on, onpick }: Props = $props();
  let canvas: HTMLCanvasElement;
  let hover = $state(false);
  const board = new LightBoard();
  const S = 10;

  function paint(now: number) {
    const g = canvas.getContext('2d')!;
    const f = board.render(now, false);
    g.clearRect(0, 0, canvas.width, canvas.height);
    KEYS.forEach((k, i) => {
      const [r, gr, b] = [f[i * 3], f[i * 3 + 1], f[i * 3 + 2]].map((v) => Math.round(38 + v * 217));
      g.fillStyle = `rgb(${r},${gr},${b + 14})`;
      g.beginPath();
      g.roundRect(k.x * S + 1, k.row * S + 1, S - 2, S - 2, 2);
      g.fill();
    });
  }

  onMount(() => {
    let raf = 0;
    let next = 0;
    const origin = 'KeyF';
    const loop = () => {
      raf = requestAnimationFrame(loop);
      if (!hover && !on && !board.busy) return;
      const now = performance.now() / 1000;
      if ((hover || on) && now > next) {
        board.strike(origin, light, drawn, now);
        board.release(origin);
        next = now + 1.5;
      }
      paint(now);
    };
    // A still from partway through shows what each one does before you hover.
    const t = performance.now() / 1000;
    board.strike(origin, light, drawn, t - 0.24 / light.speed);
    board.release(origin);
    paint(t);
    board.clear();
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  });
</script>

<button aria-pressed={on} onclick={onpick} onpointerenter={() => (hover = true)} onpointerleave={() => (hover = false)}>
  <canvas bind:this={canvas} width={BOARD_W * S} height={BOARD_H * S} aria-hidden="true"></canvas>
  {name}
</button>

<style>
  button { border: 0; padding: 7px 7px 5px; border-radius: 10px; background: none; font-weight: 600; font-size: 14px; display: grid; gap: 3px; justify-items: center; min-width: 0; }
  button:hover { background: color-mix(in srgb, var(--ink) 9%, transparent); }
  button[aria-pressed='true'] { background: var(--accent); color: var(--on-accent); }
  canvas { width: 100%; background: #0b0d2a; border-radius: 6px; padding: 3px; display: block; }
</style>
