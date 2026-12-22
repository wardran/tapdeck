import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

// Svelte's newer spellings for these two are optional in version 5.
const quiet = new Set(['class_directive_deprecated', 'const_tag_deprecated']);

export default {
  preprocess: vitePreprocess(),
  compilerOptions: { warningFilter: (w) => !quiet.has(w.code) },
};
