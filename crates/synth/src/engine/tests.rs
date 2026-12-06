//! Offline checks of the engine: presets, modulation, bend/legato, arpeggiator timing,
//! sequencer, output stage. Ported from the web version's engine_test.js.

use super::*;
use crate::presets::{synth_default, Patch, MOD_DEFAULT, PRESETS};

const SR: f64 = 48000.0;

fn patch(p: &[(P, f64)]) -> Patch {
    let mut out = synth_default();
    out.apply(MOD_DEFAULT);
    out.apply(p);
    out
}

fn on(id: NoteId, n: i32, v: f64) -> Msg {
    Msg::On {
        id,
        n,
        v,
        b: 0.0,
        e: 0.0,
        direct: false,
        parts: PART_A,
    }
}

struct Stats {
    peak: f64,
    nan: bool,
    active: usize,
}

fn run(p: &[(P, f64)], notes: &[i32], hold_s: f64, tail_s: f64, slide: bool) -> Stats {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(p)));
    let mut id = 1;
    for &n in notes {
        e.handle(on(id, n, 0.9));
        id += 1;
    }
    let (mut l, mut r) = (vec![0f32; 128], vec![0f32; 128]);
    let (mut peak, mut nan) = (0f64, false);
    let hold = ((hold_s * SR) / 128.0).ceil() as usize;
    let tail = ((tail_s * SR) / 128.0).ceil() as usize;
    for b in 0..hold + tail {
        if b == hold {
            for i in 1..id {
                e.handle(Msg::Off(i));
            }
        }
        if slide && b % 20 == 0 && b < hold {
            e.handle(Msg::Expr(1, (b as f64 / 30.0).sin()));
        }
        e.render(&mut l, &mut r);
        for &x in l.iter().chain(&r) {
            if !x.is_finite() {
                nan = true;
            }
            peak = peak.max(x.abs() as f64);
        }
    }
    Stats {
        peak,
        nan,
        active: e.active_count(),
    }
}

#[test]
fn presets_are_finite_and_free_their_voices() {
    for pr in PRESETS {
        let mut p = synth_default();
        pr.apply_to(&mut p);
        let pairs: Vec<(P, f64)> = P::ALL.iter().map(|&k| (k, p[k])).collect();
        let r = run(&pairs, &[48, 55, 60, 64], 1.2, 9.0, true);
        assert!(!r.nan && r.active == 0 && r.peak > 0.05 && r.peak <= 1.0001, "preset {}: peak {}", pr.name, r.peak);
    }
}

#[test]
fn lfo_shapes_and_slide_routes_stay_bounded() {
    for w in 0..5 {
        let r = run(
            &[
                (P::LWave, w as f64),
                (P::LRate, 12.0),
                (P::LPitch, 100.0),
                (P::LIndex, 1.0),
                (P::LAmp, 1.0),
                (P::SIndex, 2.0),
                (P::SVib, 100.0),
                (P::SPitch, 12.0),
                (P::SFb, 1.0),
                (P::SAmp, 1.0),
                (P::SRate, 2.0),
                (P::LDelay, 0.3),
            ],
            &[60, 67],
            1.0,
            2.0,
            true,
        );
        assert!(!r.nan && r.active == 0 && r.peak <= 1.0001, "LFO shape {w}: peak {}", r.peak);
    }
}

/// Frequency of the left channel by rising zero crossings, after `warm` seconds.
fn pitch_of(e: &mut Engine, secs: f64, warm: f64) -> f64 {
    let (mut l, mut r) = (vec![0f32; 128], vec![0f32; 128]);
    for _ in 0..((warm * SR) / 128.0).round() as usize {
        e.render(&mut l, &mut r);
    }
    let (mut prev, mut t, mut first, mut last, mut count) = (0f64, 0f64, -1f64, -1f64, 0usize);
    for _ in 0..((secs * SR) / 128.0).round() as usize {
        e.render(&mut l, &mut r);
        for &x in &l {
            let x = x as f64;
            if prev < 0.0 && x >= 0.0 {
                let tc = t - 1.0 + -prev / (x - prev);
                if first < 0.0 {
                    first = tc;
                } else {
                    last = tc;
                    count += 1;
                }
            }
            prev = x;
            t += 1.0;
        }
    }
    if count > 0 {
        (count as f64 * SR) / (last - first)
    } else {
        0.0
    }
}

fn pure() -> Vec<(P, f64)> {
    vec![
        (P::MIndex, 0.0),
        (P::MFb, 0.0),
        (P::CWave, 0.0),
        (P::CA, 0.002),
        (P::CS, 1.0),
        (P::CD, 1.0),
        (P::Rev, 0.0),
        (P::SIndex, 0.0),
        (P::SPitch, 0.0),
        (P::SVib, 0.0),
        (P::LPitch, 0.0),
    ]
}

fn near(f: f64, want: f64) -> bool {
    (f / want - 1.0).abs() < 0.005
}

#[test]
fn bend_is_per_voice_in_semitones() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&pure())));
    e.handle(on(1, 69, 0.9));
    let f0 = pitch_of(&mut e, 0.3, 0.05);
    e.handle(Msg::Bend(1, 12.0));
    let f1 = pitch_of(&mut e, 0.3, 0.05);
    e.handle(Msg::Bend(1, -2.5));
    let f2 = pitch_of(&mut e, 0.3, 0.05);
    assert!(near(f0, 440.0) && near(f1, 880.0) && near(f2, 440.0 * 2f64.powf(-2.5 / 12.0)), "{f0} {f1} {f2}");
}

#[test]
fn legato_moves_pitch_without_restarting() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&pure())));
    e.handle(on(1, 60, 0.9));
    pitch_of(&mut e, 0.1, 0.05);
    let vi = e.voices.iter().position(|u| u.active).unwrap();
    let before = e.voices[vi].a_l;
    e.handle(Msg::Legato(1, 67));
    let (mut l, mut r) = (vec![0f32; 128], vec![0f32; 128]);
    e.render(&mut l, &mut r);
    let after = e.voices[vi].a_l;
    let f = pitch_of(&mut e, 0.3, 0.05);
    assert!(
        near(f, 440.0 * 2f64.powf((67.0 - 69.0) / 12.0)) && before > 0.9 && after > 0.9 && e.active_count() == 1,
        "{f} {before} {after}"
    );
}

#[test]
fn slide_is_per_voice_and_clamped() {
    let mut e = Engine::new(SR, 16);
    let mut p = pure();
    p.push((P::SPitch, 12.0));
    e.handle(Msg::Patch(0, patch(&p)));
    e.handle(on(1, 69, 0.9));
    e.handle(on(2, 57, 0.9));
    e.handle(Msg::Expr(1, 5.0));
    let a = e.voices.iter().find(|u| u.active && u.id == 1).unwrap();
    let b = e.voices.iter().find(|u| u.active && u.id == 2).unwrap();
    assert!(a.ex_t == 1.0 && b.ex_t == 0.0);
}

/// Runs blocks and logs events stamped with the start sample of the block they came from.
struct Logged {
    log: Vec<(usize, Ev)>,
    at: usize,
}
impl Logged {
    fn new() -> Self {
        Logged { log: Vec::new(), at: 0 }
    }
    fn run(&mut self, e: &mut Engine, secs: f64) {
        let (mut l, mut r) = (vec![0f32; 128], vec![0f32; 128]);
        // Events raised by messages before the first block belong to it.
        for _ in 0..((secs * SR) / 128.0).round() as usize {
            e.render(&mut l, &mut r);
            for ev in e.events.drain(..) {
                self.log.push((self.at, ev));
            }
            self.at += 128;
        }
    }
    fn starts(&self) -> Vec<(usize, NoteId, i32, Option<u64>)> {
        self.log
            .iter()
            .filter_map(|(at, ev)| match ev {
                Ev::NoteStart { id, n, nid, .. } => Some((*at, *id, *n, *nid)),
                _ => None,
            })
            .collect()
    }
    fn ends(&self) -> Vec<(usize, NoteId)> {
        self.log
            .iter()
            .filter_map(|(at, ev)| match ev {
                Ev::NoteEnd { id } => Some((*at, *id)),
                _ => None,
            })
            .collect()
    }
}

fn arp(on: bool, swing: f64, latch: bool) -> Msg {
    Msg::Arp(ArpParams {
        on,
        pat: 0,
        div: 4.0,
        oct: 1,
        gate: 0.5,
        swing,
        latch,
    })
}

#[test]
fn arp_steps_on_the_grid() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&[])));
    e.handle(arp(true, 0.5, false));
    let mut lg = Logged::new();
    e.handle(on(1, 60, 0.8));
    e.handle(on(2, 64, 0.8));
    lg.run(&mut e, 1.0);
    let steps = lg.starts();
    let step = (SR * 60.0) / 120.0 / 4.0;
    let on_grid = steps.iter().enumerate().all(|(i, s)| (s.0 as f64 - i as f64 * step).abs() < 128.0);
    let alt = steps.iter().enumerate().all(|(i, s)| s.2 == if i % 2 == 1 { 64 } else { 60 });
    assert!(steps.len() == 8 && on_grid && alt, "{steps:?}");
    let offs = lg.ends();
    assert!(offs.len() >= 7 && offs.iter().enumerate().all(|(i, o)| (o.0 as f64) < (i + 1) as f64 * step));
}

#[test]
fn arp_swing_makes_long_short_pairs() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&[])));
    e.handle(arp(true, 0.66, false));
    let mut lg = Logged::new();
    e.handle(on(1, 60, 0.8));
    lg.run(&mut e, 0.6);
    let t: Vec<usize> = lg.starts().iter().map(|s| s.0).collect();
    let long = t[1] as f64 - t[0] as f64;
    let short = t[2] as f64 - t[1] as f64;
    assert!((long - 7920.0).abs() < 130.0 && (short - 4080.0).abs() < 130.0, "{long} / {short}");
}

#[test]
fn arp_latch_plays_on_and_new_key_replaces() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&[])));
    e.handle(arp(true, 0.5, true));
    let mut lg = Logged::new();
    e.handle(on(1, 60, 0.8));
    e.handle(on(2, 67, 0.8));
    lg.run(&mut e, 0.2);
    e.handle(Msg::Off(1));
    e.handle(Msg::Off(2));
    let mark = lg.log.len();
    lg.run(&mut e, 0.5);
    let latched: Vec<i32> = lg.log[mark..]
        .iter()
        .filter_map(|(_, ev)| if let Ev::NoteStart { n, .. } = ev { Some(*n) } else { None })
        .collect();
    e.handle(on(3, 72, 0.8));
    let mark2 = lg.log.len();
    lg.run(&mut e, 0.5);
    let fresh: Vec<i32> = lg.log[mark2..]
        .iter()
        .filter_map(|(_, ev)| if let Ev::NoteStart { n, .. } = ev { Some(*n) } else { None })
        .collect();
    assert!(
        latched.len() >= 3 && latched.contains(&60) && latched.contains(&67) && fresh.len() >= 3 && fresh.iter().all(|&n| n == 72),
        "{latched:?} {fresh:?}"
    );
}

fn seq_note(id: u64, s: f64, d: f64, p: i32) -> SeqNote {
    SeqNote {
        id,
        s,
        d,
        p,
        v: 0.8,
        b: None,
        m: None,
        parts: PART_A,
    }
}

#[test]
fn sequencer_starts_in_block_and_loops() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&[])));
    e.handle(Msg::Tempo(120.0));
    let notes = vec![seq_note(1, 0.0, 0.5, 60), seq_note(2, 1.0, 0.5, 62), seq_note(3, 2.5, 0.5, 64), seq_note(4, 3.75, 0.25, 67)];
    e.handle(Msg::Seq {
        notes: notes.iter().cloned().map(Arc::new).collect(),
        len: 4.0,
    });
    let mut lg = Logged::new();
    e.handle(Msg::Play(0.0));
    lg.run(&mut e, 3.9);
    let beat = SR / 2.0;
    let starts = lg.starts();
    let mut want = Vec::new();
    for lp in 0..2 {
        for n in &notes {
            want.push(((lp as f64 * 4.0 + n.s) * beat).round() as usize);
        }
    }
    let ok =
        starts.len() == 8 && starts.iter().enumerate().all(|(i, s)| s.0 <= want[i] && want[i] - s.0 < 128) && starts.iter().enumerate().all(|(i, s)| s.3 == Some(notes[i % 4].id));
    assert!(ok, "{starts:?}");
    let first = starts[0];
    let off = lg.ends().into_iter().find(|o| o.1 == first.1).expect("release");
    assert!((off.0 as i64 - first.0 as i64 - 12000).abs() <= 128);
}

#[test]
fn sequencer_per_note_curves() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&[])));
    e.handle(Msg::Tempo(120.0));
    let mut n1 = seq_note(1, 0.0, 4.0, 60);
    n1.b = Some(vec![[0.0, 0.0], [4.0, 2.0]]);
    n1.m = Some(vec![[0.0, -1.0], [4.0, 1.0]]);
    let mut n2 = seq_note(2, 0.0, 4.0, 64);
    n2.b = Some(vec![[0.0, 0.0], [2.0, -1.0], [4.0, -1.0]]);
    let n3 = seq_note(3, 0.0, 4.0, 67);
    e.handle(Msg::Seq {
        notes: vec![Arc::new(n1), Arc::new(n2), Arc::new(n3)],
        len: 8.0,
    });
    let mut lg = Logged::new();
    e.handle(Msg::Play(0.0));
    lg.run(&mut e, 1.0);
    let ids: Vec<NoteId> = lg.starts().iter().map(|s| s.1).collect();
    let v: Vec<&Voice> = ids.iter().filter_map(|id| e.voices.iter().find(|u| u.active && u.id == *id)).collect();
    assert_eq!(v.len(), 3);
    assert!((v[0].bend_t - 1.0).abs() < 0.01 && v[0].ex_t.abs() < 0.01 && (v[1].bend_t + 1.0).abs() < 0.01 && v[2].bend_t == 0.0 && v[2].ex_t == 0.0);
}

#[test]
fn metronome_clicks_only_when_on() {
    let level = |on: bool| {
        let mut e = Engine::new(SR, 16);
        e.handle(Msg::Patch(0, patch(&[(P::Rev, 0.0)])));
        e.handle(Msg::Seq { notes: vec![], len: 4.0 });
        e.handle(Msg::Metro(on));
        e.handle(Msg::Play(0.0));
        let (mut l, mut r) = (vec![0f32; 128], vec![0f32; 128]);
        let mut peak = 0f32;
        for _ in 0..(SR / 128.0).round() as usize {
            e.render(&mut l, &mut r);
            for &x in &l {
                peak = peak.max(x.abs());
            }
        }
        peak
    };
    let (a, b) = (level(true), level(false));
    assert!(a > 0.02 && b == 0.0, "{a} {b}");
}

#[test]
fn arpeggio_lines_up_with_song_grid() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&[])));
    e.handle(Msg::Tempo(120.0));
    e.handle(arp(true, 0.5, false));
    e.handle(Msg::Seq { notes: vec![], len: 16.0 });
    let mut lg = Logged::new();
    e.handle(Msg::Play(0.0));
    lg.run(&mut e, 0.04);
    let pressed = lg.at;
    e.handle(on(1, 60, 0.8));
    lg.run(&mut e, 0.3);
    let first = lg.starts().into_iter().find(|s| s.3.is_none()).expect("step");
    assert!(pressed < first.0 && (first.0 as i64 - 6000).abs() < 128 && first.0 % 128 == 0, "{} vs 6000", first.0);
}

#[test]
fn reverb_tail_then_sleep_and_idle_cost() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&[(P::Rev, 0.5), (P::CR, 0.2)])));
    e.handle(on(1, 60, 0.9));
    let (mut l, mut r) = (vec![0f32; 128], vec![0f32; 128]);
    let (mut diff, mut tail_peak, mut zero_at) = (0f32, 0f32, -1i64);
    for b in 0..((8.0 * SR) / 128.0).ceil() as i64 {
        if b == 100 {
            e.handle(Msg::Off(1));
        }
        e.render(&mut l, &mut r);
        let mut m = 0f32;
        for i in 0..128 {
            diff = diff.max((l[i] - r[i]).abs());
            m = m.max(l[i].abs()).max(r[i].abs());
        }
        let bf = b as f64;
        if bf > 100.0 + (0.5 * SR) / 128.0 && bf < 100.0 + (1.5 * SR) / 128.0 {
            tail_peak = tail_peak.max(m);
        }
        if zero_at < 0 && m == 0.0 && e.rv_idle && b > 100 {
            zero_at = b;
        }
    }
    assert!(diff > 0.001 && tail_peak > 1e-4, "L-R {diff}, tail {tail_peak}");
    assert!(zero_at > 0 && (zero_at as f64 * 128.0) / SR < 7.0, "silent from block {zero_at}");
    // An idle engine costs almost nothing (generous bound for debug builds).
    let t0 = std::time::Instant::now();
    for _ in 0..3750 {
        e.render(&mut l, &mut r);
    }
    let us = t0.elapsed().as_secs_f64() * 1e6 / 3750.0;
    assert!(us < 20.0, "{us} µs per idle block");
    // No reverb: identical channels and the reverb never wakes.
    let mut d = Engine::new(SR, 16);
    d.handle(Msg::Patch(0, patch(&[(P::Rev, 0.0)])));
    d.handle(on(1, 60, 0.9));
    let mut dd = 0f32;
    for _ in 0..200 {
        d.render(&mut l, &mut r);
        for i in 0..128 {
            dd = dd.max((l[i] - r[i]).abs());
        }
    }
    assert!(dd == 0.0 && d.rv_idle);
}

#[test]
fn limiter_and_volume() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&[
        (P::Vol, 1.0),
        (P::Rev, 1.0),
        (P::CS, 1.0),
        (P::CVel, 0.0),
        (P::MIndex, 6.0),
        (P::MFb, 0.6),
    ])));
    for i in 0..16 {
        e.handle(on(i + 1, 36 + i as i32 * 2, 1.0));
    }
    let (mut l, mut r) = (vec![0f32; 128], vec![0f32; 128]);
    let (mut pk, mut bad) = (0f32, false);
    for _ in 0..400 {
        e.render(&mut l, &mut r);
        for i in 0..128 {
            if !(l[i] + r[i]).is_finite() {
                bad = true;
            }
            pk = pk.max(l[i].abs()).max(r[i].abs());
        }
    }
    assert!(!bad && pk <= 1.0, "peak {pk}");
    let mut v = Engine::new(SR, 16);
    v.handle(Msg::Patch(0, patch(&[(P::Vol, 0.8), (P::Rev, 0.0)])));
    v.handle(on(1, 57, 0.9));
    for _ in 0..60 {
        v.render(&mut l, &mut r);
    }
    let mut before = 0f32;
    for _ in 0..30 {
        v.render(&mut l, &mut r);
        for &x in &l {
            before = before.max(x.abs());
        }
    }
    v.handle(Msg::Params(0, vec![(P::Vol, 0.4)]));
    let (mut after, mut jump, prev) = (0f32, 0f32, l[127]);
    for b in 0..32 {
        v.render(&mut l, &mut r);
        if b == 0 {
            jump = (l[0] - prev).abs();
        }
        if b >= 2 {
            for &x in &l {
                after = after.max(x.abs());
            }
        }
    }
    assert!((after / before - 0.5).abs() < 0.08 && jump < 0.05, "{before} -> {after}, step {jump}");
}

#[test]
fn curve_interpolates_and_holds_ends() {
    let c = [[0.0, 0.0], [1.0, 2.0], [3.0, -2.0]];
    assert_eq!(curve(&c, -1.0), 0.0);
    assert_eq!(curve(&c, 0.5), 1.0);
    assert_eq!(curve(&c, 2.0), 0.0);
    assert_eq!(curve(&c, 9.0), -2.0);
    assert_eq!(curve(&[], 1.0), 0.0);
}

/* ---------- wavetable synth ---------- */

fn wt(extra: &[(P, f64)]) -> Vec<(P, f64)> {
    let mut v = vec![(P::Synth, 1.0), (P::Rev, 0.0)];
    v.extend_from_slice(extra);
    v
}

/// Render `secs` of one held note; returns left and right.
fn render_note(p: &[(P, f64)], n: i32, secs: f64) -> (Vec<f32>, Vec<f32>) {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(p)));
    assert!(e.wavetable(0) == (patch(p)[P::Synth] >= 0.5));
    e.handle(on(1, n, 0.9));
    let blocks = (secs * SR / 128.0) as usize;
    let (mut l, mut r) = (vec![0f32; 128], vec![0f32; 128]);
    let (mut ol, mut or) = (Vec::new(), Vec::new());
    for _ in 0..blocks {
        e.render(&mut l, &mut r);
        ol.extend_from_slice(&l);
        or.extend_from_slice(&r);
    }
    (ol, or)
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| (v as f64) * (v as f64)).sum::<f64>() / x.len() as f64).sqrt()
}

/// Energy of the first difference: grows with high-frequency content.
fn bright(x: &[f32]) -> f64 {
    let d: Vec<f32> = x.windows(2).map(|w| w[1] - w[0]).collect();
    rms(&d) / rms(x).max(1e-12)
}

#[test]
fn wavetable_low_pass_darkens() {
    let open = wt(&[(P::F1Mode, 0.0), (P::W1Uni, 1.0), (P::W2Lvl, 0.0), (P::WSpread, 0.0)]);
    let shut = wt(&[(P::F1Mode, 1.0), (P::F1Cut, 300.0), (P::F1Env, 0.0), (P::F1Key, 0.0), (P::W1Uni, 1.0), (P::W2Lvl, 0.0), (P::WSpread, 0.0)]);
    let (a, _) = render_note(&open, 57, 0.4);
    let (b, _) = render_note(&shut, 57, 0.4);
    let (a, b) = (&a[4800..], &b[4800..]);
    assert!(rms(a) > 0.02 && rms(b) > 0.005);
    assert!(bright(b) < 0.4 * bright(a), "{} vs {}", bright(b), bright(a));
}

#[test]
fn wavetable_unison_spreads_in_stereo() {
    let (l, r) = render_note(&wt(&[(P::W1Uni, 7.0), (P::W1Det, 25.0), (P::WSpread, 1.0)]), 60, 0.3);
    let diff: f64 = l.iter().zip(&r).map(|(a, b)| ((a - b) as f64).abs()).sum();
    assert!(diff / l.len() as f64 > 1e-3);
    let (l, r) = render_note(&wt(&[(P::W1Uni, 7.0), (P::W1Det, 25.0), (P::WSpread, 0.0)]), 60, 0.3);
    assert!(l.iter().zip(&r).all(|(a, b)| (a - b).abs() < 1e-6));
}

#[test]
fn wavetable_high_notes_stay_band_limited() {
    // A saw at 7 kHz: only its fundamental and second harmonic fit under 24 kHz, so the output
    // is close to their sum, with no aliases making it much brighter.
    let (l, _) = render_note(&wt(&[(P::F1Mode, 0.0), (P::W1Uni, 1.0), (P::W2Lvl, 0.0), (P::WSpread, 0.0)]), 117, 0.2);
    let x = &l[2400..];
    let f = 440.0 * 2f64.powf((117.0 - 69.0) / 12.0);
    // The first difference of a sine of frequency f has rms 2 sin(pi f / sr) times its own.
    let sine = 2.0 * (PI * f / SR).sin();
    let second = 2.0 * (PI * 2.0 * f / SR).sin();
    assert!(bright(x) <= second * 1.05 && bright(x) >= sine * 0.95, "{} in {sine}..{second}", bright(x));
}

#[test]
fn wavetable_every_table_mode_and_route_is_bounded() {
    for table in 0..crate::wavetable::TABLES {
        for mode in 0..5 {
            let r = run(
                &wt(&[
                    (P::W1Wave, table as f64),
                    (P::W2Wave, ((table + 2) % 5) as f64),
                    (P::W1Uni, 7.0),
                    (P::W2Uni, 7.0),
                    (P::W1Det, 100.0),
                    (P::W2Lvl, 1.0),
                    (P::W1Lvl, 1.0),
                    (P::WFm, 1.0),
                    (P::F1Mode, mode as f64),
                    (P::F2Mode, ((mode + 1) % 5) as f64),
                    (P::F1Res, 1.0),
                    (P::F2Res, 1.0),
                    (P::F1Env, 6.0),
                    (P::FRoute, (mode % 2) as f64),
                    (P::EPos, 1.0),
                    (P::SPos, 1.0),
                    (P::SCut, 4.0),
                    (P::LCut, 4.0),
                    (P::LPos, 1.0),
                    (P::AR, 0.3),
                ]),
                &[36, 60, 84, 108],
                0.6,
                2.0,
                true,
            );
            assert!(!r.nan && r.active == 0 && r.peak > 0.01 && r.peak <= 1.0001, "table {table} mode {mode}: {}", r.peak);
        }
    }
}

/// Cost of the heaviest wavetable patch (run with --ignored --nocapture).
#[test]
#[ignore]
fn wavetable_cost() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&wt(&[(P::W1Uni, 7.0), (P::W2Uni, 7.0), (P::W2Lvl, 0.5), (P::F2Mode, 3.0), (P::WSpread, 1.0)]))));
    for i in 0..16 {
        e.handle(on(i + 1, 40 + i as i32 * 3, 0.8));
    }
    let (mut l, mut r) = (vec![0f32; 128], vec![0f32; 128]);
    let blocks = (SR / 128.0) as usize;
    let t = std::time::Instant::now();
    for _ in 0..blocks {
        e.render(&mut l, &mut r);
    }
    println!("16 voices x 14 unison copies, 1 s of audio in {:?}", t.elapsed());
}

fn peak_of(e: &mut Engine, blocks: usize) -> f64 {
    let (mut l, mut r) = (vec![0f32; 128], vec![0f32; 128]);
    let mut peak = 0f64;
    for _ in 0..blocks {
        e.render(&mut l, &mut r);
        for &x in l.iter().chain(&r) {
            peak = peak.max(x.abs() as f64);
        }
    }
    peak
}

fn on_parts(id: NoteId, n: i32, parts: u8) -> Msg {
    Msg::On { id, n, v: 0.9, b: 0.0, e: 0.0, direct: false, parts }
}

#[test]
fn parts_have_their_own_patches() {
    // Part B silenced by its level: a note for B makes no sound, one for A does.
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&[(P::Rev, 0.0)])));
    e.handle(Msg::Patch(1, patch(&[(P::Rev, 0.0), (P::Lvl, 0.0)])));
    e.handle(on_parts(1, 60, PART_B));
    assert_eq!(e.voices.iter().filter(|v| v.active && v.part == 1).count(), 1);
    assert!(peak_of(&mut e, 40) < 1e-6);
    e.handle(on_parts(2, 64, PART_A));
    assert!(peak_of(&mut e, 40) > 0.05);
    // Parameters go to the part named.
    e.handle(Msg::Params(1, vec![(P::MIndex, 3.0)]));
    assert_eq!(e.p[1][P::MIndex], 3.0);
    assert_ne!(e.p[0][P::MIndex], 3.0);
    // Each part picks its own synth.
    e.handle(Msg::Params(1, vec![(P::Synth, 1.0)]));
    assert!(!e.wavetable(0) && e.wavetable(1));
}

#[test]
fn layered_notes_play_both_parts_and_end_together() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&[])));
    e.handle(Msg::Patch(1, patch(&wt(&[]))));
    e.handle(on_parts(7, 60, BOTH));
    let parts: Vec<u8> = e.voices.iter().filter(|v| v.active && v.id == 7).map(|v| v.part).collect();
    assert_eq!(parts.len(), 2);
    assert!(parts.contains(&0) && parts.contains(&1));
    // Bend, slide and legato reach both voices.
    e.handle(Msg::Bend(7, 1.0));
    e.handle(Msg::Legato(7, 62));
    assert!(e.voices.iter().filter(|v| v.id == 7).all(|v| v.bend_t == 1.0 && v.note == 62.0));
    e.handle(Msg::Off(7));
    assert!(e.voices.iter().filter(|v| v.id == 7).all(|v| !v.gate));
    // A mask of 0 (from an old message) means part A.
    e.handle(on_parts(8, 60, 0));
    assert!(e.voices.iter().any(|v| v.active && v.id == 8 && v.part == 0));
}

#[test]
fn arpeggio_and_sequencer_keep_note_parts() {
    let mut e = Engine::new(SR, 16);
    e.handle(Msg::Patch(0, patch(&[])));
    e.handle(Msg::Patch(1, patch(&[])));
    e.handle(Msg::Arp(ArpParams { on: true, ..Default::default() }));
    e.handle(on_parts(1, 60, PART_B));
    peak_of(&mut e, 4);
    assert!(e.voices.iter().any(|v| v.active && v.gate && v.id < 0 && v.part == 1));
    assert!(!e.voices.iter().any(|v| v.active && v.gate && v.id < 0 && v.part == 0));
    e.handle(Msg::Arp(ArpParams::default()));
    e.handle(Msg::Kill);

    let mut n = seq_note(1, 0.0, 1.0, 60);
    n.parts = BOTH;
    e.handle(Msg::Seq { notes: vec![Arc::new(n)], len: 4.0 });
    e.handle(Msg::Play(0.0));
    peak_of(&mut e, 2);
    let live: Vec<u8> = e.voices.iter().filter(|v| v.active && v.gate).map(|v| v.part).collect();
    assert_eq!(live.len(), 2, "{live:?}");
}
