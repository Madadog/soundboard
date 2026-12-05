/* ---------------- piano roll ---------------- */
// Pattern notes: { id, s: start beat, d: length in beats, p: MIDI pitch, v: velocity 0..1,
// b: pitch-bend curve [[beats from the note start, semitones], ...] or null,
// m: slide curve [[beats, -1..1], ...] or null }. The engine plays these directly, so each
// note of a chord carries and plays its own bend and slide.
const rollEl = $('roll'), rcv = $('rollCv'), rctx = rcv.getContext('2d');
const laneBar = $('laneBar'), rHint = $('rHint'), rPh = $('rPh');
const roll = {
  view: 'keys', W: 1, H: 1, dpr: 1, keysW: 46, rulerH: 28, barH: 36,
  gridT: 28, gridB: 100, laneT: 136, laneB: 200,
  ppb: 48, rowH: 14, x0: -0.2, top: 84,
  sel: new Set(), playing: false, rec: false, posB: 0, posT: 0, from: 0, lastDur: 0.5,
  playingIds: new Map(), rect: null, fitted: false, lastTap: null,
};
const rec = { live: new Map(), before: null };
const songLen = () => song.bars * 4;
const snapStep = () => SNAPS[song.snap][0];
const snapFloor = (b) => { const s = snapStep(); return s ? Math.floor(b / s + 1e-6) * s : b; };
const snapRound = (b) => { const s = snapStep(); return s ? Math.round(b / s) * s : b; };
const minLen = () => snapStep() || 1 / 16;
const xOf = (b) => roll.keysW + (b - roll.x0) * roll.ppb;
const bAt = (x) => roll.x0 + (x - roll.keysW) / roll.ppb;
const yOf = (p) => roll.gridT + (roll.top - p) * roll.rowH; // top edge of pitch row p
const pAt = (y) => roll.top - (y - roll.gridT) / roll.rowH + 0.5; // row centres sit on whole pitches
const notesJson = () => JSON.stringify(song.notes);

/* ---------- geometry ---------- */
// The expression lane starts folded on short screens until the player opens or folds it.
const laneOpen = () => (rollUi.laneOpen === null ? roll.H >= 360 : rollUi.laneOpen);
function rollGeom() {
  const R = roll;
  R.keysW = R.W < 520 ? 40 : 48;
  R.laneB = R.H;
  R.laneT = laneOpen() ? R.H - clamp(Math.round(R.H * 0.22), 56, 150) : R.H;
  R.gridB = R.laneT - R.barH;
  R.gridT = R.rulerH;
  laneBar.style.top = R.gridB + 'px';
  laneBar.style.left = R.keysW + 'px';
  laneBar.style.height = R.barH + 'px';
  rHint.style.top = R.gridT + 8 + 'px';
  rHint.style.left = R.keysW + 8 + 'px';
  $('rPhC').style.left = R.keysW + 'px';
  $('rPhG').style.height = R.gridB + 'px';
  $('rPhL').style.top = R.laneT + 'px';
  $('rPhL').style.height = Math.max(0, R.laneB - R.laneT) + 'px';
}
function clampView() {
  const R = roll;
  R.ppb = clamp(R.ppb, 12, 480);
  R.rowH = clamp(R.rowH, 5, 44);
  let end = songLen();
  for (const n of song.notes) end = Math.max(end, n.s + n.d);
  const visB = (R.W - R.keysW) / R.ppb;
  R.x0 = clamp(R.x0, -1, Math.max(-1, end + 2 - visB * 0.5));
  const visP = (R.gridB - R.gridT) / R.rowH;
  R.top = clamp(R.top, Math.min(127, visP - 1), 127);
}
function resizeRoll() {
  const r = $('rwrap').getBoundingClientRect();
  if (r.width < 4 || r.height < 4) return;
  const R = roll;
  R.W = Math.round(r.width);
  R.H = Math.round(r.height);
  R.dpr = Math.min(2, window.devicePixelRatio || 1);
  rcv.width = Math.round(R.W * R.dpr);
  rcv.height = Math.round(R.H * R.dpr);
  rollGeom();
  if (!R.fitted) { R.fitted = true; fitTime(); fitPitch(); }
  clampView();
  updateTransport();
  rollDirty = false;
  drawRoll();
  syncPlayhead();
  if (rec.live.size) scheduleRoll();
}
function fitTime() {
  roll.ppb = (roll.W - roll.keysW - 8) / (songLen() + 0.4);
  roll.x0 = -0.2;
  clampView();
  requestRollDraw();
}
function fitPitch() {
  let lo = 127, hi = 0;
  for (const n of song.notes) { lo = Math.min(lo, n.p); hi = Math.max(hi, n.p); }
  if (lo > hi) { lo = 55; hi = 76; }
  const h = roll.gridB - roll.gridT;
  roll.rowH = clamp(h / (hi - lo + 3), 6, 22);
  roll.top = (hi + lo) / 2 + h / roll.rowH / 2 - 0.5;
  clampView();
  requestRollDraw();
}

/* ---------- drawing ---------- */
// The canvas is repainted only when what it shows changes: an edit, a scroll or zoom, a note
// starting or ending. The playhead is a separate element moved by a compositor animation,
// one straight run at a time (to the loop end or to where the view pages on), so steady
// playback needs no work from the page between those runs.
let rollRaf = 0, rollDirty = true, rollKeysDirty = false, liveDrawn = 0;
function requestRollDraw() { rollDirty = true; scheduleRoll(); }
// Notes starting and ending during playback light up at most about 12 times a second.
let glowTimer = 0, lastGlowDraw = 0;
function rollNotesChanged() {
  if (roll.view === 'keys' || glowTimer) return;
  const wait = 80 - (performance.now() - lastGlowDraw);
  const go = () => { glowTimer = 0; lastGlowDraw = performance.now(); requestRollDraw(); };
  if (wait <= 0) go();
  else glowTimer = setTimeout(go, wait);
}
function rollKeysChanged() { rollKeysDirty = true; scheduleRoll(); }
function scheduleRoll() {
  if (roll.view === 'keys' || rollRaf) return;
  rollRaf = requestAnimationFrame(rollFrame);
}
function rollFrame(now) {
  rollRaf = 0;
  if (roll.view === 'keys') return;
  // Notes being recorded grow as they are held; 20 redraws a second is plenty for that.
  if (rec.live.size && now - liveDrawn >= 50) { rollDirty = true; liveDrawn = now; }
  if (rollDirty) { rollDirty = false; rollKeysDirty = false; drawRoll(); if (roll.playing && phKey !== viewKey()) syncPlayhead(); }
  else if (rollKeysDirty) { rollKeysDirty = false; drawKeysOnly(); }
  if (rec.live.size) scheduleRoll();
}
let phAnim = null, phTimer = 0, phKey = '';
const viewKey = () => [roll.x0, roll.ppb, roll.keysW, roll.W, song.bpm, songLen()].join();
function syncPlayhead() {
  clearTimeout(phTimer);
  phTimer = 0;
  if (phAnim) { phAnim.cancel(); phAnim = null; }
  if (!roll.playing || roll.view === 'keys' || roll.W < 4) { rPh.hidden = true; phKey = ''; return; }
  const L = songLen(), span = (roll.W - roll.keysW) / roll.ppb;
  const b0 = playBeat();
  // Page the view along when the playhead leaves it (not while a finger is working on it).
  if (!rg && (b0 < roll.x0 || b0 > roll.x0 + span * 0.94)) {
    roll.x0 = b0 - span * 0.06;
    clampView();
    rollDirty = true;
    scheduleRoll();
  }
  const edge = roll.x0 + span * (rg ? 1 : 0.94);
  let b1 = b0 < edge ? Math.min(L, edge) : L;
  if (b1 - b0 < 1 / 64) b1 = Math.min(L, b0 + 1 / 64);
  const ms = Math.max(16, ((b1 - b0) * 60000) / song.bpm);
  const x0 = xOf(b0) - roll.keysW, x1 = xOf(b1) - roll.keysW;
  rPh.hidden = false;
  phKey = viewKey();
  if (rPh.animate) {
    phAnim = rPh.animate([{ transform: 'translate3d(' + x0 + 'px,0,0)' }, { transform: 'translate3d(' + x1 + 'px,0,0)' }], { duration: ms, easing: 'linear', fill: 'forwards' });
    phTimer = setTimeout(syncPlayhead, ms);
  } else {
    rPh.style.transform = 'translate3d(' + x0 + 'px,0,0)';
    phTimer = setTimeout(syncPlayhead, 50);
  }
}
function playBeat() {
  if (!roll.playing) return roll.from;
  const L = songLen();
  const b = roll.posB + (((performance.now() - roll.posT) / 1000) * song.bpm) / 60;
  return ((b % L) + L) % L;
}
function recBeat() {
  // What the player hears lags the engine by the output latency, so recorded times move back by it.
  const ac = audio.ctx;
  const lat = ac ? (ac.outputLatency || 0) + (ac.baseLatency || 0) : 0;
  const L = songLen();
  const b = playBeat() - (lat * song.bpm) / 60;
  return ((b % L) + L) % L;
}
function curvePath(g, pts, d, X, Y) {
  g.moveTo(X(0), Y(pts[0][1]));
  for (const q of pts) if (q[0] <= d) g.lineTo(X(q[0]), Y(q[1]));
  g.lineTo(X(d), Y(FM2OpEngine.curve(pts, d)));
}
function drawRollNote(g, n, playing, sel, beyond, recording) {
  const R = roll;
  const x = xOf(n.s), w = Math.max(3, n.d * R.ppb), y = yOf(n.p), h = R.rowH;
  const inView = !(x > R.W || x + w < R.keysW || y > R.gridB || y + h < R.gridT);
  if (inView) {
    const inset = h >= 10 ? 1 : 0.5;
    rr(g, x + 0.5, y + inset, w - 1, h - 2 * inset, Math.min(4, h / 3));
    g.globalAlpha = beyond ? 0.3 : 0.5 + 0.5 * n.v;
    g.fillStyle = recording ? theme.mod : playing ? theme.glow : theme.note;
    g.fill();
    g.globalAlpha = 1;
    if (sel) { g.lineWidth = 2; g.strokeStyle = theme.rollSel; g.stroke(); }
    if (n.m && h >= 9) {
      g.beginPath();
      curvePath(g, n.m, n.d, (t) => xOf(n.s + t), (v) => y + h - 2 - ((v + 1) / 2) * (h - 4));
      g.strokeStyle = theme.lfo;
      g.lineWidth = 1.5;
      g.stroke();
    }
  }
  if (n.b) {
    g.beginPath();
    curvePath(g, n.b, n.d, (t) => xOf(n.s + t), (v) => yOf(n.p + v) + h / 2);
    g.strokeStyle = theme.mod;
    g.lineWidth = 2;
    g.stroke();
    g.beginPath();
    g.arc(xOf(n.s + n.d), yOf(n.p + FM2OpEngine.curve(n.b, n.d)) + h / 2, 2.6, 0, Math.PI * 2);
    g.fillStyle = theme.mod;
    g.fill();
  }
  if (inView && w > 34 && h >= 11) {
    // The name sits on top of any bend line, with a halo in the note colour so both stay readable.
    const name = noteName(n.p);
    g.lineJoin = 'round';
    g.lineWidth = 3;
    g.strokeStyle = recording ? theme.mod : playing ? theme.glow : theme.note;
    g.strokeText(name, x + 5, y + h / 2 + 0.5);
    g.fillStyle = theme.noteInk;
    g.fillText(name, x + 5, y + h / 2 + 0.5);
  }
}
function laneY(v) {
  const pad = 8, top = roll.laneT + pad, bot = roll.laneB - pad;
  if (rollUi.lane === 'vel') return bot - v * (bot - top);
  const range = rollUi.lane === 'bend' ? rollUi.range : 1;
  return (top + bot) / 2 - (v / range) * ((bot - top) / 2);
}
function laneValue(y) {
  const pad = 8, top = roll.laneT + pad, bot = roll.laneB - pad;
  if (rollUi.lane === 'vel') return clamp((bot - y) / (bot - top), 0.05, 1);
  const range = rollUi.lane === 'bend' ? rollUi.range : 1;
  let v = (((top + bot) / 2 - y) / ((bot - top) / 2)) * range;
  if (rollUi.lane === 'bend') {
    const r = Math.round(v);
    if (Math.abs(v - r) < (range > 2 ? 0.3 : 0.06)) v = r;
  }
  return clamp(v, -range, range);
}
const pitchRange = () => [Math.max(0, Math.floor(roll.top - (roll.gridB - roll.gridT) / roll.rowH - 1)), Math.min(127, Math.ceil(roll.top + 1))];
function drawRoll() {
  const R = roll, g = rctx, W = R.W, H = R.H, L = songLen(), step = snapStep();
  if (W < 4) return;
  const gl = R.keysW, gt = R.gridT, gb = R.gridB, lt = R.laneT, lb = R.laneB;
  const bL = bAt(gl), bR = bAt(W);
  const playingNotes = new Set(R.playingIds.values());
  g.setTransform(R.dpr, 0, 0, R.dpr, 0, 0);
  g.fillStyle = theme.rollBg;
  g.fillRect(0, 0, W, H);

  // grid: pitch rows, octave lines, time lines, loop shading, notes
  g.save();
  g.beginPath(); g.rect(gl, gt, W - gl, gb - gt); g.clip();
  const [pLo, pHi] = pitchRange();
  for (let p = pLo; p <= pHi; p++) {
    const y = yOf(p);
    if (BLACK[pcOf(p)]) { g.fillStyle = theme.rollAlt; g.fillRect(gl, y, W - gl, R.rowH); }
    if (pcOf(p) === 0) { g.fillStyle = theme.rollBeat; g.fillRect(gl, Math.round(y + R.rowH) - 1, W - gl, 1); }
  }
  g.fillStyle = theme.rollOut;
  if (yOf(127) > gt) g.fillRect(gl, gt, W - gl, yOf(127) - gt);
  if (yOf(-1) < gb) g.fillRect(gl, yOf(-1), W - gl, gb - yOf(-1));
  if (step && step * R.ppb >= 8) {
    g.fillStyle = theme.rollLine;
    for (let k = Math.ceil(bL / step); k * step <= bR; k++) g.fillRect(Math.round(xOf(k * step)), gt, 1, gb - gt);
  }
  if (R.ppb >= 10) {
    g.fillStyle = theme.rollBeat;
    for (let b = Math.ceil(bL); b <= bR; b++) g.fillRect(Math.round(xOf(b)), gt, 1, gb - gt);
  }
  g.fillStyle = theme.rollBar;
  for (let b = Math.ceil(bL / 4) * 4; b <= bR; b += 4) g.fillRect(Math.round(xOf(b)) - 0.5, gt, 1.5, gb - gt);
  g.globalAlpha = 0.55;
  g.fillStyle = theme.rollOut;
  if (xOf(0) > gl) g.fillRect(gl, gt, xOf(0) - gl, gb - gt);
  if (xOf(L) < W) g.fillRect(xOf(L), gt, W - xOf(L), gb - gt);
  g.globalAlpha = 1;
  setFont(g, clamp(R.rowH * 0.62, 8, 12), 650);
  g.textAlign = 'left';
  g.textBaseline = 'middle';
  for (const n of song.notes) drawRollNote(g, n, playingNotes.has(n.id), R.sel.has(n.id), n.s >= L, false);
  if (rec.live.size) {
    const nb = recBeat();
    for (const r of rec.live.values()) {
      const e = nb >= r.s ? nb : L;
      drawRollNote(g, { s: r.s, d: Math.max(0.05, e - r.s), p: r.p, v: r.v, b: r.b.length > 1 || r.b[0][1] ? r.b : null, m: r.m.length > 1 || r.m[0][1] ? r.m : null }, false, false, false, true);
    }
  }
  if (rg && rg.kind === 'marquee' && rg.moved) {
    const x = Math.min(rg.x0, rg.x1), y = Math.min(rg.y0, rg.y1), w = Math.abs(rg.x1 - rg.x0), h = Math.abs(rg.y1 - rg.y0);
    g.globalAlpha = 0.14; g.fillStyle = theme.car; g.fillRect(x, y, w, h);
    g.globalAlpha = 1; g.strokeStyle = theme.car; g.lineWidth = 1; g.strokeRect(x + 0.5, y + 0.5, w, h);
  }
  g.restore();

  // ruler: bar numbers, beat ticks, loop band, start marker
  g.fillStyle = theme.rollRuler;
  g.fillRect(0, 0, W, gt);
  g.save();
  g.beginPath(); g.rect(gl, 0, W - gl, gt); g.clip();
  g.globalAlpha = 0.3; g.fillStyle = theme.car; g.fillRect(xOf(0), gt - 4, L * R.ppb, 4); g.globalAlpha = 1;
  g.fillStyle = theme.ink2;
  g.font = '11px "Share Tech Mono", ui-monospace, monospace';
  g.textAlign = 'left';
  g.textBaseline = 'alphabetic';
  for (let b = Math.max(0, Math.ceil(bL / 4) * 4); b <= bR; b += 4) {
    const x = Math.round(xOf(b));
    g.fillRect(x, 5, 1, gt - 9);
    g.fillText(String(b / 4 + 1), x + 4, 16);
  }
  if (R.ppb >= 10) for (let b = Math.max(0, Math.ceil(bL)); b <= bR; b++) if (b % 4) g.fillRect(Math.round(xOf(b)), gt - 9, 1, 5);
  const xf = xOf(R.from);
  g.beginPath(); g.moveTo(xf - 5, gt - 10); g.lineTo(xf + 5, gt - 10); g.lineTo(xf, gt - 3); g.closePath();
  g.fillStyle = theme.ink2; g.fill();
  g.restore();

  drawKeysCol(g);

  // expression lane
  g.fillStyle = theme.rollRuler;
  g.fillRect(0, gb, W, lt - gb);
  g.fillRect(0, lt, gl, lb - lt);
  const lane = rollUi.lane;
  if (lb - lt > 4) drawLane(g, W, gl, lt, lb, bL, bR, lane);
}
// The key column on its own: pitches that are sounding now light up.
function drawKeysCol(g) {
  const R = roll, gl = R.keysW, gt = R.gridT, gb = R.gridB;
  const [pLo, pHi] = pitchRange();
  const sounding = new Set();
  for (const v of vis.values()) if (v.tOff === null) sounding.add(v.note);
  g.save();
  g.beginPath(); g.rect(0, gt, gl, gb - gt); g.clip();
  g.fillStyle = theme.rollKeyB; g.fillRect(0, gt, gl, gb - gt);
  setFont(g, clamp(R.rowH * 0.6, 8, 11), 650);
  g.textAlign = 'right';
  g.textBaseline = 'middle';
  for (let p = pLo; p <= pHi; p++) {
    const y = yOf(p), black = BLACK[pcOf(p)];
    g.fillStyle = black ? theme.rollKeyB : theme.rollKeyW;
    g.fillRect(0, y + 0.5, black ? gl * 0.62 : gl - 1, R.rowH - 1);
    if (black) { g.fillStyle = theme.rollKeyW; g.fillRect(gl * 0.62, y + 0.5, gl * 0.38 - 1, R.rowH - 1); }
    if (sounding.has(p)) { g.globalAlpha = 0.75; g.fillStyle = theme.glow; g.fillRect(0, y + 0.5, gl - 1, R.rowH - 1); g.globalAlpha = 1; }
    if (pcOf(p) === 0 && R.rowH >= 9) { g.fillStyle = theme.ink2; g.fillText(noteName(p), gl - 4, y + R.rowH / 2 + 0.5); }
  }
  g.restore();
  g.fillStyle = theme.rollBar;
  g.fillRect(gl - 1, gt, 1, gb - gt);
}
function drawKeysOnly() {
  if (roll.W < 4) return;
  rctx.setTransform(roll.dpr, 0, 0, roll.dpr, 0, 0);
  drawKeysCol(rctx);
}
function drawLane(g, W, gl, lt, lb, bL, bR, lane) {
  const R = roll;
  g.save();
  g.beginPath(); g.rect(gl, lt, W - gl, lb - lt); g.clip();
  const marks = lane === 'vel' ? [0, 0.5, 1] : lane === 'bend' ? [-rollUi.range, -rollUi.range / 2, 0, rollUi.range / 2, rollUi.range] : [-1, -0.5, 0, 0.5, 1];
  for (const m of marks) {
    g.fillStyle = m === 0 && lane !== 'vel' ? theme.rollBar : theme.rollLine;
    g.fillRect(gl, Math.round(laneY(m)), W - gl, 1);
  }
  g.fillStyle = theme.rollBar;
  for (let b = Math.ceil(bL / 4) * 4; b <= bR; b += 4) g.fillRect(Math.round(xOf(b)), lt, 1, lb - lt);
  const anySel = R.sel.size > 0;
  for (const n of song.notes) {
    const x = xOf(n.s), x2 = xOf(n.s + n.d);
    if (x2 < gl || x > W) continue;
    const sel = R.sel.has(n.id), strong = sel || !anySel;
    if (lane === 'vel') {
      const y = laneY(n.v);
      g.globalAlpha = strong ? 1 : 0.3;
      g.fillStyle = sel ? theme.rollSel : theme.note;
      g.fillRect(Math.round(x), y, 2, lb - 8 - y);
      g.beginPath(); g.arc(x + 1, y, 3.5, 0, Math.PI * 2); g.fill();
    } else {
      const pts = lane === 'bend' ? n.b : n.m;
      g.beginPath();
      if (pts) curvePath(g, pts, n.d, (t) => xOf(n.s + t), laneY);
      else { g.moveTo(x, laneY(0)); g.lineTo(x2, laneY(0)); }
      g.globalAlpha = strong ? (pts ? 1 : 0.35) : 0.2;
      g.strokeStyle = lane === 'bend' ? theme.mod : theme.lfo;
      g.lineWidth = sel ? 2.6 : 1.6;
      g.stroke();
      g.globalAlpha = strong ? 0.7 : 0.2;
      g.fillStyle = g.strokeStyle;
      g.fillRect(Math.round(x), laneY(pts ? FM2OpEngine.curve(pts, 0) : 0) - 3, 1.5, 6);
    }
    g.globalAlpha = 1;
  }
  g.restore();
  g.fillStyle = theme.ink2;
  g.font = '10px "Share Tech Mono", ui-monospace, monospace';
  g.textAlign = 'right';
  g.textBaseline = 'middle';
  const lab = lane === 'vel' ? [[1, '100'], [0, '0']] : lane === 'bend' ? [[rollUi.range, '+' + rollUi.range], [0, '0'], [-rollUi.range, '−' + rollUi.range]] : [[1, '+1'], [0, '0'], [-1, '−1']];
  for (const [v, t] of lab) g.fillText(t, gl - 5, clamp(laneY(v), lt + 7, lb - 7));
}

/* ---------- editing helpers ---------- */
const undoStack = [], redoStack = [];
function commitUndo(before) {
  if (before && before !== notesJson()) {
    undoStack.push(before);
    if (undoStack.length > 120) undoStack.shift();
    redoStack.length = 0;
  }
  updateRollButtons();
}
function restoreNotes(json) {
  song.notes = JSON.parse(json);
  for (const n of song.notes) noteSeq = Math.max(noteSeq, n.id);
  const ids = new Set(song.notes.map((n) => n.id));
  for (const id of [...roll.sel]) if (!ids.has(id)) roll.sel.delete(id);
  songChanged(true);
  sendSeqNow();
}
function undo() {
  if (!undoStack.length) return;
  redoStack.push(notesJson());
  restoreNotes(undoStack.pop());
}
function redo() {
  if (!redoStack.length) return;
  undoStack.push(notesJson());
  restoreNotes(redoStack.pop());
}
let seqTimer = 0, seqLast = 0;
function seqPayload() {
  return { t: 'seq', len: songLen(), notes: song.notes.map((n) => ({ id: n.id, s: n.s, d: n.d, p: n.p, v: n.v, b: n.b, m: n.m })) };
}
function sendSeqNow() {
  clearTimeout(seqTimer);
  seqTimer = 0;
  seqLast = performance.now();
  if (audio.send) audio.send(seqPayload());
}
function sendSeq() {
  if (seqTimer) return;
  seqTimer = setTimeout(sendSeqNow, Math.max(0, 120 - (performance.now() - seqLast)));
}
function dismissHint() {
  if (!song.example) return;
  song.example = false;
  rHint.hidden = true;
  saveSoon();
}
function songChanged(edited) {
  if (edited) dismissHint();
  saveSoon();
  sendSeq();
  requestRollDraw();
  updateRollButtons();
}
// Paint a straight segment into a note's curve (times relative to the note start),
// replacing whatever the curve held over that stretch. Empty curves start flat at zero.
function paintCurve(n, key, tA, vA, tB, vB) {
  if (tB < tA) { let t = tA; tA = tB; tB = t; t = vA; vA = vB; vB = t; }
  if (tB < 0 || tA > n.d) return;
  const span = tB - tA;
  const at = (t) => (span < 1e-9 ? vB : vA + ((vB - vA) * (t - tA)) / span);
  const a = Math.max(0, tA), b = Math.min(n.d, tB);
  let pts = n[key] ? n[key].filter((q) => q[0] < a - 1e-6 || q[0] > b + 1e-6) : [];
  if (!n[key] && a > 1e-6) pts.push([0, 0]);
  pts.push([a, at(a)]);
  if (b - a > 1e-6) pts.push([b, at(b)]);
  pts.sort((q, r) => q[0] - r[0]);
  if (pts.length > 500) pts = pts.filter((q, i) => i % 2 === 0 || i === pts.length - 1);
  n[key] = pts;
}
let pvId = 0, pvTimer = 0;
function previewNote(p, v, ms) {
  stopPreview();
  if (!audio.send) return;
  pvId = ++vidSeq;
  resumeIfNeeded();
  audio.send({ t: 'on', id: pvId, n: p, v: v || 0.8, b: 0, e: 0, direct: 1 });
  pvTimer = setTimeout(stopPreview, ms || 260);
}
function stopPreview() {
  clearTimeout(pvTimer);
  if (pvId && audio.send) audio.send({ t: 'off', id: pvId });
  pvId = 0;
}
function noteAt(x, y) {
  // A note under the finger wins; failing that, one whose end is just behind it (to stretch it).
  // Long notes also stretch from the last part of their body.
  const p = Math.round(pAt(y)), b = bAt(x), grab = 8 / roll.ppb;
  let tail = null;
  for (let i = song.notes.length - 1; i >= 0; i--) {
    const n = song.notes[i];
    if (n.p !== p || b < n.s) continue;
    if (b <= n.s + n.d) {
      const w = n.d * roll.ppb, x1 = xOf(n.s + n.d);
      const zone = w >= 28 ? Math.min(18, w * 0.3) : 0;
      return { n, edge: x1 - x <= zone };
    }
    if (!tail && b <= n.s + n.d + grab) tail = { n, edge: true };
  }
  return tail;
}
const selected = () => song.notes.filter((n) => roll.sel.has(n.id));
function deleteSelected() {
  if (!roll.sel.size) return;
  const before = notesJson();
  song.notes = song.notes.filter((n) => !roll.sel.has(n.id));
  roll.sel.clear();
  songChanged(true);
  commitUndo(before);
  sendSeqNow();
}
function quantize() {
  const step = snapStep();
  if (!step) { toast('Choose a snap value to quantize to'); return; }
  const before = notesJson();
  const targets = roll.sel.size ? selected() : song.notes;
  for (const n of targets) {
    const s = Math.max(0, snapRound(n.s));
    n.d = Math.max(step, snapRound(n.s + n.d) - s);
    n.s = s;
  }
  songChanged(true);
  commitUndo(before);
  sendSeqNow();
  toast(targets.length === song.notes.length ? 'Quantized every note' : 'Quantized ' + targets.length + ' note' + (targets.length === 1 ? '' : 's'));
}
function newPattern() {
  const before = notesJson();
  song.notes = [];
  roll.sel.clear();
  songChanged(true);
  commitUndo(before);
  sendSeqNow();
  toast('Pattern cleared. Undo brings it back.');
}
function resetLane() {
  const before = notesJson();
  const targets = roll.sel.size ? selected() : song.notes;
  for (const n of targets) {
    if (rollUi.lane === 'vel') n.v = 0.8;
    else if (rollUi.lane === 'bend') n.b = null;
    else n.m = null;
  }
  songChanged(true);
  commitUndo(before);
  sendSeqNow();
}

/* ---------- gestures ---------- */
// One finger edits with the current tool; two fingers pan and pinch-zoom (horizontal
// spread zooms time, vertical spread zooms pitch). Dragging the ruler or the key column
// scrolls with one finger. A short pause before committing keeps a landing pinch from
// leaving a stray note behind.
const rptr = new Map();
let rg = null;
function rpt(e) {
  const r = roll.rect || rcv.getBoundingClientRect();
  return { x: e.clientX - r.left, y: e.clientY - r.top };
}
// Gestures decide what they grab from where the finger first landed, not where it has moved to.
const landing = () => ({ x: rg.x0, y: rg.y0 });
function regionAt(x, y) {
  if (y < roll.gridT) return 'ruler';
  if (y >= roll.laneT) return 'lane';
  if (y >= roll.gridB) return 'bar';
  return x < roll.keysW ? 'keys' : 'grid';
}
function cancelGesture() {
  if (!rg) return;
  clearTimeout(rg.timer);
  if (rg.before) { song.notes = JSON.parse(rg.before); songChanged(false); sendSeqNow(); }
  if (rg.prevSel) roll.sel = rg.prevSel;
  stopPreview();
  rg = null;
  requestRollDraw();
}
function commitGesture(p) {
  clearTimeout(rg.timer);
  const reg = rg.region;
  if (rg.mid) { beginPan(true, true); return; }
  if (reg === 'ruler') { beginPan(true, false); rg.onTap = () => setFrom(bAt(p.x)); rg.onDouble = fitTime; return; }
  if (reg === 'keys') { beginPan(false, true); rg.onTap = () => previewNote(clamp(Math.round(pAt(p.y)), 0, 127), 0.8, 320); rg.onDouble = fitPitch; return; }
  if (reg === 'bar') { rg.kind = 'none'; return; }
  if (reg === 'lane') { beginLane(p); return; }
  const hit = noteAt(p.x, p.y);
  const tool = rollUi.tool;
  if (tool === 'bend') { if (hit) beginBend(hit.n, p); else beginPan(true, true); return; }
  if (hit) { if (hit.edge) beginResize(hit.n); else beginMove(hit.n, p); return; }
  if (tool === 'draw') beginDraw(p);
  else beginMarquee(p);
}
function beginPan(ax, ay) { Object.assign(rg, { kind: 'pan', ax, ay, sx: roll.x0, st: roll.top }); }
function beginDraw(p) {
  const before = notesJson();
  const n = { id: ++noteSeq, s: Math.max(0, snapFloor(bAt(p.x))), d: Math.max(minLen(), roll.lastDur), p: clamp(Math.round(pAt(p.y)), 0, 127), v: 0.8, b: null, m: null };
  song.notes.push(n);
  Object.assign(rg, { kind: 'draw', n, before, prevSel: new Set(roll.sel) });
  roll.sel = new Set([n.id]);
  previewNote(n.p, n.v);
  songChanged(true);
}
function beginMove(n, p) {
  const prevSel = new Set(roll.sel), wasSel = roll.sel.has(n.id);
  if (!wasSel) roll.sel = new Set([n.id]);
  const group = selected();
  Object.assign(rg, { kind: 'move', n, wasSel, prevSel, before: notesJson(), orig: group.map((m) => [m, m.s, m.p]), b0: bAt(p.x), p0: Math.round(pAt(p.y)), ns0: n.s, lastP: n.p });
  requestRollDraw();
  updateRollButtons();
}
function beginResize(n) {
  const prevSel = new Set(roll.sel), wasSel = roll.sel.has(n.id);
  if (!wasSel) roll.sel = new Set([n.id]);
  Object.assign(rg, { kind: 'resize', n, wasSel, prevSel, before: notesJson(), orig: selected().map((m) => [m, m.d]), end0: n.s + n.d });
  requestRollDraw();
}
function beginMarquee(p) { Object.assign(rg, { kind: 'marquee', x1: p.x, y1: p.y, prevSel: new Set(roll.sel) }); }
function beginBend(n, p) {
  Object.assign(rg, { kind: 'bend', n, before: notesJson(), prevSel: new Set(roll.sel), lb: null, lv: null });
  roll.sel = new Set([n.id]);
  bendPoint(p);
}
function bendPoint(p) {
  const n = rg.n;
  const t = clamp(bAt(p.x) - n.s, 0, n.d);
  let v = pAt(p.y) - n.p;
  const r = Math.round(v);
  if (Math.abs(v - r) < 0.15) v = r;
  v = clamp(v, -24, 24);
  if (rg.lb === null) paintCurve(n, 'b', t, v, t, v);
  else paintCurve(n, 'b', rg.lb, rg.lv, t, v);
  rg.lb = t;
  rg.lv = v;
  songChanged(true);
}
function beginLane(p) {
  const targets = roll.sel.size ? selected() : song.notes;
  Object.assign(rg, { kind: 'lane', before: notesJson(), targets, lb: null, lv: null });
  lanePoint(p);
}
function lanePoint(p) {
  const b = bAt(p.x), v = laneValue(p.y);
  const lb = rg.lb === null ? b : rg.lb, lv = rg.lv === null ? v : rg.lv;
  if (rollUi.lane === 'vel') {
    const tol = 8 / roll.ppb, lo = Math.min(lb, b) - tol, hi = Math.max(lb, b) + tol;
    for (const n of rg.targets) if (n.s >= lo && n.s <= hi) n.v = v;
  } else {
    const key = rollUi.lane === 'bend' ? 'b' : 'm';
    for (const n of rg.targets) {
      if (Math.max(lb, b) < n.s || Math.min(lb, b) > n.s + n.d) continue;
      paintCurve(n, key, lb - n.s, lv, b - n.s, v);
    }
  }
  rg.lb = b;
  rg.lv = v;
  songChanged(true);
}
function gestureMove(p) {
  const R = roll;
  switch (rg.kind) {
    case 'pan':
      if (rg.ax) R.x0 = rg.sx - (p.x - rg.x0) / R.ppb;
      if (rg.ay) R.top = rg.st + (p.y - rg.y0) / R.rowH;
      clampView();
      requestRollDraw();
      break;
    case 'draw': {
      const n = rg.n, b = bAt(p.x);
      if (b > n.s) n.d = Math.max(minLen(), snapRound(b) - n.s);
      const pitch = clamp(Math.round(pAt(p.y)), 0, 127);
      if (pitch !== n.p) { n.p = pitch; previewNote(pitch, n.v); }
      songChanged(true);
      break;
    }
    case 'move': {
      let ns = rg.ns0 + (bAt(p.x) - rg.b0);
      if (snapStep()) ns = snapRound(ns);
      let delta = ns - rg.ns0;
      let dp = Math.round(pAt(p.y)) - rg.p0;
      for (const [, os, op] of rg.orig) {
        if (os + delta < 0) delta = -os;
        if (op + dp > 127) dp = 127 - op;
        if (op + dp < 0) dp = -op;
      }
      for (const [m, os, op] of rg.orig) { m.s = os + delta; m.p = op + dp; }
      if (rg.n.p !== rg.lastP) { rg.lastP = rg.n.p; previewNote(rg.n.p, rg.n.v); }
      songChanged(true);
      break;
    }
    case 'resize': {
      let e = bAt(p.x);
      if (snapStep()) e = snapRound(e);
      const delta = e - rg.end0;
      for (const [m, od] of rg.orig) m.d = Math.max(minLen(), od + delta);
      songChanged(true);
      break;
    }
    case 'marquee': {
      rg.x1 = p.x;
      rg.y1 = p.y;
      const b0 = bAt(Math.min(rg.x0, p.x)), b1 = bAt(Math.max(rg.x0, p.x));
      const pHi = pAt(Math.min(rg.y0, p.y)), pLo = pAt(Math.max(rg.y0, p.y));
      roll.sel = new Set(song.notes.filter((n) => n.s < b1 && n.s + n.d > b0 && n.p + 0.5 > pLo && n.p - 0.5 < pHi).map((n) => n.id));
      requestRollDraw();
      updateRollButtons();
      break;
    }
    case 'bend': bendPoint(p); break;
    case 'lane': lanePoint(p); break;
  }
}
function gestureEnd(p) {
  const tapped = !rg.moved;
  switch (rg.kind) {
    case 'pan': {
      if (tapped) {
        const now = performance.now(), last = roll.lastTap;
        roll.lastTap = { region: rg.region, t: now };
        if (last && last.region === rg.region && now - last.t < 320 && rg.onDouble) { rg.onDouble(); roll.lastTap = null; }
        else if (rg.onTap) rg.onTap();
      }
      break;
    }
    case 'draw':
      roll.lastDur = rg.n.d;
      roll.sel = rg.prevSel;
      commitUndo(rg.before);
      break;
    case 'move':
    case 'resize':
      if (tapped) {
        if (rollUi.tool === 'draw') {
          song.notes = song.notes.filter((m) => m !== rg.n);
          roll.sel = rg.prevSel;
          roll.sel.delete(rg.n.id);
          songChanged(true);
        } else {
          roll.sel = rg.prevSel;
          if (rg.wasSel) roll.sel.delete(rg.n.id); else roll.sel.add(rg.n.id);
        }
      } else {
        if (rg.kind === 'resize') roll.lastDur = rg.n.d;
        // Outside the Select tool, dragging one note leaves the selection as it was.
        if (rollUi.tool !== 'select' && !rg.wasSel) roll.sel = rg.prevSel;
      }
      commitUndo(rg.before);
      break;
    case 'marquee':
      if (tapped) roll.sel.clear();
      break;
    case 'bend':
      if (tapped) { song.notes = JSON.parse(rg.before); songChanged(false); }
      roll.sel = rg.prevSel;
      commitUndo(rg.before);
      break;
    case 'lane':
      commitUndo(rg.before);
      break;
  }
  stopPreview();
  sendSeqNow();
  updateRollButtons();
  requestRollDraw();
}
function startPinch() {
  const ids = [...rptr.keys()].slice(0, 2);
  const [a, b] = ids.map((id) => rptr.get(id));
  const cx = (a.x + b.x) / 2, cy = (a.y + b.y) / 2;
  rg = { kind: 'pinch', ids, reg: regionAt(cx, cy), dx0: Math.abs(a.x - b.x), dy0: Math.abs(a.y - b.y), ppb0: roll.ppb, rowH0: roll.rowH, ab: bAt(cx), ap: pAt(cy) };
}
function updatePinch() {
  const pts = rg.ids.map((id) => rptr.get(id));
  if (!pts[0] || !pts[1]) return;
  const [a, b] = pts;
  const cx = (a.x + b.x) / 2, cy = (a.y + b.y) / 2;
  const timeAxis = rg.reg !== 'keys', pitchAxis = rg.reg === 'grid' || rg.reg === 'keys';
  if (timeAxis && rg.dx0 > 40) roll.ppb = clamp(rg.ppb0 * (Math.abs(a.x - b.x) / rg.dx0), 12, 480);
  if (pitchAxis && rg.dy0 > 40) roll.rowH = clamp(rg.rowH0 * (Math.abs(a.y - b.y) / rg.dy0), 5, 44);
  if (timeAxis) roll.x0 = rg.ab - (cx - roll.keysW) / roll.ppb;
  if (pitchAxis) roll.top = rg.ap + (cy - roll.gridT) / roll.rowH - 0.5;
  clampView();
  requestRollDraw();
}
// The same handlers serve pointers (mouse, pen) and touches. Touch positions come from touch
// events, where each event carries every finger's current position, so a two-finger pinch
// never runs on a stale position for one finger.
function rDown(id, cx, cy, kind, button) {
  roll.rect = rcv.getBoundingClientRect();
  const p = { x: cx - roll.rect.left, y: cy - roll.rect.top };
  rptr.set(id, p);
  markActive();
  dismissHint();
  if (rptr.size === 2) { cancelGesture(); startPinch(); return; }
  if (rptr.size > 2 || (rg && rg.kind === 'dead')) return;
  rg = { kind: 'pending', id, region: regionAt(p.x, p.y), x0: p.x, y0: p.y, moved: false, mid: button === 1, timer: 0 };
  if (kind === 'mouse') commitGesture(p);
  else rg.timer = setTimeout(() => { if (rg && rg.kind === 'pending') commitGesture(landing()); }, 110);
}
function rSet(id, cx, cy) {
  if (!rptr.has(id)) return false;
  const r = roll.rect || rcv.getBoundingClientRect();
  rptr.set(id, { x: cx - r.left, y: cy - r.top });
  return true;
}
// Advance the current gesture after positions have been updated.
function rStep() {
  if (!rg) return;
  if (rg.kind === 'pinch') { updatePinch(); return; }
  if (rg.kind === 'dead' || rg.kind === 'none') return;
  const p = rptr.get(rg.id);
  if (!p) return;
  if (!rg.moved && Math.hypot(p.x - rg.x0, p.y - rg.y0) > 6) rg.moved = true;
  if (rg.kind === 'pending') { if (!rg.moved) return; commitGesture(landing()); }
  gestureMove(p);
}
function rUp(id, completed) {
  if (!rptr.has(id)) return;
  const p = rptr.get(id);
  rptr.delete(id);
  if (!rg) return;
  if (rg.kind === 'pinch' || rg.kind === 'dead') { rg = rptr.size ? { kind: 'dead' } : null; return; }
  if (rg.id !== id) return;
  if (!completed) cancelGesture();
  else {
    if (rg.kind === 'pending') commitGesture(landing());
    if (rg.kind !== 'none') gestureEnd(p);
  }
  rg = null;
}
rcv.addEventListener('pointerdown', (e) => {
  if (TOUCH && e.pointerType === 'touch') return;
  if (e.pointerType === 'mouse' && e.button !== 0 && e.button !== 1) return;
  e.preventDefault();
  try { rcv.setPointerCapture(e.pointerId); } catch (_) { /* fine */ }
  rDown(e.pointerId, e.clientX, e.clientY, e.pointerType, e.button);
});
rcv.addEventListener('pointermove', (e) => {
  if (TOUCH && e.pointerType === 'touch') return;
  if (rSet(e.pointerId, e.clientX, e.clientY) && rg && (rg.kind === 'pinch' || rg.id === e.pointerId)) rStep();
});
const rollPointerEnd = (e) => {
  if (TOUCH && e.pointerType === 'touch') return;
  rUp(e.pointerId, e.type === 'pointerup');
};
rcv.addEventListener('pointerup', rollPointerEnd);
rcv.addEventListener('pointercancel', rollPointerEnd);
rcv.addEventListener('lostpointercapture', rollPointerEnd);
rcv.addEventListener('touchstart', (e) => {
  e.preventDefault();
  for (const t of e.changedTouches) rDown('t' + t.identifier, t.clientX, t.clientY, 'touch', 0);
}, { passive: false });
rcv.addEventListener('touchmove', (e) => {
  e.preventDefault();
  let any = false;
  for (const t of e.touches) if (rSet('t' + t.identifier, t.clientX, t.clientY)) any = true;
  if (any) rStep();
}, { passive: false });
const rollTouchEnd = (e) => { for (const t of e.changedTouches) rUp('t' + t.identifier, e.type === 'touchend'); };
rcv.addEventListener('touchend', rollTouchEnd);
rcv.addEventListener('touchcancel', rollTouchEnd);
rcv.addEventListener('contextmenu', (e) => e.preventDefault());
rcv.addEventListener('wheel', (e) => {
  e.preventDefault();
  roll.rect = rcv.getBoundingClientRect();
  const p = rpt(e);
  const k = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? 240 : 1;
  const dx = e.deltaX * k, dy = e.deltaY * k;
  if (e.ctrlKey || e.metaKey) {
    const ab = bAt(p.x);
    roll.ppb = clamp(roll.ppb * Math.exp(-clamp(dy, -40, 40) * 0.01), 12, 480);
    roll.x0 = ab - (p.x - roll.keysW) / roll.ppb;
  } else if (e.altKey) {
    const ap = pAt(p.y);
    roll.rowH = clamp(roll.rowH * Math.exp(-clamp(dy, -40, 40) * 0.01), 5, 44);
    roll.top = ap + (p.y - roll.gridT) / roll.rowH - 0.5;
  } else if (e.shiftKey) roll.x0 += (dy || dx) / roll.ppb;
  else { roll.x0 += dx / roll.ppb; roll.top -= dy / roll.rowH; }
  clampView();
  requestRollDraw();
}, { passive: false });

/* ---------- transport and recording ---------- */
function setFrom(b) {
  roll.from = clamp(Math.floor(b + 1e-6), 0, songLen() - 1);
  if (roll.playing && audio.send) {
    audio.send({ t: 'play', pos: roll.from });
    roll.posB = roll.from;
    roll.posT = performance.now();
    syncPlayhead();
  }
  requestRollDraw();
}
function startTransport(recording) {
  if (!audio.send) return;
  resumeIfNeeded();
  sendSeqNow();
  audio.send({ t: 'tempo', bpm: song.bpm });
  audio.send({ t: 'play', pos: roll.from });
  roll.playing = true;
  roll.posB = roll.from;
  roll.posT = performance.now();
  keepAwake(true);
  if (recording) startRecording();
  updateTransport();
  syncPlayhead();
  requestRollDraw();
}
function stopTransport() {
  if (roll.rec) finishRecording();
  if (audio.send) audio.send({ t: 'stop' });
  roll.playing = false;
  roll.playingIds.clear();
  keepAwake(false);
  updateTransport();
  syncPlayhead();
  requestRollDraw();
}
function startRecording() {
  roll.rec = true;
  rec.before = notesJson();
  rec.live.clear();
  updateTransport();
}
function finishRecording() {
  for (const id of [...rec.live.keys()]) recNoteOff(id);
  roll.rec = false;
  if (rec.before) commitUndo(rec.before);
  rec.before = null;
  sendSeqNow();
  updateTransport();
}
const recording = () => roll.rec && roll.playing;
function recNoteOn(id, p, v, b, e) {
  if (!recording()) return;
  rec.live.set(id, { s: recBeat(), p, v, b: [[0, b || 0]], m: [[0, e || 0]] });
  // Keep what is being recorded in view.
  const visP = (roll.gridB - roll.gridT) / roll.rowH;
  if (p > roll.top - 0.5) roll.top = p + 1;
  else if (p < roll.top - visP + 1.5) roll.top = p + visP - 2;
  clampView();
  requestRollDraw();
}
function recRel(r) {
  let t = recBeat() - r.s;
  if (t < 0) t += songLen();
  return t;
}
function recPoint(arr, t, v) {
  const last = arr[arr.length - 1];
  if (last && t - last[0] < 1 / 96) { if (last[0] > 0 || arr.length > 1) last[1] = v; else arr.push([t, v]); }
  else arr.push([t, v]);
}
function recBend(id, v) { const r = rec.live.get(id); if (r) recPoint(r.b, recRel(r), v); }
function recLegato(id, note) {
  // A legato step jumps: hold the old pitch right up to the change, then the new one.
  const r = rec.live.get(id);
  if (!r) return;
  const t = recRel(r), last = r.b[r.b.length - 1];
  if (!last || t - last[0] > 1e-4) r.b.push([t, last ? last[1] : 0]);
  r.b.push([t, note - r.p]);
}
function recExpr(id, v) { const r = rec.live.get(id); if (r) recPoint(r.m, recRel(r), v); }
// Recorded curves keep only the points needed to stay within eps of what was played
// (Ramer–Douglas–Peucker on the value), and none at all if nothing moved.
function simplifyCurve(pts, d, eps) {
  const q = pts.filter((x) => x[0] <= d + 1e-6);
  if (!q.length || q.every((x) => Math.abs(x[1]) < 0.01)) return null;
  if (q.length < 3) return q.map((x) => [x[0], x[1]]);
  const keep = new Uint8Array(q.length);
  keep[0] = keep[q.length - 1] = 1;
  const stack = [[0, q.length - 1]];
  while (stack.length) {
    const [i, j] = stack.pop();
    const a = q[i], b = q[j], span = b[0] - a[0];
    let worst = 0, wi = -1;
    for (let k = i + 1; k < j; k++) {
      const v = span > 1e-9 ? a[1] + ((b[1] - a[1]) * (q[k][0] - a[0])) / span : a[1];
      const dv = Math.abs(q[k][1] - v);
      if (dv > worst) { worst = dv; wi = k; }
    }
    if (wi >= 0 && worst > eps) { keep[wi] = 1; stack.push([i, wi], [wi, j]); }
  }
  return q.filter((_, k) => keep[k]).map((x) => [x[0], x[1]]);
}
function recNoteOff(id) {
  const r = rec.live.get(id);
  if (!r) return;
  rec.live.delete(id);
  let d = Math.max(1 / 32, recRel(r));
  if (r.s + d > songLen()) d = Math.max(1 / 32, songLen() - r.s);
  song.notes.push({ id: ++noteSeq, s: r.s, d, p: r.p, v: r.v, b: simplifyCurve(r.b, d, 0.02), m: simplifyCurve(r.m, d, 0.01) });
  songChanged(true);
}

/* ---------- toolbar, lane bar and view ---------- */
const ICON_PLAY = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 5l12 7-12 7z" fill="currentColor"/></svg>';
const ICON_STOP = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="6" y="6" width="12" height="12" rx="1.5" fill="currentColor"/></svg>';
function updateTransport() {
  const play = $('rPlay');
  play.innerHTML = roll.playing ? ICON_STOP : ICON_PLAY;
  play.setAttribute('aria-label', roll.playing ? 'Stop' : 'Play');
  play.title = roll.playing ? 'Stop (Space)' : 'Play (Space)';
  $('rRec').setAttribute('aria-pressed', String(recording()));
  const fr = $('fabRoll');
  fr.classList.toggle('live', roll.playing);
  fr.classList.toggle('rec', recording());
  fr.setAttribute('aria-label', 'Open piano roll' + (recording() ? ' (recording)' : roll.playing ? ' (playing)' : ''));
  $('rMetro').setAttribute('aria-pressed', String(song.metro));
  $('rBpm').firstChild.textContent = String(song.bpm);
  $('rBars').firstChild.textContent = String(song.bars);
  $('rBars').querySelector('small').textContent = song.bars === 1 ? 'bar' : 'bars';
  $('rSnap').firstChild.textContent = SNAPS[song.snap][1];
  for (const t of ['draw', 'select', 'bend']) $('tool-' + t).setAttribute('aria-pressed', String(rollUi.tool === t));
  const open = laneOpen();
  for (const b of laneBar.querySelectorAll('[data-lane]')) {
    const on = open && b.dataset.lane === rollUi.lane;
    b.setAttribute('aria-pressed', String(on));
    b.title = on ? 'Tap again to fold the lane away' : '';
  }
  $('laneRange').hidden = !open || rollUi.lane !== 'bend';
  $('laneReset').hidden = !open;
  $('laneRange').textContent = '±' + rollUi.range + ' st';
  updateRollButtons();
}
function updateRollButtons() {
  $('rUndo').disabled = !undoStack.length;
  $('rRedo').disabled = !redoStack.length;
  $('rDel').disabled = !roll.sel.size;
  $('rQuant').disabled = !song.notes.length;
  $('laneReset').innerHTML = roll.sel.size ? '<span class="l">Reset selected</span><span class="s">Reset sel.</span>' : 'Reset all';
}
function setTempo(v, fromSlider) {
  v = clamp(Math.round(v), 40, 240);
  if (v === song.bpm) return;
  if (roll.playing) { roll.posB = playBeat(); roll.posT = performance.now(); }
  song.bpm = v;
  if (audio.send) audio.send({ t: 'tempo', bpm: v });
  if (roll.playing) syncPlayhead();
  if (!fromSlider && refs.arpBpm) refs.arpBpm.sync();
  syncArp(true);
  updateTransport();
  saveSoon();
}
function dragNumber(btn, get, set, perPx, hint) {
  let st = null;
  btn.addEventListener('pointerdown', (e) => {
    e.preventDefault();
    try { btn.setPointerCapture(e.pointerId); } catch (_) { /* fine */ }
    st = { y: e.clientY, x: e.clientX, v: get(), moved: false };
  });
  btn.addEventListener('pointermove', (e) => {
    if (!st) return;
    const d = (st.y - e.clientY) + (e.clientX - st.x) * 0.5;
    if (Math.abs(d) > 3) st.moved = true;
    if (st.moved) set(st.v + d * perPx);
  });
  const end = () => { if (st && !st.moved) toast(hint); st = null; };
  btn.addEventListener('pointerup', end);
  btn.addEventListener('pointercancel', () => { st = null; });
  btn.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowUp' || e.key === 'ArrowRight') { e.preventDefault(); set(get() + 1); }
    if (e.key === 'ArrowDown' || e.key === 'ArrowLeft') { e.preventDefault(); set(get() - 1); }
  });
}
function setView(v) {
  roll.view = v;
  stage.dataset.view = v;
  rollEl.hidden = v === 'keys';
  $('rKeys').setAttribute('aria-pressed', String(v === 'split'));
  updateFabs();
  rHint.hidden = !song.example;
  updateTransport();
  syncPlayhead();
  requestAnimationFrame(() => {
    resize();
    resizeRoll();
    // The keyboard was not drawn while the roll covered it.
    if (v !== 'roll') { repaintAll = true; requestDraw(); }
  });
}
function openRoll() {
  const r = stage.getBoundingClientRect();
  setView(r.height >= 640 && r.width >= 600 ? 'split' : 'roll');
}
$('fabRoll').addEventListener('click', openRoll);
$('rPlay').addEventListener('click', () => (roll.playing ? stopTransport() : startTransport(false)));
$('rRec').addEventListener('click', () => {
  if (!roll.playing) startTransport(true);
  else if (roll.rec) finishRecording();
  else startRecording();
});
$('rMetro').addEventListener('click', () => {
  song.metro = !song.metro;
  if (audio.send) audio.send({ t: 'metro', on: song.metro ? 1 : 0 });
  updateTransport();
  saveSoon();
});
dragNumber($('rBpm'), () => song.bpm, (v) => setTempo(v), 0.25, 'Drag up or down on the tempo to change it');
$('rBars').addEventListener('click', () => {
  song.bars = BARS[(BARS.indexOf(song.bars) + 1) % BARS.length];
  if (roll.from >= songLen()) roll.from = 0;
  sendSeqNow();
  clampView();
  updateTransport();
  requestRollDraw();
  saveSoon();
});
$('rSnap').addEventListener('click', () => {
  song.snap = (song.snap + 1) % SNAPS.length;
  updateTransport();
  requestRollDraw();
  saveSoon();
});
const TIPS = {
  draw: 'Draw: tap to add a note or remove one, drag to move or stretch it',
  select: 'Select: tap notes to pick them, or drag a box around several. The lane then edits just those.',
  bend: 'Bend: drag along a note to draw its own pitch bend. Drag empty space to scroll.',
  'lane-bend': 'Bend lane: draw across notes to bend them, or select notes first to bend only those',
  'lane-mod': 'Mod lane: each note’s slide, as if your finger moved up and down. Where it goes is set on the Mod page.',
};
const tipsShown = new Set(['draw', 'lane-vel']);
function tipOnce(key) {
  if (tipsShown.has(key) || !TIPS[key]) return;
  tipsShown.add(key);
  toast(TIPS[key]);
}
for (const t of ['draw', 'select', 'bend']) {
  $('tool-' + t).addEventListener('click', () => {
    if (rollUi.tool !== t) tipOnce(t);
    rollUi.tool = t;
    updateTransport();
    saveSoon();
  });
}
$('rUndo').addEventListener('click', undo);
$('rRedo').addEventListener('click', redo);
$('rQuant').addEventListener('click', quantize);
$('rDel').addEventListener('click', deleteSelected);
$('rNew').addEventListener('click', newPattern);
$('rKeys').addEventListener('click', () => setView(roll.view === 'split' ? 'roll' : 'split'));
$('rPanel').addEventListener('click', () => setPanel(panel.hidden));
$('rClose').addEventListener('click', () => setView('keys'));
for (const b of laneBar.querySelectorAll('[data-lane]')) {
  b.addEventListener('click', () => {
    if (laneOpen() && rollUi.lane === b.dataset.lane) rollUi.laneOpen = false;
    else { rollUi.lane = b.dataset.lane; rollUi.laneOpen = true; tipOnce('lane-' + b.dataset.lane); }
    updateTransport();
    if (roll.view !== 'keys') resizeRoll();
    saveSoon();
  });
}
$('laneRange').addEventListener('click', () => { rollUi.range = rollUi.range === 2 ? 12 : 2; updateTransport(); requestRollDraw(); saveSoon(); });
$('laneReset').addEventListener('click', resetLane);
new ResizeObserver(() => { if (roll.view !== 'keys') requestAnimationFrame(resizeRoll); }).observe($('rwrap'));
function spaceIsTransport(e) {
  // Space plays and stops while the roll is open, even with a roll button focused;
  // inside the controls panel it keeps working the focused control.
  const t = e.target;
  return roll.view !== 'keys' && e.code === 'Space' && !(e.metaKey || e.ctrlKey || e.altKey) &&
    !(t && t.closest && (t.closest('.panel') || t.closest('input, textarea, select, [contenteditable]')));
}
function nudge(db, dp) {
  const sel = selected();
  if (!sel.length) return;
  for (const n of sel) {
    if (n.s + db < 0) db = -n.s;
    if (n.p + dp > 127) dp = 127 - n.p;
    if (n.p + dp < 0) dp = -n.p;
  }
  if (!db && !dp) return;
  const before = notesJson();
  for (const n of sel) { n.s += db; n.p += dp; }
  if (dp && sel.length === 1) previewNote(sel[0].p, sel[0].v);
  songChanged(true);
  commitUndo(before);
}
window.addEventListener('keyup', (e) => { if (spaceIsTransport(e)) e.preventDefault(); });
function rollKeys(e) {
  if (roll.view === 'keys') return false;
  const t = e.target, typing = t && (t.isContentEditable || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || (t.tagName === 'INPUT' && t.type !== 'range'));
  if (typing) return false;
  const mod = e.metaKey || e.ctrlKey;
  if (spaceIsTransport(e)) {
    e.preventDefault();
    if (!e.repeat) (roll.playing ? stopTransport() : startTransport(false));
    return true;
  }
  const arrows = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] }[e.key];
  if (arrows && roll.sel.size && !mod && !(t && (t.tagName === 'INPUT' || t.id === 'rBpm'))) {
    e.preventDefault();
    nudge(arrows[0] * (snapStep() || 0.25), arrows[1] * (e.shiftKey ? 12 : 1));
    return true;
  }
  if ((e.key === 'Delete' || e.key === 'Backspace') && roll.sel.size) { e.preventDefault(); deleteSelected(); return true; }
  if (mod && e.code === 'KeyZ') { e.preventDefault(); if (e.shiftKey) redo(); else undo(); return true; }
  if (mod && e.code === 'KeyY') { e.preventDefault(); redo(); return true; }
  if (mod && e.code === 'KeyA') { e.preventDefault(); roll.sel = new Set(song.notes.map((n) => n.id)); updateRollButtons(); requestRollDraw(); return true; }
  if (e.key === 'Escape' && panel.hidden && roll.sel.size) { roll.sel.clear(); updateRollButtons(); requestRollDraw(); return true; }
  return false;
}
if (window.matchMedia && !matchMedia('(pointer: coarse)').matches) {
  rHint.textContent = 'Example pattern: press play or Space to hear it. Scroll with the wheel; Ctrl+wheel zooms time and Alt+wheel zooms pitch. Drag the ruler or the keys to scroll too. New clears it.';
}
rHint.hidden = !song.example;
updateTransport();
