import { engine } from './audio';
import { clamp } from './util';

/** The stretch of time on show. It moves along with the playhead while something plays. */
export class View {
  start = $state(0);
  span = $state(1);
  /** The mouse button is down, so it has to stay where it is. */
  held = false;
  /** Where the playhead really was in the last frame, and whether it was moving. */
  private heard = 0;
  private rolling = false;
  private was?: number;

  constructor(readonly length: () => number) {}

  show(start: number, span: number) {
    const length = this.length();
    this.span = clamp(span, Math.min(0.25, length), length);
    this.start = clamp(start, 0, length - this.span);
  }

  /** One frame, `dt` seconds after the last. Returns where the playhead is now. */
  tick(cursor: number, playing: boolean, dt: number): number {
    this.was ??= cursor;
    cursor = this.follow(cursor, playing, dt);
    // The arrow keys and timing points can take it out of view as well.
    if (!playing && !this.held && cursor !== this.was && (cursor < this.start || cursor > this.start + this.span)) this.show(cursor - this.span / 2, this.span);
    if (!this.held) this.was = cursor;
    return cursor;
  }

  /** The audio clock goes in small steps. This evens them out, so the wave glides. */
  private even(pos: number, guess: number) {
    const moved = pos > this.heard;
    this.heard = pos;
    const off = pos - guess;
    if (this.rolling && Math.abs(off) < 0.05) return guess + off * 0.1;
    // Just started, or gone to another place.
    this.rolling = moved;
    return pos;
  }

  /** The playhead runs to the middle, and from there the wave moves instead. */
  private follow(cursor: number, playing: boolean, dt: number): number {
    const pos = playing ? engine.position : undefined;
    const { speed, to } = engine.previewing ?? { speed: 1, to: this.length() };
    if (pos === undefined) {
      this.rolling = false;
      return cursor;
    }
    const { start, span } = this;
    const past = Math.max(0, cursor - start - span / 2);
    cursor = Math.min(this.even(pos, cursor + dt * speed), this.length());
    if (this.held) return cursor;
    if (cursor < start || cursor > start + span) this.show(cursor - span * 0.08, span);
    // Nothing to follow when all that is left to play is in view. If it's past the middle, it eases back there.
    else if (to > start + span) this.show(Math.max(start, cursor - span / 2 - past * Math.exp(-dt / 0.12)), span);
    return cursor;
  }
}
