import { split, STEMS } from './split';

self.onmessage = (e: MessageEvent<{ left: Float32Array; right: Float32Array; rate: number }>) => {
  const { left, right, rate } = e.data;
  const stems = split(left, right, rate, (done) => postMessage({ done }));
  postMessage({ stems }, { transfer: STEMS.flatMap((s) => stems[s].map((c) => c.buffer)) });
};
