//! A compact binary form of [`Msg`] batches and [`Ev`] lists, for the trip between the UI
//! thread and the web version's AudioWorklet. Little-endian; decoding never panics and stops
//! at the first malformed item.

use crate::engine::{ArpParams, Ev, Msg, SeqNote};
use crate::presets::{Patch, NPARAMS, P};
use std::sync::Arc;

#[derive(Default)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn curve(&mut self, c: &Option<Vec<[f64; 2]>>) {
        match c {
            None => self.u32(u32::MAX),
            Some(c) => {
                self.u32(c.len() as u32);
                for p in c {
                    self.f64(p[0]);
                    self.f64(p[1]);
                }
            }
        }
    }

    pub fn msg(&mut self, m: &Msg) {
        match m {
            Msg::Params(part, pairs) => {
                self.u8(0);
                self.u8(*part);
                self.u32(pairs.len() as u32);
                for &(k, v) in pairs {
                    self.u32(k as u32);
                    self.f64(v);
                }
            }
            Msg::Patch(part, p) => {
                self.u8(1);
                self.u8(*part);
                for v in p.0 {
                    self.f64(v);
                }
            }
            Msg::Arp(a) => {
                self.u8(2);
                self.u8(a.on as u8);
                self.u8(a.pat);
                self.f64(a.div);
                self.i32(a.oct);
                self.f64(a.gate);
                self.f64(a.swing);
                self.u8(a.latch as u8);
            }
            Msg::On { id, n, v, b, e, direct, parts } => {
                self.u8(3);
                self.i64(*id);
                self.i32(*n);
                self.f64(*v);
                self.f64(*b);
                self.f64(*e);
                self.u8(*direct as u8);
                self.u8(*parts);
            }
            Msg::Off(id) => {
                self.u8(4);
                self.i64(*id);
            }
            Msg::Expr(id, e) => {
                self.u8(5);
                self.i64(*id);
                self.f64(*e);
            }
            Msg::Bend(id, b) => {
                self.u8(6);
                self.i64(*id);
                self.f64(*b);
            }
            Msg::Legato(id, n) => {
                self.u8(7);
                self.i64(*id);
                self.i32(*n);
            }
            Msg::AllOff => self.u8(8),
            Msg::Kill => self.u8(9),
            Msg::Tempo(b) => {
                self.u8(10);
                self.f64(*b);
            }
            Msg::Seq { notes, len } => {
                self.u8(11);
                self.u32(notes.len() as u32);
                for n in notes {
                    self.0.extend_from_slice(&n.id.to_le_bytes());
                    self.f64(n.s);
                    self.f64(n.d);
                    self.i32(n.p);
                    self.f64(n.v);
                    self.curve(&n.b);
                    self.curve(&n.m);
                    self.u8(n.parts);
                }
                self.f64(*len);
            }
            Msg::Play(pos) => {
                self.u8(12);
                self.f64(*pos);
            }
            Msg::Stop => self.u8(13),
            Msg::Metro(on) => {
                self.u8(14);
                self.u8(*on as u8);
            }
        }
    }

    pub fn ev(&mut self, e: &Ev) {
        match e {
            Ev::NoteStart { id, n, nid, parts } => {
                self.u8(0);
                self.i64(*id);
                self.i32(*n);
                self.u8(*parts);
                match nid {
                    Some(x) => {
                        self.u8(1);
                        self.0.extend_from_slice(&x.to_le_bytes());
                    }
                    None => self.u8(0),
                }
            }
            Ev::NoteEnd { id } => {
                self.u8(1);
                self.i64(*id);
            }
            Ev::Pos(b) => {
                self.u8(2);
                self.f64(*b);
            }
            Ev::Voices(n) => {
                self.u8(3);
                self.u32(*n as u32);
            }
        }
    }
}

pub fn encode_msgs(ms: &[Msg]) -> Vec<u8> {
    let mut w = Writer::default();
    for m in ms {
        w.msg(m);
    }
    w.0
}

pub fn encode_evs(es: &[Ev]) -> Vec<u8> {
    let mut w = Writer::default();
    for e in es {
        w.ev(e);
    }
    w.0
}

pub struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Reader { b, i: 0 }
    }
    pub fn done(&self) -> bool {
        self.i >= self.b.len()
    }
    fn take<const K: usize>(&mut self) -> Option<[u8; K]> {
        let s = self.b.get(self.i..self.i + K)?;
        self.i += K;
        s.try_into().ok()
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take::<1>()?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take()?))
    }
    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take()?))
    }
    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take()?))
    }
    fn curve(&mut self) -> Option<Option<Vec<[f64; 2]>>> {
        let n = self.u32()?;
        if n == u32::MAX {
            return Some(None);
        }
        if (n as usize).saturating_mul(16) > self.b.len() - self.i {
            return None;
        }
        let mut c = Vec::with_capacity(n as usize);
        for _ in 0..n {
            c.push([self.f64()?, self.f64()?]);
        }
        Some(Some(c))
    }

    pub fn msg(&mut self) -> Option<Msg> {
        Some(match self.u8()? {
            0 => {
                let part = self.u8()?;
                let n = self.u32()?;
                let mut v = Vec::new();
                for _ in 0..n {
                    let k = *P::ALL.get(self.u32()? as usize)?;
                    v.push((k, self.f64()?));
                }
                Msg::Params(part, v)
            }
            1 => {
                let part = self.u8()?;
                let mut p = [0.0; NPARAMS];
                for x in p.iter_mut() {
                    *x = self.f64()?;
                }
                Msg::Patch(part, Patch(p))
            }
            2 => Msg::Arp(ArpParams {
                on: self.u8()? != 0,
                pat: self.u8()?,
                div: self.f64()?,
                oct: self.i32()?,
                gate: self.f64()?,
                swing: self.f64()?,
                latch: self.u8()? != 0,
            }),
            3 => Msg::On {
                id: self.i64()?,
                n: self.i32()?,
                v: self.f64()?,
                b: self.f64()?,
                e: self.f64()?,
                direct: self.u8()? != 0,
                parts: self.u8()?,
            },
            4 => Msg::Off(self.i64()?),
            5 => Msg::Expr(self.i64()?, self.f64()?),
            6 => Msg::Bend(self.i64()?, self.f64()?),
            7 => Msg::Legato(self.i64()?, self.i32()?),
            8 => Msg::AllOff,
            9 => Msg::Kill,
            10 => Msg::Tempo(self.f64()?),
            11 => {
                let n = self.u32()?;
                let mut notes = Vec::new();
                for _ in 0..n {
                    notes.push(Arc::new(SeqNote {
                        id: self.u64()?,
                        s: self.f64()?,
                        d: self.f64()?,
                        p: self.i32()?,
                        v: self.f64()?,
                        b: self.curve()?,
                        m: self.curve()?,
                        parts: self.u8()?,
                    }));
                }
                Msg::Seq { notes, len: self.f64()? }
            }
            12 => Msg::Play(self.f64()?),
            13 => Msg::Stop,
            14 => Msg::Metro(self.u8()? != 0),
            _ => return None,
        })
    }

    pub fn ev(&mut self) -> Option<Ev> {
        Some(match self.u8()? {
            0 => Ev::NoteStart {
                id: self.i64()?,
                n: self.i32()?,
                parts: self.u8()?,
                nid: if self.u8()? != 0 { Some(self.u64()?) } else { None },
            },
            1 => Ev::NoteEnd { id: self.i64()? },
            2 => Ev::Pos(self.f64()?),
            3 => Ev::Voices(self.u32()? as usize),
            _ => return None,
        })
    }
}

/// Decode a batch, calling `f` for each message up to the first malformed one.
pub fn decode_msgs(b: &[u8], mut f: impl FnMut(Msg)) {
    let mut r = Reader::new(b);
    while !r.done() {
        match r.msg() {
            Some(m) => f(m),
            None => break,
        }
    }
}

pub fn decode_evs(b: &[u8], mut f: impl FnMut(Ev)) {
    let mut r = Reader::new(b);
    while !r.done() {
        match r.ev() {
            Some(e) => f(e),
            None => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::patch_for;

    #[test]
    fn round_trips() {
        let note = Arc::new(SeqNote {
            id: 77,
            s: 1.5,
            d: 0.25,
            p: 64,
            v: 0.8,
            b: Some(vec![[0.0, 0.0], [0.2, 1.5]]),
            m: None,
            parts: 3,
        });
        let ms = vec![
            Msg::Params(1, vec![(P::MIndex, 2.5), (P::Rev, 0.1)]),
            Msg::Patch(0, patch_for("E-Piano")),
            Msg::Arp(ArpParams { on: true, pat: 2, div: 3.0, oct: 2, gate: 0.4, swing: 0.6, latch: true }),
            Msg::On { id: -5, n: 60, v: 0.7, b: 0.1, e: -0.3, direct: true, parts: 2 },
            Msg::Off(9),
            Msg::Expr(3, 0.5),
            Msg::Bend(3, -2.0),
            Msg::Legato(3, 62),
            Msg::AllOff,
            Msg::Kill,
            Msg::Tempo(133.0),
            Msg::Seq { notes: vec![note.clone(), note], len: 8.0 },
            Msg::Play(2.0),
            Msg::Stop,
            Msg::Metro(true),
        ];
        let b = encode_msgs(&ms);
        let mut back = Vec::new();
        decode_msgs(&b, |m| back.push(m));
        assert_eq!(format!("{ms:?}"), format!("{back:?}"));
        // Truncated input stops cleanly.
        let mut n = 0;
        decode_msgs(&b[..b.len() - 1], |_| n += 1);
        assert_eq!(n, ms.len() - 1);

        let es = vec![
            Ev::NoteStart { id: 4, n: 61, nid: Some(12), parts: 3 },
            Ev::NoteStart { id: -4, n: 61, nid: None, parts: 1 },
            Ev::NoteEnd { id: 4 },
            Ev::Pos(3.25),
            Ev::Voices(5),
        ];
        let b = encode_evs(&es);
        let mut back = Vec::new();
        decode_evs(&b, |e| back.push(e));
        assert_eq!(es, back);
    }
}
