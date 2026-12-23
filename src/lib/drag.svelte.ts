/** Dragging clips and pads onto keys. Works with mouse, pen and touch. */
class Drag {
  label = $state('');
  color = $state(12);
  x = $state(0);
  y = $state(0);
  active = $state(false);
  over = $state<string>();

  start(e: PointerEvent, label: string, color: number, drop: (code: string, add: boolean) => void) {
    if (e.button !== 0) return;
    const x0 = e.clientX;
    const y0 = e.clientY;
    const move = (ev: PointerEvent) => {
      if (!this.active) {
        if (Math.hypot(ev.clientX - x0, ev.clientY - y0) < 6) return;
        this.active = true;
        this.label = label;
        this.color = color;
      }
      this.x = ev.clientX;
      this.y = ev.clientY;
      this.over = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>('[data-drop]')?.dataset.drop;
    };
    const end = (ev: PointerEvent) => {
      removeEventListener('pointermove', move);
      removeEventListener('pointerup', end);
      removeEventListener('pointercancel', end);
      const target = this.over;
      const was = this.active;
      this.active = false;
      this.over = undefined;
      if (was && target && ev.type === 'pointerup') drop(target, ev.shiftKey);
    };
    addEventListener('pointermove', move);
    addEventListener('pointerup', end);
    addEventListener('pointercancel', end);
  }
}

export const drag = new Drag();
