# Two-Op FM Keys

A two-operator FM synth played from a multitouch keyboard, with an arpeggiator and a piano roll
that records and edits each note's own pitch bend and modulation. Written in Rust with
[egui](https://github.com/emilk/egui)/eframe, it runs as a desktop app (Linux, Windows, macOS)
and in the browser (WebAssembly).

## Features

- **Keyboard layouts:** piano rows with raised black keys (rows can optionally start on white
  keys), an isomorphic grid, and hex (Wicki–Hayden, Harmonic table and Jankó presets, in rows
  or columns). Rows, columns and column/row strides are adjustable.
- **Per-finger expression:** sliding sideways can retrigger, step legato, glide (holding each
  key's pitch over its middle) or glide continuously, and notes can start in tune wherever
  the finger lands. Sliding up and down is each finger's own mod wheel, measured from the
  touch point or the bottom of the key, per row or across the whole keyboard. A mouse plays
  as one finger, and the computer keyboard's Z and Q letter rows play two octaves.
- **Synth:** a modulator with self-feedback into a carrier, OPL-style waveforms, an envelope
  per operator, velocity and key scaling, an LFO (five shapes, delay, key sync) and routing of
  the slide to index, vibrato, pitch, feedback, level and LFO rate. There are presets, an
  algorithmic reverb and a peak limiter.
- **Arpeggiator:** up, down, up-down, random and as-played patterns, octaves, gate, swing and
  latch, locked to the song tempo and grid.
- **Piano roll:** two-finger pan and pinch zoom (time and pitch separately), one-finger
  scrolling on the ruler and keys, double-tap to fit, and wheel scrolling (Ctrl+wheel zooms
  time, Alt+wheel zooms pitch). Draw, Select and Bend tools. Lanes edit velocity, per-note bend
  (±2 or ±12 semitones) and per-note mod. Recording from the touch keyboard or computer
  keyboard keeps each finger's glides and slides as that note's curves. Also: loops of 1–16
  bars, snap and quantize, undo/redo, a metronome, keyboard shortcuts (Space, arrows, Delete,
  Ctrl+Z/Y/A) and autosave.
- **Battery:** the UI repaints only when something changes, and audio stops after 30 s of quiet
  until the next touch or key.

## Desktop

```sh
cargo run --release
```

On Linux the build needs the ALSA development headers (`libasound2-dev` on Debian/Ubuntu,
`alsa-lib-devel` on Fedora). Settings and the pattern are saved in the platform's app-data
folder.

## Web

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130   # the wasm-bindgen version in Cargo.lock
./scripts/build-web.sh                             # writes dist/
python3 -m http.server -d dist 8080                # then open http://localhost:8080/
```

`dist/` is a static site: `index.html`, the wasm module and its JavaScript glue. Browsers only
allow audio after a press, so the page opens on a "Start audio" card; the desktop app starts
its audio straight away.

The published version is at <https://madadog.github.io/soundboard/>. Every push to `main`
rebuilds it: `.github/workflows/pages.yml` runs the build script and pushes `dist/` to the
`gh-pages` branch, which GitHub Pages serves. Settings and the pattern are saved in the browser's local storage, under
the same key and format as the earlier JavaScript version, so its saved work carries over.

## Source

| File | What it is |
|---|---|
| `src/engine.rs` | The synth engine: voices, LFO, arpeggiator, sequencer, reverb and limiter. Tests in `src/engine/tests.rs`. |
| `src/presets.rs` | Parameters, the default patch, modulation defaults and presets. |
| `src/audio.rs` | Audio output: a [cpal](https://github.com/RustAudio/cpal) stream on desktop, a Web Audio ScriptProcessorNode in the browser. The engine runs in the audio callback. |
| `src/state.rs` | Settings, the song and the saved-state format, with loading that checks every value. |
| `src/app.rs` | The app shell: window layout, input routing, start card, floating buttons, toasts and saving. |
| `src/keyboard.rs` | Keyboard layouts, drawing and playing with fingers, mouse and computer keys. |
| `src/panel.rs` | The controls panel: screen with oscilloscope, and the Sound, Mod, Arp and Keys pages. |
| `src/roll.rs` | The piano roll editor, transport and recording. |
| `src/widgets.rs`, `src/theme.rs` | Drawn controls and icons; colours (light and dark follow the system) and fonts. |
| `src/platform.rs` | Browser hooks egui doesn't cover: telling fingers from the mouse, starting audio and full screen inside a press, keeping the screen on. |
| `web/index.html` | The web page that hosts the canvas. |
| `legacy/` | The earlier single-page JavaScript version and its browser tests, kept for reference (`python3 legacy/build.py` builds it into `legacy/dist/`). |

The UI talks to the engine through a channel: each frame's messages (parameters, notes on and
off, bend, slide, legato, arpeggiator, sequencer and transport) go over as one batch, with
repeated bend or slide updates for a note collapsed to the latest. The engine sends back
arpeggiator and sequencer notes starting and ending, the song position and the voice count.

## Tests

```sh
cargo test --release
```

The engine tests render audio offline and check presets, the LFO, bends and legato, the
arpeggiator and sequencer timing, the metronome, the reverb's sleep and cost, and the limiter.
Other tests cover keyboard geometry and pitch, saved-state loading, and the piano roll's curve
recording and editing.

## Fonts

The UI uses [Archivo](https://github.com/Omnibus-Type/Archivo) and
[Share Tech Mono](https://fonts.google.com/specimen/Share+Tech+Mono), both under the SIL Open
Font License (`assets/fonts/OFL-*.txt`). Archivo is included as three static instances cut from
the variable font.

## License

GNU General Public License v3.0. See [LICENSE](LICENSE).
