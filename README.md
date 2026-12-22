# Tapdeck

A launchpad for your computer keyboard. Load a song, cut it into clips, put the clips on keys, and play it with lights.

## Run it

You need [Node.js](https://nodejs.org) 22 or newer, [Rust](https://rustup.rs), and the system parts Tauri lists for your computer at <https://v2.tauri.app/start/prerequisites/>. On Windows that is the Microsoft C++ Build Tools. On a Mac it is the Xcode Command Line Tools. On Linux, also install `libudev-dev`.

```
npm install
npm run tauri dev
```

The first run compiles for a few minutes. Later runs start in seconds.

To make an installer:

```
npm run tauri build
```

It ends up in `src-tauri/target/release/bundle`. You can only build for the system you are on. To get Windows, Mac and Linux installers without setting anything up, push this folder to GitHub and run **Build installers** from the Actions tab.

The installers are not signed, so Windows and macOS warn about an unknown developer the first time you open the app.

## Make a cover

1. **Library (F1).** Drop a song in. Tapdeck works out the tempo and where the bars start.
2. **Chop (F2).** Press Play and check the numbered lines match the beat. If not, use ÷2, ×2 or Tap for the tempo, and Move the grid for the timing. Pick how finely to split each beat, from 1/1 to 1/16, then click the waveform to cut. Cuts snap to the lines. You can also press C along with the song. Right-click a cut to remove it, or drag it to move it. Hold Alt to ignore the grid.
3. **Map (F3).** Put clips on keys. Pick one and press a key, drag it over, or let Tapdeck place them all. A key can hold several clips that play in turn.
4. **Lights (F4).** Choose an effect and colours for each key, or draw your own frame by frame.
5. **Perform (F5).** Play. Record takes, watch them back, and save them as WAV files.

**Chains** work like the round buttons on a launchpad: keys 1 to 8 swap every other key to a new set of clips. You can turn this off in Map to play clips on 1 to 8 too.

**Cut groups** decide what stops what. Keys in the same group silence each other, so song clips follow on cleanly. Set drums to None so they ring over everything.

## Light up your real keyboard

Turn on **Light up my real keyboard** in Settings. Every light on screen then shows on the keys, about 30 times a second. Resting keys share one soft light, so colour always means something is playing.

- **Redragon K617 Fizz.** Works directly over USB. Close the Redragon software first, because only one app can hold the lights. Some K617s don't offer live lighting over USB; Settings tells you if yours is one.
- **Other RGB keyboards.** Install [OpenRGB](https://openrgb.org), check that it can light your keyboard, and start its server on the SDK Server tab.

When you turn the switch off or close Tapdeck, a K617 gets its own lighting back. If Tapdeck is ever cut off and the lights stay frozen, open and close it once, or unplug the keyboard for a moment.

The K617's protocol was worked out by owners, not published by Redragon, so this comes without any promise from them. One owner reports that live lighting can make some K617s restart. If yours drops out three times in a minute, Tapdeck switches the lights off by itself.

On Linux, your user needs permission to reach a K617. Save this line as `/etc/udev/rules.d/70-k617.rules`, then unplug the keyboard and plug it back in:

```
KERNEL=="hidraw*", ATTRS{idVendor}=="258a", ATTRS{idProduct}=="0049", TAG+="uaccess"
```

## How the code is laid out

| Where | What |
| --- | --- |
| `src/pages` | One file per page |
| `src/components` | The keyboard, waveform and other shared parts |
| `src/lib/audio.ts` | Playing clips, loops and cut groups; rendering WAV files |
| `src/lib/analysis.ts` | Finding the tempo and bars, colouring clips by sound |
| `src/lib/grid.ts` | The beat grid: snapping, line colours, naming clips by place |
| `src/lib/lights.ts` | Light effects. Add one by extending `EffectId`, `EFFECTS`, `LIFE` and `sample` |
| `src/lib/player.svelte.ts` | Key presses, recording and playing takes |
| `src/lib/state.svelte.ts` | The open project, undo and saving |
| `src/lib/keylights.svelte.ts` | Turning the lights on screen into colours for real keys |
| `src-tauri/src/keylights` | Sending them: `k617.rs` over USB, `openrgb.rs` through OpenRGB. Add a keyboard by implementing `Board` |
| `src-tauri/src/lib.rs` | Reading and writing files |

A `.tapdeck` file is a zip with `project.json` and the audio. It includes the song itself, so only share ones you have the right to share.

## Thanks

The K617 lighting follows protocol notes from three MIT-licensed projects: [fizz-rgb-windows](https://github.com/armup31/fizz-rgb-windows), [fizz-lighting](https://github.com/irm-synth/fizz-lighting) and [redragon-k617](https://github.com/yourpwnguy/redragon-k617).
