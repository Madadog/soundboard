# Two-Op FM Keys

A synth played from a multitouch keyboard (a two-operator FM synth or a wavetable synth), with an
arpeggiator and a piano roll that records and edits each note's own pitch bend and modulation. Written in Rust with
[egui](https://github.com/emilk/egui)/eframe, it runs as a desktop app (Linux, Windows, macOS),
as an Android app and in the browser (WebAssembly).

## Features

- **Keyboard layouts:** piano rows with raised black keys (rows can optionally start on white
  keys), an isomorphic grid, and hex (Wicki–Hayden, Harmonic table and Jankó presets, in rows
  or columns). Rows, columns and column/row strides are adjustable.
- **Per-finger expression:** sliding sideways can retrigger, step legato, glide (holding each
  key's pitch over its middle) or glide continuously, and notes can start in tune wherever
  the finger lands. Sliding up and down is each finger's own mod wheel, measured from the
  touch point or the bottom of the key, per row or across the whole keyboard. A mouse plays
  as one finger, and the computer keyboard's Z and Q letter rows play two octaves.
- **Synths:** pick one from the menu in the panel header; each keeps its own preset.
  - *Two-Op FM:* a modulator with self-feedback into a carrier, OPL-style waveforms, an
    envelope per operator, velocity and key scaling.
  - *Wavetable:* two oscillators reading band-limited (mipmapped) wavetables with cubic
    interpolation, each with a morph position and up to seven detuned unison copies spread in
    stereo ("super"), plus phase modulation from oscillator 2 into oscillator 1. Two multimode
    state-variable filters (low, band, high, notch) run in series or parallel, with a mod
    envelope for cutoff and wavetable position.
  - Both have an LFO (five shapes, delay, key sync) and route the finger slide and LFO to their
    own destinations. There are presets for each, an algorithmic reverb and a peak limiter.
- **Parts A and B:** two sounds at once, each with its own synth, preset and level. The A/B
  strip under the panel header picks the part the controls edit; its badge is lit while the
  part sounds. The Parts section at the top of the Sound page sets how they share the keyboard:
  *Single* (only the edited part plays), *Layer* (every note plays both), or a split by *Key*
  (a split note), by *Row* (lower rows play A, upper rows B) or by *Column* (left A, right B),
  with a swap toggle. Keys on B's side of a split are tinted in B's colour, and sounding notes
  glow in their part's colour. Volume, reverb and tuning are shared. Notes in the roll remember
  the part they were recorded or drawn with, which Row and Column splits play them on; the
  other modes route them as they would a key. The roll shows notes that play B in B's colour.
- **Arpeggiator:** up, down, up-down, random and as-played patterns, octaves, gate, swing and
  latch, locked to the song tempo and grid.
- **Piano roll:** two-finger pan and pinch zoom (time and pitch separately), one-finger
  scrolling on the ruler and keys, double-tap to fit, and wheel scrolling (Ctrl+wheel zooms
  time, Alt+wheel zooms pitch). Draw, Select and Bend tools. Lanes edit velocity, per-note bend
  (±2 or ±12 semitones) and per-note mod. Recording from the touch keyboard or computer
  keyboard keeps each finger's glides and slides as that note's curves. Also: loops of 1–16
  bars, snap and quantize, undo/redo, a metronome, keyboard shortcuts (Space, arrows, Delete,
  Ctrl+Z/Y/A) and autosave. Placing a note, pressing one or dragging it to a new pitch plays
  it. The lane folds away to a small button over the piano keys in the bottom-left corner.
- **MIDI files:** the roll's MIDI menu exports the pattern as an MPE file (a channel per note,
  ±48-semitone bends, CC74 for the slide) and imports standard or MPE files, keeping the tempo,
  bends and the slide (CC74, or the mod wheel). Imports are cut to 16 bars.
- **Battery:** the UI repaints only when something changes, and audio stops after 30 s of quiet
  until the next touch or key.

## Desktop

```sh
cargo run --release
```

On Linux the build needs the ALSA development headers (`libasound2-dev` on Debian/Ubuntu,
`alsa-lib-devel` on Fedora). Settings and the pattern are saved in the platform's app-data
folder.

## Android

```sh
sdkmanager "platforms;android-36" "build-tools;36.1.0" "ndk;29.0.14206865"
rustup target add aarch64-linux-android x86_64-linux-android
ANDROID_HOME=/path/to/sdk ./scripts/build-android.sh   # writes target/android/two-op-fm-keys.apk
adb install -r target/android/two-op-fm-keys.apk
```

The build needs no Gradle: the script builds the native library (`crates/android`) for each ABI
with the NDK, compiles the small Java activity in `android/src` to dex, and packs it with the
manifest and icon using the SDK's build-tools. It needs a JDK for `javac` and `keytool`. `ABIS`
picks the ABIs (default `arm64-v8a x86_64`). The APK is signed with `~/.android/debug.keystore`,
made if missing; set `KEYSTORE`, `KEYSTORE_PASS` and `KEY_ALIAS` to sign with your own key. An
installed copy only updates from an APK signed with the same key.

The app runs full screen (a swipe from an edge shows the system bars for a moment) and plays
through AAudio in low-latency mode. MIDI files are saved and opened with the system's document
picker. Requires Android 8.0 or newer.

## Web

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130   # the wasm-bindgen version in Cargo.lock
./scripts/build-web.sh                             # writes dist/
python3 -m http.server -d dist 8080                # then open http://localhost:8080/
```

`dist/` is a static site: `index.html`, the app's wasm module and its JavaScript glue, and the
synth engine as a second, small wasm module with the AudioWorklet script that runs it. Their
file names carry a content hash, so browsers never mix an old engine with a new app. Browsers only
allow audio after a press, so the page opens on a "Start audio" card; the desktop app starts
its audio straight away.

The published version is at <https://madadog.github.io/soundboard/>. Every push to `main`
rebuilds it: `.github/workflows/pages.yml` runs the build script and pushes `dist/` to the
`gh-pages` branch, which GitHub Pages serves. Settings and the pattern are saved in the browser's local storage, under
the same key and format as the earlier JavaScript version, so its saved work carries over.

## Source

| File | What it is |
|---|---|
| `crates/synth/src/engine.rs` | The synth engine: voices, LFO, arpeggiator, sequencer, reverb and limiter. The wavetable voice is in `engine/wt.rs`; tests in `engine/tests.rs`. |
| `crates/synth/src/wavetable.rs` | The wavetables: drawn shapes, FFT band-limiting into one copy per octave, and cubic reads. |
| `crates/synth/src/presets.rs` | Parameters, the default patches, modulation defaults and presets for both synths. |
| `crates/synth/src/host.rs`, `codec.rs` | The engine's host loop (messages in, audio and events out) and the byte format messages cross to the AudioWorklet in. |
| `crates/worklet/` | The engine built as a plain wasm module with no imports, for the AudioWorklet; `web/worklet.js` is the processor that runs it. |
| `src/audio.rs`, `src/audio_web.rs` | Audio output: a [cpal](https://github.com/RustAudio/cpal) stream on desktop; in the browser an AudioWorklet, falling back to a ScriptProcessorNode where worklets are missing. |
| `src/midi.rs`, `src/files.rs` | MIDI file export and import; save and open dialogs (native dialogs on desktop, downloads and a file picker on the web). |
| `src/state.rs` | Settings, the song and the saved-state format, with loading that checks every value. |
| `src/app.rs` | The app shell: window layout, input routing, start card, floating buttons, toasts and saving. |
| `src/keyboard.rs` | Keyboard layouts, drawing and playing with fingers, mouse and computer keys. |
| `src/panel.rs` | The controls panel: screen with oscilloscope, and the Sound, Mod, Arp and Keys pages. |
| `src/roll.rs` | The piano roll editor, transport and recording. |
| `src/widgets.rs`, `src/theme.rs` | Drawn controls and icons; colours (light and dark follow the system) and fonts. |
| `src/platform.rs` | Browser hooks egui doesn't cover: telling fingers from the mouse, starting audio and full screen inside a press, keeping the screen on. |
| `src/lib.rs`, `src/main.rs` | The app as a library, and the desktop and web entry points. |
| `src/android.rs`, `src/audio_android.rs` | Android: starting inside the activity, keeping the screen on, the document pickers (through JNI), and the AAudio output. |
| `crates/android/`, `android/` | The Android app's native library, and its manifest, icon and Java activity (`MainActivity`: full screen and the document pickers). |
| `web/index.html` | The web page that hosts the canvas. |
| `legacy/` | The earlier single-page JavaScript version and its browser tests, kept for reference (`python3 legacy/build.py` builds it into `legacy/dist/`). |

The UI talks to the engine through a channel (on the web, the AudioWorklet's message port, with
batches encoded as bytes): each frame's messages (parameters, notes on and
off, bend, slide, legato, arpeggiator, sequencer and transport) go over as one batch, with
repeated bend or slide updates for a note collapsed to the latest. The engine sends back
arpeggiator and sequencer notes starting and ending, the song position and the voice count.

## Tests

```sh
cargo test --release --workspace
```

The engine tests render audio offline and check presets, the LFO, bends and legato, the
arpeggiator and sequencer timing, the metronome, the reverb's sleep and cost, the limiter, the
wavetable synth's filters, stereo unison and band-limiting, and the two parts (separate
patches, layering, and parts kept through the arpeggiator and sequencer). Other tests cover the
wavetables, the message codec, keyboard geometry and pitch, saved-state loading, MIDI round
trips and imports, the piano roll's curve recording and editing, older saves loading as part A, and split routing.

## Fonts

The UI uses [Archivo](https://github.com/Omnibus-Type/Archivo) and
[Share Tech Mono](https://fonts.google.com/specimen/Share+Tech+Mono), both under the SIL Open
Font License (`assets/fonts/OFL-*.txt`). Archivo is included as three static instances cut from
the variable font.

## License

GNU General Public License v3.0. See [LICENSE](LICENSE).
