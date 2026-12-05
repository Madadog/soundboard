class FM2OpEngine {
  // Two-operator phase-modulation voice bank with a per-voice LFO, an arpeggiator and a
  // pattern sequencer whose notes carry their own pitch-bend and slide curves.
  // Op 2 (modulator, with 2-sample averaged self-feedback) -> Op 1 (carrier).
  // Runs unchanged inside an AudioWorkletProcessor or a ScriptProcessorNode.
  constructor(sr, maxVoices) {
    this.sr = sr;
    this.N = 4096;
    this.tabs = FM2OpEngine.makeTables(this.N);
    this.voices = [];
    const nv = maxVoices || 16;
    for (let i = 0; i < nv; i++) {
      this.voices.push({
        id: 0, note: 60, vel: 1, active: false, gate: false, age: 0,
        cph: 0, mph: 0, y1: 0, y2: 0, aL: 0, aS: 0, mL: 0, mS: 0,
        amp: 0, gain: 0, idxS: 1, idx: 0, ex: 0, exT: 0, bend: 0, bendT: 0,
        lph: 0, sh: 0, t: 0
      });
    }
    this.age = 0;
    this.p = {
      mCoarse: 1, mFine: 0, mWave: 0, mIndex: 2, mFb: 0,
      mA: 0, mD: 1, mS: 0.2, mR: 0.5, mVel: 0.5, mKey: 0.5,
      cCoarse: 1, cFine: 0, cWave: 0, cA: 0.002, cD: 2, cS: 0.3, cR: 0.5, cVel: 0.5,
      lWave: 0, lRate: 5, lDelay: 0, lSync: 1, lPitch: 0, lIndex: 0, lAmp: 0,
      sIndex: 0, sVib: 0, sPitch: 0, sFb: 0, sAmp: 0, sRate: 0,
      tune: 440, vol: 0.8, rev: 0.2
    };
    // Arpeggiator: div = steps per beat, swing = share of a step pair given to the first step.
    this.a = { on: 0, pat: 0, bpm: 120, div: 4, oct: 1, gate: 0.55, swing: 0.5, latch: 0 };
    this.held = [];
    this.ord = 0;
    this.arpN = 0;
    this.arpT = 0;
    this.arpOff = -1;
    this.arpVid = 0;
    this.arpSeq = 0;
    this.arpEx = 0;
    this.arpLast = -1;
    this.emit = null;
    this.bpm = 120;
    // Sequencer: notes are { id, s: start beat, d: length, p: pitch, v: velocity,
    // b: [[beat, semitones], ...], m: [[beat, slide], ...] } with curve times relative to s.
    this.sq = { notes: [], len: 16, playing: false, pos: 0, live: [], n: 0, tick: 0 };
    this.metro = 0;
    this.clk = 0;
    this.clkF = 1000;
    this.clkPh = 0;
    this.clkDecay = Math.exp(-1 / (0.018 * sr));
    this.gph = 0;
    this.dcX = 0;
    this.dcY = 0;
    this.dcR = 1 - (2 * Math.PI * 6) / sr;
    // Output stage: volume and reverb send are smoothed per block; a peak limiter follows.
    this.volG = 0.8;
    this.revG = 0.072;
    this.limEnv = 0;
    this.limG = 1;
    this.limRel = Math.exp(-1 / (0.2 * sr));
    this.limAtk = 1 - Math.exp(-1 / (0.0015 * sr));
    this.initReverb(sr);
    this.derive();
  }

  // Reverb: 11 ms predelay, two Schroeder allpasses for diffusion, then an 8-line feedback
  // delay network (Hadamard mixing, one-pole damping in each line, RT60 about 2.2 s).
  // It costs a few dozen operations a sample and is skipped entirely once its tail has died.
  initReverb(sr) {
    const k = sr / 48000;
    const len = (d) => Math.max(8, Math.round(d * k));
    this.rvB = [1201, 1373, 1601, 1777, 1997, 2203, 2411, 2683].map((d) => new Float32Array(len(d)));
    this.rvP = new Int32Array(8);
    this.rvL = new Float64Array(8);
    this.rvG = new Float64Array(8);
    for (let i = 0; i < 8; i++) this.rvG[i] = Math.pow(10, (-3 * this.rvB[i].length) / (2.2 * sr));
    this.rvDamp = 0.4;
    this.pdB = new Float32Array(len(528));
    this.pdP = 0;
    this.apB1 = new Float32Array(len(227));
    this.apB2 = new Float32Array(len(341));
    this.apP1 = 0;
    this.apP2 = 0;
    this.rvIdle = true;
    this.rvQuiet = 0;
  }

  clearReverb() {
    for (let i = 0; i < 8; i++) { this.rvB[i].fill(0); this.rvL[i] = 0; }
    this.pdB.fill(0);
    this.apB1.fill(0);
    this.apB2.fill(0);
  }

  // OPL2-style operator waveforms: sine, half-sine, abs-sine, quarter (pulse) sine.
  static makeTables(N) {
    const out = [];
    for (let w = 0; w < 4; w++) {
      const t = new Float32Array(N + 2);
      for (let i = 0; i < N; i++) {
        const x = i / N;
        const s = Math.sin(2 * Math.PI * x);
        let v = s;
        if (w === 1) v = x < 0.5 ? s : 0;
        else if (w === 2) v = Math.abs(s);
        else if (w === 3) {
          const f = x % 0.5;
          v = f < 0.25 ? Math.sin(2 * Math.PI * f) : 0;
        }
        t[i] = v;
      }
      t[N] = t[0];
      t[N + 1] = t[1];
      out.push(t);
    }
    return out;
  }

  // LFO shapes: sine, triangle, square, falling saw, sample and hold.
  static lfo(w, ph, sh) {
    switch (w) {
      case 1: return ph < 0.25 ? 4 * ph : ph < 0.75 ? 2 - 4 * ph : 4 * ph - 4;
      case 2: return ph < 0.5 ? 1 : -1;
      case 3: return 1 - 2 * ph;
      case 4: return sh;
      default: return Math.sin(2 * Math.PI * ph);
    }
  }

  derive() {
    const p = this.p;
    const sr = this.sr;
    const ratio = (c, f) => (c <= 0 ? 0.5 : c) * (1 + f / 100);
    // Attack is a linear ramp; decay and release are exponential, with the
    // time given as the time to fall 60 dB (T60).
    const inc = (t) => 1 / Math.max(1, Math.max(t, 0.0005) * sr);
    const coef = (t) => 1 - Math.exp(-6.907755 / Math.max(1, t * sr));
    this.mRatio = ratio(p.mCoarse, p.mFine);
    this.cRatio = ratio(p.cCoarse, p.cFine);
    this.mAI = inc(p.mA);
    this.mDC = coef(p.mD);
    this.mRC = coef(p.mR);
    this.cAI = inc(p.cA);
    this.cDC = coef(p.cD);
    this.cRC = coef(p.cR);
    this.idxC = p.mIndex / (2 * Math.PI); // radians -> cycles
    this.mT = this.tabs[p.mWave | 0] || this.tabs[0];
    this.cT = this.tabs[p.cWave | 0] || this.tabs[0];
  }

  handle(m) {
    if (!m) return;
    if (Array.isArray(m)) {
      for (let i = 0; i < m.length; i++) this.handle(m[i]);
      return;
    }
    switch (m.t) {
      case 'p':
        for (const k in m.p) if (k in this.p) this.p[k] = +m.p[k];
        this.derive();
        break;
      case 'arp': this.setArp(m.p); break;
      case 'on': this.noteOn(m.id, m.n, m.v, m.b || 0, m.e || 0, m.direct); break;
      case 'off': this.noteOff(m.id); break;
      case 'x': this.expr(m.id, m.e); break;
      case 'b': this.bend(m.id, m.b); break;
      case 'n': this.legato(m.id, m.n); break;
      case 'all': this.allOff(); break;
      case 'kill': this.kill(); break;
      case 'tempo': this.bpm = Math.max(20, Math.min(400, +m.bpm || 120)); break;
      case 'seq': this.setSeq(m.notes, m.len); break;
      case 'play': this.seqPlay(+m.pos || 0); break;
      case 'stop': this.seqStop(); break;
      case 'metro': this.metro = m.on ? 1 : 0; break;
    }
  }

  alloc() {
    const vs = this.voices;
    for (let i = 0; i < vs.length; i++) if (!vs[i].active) return vs[i];
    let best = null;
    let min = Infinity;
    for (let i = 0; i < vs.length; i++) {
      if (!vs[i].gate && vs[i].aL < min) { min = vs[i].aL; best = vs[i]; }
    }
    if (best) return best;
    min = Infinity;
    for (let i = 0; i < vs.length; i++) {
      if (vs[i].age < min) { min = vs[i].age; best = vs[i]; }
    }
    return best;
  }

  scaleIndex(v) {
    const p = this.p;
    const ks = v.note > 60 ? Math.pow(2, (-p.mKey * (v.note - 60)) / 12) : 1;
    v.idxS = (1 - p.mVel * (1 - v.vel)) * ks;
  }

  noteOn(id, note, vel, bend, ex, direct) {
    if (this.a.on && !direct) {
      // A new key after a latched chord has been let go replaces that chord.
      if (this.held.length && this.held.every((h) => !h.down)) this.held.length = 0;
      if (!this.held.length) {
        this.arpN = 0; this.arpT = 0; this.arpLast = -1;
        if (this.sq.playing) this.arpAlign();
      }
      this.held.push({ id, n: note, v: vel, ord: ++this.ord, down: true });
      this.arpEx = ex;
      return;
    }
    this.voiceOn(id, note, vel, bend, ex);
  }

  voiceOn(id, note, vel, bend, ex) {
    let v = null;
    for (let i = 0; i < this.voices.length; i++) {
      const u = this.voices[i];
      if (u.active && u.id === id) { v = u; break; }
    }
    if (!v) v = this.alloc();
    const p = this.p;
    // Restart phases only from silence, so stolen voices don't click.
    const fresh = !v.active || v.aL < 1e-3;
    v.id = id;
    v.note = note;
    v.active = true;
    v.gate = true;
    v.age = ++this.age;
    if (fresh) {
      v.cph = 0; v.mph = 0; v.y1 = 0; v.y2 = 0; v.aL = 0; v.mL = 0;
    }
    v.aS = 1;
    v.mS = 1;
    v.vel = vel < 0 ? 0 : vel > 1 ? 1 : vel;
    v.amp = 0.2 * (1 - p.cVel * (1 - v.vel));
    v.gain = v.amp;
    this.scaleIndex(v);
    v.ex = v.exT = ex;
    v.bend = v.bendT = bend;
    v.idx = this.idxC * v.idxS * Math.pow(2, p.sIndex * ex);
    v.t = 0;
    v.lph = p.lSync ? 0 : this.gph;
    v.sh = Math.random() * 2 - 1;
  }

  noteOff(id) {
    if (this.held.length) {
      for (let i = 0; i < this.held.length; i++) {
        if (this.held[i].id === id) {
          if (this.a.latch && this.a.on) this.held[i].down = false;
          else this.held.splice(i, 1);
          break;
        }
      }
      if (!this.held.length) this.arpRelease();
    }
    this.voiceOff(id);
  }

  voiceOff(id) {
    for (let i = 0; i < this.voices.length; i++) {
      const v = this.voices[i];
      if (v.active && v.gate && v.id === id) {
        v.gate = false;
        v.aS = 4;
        v.mS = 4;
      }
    }
  }

  expr(id, e) {
    e = e < -1 ? -1 : e > 1 ? 1 : e;
    for (let i = 0; i < this.held.length; i++) {
      if (this.held[i].id === id) {
        this.arpEx = e;
        for (let j = 0; j < this.voices.length; j++) {
          const v = this.voices[j];
          if (v.active && v.id < 0) v.exT = e;
        }
        break;
      }
    }
    for (let i = 0; i < this.voices.length; i++) {
      const v = this.voices[i];
      if (v.active && v.id === id) v.exT = e;
    }
  }

  bend(id, b) {
    for (let i = 0; i < this.voices.length; i++) {
      const v = this.voices[i];
      if (v.active && v.id === id) v.bendT = b;
    }
  }

  legato(id, n) {
    for (let i = 0; i < this.held.length; i++) if (this.held[i].id === id) this.held[i].n = n;
    for (let i = 0; i < this.voices.length; i++) {
      const v = this.voices[i];
      if (v.active && v.id === id) { v.note = n; this.scaleIndex(v); }
    }
  }

  allOff() {
    this.arpStop();
    for (let i = 0; i < this.voices.length; i++) {
      const v = this.voices[i];
      if (v.active) { v.gate = false; v.aS = 4; v.mS = 4; }
    }
  }

  kill() {
    this.sq.playing = false;
    this.sq.live.length = 0;
    this.held.length = 0;
    this.arpVid = 0;
    this.arpOff = -1;
    for (let i = 0; i < this.voices.length; i++) {
      const v = this.voices[i];
      v.active = false; v.gate = false; v.aL = 0; v.mL = 0; v.aS = 0; v.mS = 0;
      v.y1 = 0; v.y2 = 0;
    }
  }

  activeCount() {
    let n = 0;
    for (let i = 0; i < this.voices.length; i++) if (this.voices[i].active) n++;
    return n;
  }

  /* ---------- arpeggiator ---------- */
  setArp(p) {
    const a = this.a;
    const wasOn = a.on, wasLatch = a.latch;
    for (const k in p) if (k in a) a[k] = +p[k];
    if (wasOn && !a.on) this.arpStop();
    else if (wasLatch && !a.latch) {
      this.held = this.held.filter((h) => h.down);
      if (!this.held.length) this.arpRelease();
    }
  }

  arpStop() {
    this.held.length = 0;
    this.arpRelease();
  }

  arpRelease() {
    if (this.arpVid) {
      this.voiceOff(this.arpVid);
      if (this.emit) this.emit({ t: 'a0', id: this.arpVid });
      this.arpVid = 0;
    }
    this.arpOff = -1;
  }

  arpList() {
    const hs = this.held.slice();
    if (this.a.pat === 4) hs.sort((x, y) => x.ord - y.ord);
    else hs.sort((x, y) => x.n - y.n || x.ord - y.ord);
    const seen = {};
    const base = [];
    for (let i = 0; i < hs.length; i++) {
      if (seen[hs[i].n]) continue;
      seen[hs[i].n] = 1;
      base.push(hs[i]);
    }
    const out = [];
    const oc = Math.max(1, Math.min(4, this.a.oct | 0));
    for (let o = 0; o < oc; o++) {
      for (let i = 0; i < base.length; i++) out.push({ n: base[i].n + 12 * o, v: base[i].v });
    }
    return out;
  }

  arpPick(list) {
    const n = list.length, s = this.arpN;
    if (n === 1) return list[0];
    switch (this.a.pat) {
      case 1: return list[n - 1 - (s % n)];
      case 2: {
        const per = 2 * n - 2, k = s % per;
        return list[k < n ? k : per - k];
      }
      case 3: {
        let k = Math.floor(Math.random() * n);
        if (k === this.arpLast) k = (k + 1) % n;
        this.arpLast = k;
        return list[k];
      }
      default: return list[s % n];
    }
  }

  // Runs at the top of each block; step times are kept in exact samples so the
  // clock never drifts, and events land on the block they fall in.
  arpTick(len) {
    if (!this.a.on) return;
    if (this.arpVid && this.arpOff < len) this.arpRelease();
    if (this.held.length && this.arpT < len) {
      const a = this.a;
      const base = (this.sr * 60) / this.bpm / Math.max(1, a.div);
      const sw = a.swing < 0.5 ? 0.5 : a.swing > 0.8 ? 0.8 : a.swing;
      const step = base * 2 * (this.arpN % 2 === 0 ? sw : 1 - sw);
      const pick = this.arpPick(this.arpList());
      this.arpRelease();
      const id = -(++this.arpSeq);
      this.voiceOn(id, pick.n, pick.v, 0, this.arpEx);
      this.arpVid = id;
      const gate = a.gate < 0.05 ? 0.05 : a.gate > 1 ? 1 : a.gate;
      this.arpOff = Math.max(64, step * gate);
      this.arpT += step;
      this.arpN++;
      if (this.emit) this.emit({ t: 'a1', id, n: pick.n });
    }
    if (this.held.length) this.arpT -= len;
    if (this.arpOff >= 0) this.arpOff -= len;
  }

  // While the sequencer runs, a new arpeggio starts on the next (swung) step of the song grid.
  arpAlign() {
    const a = this.a;
    const div = Math.max(1, a.div);
    const step = 1 / div, pair = 2 * step;
    const sw = a.swing < 0.5 ? 0.5 : a.swing > 0.8 ? 0.8 : a.swing;
    const pos = this.sq.pos;
    const start = Math.floor(pos / pair + 1e-9) * pair;
    const odd = start + 2 * sw * step;
    let next = start + pair, idx = 0;
    if (pos <= start + 1e-9) next = start;
    else if (pos <= odd + 1e-9) { next = odd; idx = 1; }
    this.arpT = ((next - pos) * 60 * this.sr) / this.bpm;
    this.arpN = idx;
  }

  /* ---------- sequencer ---------- */
  static curve(pts, t) {
    if (!pts || !pts.length) return 0;
    if (t <= pts[0][0]) return pts[0][1];
    const last = pts[pts.length - 1];
    if (t >= last[0]) return last[1];
    let lo = 0, hi = pts.length - 1;
    while (hi - lo > 1) {
      const mid = (lo + hi) >> 1;
      if (pts[mid][0] <= t) lo = mid; else hi = mid;
    }
    const p = pts[lo], q = pts[hi];
    return p[1] + ((q[1] - p[1]) * (t - p[0])) / Math.max(1e-9, q[0] - p[0]);
  }

  setSeq(notes, len) {
    const q = this.sq;
    q.notes = (notes || []).filter((n) => n && n.d > 0 && n.p >= 0 && n.p <= 127).sort((x, y) => x.s - y.s);
    q.len = Math.max(0.25, +len || 16);
    if (q.pos >= q.len) q.pos %= q.len;
  }

  seqPlay(pos) {
    const q = this.sq;
    this.seqRelease();
    q.playing = true;
    q.pos = Math.max(0, pos) % q.len;
    q.tick = 0;
  }

  seqStop() {
    this.sq.playing = false;
    this.seqRelease();
  }

  seqRelease() {
    const q = this.sq;
    for (let i = 0; i < q.live.length; i++) {
      this.voiceOff(q.live[i].id);
      if (this.emit) this.emit({ t: 'a0', id: q.live[i].id });
    }
    q.live.length = 0;
  }

  seqStart(n) {
    const q = this.sq;
    const id = 0x40000000 + (++q.n % 0x3fffffff);
    this.voiceOn(id, n.p, n.v, FM2OpEngine.curve(n.b, 0), FM2OpEngine.curve(n.m, 0));
    let v = null;
    for (let i = 0; i < this.voices.length; i++) {
      if (this.voices[i].active && this.voices[i].id === id) { v = this.voices[i]; break; }
    }
    q.live.push({ id, s: n.s, end: Math.min(n.s + n.d, q.len), n, v });
    if (this.emit) this.emit({ t: 'a1', id, n: n.p, nid: n.id });
  }

  // Notes whose start falls in [lo, hi), found by binary search over the sorted list.
  seqStarts(lo, hi) {
    const ns = this.sq.notes;
    let a = 0, b = ns.length;
    while (a < b) {
      const mid = (a + b) >> 1;
      if (ns[mid].s < lo) a = mid + 1; else b = mid;
    }
    for (let i = a; i < ns.length && ns[i].s < hi; i++) this.seqStart(ns[i]);
  }

  seqClicks(lo, hi) {
    if (!this.metro) return;
    for (let k = Math.ceil(lo - 1e-9); k < hi; k++) {
      this.clk = 1;
      this.clkF = k % 4 === 0 ? 1760 : 1180;
    }
  }

  // Block-start scheduling: starts and releases land on the 128-sample block they fall in;
  // each sounding note's bend and slide curves are sampled once per block.
  seqTick(len) {
    const q = this.sq;
    if (!q.playing) return;
    const a = q.pos;
    let b = a + (this.bpm / 60 / this.sr) * len;
    for (let i = q.live.length - 1; i >= 0; i--) {
      const sv = q.live[i];
      if (sv.end < b) {
        this.voiceOff(sv.id);
        if (this.emit) this.emit({ t: 'a0', id: sv.id });
        q.live.splice(i, 1);
      }
    }
    if (b < q.len) {
      this.seqClicks(a, b);
      this.seqStarts(a, b);
    } else {
      this.seqClicks(a, q.len);
      this.seqStarts(a, q.len);
      this.seqRelease();
      b -= q.len;
      this.seqClicks(0, b);
      this.seqStarts(0, b);
    }
    const now = b >= a ? a : 0;
    for (let i = 0; i < q.live.length; i++) {
      const sv = q.live[i], v = sv.v;
      if (!v || !v.active || v.id !== sv.id) continue;
      const rel = now - sv.s;
      if (sv.n.b) v.bendT = FM2OpEngine.curve(sv.n.b, rel);
      if (sv.n.m) v.exT = FM2OpEngine.curve(sv.n.m, rel);
    }
    q.pos = b;
    if (++q.tick % 48 === 0 && this.emit) this.emit({ t: 'pos', b });
  }

  render(L, R, n) {
    for (let off = 0; off < n; off += 128) this.block(L, R, off, Math.min(128, n - off));
  }

  block(L, R, off, len) {
    const end = off + len;
    for (let i = off; i < end; i++) L[i] = 0;
    this.arpTick(len);
    this.seqTick(len);
    const p = this.p;
    const N = this.N;
    const mT = this.mT;
    const cT = this.cT;
    const sr = this.sr;
    const dt = len / sr;
    const mAI = this.mAI, mDC = this.mDC, mRC = this.mRC, mSus = p.mS;
    const cAI = this.cAI, cDC = this.cDC, cRC = this.cRC, cSus = p.cS;
    const delay = p.lDelay * sr;
    this.gph += p.lRate * dt;
    this.gph -= Math.floor(this.gph);
    let sounding = false;
    for (let vi = 0; vi < this.voices.length; vi++) {
      const v = this.voices[vi];
      if (!v.active) continue;
      sounding = true;
      // Per-block control: smoothed slide and bend, LFO, then pitch, index, level and feedback.
      v.ex += (v.exT - v.ex) * 0.3;
      v.bend += (v.bendT - v.bend) * 0.5;
      const S = v.ex;
      const Sp = S > 0 ? S : 0;
      v.lph += p.lRate * (p.sRate ? Math.pow(2, p.sRate * S) : 1) * dt;
      if (v.lph >= 1) {
        v.lph -= Math.floor(v.lph);
        v.sh = Math.random() * 2 - 1;
      }
      const lfo = FM2OpEngine.lfo(p.lWave, v.lph, v.sh);
      const fade = delay > 0 ? (v.t >= delay ? 1 : v.t / delay) : 1;
      v.t += len;
      const semis = v.note + v.bend + p.sPitch * S + ((p.lPitch * fade + p.sVib * Sp) * lfo) / 100;
      const f = p.tune * Math.pow(2, (semis - 69) / 12);
      const mInc = (f * this.mRatio) / sr;
      const cInc = (f * this.cRatio) / sr;
      let tgt = this.idxC * v.idxS * (p.sIndex ? Math.pow(2, p.sIndex * S) : 1) * (1 + p.lIndex * fade * lfo);
      if (tgt < 0) tgt = 0;
      else if (tgt > 4) tgt = 4;
      let idx = v.idx;
      const dIdx = (tgt - idx) / len;
      v.idx = tgt;
      let am = 1 + p.sAmp * S;
      if (am < 0) am = 0;
      am *= 1 - p.lAmp * fade * (0.5 - 0.5 * lfo);
      let g = v.gain;
      const gT = v.amp * am;
      const dG = (gT - g) / len;
      v.gain = gT;
      let fbA = p.mFb + p.sFb * S;
      fbA = fbA < 0 ? 0 : fbA > 1 ? 1 : fbA;
      const fb = fbA / (2 * Math.PI); // up to 2 rad, averaged over 2 samples
      let mph = v.mph, cph = v.cph, y1 = v.y1, y2 = v.y2;
      let aL = v.aL, aS = v.aS, mL = v.mL, mS = v.mS;
      for (let i = off; i < end; i++) {
        if (mS === 1) { mL += mAI; if (mL >= 1) { mL = 1; mS = 2; } }
        else if (mS === 2) mL += (mSus - mL) * mDC;
        else if (mS === 4) mL -= mL * mRC;
        if (aS === 1) { aL += cAI; if (aL >= 1) { aL = 1; aS = 2; } }
        else if (aS === 2) aL += (cSus - aL) * cDC;
        else if (aS === 4) aL -= aL * cRC;
        // modulator with feedback
        let x = mph + fb * (y1 + y2);
        x -= Math.floor(x);
        let pos = x * N;
        let k = pos | 0;
        const mo = (mT[k] + (mT[k + 1] - mT[k]) * (pos - k)) * mL;
        y2 = y1;
        y1 = mo;
        // carrier, phase-modulated by the modulator
        idx += dIdx;
        g += dG;
        x = cph + mo * idx;
        x -= Math.floor(x);
        pos = x * N;
        k = pos | 0;
        L[i] += (cT[k] + (cT[k + 1] - cT[k]) * (pos - k)) * aL * g;
        mph += mInc;
        if (mph >= 1) mph -= Math.floor(mph);
        cph += cInc;
        if (cph >= 1) cph -= Math.floor(cph);
      }
      v.mph = mph; v.cph = cph; v.y1 = y1; v.y2 = y2;
      v.aL = aL; v.aS = aS; v.mL = mL; v.mS = mS;
      if (aL < 1e-4 && (aS === 4 || (aS === 2 && cSus < 1e-4))) {
        v.active = false; v.gate = false; v.aL = 0; v.aS = 0;
      }
    }
    this.master(L, R, off, end, sounding);
  }

  // Master: DC blocker on the voice sum (abs/half-sine carriers carry DC), metronome click,
  // volume, reverb send, a linked peak limiter and a soft knee above 0.8. Nothing sounding,
  // no tail left: the block is just zeros.
  master(L, R, off, end, sounding) {
    const len = end - off;
    let clk = this.clk;
    if (!sounding && clk <= 1e-4 && this.rvIdle && Math.abs(this.dcY) < 1e-9 && this.limEnv < 1e-6) {
      this.dcX = 0; this.dcY = 0; this.limEnv = 0; this.limG = 1;
      if (R !== L) for (let i = off; i < end; i++) R[i] = 0;
      return;
    }
    const p = this.p, sr = this.sr;
    const rr = this.dcR;
    let dx = this.dcX, dy = this.dcY, cph = this.clkPh;
    const cinc = this.clkF / sr, cdec = this.clkDecay;
    let vg = this.volG;
    const vgT = p.vol < 0 ? 0 : p.vol > 1 ? 1 : p.vol, dvg = (vgT - vg) / len;
    let rg = this.revG;
    const rgT = (p.rev < 0 ? 0 : p.rev > 1 ? 1 : p.rev) * 0.36, drg = (rgT - rg) / len;
    // Wake the reverb when there is something to send it; it goes back to sleep once quiet.
    const rvOn = rgT > 1e-4 || rg > 1e-4;
    if (rvOn && (sounding || clk > 1e-4)) { this.rvIdle = false; this.rvQuiet = 0; }
    const runRv = rvOn && !this.rvIdle;
    let env = this.limEnv, lg = this.limG;
    const relC = this.limRel, atkC = this.limAtk, thr = 0.7, makeup = 1.3;
    let peakWet = 0;
    // reverb state in locals
    const B = this.rvB, b0 = B[0], b1 = B[1], b2 = B[2], b3 = B[3], b4 = B[4], b5 = B[5], b6 = B[6], b7 = B[7];
    const P = this.rvP;
    let p0 = P[0], p1 = P[1], p2 = P[2], p3 = P[3], p4 = P[4], p5 = P[5], p6 = P[6], p7 = P[7];
    const n0 = b0.length, n1 = b1.length, n2 = b2.length, n3 = b3.length, n4 = b4.length, n5 = b5.length, n6 = b6.length, n7 = b7.length;
    const G = this.rvG, g0 = G[0], g1 = G[1], g2 = G[2], g3 = G[3], g4 = G[4], g5 = G[5], g6 = G[6], g7 = G[7];
    const LP = this.rvL;
    let l0 = LP[0], l1 = LP[1], l2 = LP[2], l3 = LP[3], l4 = LP[4], l5 = LP[5], l6 = LP[6], l7 = LP[7];
    const da = this.rvDamp, hk = 0.35355339059327373;
    const pd = this.pdB, pdN = pd.length, a1 = this.apB1, a1N = a1.length, a2 = this.apB2, a2N = a2.length;
    let pp = this.pdP, q1 = this.apP1, q2 = this.apP2;
    for (let i = off; i < end; i++) {
      let x = L[i];
      if (clk > 1e-4) {
        x += Math.sin(2 * Math.PI * cph) * clk * 0.16;
        cph += cinc;
        if (cph >= 1) cph -= 1;
        clk *= cdec;
      }
      let y = x - dx + rr * dy;
      dx = x;
      dy = y;
      vg += dvg;
      rg += drg;
      const dry = y * vg;
      let l = dry, r = dry;
      if (runRv) {
        // predelay, then two allpasses
        const pin = pd[pp]; pd[pp] = dry; if (++pp === pdN) pp = 0;
        let z = a1[q1], v = pin + 0.6 * z; a1[q1] = v; let u = z - 0.6 * v; if (++q1 === a1N) q1 = 0;
        z = a2[q2]; v = u + 0.6 * z; a2[q2] = v; u = z - 0.6 * v; if (++q2 === a2N) q2 = 0;
        const inj = u * 0.5;
        const o0 = b0[p0], o1 = b1[p1], o2 = b2[p2], o3 = b3[p3], o4 = b4[p4], o5 = b5[p5], o6 = b6[p6], o7 = b7[p7];
        l0 = o0 + da * (l0 - o0); l1 = o1 + da * (l1 - o1); l2 = o2 + da * (l2 - o2); l3 = o3 + da * (l3 - o3);
        l4 = o4 + da * (l4 - o4); l5 = o5 + da * (l5 - o5); l6 = o6 + da * (l6 - o6); l7 = o7 + da * (l7 - o7);
        const h0 = l0 * g0, h1 = l1 * g1, h2 = l2 * g2, h3 = l3 * g3, h4 = l4 * g4, h5 = l5 * g5, h6 = l6 * g6, h7 = l7 * g7;
        const s0 = h0 + h1, s1 = h0 - h1, s2 = h2 + h3, s3 = h2 - h3, s4 = h4 + h5, s5 = h4 - h5, s6 = h6 + h7, s7 = h6 - h7;
        const t0 = s0 + s2, t1 = s1 + s3, t2 = s0 - s2, t3 = s1 - s3, t4 = s4 + s6, t5 = s5 + s7, t6 = s4 - s6, t7 = s5 - s7;
        b0[p0] = (t0 + t4) * hk + inj; b1[p1] = (t1 + t5) * hk + inj; b2[p2] = (t2 + t6) * hk - inj; b3[p3] = (t3 + t7) * hk - inj;
        b4[p4] = (t0 - t4) * hk + inj; b5[p5] = (t1 - t5) * hk - inj; b6[p6] = (t2 - t6) * hk + inj; b7[p7] = (t3 - t7) * hk - inj;
        if (++p0 === n0) p0 = 0; if (++p1 === n1) p1 = 0; if (++p2 === n2) p2 = 0; if (++p3 === n3) p3 = 0;
        if (++p4 === n4) p4 = 0; if (++p5 === n5) p5 = 0; if (++p6 === n6) p6 = 0; if (++p7 === n7) p7 = 0;
        const ul = o0 - o1 + o2 - o3 + o4 - o5 + o6 - o7, ur = o0 + o1 - o2 - o3 + o4 + o5 - o6 - o7;
        const aw = (ul < 0 ? -ul : ul) + (ur < 0 ? -ur : ur);
        if (aw > peakWet) peakWet = aw;
        l += ul * rg;
        r += ur * rg;
      }
      // linked peak limiter: instant peak capture, slow release, gain eased in over ~1.5 ms
      l *= makeup;
      r *= makeup;
      const al = l < 0 ? -l : l, ar = r < 0 ? -r : r, pk = al > ar ? al : ar;
      env = pk > env ? pk : env * relC;
      lg += ((env > thr ? thr / env : 1) - lg) * atkC;
      l *= lg;
      r *= lg;
      const ql = l < 0 ? -l : l;
      if (ql > 0.8) { const q = 0.8 + 0.2 * Math.tanh((ql - 0.8) / 0.2); l = l < 0 ? -q : q; }
      const qr = r < 0 ? -r : r;
      if (qr > 0.8) { const q = 0.8 + 0.2 * Math.tanh((qr - 0.8) / 0.2); r = r < 0 ? -q : q; }
      L[i] = l;
      R[i] = r;
    }
    this.dcX = dx;
    this.dcY = dy;
    this.clk = clk;
    this.clkPh = cph;
    this.volG = vgT;
    this.revG = rgT;
    this.limEnv = env < 1e-7 ? 0 : env;
    this.limG = lg;
    if (runRv) {
      P[0] = p0; P[1] = p1; P[2] = p2; P[3] = p3; P[4] = p4; P[5] = p5; P[6] = p6; P[7] = p7;
      LP[0] = l0; LP[1] = l1; LP[2] = l2; LP[3] = l3; LP[4] = l4; LP[5] = l5; LP[6] = l6; LP[7] = l7;
      this.pdP = pp; this.apP1 = q1; this.apP2 = q2;
      // Once nothing goes in and the tail is below -100 dB for ~0.1 s, stop running it.
      if (!sounding && clk <= 1e-4 && peakWet < 2e-5) {
        if (++this.rvQuiet > 40) { this.rvIdle = true; this.clearReverb(); }
      } else this.rvQuiet = 0;
    } else if (!rvOn && !this.rvIdle) { this.rvIdle = true; this.clearReverb(); }
  }
}
