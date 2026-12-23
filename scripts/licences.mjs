// Writes public/licences.txt: the licence of everything by other people that ends up in the Windows installer.
// Run `node scripts/licences.mjs` after `npm ci` whenever a library is added, removed or updated.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const at = (...p) => join(root, ...p);
const TARGET = 'x86_64-pc-windows-msvc';
const run = (cmd, args) => execFileSync(cmd, args, { cwd: at('src-tauri'), encoding: 'utf8', maxBuffer: 2 ** 28, stdio: ['ignore', 'pipe', 'ignore'] });
const read = (path) => readFileSync(path, 'utf8').replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n').replace(/[ \t]+$/gm, '').trim();
const kept = (name) => read(at('licences', `${name}.txt`));

/** Parts that no package list names, or that come without their licence. The texts are in licences/. */
const PARTS = [
  ['SCNet, which splits songs into stems', 'https://github.com/starrytong/SCNet', ['scnet']],
  ['Music-Source-Separation-Training, where the weights of SCNet come from', 'https://github.com/ZFTurbo/Music-Source-Separation-Training', ['music-source-separation-training']],
  ['@audio/neural-separate, which converted SCNet', 'https://github.com/audiojs/neural', ['audio-neural-separate']],
  ['redragon-ks82b-rgb, notes on Redragon lights', 'https://github.com/Saka-CS/redragon-ks82b-rgb', ['redragon-ks82b-rgb']],
  ['fizz-rgb-windows, notes on Redragon lights', 'https://github.com/armup31/fizz-rgb-windows', ['fizz-rgb-windows']],
  ['fizz-lighting, notes on Redragon lights', 'https://github.com/irm-synth/fizz-lighting', ['fizz-lighting']],
  ['redragon-k617, notes on Redragon lights', 'https://github.com/yourpwnguy/redragon-k617', ['redragon-k617']],
  ['Microsoft WebView2 loader', 'https://developer.microsoft.com/microsoft-edge/webview2', ['webview2']],
  ['The Rust standard library', 'https://github.com/rust-lang/rust', ['rust']],
];
const MISSING = {
  'webview2-com': 'webview2-com', 'webview2-com-sys': 'webview2-com', 'alloc-stdlib': 'alloc-stdlib',
  'onnxruntime-web': 'onnxruntime', 'onnxruntime-common': 'onnxruntime',
};
const ISC = (who) => `ISC License\n\nCopyright (c) ${who}\n\nPermission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted, provided that the above copyright notice and this permission notice appear in all copies.\n\nTHE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.`;

const LICENCE = /^(licen[cs]es?|copying|unlicense|notice|copyright)([-_. ].*)?$/i;
const SKIP = /^(node_modules|target|tests?|examples?|benches|fuzz|docs?|\..*)$/i;
function find(dir, depth = 0) {
  const out = [];
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    if (e.isDirectory()) {
      if (depth < 5 && !SKIP.test(e.name)) out.push(...find(join(dir, e.name), depth + 1));
    } else if (LICENCE.test(e.name) && !/\.(rs|js|mjs|ts|c|h|py|go|json|toml|html)$/i.test(e.name)) out.push(join(dir, e.name));
  }
  return out;
}
/** Every text that applies. Where the authors offer a choice with MIT in it, that's the one taken. */
function texts(name, licence, dir) {
  if (MISSING[name]) return [kept(MISSING[name])];
  let files = find(dir).filter((f) => !/gpl/i.test(f));
  const choice = / OR |\//.test(licence) && !/ AND /.test(licence);
  const mit = files.filter((f) => /mit/i.test(f.slice(dir.length)));
  if (choice && /\bMIT\b/.test(licence) && mit.length) files = [...mit, ...files.filter((f) => /notice|copyright/i.test(f.slice(dir.length)))];
  return [...new Set(files.map(read))].filter(Boolean);
}

const items = [];
const add = (name, url, licence, list) => {
  if (!list.length) throw new Error(`${name} (${licence}) has no licence file. Put its text in licences/ and name it in MISSING.`);
  items.push({ name, url, licence, list });
};

// What the page uses. Svelte's own dependencies only matter while building, apart from these.
const lock = JSON.parse(readFileSync(at('package-lock.json'), 'utf8')).packages;
const page = ['svelte', 'clsx', 'esm-env', 'devalue'].map((n) => `node_modules/${n}`);
for (const [path, p] of Object.entries(lock)) {
  if (!path || path.includes('@types/') || path.includes('undici-types')) continue;
  if ((p.dev && !page.includes(path)) || !existsSync(at(path))) continue;
  const name = path.replace(/^.*node_modules\//, '');
  const info = JSON.parse(readFileSync(at(path, 'package.json'), 'utf8'));
  const who = typeof info.author === 'string' ? info.author : (info.author?.name ?? name);
  const list = texts(name, p.license ?? info.license ?? '', at(path));
  add(`${name} ${p.version}`, `https://www.npmjs.com/package/${name}`, p.license ?? info.license, list.length || !/ISC/.test(info.license) ? list : [ISC(who)]);
}

// What the Windows side is built from.
const meta = JSON.parse(run('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', TARGET]));
const used = new Set(run('cargo', ['tree', '--locked', '--target', TARGET, '-e', 'normal,no-proc-macro', '--prefix', 'none', '-f', '{p}']).split('\n').map((l) => l.split(' ').slice(0, 2).join(' ')));
for (const p of meta.packages) {
  if (!p.source || !used.has(`${p.name} v${p.version}`)) continue;
  add(`${p.name} ${p.version}`, `https://crates.io/crates/${p.name}/${p.version}`, p.license, texts(p.name, p.license ?? '', dirname(p.manifest_path)));
}

// The same text is often used by many. It's printed once, under all their names.
const groups = new Map();
for (const { name, url, licence, list } of items) {
  for (const text of list) {
    const key = text.replace(/\s+/g, ' ');
    if (!groups.has(key)) groups.set(key, { text, who: [] });
    groups.get(key).who.push(`${name} (${licence})\n  ${url}`);
  }
}
const line = '='.repeat(72);
const block = (who, text) => `${line}\n${who}\n${line}\n\n${text}\n`;
const out = [
  `Tapdeck is built with work that other people share for free. Thank you to all of them.\n\nThese are their licences. They cover the parts named here, not Tapdeck itself or anything you make with it. Where a part offers a choice of licences with MIT among them, Tapdeck uses it under MIT. The addresses are also where to get the source of each part.\n`,
  ...PARTS.map(([name, url, files]) => block(`${name}\n  ${url}`, files.map(kept).join('\n\n'))),
  ...[...groups.values()].sort((a, b) => a.who[0].localeCompare(b.who[0], 'en')).map((g) => block(g.who.sort().join('\n'), g.text)),
  block('Parts inside ONNX Runtime, as listed by Microsoft\n  https://github.com/microsoft/onnxruntime', kept('onnxruntime-parts')),
].join('\n');
writeFileSync(at('public', 'licences.txt'), out);
console.log(`${items.length + PARTS.length} parts, ${groups.size + PARTS.length + 1} texts, ${Math.round(out.length / 1024)} KB`);
