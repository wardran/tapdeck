/** Solves a small set of equations by elimination. Undefined if they don't settle it. */
function solve(m: number[][], b: number[]): number[] | undefined {
  const n = b.length;
  const a = m.map((row, i) => [...row, b[i]]);
  for (let i = 0; i < n; i++) {
    const best = a.slice(i).reduce((p, r, k) => (Math.abs(r[i]) > Math.abs(a[p][i]) ? i + k : p), i);
    [a[i], a[best]] = [a[best], a[i]];
    if (Math.abs(a[i][i]) < 1e-9 * m[0][0]) return;
    for (let r = 0; r < n; r++) {
      if (r === i) continue;
      const f = a[r][i] / a[i][i];
      for (let c = i; c <= n; c++) a[r][c] -= f * a[i][c];
    }
  }
  return a.map((row, i) => row[n] / row[i]);
}

/**
 * How much louder each sound has to be so that some of them together make the song.
 * Stems do exactly that, and nothing else does. Undefined for those it can't tell.
 *
 * Until 0.14.1 every stem that went over 1 was turned down for good when it was saved.
 */
export function volumesIn(song: AudioBuffer, parts: AudioBuffer[]): (number | undefined)[] {
  const found: (number | undefined)[] = parts.map(() => undefined);
  const all = [song, ...parts.slice(0, 8)];
  const like = all.map(() => all.map(() => 0));
  const length = Math.min(...all.map((b) => b.length));
  // A sample here and there is plenty.
  for (let c = 0; c < 2; c++) {
    const data = all.map((b) => b.getChannelData(Math.min(c, b.numberOfChannels - 1)));
    for (let i = 0; i < length; i += 37) {
      for (let a = 0; a < all.length; a++) for (let b = a; b < all.length; b++) like[a][b] += data[a][i] * data[b][i];
    }
  }
  for (let a = 0; a < all.length; a++) for (let b = 0; b < a; b++) like[a][b] = like[b][a];
  if (!like[0][0]) return found;

  // The fewest that will do: with both "Drums" and "No drums", other stems aren't needed.
  const sets = Array.from({ length: 2 ** (all.length - 1) }, (_, bits) => all.slice(1).map((_, i) => i + 1).filter((i) => (bits >> (i - 1)) & 1));
  for (const set of sets.filter((s) => s.length > 1).sort((a, b) => a.length - b.length)) {
    if (set.every((i) => found[i - 1] !== undefined)) continue;
    const gains = solve(set.map((a) => set.map((b) => like[a][b])), set.map((a) => like[a][0]));
    if (!gains || gains.some((g) => g < 0.97)) continue;
    const left = like[0][0] - gains.reduce((sum, g, i) => sum + g * like[set[i]][0], 0);
    if (left > like[0][0] * 1e-4) continue;
    set.forEach((s, i) => (found[s - 1] ??= gains[i]));
  }
  return found;
}
