//! The voice bank with a per-voice LFO, an arpeggiator and a pattern sequencer whose notes
//! carry their own pitch-bend and slide curves. There are two parts, A and B, each with its own
//! patch; every note says which parts play it (one, or both when layered), and each part's
//! voices play one of two synths, chosen by its patch: two-operator FM (op 2, the modulator,
//! with 2-sample averaged self-feedback, into op 1, the carrier), or the wavetable synth in
//! [`wt`]. The voices are shared; master volume and reverb come from part A's patch.
//! The host feeds it [`Msg`]s and drains [`Ev`]s after each render.

use crate::presets::{Patch, P};
use crate::wavetable::Tables;
use std::f64::consts::PI;
use std::sync::Arc;

pub type NoteId = i64;

/// The two parts.
pub const PARTS: usize = 2;
/// Part masks: which parts play a note.
pub const PART_A: u8 = 1;
pub const PART_B: u8 = 2;
pub const BOTH: u8 = PART_A | PART_B;

/// A pattern note as the sequencer plays it. Curve times are in beats from the note start.
#[derive(Clone, Debug, PartialEq)]
pub struct SeqNote {
    pub id: u64,
    pub s: f64,
    pub d: f64,
    pub p: i32,
    pub v: f64,
    pub b: Option<Vec<[f64; 2]>>,
    pub m: Option<Vec<[f64; 2]>>,
    /// Which parts play it ([`PART_A`], [`PART_B`] or [`BOTH`]).
    pub parts: u8,
}

/// Arpeggiator settings as the engine reads them: `div` is steps per beat, `swing` the share of
/// a step pair given to the first step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArpParams {
    pub on: bool,
    pub pat: u8,
    pub div: f64,
    pub oct: i32,
    pub gate: f64,
    pub swing: f64,
    pub latch: bool,
}

impl Default for ArpParams {
    fn default() -> Self {
        ArpParams {
            on: false,
            pat: 0,
            div: 4.0,
            oct: 1,
            gate: 0.55,
            swing: 0.5,
            latch: false,
        }
    }
}

/// Messages to the engine.
#[derive(Clone, Debug)]
pub enum Msg {
    /// Set some or all of a part's parameters (part 0 is A, 1 is B).
    Params(u8, Vec<(P, f64)>),
    /// Replace a part's whole patch.
    Patch(u8, Patch),
    Arp(ArpParams),
    On {
        id: NoteId,
        n: i32,
        v: f64,
        b: f64,
        e: f64,
        direct: bool,
        /// Which parts play it: a mask of [`PART_A`] and [`PART_B`].
        parts: u8,
    },
    Off(NoteId),
    /// Slide (expression), -1..1.
    Expr(NoteId, f64),
    /// Pitch bend in semitones.
    Bend(NoteId, f64),
    /// Legato: move a sounding note to another pitch without restarting it.
    Legato(NoteId, i32),
    AllOff,
    Kill,
    Tempo(f64),
    Seq {
        notes: Vec<Arc<SeqNote>>,
        len: f64,
    },
    Play(f64),
    Stop,
    Metro(bool),
}

/// Events from the engine.
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    /// An arpeggiator (nid None) or sequencer note started.
    NoteStart {
        id: NoteId,
        n: i32,
        nid: Option<u64>,
        /// Which parts play it.
        parts: u8,
    },
    NoteEnd {
        id: NoteId,
    },
    /// Song position in beats.
    Pos(f64),
    /// Number of sounding voices.
    Voices(usize),
}

#[derive(Clone, Default, Debug)]
pub struct Voice {
    pub id: NoteId,
    /// 0 for part A, 1 for part B.
    pub part: u8,
    pub note: f64,
    pub vel: f64,
    pub active: bool,
    pub gate: bool,
    pub age: u64,
    cph: f64,
    mph: f64,
    y1: f64,
    y2: f64,
    pub a_l: f64,
    a_s: u8,
    m_l: f64,
    m_s: u8,
    amp: f64,
    gain: f64,
    idx_s: f64,
    idx: f64,
    ex: f64,
    pub ex_t: f64,
    bend: f64,
    pub bend_t: f64,
    lph: f64,
    sh: f64,
    t: f64,
    wt: wt::WtState,
}

#[derive(Clone, Debug)]
struct Held {
    id: NoteId,
    n: f64,
    v: f64,
    parts: u8,
    ord: u64,
    down: bool,
}

struct Live {
    id: NoteId,
    s: f64,
    end: f64,
    n: Arc<SeqNote>,
    /// Its voice in each part.
    v: [Option<usize>; PARTS],
}

/// What [`Engine::derive`] works out from a part's patch.
#[derive(Clone, Default)]
struct Derived {
    m_ratio: f64,
    c_ratio: f64,
    m_ai: f64,
    m_dc: f64,
    m_rc: f64,
    c_ai: f64,
    c_dc: f64,
    c_rc: f64,
    idx_c: f64,
    m_t: usize,
    c_t: usize,
    wtd: wt::WtDerived,
}

/// Masks to part indices.
pub fn parts_of(mask: u8) -> impl Iterator<Item = usize> {
    let mask = if mask & BOTH == 0 { PART_A } else { mask & BOTH };
    (0..PARTS).filter(move |i| mask & (1 << i) != 0)
}

struct Seq {
    notes: Vec<Arc<SeqNote>>,
    len: f64,
    playing: bool,
    pos: f64,
    live: Vec<Live>,
    n: u64,
    tick: u64,
}

const N: usize = 4096;

pub struct Engine {
    pub sr: f64,
    tabs: Vec<Vec<f32>>,
    pub voices: Vec<Voice>,
    age: u64,
    /// Each part's patch.
    pub p: [Patch; PARTS],
    pub a: ArpParams,
    held: Vec<Held>,
    ord: u64,
    arp_n: u64,
    arp_t: f64,
    arp_off: f64,
    arp_vid: NoteId,
    arp_seq: i64,
    arp_ex: f64,
    arp_last: i64,
    pub bpm: f64,
    sq: Seq,
    metro: bool,
    clk: f64,
    clk_f: f64,
    clk_ph: f64,
    clk_decay: f64,
    /// Each part's free-running LFO phase, for voices without key sync.
    gph: [f64; PARTS],
    dc_x: f64,
    dc_y: f64,
    dc_r: f64,
    vol_g: f64,
    rev_g: f64,
    lim_env: f64,
    lim_g: f64,
    lim_rel: f64,
    lim_atk: f64,
    // reverb
    rv_b: [Vec<f32>; 8],
    rv_p: [usize; 8],
    rv_l: [f64; 8],
    rv_g: [f64; 8],
    rv_damp: f64,
    pd_b: Vec<f32>,
    pd_p: usize,
    ap_b1: Vec<f32>,
    ap_b2: Vec<f32>,
    ap_p1: usize,
    ap_p2: usize,
    pub rv_idle: bool,
    rv_quiet: u32,
    d: [Derived; PARTS],
    wtabs: Option<&'static Tables>,
    rng: u64,
    /// Events since the host last drained them.
    pub events: Vec<Ev>,
}

fn make_tables() -> Vec<Vec<f32>> {
    // OPL2-style operator waveforms: sine, half-sine, abs-sine, quarter (pulse) sine.
    let mut out = Vec::with_capacity(4);
    for w in 0..4 {
        let mut t = vec![0f32; N + 2];
        for (i, slot) in t.iter_mut().take(N).enumerate() {
            let x = i as f64 / N as f64;
            let s = (2.0 * PI * x).sin();
            let v = match w {
                1 => {
                    if x < 0.5 {
                        s
                    } else {
                        0.0
                    }
                }
                2 => s.abs(),
                3 => {
                    let f = x % 0.5;
                    if f < 0.25 {
                        (2.0 * PI * f).sin()
                    } else {
                        0.0
                    }
                }
                _ => s,
            };
            *slot = v as f32;
        }
        t[N] = t[0];
        t[N + 1] = t[1];
        out.push(t);
    }
    out
}

/// LFO shapes: sine, triangle, square, falling saw, sample and hold.
pub fn lfo_shape(w: i32, ph: f64, sh: f64) -> f64 {
    match w {
        1 => {
            if ph < 0.25 {
                4.0 * ph
            } else if ph < 0.75 {
                2.0 - 4.0 * ph
            } else {
                4.0 * ph - 4.0
            }
        }
        2 => {
            if ph < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        3 => 1.0 - 2.0 * ph,
        4 => sh,
        _ => (2.0 * PI * ph).sin(),
    }
}

/// Linear interpolation through a curve of [time, value] points, holding the ends.
pub fn curve(pts: &[[f64; 2]], t: f64) -> f64 {
    if pts.is_empty() {
        return 0.0;
    }
    if t <= pts[0][0] {
        return pts[0][1];
    }
    let last = pts[pts.len() - 1];
    if t >= last[0] {
        return last[1];
    }
    let (mut lo, mut hi) = (0usize, pts.len() - 1);
    while hi - lo > 1 {
        let mid = (lo + hi) >> 1;
        if pts[mid][0] <= t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (p, q) = (pts[lo], pts[hi]);
    p[1] + ((q[1] - p[1]) * (t - p[0])) / (q[0] - p[0]).max(1e-9)
}

fn curve_opt(c: &Option<Vec<[f64; 2]>>, t: f64) -> f64 {
    c.as_deref().map_or(0.0, |c| curve(c, t))
}

impl Engine {
    pub fn new(sr: f64, max_voices: usize) -> Engine {
        let k = sr / 48000.0;
        let len = |d: f64| ((d * k).round() as usize).max(8);
        let rv_b: [Vec<f32>; 8] = [1201.0, 1373.0, 1601.0, 1777.0, 1997.0, 2203.0, 2411.0, 2683.0].map(|d| vec![0f32; len(d)]);
        let mut rv_g = [0f64; 8];
        for i in 0..8 {
            rv_g[i] = 10f64.powf((-3.0 * rv_b[i].len() as f64) / (2.2 * sr));
        }
        let mut e = Engine {
            sr,
            tabs: make_tables(),
            voices: vec![
                Voice {
                    note: 60.0,
                    vel: 1.0,
                    idx_s: 1.0,
                    ..Default::default()
                };
                max_voices.max(1)
            ],
            age: 0,
            p: [Patch::engine_initial(); PARTS],
            a: ArpParams {
                on: false,
                pat: 0,
                div: 4.0,
                oct: 1,
                gate: 0.55,
                swing: 0.5,
                latch: false,
            },
            held: Vec::new(),
            ord: 0,
            arp_n: 0,
            arp_t: 0.0,
            arp_off: -1.0,
            arp_vid: 0,
            arp_seq: 0,
            arp_ex: 0.0,
            arp_last: -1,
            bpm: 120.0,
            sq: Seq {
                notes: Vec::new(),
                len: 16.0,
                playing: false,
                pos: 0.0,
                live: Vec::new(),
                n: 0,
                tick: 0,
            },
            metro: false,
            clk: 0.0,
            clk_f: 1000.0,
            clk_ph: 0.0,
            clk_decay: (-1.0 / (0.018 * sr)).exp(),
            gph: [0.0; PARTS],
            dc_x: 0.0,
            dc_y: 0.0,
            dc_r: 1.0 - (2.0 * PI * 6.0) / sr,
            vol_g: 0.8,
            rev_g: 0.072,
            lim_env: 0.0,
            lim_g: 1.0,
            lim_rel: (-1.0 / (0.2 * sr)).exp(),
            lim_atk: 1.0 - (-1.0 / (0.0015 * sr)).exp(),
            rv_b,
            rv_p: [0; 8],
            rv_l: [0.0; 8],
            rv_g,
            rv_damp: 0.4,
            pd_b: vec![0f32; len(528.0)],
            pd_p: 0,
            ap_b1: vec![0f32; len(227.0)],
            ap_b2: vec![0f32; len(341.0)],
            ap_p1: 0,
            ap_p2: 0,
            rv_idle: true,
            rv_quiet: 0,
            d: Default::default(),
            wtabs: None,
            rng: 0x9E37_79B9_7F4A_7C15,
            events: Vec::with_capacity(64),
        };
        for i in 0..PARTS {
            e.derive(i);
        }
        e
    }

    fn random(&mut self) -> f64 {
        // xorshift64*
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        ((x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64) / ((1u64 << 53) as f64)
    }

    fn clear_reverb(&mut self) {
        for i in 0..8 {
            self.rv_b[i].fill(0.0);
            self.rv_l[i] = 0.0;
        }
        self.pd_b.fill(0.0);
        self.ap_b1.fill(0.0);
        self.ap_b2.fill(0.0);
    }

    fn derive(&mut self, part: usize) {
        let p = &self.p[part];
        let sr = self.sr;
        let mut d = Derived::default();
        let ratio = |c: f64, f: f64| (if c <= 0.0 { 0.5 } else { c }) * (1.0 + f / 100.0);
        // Attack is a linear ramp; decay and release are exponential, with the
        // time given as the time to fall 60 dB (T60).
        let inc = |t: f64| 1.0 / (t.max(0.0005) * sr).max(1.0);
        let coef = |t: f64| 1.0 - (-6.907755 / (t * sr).max(1.0)).exp();
        d.m_ratio = ratio(p[P::MCoarse], p[P::MFine]);
        d.c_ratio = ratio(p[P::CCoarse], p[P::CFine]);
        d.m_ai = inc(p[P::MA]);
        d.m_dc = coef(p[P::MD]);
        d.m_rc = coef(p[P::MR]);
        d.c_ai = inc(p[P::CA]);
        d.c_dc = coef(p[P::CD]);
        d.c_rc = coef(p[P::CR]);
        d.idx_c = p[P::MIndex] / (2.0 * PI); // radians -> cycles
        let w = |v: f64| if (0.0..4.0).contains(&v) { v as usize } else { 0 };
        d.m_t = w(p[P::MWave]);
        d.c_t = w(p[P::CWave]);
        d.wtd = wt::WtDerived::new(p, sr);
        if d.wtd.on && self.wtabs.is_none() {
            self.wtabs = Some(crate::wavetable::tables());
        }
        self.d[part] = d;
    }

    /// Whether a part plays the wavetable synth.
    pub fn wavetable(&self, part: usize) -> bool {
        self.d[part.min(PARTS - 1)].wtd.on
    }

    pub fn handle(&mut self, m: Msg) {
        match m {
            Msg::Params(part, pairs) => {
                let part = (part as usize).min(PARTS - 1);
                for (k, v) in pairs {
                    if v.is_finite() {
                        self.p[part][k] = v;
                    }
                }
                self.derive(part);
            }
            Msg::Patch(part, p) => {
                let part = (part as usize).min(PARTS - 1);
                self.p[part] = p;
                self.derive(part);
            }
            Msg::Arp(a) => self.set_arp(a),
            Msg::On { id, n, v, b, e, direct, parts } => self.note_on(id, n as f64, v, b, e, direct, parts),
            Msg::Off(id) => self.note_off(id),
            Msg::Expr(id, e) => self.expr(id, e),
            Msg::Bend(id, b) => self.bend(id, b),
            Msg::Legato(id, n) => self.legato(id, n as f64),
            Msg::AllOff => self.all_off(),
            Msg::Kill => self.kill(),
            Msg::Tempo(bpm) => self.bpm = if bpm.is_finite() && bpm != 0.0 { bpm.clamp(20.0, 400.0) } else { 120.0 },
            Msg::Seq { notes, len } => self.set_seq(notes, len),
            Msg::Play(pos) => self.seq_play(if pos.is_finite() { pos } else { 0.0 }),
            Msg::Stop => self.seq_stop(),
            Msg::Metro(on) => self.metro = on,
        }
    }

    fn alloc(&self) -> usize {
        let vs = &self.voices;
        if let Some(i) = vs.iter().position(|v| !v.active) {
            return i;
        }
        let mut best = None;
        let mut min = f64::INFINITY;
        for (i, v) in vs.iter().enumerate() {
            if !v.gate && v.a_l < min {
                min = v.a_l;
                best = Some(i);
            }
        }
        if let Some(b) = best {
            return b;
        }
        let mut min_age = u64::MAX;
        let mut best = 0;
        for (i, v) in vs.iter().enumerate() {
            if v.age < min_age {
                min_age = v.age;
                best = i;
            }
        }
        best
    }

    fn scale_index(p: &Patch, v: &mut Voice) {
        let ks = if v.note > 60.0 { 2f64.powf((-p[P::MKey] * (v.note - 60.0)) / 12.0) } else { 1.0 };
        v.idx_s = (1.0 - p[P::MVel] * (1.0 - v.vel)) * ks;
    }

    #[allow(clippy::too_many_arguments)]
    fn note_on(&mut self, id: NoteId, note: f64, vel: f64, bend: f64, ex: f64, direct: bool, parts: u8) {
        if self.a.on && !direct {
            // A new key after a latched chord has been let go replaces that chord.
            if !self.held.is_empty() && self.held.iter().all(|h| !h.down) {
                self.held.clear();
            }
            if self.held.is_empty() {
                self.arp_n = 0;
                self.arp_t = 0.0;
                self.arp_last = -1;
                if self.sq.playing {
                    self.arp_align();
                }
            }
            self.ord += 1;
            self.held.push(Held {
                id,
                n: note,
                v: vel,
                parts,
                ord: self.ord,
                down: true,
            });
            self.arp_ex = ex;
            return;
        }
        self.voices_on(id, note, vel, bend, ex, parts);
    }

    /// Start the note in each part of `parts`; its voice in each part.
    fn voices_on(&mut self, id: NoteId, note: f64, vel: f64, bend: f64, ex: f64, parts: u8) -> [Option<usize>; PARTS] {
        let mut out = [None; PARTS];
        for part in parts_of(parts) {
            out[part] = Some(self.voice_on(id, note, vel, bend, ex, part));
        }
        out
    }

    fn voice_on(&mut self, id: NoteId, note: f64, vel: f64, bend: f64, ex: f64, part: usize) -> usize {
        let vi = match self.voices.iter().position(|u| u.active && u.id == id && u.part as usize == part) {
            Some(i) => i,
            None => self.alloc(),
        };
        self.age += 1;
        let age = self.age;
        let sh = self.random() * 2.0 - 1.0;
        let seed = self.rng;
        let (idx_c, gph) = (self.d[part].idx_c, self.gph[part]);
        let p = self.p[part];
        let wtd_on = self.d[part].wtd.on;
        let v = &mut self.voices[vi];
        // Restart phases only from silence, so stolen voices don't click.
        let fresh = !v.active || v.a_l < 1e-3;
        v.id = id;
        v.part = part as u8;
        v.note = note;
        v.active = true;
        v.gate = true;
        v.age = age;
        if fresh {
            v.cph = 0.0;
            v.mph = 0.0;
            v.y1 = 0.0;
            v.y2 = 0.0;
            v.a_l = 0.0;
            v.m_l = 0.0;
            self.d[part].wtd.start(&mut v.wt, seed);
        }
        v.a_s = 1;
        v.m_s = 1;
        v.vel = vel.clamp(0.0, 1.0);
        if vel.is_nan() {
            v.vel = 0.0;
        }
        v.amp = if wtd_on {
            0.16 * (1.0 - p[P::AVel] * (1.0 - v.vel))
        } else {
            0.2 * (1.0 - p[P::CVel] * (1.0 - v.vel))
        };
        v.gain = v.amp * p[P::Lvl].clamp(0.0, 2.0);
        Self::scale_index(&p, v);
        v.ex = ex;
        v.ex_t = ex;
        v.bend = bend;
        v.bend_t = bend;
        v.idx = idx_c * v.idx_s * 2f64.powf(p[P::SIndex] * ex);
        v.t = 0.0;
        v.lph = if p[P::LSync] != 0.0 { 0.0 } else { gph };
        v.sh = sh;
        vi
    }

    fn note_off(&mut self, id: NoteId) {
        if !self.held.is_empty() {
            if let Some(i) = self.held.iter().position(|h| h.id == id) {
                if self.a.latch && self.a.on {
                    self.held[i].down = false;
                } else {
                    self.held.remove(i);
                }
            }
            if self.held.is_empty() {
                self.arp_release();
            }
        }
        self.voice_off(id);
    }

    fn voice_off(&mut self, id: NoteId) {
        for v in self.voices.iter_mut() {
            if v.active && v.gate && v.id == id {
                v.gate = false;
                v.a_s = 4;
                v.m_s = 4;
            }
        }
    }

    fn expr(&mut self, id: NoteId, e: f64) {
        let e = if e.is_nan() { 0.0 } else { e.clamp(-1.0, 1.0) };
        if self.held.iter().any(|h| h.id == id) {
            self.arp_ex = e;
            for v in self.voices.iter_mut() {
                if v.active && v.id < 0 {
                    v.ex_t = e;
                }
            }
        }
        for v in self.voices.iter_mut() {
            if v.active && v.id == id {
                v.ex_t = e;
            }
        }
    }

    fn bend(&mut self, id: NoteId, b: f64) {
        for v in self.voices.iter_mut() {
            if v.active && v.id == id {
                v.bend_t = b;
            }
        }
    }

    fn legato(&mut self, id: NoteId, n: f64) {
        for h in self.held.iter_mut() {
            if h.id == id {
                h.n = n;
            }
        }
        for v in self.voices.iter_mut() {
            if v.active && v.id == id {
                v.note = n;
                Self::scale_index(&self.p[v.part as usize], v);
            }
        }
    }

    fn all_off(&mut self) {
        self.arp_stop();
        for v in self.voices.iter_mut() {
            if v.active {
                v.gate = false;
                v.a_s = 4;
                v.m_s = 4;
            }
        }
    }

    fn kill(&mut self) {
        self.sq.playing = false;
        self.sq.live.clear();
        self.held.clear();
        self.arp_vid = 0;
        self.arp_off = -1.0;
        for v in self.voices.iter_mut() {
            v.active = false;
            v.gate = false;
            v.a_l = 0.0;
            v.m_l = 0.0;
            v.a_s = 0;
            v.m_s = 0;
            v.y1 = 0.0;
            v.y2 = 0.0;
        }
    }

    pub fn active_count(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    /* ---------- arpeggiator ---------- */
    fn set_arp(&mut self, p: ArpParams) {
        let (was_on, was_latch) = (self.a.on, self.a.latch);
        self.a = p;
        if was_on && !self.a.on {
            self.arp_stop();
        } else if was_latch && !self.a.latch {
            self.held.retain(|h| h.down);
            if self.held.is_empty() {
                self.arp_release();
            }
        }
    }

    fn arp_stop(&mut self) {
        self.held.clear();
        self.arp_release();
    }

    fn arp_release(&mut self) {
        if self.arp_vid != 0 {
            let id = self.arp_vid;
            self.voice_off(id);
            self.events.push(Ev::NoteEnd { id });
            self.arp_vid = 0;
        }
        self.arp_off = -1.0;
    }

    /// The arpeggio's notes: pitch, velocity and parts.
    fn arp_list(&self) -> Vec<(f64, f64, u8)> {
        let mut hs: Vec<&Held> = self.held.iter().collect();
        if self.a.pat == 4 {
            hs.sort_by_key(|h| h.ord);
        } else {
            hs.sort_by(|x, y| x.n.partial_cmp(&y.n).unwrap_or(std::cmp::Ordering::Equal).then(x.ord.cmp(&y.ord)));
        }
        let mut base: Vec<&Held> = Vec::new();
        for h in hs {
            if base.iter().any(|b| b.n == h.n) {
                continue;
            }
            base.push(h);
        }
        let oc = self.a.oct.clamp(1, 4);
        let mut out = Vec::with_capacity(base.len() * oc as usize);
        for o in 0..oc {
            for b in &base {
                out.push((b.n + 12.0 * o as f64, b.v, b.parts));
            }
        }
        out
    }

    fn arp_pick(&mut self, list: &[(f64, f64, u8)]) -> (f64, f64, u8) {
        let n = list.len();
        let s = self.arp_n as usize;
        if n == 1 {
            return list[0];
        }
        match self.a.pat {
            1 => list[n - 1 - (s % n)],
            2 => {
                let per = 2 * n - 2;
                let k = s % per;
                list[if k < n { k } else { per - k }]
            }
            3 => {
                let mut k = (self.random() * n as f64) as usize;
                if k as i64 == self.arp_last {
                    k = (k + 1) % n;
                }
                self.arp_last = k as i64;
                list[k]
            }
            _ => list[s % n],
        }
    }

    // Runs at the top of each block; step times are kept in exact samples so the
    // clock never drifts, and events land on the block they fall in.
    fn arp_tick(&mut self, len: usize) {
        if !self.a.on {
            return;
        }
        let lenf = len as f64;
        if self.arp_vid != 0 && self.arp_off < lenf {
            self.arp_release();
        }
        if !self.held.is_empty() && self.arp_t < lenf {
            let a = self.a;
            let base = (self.sr * 60.0) / self.bpm / a.div.max(1.0);
            let sw = a.swing.clamp(0.5, 0.8);
            let step = base * 2.0 * if self.arp_n % 2 == 0 { sw } else { 1.0 - sw };
            let list = self.arp_list();
            let pick = self.arp_pick(&list);
            self.arp_release();
            self.arp_seq += 1;
            let id = -self.arp_seq;
            let ex = self.arp_ex;
            self.voices_on(id, pick.0, pick.1, 0.0, ex, pick.2);
            self.arp_vid = id;
            let gate = a.gate.clamp(0.05, 1.0);
            self.arp_off = (step * gate).max(64.0);
            self.arp_t += step;
            self.arp_n += 1;
            self.events.push(Ev::NoteStart { id, n: pick.0 as i32, nid: None, parts: pick.2 });
        }
        if !self.held.is_empty() {
            self.arp_t -= lenf;
        }
        if self.arp_off >= 0.0 {
            self.arp_off -= lenf;
        }
    }

    // While the sequencer runs, a new arpeggio starts on the next (swung) step of the song grid.
    fn arp_align(&mut self) {
        let a = self.a;
        let div = a.div.max(1.0);
        let step = 1.0 / div;
        let pair = 2.0 * step;
        let sw = a.swing.clamp(0.5, 0.8);
        let pos = self.sq.pos;
        let start = (pos / pair + 1e-9).floor() * pair;
        let odd = start + 2.0 * sw * step;
        let mut next = start + pair;
        let mut idx = 0;
        if pos <= start + 1e-9 {
            next = start;
        } else if pos <= odd + 1e-9 {
            next = odd;
            idx = 1;
        }
        self.arp_t = ((next - pos) * 60.0 * self.sr) / self.bpm;
        self.arp_n = idx;
    }

    /* ---------- sequencer ---------- */
    fn set_seq(&mut self, notes: Vec<Arc<SeqNote>>, len: f64) {
        let q = &mut self.sq;
        let mut notes: Vec<Arc<SeqNote>> = notes.into_iter().filter(|n| n.d > 0.0 && n.p >= 0 && n.p <= 127).collect();
        notes.sort_by(|x, y| x.s.partial_cmp(&y.s).unwrap_or(std::cmp::Ordering::Equal));
        q.notes = notes;
        q.len = if len.is_finite() && len != 0.0 { len.max(0.25) } else { 16.0 };
        if q.pos >= q.len {
            q.pos %= q.len;
        }
    }

    fn seq_play(&mut self, pos: f64) {
        self.seq_release();
        let q = &mut self.sq;
        q.playing = true;
        q.pos = pos.max(0.0) % q.len;
        q.tick = 0;
    }

    fn seq_stop(&mut self) {
        self.sq.playing = false;
        self.seq_release();
    }

    fn seq_release(&mut self) {
        let live = std::mem::take(&mut self.sq.live);
        for l in &live {
            self.voice_off(l.id);
            self.events.push(Ev::NoteEnd { id: l.id });
        }
        let mut live = live;
        live.clear();
        self.sq.live = live;
    }

    fn seq_start(&mut self, n: Arc<SeqNote>) {
        self.sq.n += 1;
        let id = 0x4000_0000 + (self.sq.n % 0x3fff_ffff) as i64;
        let vi = self.voices_on(id, n.p as f64, n.v, curve_opt(&n.b, 0.0), curve_opt(&n.m, 0.0), n.parts);
        let end = (n.s + n.d).min(self.sq.len);
        self.events.push(Ev::NoteStart { id, n: n.p, nid: Some(n.id), parts: n.parts });
        self.sq.live.push(Live { id, s: n.s, end, n, v: vi });
    }

    // Notes whose start falls in [lo, hi), found by binary search over the sorted list.
    fn seq_starts(&mut self, lo: f64, hi: f64) {
        let a = self.sq.notes.partition_point(|n| n.s < lo);
        let mut i = a;
        while i < self.sq.notes.len() && self.sq.notes[i].s < hi {
            let n = self.sq.notes[i].clone();
            self.seq_start(n);
            i += 1;
        }
    }

    fn seq_clicks(&mut self, lo: f64, hi: f64) {
        if !self.metro {
            return;
        }
        let mut k = (lo - 1e-9).ceil();
        while k < hi {
            self.clk = 1.0;
            self.clk_f = if (k as i64).rem_euclid(4) == 0 { 1760.0 } else { 1180.0 };
            k += 1.0;
        }
    }

    // Block-start scheduling: starts and releases land on the 128-sample block they fall in;
    // each sounding note's bend and slide curves are sampled once per block.
    fn seq_tick(&mut self, len: usize) {
        if !self.sq.playing {
            return;
        }
        let a = self.sq.pos;
        let mut b = a + (self.bpm / 60.0 / self.sr) * len as f64;
        let mut i = self.sq.live.len();
        while i > 0 {
            i -= 1;
            if self.sq.live[i].end < b {
                let id = self.sq.live[i].id;
                self.voice_off(id);
                self.events.push(Ev::NoteEnd { id });
                self.sq.live.remove(i);
            }
        }
        let qlen = self.sq.len;
        if b < qlen {
            self.seq_clicks(a, b);
            self.seq_starts(a, b);
        } else {
            self.seq_clicks(a, qlen);
            self.seq_starts(a, qlen);
            self.seq_release();
            b -= qlen;
            self.seq_clicks(0.0, b);
            self.seq_starts(0.0, b);
        }
        let now = if b >= a { a } else { 0.0 };
        for sv in &self.sq.live {
            for vi in sv.v.iter().flatten() {
                let v = &mut self.voices[*vi];
                if !v.active || v.id != sv.id {
                    continue;
                }
                let rel = now - sv.s;
                if let Some(c) = &sv.n.b {
                    v.bend_t = curve(c, rel);
                }
                if let Some(c) = &sv.n.m {
                    v.ex_t = curve(c, rel);
                }
            }
        }
        self.sq.pos = b;
        self.sq.tick += 1;
        if self.sq.tick % 48 == 0 {
            self.events.push(Ev::Pos(b));
        }
    }

    /// Render `l.len()` frames into `l` and `r` (which must be the same length).
    pub fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(r.len());
        let mut off = 0;
        while off < n {
            let len = 128.min(n - off);
            self.block(&mut l[off..off + len], &mut r[off..off + len]);
            off += len;
        }
    }

    fn block(&mut self, l: &mut [f32], r: &mut [f32]) {
        let len = l.len();
        l.fill(0.0);
        r.fill(0.0);
        self.arp_tick(len);
        self.seq_tick(len);
        let sr = self.sr;
        let dt = len as f64 / sr;
        for (g, p) in self.gph.iter_mut().zip(&self.p) {
            *g += p[P::LRate] * dt;
            *g -= g.floor();
        }
        let mut sounding = false;
        let nf = N as f64;
        for vi in 0..self.voices.len() {
            if !self.voices[vi].active {
                continue;
            }
            sounding = true;
            // The voice's part: its patch and what was derived from it.
            let pi = (self.voices[vi].part as usize).min(PARTS - 1);
            let p = self.p[pi];
            let d = &self.d[pi];
            let lvl = p[P::Lvl].clamp(0.0, 2.0);
            let (m_ai, m_dc, m_rc, m_sus) = (d.m_ai, d.m_dc, d.m_rc, p[P::MS]);
            let (c_ai, c_dc, c_rc, c_sus) = (d.c_ai, d.c_dc, d.c_rc, p[P::CS]);
            let delay = p[P::LDelay] * sr;
            let l_rate = p[P::LRate];
            let lwave = p[P::LWave] as i32;
            let (s_rate, s_vib, s_pitch, s_index, s_amp, s_fb) = (p[P::SRate], p[P::SVib], p[P::SPitch], p[P::SIndex], p[P::SAmp], p[P::SFb]);
            let (l_pitch, l_index, l_amp, m_fb, tune) = (p[P::LPitch], p[P::LIndex], p[P::LAmp], p[P::MFb], p[P::Tune]);
            let (m_ratio, c_ratio, idx_c, m_t, c_t, wt_on) = (d.m_ratio, d.c_ratio, d.idx_c, d.m_t, d.c_t, d.wtd.on);
            let wrap_sh = {
                let v = &mut self.voices[vi];
                // Per-block control: smoothed slide and bend, LFO, then pitch, index, level and feedback.
                v.ex += (v.ex_t - v.ex) * 0.3;
                v.bend += (v.bend_t - v.bend) * 0.5;
                let s = v.ex;
                v.lph += l_rate * (if s_rate != 0.0 { 2f64.powf(s_rate * s) } else { 1.0 }) * dt;
                if v.lph >= 1.0 {
                    v.lph -= v.lph.floor();
                    true
                } else {
                    false
                }
            };
            if wrap_sh {
                let r = self.random() * 2.0 - 1.0;
                self.voices[vi].sh = r;
            }
            let mt = &self.tabs[m_t];
            let ct = &self.tabs[c_t];
            let v = &mut self.voices[vi];
            let s = v.ex;
            let sp = if s > 0.0 { s } else { 0.0 };
            let lfo = lfo_shape(lwave, v.lph, v.sh);
            let fade = if delay > 0.0 {
                if v.t >= delay {
                    1.0
                } else {
                    v.t / delay
                }
            } else {
                1.0
            };
            v.t += len as f64;
            let semis = v.note + v.bend + s_pitch * s + ((l_pitch * fade + s_vib * sp) * lfo) / 100.0;
            if let (true, Some(tabs)) = (wt_on, self.wtabs) {
                let am = (1.0 + s_amp * s).max(0.0) * (1.0 - l_amp * fade * (0.5 - 0.5 * lfo));
                let ctl = wt::Ctl {
                    semis,
                    tune,
                    s,
                    lfo: lfo * fade,
                    gain: v.amp * am * lvl,
                    s_cut: p[P::SCut],
                    s_pos: p[P::SPos],
                    l_cut: p[P::LCut],
                    l_pos: p[P::LPos],
                };
                wt::voice_block(v, &self.d[pi].wtd, tabs, l, r, &ctl, sr);
                continue;
            }
            let f = tune * 2f64.powf((semis - 69.0) / 12.0);
            let m_inc = (f * m_ratio) / sr;
            let c_inc = (f * c_ratio) / sr;
            let mut tgt = idx_c * v.idx_s * (if s_index != 0.0 { 2f64.powf(s_index * s) } else { 1.0 }) * (1.0 + l_index * fade * lfo);
            tgt = tgt.clamp(0.0, 4.0);
            let mut idx = v.idx;
            let d_idx = (tgt - idx) / len as f64;
            v.idx = tgt;
            let mut am = 1.0 + s_amp * s;
            if am < 0.0 {
                am = 0.0;
            }
            am *= 1.0 - l_amp * fade * (0.5 - 0.5 * lfo);
            let mut g = v.gain;
            let g_t = v.amp * am * lvl;
            let d_g = (g_t - g) / len as f64;
            v.gain = g_t;
            let fb_a = (m_fb + s_fb * s).clamp(0.0, 1.0);
            let fb = fb_a / (2.0 * PI); // up to 2 rad, averaged over 2 samples
            let (mut mph, mut cph, mut y1, mut y2) = (v.mph, v.cph, v.y1, v.y2);
            let (mut a_l, mut a_s, mut m_l, mut m_s) = (v.a_l, v.a_s, v.m_l, v.m_s);
            for out in l.iter_mut() {
                if m_s == 1 {
                    m_l += m_ai;
                    if m_l >= 1.0 {
                        m_l = 1.0;
                        m_s = 2;
                    }
                } else if m_s == 2 {
                    m_l += (m_sus - m_l) * m_dc;
                } else if m_s == 4 {
                    m_l -= m_l * m_rc;
                }
                if a_s == 1 {
                    a_l += c_ai;
                    if a_l >= 1.0 {
                        a_l = 1.0;
                        a_s = 2;
                    }
                } else if a_s == 2 {
                    a_l += (c_sus - a_l) * c_dc;
                } else if a_s == 4 {
                    a_l -= a_l * c_rc;
                }
                // modulator with feedback
                let mut x = mph + fb * (y1 + y2);
                x -= x.floor();
                let mut pos = x * nf;
                let mut k = (pos as usize).min(N);
                let mo = (mt[k] as f64 + (mt[k + 1] as f64 - mt[k] as f64) * (pos - k as f64)) * m_l;
                y2 = y1;
                y1 = mo;
                // carrier, phase-modulated by the modulator
                idx += d_idx;
                g += d_g;
                x = cph + mo * idx;
                x -= x.floor();
                pos = x * nf;
                k = (pos as usize).min(N);
                let o = (ct[k] as f64 + (ct[k + 1] as f64 - ct[k] as f64) * (pos - k as f64)) * a_l * g;
                *out = (*out as f64 + o) as f32;
                mph += m_inc;
                if mph >= 1.0 {
                    mph -= mph.floor();
                }
                cph += c_inc;
                if cph >= 1.0 {
                    cph -= cph.floor();
                }
            }
            v.mph = mph;
            v.cph = cph;
            v.y1 = y1;
            v.y2 = y2;
            v.a_l = a_l;
            v.a_s = a_s;
            v.m_l = m_l;
            v.m_s = m_s;
            if a_l < 1e-4 && (a_s == 4 || (a_s == 2 && c_sus < 1e-4)) {
                v.active = false;
                v.gate = false;
                v.a_l = 0.0;
                v.a_s = 0;
            }
        }
        self.master(l, r, sounding);
    }

    // Master: DC blocker on the voice sum (abs/half-sine carriers carry DC), metronome click,
    // volume, reverb send, a linked peak limiter and a soft knee above 0.8. Nothing sounding,
    // no tail left: the block is just zeros.
    fn master(&mut self, lbuf: &mut [f32], rbuf: &mut [f32], sounding: bool) {
        let len = lbuf.len();
        let mut clk = self.clk;
        if !sounding && clk <= 1e-4 && self.rv_idle && self.dc_y.abs() < 1e-9 && self.lim_env < 1e-6 {
            self.dc_x = 0.0;
            self.dc_y = 0.0;
            self.lim_env = 0.0;
            self.lim_g = 1.0;
            rbuf.fill(0.0);
            return;
        }
        let p = self.p[0];
        let sr = self.sr;
        let rr = self.dc_r;
        let (mut dx, mut dy, mut cph) = (self.dc_x, self.dc_y, self.clk_ph);
        let cinc = self.clk_f / sr;
        let cdec = self.clk_decay;
        let mut vg = self.vol_g;
        let vg_t = p[P::Vol].clamp(0.0, 1.0);
        let dvg = (vg_t - vg) / len as f64;
        let mut rg = self.rev_g;
        let rg_t = p[P::Rev].clamp(0.0, 1.0) * 0.36;
        let drg = (rg_t - rg) / len as f64;
        // Wake the reverb when there is something to send it; it goes back to sleep once quiet.
        let rv_on = rg_t > 1e-4 || rg > 1e-4;
        if rv_on && (sounding || clk > 1e-4) {
            self.rv_idle = false;
            self.rv_quiet = 0;
        }
        let run_rv = rv_on && !self.rv_idle;
        let (mut env, mut lg) = (self.lim_env, self.lim_g);
        let (rel_c, atk_c, thr, makeup) = (self.lim_rel, self.lim_atk, 0.7, 1.3);
        let mut peak_wet = 0.0f64;
        let da = self.rv_damp;
        let hk = 0.353_553_390_593_273_73;
        let mut lp = self.rv_l;
        let g = self.rv_g;
        let mut pp = self.rv_p;
        let (mut pdp, mut q1, mut q2) = (self.pd_p, self.ap_p1, self.ap_p2);
        let [b0, b1, b2, b3, b4, b5, b6, b7] = &mut self.rv_b;
        let pd = &mut self.pd_b;
        let a1 = &mut self.ap_b1;
        let a2 = &mut self.ap_b2;
        for i in 0..len {
            // Voices add mid into the left buffer and side into the right.
            let mut x = lbuf[i] as f64;
            let side = rbuf[i] as f64;
            if clk > 1e-4 {
                x += (2.0 * PI * cph).sin() * clk * 0.16;
                cph += cinc;
                if cph >= 1.0 {
                    cph -= 1.0;
                }
                clk *= cdec;
            }
            let y = x - dx + rr * dy;
            dx = x;
            dy = y;
            vg += dvg;
            rg += drg;
            let dry = y * vg;
            let (mut l, mut r) = (dry + side * vg, dry - side * vg);
            if run_rv {
                // predelay, then two allpasses
                let pin = pd[pdp] as f64;
                pd[pdp] = dry as f32;
                pdp += 1;
                if pdp == pd.len() {
                    pdp = 0;
                }
                let mut z = a1[q1] as f64;
                let mut v = pin + 0.6 * z;
                a1[q1] = v as f32;
                let mut u = z - 0.6 * v;
                q1 += 1;
                if q1 == a1.len() {
                    q1 = 0;
                }
                z = a2[q2] as f64;
                v = u + 0.6 * z;
                a2[q2] = v as f32;
                u = z - 0.6 * v;
                q2 += 1;
                if q2 == a2.len() {
                    q2 = 0;
                }
                let inj = u * 0.5;
                let o = [
                    b0[pp[0]] as f64,
                    b1[pp[1]] as f64,
                    b2[pp[2]] as f64,
                    b3[pp[3]] as f64,
                    b4[pp[4]] as f64,
                    b5[pp[5]] as f64,
                    b6[pp[6]] as f64,
                    b7[pp[7]] as f64,
                ];
                let mut h = [0f64; 8];
                for j in 0..8 {
                    lp[j] = o[j] + da * (lp[j] - o[j]);
                    h[j] = lp[j] * g[j];
                }
                let s0 = h[0] + h[1];
                let s1 = h[0] - h[1];
                let s2 = h[2] + h[3];
                let s3 = h[2] - h[3];
                let s4 = h[4] + h[5];
                let s5 = h[4] - h[5];
                let s6 = h[6] + h[7];
                let s7 = h[6] - h[7];
                let t0 = s0 + s2;
                let t1 = s1 + s3;
                let t2 = s0 - s2;
                let t3 = s1 - s3;
                let t4 = s4 + s6;
                let t5 = s5 + s7;
                let t6 = s4 - s6;
                let t7 = s5 - s7;
                b0[pp[0]] = ((t0 + t4) * hk + inj) as f32;
                b1[pp[1]] = ((t1 + t5) * hk + inj) as f32;
                b2[pp[2]] = ((t2 + t6) * hk - inj) as f32;
                b3[pp[3]] = ((t3 + t7) * hk - inj) as f32;
                b4[pp[4]] = ((t0 - t4) * hk + inj) as f32;
                b5[pp[5]] = ((t1 - t5) * hk - inj) as f32;
                b6[pp[6]] = ((t2 - t6) * hk + inj) as f32;
                b7[pp[7]] = ((t3 - t7) * hk - inj) as f32;
                let lens = [b0.len(), b1.len(), b2.len(), b3.len(), b4.len(), b5.len(), b6.len(), b7.len()];
                for j in 0..8 {
                    pp[j] += 1;
                    if pp[j] == lens[j] {
                        pp[j] = 0;
                    }
                }
                let ul = o[0] - o[1] + o[2] - o[3] + o[4] - o[5] + o[6] - o[7];
                let ur = o[0] + o[1] - o[2] - o[3] + o[4] + o[5] - o[6] - o[7];
                let aw = ul.abs() + ur.abs();
                if aw > peak_wet {
                    peak_wet = aw;
                }
                l += ul * rg;
                r += ur * rg;
            }
            // linked peak limiter: instant peak capture, slow release, gain eased in over ~1.5 ms
            l *= makeup;
            r *= makeup;
            let pk = l.abs().max(r.abs());
            env = if pk > env { pk } else { env * rel_c };
            lg += ((if env > thr { thr / env } else { 1.0 }) - lg) * atk_c;
            l *= lg;
            r *= lg;
            let ql = l.abs();
            if ql > 0.8 {
                let q = 0.8 + 0.2 * ((ql - 0.8) / 0.2).tanh();
                l = if l < 0.0 { -q } else { q };
            }
            let qr = r.abs();
            if qr > 0.8 {
                let q = 0.8 + 0.2 * ((qr - 0.8) / 0.2).tanh();
                r = if r < 0.0 { -q } else { q };
            }
            lbuf[i] = l as f32;
            rbuf[i] = r as f32;
        }
        self.dc_x = dx;
        self.dc_y = dy;
        self.clk = clk;
        self.clk_ph = cph;
        self.vol_g = vg_t;
        self.rev_g = rg_t;
        self.lim_env = if env < 1e-7 { 0.0 } else { env };
        self.lim_g = lg;
        if run_rv {
            self.rv_p = pp;
            self.rv_l = lp;
            self.pd_p = pdp;
            self.ap_p1 = q1;
            self.ap_p2 = q2;
            // Once nothing goes in and the tail is below -100 dB for ~0.1 s, stop running it.
            if !sounding && clk <= 1e-4 && peak_wet < 2e-5 {
                self.rv_quiet += 1;
                if self.rv_quiet > 40 {
                    self.rv_idle = true;
                    self.clear_reverb();
                }
            } else {
                self.rv_quiet = 0;
            }
        } else if !rv_on && !self.rv_idle {
            self.rv_idle = true;
            self.clear_reverb();
        }
    }
}

#[cfg(test)]
mod tests;
pub mod wt;
