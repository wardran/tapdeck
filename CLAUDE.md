# Tapdeck

A launchpad for the computer keyboard: import a song, chop it into clips, put the clips on keys, play it with lights. Tauri 2 + Svelte 5 (runes) + TypeScript + Vite. The owner is on Windows; installers are built by GitHub Actions (`.github/workflows/main.yml`) on every push.

## Commands

- `npm ci`, then `npm run tauri dev` for the app or `npx vite` for the page alone in a browser
- `npx svelte-check --tsconfig ./tsconfig.json`: must stay at 0 errors and 0 warnings
- `cd src-tauri && cargo test --locked`
- `npx vite build --mode preview-page` makes `dist-preview/`, a browser version without files on disk, exporting or keyboard lights
- `node scripts/licences.mjs` writes `public/licences.txt`, which Settings shows. Run it after adding, removing or updating a library or anything else by other people

TypeScript is pinned to 5.9, because svelte-check doesn't work with 7.

## Releasing

A new version number pushed to `main` is a release: GitHub Actions builds the installer and publishes it, and every installed Tapdeck offers it as an update. So test first, and leave the number alone for changes that aren't ready.

1. Add a `## x.y.z` section at the top of `CHANGELOG.md`. The app shows those lines, so keep them short and plain. The release fails without it.
2. Set the version in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and `src-tauri/tauri.conf.json`.
3. Push. The app reads the latest release from `api.github.com`, so the repository has to be public.

## Where things are

The README has a table of the main files. In short:

- `src/lib/state.svelte.ts`: `app`, the open project and every change to it. Call `app.commit()` after a change: that is the undo step and the save.
- `src/lib/project.ts`: `readProject` checks everything read from disk. A new field needs a default there, so older projects still open.
- `src/lib/audio.ts`: `Deck` plays pads. Live playing, takes and WAV export each have their own, so all three must behave alike.
- `src/lib/player.svelte.ts`: key presses into sound, light and recordings.
- `src/lib/stems/`: `net.ts` splits songs with the SCNet model (`public/stems/scnet.bin`), `split.ts` is the quick way without a model.
- `src-tauri/src/updates.rs` and `src/lib/updater.svelte.ts`: finding, checking and installing updates. Building with `--features test-updates` lets `TAPDECK_TEST_UPDATES` point the app at a pretend GitHub.
- `src-tauri/src/keylights/`: real keyboard lights, one file per kind of keyboard, listed in `finder` in `mod.rs`.

## How it should behave

- Keys at rest all have one plain colour. Only playing keys light up.
- Cutting is by hand on a beat grid. Automatic cutting was removed on purpose.
- In Chop the playhead runs to the middle, and then the wave glides past it. It never jumps a page. The view holds still while the mouse button is down, and when all that is left to play is in view.
- Chop has one viewer, `Tracks.svelte`: every audio is a lane of one fixed height, also when there is only one, and the rest scrolls. There are no tabs for single audio; the owner didn't want them. The lanes (`Waveform`) share one `View`, and all of them start at 0. Mute and Solo are only for listening there and aren't saved. Solo means only that track, so it takes over from another one; Ctrl-click adds. Choosing several is what Mute is for. A song with two or more of its stems starts muted.
- Delete removes a track only if the track itself was picked (`held`: by its name, the arrow keys or a right click), never after a click in its wave or on a clip. The last track can't be removed. Split into stems works on the chosen track.
- The arrow keys belong to the selected clip, in the list of clips. Only with nothing selected do up and down go to another track.
- The panels in Chop have no divider to resize them. The owner tried one and didn't want it.
- Keys 1 to 8 reach the first eight chains. Up to 32 exist, and any key can lead to one (`pad.go`), but only on Perform, so keys stay editable on Map and Lights.
- A key with several clips keeps its place across chains. Space takes every key back to its first clip. Takes without `keepsTurn` were recorded under the old rule and must keep sounding the same.
- A take names the clip of every press, so moving, swapping or clearing keys doesn't change it. How a key plays (volume, cut group, mode) still follows the key: `styleOf` in `audio.ts`. Events without `clip` are from older takes and play what the key holds now.
- Perform is for playing: no Undo button there, and no moving a take's presses onto the beat. Both were removed on purpose. Ctrl Z still works.
- In Chop the metronome clicks on the grid while something plays, and follows every change to the timing at once. It stops when that stops: the owner didn't want it going on by itself there. It has one sound everywhere, a wooden tick made in `metronome.svelte.ts`.
- In Perform the metronome clicks along with the song and with takes, on the beats `takeBeats` in `project.ts` gives. A take recorded with it on remembers where its bars fell (`click`). Recordings and WAV files never have the clicks.
- When a take ends, loops stop and the rest rings out, for 10 seconds at most (`Deck.ringOut`). Playback and WAV export both use it.
- Everything must fit a 1040 x 680 window.
- Text in the app is plain and short, in sentence case, and says what to do when something goes wrong.

## Careful

- Keyboard lights: never send a command that is known to save anything on a keyboard, not even to put its own lighting back. That storage wears out, and the owner wants none of it. Send nothing to a device that hasn't been identified.
- None of the light routes has been tried on real hardware yet. The OpenRGB route was tested with the real OpenRGB program, 0.9 and 1.1, and its built-in pretend keyboards: `"DebugDevices": {"devices": [{"type": "keyboard", "keyboard": true}]}` in `OpenRGB.json`. The Wooting route sends the same bytes as Wooting's own SDK, and the Vial and Keychron ones ran against the lighting code of the real firmware, built as a program. The others were only checked against their documentation and stand-ins.
- Many keyboards in OpenRGB have no live mode, and its "custom mode" request then picks one that saves every change. So only a keyboard with a `Direct` mode that has a colour per light and isn't marked as saving is used, and `check_mode` makes sure it stays in that mode. Up to 0.15.0 nothing checked this. A few save in `Direct` too, though nothing marks them: `SAVES_ANYWAY` lists them, from reading OpenRGB's code for every keyboard, 0.9 to December 2026. Look again when OpenRGB adds keyboards.
- Vial and Keychron keep lighting in memory until told to save. Never send the save commands: 0x09, or 0xA8 0x02 on a Keychron. Their own lighting is read first and put back at the end, so a keyboard whose lights are off is left alone.
- A light route is given up after three errors in a minute only if it's `fragile`, meaning straight over USB, where the lights may have made the keyboard restart, or when someone picked another mode in OpenRGB. Lighting apps come and go, so those are always tried again.
- The Attack Shark X68 HE was considered and dropped: it can't light single keys live.
- The Mchose Ace 68 Air-II was tried and dropped before any release: the owner didn't want the risk. Its live lights worked, but the keyboard stayed dark after them.
- The page runs under the content security policy in `tauri.conf.json`. The stem splitter needs `wasm-unsafe-eval` and blob workers.
- Stems must add up to the song they came from, at the same loudness. Their peaks can go over 1, which a WAV file can't hold, so the file is stored quieter and `gain` on the source makes up for it when it's loaded. Never even out a stem by itself. Until 0.14.1 they were; `stems/mend.ts` finds those when a project opens and puts them right.
- Audio of removed songs and stems is deleted only when undo can't bring it back: when a project opens or closes (`app.tidy`).
- Before the app closes, call `app.leave()`. It says which projects could not be saved.
- `scrollIntoView` can drag the whole app sideways. Scroll the row itself.
