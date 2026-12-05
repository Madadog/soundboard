// Offline checks of the engine: presets, modulation, bend/legato, arpeggiator timing.
const fs = require('fs');
const path = require('path');
const src = fs.readFileSync(path.join(__dirname, '../src/engine.js'), 'utf8');
const pre = fs.readFileSync(path.join(__dirname, '../src/presets.js'), 'utf8');
const FM2OpEngine = new Function(src + '\nreturn FM2OpEngine;')();
const { SYNTH_DEFAULT, SYNTH_PRESETS, MOD_DEFAULT } = new Function(pre + '\nreturn {SYNTH_DEFAULT, SYNTH_PRESETS, MOD_DEFAULT};')();

const SR = 48000;
let failures = 0;
const check = (name, ok, detail) => { if (!ok) failures++; console.log((ok ? 'PASS ' : 'FAIL ') + name + (detail ? '  [' + detail + ']' : '')); };
const patch = (p) => Object.assign({}, SYNTH_DEFAULT, MOD_DEFAULT, p);

function run(p, notes, holdS, tailS, slide) {
  const e = new FM2OpEngine(SR, 16);
  e.handle({ t: 'p', p: patch(p) });
  let id = 1;
  for (const n of notes) e.handle({ t: 'on', id: id++, n, v: 0.9 });
  const L = new Float32Array(128), R = new Float32Array(128);
  let peak = 0, nan = false, sum = 0, cnt = 0;
  const hold = Math.ceil((holdS * SR) / 128), tail = Math.ceil((tailS * SR) / 128);
  for (let b = 0; b < hold + tail; b++) {
    if (b === hold) for (let i = 1; i < id; i++) e.handle({ t: 'off', id: i });
    if (slide && b % 20 === 0 && b < hold) e.handle({ t: 'x', id: 1, e: Math.sin(b / 30) });
    e.render(L, R, 128);
    for (let i = 0; i < 128; i++) { const x = L[i]; if (!Number.isFinite(x)) nan = true; peak = Math.max(peak, Math.abs(x)); sum += x * x; cnt++; }
  }
  return { peak, rms: Math.sqrt(sum / cnt), nan, active: e.activeCount() };
}

for (const [name, p] of Object.entries(SYNTH_PRESETS)) {
  const r = run(p, [48, 55, 60, 64], 1.2, 9, true);
  check(`preset ${name}: finite, frees voices, peak ${r.peak.toFixed(2)}`, !r.nan && r.active === 0 && r.peak > 0.05 && r.peak <= 1.0001);
}

// Every LFO shape and every slide destination at full depth stays finite and bounded.
for (let w = 0; w < 5; w++) {
  const r = run({ lWave: w, lRate: 12, lPitch: 100, lIndex: 1, lAmp: 1, sIndex: 2, sVib: 100, sPitch: 12, sFb: 1, sAmp: 1, sRate: 2, lDelay: 0.3 }, [60, 67], 1, 2, true);
  check(`LFO shape ${w} + all slide routes`, !r.nan && r.active === 0 && r.peak <= 1.0001, `peak ${r.peak.toFixed(2)}`);
}

// ---------- pitch: bend, legato, slide ----------
// Frequency of the left channel by rising zero crossings, after `warm` seconds.
function pitchOf(e, secs, warm = 0.05) {
  const L = new Float32Array(128), R = new Float32Array(128);
  for (let b = 0; b < Math.round((warm * SR) / 128); b++) e.render(L, R, 128);
  let prev = 0, t = 0, first = -1, last = -1, count = 0;
  for (let b = 0; b < Math.round((secs * SR) / 128); b++) {
    e.render(L, R, 128);
    for (let i = 0; i < 128; i++, t++) {
      const x = L[i];
      if (prev < 0 && x >= 0) {
        const tc = t - 1 + -prev / (x - prev);
        if (first < 0) first = tc; else { last = tc; count++; }
      }
      prev = x;
    }
  }
  return count ? (count * SR) / (last - first) : 0;
}
const pure = { mIndex: 0, mFb: 0, cWave: 0, cA: 0.002, cS: 1, cD: 1, rev: 0, sIndex: 0, sPitch: 0, sVib: 0, lPitch: 0 };
const near = (f, want, tol = 0.005) => Math.abs(f / want - 1) < tol;
{
  const e = new FM2OpEngine(SR, 16);
  e.handle({ t: 'p', p: patch(pure) });
  e.handle({ t: 'on', id: 1, n: 69, v: 0.9 });
  const f0 = pitchOf(e, 0.3);
  e.handle({ t: 'b', id: 1, b: 12 });
  const f1 = pitchOf(e, 0.3);
  e.handle({ t: 'b', id: 1, b: -2.5 });
  const f2 = pitchOf(e, 0.3);
  check('bend: per-voice pitch bend in semitones', near(f0, 440) && near(f1, 880) && near(f2, 440 * Math.pow(2, -2.5 / 12)),
    `${f0.toFixed(1)} Hz, +12 → ${f1.toFixed(1)} Hz, −2.5 → ${f2.toFixed(1)} Hz`);
}
{
  // Legato moves the note without restarting its envelope.
  const e = new FM2OpEngine(SR, 16);
  e.handle({ t: 'p', p: patch(pure) });
  e.handle({ t: 'on', id: 1, n: 60, v: 0.9 });
  pitchOf(e, 0.1);
  const v = e.voices.find((u) => u.active);
  const before = v.aL;
  e.handle({ t: 'n', id: 1, n: 67 });
  const L = new Float32Array(128), R = new Float32Array(128);
  e.render(L, R, 128);
  const after = v.aL;
  const f = pitchOf(e, 0.3);
  check('legato: pitch moves, envelope keeps going, still one voice', near(f, 440 * Math.pow(2, (67 - 69) / 12)) && before > 0.9 && after > 0.9 && e.activeCount() === 1,
    `${f.toFixed(1)} Hz, level ${before.toFixed(2)} → ${after.toFixed(2)}`);
}
{
  // Slide (expression) is per voice and clamped to ±1; with pitch routing it moves only that voice.
  const e = new FM2OpEngine(SR, 16);
  e.handle({ t: 'p', p: patch(Object.assign({}, pure, { sPitch: 12 })) });
  e.handle({ t: 'on', id: 1, n: 69, v: 0.9 });
  e.handle({ t: 'on', id: 2, n: 57, v: 0.9 });
  e.handle({ t: 'x', id: 1, e: 5 });
  const [a, b] = [1, 2].map((id) => e.voices.find((u) => u.active && u.id === id));
  check('slide: per voice, clamped to ±1', a.exT === 1 && b.exT === 0, `voice 1 ${a.exT}, voice 2 ${b.exT}`);
}

// ---------- arpeggiator ----------
// Run with an event log: emits are stamped with the start sample of the block they came from.
function logged(e) {
  const log = [];
  let at = 0;
  e.emit = (m) => log.push(Object.assign({ at }, m));
  const L = new Float32Array(128), R = new Float32Array(128);
  const run = (secs) => { for (let b = 0; b < Math.round((secs * SR) / 128); b++) { e.render(L, R, 128); at += 128; } };
  return { log, run, now: () => at };
}
{
  const e = new FM2OpEngine(SR, 16);
  e.handle({ t: 'p', p: patch({}) });
  e.handle({ t: 'arp', p: { on: 1, pat: 0, div: 4, oct: 1, gate: 0.5, swing: 0.5, latch: 0 } });
  const { log, run } = logged(e);
  e.handle({ t: 'on', id: 1, n: 60, v: 0.8 });
  e.handle({ t: 'on', id: 2, n: 64, v: 0.8 });
  run(1.0);
  const steps = log.filter((m) => m.t === 'a1');
  const step = (SR * 60) / 120 / 4; // 1/16 at 120 BPM
  const onGrid = steps.every((m, i) => Math.abs(m.at - i * step) < 128);
  const alt = steps.every((m, i) => m.n === (i % 2 ? 64 : 60));
  check('arp: 1/16 at 120 BPM steps every 6000 samples, up through the held notes', steps.length === 8 && onGrid && alt,
    `${steps.length} steps at ${steps.slice(0, 4).map((m) => m.at).join(', ')}…, notes ${steps.slice(0, 4).map((m) => m.n).join(' ')}…`);
  const offs = log.filter((m) => m.t === 'a0');
  check('arp: each step is released before the next starts', offs.length >= 7 && offs.every((m, i) => m.at < (i + 1) * step), `${offs.length} releases`);
}
{
  // Swing lengthens the first step of each pair.
  const e = new FM2OpEngine(SR, 16);
  e.handle({ t: 'p', p: patch({}) });
  e.handle({ t: 'arp', p: { on: 1, pat: 0, div: 4, oct: 1, gate: 0.5, swing: 0.66, latch: 0 } });
  const { log, run } = logged(e);
  e.handle({ t: 'on', id: 1, n: 60, v: 0.8 });
  run(0.6);
  const t = log.filter((m) => m.t === 'a1').map((m) => m.at);
  const long = t[1] - t[0], short = t[2] - t[1];
  check('arp: swing 66% makes long-short step pairs', Math.abs(long - 7920) < 130 && Math.abs(short - 4080) < 130, `${long} / ${short} samples`);
}
{
  // Latch keeps the arpeggio going after release; a new key after that replaces the chord.
  const e = new FM2OpEngine(SR, 16);
  e.handle({ t: 'p', p: patch({}) });
  e.handle({ t: 'arp', p: { on: 1, pat: 0, div: 4, oct: 1, gate: 0.5, swing: 0.5, latch: 1 } });
  const { log, run } = logged(e);
  e.handle({ t: 'on', id: 1, n: 60, v: 0.8 });
  e.handle({ t: 'on', id: 2, n: 67, v: 0.8 });
  run(0.2);
  e.handle({ t: 'off', id: 1 });
  e.handle({ t: 'off', id: 2 });
  const mark = log.length;
  run(0.5);
  const latched = log.slice(mark).filter((m) => m.t === 'a1').map((m) => m.n);
  e.handle({ t: 'on', id: 3, n: 72, v: 0.8 });
  const mark2 = log.length;
  run(0.5);
  const fresh = log.slice(mark2).filter((m) => m.t === 'a1').map((m) => m.n);
  check('arp latch: plays on after release, a new key replaces the chord',
    latched.length >= 3 && latched.includes(60) && latched.includes(67) && fresh.length >= 3 && fresh.every((n) => n === 72),
    `latched ${latched.join(' ')} | then ${fresh.join(' ')}`);
}

// ---------- sequencer ----------
const seqNote = (id, s, d, p, extra) => Object.assign({ id, s, d, p, v: 0.8, b: null, m: null }, extra || {});
{
  // Starts land in the block that contains them, across loop wraps; ends release on time.
  const e = new FM2OpEngine(SR, 16);
  e.handle({ t: 'p', p: patch({}) });
  e.handle({ t: 'tempo', bpm: 120 });
  const notes = [seqNote(1, 0, 0.5, 60), seqNote(2, 1, 0.5, 62), seqNote(3, 2.5, 0.5, 64), seqNote(4, 3.75, 0.25, 67)];
  e.handle({ t: 'seq', len: 4, notes });
  const { log, run } = logged(e);
  e.handle({ t: 'play', pos: 0 });
  run(3.9); // 4 beats = 2 s at 120 BPM: almost two loops
  const beat = SR / 2;
  const starts = log.filter((m) => m.t === 'a1');
  const want = [];
  for (let loop = 0; loop < 2; loop++) for (const n of notes) want.push(Math.round((loop * 4 + n.s) * beat));
  const got = starts.map((m) => m.at);
  const ok = got.length === 8 && got.every((t, i) => t <= want[i] && want[i] - t < 128) && starts.every((m, i) => m.nid === notes[i % 4].id);
  check('sequencer: notes start in the block they fall in, loop after loop', ok, `starts ${got.join(', ')}`);
  const first = starts[0], off = log.find((m) => m.t === 'a0' && m.id === first.id);
  check('sequencer: a half-beat note releases 12000 samples later', off && Math.abs(off.at - first.at - 12000) <= 128, off ? `${off.at - first.at} samples` : 'no release');
}
{
  // Two notes at once, each with its own bend and slide curve: each voice follows its own.
  const e = new FM2OpEngine(SR, 16);
  e.handle({ t: 'p', p: patch({}) });
  e.handle({ t: 'tempo', bpm: 120 });
  e.handle({ t: 'seq', len: 8, notes: [
    seqNote(1, 0, 4, 60, { b: [[0, 0], [4, 2]], m: [[0, -1], [4, 1]] }),
    seqNote(2, 0, 4, 64, { b: [[0, 0], [2, -1], [4, -1]] }),
    seqNote(3, 0, 4, 67),
  ] });
  const { log, run } = logged(e);
  e.handle({ t: 'play', pos: 0 });
  run(1.0); // two beats in
  const ids = log.filter((m) => m.t === 'a1').map((m) => m.id);
  const v = ids.map((id) => e.voices.find((u) => u.active && u.id === id));
  const ok = v.every(Boolean) && Math.abs(v[0].bendT - 1) < 0.01 && Math.abs(v[0].exT) < 0.01 && Math.abs(v[1].bendT + 1) < 0.01 && v[2].bendT === 0 && v[2].exT === 0;
  check('sequencer: polyphonic per-note bend and slide curves', ok,
    v.every(Boolean) ? v.map((u) => `${u.note}: bend ${u.bendT.toFixed(2)} slide ${u.exT.toFixed(2)}`).join(' | ') : 'voices missing');
}
{
  // Metronome: clicks on each beat when on, silence when off.
  const level = (on) => {
    const e = new FM2OpEngine(SR, 16);
    e.handle({ t: 'p', p: patch({ rev: 0 }) });
    e.handle({ t: 'seq', len: 4, notes: [] });
    e.handle({ t: 'metro', on: on ? 1 : 0 });
    e.handle({ t: 'play', pos: 0 });
    const L = new Float32Array(128), R = new Float32Array(128);
    let peak = 0;
    for (let b = 0; b < Math.round(SR / 128); b++) { e.render(L, R, 128); for (let i = 0; i < 128; i++) peak = Math.max(peak, Math.abs(L[i])); }
    return peak;
  };
  const on = level(true), off = level(false);
  check('metronome: clicks when on, silent when off', on > 0.02 && off === 0, `peak ${on.toFixed(3)} on, ${off} off`);
}
{
  // A key pressed while the sequencer plays starts its arpeggio on the next 1/16 of the song.
  const e = new FM2OpEngine(SR, 16);
  e.handle({ t: 'p', p: patch({}) });
  e.handle({ t: 'tempo', bpm: 120 });
  e.handle({ t: 'arp', p: { on: 1, pat: 0, div: 4, oct: 1, gate: 0.5, swing: 0.5, latch: 0 } });
  e.handle({ t: 'seq', len: 16, notes: [] });
  const { log, run, now } = logged(e);
  e.handle({ t: 'play', pos: 0 });
  run(0.04); // 1920 samples into the bar, between grid steps
  const pressed = now();
  e.handle({ t: 'on', id: 1, n: 60, v: 0.8 });
  run(0.3);
  const first = log.find((m) => m.t === 'a1' && m.nid === undefined);
  check('arpeggio lines up with the song grid', first && pressed < first.at && Math.abs(first.at - 6000) < 128 && first.at % 128 === 0, first ? `${first.at} vs 6000` : 'no step');
}

// ---------- output stage: reverb, limiter, idle ----------
{
  // A note with reverb: stereo tail, then the engine goes fully idle and outputs exact zeros.
  const e = new FM2OpEngine(SR, 16);
  e.handle({ t: 'p', p: patch({ rev: 0.5, cR: 0.2 }) });
  e.handle({ t: 'on', id: 1, n: 60, v: 0.9 });
  const L = new Float32Array(128), R = new Float32Array(128);
  let diff = 0, tailPeak = 0, zeroAt = -1;
  for (let b = 0; b < Math.ceil((8 * SR) / 128); b++) {
    if (b === 100) e.handle({ t: 'off', id: 1 });
    e.render(L, R, 128);
    let m = 0;
    for (let i = 0; i < 128; i++) { diff = Math.max(diff, Math.abs(L[i] - R[i])); m = Math.max(m, Math.abs(L[i]), Math.abs(R[i])); }
    if (b > 100 + (0.5 * SR) / 128 && b < 100 + (1.5 * SR) / 128) tailPeak = Math.max(tailPeak, m);
    if (zeroAt < 0 && m === 0 && e.rvIdle && b > 100) zeroAt = b;
  }
  check('reverb: stereo tail rings on after the note ends', diff > 0.001 && tailPeak > 1e-4, `L-R ${diff.toFixed(3)}, tail ${tailPeak.toExponential(1)}`);
  check('reverb: sleeps once the tail has died, output exactly zero', zeroAt > 0 && (zeroAt * 128) / SR < 7, `silent from ${((zeroAt * 128) / SR).toFixed(2)} s`);
  // An idle engine costs almost nothing.
  const t0 = process.hrtime.bigint();
  for (let b = 0; b < 3750; b++) e.render(L, R, 128);
  const us = Number(process.hrtime.bigint() - t0) / 1000 / 3750;
  check('idle engine: under 1 µs per block', us < 1, `${us.toFixed(3)} µs`);
  // No reverb: dry signal is identical in both channels and the reverb never wakes.
  const d = new FM2OpEngine(SR, 16);
  d.handle({ t: 'p', p: patch({ rev: 0 }) });
  d.handle({ t: 'on', id: 1, n: 60, v: 0.9 });
  let dd = 0;
  for (let b = 0; b < 200; b++) { d.render(L, R, 128); for (let i = 0; i < 128; i++) dd = Math.max(dd, Math.abs(L[i] - R[i])); }
  check('reverb off: mono output, reverb stays asleep', dd === 0 && d.rvIdle);
}
{
  // Sixteen loud voices: the limiter and knee keep it under full scale, and it stays finite.
  const e = new FM2OpEngine(SR, 16);
  e.handle({ t: 'p', p: patch({ vol: 1, rev: 1, cS: 1, cVel: 0, mIndex: 6, mFb: 0.6 }) });
  for (let i = 0; i < 16; i++) e.handle({ t: 'on', id: i + 1, n: 36 + i * 2, v: 1 });
  const L = new Float32Array(128), R = new Float32Array(128);
  let pk = 0, bad = false;
  for (let b = 0; b < 400; b++) { e.render(L, R, 128); for (let i = 0; i < 128; i++) { if (!Number.isFinite(L[i] + R[i])) bad = true; pk = Math.max(pk, Math.abs(L[i]), Math.abs(R[i])); } }
  check('limiter: 16 loud voices stay finite and below full scale', !bad && pk <= 1, `peak ${pk.toFixed(3)}`);
  // Volume scales the output smoothly (no step at the block edge).
  const v = new FM2OpEngine(SR, 16);
  v.handle({ t: 'p', p: patch({ vol: 0.8, rev: 0 }) });
  v.handle({ t: 'on', id: 1, n: 57, v: 0.9 });
  for (let b = 0; b < 60; b++) v.render(L, R, 128);
  let before = 0; for (let b = 0; b < 30; b++) { v.render(L, R, 128); for (let i = 0; i < 128; i++) before = Math.max(before, Math.abs(L[i])); }
  v.handle({ t: 'p', p: { vol: 0.4 } });
  let after = 0, jump = 0, prev = L[127];
  for (let b = 0; b < 32; b++) {
    v.render(L, R, 128);
    if (b === 0) jump = Math.abs(L[0] - prev);
    if (b >= 2) for (let i = 0; i < 128; i++) after = Math.max(after, Math.abs(L[i]));
  }
  check('volume: halving it halves the level, ramped over a block', Math.abs(after / before - 0.5) < 0.08 && jump < 0.05, `${before.toFixed(3)} -> ${after.toFixed(3)}, first-sample step ${jump.toFixed(4)}`);
}
{
  // Batched messages behave like separate ones.
  const a = new FM2OpEngine(SR, 16), b = new FM2OpEngine(SR, 16);
  const msgs = [{ t: 'p', p: patch({}) }, { t: 'on', id: 1, n: 60, v: 0.8 }, { t: 'b', id: 1, b: 0.5 }, { t: 'x', id: 1, e: 0.3 }];
  a.handle(msgs);
  for (const m of msgs) b.handle(m);
  const L1 = new Float32Array(128), R1 = new Float32Array(128), L2 = new Float32Array(128), R2 = new Float32Array(128);
  let same = true;
  for (let k = 0; k < 50; k++) { a.render(L1, R1, 128); b.render(L2, R2, 128); for (let i = 0; i < 128; i++) if (Math.abs(L1[i] - L2[i]) > 1e-6) same = false; }
  check('batched messages: an array of messages acts like each in turn', same && a.voices.some((v) => v.active && v.bendT === 0.5));
}

console.log(failures ? `\n${failures} engine check(s) failed` : '\nall engine checks passed');
process.exitCode = failures ? 1 : 0;
