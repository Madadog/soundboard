//! Standard MIDI files. Export writes the pattern MPE-style: each sounding note gets its own
//! member channel (2–16), so its pitch bend (±48 semitones) and slide (CC 74, centre 64) stay
//! its own. Import reads any file: notes from every channel, with that channel's pitch bend (at
//! the range its RPN 0 sets, ±2 by default) and CC 74 (or, in files without it, the mod wheel)
//! turned into each note's bend and slide curves.

use crate::roll::simplify_curve;
use crate::state::{next_note_id, Song, BARS};
use crate::state::Note;
use synth::engine::curve;

const PPQ: u32 = 480;
/// Member channels' pitch-bend range, in semitones (the MPE default).
const MPE_RANGE: f64 = 48.0;
/// Curves are written as a value every this many ticks (a 64th note) where they move.
const CURVE_STEP: u32 = PPQ / 16;

fn vlq(out: &mut Vec<u8>, mut v: u32) {
    let mut buf = [0u8; 5];
    let mut i = 4;
    buf[i] = (v & 0x7f) as u8;
    v >>= 7;
    while v > 0 {
        i -= 1;
        buf[i] = 0x80 | (v & 0x7f) as u8;
        v >>= 7;
    }
    out.extend_from_slice(&buf[i..]);
}

/// One track event: (tick, order at that tick, bytes). Note-offs go before controllers, and
/// controllers before note-ons, at the same tick.
type Ev = (u32, u8, Vec<u8>);

fn bend_word(semis: f64) -> u16 {
    (8192.0 + semis / MPE_RANGE * 8192.0).round().clamp(0.0, 16383.0) as u16
}
fn slide_cc(m: f64) -> u8 {
    (64.0 + m * 63.5).round().clamp(0.0, 127.0) as u8
}

/// The pattern as a format 0 MIDI file.
pub fn export(song: &Song) -> Vec<u8> {
    let tick = |b: f64| (b * PPQ as f64).round().max(0.0) as u32;
    let mut evs: Vec<Ev> = Vec::new();
    let meta = |kind: u8, data: &[u8]| {
        let mut v = vec![0xff, kind];
        vlq(&mut v, data.len() as u32);
        v.extend_from_slice(data);
        v
    };
    evs.push((0, 0, meta(0x03, b"Two-Op FM Keys")));
    let us = (60_000_000.0 / song.bpm.max(1) as f64).round() as u32;
    evs.push((0, 0, meta(0x51, &us.to_be_bytes()[1..])));
    evs.push((0, 0, meta(0x58, &[4, 2, 24, 8])));
    // MPE configuration: a lower zone of 15 member channels, each bending ±48 semitones.
    let rpn = |ch: u8, num: u8, val: u8| {
        vec![
            0xb0 | ch, 101, 0, //
            0xb0 | ch, 100, num, //
            0xb0 | ch, 6, val, //
            0xb0 | ch, 38, 0, //
            0xb0 | ch, 101, 127, //
            0xb0 | ch, 100, 127,
        ]
    };
    let mut cfg = rpn(0, 6, 15);
    for ch in 1..16u8 {
        cfg.extend(rpn(ch, 0, MPE_RANGE as u8));
    }
    // Several channel messages in one event: split them so each gets a delta time.
    for m in cfg.chunks(3) {
        evs.push((0, 1, m.to_vec()));
    }

    let mut notes: Vec<&Note> = song.notes.iter().filter(|n| n.d > 0.0).collect();
    notes.sort_by(|a, b| a.s.partial_cmp(&b.s).unwrap_or(std::cmp::Ordering::Equal).then(a.p.cmp(&b.p)));
    // Each member channel's end time and when it was last given a note.
    let mut free = [(0u32, 0u32); 15];
    let mut end = tick(song.len());
    for n in notes {
        let (t0, t1) = (tick(n.s), tick(n.s + n.d).max(tick(n.s) + 1));
        end = end.max(t1);
        // A channel already free, the longest unused first; failing that, the one ending soonest.
        let k = (0..15)
            .filter(|&k| free[k].0 <= t0)
            .min_by_key(|&k| free[k].1)
            .unwrap_or_else(|| (0..15).min_by_key(|&k| free[k].0).unwrap());
        free[k] = (t1, t0);
        let ch = k as u8 + 1;
        let b0 = n.b.as_deref().map_or(0.0, |c| curve(c, 0.0));
        let m0 = n.m.as_deref().map_or(0.0, |c| curve(c, 0.0));
        let w = bend_word(b0);
        evs.push((t0, 1, vec![0xe0 | ch, (w & 0x7f) as u8, (w >> 7) as u8]));
        evs.push((t0, 1, vec![0xb0 | ch, 74, slide_cc(m0)]));
        evs.push((t0, 2, vec![0x90 | ch, n.p.clamp(0, 127) as u8, (n.v * 127.0).round().clamp(1.0, 127.0) as u8]));
        // The curves, as steps wherever their value changes.
        let (mut lb, mut lm) = (w, slide_cc(m0));
        // Steps through the note, then its final value one tick before it ends.
        let mut times: Vec<u32> = (1..).map(|k| t0 + k * CURVE_STEP).take_while(|&t| t < t1 - 1).collect();
        if t1 > t0 + 1 {
            times.push(t1 - 1);
        }
        for t in times {
            let rel = (t - t0) as f64 / PPQ as f64;
            if let Some(c) = n.b.as_deref() {
                let w = bend_word(curve(c, rel));
                if w != lb {
                    lb = w;
                    evs.push((t, 1, vec![0xe0 | ch, (w & 0x7f) as u8, (w >> 7) as u8]));
                }
            }
            if let Some(c) = n.m.as_deref() {
                let v = slide_cc(curve(c, rel));
                if v != lm {
                    lm = v;
                    evs.push((t, 1, vec![0xb0 | ch, 74, v]));
                }
            }
        }
        evs.push((t1, 0, vec![0x80 | ch, n.p.clamp(0, 127) as u8, 64]));
    }
    evs.sort_by_key(|e| (e.0, e.1));
    let mut trk = Vec::new();
    let mut last = 0;
    for (t, _, bytes) in &evs {
        vlq(&mut trk, t - last);
        last = *t;
        trk.extend_from_slice(bytes);
    }
    vlq(&mut trk, end - last);
    trk.extend_from_slice(&[0xff, 0x2f, 0x00]);

    let mut out = Vec::with_capacity(trk.len() + 22);
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&(PPQ as u16).to_be_bytes());
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(trk.len() as u32).to_be_bytes());
    out.extend_from_slice(&trk);
    out
}

#[derive(Debug)]
pub struct Imported {
    pub notes: Vec<Note>,
    pub bpm: Option<f64>,
    pub bars: i32,
    /// Notes past the longest loop (16 bars) that were left out.
    pub dropped: usize,
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}
impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, String> {
        let v = *self.b.get(self.i).ok_or("The file ends early.")?;
        self.i += 1;
        Ok(v)
    }
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let s = self.b.get(self.i..self.i + n).ok_or("The file ends early.")?;
        self.i += n;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn vlq(&mut self) -> Result<u32, String> {
        let mut v = 0u32;
        for _ in 0..4 {
            let c = self.byte()?;
            v = (v << 7) | (c & 0x7f) as u32;
            if c & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err("A length in the file is malformed.".into())
    }
}

/// A channel event, with its track order kept for ties.
struct Cev {
    tick: u64,
    ord: usize,
    status: u8,
    a: u8,
    b: u8,
}

/// Add a curve point where a controller changed. A value held since the last point is held
/// until shortly before the change, so the curve doesn't ramp across the whole gap.
fn push_point(pts: &mut Vec<[f64; 2]>, t: f64, v: f64) {
    const HOLD: f64 = 1.0 / 16.0;
    if let Some(&[lt, lv]) = pts.last() {
        if t - lt > HOLD + 1e-9 {
            pts.push([t - HOLD, lv]);
        }
    }
    pts.push([t, v]);
}

struct Open {
    key: u8,
    start: u64,
    vel: u8,
    bend: Vec<[f64; 2]>,
    slide: Vec<[f64; 2]>,
}

/// Read a MIDI file into a pattern.
pub fn import(bytes: &[u8]) -> Result<Imported, String> {
    let mut r = Reader { b: bytes, i: 0 };
    if r.take(4).ok() != Some(b"MThd".as_slice()) {
        return Err("This is not a MIDI file.".into());
    }
    let hlen = r.u32()? as usize;
    let hdr = r.take(hlen.max(6))?.to_vec();
    let ntrks = u16::from_be_bytes([hdr[2], hdr[3]]);
    let div = u16::from_be_bytes([hdr[4], hdr[5]]);
    if div & 0x8000 != 0 || div == 0 {
        return Err("Files timed in SMPTE frames are not supported.".into());
    }
    let ppq = div as f64;
    let mut evs: Vec<Cev> = Vec::new();
    let mut tempo: Option<(u64, u32)> = None;
    for _ in 0..ntrks {
        if r.i + 8 > bytes.len() {
            break;
        }
        let id = r.take(4)?.to_vec();
        let len = r.u32()? as usize;
        let end = (r.i + len).min(bytes.len());
        if id != b"MTrk" {
            r.i = end;
            continue;
        }
        let mut t: u64 = 0;
        let mut running = 0u8;
        while r.i < end {
            t += r.vlq()? as u64;
            let mut st = r.byte()?;
            if st < 0x80 {
                // running status: this byte is the first data byte
                if running == 0 {
                    return Err("A track in the file is malformed.".into());
                }
                r.i -= 1;
                st = running;
            }
            match st {
                0xff => {
                    let kind = r.byte()?;
                    let n = r.vlq()? as usize;
                    let data = r.take(n)?;
                    if kind == 0x51 && n == 3 && tempo.is_none_or(|(tt, _)| t < tt) {
                        tempo = Some((t, u32::from_be_bytes([0, data[0], data[1], data[2]])));
                    }
                    if kind == 0x2f {
                        break;
                    }
                }
                0xf0 | 0xf7 => {
                    let n = r.vlq()? as usize;
                    r.take(n)?;
                }
                0x80..=0xef => {
                    running = st;
                    let a = r.byte()?;
                    let b = if matches!(st & 0xf0, 0xc0 | 0xd0) { 0 } else { r.byte()? };
                    evs.push(Cev {
                        tick: t,
                        ord: evs.len(),
                        status: st,
                        a,
                        b,
                    });
                }
                _ => return Err("A track in the file is malformed.".into()),
            }
        }
        r.i = end;
    }
    evs.sort_by_key(|e| (e.tick, e.ord));
    // Slide comes from CC 74 if the file uses it, else from the mod wheel.
    let slide_cc = if evs.iter().any(|e| e.status & 0xf0 == 0xb0 && e.a == 74) { 74 } else { 1 };
    let beats = |t: u64| t as f64 / ppq;

    struct Chan {
        range: f64,
        rpn: (u8, u8),
        bend: f64,
        slide: f64,
        open: Vec<Open>,
    }
    let mut ch: Vec<Chan> = (0..16)
        .map(|_| Chan {
            range: 2.0,
            rpn: (127, 127),
            bend: 0.0,
            slide: 0.0,
            open: Vec::new(),
        })
        .collect();
    let mut out: Vec<Note> = Vec::new();
    let close = |o: Open, end: u64, out: &mut Vec<Note>| {
        let d = beats(end.max(o.start + 1) - o.start);
        out.push(Note {
            id: next_note_id(),
            s: beats(o.start),
            d,
            p: o.key as i32,
            v: (o.vel as f64 / 127.0).clamp(0.05, 1.0),
            b: simplify_curve(&o.bend, d, 0.02),
            m: simplify_curve(&o.slide, d, 0.01),
            parts: crate::engine::PART_A,
        });
    };
    for e in &evs {
        let c = &mut ch[(e.status & 0x0f) as usize];
        match e.status & 0xf0 {
            0x90 if e.b > 0 => c.open.push(Open {
                key: e.a,
                start: e.tick,
                vel: e.b,
                bend: vec![[0.0, c.bend]],
                slide: vec![[0.0, c.slide]],
            }),
            0x80 | 0x90 => {
                if let Some(i) = c.open.iter().position(|o| o.key == e.a) {
                    let o = c.open.remove(i);
                    close(o, e.tick, &mut out);
                }
            }
            0xe0 => {
                c.bend = ((e.a as u16 | (e.b as u16) << 7) as f64 - 8192.0) / 8192.0 * c.range;
                for o in &mut c.open {
                    push_point(&mut o.bend, beats(e.tick - o.start), c.bend);
                }
            }
            0xb0 => match e.a {
                101 => c.rpn.0 = e.b,
                100 => c.rpn.1 = e.b,
                6 if c.rpn == (0, 0) => c.range = (e.b as f64).max(1.0),
                n if n == slide_cc => {
                    c.slide = if slide_cc == 74 { ((e.b as f64 - 64.0) / 63.5).clamp(-1.0, 1.0) } else { e.b as f64 / 127.0 };
                    for o in &mut c.open {
                        push_point(&mut o.slide, beats(e.tick - o.start), c.slide);
                    }
                }
                // All notes off, all sound off.
                120 | 123 => {
                    for o in std::mem::take(&mut c.open) {
                        close(o, e.tick, &mut out);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    let last = evs.last().map_or(0, |e| e.tick);
    for c in &mut ch {
        for o in std::mem::take(&mut c.open) {
            close(o, last, &mut out);
        }
    }
    if out.is_empty() {
        return Err("The file has no notes.".into());
    }
    // Loop length: the shortest that holds every note, up to 16 bars.
    let max_beats = *BARS.last().unwrap() as f64 * 4.0;
    let before = out.len();
    out.retain(|n| n.s < max_beats - 1e-9);
    let dropped = before - out.len();
    for n in &mut out {
        n.d = n.d.min(max_beats - n.s).max(1.0 / 64.0);
    }
    let end = out.iter().map(|n| n.s + n.d).fold(0.0, f64::max);
    let bars = BARS.iter().copied().find(|&b| b as f64 * 4.0 >= end - 1e-6).unwrap_or(*BARS.last().unwrap());
    out.sort_by(|a, b| a.s.partial_cmp(&b.s).unwrap_or(std::cmp::Ordering::Equal).then(a.p.cmp(&b.p)));
    Ok(Imported {
        notes: out,
        bpm: tempo.map(|(_, us)| 60_000_000.0 / us.max(1) as f64),
        bars,
        dropped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::example_notes;

    fn song(notes: Vec<Note>) -> Song {
        Song {
            bpm: 97,
            bars: 4,
            snap: 3,
            metro: false,
            notes,
            example: false,
        }
    }

    #[test]
    fn round_trip_keeps_notes_and_curves() {
        let s = song(example_notes());
        let bytes = export(&s);
        let im = import(&bytes).unwrap();
        assert_eq!(im.bars, 4);
        assert_eq!(im.dropped, 0);
        assert!((im.bpm.unwrap() - 97.0).abs() < 0.01);
        assert_eq!(im.notes.len(), s.notes.len());
        let mut want: Vec<&Note> = s.notes.iter().collect();
        want.sort_by(|a, b| a.s.partial_cmp(&b.s).unwrap().then(a.p.cmp(&b.p)));
        for (a, b) in want.iter().zip(&im.notes) {
            assert_eq!((a.p, (a.s * 480.0).round(), (a.d * 480.0).round()), (b.p, (b.s * 480.0).round(), (b.d * 480.0).round()));
            assert!((a.v - b.v).abs() < 0.01);
            assert_eq!(a.b.is_some(), b.b.is_some(), "bend of {} at {}", a.p, a.s);
            assert_eq!(a.m.is_some(), b.m.is_some(), "slide of {} at {}", a.p, a.s);
            // Curves match wherever they are sampled.
            for k in 0..=20 {
                let t = a.d * k as f64 / 20.0;
                if let (Some(x), Some(y)) = (&a.b, &b.b) {
                    assert!((curve(x, t) - curve(y, t)).abs() < 0.15, "bend at {t}: {x:?} vs {y:?}");
                }
                if let (Some(x), Some(y)) = (&a.m, &b.m) {
                    assert!((curve(x, t) - curve(y, t)).abs() < 0.08, "slide at {t}: {x:?} vs {y:?}");
                }
            }
        }
    }

    #[test]
    fn plain_files_use_channel_bend_and_mod_wheel() {
        // Format 1: a tempo track, then a track with running status, a ±2 bend and the mod wheel.
        let mut f = b"MThd\0\0\0\x06\0\x01\0\x02\0\x60".to_vec();
        let t0: &[u8] = &[0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20, 0x00, 0xff, 0x2f, 0x00];
        f.extend_from_slice(b"MTrk");
        f.extend_from_slice(&(t0.len() as u32).to_be_bytes());
        f.extend_from_slice(t0);
        let t1: &[u8] = &[
            0x00, 0x91, 60, 100, // note on, channel 2
            0x00, 64, 90, // running status: another note on
            0x60, 0xe1, 0x00, 0x60, // a beat later: bend to +1 semitone (12288)
            0x00, 0xb1, 1, 127, // mod wheel full
            0x60, 0x81, 60, 0, // note off
            0x00, 0x91, 64, 0, // note on velocity 0 = off
            0x00, 0xff, 0x2f, 0x00,
        ];
        f.extend_from_slice(b"MTrk");
        f.extend_from_slice(&(t1.len() as u32).to_be_bytes());
        f.extend_from_slice(t1);
        let im = import(&f).unwrap();
        assert!((im.bpm.unwrap() - 120.0).abs() < 0.01);
        assert_eq!(im.notes.len(), 2);
        let n = &im.notes[0];
        assert_eq!((n.p, n.s, n.d), (60, 0.0, 2.0));
        let b = n.b.as_ref().unwrap();
        assert!((curve(b, 1.5) - 1.0).abs() < 1e-9);
        assert!((curve(n.m.as_ref().unwrap(), 1.5) - 1.0).abs() < 1e-9);
        assert_eq!(im.bars, 1);
    }

    #[test]
    fn long_files_are_cut_to_sixteen_bars() {
        let notes = (0..80).map(|i| Note { id: i, s: i as f64, d: 1.0, p: 60, v: 0.8, b: None, m: None, parts: crate::engine::PART_A }).collect();
        let mut s = song(notes);
        s.bars = 16;
        let im = import(&export(&s)).unwrap();
        assert_eq!((im.bars, im.notes.len(), im.dropped), (16, 64, 16));
    }

    #[test]
    fn rejects_other_files() {
        assert!(import(b"RIFF....").is_err());
        assert!(import(b"MThd\0\0\0\x06\0\0\0\x01").is_err());
    }
}
