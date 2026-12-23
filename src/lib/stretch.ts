/**
 * Plays audio slower without lowering its pitch. It lays short overlapping
 * pieces of the song next to each other, further apart than they were, and
 * shifts each one a little so the waves line up (WSOLA).
 */
export class Stretcher {
  private readonly hop: number;
  private readonly size: number;
  private readonly seek: number;
  private readonly window: Float32Array;
  private readonly input: Float32Array[];
  private readonly tail: Float32Array[];
  /** Where in the input the next piece would ideally come from. */
  private ideal: number;
  /** Where the last piece came from. */
  private last = -1;

  constructor(buffer: AudioBuffer, from: number, private speed: number) {
    const rate = buffer.sampleRate;
    this.hop = Math.round(rate * 0.02);
    this.size = this.hop * 2;
    // Searching further sounds smoother but blurs when things happen. 8 ms keeps hits in place.
    this.seek = Math.round(rate * 0.008);
    this.window = Float32Array.from({ length: this.size }, (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / this.size));
    this.input = Array.from({ length: Math.min(2, buffer.numberOfChannels) }, (_, c) => buffer.getChannelData(c));
    this.tail = this.input.map(() => new Float32Array(this.hop));
    // Each piece is slowed around its middle, so what is heard matches where the playhead is.
    this.ideal = from * rate - this.hop * (1 - speed);
  }

  get done() {
    return this.ideal >= this.input[0].length;
  }

  /** The next stretch of output, a multiple of 20 ms long. */
  next(pieces: number): Float32Array[] {
    const { hop, window } = this;
    const out = this.input.map(() => new Float32Array(hop * pieces));
    for (let p = 0; p < pieces; p++) {
      const first = this.last < 0;
      const at = first ? Math.round(this.ideal) : this.best(Math.round(this.ideal));
      this.input.forEach((data, c) => {
        const tail = this.tail[c];
        for (let i = 0; i < hop; i++) {
          // The very first piece has nothing before it, so it starts at full level.
          const v = (data[at + i] ?? 0) * (first ? 1 : window[i]);
          out[c][p * hop + i] = tail[i] + v;
          tail[i] = (data[at + hop + i] ?? 0) * window[hop + i];
        }
      });
      this.last = at;
      this.ideal += hop * this.speed;
    }
    return out;
  }

  /** The place near `ideal` that best continues the last piece. */
  private best(ideal: number): number {
    const data = this.input[0];
    const want = this.last + this.hop;
    const score = (at: number, every: number) => {
      let dot = 0;
      let power = 1e-6;
      for (let i = 0; i < this.hop; i += every) {
        const v = data[at + i] ?? 0;
        dot += v * (data[want + i] ?? 0);
        power += v * v;
      }
      return dot / Math.sqrt(power);
    };
    let top = { at: ideal, score: -Infinity };
    const look = (from: number, to: number, by: number, every: number) => {
      for (let at = Math.max(0, from); at <= to; at += by) {
        const s = score(at, every);
        if (s > top.score) top = { at, score: s };
      }
    };
    look(ideal - this.seek, ideal + this.seek, 8, 8);
    const rough = top.at;
    top = { at: rough, score: -Infinity };
    look(rough - 7, rough + 7, 1, 4);
    return top.at;
  }
}
