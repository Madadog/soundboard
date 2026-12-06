//! The touch keyboard: layout geometry, drawing, and playing with fingers, mouse and the
//! computer keyboard.

use crate::app::App;
use crate::engine::{Msg, NoteId};
use crate::platform::now;
use crate::state::*;
use crate::theme::{self, alpha};
use egui::epaint::{Mesh, Vertex};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke};
use std::collections::HashMap;

const S3: f32 = 1.732_050_8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyKind {
    White,
    Black,
    Pad,
    Hex,
}

#[derive(Clone, Debug)]
pub struct Key {
    pub kind: KeyKind,
    pub note: i32,
    /// Its row, counted from the bottom.
    pub row: usize,
    /// Its column from the left: on a piano row the white key's index (a black key counts with
    /// the white key to its right), on a grid or hex the column. For splits by column.
    pub col: i32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub cx: f32,
    pub cy: f32,
    pub ux: f32,
    pub uy: f32,
    pub i: usize,
    pub off: bool,
    /// Which layout build this key belongs to.
    pub lid: u64,
}

#[derive(Clone, Debug)]
pub struct Seg {
    pub a: f32,
    pub b: f32,
    pub note: i32,
    pub key: Key,
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub top: f32,
    pub bottom: f32,
    pub keys_top: f32,
    pub keys_h: f32,
    pub bh: f32,
    pub xw: f64,
    pub first_wi: i64,
    pub whites: Vec<usize>,
    pub blacks: Vec<usize>,
    pub seg_w: Vec<Seg>,
    pub seg_b: Vec<Seg>,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub kind: LayoutKind,
    pub keys: Vec<Key>,
    pub rows: Vec<Row>,
    pub row_segs: Vec<Vec<Seg>>,
    pub w: f32,
    pub h: f32,
    nrows: usize,
    ncols: usize,
    gap: f32,
    band_h: f32,
    ww: f32,
    cw: f32,
    ch: f32,
    pub sx: f32,
    pub sy: f32,
    ox: f32,
    oy: f32,
    pub pointy: bool,
}

/* ---------------- piano geometry ---------------- */
// Black keys use the "twelve equal widths at the back" proportions: centre offsets
// from the left edge of the white key below them, in white-key widths.
fn boff(pc: usize) -> f64 {
    match pc {
        0 => 0.9,
        2 => 1.1,
        5 => 0.857,
        7 => 1.0,
        9 => 1.143,
        _ => 1.0,
    }
}
const BW: f64 = 0.58;
const WHITE_IN_OCT: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const WHITE_IDX: [i64; 12] = [0, -1, 1, -1, 2, 3, -1, 4, -1, 5, -1, 6];
fn white_pos(n: i32) -> i64 {
    n.div_euclid(12) as i64 * 7 + WHITE_IDX[pc_of(n)]
}
fn white_note(wi: i64) -> i32 {
    (wi.div_euclid(7) * 12) as i32 + WHITE_IN_OCT[wi.rem_euclid(7) as usize]
}
fn key_left(n: i32) -> f64 {
    if !is_black(n) {
        return white_pos(n) as f64;
    }
    white_pos(n - 1) as f64 + boff(pc_of(n - 1)) - BW / 2.0
}
pub fn piano_start(c: &LayoutCfg, r: i32) -> i32 {
    let mut n = c.base + r * c.row_stride;
    if c.snap && is_black(n) {
        n -= 1;
    }
    n
}
pub fn piano_span(c: &LayoutCfg) -> i32 {
    let mut n = c.base;
    if is_black(n) {
        n -= 1;
    }
    let s = n;
    for _ in 0..c.cols {
        n += if is_black(n + 1) { 2 } else { 1 };
    }
    n - s
}

/// Hex grids use offset coordinates on screen and axial coordinates for pitch,
/// so every key keeps the same six neighbour intervals (isomorphic layout).
pub fn hex_field(orient: Orient, rows: i32, cols: i32) -> (f32, f32) {
    let (rows, cols) = (rows as f32, cols as f32);
    if orient == Orient::Cols {
        (1.5 * (cols - 1.0) + 2.0, S3 * (rows + if cols > 1.0 { 0.5 } else { 0.0 }))
    } else {
        (S3 * (cols + if rows > 1.0 { 0.5 } else { 0.0 }), 1.5 * (rows - 1.0) + 2.0)
    }
}

fn center_segs(list: &[&Key]) -> Vec<Seg> {
    let n = list.len();
    (0..n)
        .map(|i| {
            let k = list[i];
            let prev = if i > 0 { Some(list[i - 1]) } else { None };
            let next = list.get(i + 1).copied();
            let a = match prev {
                Some(p) => (p.cx + k.cx) / 2.0,
                None => k.cx - next.map_or(k.w / 2.0, |nx| (nx.cx - k.cx) / 2.0),
            };
            let b = match next {
                Some(nx) => (k.cx + nx.cx) / 2.0,
                None => k.cx + prev.map_or(k.w / 2.0, |p| (k.cx - p.cx) / 2.0),
            };
            Seg {
                a,
                b,
                note: k.note,
                key: k.clone(),
            }
        })
        .collect()
}

impl Layout {
    pub fn build(kb: &Kb, w: f32, h: f32, lid: u64) -> Layout {
        let c = *kb.cfg();
        let mut l = Layout {
            kind: kb.layout,
            keys: Vec::new(),
            rows: Vec::new(),
            row_segs: Vec::new(),
            w,
            h,
            nrows: c.rows as usize,
            ncols: c.cols as usize,
            gap: 0.0,
            band_h: 0.0,
            ww: 0.0,
            cw: 0.0,
            ch: 0.0,
            sx: 1.0,
            sy: 1.0,
            ox: 0.0,
            oy: 0.0,
            pointy: true,
        };
        let key = |kind, note, row, col: i64, x: f32, y: f32, w: f32, h: f32| Key {
            kind,
            note,
            row,
            col: col as i32,
            x,
            y,
            w,
            h,
            cx: x + w / 2.0,
            cy: y + h / 2.0,
            ux: 0.0,
            uy: 0.0,
            i: 0,
            off: !(0..=127).contains(&note),
            lid,
        };
        match kb.layout {
            LayoutKind::Piano => {
                let (rows, cols) = (c.rows as usize, c.cols as f64);
                let gap = if rows > 1 { (h * 0.02).round().clamp(6.0, 14.0) } else { 0.0 };
                let band_h = (h - gap * (rows as f32 - 1.0)) / rows as f32;
                let felt = (band_h * 0.04).round().clamp(3.0, 6.0);
                let ww = w / cols as f32;
                l.gap = gap;
                l.band_h = band_h;
                l.ww = ww;
                for r in 0..rows {
                    let top = h - (r as f32 + 1.0) * band_h - r as f32 * gap;
                    let keys_top = top + felt;
                    let keys_h = band_h - felt;
                    let xw = key_left(piano_start(&c, r as i32));
                    let first_wi = (xw + 1e-9).floor() as i64;
                    let mut row = Row {
                        top,
                        bottom: top + band_h,
                        keys_top,
                        keys_h,
                        bh: keys_h * 0.62,
                        xw,
                        first_wi,
                        ..Default::default()
                    };
                    let mut wi = first_wi;
                    while (wi as f64) < xw + cols - 1e-9 {
                        row.whites.push(l.keys.len());
                        l.keys
                            .push(key(KeyKind::White, white_note(wi), r, wi - first_wi, ((wi as f64 - xw) * ww as f64) as f32, keys_top, ww, keys_h));
                        wi += 1;
                    }
                    let mut wi = first_wi - 1;
                    while (wi as f64) < xw + cols {
                        let wn = white_note(wi);
                        if is_black(wn + 1) {
                            let left = wi as f64 + boff(pc_of(wn)) - BW / 2.0;
                            if !(left + BW <= xw + 1e-9 || left >= xw + cols - 1e-9) {
                                row.blacks.push(l.keys.len());
                                l.keys
                                    .push(key(KeyKind::Black, wn + 1, r, wi + 1 - first_wi, ((left - xw) * ww as f64) as f32, keys_top, (BW * ww as f64) as f32, row.bh));
                            }
                        }
                        wi += 1;
                    }
                    l.rows.push(row);
                }
            }
            LayoutKind::Grid => {
                let cw = w / c.cols as f32;
                let ch = h / c.rows as f32;
                l.cw = cw;
                l.ch = ch;
                for r in 0..c.rows {
                    for col in 0..c.cols {
                        let x = col as f32 * cw;
                        let y = h - (r as f32 + 1.0) * ch;
                        l.keys.push(key(KeyKind::Pad, c.base + col * c.col_stride + r * c.row_stride, r as usize, col as i64, x, y, cw, ch));
                    }
                }
            }
            LayoutKind::Hex => {
                let pointy = c.orient != Orient::Cols;
                let (uw, uh) = hex_field(c.orient, c.rows, c.cols);
                let (mut sx, mut sy) = (w / uw, h / uh);
                let k = 1.5; // most a hexagon may be stretched to fill the screen
                if sx > sy * k {
                    sx = sy * k;
                } else if sy > sx * k {
                    sy = sx * k;
                }
                let ox = (w - uw * sx) / 2.0;
                let oy = (h - uh * sy) / 2.0;
                l.sx = sx;
                l.sy = sy;
                l.ox = ox;
                l.oy = oy;
                l.pointy = pointy;
                for r in 0..c.rows {
                    for col in 0..c.cols {
                        let (ux, uy, note);
                        if pointy {
                            ux = S3 * (col as f32 + 0.5 + 0.5 * (r & 1) as f32);
                            uy = uh - (1.0 + 1.5 * r as f32);
                            note = c.base + (col - r.div_euclid(2)) * c.col_stride + r * c.row_stride;
                        } else {
                            ux = 1.0 + 1.5 * col as f32;
                            uy = uh - (S3 / 2.0 + S3 * (r as f32 + 0.5 * (col & 1) as f32));
                            note = c.base + col * c.col_stride + (r - col.div_euclid(2)) * c.row_stride;
                        }
                        let cx = ox + ux * sx;
                        let cy = oy + uy * sy;
                        let hw = (if pointy { S3 / 2.0 } else { 1.0 }) * sx;
                        let hh = (if pointy { 1.0 } else { S3 / 2.0 }) * sy;
                        let mut kk = key(KeyKind::Hex, note, r as usize, col as i64, cx - hw, cy - hh, 2.0 * hw, 2.0 * hh);
                        kk.ux = ux;
                        kk.uy = uy;
                        l.keys.push(kk);
                    }
                }
            }
        }
        for (i, k) in l.keys.iter_mut().enumerate() {
            k.i = i;
        }
        // Row strips a finger crosses when sliding sideways.
        match l.kind {
            LayoutKind::Piano => {
                for ri in 0..l.rows.len() {
                    let whites: Vec<Key> = l.rows[ri].whites.iter().map(|&i| l.keys[i].clone()).collect();
                    let blacks: Vec<Key> = l.rows[ri].blacks.iter().map(|&i| l.keys[i].clone()).collect();
                    let seg_w = whites
                        .iter()
                        .map(|k| Seg {
                            a: k.x,
                            b: k.x + k.w,
                            note: k.note,
                            key: k.clone(),
                        })
                        .collect();
                    // Above the black keys' lower ends: black keys alternating with the white keys' top ends.
                    let mut top2 = Vec::new();
                    for k in &whites {
                        let (mut a, mut b) = (k.x, k.x + k.w);
                        for bk in &blacks {
                            if bk.x + bk.w <= a || bk.x >= b {
                                continue;
                            }
                            if bk.x <= a {
                                a = a.max(bk.x + bk.w);
                            } else {
                                b = b.min(bk.x);
                            }
                        }
                        if b > a {
                            top2.push(Seg {
                                a,
                                b,
                                note: k.note,
                                key: k.clone(),
                            });
                        }
                    }
                    for bk in &blacks {
                        top2.push(Seg {
                            a: bk.x,
                            b: bk.x + bk.w,
                            note: bk.note,
                            key: bk.clone(),
                        });
                    }
                    top2.sort_by(|p, q| p.a.partial_cmp(&q.a).unwrap_or(std::cmp::Ordering::Equal));
                    l.rows[ri].seg_w = seg_w;
                    l.rows[ri].seg_b = top2;
                }
            }
            LayoutKind::Grid => {
                for r in 0..l.nrows {
                    l.row_segs.push(
                        l.keys[r * l.ncols..(r + 1) * l.ncols]
                            .iter()
                            .map(|k| Seg {
                                a: k.x,
                                b: k.x + k.w,
                                note: k.note,
                                key: k.clone(),
                            })
                            .collect(),
                    );
                }
            }
            LayoutKind::Hex => {
                for r in 0..l.nrows {
                    let mut ks: Vec<&Key> = l.keys.iter().filter(|k| k.row == r).collect();
                    ks.sort_by(|p, q| p.cx.partial_cmp(&q.cx).unwrap_or(std::cmp::Ordering::Equal));
                    l.row_segs.push(center_segs(&ks));
                }
            }
        }
        l
    }

    /// The key under a point (local coordinates).
    pub fn hit(&self, x: f32, y: f32) -> Option<&Key> {
        match self.kind {
            LayoutKind::Piano => {
                let rows = self.rows.len();
                let pitch = self.band_h + self.gap;
                let rt = (((y + self.gap / 2.0) / pitch).floor() as i64).clamp(0, rows as i64 - 1) as usize;
                let row = &self.rows[rows - 1 - rt];
                if y < row.keys_top + row.bh {
                    for &i in &row.blacks {
                        let k = &self.keys[i];
                        if x >= k.x && x < k.x + k.w {
                            return Some(k);
                        }
                    }
                }
                let wi = (row.xw + (x / self.ww) as f64 + 1e-9).floor() as i64 - row.first_wi;
                let wi = wi.clamp(0, row.whites.len() as i64 - 1) as usize;
                row.whites.get(wi).map(|&i| &self.keys[i])
            }
            LayoutKind::Grid => {
                let col = ((x / self.cw).floor() as i64).clamp(0, self.ncols as i64 - 1) as usize;
                let r = self.nrows - 1 - ((y / self.ch).floor() as i64).clamp(0, self.nrows as i64 - 1) as usize;
                self.keys.get(r * self.ncols + col)
            }
            LayoutKind::Hex => {
                let ux = (x - self.ox) / self.sx;
                let uy = (y - self.oy) / self.sy;
                let mut best = None;
                let mut bd = 1.0;
                for k in &self.keys {
                    let (dx, dy) = (k.ux - ux, k.uy - uy);
                    let d = dx * dx + dy * dy;
                    if d < bd {
                        bd = d;
                        best = Some(k);
                    }
                }
                best
            }
        }
    }

    pub fn segs_for(&self, k: &Key, y: f32) -> Vec<Seg> {
        if self.kind == LayoutKind::Piano {
            if let Some(row) = self.rows.get(k.row) {
                return if y < row.keys_top + row.bh { row.seg_b.clone() } else { row.seg_w.clone() };
            }
            return Vec::new();
        }
        self.row_segs.get(k.row).cloned().unwrap_or_default()
    }
}

// Row strips: which key a finger is over along its row, and a continuous pitch for bends.
const FLAT: f32 = 0.5; // in rounded mode, the middle share of each key that holds the key's exact pitch
pub fn seg_index(segs: &[Seg], x: f32) -> usize {
    let mut i = 0;
    while i + 1 < segs.len() && x >= segs[i].b {
        i += 1;
    }
    i
}
pub fn pitch_at(segs: &[Seg], x: f32, share: f32) -> f64 {
    if segs.is_empty() {
        return 0.0;
    }
    let i = seg_index(segs, x);
    let s = &segs[i];
    let mid = (s.a + s.b) / 2.0;
    let flat = ((s.b - s.a) / 2.0) * share;
    if x >= mid - flat && x <= mid + flat {
        return s.note as f64;
    }
    let j = if x > mid { i as i64 + 1 } else { i as i64 - 1 };
    if j < 0 || j >= segs.len() as i64 {
        // Past the outermost key centre: continuous mode keeps the last step's slope.
        if share > 0.0 || segs.len() < 2 {
            return s.note as f64;
        }
        let t = &segs[if x > mid { i - 1 } else { i + 1 }];
        return s.note as f64 + ((s.note - t.note) as f64 * (x - mid) as f64) / (mid - (t.a + t.b) / 2.0) as f64;
    }
    let t = &segs[j as usize];
    let t_mid = (t.a + t.b) / 2.0;
    let t_flat = ((t.b - t.a) / 2.0) * share;
    let x0 = if x > mid { mid + flat } else { t_mid + t_flat };
    let x1 = if x > mid { t_mid - t_flat } else { mid - flat };
    let (lo, hi) = if x > mid { (s.note as f64, t.note as f64) } else { (t.note as f64, s.note as f64) };
    lo + (hi - lo) * (((x - x0) / (x1 - x0).max(1e-6)) as f64).clamp(0.0, 1.0)
}

/* ---------------- visual voices ---------------- */
/// A sounding note as the keyboard shows it: the key glow follows the carrier envelope.
/// Arpeggiator steps use negative ids; held keys feeding the arpeggiator show as pressed
/// without an envelope.
#[derive(Clone, Debug)]
pub struct Vis {
    pub note: i32,
    /// Which parts play it.
    pub parts: u8,
    pub key: i64,
    pub lid: u64,
    pub t_on: f64,
    pub t_off: Option<f64>,
    pub g: f32,
    pub held: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Glow {
    pub g: f32,
    pub pressed: bool,
    /// Only part B plays it: it glows in B's colour.
    pub b: bool,
}

/* ---------------- fingers ---------------- */
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PtrId {
    Mouse,
    Touch(u64),
}

/// Per finger: the key under it, its voice, where the gesture started, the row strip it
/// slides along, and the last bend and slide values sent.
#[derive(Clone, Debug)]
pub struct Finger {
    pub key: Option<Key>,
    pub vid: NoteId,
    pub lid: u64,
    pub y0: f32,
    pub lock_y: f32,
    pub kh: f32,
    pub ex: f64,
    pub bend: f64,
    pub b0: f64,
    pub bx0: f32,
    pub bw: f32,
    pub segs: Option<Vec<Seg>>,
    pub vnote: i32,
}

/// Computer keyboard: Z row = lower octave, Q row = upper octave, from the C at or below the lowest key.
pub fn qwerty(k: egui::Key) -> Option<i32> {
    use egui::Key::*;
    Some(match k {
        Z => 0,
        S => 1,
        X => 2,
        D => 3,
        C => 4,
        V => 5,
        G => 6,
        B => 7,
        H => 8,
        N => 9,
        J => 10,
        M => 11,
        Comma => 12,
        L => 13,
        Period => 14,
        Semicolon => 15,
        Slash => 16,
        Q => 12,
        Num2 => 13,
        W => 14,
        Num3 => 15,
        E => 16,
        R => 17,
        Num5 => 18,
        T => 19,
        Num6 => 20,
        Y => 21,
        Num7 => 22,
        U => 23,
        I => 24,
        Num9 => 25,
        O => 26,
        Num0 => 27,
        P => 28,
        _ => return None,
    })
}

impl App {
    fn flat_share(&self) -> f32 {
        if self.kb.x_pitch == XPitch::Cont {
            0.0
        } else {
            FLAT
        }
    }

    pub fn rebuild_layout(&mut self) {
        self.layout_id += 1;
        self.layout = Layout::build(&self.kb, self.bed.width().max(1.0), self.bed.height().max(1.0), self.layout_id);
    }

    fn slide_value(&self, s: &Finger, y: f32) -> f64 {
        let lock = !self.kb.y_retrig;
        let h = self.layout.h;
        if self.kb.y_from == YFrom::Bottom {
            if lock {
                return ((h - y) / h).clamp(0.0, 1.0) as f64;
            }
            return s.key.as_ref().map_or(0.0, |k| ((k.y + k.h - y) / k.h).clamp(0.0, 1.0) as f64);
        }
        let range = if lock { h * 0.5 } else { s.kh };
        (-(y - s.y0) / range.max(1.0)).clamp(-1.0, 1.0) as f64
    }

    fn send(&mut self, m: Msg) {
        if let Some(a) = self.audio.as_mut() {
            a.send(m);
        }
    }

    fn start_note(&mut self, s: &mut Finger, k: Key, x: f32, y: f32, slid: bool) {
        let lock = !self.kb.y_retrig;
        s.lid = self.layout_id;
        s.vid = 0;
        if !slid {
            s.y0 = y;
            s.kh = k.h.max(24.0);
        }
        if !lock || s.segs.is_none() {
            s.segs = Some(self.layout.segs_for(&k, if lock { s.lock_y } else { y }));
        }
        s.key = Some(k.clone());
        if k.off {
            return;
        }
        let yn = ((y - k.y) / k.h).clamp(0.0, 1.0) as f64;
        let vel = if self.kb.vel_pos { 0.45 + 0.55 * yn } else { 0.85 };
        s.vnote = k.note;
        s.b0 = 0.0;
        let mut b = 0.0;
        if self.kb.x_pitch != XPitch::Step {
            let segs = s.segs.as_deref().unwrap_or(&[]);
            let p = pitch_at(segs, x, self.flat_share());
            if slid || !self.kb.x_tune {
                b = (p - k.note as f64).clamp(-12.0, 12.0);
            } else if !segs.is_empty() {
                // Start in tune even if the touch lands off-centre; the offset fades out over one key.
                let sg = &segs[seg_index(segs, x)];
                s.b0 = p - k.note as f64;
                s.bx0 = x;
                s.bw = (sg.b - sg.a).max(8.0);
            }
        }
        s.bend = b;
        s.ex = self.slide_value(s, y);
        self.vid_seq += 1;
        let vid = self.vid_seq;
        s.vid = vid;
        let parts = self.route(k.note, Some(k.row as i32), Some(k.col));
        self.send(Msg::On {
            id: vid,
            n: k.note,
            v: vel,
            b,
            e: s.ex,
            direct: false,
            parts,
        });
        if !self.arp.on {
            self.rec_note_on(vid, k.note, vel, b, s.ex, parts);
        }
        self.vis.insert(
            vid,
            Vis {
                note: k.note,
                parts,
                key: k.i as i64,
                lid: self.layout_id,
                t_on: now(),
                t_off: None,
                g: 0.0,
                held: self.arp.on,
            },
        );
        self.last_note = Some(k.note);
        self.meter = s.ex;
    }

    fn stop_note(&mut self, s: &mut Finger) {
        if s.vid != 0 {
            self.send(Msg::Off(s.vid));
            self.rec_note_off(s.vid);
            if let Some(v) = self.vis.get_mut(&s.vid) {
                if v.t_off.is_none() {
                    v.t_off = Some(now());
                }
            }
            s.vid = 0;
        }
        s.key = None;
    }

    fn legato_to(&mut self, s: &mut Finger, k: Key) {
        s.lid = self.layout_id;
        if let Some(v) = self.vis.get_mut(&s.vid) {
            v.note = k.note;
            v.key = k.i as i64;
            v.lid = self.layout_id;
        }
        if self.kb.x_pitch == XPitch::Step && !k.off {
            s.vnote = k.note;
            self.send(Msg::Legato(s.vid, k.note));
            self.rec_legato(s.vid, k.note);
        }
        self.last_note = Some(k.note);
        s.key = Some(k);
    }

    fn bend_to(&mut self, s: &mut Finger, x: f32, y: f32) {
        let segs = if self.kb.y_retrig {
            match &s.key {
                Some(k) => self.layout.segs_for(k, y),
                None => return,
            }
        } else {
            match &s.segs {
                Some(sg) => sg.clone(),
                None => return,
            }
        };
        if segs.is_empty() {
            return;
        }
        let mut p = pitch_at(&segs, x, self.flat_share());
        if s.b0 != 0.0 {
            let w = (1.0 - (x - s.bx0).abs() / s.bw).clamp(0.0, 1.0) as f64;
            p -= s.b0 * w;
            if w == 0.0 {
                s.b0 = 0.0;
            }
        }
        let b = (p - s.vnote as f64).clamp(-48.0, 48.0);
        if (b - s.bend).abs() >= 0.004 {
            s.bend = b;
            self.send(Msg::Bend(s.vid, b));
            self.rec_bend(s.vid, b);
        }
    }

    fn move_to(&mut self, s: &mut Finger, x: f32, y: f32) {
        let lock = !self.kb.y_retrig;
        let k: Option<Key> = if lock {
            s.segs.as_ref().filter(|sg| !sg.is_empty()).map(|sg| sg[seg_index(sg, x)].key.clone())
        } else {
            self.layout.hit(x, y).cloned()
        };
        let same = match (&k, &s.key) {
            (Some(a), Some(b)) => a.lid == b.lid && a.i == b.i,
            (None, None) => true,
            _ => false,
        };
        if !same {
            let prev = s.key.clone();
            match (k, prev) {
                (Some(k), Some(prev)) if s.lid != self.layout_id && k.note == prev.note && k.row == prev.row => {
                    s.key = Some(k);
                    s.lid = self.layout_id;
                }
                (None, _) => self.stop_note(s),
                (Some(k), prev) if prev.is_none() || s.vid == 0 => {
                    self.stop_note(s);
                    self.start_note(s, k, x, y, false);
                }
                (Some(k), Some(prev)) if k.row != prev.row => {
                    self.stop_note(s);
                    self.start_note(s, k, x, y, false);
                }
                (Some(k), _) if self.kb.x_retrig => {
                    self.stop_note(s);
                    self.start_note(s, k, x, y, true);
                }
                (Some(k), _) => self.legato_to(s, k),
            }
        }
        if s.vid == 0 {
            return;
        }
        if self.kb.x_pitch != XPitch::Step {
            self.bend_to(s, x, y);
        }
        let e = self.slide_value(s, y);
        if (e - s.ex).abs() >= 0.008 {
            s.ex = e;
            self.send(Msg::Expr(s.vid, e));
            self.rec_expr(s.vid, e);
            self.meter = e;
        }
    }

    pub fn finger_down(&mut self, id: PtrId, x: f32, y: f32) {
        self.mark_active();
        let mut s = Finger {
            key: None,
            vid: 0,
            lid: self.layout_id,
            y0: y,
            lock_y: y,
            kh: 1.0,
            ex: 0.0,
            bend: 0.0,
            b0: 0.0,
            bx0: x,
            bw: 1.0,
            segs: None,
            vnote: 0,
        };
        if let Some(k) = self.layout.hit(x, y).cloned() {
            s.segs = Some(self.layout.segs_for(&k, y));
            self.start_note(&mut s, k, x, y, false);
        }
        self.ptrs.insert(id, s);
    }

    pub fn finger_move(&mut self, id: PtrId, x: f32, y: f32) {
        if let Some(mut s) = self.ptrs.remove(&id) {
            self.move_to(&mut s, x, y);
            self.ptrs.insert(id, s);
        }
    }

    pub fn finger_up(&mut self, id: PtrId) {
        if let Some(mut s) = self.ptrs.remove(&id) {
            self.stop_note(&mut s);
            if self.ptrs.is_empty() {
                self.meter = 0.0;
            }
        }
        self.mark_active();
    }

    pub fn qwerty_down(&mut self, key: egui::Key, off: i32) {
        if self.audio.is_none() || self.qdown.contains_key(&key) {
            return;
        }
        self.mark_active();
        let note = self.kb.cfg().base.div_euclid(12) * 12 + off;
        if note > 127 {
            return;
        }
        self.vid_seq += 1;
        let vid = self.vid_seq;
        // The Q row is the upper row; columns count white keys along both rows from Z.
        let upper = off >= 12 && !matches!(key, egui::Key::Comma | egui::Key::L | egui::Key::Period | egui::Key::Semicolon | egui::Key::Slash);
        let col = (white_pos(off) - white_pos(0)) as i32;
        let parts = self.route(note, Some(upper as i32), Some(col));
        self.send(Msg::On {
            id: vid,
            n: note,
            v: 0.8,
            b: 0.0,
            e: 0.0,
            direct: false,
            parts,
        });
        if !self.arp.on {
            self.rec_note_on(vid, note, 0.8, 0.0, 0.0, parts);
        }
        self.vis.insert(
            vid,
            Vis {
                note,
                parts,
                key: -1,
                lid: self.layout_id,
                t_on: now(),
                t_off: None,
                g: 0.0,
                held: self.arp.on,
            },
        );
        self.qdown.insert(key, vid);
        self.last_note = Some(note);
    }

    pub fn qwerty_up(&mut self, key: egui::Key) {
        let Some(vid) = self.qdown.remove(&key) else { return };
        self.send(Msg::Off(vid));
        self.rec_note_off(vid);
        if let Some(v) = self.vis.get_mut(&vid) {
            if v.t_off.is_none() {
                v.t_off = Some(now());
            }
        }
    }

    pub fn release_all(&mut self) {
        let ids: Vec<PtrId> = self.ptrs.keys().copied().collect();
        for id in ids {
            if let Some(mut s) = self.ptrs.remove(&id) {
                self.stop_note(&mut s);
            }
        }
        let t = now();
        for (_, vid) in self.qdown.drain() {
            if let Some(v) = self.vis.get_mut(&vid) {
                if v.t_off.is_none() {
                    v.t_off = Some(t);
                }
            }
        }
        self.send(Msg::AllOff);
        self.meter = 0.0;
    }

    /* ---------------- glow ---------------- */
    /// The glow of a note: its amp envelope, the louder part's where both play it.
    fn env_level(&self, v: &Vis, now: f64) -> f64 {
        crate::engine::parts_of(v.parts).map(|i| self.part_env(i, v, now)).fold(0.0, f64::max)
    }

    fn part_env(&self, part: usize, v: &Vis, now: f64) -> f64 {
        let s = self.part_patch(part);
        let [ka, kd, ks, kr] = crate::presets::amp_env(s);
        let a = s[ka].max(0.0005);
        let d = s[kd].max(0.001);
        let sus = s[ks];
        let r = s[kr].max(0.001);
        let at = |t: f64| if t < a { t / a } else { sus + (1.0 - sus) * ((-6.9078 * (t - a)) / d).exp() };
        let t = now - v.t_on;
        match v.t_off {
            None => at(t),
            Some(off) => {
                let tr = off - v.t_on;
                at(tr) * ((-6.9078 * (t - tr)) / r).exp()
            }
        }
    }

    /// Updates each visual voice's glow, drops finished ones, and returns the glow per key.
    pub fn compute_glow(&mut self, now: f64) -> HashMap<usize, Glow> {
        let mut out = HashMap::new();
        if self.vis.is_empty() {
            return out;
        }
        let ids: Vec<NoteId> = self.vis.keys().copied().collect();
        let mut by_note: HashMap<i32, Vec<NoteId>> = HashMap::new();
        for id in ids {
            let v = self.vis[&id].clone();
            let g;
            if v.held {
                if v.t_off.is_some() {
                    self.vis.remove(&id);
                    continue;
                }
                g = 0.3;
            } else {
                let lvl = self.env_level(&v, now);
                if v.t_off.is_some() && lvl < 0.004 {
                    self.vis.remove(&id);
                    continue;
                }
                g = if v.t_off.is_none() {
                    0.14 + 0.86 * lvl.max(0.0).powf(0.7)
                } else {
                    lvl.max(0.0).powf(0.7)
                } as f32;
            }
            if let Some(vv) = self.vis.get_mut(&id) {
                vv.g = g;
            }
            by_note.entry(v.note).or_default().push(id);
        }
        for k in &self.layout.keys {
            let Some(arr) = by_note.get(&k.note) else { continue };
            let (mut g, mut pressed, mut b) = (0f32, false, false);
            for id in arr {
                let v = &self.vis[id];
                let direct = v.key == k.i as i64 && v.lid == self.layout_id;
                let gg = if direct { v.g } else { v.g * if v.key < 0 { 0.85 } else { 0.42 } };
                if gg > g {
                    g = gg;
                    b = v.parts == crate::engine::PART_B;
                }
                if direct && v.t_off.is_none() {
                    pressed = true;
                }
            }
            if g > 0.003 || pressed {
                out.insert(k.i, Glow { g, pressed, b });
            }
        }
        out
    }

    /// Whether some glow is still changing (so another frame is needed).
    pub fn glow_animating(&self, now: f64) -> bool {
        let settle = |part: usize| {
            let s = self.part_patch(part);
            let [ka, kd, _, _] = crate::presets::amp_env(s);
            s[ka].max(0.0005) + s[kd].max(0.001) * 0.85
        };
        let t = settle(0).max(settle(1));
        self.vis.values().any(|v| !v.held && (v.t_off.is_some() || now - v.t_on < t))
    }

    /* ---------------- drawing ---------------- */
    pub fn draw_keyboard(&mut self, painter: &Painter) {
        let glow = self.compute_glow(now());
        let o = self.bed.min.to_vec2();
        let pal = self.pal;
        let l = &self.layout;
        painter.rect_filled(self.bed, 0.0, pal.bed);
        match l.kind {
            LayoutKind::Piano => {
                for row in &l.rows {
                    let rr = Rect::from_min_max(pos2(0.0, row.top), pos2(l.w, row.bottom)).translate(o);
                    let p = painter.with_clip_rect(rr.intersect(painter.clip_rect()));
                    p.rect_filled(rr, 0.0, pal.bed);
                    p.rect_filled(Rect::from_min_max(rr.min, pos2(rr.max.x, row.keys_top + o.y)), 0.0, pal.felt);
                    for &i in &row.whites {
                        self.draw_white(&p, &l.keys[i], row, glow.get(&i).copied(), o);
                    }
                    for &i in &row.blacks {
                        self.draw_black(&p, &l.keys[i], row, glow.get(&i).copied(), o);
                    }
                }
            }
            _ => {
                for k in &l.keys {
                    self.draw_pad(painter, k, glow.get(&k.i).copied(), o);
                }
            }
        }
    }

    /// Whether a split sends this key to part B: those keys are tinted in B's colour.
    fn split_b(&self, k: &Key) -> bool {
        matches!(self.split.mode, SplitMode::Key | SplitMode::Row | SplitMode::Col)
            && self.route(k.note, Some(k.row as i32), Some(k.col)) == crate::engine::PART_B
    }

    fn label_for(&self, k: &Key) -> String {
        if self.kb.labels == Labels::Off || k.off {
            return String::new();
        }
        let p = pc_of(k.note);
        if self.kb.labels == Labels::C {
            return if p == 0 { note_name(k.note) } else { String::new() };
        }
        if p == 0 {
            note_name(k.note)
        } else {
            NAMES[p].to_string()
        }
    }

    fn draw_white(&self, g: &Painter, k: &Key, row: &Row, s: Option<Glow>, o: egui::Vec2) {
        let pal = &self.pal;
        let pressed = s.is_some_and(|s| s.pressed);
        let gw = (k.w * 0.035).clamp(1.0, 2.0);
        let (x, w, y, h) = (k.x + gw / 2.0 + o.x, k.w - gw, row.keys_top + o.y, row.keys_h);
        let r = 7f32.min(w * 0.16);
        let rect = Rect::from_min_size(pos2(x, y), vec2(w, h));
        let cr = bottom_radius(r, w, h);
        if k.off {
            g.rect_filled(rect, cr, pal.pad_off);
            return;
        }
        g.rect_filled(rect, cr, pal.ivory);
        let stop = if pressed { 0.1 } else { 0.035 };
        g.add(Shape::gradient_rect(
            Rect::from_min_size(rect.min, vec2(w, h * stop)),
            egui::Direction::TopDown,
            [pal.ivory_shade, pal.ivory],
        ));
        let lip = if pressed { (h * 0.012).max(2.0) } else { (h * 0.03).max(4.0) };
        g.rect_filled(Rect::from_min_max(pos2(x, y + h - lip), rect.max), bottom_radius(r, w, lip.max(r)), pal.ivory_lip);
        if self.split_b(k) {
            g.rect_filled(rect, cr, alpha(pal.part_b, 0.13));
        }
        if let Some(s) = s {
            if s.g > 0.0 {
                g.rect_filled(rect, cr, alpha(glow_col(pal, s), s.g.min(1.0) * 0.82));
            }
        }
        let t = self.label_for(k);
        if !t.is_empty() && (k.x + k.w).min(self.layout.w) - k.x.max(0.0) > k.w * 0.8 {
            let fs = (w * 0.3).clamp(9.0, 15.0);
            let col = if s.is_some_and(|s| s.g > 0.45) { pal.glow_ink } else { pal.key_ink };
            g.text(
                pos2(x + w / 2.0, y + h - lip - (7f32).max(fs * 0.7) + fs * 0.2),
                Align2::CENTER_BOTTOM,
                t,
                theme::ui(fs),
                col,
            );
        }
    }

    fn draw_black(&self, g: &Painter, k: &Key, row: &Row, s: Option<Glow>, o: egui::Vec2) {
        let pal = &self.pal;
        let pressed = s.is_some_and(|s| s.pressed);
        let (x, w, y, h) = (k.x + o.x, k.w, row.keys_top + o.y, k.h);
        let r = 4f32.min(w * 0.14);
        let so = if pressed { 1.5 } else { (w * 0.09).max(2.5) };
        let sh = alpha(pal.key_shadow, 0.55);
        g.rect_filled(
            Rect::from_min_size(pos2(x + so * 0.4, y), vec2(w + so * 1.1, h + so * 1.4)),
            bottom_radius(r + 3.0, w, h),
            sh,
        );
        g.rect_filled(
            Rect::from_min_size(pos2(x + so * 0.3, y), vec2(w + so * 0.5, h + so * 0.7)),
            bottom_radius(r + 1.0, w, h),
            sh,
        );
        let body = Rect::from_min_size(pos2(x, y), vec2(w, h));
        g.rect_filled(body, bottom_radius(r, w, h), if k.off { pal.pad_off } else { pal.ebony });
        if k.off {
            return;
        }
        let bevel = if pressed { h * 0.035 } else { h * 0.1 };
        let ins = (w * 0.11).max(1.5);
        let (fx, fw, fh) = (x + ins, w - 2.0 * ins, h - bevel - ins * 0.6);
        g.add(Shape::convex_polygon(
            vec![pos2(fx, y + fh), pos2(fx + fw, y + fh), pos2(x + w - 1.0, y + h - 1.5), pos2(x + 1.0, y + h - 1.5)],
            pal.ebony_lip,
            Stroke::NONE,
        ));
        let face = Rect::from_min_size(pos2(fx, y), vec2(fw, fh));
        let pts = rounded_rect_points(face, [0.0, 0.0, r * 0.7, r * 0.7]);
        g.add(gradient_poly(&pts, face.top(), face.bottom(), pal.ebony_face2, pal.ebony_face));
        if self.split_b(k) {
            g.add(Shape::convex_polygon(pts.clone(), alpha(pal.part_b, 0.3), Stroke::NONE));
        }
        if let Some(s) = s {
            if s.g > 0.0 {
                g.add(Shape::convex_polygon(pts, alpha(glow_col(pal, s), s.g.min(1.0) * 0.88), Stroke::NONE));
            }
        }
        if self.kb.labels == Labels::All && (k.x + w).min(self.layout.w) - k.x.max(0.0) > w * 0.8 {
            let fs = (w * 0.34).clamp(8.0, 13.0);
            let col = if s.is_some_and(|s| s.g > 0.45) { pal.glow_ink } else { pal.key_ink_black };
            g.text(
                pos2(x + w / 2.0, y + fh - (5f32).max(fs * 0.5) + fs * 0.2),
                Align2::CENTER_BOTTOM,
                NAMES[pc_of(k.note)],
                theme::ui(fs),
                col,
            );
        }
    }

    fn pad_points(&self, k: &Key, pressed: bool, o: egui::Vec2) -> Vec<Pos2> {
        if k.kind == KeyKind::Pad {
            let m = ((k.w.min(k.h)) * 0.045).clamp(2.0, 5.0) + if pressed { 1.5 } else { 0.0 };
            let rect = Rect::from_min_size(pos2(k.x + m, k.y + m), vec2(k.w - 2.0 * m, k.h - 2.0 * m)).translate(o);
            let rad = (k.w.min(k.h) * 0.13).clamp(3.0, 12.0);
            return rounded_rect_points(rect, [rad; 4]);
        }
        let (sx, sy) = (self.layout.sx, self.layout.sy);
        let gap = 3.0 + if pressed { 1.5 } else { 0.0 };
        let rd = 1.0 - gap / (S3 * sx.min(sy));
        let a0 = if self.layout.pointy { std::f32::consts::PI / 6.0 } else { 0.0 };
        let pts: Vec<Pos2> = (0..6)
            .map(|i| {
                let a = a0 + i as f32 * std::f32::consts::PI / 3.0;
                pos2(k.cx + a.cos() * rd * sx, k.cy + a.sin() * rd * sy) + o
            })
            .collect();
        round_poly(&pts, sx.min(sy) * 0.14)
    }

    fn draw_pad(&self, g: &Painter, k: &Key, s: Option<Glow>, o: egui::Vec2) {
        let pal = &self.pal;
        let p = pc_of(k.note);
        let lvl = s.map_or(0.0, |s| s.g.min(1.0));
        let pressed = s.is_some_and(|s| s.pressed);
        let pts = self.pad_points(k, pressed, o);
        let fill = if k.off {
            pal.pad_off
        } else if p == 0 {
            pal.pad_root
        } else if BLACK[p] {
            pal.pad_acc
        } else {
            pal.pad_nat
        };
        g.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
        if self.split_b(k) && !k.off {
            g.add(Shape::convex_polygon(pts.clone(), alpha(pal.part_b, 0.2), Stroke::NONE));
        }
        if let Some(s) = s.filter(|_| lvl > 0.0) {
            // A soft ring plus the fill reads as a glow.
            let gc = glow_col(pal, s);
            g.add(Shape::closed_line(pts.clone(), Stroke::new(7.0, alpha(gc, lvl * 0.3))));
            g.add(Shape::convex_polygon(pts.clone(), alpha(gc, lvl), Stroke::NONE));
        }
        g.add(Shape::closed_line(pts, Stroke::new(1.0, pal.pad_edge)));
        let t = self.label_for(k);
        if !t.is_empty() {
            let size = k.w.min(k.h) * if k.kind == KeyKind::Pad { 1.0 } else { 0.85 };
            let fs = (size * 0.22).clamp(9.0, 17.0);
            let col = if lvl > 0.45 {
                pal.glow_ink
            } else if p == 0 {
                pal.pad_ink_root
            } else if BLACK[p] {
                pal.pad_ink_acc
            } else {
                pal.pad_ink
            };
            g.text(pos2(k.cx, k.cy) + o, Align2::CENTER_CENTER, t, theme::ui(fs), col);
        }
    }
}

fn glow_col(pal: &theme::Pal, s: Glow) -> Color32 {
    if s.b {
        pal.part_b
    } else {
        pal.glow
    }
}

fn bottom_radius(r: f32, w: f32, h: f32) -> CornerRadius {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0).round() as u8;
    CornerRadius { nw: 0, ne: 0, sw: r, se: r }
}

/// The outline of a rounded rectangle; radii are [nw, ne, se, sw].
pub fn rounded_rect_points(r: Rect, radii: [f32; 4]) -> Vec<Pos2> {
    let max = (r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let rad = radii.map(|x| x.clamp(0.0, max));
    let corners = [
        (pos2(r.left() + rad[0], r.top() + rad[0]), rad[0], 180f32),
        (pos2(r.right() - rad[1], r.top() + rad[1]), rad[1], 270.0),
        (pos2(r.right() - rad[2], r.bottom() - rad[2]), rad[2], 0.0),
        (pos2(r.left() + rad[3], r.bottom() - rad[3]), rad[3], 90.0),
    ];
    let mut pts = Vec::with_capacity(28);
    for (c, rr, start) in corners {
        if rr < 0.5 {
            pts.push(c);
            continue;
        }
        let n = 6;
        for i in 0..=n {
            let a = (start + 90.0 * i as f32 / n as f32).to_radians();
            pts.push(c + vec2(a.cos(), a.sin()) * rr);
        }
    }
    pts
}

/// A convex polygon with each corner rounded off.
pub fn round_poly(pts: &[Pos2], r: f32) -> Vec<Pos2> {
    let n = pts.len();
    let mut out = Vec::with_capacity(n * 6);
    for i in 0..n {
        let p = pts[i];
        let prev = pts[(i + n - 1) % n];
        let next = pts[(i + 1) % n];
        let (u, v) = ((prev - p).normalized(), (next - p).normalized());
        let theta = u.dot(v).clamp(-1.0, 1.0).acos();
        let t = (r / (theta / 2.0).tan()).min((prev - p).length() / 2.0).min((next - p).length() / 2.0);
        let a = p + u * t;
        let b = p + v * t;
        for j in 0..=5 {
            let s = j as f32 / 5.0;
            // quadratic Bézier from a to b with the corner as control point
            let q = a.to_vec2() * (1.0 - s) * (1.0 - s) + p.to_vec2() * 2.0 * s * (1.0 - s) + b.to_vec2() * s * s;
            out.push(q.to_pos2());
        }
    }
    out
}

/// A convex polygon filled with a vertical gradient.
pub fn gradient_poly(pts: &[Pos2], y0: f32, y1: f32, c0: Color32, c1: Color32) -> Shape {
    let mut mesh = Mesh::default();
    if pts.len() < 3 {
        return Shape::Noop;
    }
    let col = |y: f32| theme::mix(c0, c1, (y - y0) / (y1 - y0).max(1e-3));
    let c = pts.iter().fold(egui::Vec2::ZERO, |acc, p| acc + p.to_vec2()) / pts.len() as f32;
    let cpos = c.to_pos2();
    mesh.vertices.push(Vertex {
        pos: cpos,
        uv: egui::epaint::WHITE_UV,
        color: col(cpos.y),
    });
    for p in pts {
        mesh.vertices.push(Vertex {
            pos: *p,
            uv: egui::epaint::WHITE_UV,
            color: col(p.y),
        });
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kb(kind: LayoutKind) -> Kb {
        let mut k = Kb::default_for(false);
        k.layout = kind;
        k
    }

    #[test]
    fn piano_rows_and_hits() {
        let l = Layout::build(&kb(LayoutKind::Piano), 1400.0, 400.0, 1);
        assert_eq!(l.rows.len(), 2);
        // 14 white keys per row from C3; the lower row is at the bottom.
        assert_eq!(l.rows[0].whites.len(), 14);
        let k = l.hit(5.0, 395.0).unwrap();
        assert_eq!(k.note, 48);
        assert_eq!(l.hit(5.0, 5.0).unwrap().note, 72);
        // A black key sits over the C/D boundary near the top of the row.
        let cs = l.hit(100.0, 250.0).unwrap();
        assert_eq!((cs.kind, cs.note), (KeyKind::Black, 49));
    }

    #[test]
    fn grid_and_hex_notes() {
        let l = Layout::build(&kb(LayoutKind::Grid), 1200.0, 500.0, 1);
        assert_eq!(l.keys.len(), 60);
        assert_eq!(l.hit(1.0, 499.0).unwrap().note, 48);
        assert_eq!(l.hit(101.0, 499.0).unwrap().note, 49);
        assert_eq!(l.hit(1.0, 399.0).unwrap().note, 53);
        let h = Layout::build(&kb(LayoutKind::Hex), 1000.0, 600.0, 1);
        assert_eq!(h.keys.len(), 60);
        // Every key's right neighbour in its row is +colStride.
        for segs in &h.row_segs {
            for w in segs.windows(2) {
                assert_eq!(w[1].note - w[0].note, 2);
            }
        }
    }

    #[test]
    fn pitch_follows_finger_between_keys() {
        let l = Layout::build(&kb(LayoutKind::Grid), 1200.0, 500.0, 1);
        let segs = &l.row_segs[0];
        // Centre of the first pad is exactly its note; halfway between centres is half a step.
        assert_eq!(pitch_at(segs, 50.0, 0.0), 48.0);
        assert!((pitch_at(segs, 100.0, 0.0) - 48.5).abs() < 1e-6);
        // Rounded mode holds the middle half of each key.
        assert_eq!(pitch_at(segs, 70.0, 0.5), 48.0);
    }

    #[test]
    fn span_counts_semitones() {
        let c = Kb::default_for(false).piano;
        assert_eq!(piano_span(&c), 24);
    }
}
