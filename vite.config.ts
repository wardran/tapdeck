import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { viteSingleFile } from 'vite-plugin-singlefile';

// `--mode preview-page` packs everything in one HTML file for trying it in a browser.
export default defineConfig(({ mode }) => ({
  plugins: [svelte(), ...(mode === 'preview-page' ? [viteSingleFile()] : [])],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
  build: {
    target: ['es2022', 'safari16'],
    outDir: mode === 'preview-page' ? 'dist-preview' : 'dist',
  },
}));
