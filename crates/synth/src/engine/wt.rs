//! The wavetable voice: two oscillators reading morphable, mipmapped wavetables with cubic
//! interpolation, each a stack of up to seven detuned copies ("super") spread across the stereo
//! field, oscillator 2 optionally phase-modulating oscillator 1, then two multimode
//! state-variable filters in series or parallel. A mod envelope sweeps the filters and the
//! wavetable position; the amp envelope shapes the level.
//!
//! Voices add their mid signal into the left buffer and their side signal into the right; the
//! master section turns that back into left and right.

#![allow(clippy::needless_range_loop)] // the unison loops index several parallel arrays

use super::Voice;
use crate::presets::{Patch, P};
use crate::wavetable::{level_for, read, Tables, FRAMES};
use std::f64::consts::PI;

pub const MAX_UNI: usize = 7;
/// Filter coefficients are recomputed this often (samples), following the mod envelope.
const SUB: usize = 16;

#[derive(Clone, Default, Debug)]
pub struct WtState {
    ph: [[f64; MAX_UNI]; 2],
    /// Per filter: integrator states for left (or mono) and right.
    fs: [[f64; 4]; 2],
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Env {
    pub ai: f64,
    pub dc: f64,
    pub rc: f64,
    pub sus: f64,
}

impl Env {
    fn new(a: f64, d: f64, s: f64, r: f64, sr: f64) -> Env {
        let inc = |t: f64| 1.0 / (t.max(0.0005) * sr).max(1.0);
        let coef = |t: f64| 1.0 - (-6.907755 / (t * sr).max(1.0)).exp();
        Env {
            ai: inc(a),
            dc: coef(d),
            rc: coef(r),
            sus: s,
        }
    }
    /// One sample of the envelope: stage 1 attack, 2 decay/sustain, 4 release.
    #[inline]
    fn step(&self, l: &mut f64, s: &mut u8) {
        match *s {
            1 => {
                *l += self.ai;
                if *l >= 1.0 {
                    *l = 1.0;
                    *s = 2;
                }
            }
            2 => *l += (self.sus - *l) * self.dc,
            4 => *l -= *l * self.rc,
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Default, Debug)]
struct Osc {
    table: usize,
    semi: f64,
    lvl: f64,
    pos: f64,
    n: usize,
    ratio: [f64; MAX_UNI],
    mid: [f64; MAX_UNI],
    side: [f64; MAX_UNI],
}

#[derive(Clone, Copy, Default, Debug)]
struct Filt {
    /// 0 off, 1 low-pass, 2 band-pass, 3 high-pass, 4 notch.
    mode: u8,
    cut: f64,
    k: f64,
    env: f64,
    key: f64,
}

/// The wavetable patch, worked out once per parameter change.
#[derive(Clone, Default, Debug)]
pub struct WtDerived {
    pub on: bool,
    osc: [Osc; 2],
    fm: f64,
    stereo: bool,
    filt: [Filt; 2],
    parallel: bool,
    pub menv: Env,
    pub aenv: Env,
    e_pos: f64,
}

impl WtDerived {
    pub fn new(p: &Patch, sr: f64) -> WtDerived {
        let spread = p[P::WSpread].clamp(0.0, 1.0);
        let osc = |w: P, pos: P, semi: P, fine: P, lvl: P, uni: P, det: P| {
            let n = (p[uni].round() as usize).clamp(1, MAX_UNI);
            let mut o = Osc {
                table: p[w].max(0.0) as usize,
                semi: p[semi] + p[fine] / 100.0,
                lvl: p[lvl].clamp(0.0, 1.0),
                pos: p[pos].clamp(0.0, 1.0),
                n,
                ..Default::default()
            };
            let g = 1.0 / (n as f64).sqrt();
            for k in 0..n {
                let d = if n > 1 { 2.0 * k as f64 / (n - 1) as f64 - 1.0 } else { 0.0 };
                o.ratio[k] = 2f64.powf(d * p[det].max(0.0) / 1200.0);
                o.mid[k] = g;
                o.side[k] = g * d * spread;
            }
            o
        };
        let filt = |mode: P, cut: P, res: P, env: P, key: P| Filt {
            mode: p[mode].round().clamp(0.0, 4.0) as u8,
            cut: p[cut].clamp(20.0, 20000.0),
            k: 2.0 - 1.96 * p[res].clamp(0.0, 1.0).powf(0.7),
            env: p[env],
            key: p[key],
        };
        let o1 = osc(P::W1Wave, P::W1Pos, P::W1Semi, P::W1Fine, P::W1Lvl, P::W1Uni, P::W1Det);
        let o2 = osc(P::W2Wave, P::W2Pos, P::W2Semi, P::W2Fine, P::W2Lvl, P::W2Uni, P::W2Det);
        WtDerived {
            on: p[P::Synth] >= 0.5,
            stereo: spread > 0.0 && (o1.n > 1 || o2.n > 1),
            osc: [o1, o2],
            fm: p[P::WFm].clamp(0.0, 1.0) * 1.5,
            filt: [
                filt(P::F1Mode, P::F1Cut, P::F1Res, P::F1Env, P::F1Key),
                filt(P::F2Mode, P::F2Cut, P::F2Res, P::F2Env, P::F2Key),
            ],
            parallel: p[P::FRoute] >= 0.5,
            menv: Env::new(p[P::EA], p[P::ED], p[P::ES], p[P::ER], sr),
            aenv: Env::new(p[P::AA], p[P::AD], p[P::AS], p[P::AR], sr),
            e_pos: p[P::EPos],
        }
    }

    /// The starting phases for a voice that starts from silence: stacked copies start spread
    /// out (as free-running oscillators would be), a single one starts at zero.
    pub fn start(&self, st: &mut WtState, mut seed: u64) {
        for (o, ph) in self.osc.iter().zip(st.ph.iter_mut()) {
            for (k, x) in ph.iter_mut().enumerate() {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                *x = if o.n > 1 && k < o.n { (seed >> 11) as f64 / (1u64 << 53) as f64 } else { 0.0 };
            }
        }
        st.fs = [[0.0; 4]; 2];
    }
}

/// Per-block control values the engine works out for every voice.
pub struct Ctl {
    /// Pitch in semitones (MIDI note numbers), with bend, slide and vibrato.
    pub semis: f64,
    pub tune: f64,
    /// Smoothed slide, -1..1.
    pub s: f64,
    /// LFO value times its fade-in.
    pub lfo: f64,
    /// Target level for the end of the block (velocity, slide, tremolo).
    pub gain: f64,
    pub s_cut: f64,
    pub s_pos: f64,
    pub l_cut: f64,
    pub l_pos: f64,
}

#[derive(Clone, Copy, Default)]
struct Coef {
    a1: f64,
    a2: f64,
    a3: f64,
    k: f64,
}

impl Coef {
    fn new(fc: f64, k: f64, sr: f64) -> Coef {
        let g = (PI * fc.clamp(10.0, 0.45 * sr) / sr).tan();
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        Coef { a1, a2, a3: g * a2, k }
    }
}

/// One sample through a TPT state-variable filter (Simper's), integrators at `st[i..i + 2]`.
#[inline]
fn svf(st: &mut [f64; 4], i: usize, x: f64, c: &Coef, mode: u8) -> f64 {
    let (ic1, ic2) = (st[i], st[i + 1]);
    let v3 = x - ic2;
    let v1 = c.a1 * ic1 + c.a2 * v3;
    let v2 = ic2 + c.a2 * ic1 + c.a3 * v3;
    st[i] = 2.0 * v1 - ic1;
    st[i + 1] = 2.0 * v2 - ic2;
    match mode {
        1 => v2,
        2 => c.k * v1,
        3 => x - c.k * v1 - v2,
        4 => x - c.k * v1,
        _ => x,
    }
}

/// Both filters, in series or in parallel; a filter that is off passes its input through.
#[inline]
fn filters(fs: &mut [[f64; 4]; 2], i: usize, x: f64, c: &[Coef; 2], m: [u8; 2], parallel: bool) -> f64 {
    let [f1, f2] = fs;
    if parallel && m[0] != 0 && m[1] != 0 {
        svf(f1, i, x, &c[0], m[0]) + svf(f2, i, x, &c[1], m[1])
    } else {
        let y = if m[0] != 0 { svf(f1, i, x, &c[0], m[0]) } else { x };
        if m[1] != 0 {
            svf(f2, i, y, &c[1], m[1])
        } else {
            y
        }
    }
}

#[inline]
fn morph(a: &[f32], b: &[f32], x: f32, ph: f64) -> f64 {
    let ya = read(a, ph);
    if x < 1e-4 {
        ya as f64
    } else {
        (ya + (read(b, ph) - ya) * x) as f64
    }
}

/// Render one voice's block, adding mid into `l` and side into `r`.
pub fn voice_block(v: &mut Voice, d: &WtDerived, tabs: &Tables, l: &mut [f32], r: &mut [f32], c: &Ctl, sr: f64) {
    let len = l.len();
    let f0 = c.tune * 2f64.powf((c.semis - 69.0) / 12.0);
    // Wavetable position and mip level per oscillator, fixed for the block.
    let mut inc = [[0f64; MAX_UNI]; 2];
    let mut fr: [(&[f32], &[f32], f32); 2] = [(&[], &[], 0.0); 2];
    for (o, os) in d.osc.iter().enumerate() {
        let pos = (os.pos + c.s_pos * c.s + c.l_pos * c.lfo + d.e_pos * v.m_l).clamp(0.0, 1.0);
        let f = pos * (FRAMES - 1) as f64;
        let fa = (f.floor() as usize).min(FRAMES - 2);
        let base = f0 * 2f64.powf(os.semi / 12.0) / sr;
        for k in 0..os.n {
            inc[o][k] = base * os.ratio[k];
        }
        let lvl = level_for(base * os.ratio[os.n - 1]);
        fr[o] = (tabs.frame(os.table, fa, lvl), tabs.frame(os.table, fa + 1, lvl), (f - fa as f64) as f32);
    }
    // Filter cutoffs before the mod envelope, in octaves above each filter's base.
    let key = c.semis - 60.0;
    let oct = [
        d.filt[0].key * key / 12.0 + c.s_cut * c.s + c.l_cut * c.lfo,
        d.filt[1].key * key / 12.0 + c.s_cut * c.s + c.l_cut * c.lfo,
    ];
    let modes = [d.filt[0].mode, d.filt[1].mode];
    let filtering = modes != [0, 0];
    let (o1, o2) = (&d.osc[0], &d.osc[1]);
    let (fm, stereo) = (d.fm, d.stereo);

    let mut g = v.gain;
    let d_g = (c.gain - g) / len as f64;
    v.gain = c.gain;
    let (mut a_l, mut a_s, mut m_l, mut m_s) = (v.a_l, v.a_s, v.m_l, v.m_s);
    let st = &mut v.wt;
    let mut coef = [Coef::default(); 2];
    for i in 0..len {
        if filtering && i % SUB == 0 {
            for f in 0..2 {
                let fl = &d.filt[f];
                coef[f] = Coef::new(fl.cut * 2f64.powf(oct[f] + fl.env * m_l), fl.k, sr);
            }
        }
        d.aenv.step(&mut a_l, &mut a_s);
        d.menv.step(&mut m_l, &mut m_s);
        // oscillator 2 first: it can modulate oscillator 1
        let (mut bm, mut bs) = (0.0, 0.0);
        let (ta, tb, x) = fr[1];
        for k in 0..o2.n {
            let ph = &mut st.ph[1][k];
            let y = morph(ta, tb, x, *ph);
            bm += y * o2.mid[k];
            bs += y * o2.side[k];
            *ph += inc[1][k];
            if *ph >= 1.0 {
                *ph -= 1.0;
            }
        }
        let (mut am, mut as_) = (0.0, 0.0);
        let (ta, tb, x) = fr[0];
        let off = fm * bm;
        for k in 0..o1.n {
            let ph = &mut st.ph[0][k];
            let mut q = *ph + off;
            q -= q.floor();
            let y = morph(ta, tb, x, q);
            am += y * o1.mid[k];
            as_ += y * o1.side[k];
            *ph += inc[0][k];
            if *ph >= 1.0 {
                *ph -= 1.0;
            }
        }
        g += d_g;
        let amp = a_l * g;
        let mid = am * o1.lvl + bm * o2.lvl;
        if stereo {
            let side = as_ * o1.lvl + bs * o2.lvl;
            let (mut yl, mut yr) = (mid + side, mid - side);
            if filtering {
                yl = filters(&mut st.fs, 0, yl, &coef, modes, d.parallel);
                yr = filters(&mut st.fs, 2, yr, &coef, modes, d.parallel);
            }
            l[i] += (0.5 * (yl + yr) * amp) as f32;
            r[i] += (0.5 * (yl - yr) * amp) as f32;
        } else {
            let y = if filtering { filters(&mut st.fs, 0, mid, &coef, modes, d.parallel) } else { mid };
            l[i] += (y * amp) as f32;
        }
    }
    v.a_l = a_l;
    v.a_s = a_s;
    v.m_l = m_l;
    v.m_s = m_s;
    if a_l < 1e-4 && (a_s == 4 || (a_s == 2 && d.aenv.sus < 1e-4)) {
        v.active = false;
        v.gate = false;
        v.a_l = 0.0;
        v.a_s = 0;
    }
}
