import type { StemId } from './split';
import SplitWorker from './split.worker?worker&inline';

export { splitWithModel, type Progress } from './net';
export { STEMS, type StemId } from './split';

export type Stems = Record<StemId, AudioBuffer>;

export const STEM_NAME: Record<StemId, string> = { vocals: 'Vocals', drums: 'Drums', bass: 'Bass', other: 'Other' };

/** The rough way, without a model: seconds instead of minutes. Works away from the page. Aborting ends it at once. */
export function splitQuick(buffer: AudioBuffer, signal: AbortSignal, progress: (done: number) => void): Promise<Stems> {
  return new Promise((resolve, reject) => {
    const worker = new SplitWorker();
    const end = () => worker.terminate();
    signal.addEventListener('abort', () => { end(); reject(new DOMException('Stopped', 'AbortError')); }, { once: true });
    worker.onerror = () => { end(); reject(new Error('The song could not be split. It may be too long for the memory that is free.')); };
    worker.onmessage = ({ data }) => {
      if (data.done !== undefined) return progress(data.done);
      end();
      resolve(Object.fromEntries(Object.entries(data.stems as Record<StemId, Float32Array<ArrayBuffer>[]>).map(([id, channels]) => {
        const out = new AudioBuffer({ length: buffer.length, numberOfChannels: 2, sampleRate: buffer.sampleRate });
        channels.forEach((c, i) => out.copyToChannel(c, i));
        return [id, out];
      })) as Stems);
    };
    const left = buffer.getChannelData(0).slice();
    const right = buffer.getChannelData(Math.min(1, buffer.numberOfChannels - 1)).slice();
    worker.postMessage({ left, right, rate: buffer.sampleRate }, [left.buffer, right.buffer]);
  });
}

/** One sound out of several, turned down only if it would clip. */
export function mix(parts: { buffer: AudioBuffer; level: number }[]): AudioBuffer {
  const { length, sampleRate } = parts[0].buffer;
  const out = new AudioBuffer({ length, numberOfChannels: 2, sampleRate });
  let peak = 0;
  for (let c = 0; c < 2; c++) {
    const o = out.getChannelData(c);
    for (const { buffer, level } of parts) {
      const d = buffer.getChannelData(c);
      for (let i = 0; i < length; i++) o[i] += d[i] * level;
    }
    for (let i = 0; i < length; i++) peak = Math.max(peak, Math.abs(o[i]));
  }
  if (peak > 1) {
    for (let c = 0; c < 2; c++) {
      const o = out.getChannelData(c);
      for (let i = 0; i < length; i++) o[i] /= peak;
    }
  }
  return out;
}
