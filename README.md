# Two-Op FM Keys

A touchscreen synth in a single web page: a two-operator FM synth running in an AudioWorklet,
played from a fullscreen multitouch keyboard, with a piano roll that records and edits each
note's own pitch bend and modulation.

## Features

- **Keyboard layouts:** piano rows with raised black keys (rows can optionally start on white
  keys), an isomorphic grid, and hex (Wicki–Hayden, Harmonic table and Jankó presets, in rows
  or columns). Rows, columns and column/row strides are adjustable.
- **Per-finger expression:** sliding sideways can retrigger, step legato, glide (holding each
  key's pitch over its middle) or glide continuously, and notes can start in tune wherever
  the finger lands. Sliding up and down is each finger's own mod wheel, measured from the
  touch point or the bottom of the key, per row or across the whole keyboard.
- **Synth:** a modulator with self-feedback into a carrier, OPL-style waveforms, an envelope
  per operator, velocity and key scaling, an LFO (five shapes, delay, key sync) and routing of
  the slide to index, vibrato, pitch, feedback, level and LFO rate. There are presets, an
  algorithmic reverb and a peak limiter.
- **Arpeggiator:** up, down, up-down, random and as-played patterns, octaves, gate, swing and
  latch, locked to the song tempo and grid.
- **Piano roll:** two-finger pan and pinch zoom (time and pitch separately), one-finger
  scrolling on the ruler and keys, and double-tap to fit. Draw, Select and Bend tools. Lanes
  edit velocity, per-note bend (±2 or ±12 semitones) and per-note mod. Recording from the touch
  keyboard or computer keyboard keeps each finger's glides and slides as that note's curves.
  Also: loops of 1–16 bars, snap and quantize, undo/redo, a metronome, and autosave to the
  browser.
- **Battery:** drawing happens only when something changes, the playhead is a compositor
  animation, the reverb sleeps once its tail dies, and audio suspends after 30 s of quiet.

## Build and run

```sh
python3 build.py                      # writes dist/
python3 -m http.server -d dist 8000   # then open http://localhost:8000/
```

`build.py` inlines the engine, presets and piano roll into `src/app.html` to make
`dist/index.html`, a self-contained page. It also writes `dist/fm2op-worklet.js`, which the page
loads as its AudioWorklet module when a blob URL isn't allowed. If neither loads, the page falls
back to a data URL and then to a ScriptProcessorNode running the same engine.
`dist/preview.html` wraps the page in a minimal document for local testing.

## Source

| File | What it is |
|---|---|
| `src/engine.js` | `FM2OpEngine`: voices, LFO, arpeggiator, sequencer, reverb and limiter. Runs unchanged in the worklet and in the ScriptProcessor fallback. |
| `src/processor.js` | The `AudioWorkletProcessor` wrapper around the engine. |
| `src/presets.js` | Default patch, modulation defaults and presets. |
| `src/app.html` | The page: keyboard layouts and gestures, controls panel, audio setup. |
| `src/roll.js` | The piano roll editor. |

The page talks to the engine with small messages, batched into one array per main-thread task:

- **Patch and notes:** `p` sets parameters. `on`, `off`, `b` (bend), `x` (slide) and `n`
  (legato) act on one note by id.
- **Arpeggiator:** `arp` sets it up.
- **Sequencer:** `seq`, `play`, `stop`, `tempo` and `metro`. Sequencer notes carry bend and slide
  curves, sampled per 128-sample block for each sounding voice.
- **From the engine:** `a1` and `a0` mark arpeggiator and sequencer notes starting and ending,
  `pos` reports the song position and `v` the voice count.

## Tests

```sh
node test/engine_test.js        # offline engine checks (Node only)
pip install playwright && playwright install chromium
python3 build.py
python3 test/ui_test.py         # keyboard: layouts, gestures, glides, arpeggiator, fallbacks
python3 test/roll_test.py       # piano roll: editing, navigation, lanes, recording, layouts
python3 test/touch_test.py      # multi-finger input when the browser reports only some fingers
python3 test/perf_test.py       # idle behaviour, exact repaints, audio sleep, batching
python3 test/perf_probe.py 4    # main-thread cost per scenario at 4x CPU throttle (a report, not a test)
```

The browser tests drive headless Chromium with simulated multitouch. Screenshots go to
`test/shots/`. `test/fonts_route.py` serves the page's web fonts from local stand-ins so the tests
run offline.

## License

GNU General Public License v3.0. See [LICENSE](LICENSE).
