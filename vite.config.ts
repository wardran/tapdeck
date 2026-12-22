import { copyFileSync, createReadStream, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { defineConfig, type Plugin } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { viteSingleFile } from 'vite-plugin-singlefile';

/** Puts the program that runs the stem model next to the model itself. */
function stemEngine(): Plugin {
  const from = 'node_modules/onnxruntime-web/dist/ort-wasm-simd-threaded.wasm';
  let out = '';
  let page = false;
  return {
    name: 'stem-engine',
    // The library points at its own copy, which would be packed a second time.
    transform: (code, id) => id.includes('onnxruntime-web') && code.includes('import.meta.url')
      ? { code: code.replace(/new URL\("ort-wasm-simd-threaded\.wasm",\s*import\.meta\.url\)\.href/g, '""'), map: null } : undefined,
    configResolved(c) {
      out = `${c.build.outDir}/stems`;
      page = c.mode === 'preview-page';
    },
    configureServer: (server) => void server.middlewares.use('/stems/engine.wasm', (_, res) => {
      res.setHeader('Content-Type', 'application/wasm');
      createReadStream(from).pipe(res);
    }),
    closeBundle() {
      mkdirSync(out, { recursive: true });
      copyFileSync(from, `${out}/engine.wasm`);
      if (!page) return;
      // The page's host only serves text and media, so there the model travels as text.
      const model = readFileSync('public/stems/scnet.bin');
      const size = 3 * 2 ** 18;
      const pieces = Array.from({ length: Math.ceil(model.length / size) }, (_, i) => model.subarray(i * size, (i + 1) * size).toString('base64'));
      writeFileSync(`${out}/scnet.json`, `[\n${pieces.map((p) => JSON.stringify(p)).join(',\n')}\n]`);
      rmSync(`${out}/scnet.bin`, { force: true });
    },
  };
}

// `--mode preview-page` packs everything in one HTML file for trying it in a browser.
export default defineConfig(({ mode }) => ({
  plugins: [svelte(), stemEngine(), ...(mode === 'preview-page' ? [viteSingleFile()] : [])],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
  worker: { format: 'es', plugins: () => [stemEngine()] },
  build: {
    target: ['es2022', 'safari16'],
    outDir: mode === 'preview-page' ? 'dist-preview' : 'dist',
  },
}));
