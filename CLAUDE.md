# Tapdeck

A launchpad for the computer keyboard: import a song, chop it into clips, put the clips on keys, play it with lights. Tauri 2 + Svelte 5 (runes) + TypeScript + Vite. The owner is on Windows; installers are built by GitHub Actions (`.github/workflows/main.yml`) on every push.

## Commands

- `npm ci`, then `npm run tauri dev` for the app or `npx vite` for the page alone in a browser
- `npx svelte-check --tsconfig ./tsconfig.json`: must stay at 0 errors and 0 warnings
- `cd src-tauri && cargo test --locked`
- `npx vite build --mode preview-page` makes `dist-preview/`, a browser version without files on disk, exporting or keyboard lights

TypeScript is pinned to 5.9, because svelte-check doesn't work with 7. When releasing, set the version in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and `src-tauri/tauri.conf.json`.

## Where things are

The README has a table of the main files. In short:

- `src/lib/state.svelte.ts`: `app`, the open project and every change to it. Call `app.commit()` after a change: that is the undo step and the save.
- `src/lib/project.ts`: `readProject` checks everything read from disk. A new field needs a default there, so older projects still open.
- `src/lib/audio.ts`: `Deck` plays pads. Live playing, takes and WAV export each have their own, so all three must behave alike.
- `src/lib/player.svelte.ts`: key presses into sound, light and recordings.
- `src/lib/stems/`: `net.ts` splits songs with the SCNet model (`public/stems/scnet.bin`), `split.ts` is the quick way without a model.
- `src-tauri/src/keylights/`: real keyboard lights, one file per kind of keyboard, listed in `finder` in `mod.rs`.

## How it should behave

- Keys at rest all have one plain colour. Only playing keys light up.
- Cutting is by hand on a beat grid. Automatic cutting was removed on purpose.
- Keys 1 to 8 reach the first eight chains. Up to 32 exist, and any key can lead to one (`pad.go`), but only on Perform, so keys stay editable on Map and Lights.
- A key with several clips keeps its place across chains. Space takes every key back to its first clip. Takes without `keepsTurn` were recorded under the old rule and must keep sounding the same.
- Everything must fit a 1040 x 680 window.
- Text in the app is plain and short, in sentence case, and says what to do when something goes wrong.

## Careful

- Keyboard lights: never write a keyboard's stored lighting more than once to put it back. That storage wears out. Send nothing to a device that hasn't been identified.
- None of the light routes has been tried on real hardware yet, only on pretend keyboards.
- The Attack Shark X68 HE was considered and dropped: it can't light single keys live.
- The page runs under the content security policy in `tauri.conf.json`. The stem splitter needs `wasm-unsafe-eval` and blob workers.
- `scrollIntoView` can drag the whole app sideways. Scroll the row itself.
