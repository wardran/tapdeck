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
2. **Chop (F2).** Press Play and check the numbered lines match the beat. Turn on the metronome (T) to hear whether they do: it clicks on the lines while something plays, and follows when you change them. If they're off, set the tempo and offset under Timing, or put the playhead on the first beat and choose Start bar 1 at the playhead. If the tempo changes later in the song, add a timing point there. The speed buttons slow the song down without changing its pitch. Pick how finely to split each beat, from 1/1 to 1/16, then click the waveform to cut. Cuts snap to the lines. You can also press C along with the song. Right-click a cut to remove it, or drag it to move it. Drag across clips to select several, then delete or join them. Hold Alt to ignore the grid. Pick a clip to give it a fade in and a fade out, with the sliders or by dragging the round handles on the waveform. Split into stems takes the song apart, and any mix of the parts can become a new stem that stays lined up with the song. It works on the track you picked. Every audio is a track under one timeline, with Mute and Solo, which only change what you hear in Chop. Mute turns a track off and on. Solo plays only that one, or several if you hold Ctrl. Add more with the A key or by dropping files. Click a track's name and press Delete to remove it, or right-click it to rename it and more.
3. **Map (F3).** Put clips on keys. Pick one and press a key, drag it over, or let Tapdeck place them all. A key can hold several clips that play in turn.
4. **Lights (F4).** Choose an effect and colours for each key, or draw your own frame by frame. Drag across keys to give them all the same light, or copy the light of one key and paste it onto others, on any chain.
5. **Perform (F5).** Play. Record takes, watch them back, and save them as WAV files. A take keeps its clips when you move keys around later. Turn on Metronome to hear the beat while you play, and along with the song and your takes. It isn't recorded, and a take starts with your first key, so count yourself in for as long as you like.

**Chains** work like the round buttons on a launchpad: keys 1 to 8 swap every other key to a new set of clips. You can turn this off in Map to play clips on 1 to 8 too. Any other key can change chain as well: pick it in Map and set Go to chain. It plays its clip first, if it has one. Keys 1 to 8 reach the first eight chains. Add more with + in Map, up to 32, and lead keys to them.

**Cut groups** decide what stops what. Keys in the same group silence each other, so song clips follow on cleanly. Set drums to None so they ring over everything.

## Light up your real keyboard

Turn on **Light up my real keyboard** in Settings. Every light on screen then shows on the keys, about 30 times a second. Resting keys share one soft light, so colour always means something is playing.

Pick your keyboard in the list, or leave it on Find it for me.

| Keyboard | What it needs |
| --- | --- |
| Redragon K617 Fizz, K631 Pro, KS82-B | Nothing extra. Close the Redragon software first. Some editions don't offer live lighting over USB; Settings tells you if yours is one |
| Wooting One, Two, 60HE, 80HE | Nothing extra. A One or Two from the first years may need newer firmware, from Wootility |
| Keychron or Lemokey with QMK and coloured lights | Its cable, and firmware that has per-key lighting. Keychron Launcher updates it. These can't dim single keys, so resting keys are white |
| Any keyboard with [Vial](https://get.vial.today) and a light under each key | Its cable |
| Any keyboard that works with Windows Dynamic Lighting | Nothing extra. Uses the open USB lighting standard, so it works on Mac and Linux too |
| Razer | Razer Synapse open, with Chroma Connect on |
| SteelSeries | SteelSeries GG open |
| Logitech, Corsair, HyperX, ASUS and anything else [OpenRGB](https://openrgb.org) can light | OpenRGB open, with its server started on the SDK Server tab. The keyboard needs a mode called Direct there. Without one it would save every change, which wears it out, so Tapdeck leaves it alone. So it does with the Skyloong GK104 Pro, the Mountain Everest 60 and Lenovo Legion 7 laptops of generation 7 to 9, whose Direct saves too |

When you turn the switch off or close Tapdeck, the keyboard gets its own lighting back. With OpenRGB or a Redragon it is left on an even light: a Redragon shows its own again once it has been unplugged, because Tapdeck never writes to its storage. If Tapdeck is ever cut off and the lights stay frozen, unplug the keyboard for a moment.

The Redragon protocol was worked out by owners, not published by Redragon, so this comes without any promise from them. One owner reports that live lighting can make some of these keyboards restart. If yours drops out three times in a minute, Tapdeck switches the lights off by itself, and they stay off until you turn them on again.

On Linux, your user needs permission to reach the keyboard. Save this line as `/etc/udev/rules.d/70-k617.rules`, then unplug the keyboard and plug it back in:

```
KERNEL=="hidraw*", ATTRS{idVendor}=="258a", ATTRS{idProduct}=="0049", TAG+="uaccess"
```

For another keyboard that is lit straight over USB, put in its own two numbers, which `lsusb` shows.

## How the code is laid out

| Where | What |
| --- | --- |
| `src/pages` | One file per page |
| `src/components` | The keyboard, waveform and other shared parts |
| `src/lib/audio.ts` | Playing clips, loops and cut groups; rendering WAV files |
| `src/lib/analysis.ts` | Finding the tempo and bars, colouring clips by sound |
| `src-tauri/src/updates.rs` | Finding, checking and installing new versions |
| `src/components/Tracks.svelte` | The tracks in Chop: every audio in a lane, with Mute and Solo |
| `src/lib/view.svelte.ts`, `paint.ts` | Which stretch of time a waveform shows and how it follows the playhead; drawing it |
| `src/lib/grid.ts` | The beat grid: timing points, snapping, naming clips by place |
| `src/lib/stems/net.ts`, `net.worker.ts` | Taking a song apart with the SCNet model, on this computer |
| `src/lib/stems/split.ts` | The quick, rougher way, without a model |
| `public/stems/scnet.bin` | The model: SCNet's published weights as ONNX, stored in half precision |
| `src/lib/stretch.ts` | Slowing a song down without changing its pitch |
| `src/lib/lights.ts` | Light effects. Add one by extending `EffectId`, `EFFECTS`, `LIFE` and `sample` |
| `src/lib/player.svelte.ts` | Key presses, recording and playing takes |
| `src/lib/metronome.svelte.ts` | The click to play to, alone or along with a take |
| `src/lib/state.svelte.ts` | The open project, undo and saving |
| `src/lib/keylights.svelte.ts` | Turning the lights on screen into colours for real keys |
| `src-tauri/src/keylights` | Sending them, one file per kind of keyboard. Add one by implementing `Board` and listing it in `finder` |
| `src-tauri/src/lib.rs` | Reading and writing files |

A `.tapdeck` file is a zip with `project.json` and the audio. It includes the song itself, so only share ones you have the right to share.

## Thanks

The Redragon lighting follows protocol notes from four MIT-licensed projects: [redragon-ks82b-rgb](https://github.com/Saka-CS/redragon-ks82b-rgb), [fizz-rgb-windows](https://github.com/armup31/fizz-rgb-windows), [fizz-lighting](https://github.com/irm-synth/fizz-lighting) and [redragon-k617](https://github.com/yourpwnguy/redragon-k617).

The Wooting lighting follows [Wooting's own SDK](https://github.com/WootingKb/wooting-rgb-sdk). The lighting for Vial and Keychron follows their open firmware, [vial-qmk](https://github.com/vial-kb/vial-qmk) and [Keychron's QMK](https://github.com/Keychron/qmk_firmware). None of their code is in Tapdeck.

Stems are separated by [SCNet](https://github.com/starrytong/SCNet) (MIT, code and weights), from the weights published in [Music-Source-Separation-Training](https://github.com/ZFTurbo/Music-Source-Separation-Training) (MIT) and converted with a script from [@audio/neural-separate](https://github.com/audiojs/neural) (MIT). It runs on [ONNX Runtime](https://github.com/microsoft/onnxruntime) (MIT).

Everything else Tapdeck is built with, and all the licences, are in [public/licences.txt](public/licences.txt). The app shows them in Settings.

## Licence

Tapdeck is open source under the [MIT licence](LICENSE): use it, change it and share it, as long as the licence and the name in it stay with it. The parts by other people keep their own licences, listed in [public/licences.txt](public/licences.txt).
