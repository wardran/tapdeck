/** Room left around a clip that is scrolled into view, so its outline shows too. */
const MARGIN = 8;

/** Arrow keys, Home and End in a list on screen, which may wrap into rows. Returns the place they lead to, or undefined for other keys. */
export function stepIn(list: HTMLElement, from: number, code: string): number | undefined {
  const items = [...list.children] as HTMLElement[];
  const last = items.length - 1;
  if (last < 0) return;
  if (code === 'Home') return 0;
  if (code === 'End') return last;
  if (!/^Arrow(Left|Right|Up|Down)$/.test(code)) return;
  if (from < 0) return 0;
  if (code === 'ArrowLeft') return Math.max(from - 1, 0);
  if (code === 'ArrowRight') return Math.min(from + 1, last);

  const by = code === 'ArrowUp' ? -1 : 1;
  const row = items[from].offsetTop;
  const middle = (el: HTMLElement) => el.offsetLeft + el.offsetWidth / 2;
  let i = from + by;
  while (items[i]?.offsetTop === row) i += by;
  if (!items[i]) return from;
  // The nearest one in the next row.
  let best = i;
  for (const next = items[i].offsetTop; items[i]?.offsetTop === next; i += by) {
    if (Math.abs(middle(items[i]) - middle(items[from])) < Math.abs(middle(items[best]) - middle(items[from]))) best = i;
  }
  return best;
}

/** Scrolls only the list itself, and takes the focus along if it was in there. */
export function reveal(list: HTMLElement, i: number) {
  const item = list.children[i] as HTMLElement | undefined;
  if (!item) return;
  const box = list.getBoundingClientRect();
  const at = item.getBoundingClientRect();
  // The app may be shrunk to fit, but scrolling counts in its own pixels.
  const scale = box.height / list.offsetHeight || 1;
  const above = (at.top - box.top) / scale - MARGIN;
  const below = (at.bottom - box.bottom) / scale + MARGIN;
  if (above < 0) list.scrollTop += above;
  else if (below > 0) list.scrollTop += below;
  if (list.contains(document.activeElement)) item.querySelector('button')?.focus({ preventScroll: true });
}
