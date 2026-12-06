//! The piano roll: pattern editing, the expression lane, transport and recording.
//!
//! Pattern notes carry their own pitch-bend curve (`b`, semitones) and slide curve (`m`,
//! -1..1), with times in beats from the note start, so each note of a chord plays its own.

use crate::app::App;
use crate::engine::{curve, Msg, NoteId};
use crate::keyboard::PtrId;
use crate::platform::{self, now};
use crate::state::*;
use crate::theme::{self, alpha};
use crate::widgets::{self, caps, icon, Icon};
use egui::{pos2, vec2, Align2, Color32, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Keys,
    Split,
    Roll,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Region {
    Ruler,
    Lane,
    Bar,
    Keys,
    Grid,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tap {
    From,
    FitTime,
    Preview,
    FitPitch,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum GKind {
    Pending,
    None,
    Dead,
    Pan,
    Draw,
    Move,
    Resize,
    Marquee,
    Bend,
    Lane,
    Pinch,
}

/// The gesture in progress, decided from where the first finger landed.
#[derive(Clone, Debug)]
struct Gesture {
    kind: GKind,
    id: PtrId,
    region: Region,
    x0: f32,
    y0: f32,
    moved: bool,
    mid: bool,
    deadline: Option<f64>,
    before: Option<String>,
    prev_sel: Option<HashSet<u64>>,
    on_tap: Option<Tap>,
    on_double: Option<Tap>,
    ax: bool,
    ay: bool,
    sx: f64,
    st: f64,
    n: u64,
    was_sel: bool,
    orig: Vec<(u64, f64, i32, f64)>,
    b0: f64,
    p0: i32,
    ns0: f64,
    last_p: i32,
    end0: f64,
    x1: f32,
    y1: f32,
    lb: Option<f64>,
    lv: f64,
    targets: Vec<u64>,
    // pinch
    ids: [PtrId; 2],
    preg: Region,
    dx0: f32,
    dy0: f32,
    ppb0: f64,
    row_h0: f64,
    ab: f64,
    ap: f64,
}

impl Gesture {
    fn new(kind: GKind, id: PtrId, region: Region, x0: f32, y0: f32) -> Gesture {
        Gesture {
            kind,
            id,
            region,
            x0,
            y0,
            moved: false,
            mid: false,
            deadline: None,
            before: None,
            prev_sel: None,
            on_tap: None,
            on_double: None,
            ax: false,
            ay: false,
            sx: 0.0,
            st: 0.0,
            n: 0,
            was_sel: false,
            orig: Vec::new(),
            b0: 0.0,
            p0: 0,
            ns0: 0.0,
            last_p: 0,
            end0: 0.0,
            x1: x0,
            y1: y0,
            lb: None,
            lv: 0.0,
            targets: Vec::new(),
            ids: [id, id],
            preg: region,
            dx0: 0.0,
            dy0: 0.0,
            ppb0: 0.0,
            row_h0: 0.0,
            ab: 0.0,
            ap: 0.0,
        }
    }
}

/// A note being recorded: start beat, pitch, velocity and the bend and slide played so far.
#[derive(Clone, Debug)]
struct Live {
    s: f64,
    p: i32,
    v: f64,
    b: Vec<[f64; 2]>,
    m: Vec<[f64; 2]>,
    parts: u8,
}

pub struct RollState {
    pub view: View,
    /// The editor canvas (below the toolbar), in screen points.
    pub cv: Rect,
    w: f32,
    h: f32,
    keys_w: f32,
    ruler_h: f32,
    bar_h: f32,
    grid_t: f32,
    grid_b: f32,
    lane_t: f32,
    lane_b: f32,
    ppb: f64,
    row_h: f64,
    x0: f64,
    top: f64,
    pub sel: HashSet<u64>,
    pub playing: bool,
    pub rec: bool,
    pos_b: f64,
    pos_t: f64,
    from: f64,
    last_dur: f64,
    playing_ids: HashMap<NoteId, u64>,
    fitted: bool,
    last_tap: Option<(Region, f64)>,
    live: HashMap<NoteId, Live>,
    rec_before: Option<String>,
    undo: Vec<String>,
    redo: Vec<String>,
    seq_due: Option<f64>,
    seq_last: f64,
    pv_id: NoteId,
    pv_until: f64,
    /// When the current preview started, and how long a tap on that note rings (seconds).
    pv_t0: f64,
    pv_ring: f64,
    rptr: HashMap<PtrId, Pos2>,
    rg: Option<Gesture>,
    tips_shown: HashSet<&'static str>,
    bpm_drag: Option<(Pos2, i32, bool)>,
    pub lane_bar: Vec<(Rect, LaneBtn)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LaneBtn {
    Lane(Lane),
    Range,
    Reset,
    /// Fold the lane away (at the bar's left end, over the keys).
    Fold,
    /// The folded lane: the corner button that opens it.
    Unfold,
}

impl Default for RollState {
    fn default() -> Self {
        RollState {
            view: View::Keys,
            cv: Rect::NOTHING,
            w: 1.0,
            h: 1.0,
            keys_w: 46.0,
            ruler_h: 28.0,
            bar_h: 36.0,
            grid_t: 28.0,
            grid_b: 100.0,
            lane_t: 136.0,
            lane_b: 200.0,
            ppb: 48.0,
            row_h: 14.0,
            x0: -0.2,
            top: 84.0,
            sel: HashSet::new(),
            playing: false,
            rec: false,
            pos_b: 0.0,
            pos_t: 0.0,
            from: 0.0,
            last_dur: 0.5,
            playing_ids: HashMap::new(),
            fitted: false,
            last_tap: None,
            live: HashMap::new(),
            rec_before: None,
            undo: Vec::new(),
            redo: Vec::new(),
            seq_due: None,
            seq_last: 0.0,
            pv_id: 0,
            pv_until: 0.0,
            pv_t0: 0.0,
            pv_ring: 0.0,
            rptr: HashMap::new(),
            rg: None,
            tips_shown: ["draw", "lane-vel"].into_iter().collect(),
            bpm_drag: None,
            lane_bar: Vec::new(),
        }
    }
}

const TIPS: [(&str, &str); 4] = [
    ("select", "Select: tap notes to pick them, or drag a box around several. The lane then edits just those."),
    ("bend", "Bend: drag along a note to draw its own pitch bend. Drag empty space to scroll."),
    ("lane-bend", "Bend lane: draw across notes to bend them, or select notes first to bend only those"),
    (
        "lane-mod",
        "Mod lane: each note’s slide, as if your finger moved up and down. Where it goes is set on the Mod page.",
    ),
];

/// Recorded curves keep only the points needed to stay within eps of what was played
/// (Ramer–Douglas–Peucker on the value), and none at all if nothing moved.
pub fn simplify_curve(pts: &[[f64; 2]], d: f64, eps: f64) -> Option<Vec<[f64; 2]>> {
    let q: Vec<[f64; 2]> = pts.iter().copied().filter(|x| x[0] <= d + 1e-6).collect();
    if q.is_empty() || q.iter().all(|x| x[1].abs() < 0.01) {
        return None;
    }
    if q.len() < 3 {
        return Some(q);
    }
    let mut keep = vec![false; q.len()];
    keep[0] = true;
    keep[q.len() - 1] = true;
    let mut stack = vec![(0usize, q.len() - 1)];
    while let Some((i, j)) = stack.pop() {
        let (a, b) = (q[i], q[j]);
        let span = b[0] - a[0];
        let (mut worst, mut wi) = (0.0, None);
        for (k, qk) in q.iter().enumerate().take(j).skip(i + 1) {
            let v = if span > 1e-9 { a[1] + (b[1] - a[1]) * (qk[0] - a[0]) / span } else { a[1] };
            let dv = (qk[1] - v).abs();
            if dv > worst {
                worst = dv;
                wi = Some(k);
            }
        }
        if let Some(wi) = wi {
            if worst > eps {
                keep[wi] = true;
                stack.push((i, wi));
                stack.push((wi, j));
            }
        }
    }
    Some(q.into_iter().zip(keep).filter(|(_, k)| *k).map(|(x, _)| x).collect())
}

/// Paint a straight segment into a note's curve (times relative to the note start), replacing
/// whatever the curve held over that stretch. Empty curves start flat at zero.
pub fn paint_curve(c: &mut Option<Vec<[f64; 2]>>, d: f64, mut ta: f64, mut va: f64, mut tb: f64, mut vb: f64) {
    if tb < ta {
        std::mem::swap(&mut ta, &mut tb);
        std::mem::swap(&mut va, &mut vb);
    }
    if tb < 0.0 || ta > d {
        return;
    }
    let span = tb - ta;
    let at = |t: f64| if span < 1e-9 { vb } else { va + (vb - va) * (t - ta) / span };
    let (a, b) = (ta.max(0.0), tb.min(d));
    let mut pts: Vec<[f64; 2]> = match c {
        Some(v) => v.iter().copied().filter(|q| q[0] < a - 1e-6 || q[0] > b + 1e-6).collect(),
        None => Vec::new(),
    };
    if c.is_none() && a > 1e-6 {
        pts.push([0.0, 0.0]);
    }
    pts.push([a, at(a)]);
    if b - a > 1e-6 {
        pts.push([b, at(b)]);
    }
    pts.sort_by(|q, r| q[0].partial_cmp(&r[0]).unwrap_or(std::cmp::Ordering::Equal));
    if pts.len() > 500 {
        let n = pts.len();
        pts = pts.into_iter().enumerate().filter(|(i, _)| i % 2 == 0 || *i == n - 1).map(|(_, q)| q).collect();
    }
    *c = Some(pts);
}

fn rec_point(arr: &mut Vec<[f64; 2]>, t: f64, v: f64) {
    let n = arr.len();
    if let Some(last) = arr.last_mut() {
        if t - last[0] < 1.0 / 96.0 {
            if last[0] > 0.0 || n > 1 {
                last[1] = v;
            } else {
                arr.push([t, v]);
            }
            return;
        }
    }
    arr.push([t, v]);
}

/// Toolbar buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tb {
    Play,
    Rec,
    Metro,
    Bpm,
    Bars,
    Snap,
    Draw,
    Select,
    Bend,
    Undo,
    Redo,
    Quant,
    Del,
    New,
    Midi,
    Keys,
    Panel,
    Close,
}

impl App {
    /* ---------- geometry ---------- */
    fn song_len(&self) -> f64 {
        self.song.len()
    }
    fn snap_step(&self) -> f64 {
        SNAPS[self.song.snap].0
    }
    fn snap_floor(&self, b: f64) -> f64 {
        let s = self.snap_step();
        if s > 0.0 {
            (b / s + 1e-6).floor() * s
        } else {
            b
        }
    }
    fn snap_round(&self, b: f64) -> f64 {
        let s = self.snap_step();
        if s > 0.0 {
            (b / s).round() * s
        } else {
            b
        }
    }
    fn min_len(&self) -> f64 {
        let s = self.snap_step();
        if s > 0.0 {
            s
        } else {
            1.0 / 16.0
        }
    }
    fn x_of(&self, b: f64) -> f32 {
        let r = &self.roll;
        r.keys_w + ((b - r.x0) * r.ppb) as f32
    }
    fn b_at(&self, x: f32) -> f64 {
        let r = &self.roll;
        r.x0 + (x - r.keys_w) as f64 / r.ppb
    }
    /// Top edge of pitch row p.
    fn y_of(&self, p: f64) -> f32 {
        let r = &self.roll;
        r.grid_t + ((r.top - p) * r.row_h) as f32
    }
    /// Row centres sit on whole pitches.
    fn p_at(&self, y: f32) -> f64 {
        let r = &self.roll;
        r.top - (y - r.grid_t) as f64 / r.row_h + 0.5
    }
    pub fn notes_json(&self) -> String {
        notes_to_json(&self.song.notes)
    }
    fn lane_open(&self) -> bool {
        self.roll_ui.lane_open.unwrap_or(self.roll.h >= 360.0)
    }
    fn roll_geom(&mut self) {
        let open = self.lane_open();
        let r = &mut self.roll;
        r.keys_w = if r.w < 520.0 { 40.0 } else { 48.0 };
        r.lane_b = r.h;
        r.lane_t = if open { r.h - (r.h * 0.22).round().clamp(56.0, 150.0) } else { r.h };
        // Folded away, the lane and its bar give their room to the grid; a small button in the
        // bottom-left corner, over the keys, brings them back.
        r.grid_b = if open { r.lane_t - r.bar_h } else { r.h };
        r.grid_t = r.ruler_h;
    }
    fn clamp_view(&mut self) {
        let mut end = self.song_len();
        for n in &self.song.notes {
            end = end.max(n.s + n.d);
        }
        let r = &mut self.roll;
        r.ppb = r.ppb.clamp(12.0, 480.0);
        r.row_h = r.row_h.clamp(5.0, 44.0);
        let vis_b = (r.w - r.keys_w) as f64 / r.ppb;
        r.x0 = r.x0.clamp(-1.0, (-1f64).max(end + 2.0 - vis_b * 0.5));
        let vis_p = (r.grid_b - r.grid_t) as f64 / r.row_h;
        r.top = r.top.clamp((vis_p - 1.0).min(127.0), 127.0);
    }
    fn fit_time(&mut self) {
        let len = self.song_len();
        let r = &mut self.roll;
        r.ppb = (r.w - r.keys_w - 8.0) as f64 / (len + 0.4);
        r.x0 = -0.2;
        self.clamp_view();
    }
    fn fit_pitch(&mut self) {
        let (mut lo, mut hi) = (127, 0);
        for n in &self.song.notes {
            lo = lo.min(n.p);
            hi = hi.max(n.p);
        }
        if lo > hi {
            lo = 55;
            hi = 76;
        }
        let r = &mut self.roll;
        let h = (r.grid_b - r.grid_t) as f64;
        r.row_h = (h / (hi - lo + 3) as f64).clamp(6.0, 22.0);
        r.top = (hi + lo) as f64 / 2.0 + h / r.row_h / 2.0 - 0.5;
        self.clamp_view();
    }
    /// Lays out the canvas for this frame.
    fn roll_resize(&mut self, cv: Rect) {
        self.roll.cv = cv;
        let (w, h) = (cv.width().round(), cv.height().round());
        let changed = w != self.roll.w || h != self.roll.h;
        self.roll.w = w.max(1.0);
        self.roll.h = h.max(1.0);
        self.roll_geom();
        if !self.roll.fitted && w >= 4.0 && h >= 4.0 {
            self.roll.fitted = true;
            self.fit_time();
            self.fit_pitch();
        }
        if changed {
            self.clamp_view();
        }
    }
    fn pitch_range(&self) -> (i32, i32) {
        let r = &self.roll;
        let lo = (r.top - (r.grid_b - r.grid_t) as f64 / r.row_h - 1.0).floor().max(0.0) as i32;
        let hi = (r.top + 1.0).ceil().min(127.0) as i32;
        (lo, hi)
    }

    /* ---------- time ---------- */
    pub fn play_beat(&self) -> f64 {
        let r = &self.roll;
        if !r.playing {
            return r.from;
        }
        let l = self.song_len();
        let b = r.pos_b + (now() - r.pos_t) * self.song.bpm as f64 / 60.0;
        b.rem_euclid(l)
    }
    fn rec_beat(&self) -> f64 {
        // What the player hears lags the engine by the output latency, so recorded times move back by it.
        let lat = self.audio.as_ref().map_or(0.0, |a| a.output_latency());
        let b = self.play_beat() - lat * self.song.bpm as f64 / 60.0;
        b.rem_euclid(self.song_len())
    }

    /* ---------- undo, sequence ---------- */
    fn commit_undo(&mut self, before: Option<String>) {
        if let Some(b) = before {
            if b != self.notes_json() {
                self.roll.undo.push(b);
                if self.roll.undo.len() > 120 {
                    self.roll.undo.remove(0);
                }
                self.roll.redo.clear();
            }
        }
    }
    fn restore_notes(&mut self, json: &str) {
        self.song.notes = notes_from_json(json);
        let ids: HashSet<u64> = self.song.notes.iter().map(|n| n.id).collect();
        self.roll.sel.retain(|id| ids.contains(id));
        self.song_changed(true);
        self.send_seq_now();
    }
    pub fn undo(&mut self) {
        if let Some(j) = self.roll.undo.pop() {
            let cur = self.notes_json();
            self.roll.redo.push(cur);
            self.restore_notes(&j);
        }
    }
    pub fn redo(&mut self) {
        if let Some(j) = self.roll.redo.pop() {
            let cur = self.notes_json();
            self.roll.undo.push(cur);
            self.restore_notes(&j);
        }
    }
    pub fn send_seq_now(&mut self) {
        self.roll.seq_due = None;
        self.roll.seq_last = now();
        // Each note goes with the parts the split gives it now.
        let notes: Vec<Arc<crate::engine::SeqNote>> = self
            .song
            .notes
            .iter()
            .map(|n| {
                let mut n = n.clone();
                n.parts = self.split.route(self.edit, n.p, None, None, n.parts);
                Arc::new(n)
            })
            .collect();
        let len = self.song_len();
        if let Some(a) = self.audio.as_mut() {
            a.send(Msg::Seq { notes, len });
        }
    }
    fn send_seq(&mut self) {
        if self.roll.seq_due.is_none() {
            self.roll.seq_due = Some(self.roll.seq_last + 0.12);
        }
    }
    fn dismiss_hint(&mut self) {
        if self.song.example {
            self.song.example = false;
            self.save_soon();
        }
    }
    fn song_changed(&mut self, edited: bool) {
        if edited {
            self.dismiss_hint();
        }
        self.save_soon();
        self.send_seq();
    }
    fn note_mut(&mut self, id: u64) -> Option<&mut Note> {
        self.song.notes.iter_mut().find(|n| n.id == id)
    }
    fn note(&self, id: u64) -> Option<&Note> {
        self.song.notes.iter().find(|n| n.id == id)
    }

    /* ---------- preview ---------- */
    /// Play a note for `secs`, by the parts the split gives a pattern note of this pitch that
    /// was made with `stored`.
    fn preview_note(&mut self, p: i32, v: f64, secs: f64, stored: u8) {
        self.stop_preview();
        if self.audio.is_none() {
            return;
        }
        self.vid_seq += 1;
        self.roll.pv_id = self.vid_seq;
        self.mark_active();
        let id = self.roll.pv_id;
        if let Some(a) = self.audio.as_mut() {
            a.send(Msg::On {
                id,
                n: p,
                v,
                b: 0.0,
                e: 0.0,
                direct: true,
                parts: self.split.route(self.edit, p, None, None, stored),
            });
        }
        self.roll.pv_until = now() + secs;
        self.roll.pv_t0 = now();
    }
    /// Audition a note while it is being placed or moved: it sounds until the finger lifts, and a
    /// quick tap still rings for the note's length (within limits).
    fn audition(&mut self, p: i32, v: f64, beats: f64, stored: u8) {
        self.preview_note(p, v, f64::INFINITY, stored);
        self.roll.pv_ring = (beats * 60.0 / self.song.bpm.max(1) as f64).clamp(0.2, 0.8);
    }
    /// The finger lifted: let the audition finish ringing, then stop.
    fn release_audition(&mut self) {
        if self.roll.pv_id != 0 && self.roll.pv_until.is_infinite() {
            let t = now();
            self.roll.pv_until = (self.roll.pv_t0 + self.roll.pv_ring).max(t);
            if self.roll.pv_until <= t {
                self.stop_preview();
            }
        }
    }
    fn stop_preview(&mut self) {
        if self.roll.pv_id != 0 {
            let id = self.roll.pv_id;
            if let Some(a) = self.audio.as_mut() {
                a.send(Msg::Off(id));
            }
        }
        self.roll.pv_id = 0;
    }

    /* ---------- editing ---------- */
    /// A note under the finger wins; failing that, one whose end is just behind it (to stretch
    /// it). Long notes also stretch from the last part of their body. Returns (id, edge).
    fn note_at(&self, x: f32, y: f32) -> Option<(u64, bool)> {
        let p = self.p_at(y).round() as i32;
        let b = self.b_at(x);
        let grab = 8.0 / self.roll.ppb;
        let mut tail = None;
        for n in self.song.notes.iter().rev() {
            if n.p != p || b < n.s {
                continue;
            }
            if b <= n.s + n.d {
                let w = n.d * self.roll.ppb;
                let x1 = self.x_of(n.s + n.d);
                let zone = if w >= 28.0 { (18f64).min(w * 0.3) as f32 } else { 0.0 };
                return Some((n.id, x1 - x <= zone));
            }
            if tail.is_none() && b <= n.s + n.d + grab {
                tail = Some((n.id, true));
            }
        }
        tail
    }
    fn selected_ids(&self) -> Vec<u64> {
        self.song.notes.iter().filter(|n| self.roll.sel.contains(&n.id)).map(|n| n.id).collect()
    }
    pub fn delete_selected(&mut self) {
        if self.roll.sel.is_empty() {
            return;
        }
        let before = self.notes_json();
        let sel = std::mem::take(&mut self.roll.sel);
        self.song.notes.retain(|n| !sel.contains(&n.id));
        self.song_changed(true);
        self.commit_undo(Some(before));
        self.send_seq_now();
    }
    fn quantize(&mut self) {
        let step = self.snap_step();
        if step == 0.0 {
            self.toast("Choose a snap value to quantize to");
            return;
        }
        let before = self.notes_json();
        let all = self.roll.sel.is_empty();
        let mut count = 0;
        for i in 0..self.song.notes.len() {
            let n = &self.song.notes[i];
            if !all && !self.roll.sel.contains(&n.id) {
                continue;
            }
            let s = self.snap_round(n.s).max(0.0);
            let d = step.max(self.snap_round(n.s + n.d) - s);
            let n = &mut self.song.notes[i];
            n.s = s;
            n.d = d;
            count += 1;
        }
        self.song_changed(true);
        self.commit_undo(Some(before));
        self.send_seq_now();
        let msg = if count == self.song.notes.len() {
            "Quantized every note".to_string()
        } else {
            format!("Quantized {} note{}", count, if count == 1 { "" } else { "s" })
        };
        self.toast(&msg);
    }
    fn new_pattern(&mut self) {
        let before = self.notes_json();
        self.song.notes.clear();
        self.roll.sel.clear();
        self.song_changed(true);
        self.commit_undo(Some(before));
        self.send_seq_now();
        self.toast("Pattern cleared. Undo brings it back.");
    }
    fn reset_lane(&mut self) {
        let before = self.notes_json();
        let all = self.roll.sel.is_empty();
        let lane = self.roll_ui.lane;
        for i in 0..self.song.notes.len() {
            if !all && !self.roll.sel.contains(&self.song.notes[i].id) {
                continue;
            }
            let n = &mut self.song.notes[i];
            match lane {
                Lane::Vel => n.v = 0.8,
                Lane::Bend => n.b = None,
                Lane::Mod => n.m = None,
            }
        }
        self.song_changed(true);
        self.commit_undo(Some(before));
        self.send_seq_now();
    }
    fn nudge(&mut self, mut db: f64, mut dp: i32) {
        let sel = self.selected_ids();
        if sel.is_empty() {
            return;
        }
        for id in &sel {
            let n = self.note(*id).unwrap();
            if n.s + db < 0.0 {
                db = -n.s;
            }
            if n.p + dp > 127 {
                dp = 127 - n.p;
            }
            if n.p + dp < 0 {
                dp = -n.p;
            }
        }
        if db == 0.0 && dp == 0 {
            return;
        }
        let before = self.notes_json();
        for id in &sel {
            let n = self.note_mut(*id).unwrap();
            n.s += db;
            n.p += dp;
        }
        if dp != 0 && sel.len() == 1 {
            let n = self.note(sel[0]).unwrap();
            let (p, v, parts) = (n.p, n.v, n.parts);
            self.preview_note(p, v, 0.26, parts);
        }
        self.song_changed(true);
        self.commit_undo(Some(before));
    }

    /* ---------- lane values ---------- */
    fn lane_y(&self, v: f64) -> f32 {
        let pad = 8.0;
        let (top, bot) = (self.roll.lane_t + pad, self.roll.lane_b - pad);
        if self.roll_ui.lane == Lane::Vel {
            return bot - v as f32 * (bot - top);
        }
        let range = if self.roll_ui.lane == Lane::Bend { self.roll_ui.range as f64 } else { 1.0 };
        (top + bot) / 2.0 - (v / range) as f32 * ((bot - top) / 2.0)
    }
    fn lane_value(&self, y: f32) -> f64 {
        let pad = 8.0;
        let (top, bot) = (self.roll.lane_t + pad, self.roll.lane_b - pad);
        if self.roll_ui.lane == Lane::Vel {
            return (((bot - y) / (bot - top)) as f64).clamp(0.05, 1.0);
        }
        let range = if self.roll_ui.lane == Lane::Bend { self.roll_ui.range as f64 } else { 1.0 };
        let mut v = (((top + bot) / 2.0 - y) / ((bot - top) / 2.0)) as f64 * range;
        if self.roll_ui.lane == Lane::Bend {
            let r = v.round();
            if (v - r).abs() < if range > 2.0 { 0.3 } else { 0.06 } {
                v = r;
            }
        }
        v.clamp(-range, range)
    }

    /* ---------- gestures ---------- */
    fn region_at(&self, x: f32, y: f32) -> Region {
        let r = &self.roll;
        if y < r.grid_t {
            Region::Ruler
        } else if y >= r.lane_t {
            Region::Lane
        } else if y >= r.grid_b {
            Region::Bar
        } else if x < r.keys_w {
            Region::Keys
        } else {
            Region::Grid
        }
    }
    fn cancel_gesture(&mut self) {
        let Some(rg) = self.roll.rg.take() else { return };
        if let Some(b) = &rg.before {
            self.song.notes = notes_from_json(b);
            self.song_changed(false);
            self.send_seq_now();
        }
        if let Some(ps) = rg.prev_sel {
            self.roll.sel = ps;
        }
        self.stop_preview();
    }
    fn commit_gesture(&mut self, p: Pos2) {
        let Some(mut rg) = self.roll.rg.take() else { return };
        rg.deadline = None;
        let reg = rg.region;
        if rg.mid {
            self.begin_pan(&mut rg, true, true);
        } else {
            match reg {
                Region::Ruler => {
                    self.begin_pan(&mut rg, true, false);
                    rg.on_tap = Some(Tap::From);
                    rg.on_double = Some(Tap::FitTime);
                }
                Region::Keys => {
                    self.begin_pan(&mut rg, false, true);
                    rg.on_tap = Some(Tap::Preview);
                    rg.on_double = Some(Tap::FitPitch);
                }
                Region::Bar => rg.kind = GKind::None,
                Region::Lane => {
                    rg.targets = if self.roll.sel.is_empty() {
                        self.song.notes.iter().map(|n| n.id).collect()
                    } else {
                        self.selected_ids()
                    };
                    rg.kind = GKind::Lane;
                    rg.before = Some(self.notes_json());
                    rg.lb = None;
                    self.lane_point(&mut rg, p);
                }
                Region::Grid => {
                    let hit = self.note_at(p.x, p.y);
                    match (self.roll_ui.tool, hit) {
                        (Tool::Bend, Some((id, _))) => {
                            rg.kind = GKind::Bend;
                            rg.n = id;
                            rg.before = Some(self.notes_json());
                            rg.prev_sel = Some(self.roll.sel.clone());
                            rg.lb = None;
                            self.roll.sel = [id].into_iter().collect();
                            self.bend_point(&mut rg, p);
                        }
                        (Tool::Bend, None) => self.begin_pan(&mut rg, true, true),
                        (_, Some((id, edge))) => {
                            rg.prev_sel = Some(self.roll.sel.clone());
                            rg.was_sel = self.roll.sel.contains(&id);
                            if !rg.was_sel {
                                self.roll.sel = [id].into_iter().collect();
                            }
                            rg.n = id;
                            rg.before = Some(self.notes_json());
                            let sel = self.selected_ids();
                            rg.orig = sel.iter().filter_map(|i| self.note(*i)).map(|m| (m.id, m.s, m.p, m.d)).collect();
                            let n = self.note(id).unwrap();
                            if edge {
                                rg.kind = GKind::Resize;
                                rg.end0 = n.s + n.d;
                            } else {
                                rg.kind = GKind::Move;
                                rg.b0 = self.b_at(p.x);
                                rg.p0 = self.p_at(p.y).round() as i32;
                                rg.ns0 = n.s;
                                rg.last_p = n.p;
                                let (pp, v, d, parts) = (n.p, n.v, n.d, n.parts);
                                self.audition(pp, v, d, parts);
                            }
                        }
                        (Tool::Draw, None) => {
                            let before = self.notes_json();
                            let n = Note {
                                id: next_note_id(),
                                s: self.snap_floor(self.b_at(p.x)).max(0.0),
                                d: self.min_len().max(self.roll.last_dur),
                                p: (self.p_at(p.y).round() as i32).clamp(0, 127),
                                v: 0.8,
                                b: None,
                                m: None,
                                parts: 1 << self.edit,
                            };
                            rg.kind = GKind::Draw;
                            rg.n = n.id;
                            rg.before = Some(before);
                            rg.prev_sel = Some(self.roll.sel.clone());
                            self.roll.sel = [n.id].into_iter().collect();
                            self.audition(n.p, n.v, n.d, n.parts);
                            self.song.notes.push(n);
                            self.song_changed(true);
                        }
                        (_, None) => {
                            rg.kind = GKind::Marquee;
                            rg.x1 = p.x;
                            rg.y1 = p.y;
                            rg.prev_sel = Some(self.roll.sel.clone());
                        }
                    }
                }
            }
        }
        self.roll.rg = Some(rg);
    }
    fn begin_pan(&self, rg: &mut Gesture, ax: bool, ay: bool) {
        rg.kind = GKind::Pan;
        rg.ax = ax;
        rg.ay = ay;
        rg.sx = self.roll.x0;
        rg.st = self.roll.top;
    }
    fn bend_point(&mut self, rg: &mut Gesture, p: Pos2) {
        let Some(n) = self.note(rg.n) else { return };
        let (ns, nd, np) = (n.s, n.d, n.p);
        let t = (self.b_at(p.x) - ns).clamp(0.0, nd);
        let mut v = self.p_at(p.y) - np as f64;
        let r = v.round();
        if (v - r).abs() < 0.15 {
            v = r;
        }
        let v = v.clamp(-24.0, 24.0);
        let (lb, lv) = (rg.lb.unwrap_or(t), if rg.lb.is_some() { rg.lv } else { v });
        if let Some(n) = self.note_mut(rg.n) {
            paint_curve(&mut n.b, nd, lb, lv, t, v);
        }
        rg.lb = Some(t);
        rg.lv = v;
        self.song_changed(true);
    }
    fn lane_point(&mut self, rg: &mut Gesture, p: Pos2) {
        let b = self.b_at(p.x);
        let v = self.lane_value(p.y);
        let (lb, lv) = (rg.lb.unwrap_or(b), if rg.lb.is_some() { rg.lv } else { v });
        let lane = self.roll_ui.lane;
        let tol = 8.0 / self.roll.ppb;
        for id in rg.targets.clone() {
            let Some(n) = self.note_mut(id) else { continue };
            if lane == Lane::Vel {
                let (lo, hi) = (lb.min(b) - tol, lb.max(b) + tol);
                if n.s >= lo && n.s <= hi {
                    n.v = v;
                }
            } else {
                if lb.max(b) < n.s || lb.min(b) > n.s + n.d {
                    continue;
                }
                let (s, d) = (n.s, n.d);
                let c = if lane == Lane::Bend { &mut n.b } else { &mut n.m };
                paint_curve(c, d, lb - s, lv, b - s, v);
            }
        }
        rg.lb = Some(b);
        rg.lv = v;
        self.song_changed(true);
    }
    fn gesture_move(&mut self, rg: &mut Gesture, p: Pos2) {
        match rg.kind {
            GKind::Pan => {
                if rg.ax {
                    self.roll.x0 = rg.sx - (p.x - rg.x0) as f64 / self.roll.ppb;
                }
                if rg.ay {
                    self.roll.top = rg.st + (p.y - rg.y0) as f64 / self.roll.row_h;
                }
                self.clamp_view();
            }
            GKind::Draw => {
                let b = self.b_at(p.x);
                let min = self.min_len();
                let sr = self.snap_round(b);
                let pitch = (self.p_at(p.y).round() as i32).clamp(0, 127);
                let Some(n) = self.note_mut(rg.n) else { return };
                if b > n.s {
                    n.d = min.max(sr - n.s);
                }
                if pitch != n.p {
                    n.p = pitch;
                    let (v, d, parts) = (n.v, n.d, n.parts);
                    self.audition(pitch, v, d, parts);
                }
                self.song_changed(true);
            }
            GKind::Move => {
                let mut ns = rg.ns0 + (self.b_at(p.x) - rg.b0);
                if self.snap_step() > 0.0 {
                    ns = self.snap_round(ns);
                }
                let mut delta = ns - rg.ns0;
                let mut dp = self.p_at(p.y).round() as i32 - rg.p0;
                for &(_, os, op, _) in &rg.orig {
                    if os + delta < 0.0 {
                        delta = -os;
                    }
                    if op + dp > 127 {
                        dp = 127 - op;
                    }
                    if op + dp < 0 {
                        dp = -op;
                    }
                }
                for &(id, os, op, _) in &rg.orig {
                    if let Some(m) = self.note_mut(id) {
                        m.s = os + delta;
                        m.p = op + dp;
                    }
                }
                if let Some(n) = self.note(rg.n) {
                    if n.p != rg.last_p {
                        rg.last_p = n.p;
                        let (pp, v, d, parts) = (n.p, n.v, n.d, n.parts);
                        self.audition(pp, v, d, parts);
                    }
                }
                self.song_changed(true);
            }
            GKind::Resize => {
                let mut e = self.b_at(p.x);
                if self.snap_step() > 0.0 {
                    e = self.snap_round(e);
                }
                let delta = e - rg.end0;
                let min = self.min_len();
                for &(id, _, _, od) in &rg.orig {
                    if let Some(m) = self.note_mut(id) {
                        m.d = min.max(od + delta);
                    }
                }
                self.song_changed(true);
            }
            GKind::Marquee => {
                rg.x1 = p.x;
                rg.y1 = p.y;
                let b0 = self.b_at(rg.x0.min(p.x));
                let b1 = self.b_at(rg.x0.max(p.x));
                let p_hi = self.p_at(rg.y0.min(p.y));
                let p_lo = self.p_at(rg.y0.max(p.y));
                self.roll.sel = self
                    .song
                    .notes
                    .iter()
                    .filter(|n| n.s < b1 && n.s + n.d > b0 && n.p as f64 + 0.5 > p_lo && (n.p as f64) - 0.5 < p_hi)
                    .map(|n| n.id)
                    .collect();
            }
            GKind::Bend => self.bend_point(rg, p),
            GKind::Lane => self.lane_point(rg, p),
            _ => {}
        }
    }
    fn run_tap(&mut self, t: Tap, p: Pos2) {
        match t {
            Tap::From => {
                let b = self.b_at(p.x);
                self.set_from(b);
            }
            Tap::FitTime => self.fit_time(),
            Tap::Preview => {
                let n = (self.p_at(p.y).round() as i32).clamp(0, 127);
                self.preview_note(n, 0.8, 0.32, 1 << self.edit);
            }
            Tap::FitPitch => self.fit_pitch(),
        }
    }
    fn gesture_end(&mut self, mut rg: Gesture, p: Pos2) {
        let tapped = !rg.moved;
        // A tap on a note with the Draw tool removes it: no point letting it ring.
        let removed = tapped && matches!(rg.kind, GKind::Move | GKind::Resize) && self.roll_ui.tool == Tool::Draw;
        match rg.kind {
            GKind::Pan => {
                if tapped {
                    let t = now();
                    let last = self.roll.last_tap;
                    self.roll.last_tap = Some((rg.region, t));
                    match (last, rg.on_double, rg.on_tap) {
                        (Some((r, lt)), Some(d), _) if r == rg.region && t - lt < 0.32 => {
                            self.run_tap(d, p);
                            self.roll.last_tap = None;
                        }
                        (_, _, Some(tap)) => self.run_tap(tap, p),
                        _ => {}
                    }
                }
            }
            GKind::Draw => {
                if let Some(n) = self.note(rg.n) {
                    self.roll.last_dur = n.d;
                }
                self.roll.sel = rg.prev_sel.take().unwrap_or_default();
                self.commit_undo(rg.before.take());
            }
            GKind::Move | GKind::Resize => {
                let mut prev = rg.prev_sel.take().unwrap_or_default();
                if tapped {
                    if self.roll_ui.tool == Tool::Draw {
                        self.song.notes.retain(|m| m.id != rg.n);
                        prev.remove(&rg.n);
                        self.roll.sel = prev;
                        self.song_changed(true);
                    } else {
                        if rg.was_sel {
                            prev.remove(&rg.n);
                        } else {
                            prev.insert(rg.n);
                        }
                        self.roll.sel = prev;
                    }
                } else {
                    if rg.kind == GKind::Resize {
                        if let Some(n) = self.note(rg.n) {
                            self.roll.last_dur = n.d;
                        }
                    }
                    // Outside the Select tool, dragging one note leaves the selection as it was.
                    if self.roll_ui.tool != Tool::Select && !rg.was_sel {
                        self.roll.sel = prev;
                    }
                }
                self.commit_undo(rg.before.take());
            }
            GKind::Marquee => {
                if tapped {
                    self.roll.sel.clear();
                }
            }
            GKind::Bend => {
                if tapped {
                    if let Some(b) = &rg.before {
                        self.song.notes = notes_from_json(b);
                        self.song_changed(false);
                    }
                }
                self.roll.sel = rg.prev_sel.take().unwrap_or_default();
                self.commit_undo(rg.before.take());
            }
            GKind::Lane => self.commit_undo(rg.before.take()),
            _ => {}
        }
        if matches!(rg.kind, GKind::Draw | GKind::Move | GKind::Resize) && !removed {
            self.release_audition();
        } else {
            self.stop_preview();
        }
        self.send_seq_now();
    }
    fn start_pinch(&mut self) {
        let ids: Vec<PtrId> = self.roll.rptr.keys().copied().take(2).collect();
        let (a, b) = (self.roll.rptr[&ids[0]], self.roll.rptr[&ids[1]]);
        let c = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let mut g = Gesture::new(GKind::Pinch, ids[0], Region::Grid, c.x, c.y);
        g.ids = [ids[0], ids[1]];
        g.preg = self.region_at(c.x, c.y);
        g.dx0 = (a.x - b.x).abs();
        g.dy0 = (a.y - b.y).abs();
        g.ppb0 = self.roll.ppb;
        g.row_h0 = self.roll.row_h;
        g.ab = self.b_at(c.x);
        g.ap = self.p_at(c.y);
        self.roll.rg = Some(g);
    }
    fn update_pinch(&mut self) {
        let Some(rg) = self.roll.rg.clone() else { return };
        let (Some(&a), Some(&b)) = (self.roll.rptr.get(&rg.ids[0]), self.roll.rptr.get(&rg.ids[1])) else {
            return;
        };
        let c = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let time_axis = rg.preg != Region::Keys;
        let pitch_axis = rg.preg == Region::Grid || rg.preg == Region::Keys;
        if time_axis && rg.dx0 > 40.0 {
            self.roll.ppb = (rg.ppb0 * ((a.x - b.x).abs() / rg.dx0) as f64).clamp(12.0, 480.0);
        }
        if pitch_axis && rg.dy0 > 40.0 {
            self.roll.row_h = (rg.row_h0 * ((a.y - b.y).abs() / rg.dy0) as f64).clamp(5.0, 44.0);
        }
        if time_axis {
            self.roll.x0 = rg.ab - (c.x - self.roll.keys_w) as f64 / self.roll.ppb;
        }
        if pitch_axis {
            self.roll.top = rg.ap + (c.y - self.roll.grid_t) as f64 / self.roll.row_h - 0.5;
        }
        self.clamp_view();
    }

    /// A finger or button went down on the canvas (local coordinates).
    pub fn roll_down(&mut self, id: PtrId, p: Pos2, mouse: bool, middle: bool) {
        self.roll.rptr.insert(id, p);
        self.mark_active();
        self.dismiss_hint();
        if self.roll.rptr.len() == 2 {
            self.cancel_gesture();
            self.start_pinch();
            return;
        }
        if self.roll.rptr.len() > 2 || self.roll.rg.as_ref().is_some_and(|g| g.kind == GKind::Dead) {
            return;
        }
        let mut g = Gesture::new(GKind::Pending, id, self.region_at(p.x, p.y), p.x, p.y);
        g.mid = middle;
        if mouse {
            self.roll.rg = Some(g);
            self.commit_gesture(p);
        } else {
            g.deadline = Some(now() + 0.11);
            self.roll.rg = Some(g);
        }
    }
    pub fn roll_move(&mut self, id: PtrId, p: Pos2) {
        if !self.roll.rptr.contains_key(&id) {
            return;
        }
        self.roll.rptr.insert(id, p);
        let Some(kind) = self.roll.rg.as_ref().map(|g| g.kind) else { return };
        if kind == GKind::Pinch {
            self.update_pinch();
            return;
        }
        if self.roll.rg.as_ref().is_some_and(|g| g.id != id) {
            return;
        }
        self.roll_step();
    }
    /// Advance the current gesture after positions have been updated.
    fn roll_step(&mut self) {
        let Some(rg) = self.roll.rg.as_ref() else { return };
        if matches!(rg.kind, GKind::Dead | GKind::None | GKind::Pinch) {
            return;
        }
        let Some(&p) = self.roll.rptr.get(&rg.id) else { return };
        let (x0, y0) = (rg.x0, rg.y0);
        if let Some(g) = self.roll.rg.as_mut() {
            if !g.moved && (p.x - x0).hypot(p.y - y0) > 6.0 {
                g.moved = true;
            }
        }
        let rg = self.roll.rg.as_ref().unwrap();
        if rg.kind == GKind::Pending {
            if !rg.moved {
                return;
            }
            self.commit_gesture(pos2(x0, y0));
        }
        if let Some(mut g) = self.roll.rg.take() {
            self.gesture_move(&mut g, p);
            if self.roll.rg.is_none() {
                self.roll.rg = Some(g);
            }
        }
    }
    pub fn roll_up(&mut self, id: PtrId, completed: bool) {
        let Some(p) = self.roll.rptr.remove(&id) else { return };
        let Some(kind) = self.roll.rg.as_ref().map(|g| g.kind) else { return };
        if matches!(kind, GKind::Pinch | GKind::Dead) {
            self.roll.rg = if self.roll.rptr.is_empty() {
                None
            } else {
                Some(Gesture::new(GKind::Dead, id, Region::Grid, 0.0, 0.0))
            };
            return;
        }
        if self.roll.rg.as_ref().is_some_and(|g| g.id != id) {
            return;
        }
        if !completed {
            self.cancel_gesture();
        } else {
            if kind == GKind::Pending {
                let (x0, y0) = {
                    let g = self.roll.rg.as_ref().unwrap();
                    (g.x0, g.y0)
                };
                self.commit_gesture(pos2(x0, y0));
            }
            if let Some(g) = self.roll.rg.take() {
                if g.kind != GKind::None {
                    self.gesture_end(g, p);
                }
            }
        }
        self.roll.rg = None;
    }
    /// Timers: a touch that has rested long enough commits its gesture; previews end.
    pub fn roll_tick(&mut self, t: f64) {
        if let Some(d) = self.roll.rg.as_ref().filter(|g| g.kind == GKind::Pending).and_then(|g| g.deadline) {
            if t >= d {
                let (x0, y0) = {
                    let g = self.roll.rg.as_ref().unwrap();
                    (g.x0, g.y0)
                };
                self.commit_gesture(pos2(x0, y0));
            }
        }
        if self.roll.pv_id != 0 && t >= self.roll.pv_until {
            self.stop_preview();
        }
        if self.roll.seq_due.is_some_and(|d| t >= d) {
            self.send_seq_now();
        }
    }
    /// The next time something here needs a frame.
    pub fn roll_next_wake(&self) -> Option<f64> {
        let mut w: Option<f64> = None;
        let mut put = |t: f64| w = Some(w.map_or(t, |x: f64| x.min(t)));
        if let Some(d) = self.roll.rg.as_ref().and_then(|g| g.deadline) {
            put(d);
        }
        if self.roll.pv_id != 0 && self.roll.pv_until.is_finite() {
            put(self.roll.pv_until);
        }
        if let Some(d) = self.roll.seq_due {
            put(d);
        }
        w
    }
    pub fn roll_wheel(&mut self, p: Pos2, dx: f32, dy: f32, ctrl: bool, alt: bool, shift: bool) {
        let p = p - self.roll.cv.min.to_vec2();
        if ctrl {
            let ab = self.b_at(p.x);
            self.roll.ppb *= (-(dy.clamp(-40.0, 40.0)) as f64 * 0.01).exp();
            self.roll.ppb = self.roll.ppb.clamp(12.0, 480.0);
            self.roll.x0 = ab - (p.x - self.roll.keys_w) as f64 / self.roll.ppb;
        } else if alt {
            let ap = self.p_at(p.y);
            self.roll.row_h *= (-(dy.clamp(-40.0, 40.0)) as f64 * 0.01).exp();
            self.roll.row_h = self.roll.row_h.clamp(5.0, 44.0);
            self.roll.top = ap + (p.y - self.roll.grid_t) as f64 / self.roll.row_h - 0.5;
        } else if shift {
            self.roll.x0 += (if dy != 0.0 { dy } else { dx }) as f64 / self.roll.ppb;
        } else {
            self.roll.x0 += dx as f64 / self.roll.ppb;
            self.roll.top -= dy as f64 / self.roll.row_h;
        }
        self.clamp_view();
    }
    pub fn roll_zoom(&mut self, p: Pos2, factor: f32) {
        let p = p - self.roll.cv.min.to_vec2();
        let ab = self.b_at(p.x);
        self.roll.ppb = (self.roll.ppb * factor as f64).clamp(12.0, 480.0);
        self.roll.x0 = ab - (p.x - self.roll.keys_w) as f64 / self.roll.ppb;
        self.clamp_view();
    }
    pub fn roll_busy(&self) -> bool {
        !self.roll.rptr.is_empty()
    }

    /* ---------- transport and recording ---------- */
    fn set_from(&mut self, b: f64) {
        self.roll.from = (b + 1e-6).floor().clamp(0.0, self.song_len() - 1.0);
        if self.roll.playing {
            let f = self.roll.from;
            if let Some(a) = self.audio.as_mut() {
                a.send(Msg::Play(f));
            }
            self.roll.pos_b = f;
            self.roll.pos_t = now();
        }
    }
    pub fn start_transport(&mut self, recording: bool) {
        if self.audio.is_none() {
            return;
        }
        self.mark_active();
        self.send_seq_now();
        let (bpm, from) = (self.song.bpm as f64, self.roll.from);
        if let Some(a) = self.audio.as_mut() {
            a.send(Msg::Tempo(bpm));
            a.send(Msg::Play(from));
        }
        self.roll.playing = true;
        self.roll.pos_b = from;
        self.roll.pos_t = now();
        platform::keep_awake(true);
        if recording {
            self.start_recording();
        }
    }
    pub fn stop_transport(&mut self) {
        if self.roll.rec {
            self.finish_recording();
        }
        if let Some(a) = self.audio.as_mut() {
            a.send(Msg::Stop);
        }
        self.roll.playing = false;
        self.roll.playing_ids.clear();
        platform::keep_awake(false);
    }
    fn start_recording(&mut self) {
        self.roll.rec = true;
        self.roll.rec_before = Some(self.notes_json());
        self.roll.live.clear();
    }
    fn finish_recording(&mut self) {
        let ids: Vec<NoteId> = self.roll.live.keys().copied().collect();
        for id in ids {
            self.rec_note_off(id);
        }
        self.roll.rec = false;
        let b = self.roll.rec_before.take();
        self.commit_undo(b);
        self.send_seq_now();
    }
    pub fn recording(&self) -> bool {
        self.roll.rec && self.roll.playing
    }
    pub fn rec_note_on(&mut self, id: NoteId, p: i32, v: f64, b: f64, e: f64, parts: u8) {
        if !self.recording() {
            return;
        }
        let s = self.rec_beat();
        self.roll.live.insert(
            id,
            Live {
                s,
                p,
                v,
                b: vec![[0.0, b]],
                m: vec![[0.0, e]],
                parts,
            },
        );
        // Keep what is being recorded in view.
        let r = &mut self.roll;
        let vis_p = (r.grid_b - r.grid_t) as f64 / r.row_h;
        let pf = p as f64;
        if pf > r.top - 0.5 {
            r.top = pf + 1.0;
        } else if pf < r.top - vis_p + 1.5 {
            r.top = pf + vis_p - 2.0;
        }
        self.clamp_view();
    }
    fn rec_rel(&self, s: f64) -> f64 {
        let mut t = self.rec_beat() - s;
        if t < 0.0 {
            t += self.song_len();
        }
        t
    }
    pub fn rec_bend(&mut self, id: NoteId, v: f64) {
        let Some(s) = self.roll.live.get(&id).map(|r| r.s) else { return };
        let t = self.rec_rel(s);
        if let Some(r) = self.roll.live.get_mut(&id) {
            rec_point(&mut r.b, t, v);
        }
    }
    /// A legato step jumps: hold the old pitch right up to the change, then the new one.
    pub fn rec_legato(&mut self, id: NoteId, note: i32) {
        let Some(s) = self.roll.live.get(&id).map(|r| r.s) else { return };
        let t = self.rec_rel(s);
        if let Some(r) = self.roll.live.get_mut(&id) {
            let last = r.b.last().copied();
            if last.is_none_or(|l| t - l[0] > 1e-4) {
                r.b.push([t, last.map_or(0.0, |l| l[1])]);
            }
            r.b.push([t, (note - r.p) as f64]);
        }
    }
    pub fn rec_expr(&mut self, id: NoteId, v: f64) {
        let Some(s) = self.roll.live.get(&id).map(|r| r.s) else { return };
        let t = self.rec_rel(s);
        if let Some(r) = self.roll.live.get_mut(&id) {
            rec_point(&mut r.m, t, v);
        }
    }
    pub fn rec_note_off(&mut self, id: NoteId) {
        let Some(r) = self.roll.live.get(&id).cloned() else { return };
        let mut d = (1.0f64 / 32.0).max(self.rec_rel(r.s));
        self.roll.live.remove(&id);
        let len = self.song_len();
        if r.s + d > len {
            d = (1.0f64 / 32.0).max(len - r.s);
        }
        self.song.notes.push(Note {
            id: next_note_id(),
            s: r.s,
            d,
            p: r.p,
            v: r.v,
            b: simplify_curve(&r.b, d, 0.02),
            m: simplify_curve(&r.m, d, 0.01),
            parts: r.parts,
        });
        self.song_changed(true);
    }
    /// The engine started a sequencer (nid set) or arpeggiator note.
    pub fn roll_note_start(&mut self, id: NoteId, n: i32, nid: Option<u64>, parts: u8) {
        match nid {
            Some(nid) => {
                self.roll.playing_ids.insert(id, nid);
            }
            None => {
                if self.arp.on {
                    self.rec_note_on(id, n, 0.8, 0.0, 0.0, parts);
                }
            }
        }
    }
    pub fn roll_note_end(&mut self, id: NoteId) {
        self.roll.playing_ids.remove(&id);
        self.rec_note_off(id);
    }
    pub fn roll_pos(&mut self, b: f64) {
        self.roll.pos_b = b;
        self.roll.pos_t = now();
    }

    pub fn set_tempo(&mut self, v: f64) {
        let v = (v.round() as i32).clamp(40, 240);
        if v == self.song.bpm {
            return;
        }
        if self.roll.playing {
            self.roll.pos_b = self.play_beat();
            self.roll.pos_t = now();
        }
        self.song.bpm = v;
        if let Some(a) = self.audio.as_mut() {
            a.send(Msg::Tempo(v as f64));
        }
        self.save_soon();
    }

    fn tip_once(&mut self, key: &'static str) {
        if self.roll.tips_shown.contains(key) {
            return;
        }
        if let Some((_, t)) = TIPS.iter().find(|(k, _)| *k == key) {
            self.roll.tips_shown.insert(key);
            self.toast(t);
        }
    }

    pub fn set_view(&mut self, v: View) {
        self.roll.view = v;
        if v == View::Keys {
            // Fingers on the roll are dropped with it.
            self.cancel_gesture();
            self.roll.rptr.clear();
        }
    }
    pub fn open_roll(&mut self) {
        let s = self.stage;
        self.set_view(if s.height() >= 640.0 && s.width() >= 600.0 { View::Split } else { View::Roll });
    }

    /// Keyboard shortcuts while the roll is open. Returns whether the key was used.
    pub fn roll_key(&mut self, key: egui::Key, m: egui::Modifiers, repeat: bool) -> bool {
        if self.roll.view == View::Keys {
            return false;
        }
        let cmd = m.command || m.ctrl;
        use egui::Key as K;
        if key == K::Space && !(cmd || m.alt) && !(self.panel_open && self.ui_focus) {
            if !repeat {
                if self.roll.playing {
                    self.stop_transport();
                } else {
                    self.start_transport(false);
                }
            }
            return true;
        }
        let arrows = match key {
            K::ArrowLeft => Some((-1.0, 0)),
            K::ArrowRight => Some((1.0, 0)),
            K::ArrowUp => Some((0.0, 1)),
            K::ArrowDown => Some((0.0, -1)),
            _ => None,
        };
        if let Some((db, dp)) = arrows {
            if !self.roll.sel.is_empty() && !cmd {
                let step = if self.snap_step() > 0.0 { self.snap_step() } else { 0.25 };
                self.nudge(db * step, dp * if m.shift { 12 } else { 1 });
                return true;
            }
        }
        if (key == K::Delete || key == K::Backspace) && !self.roll.sel.is_empty() {
            self.delete_selected();
            return true;
        }
        if cmd && key == K::Z {
            if m.shift {
                self.redo();
            } else {
                self.undo();
            }
            return true;
        }
        if cmd && key == K::Y {
            self.redo();
            return true;
        }
        if cmd && key == K::A {
            self.roll.sel = self.song.notes.iter().map(|n| n.id).collect();
            return true;
        }
        if key == K::Escape && !self.panel_open && !self.roll.sel.is_empty() {
            self.roll.sel.clear();
            return true;
        }
        false
    }

    /* ---------- drawing ---------- */
    /// The whole roll section: frame, toolbar, canvas, lane bar, hint and playhead.
    pub fn roll_ui(&mut self, ui: &mut Ui, rect: Rect, short_screen: bool) {
        let pal = self.pal;
        let p = ui.painter().clone();
        p.rect_filled(rect.expand(1.0), 11.0, pal.line);
        p.rect_filled(rect, 10.0, pal.panel);
        let tb_h = self.toolbar(ui, rect, short_screen);
        p.line_segment([pos2(rect.left(), rect.top() + tb_h), pos2(rect.right(), rect.top() + tb_h)], Stroke::new(1.0, pal.line));
        let cv = Rect::from_min_max(pos2(rect.left(), rect.top() + tb_h + 1.0), rect.max);
        self.roll_resize(cv);
        self.layout_lane_bar(ui);
        let g = p.with_clip_rect(cv);
        self.draw_roll(&g);
        self.draw_playhead(&g);
        self.lane_bar_ui(ui);
        if self.song.example {
            self.draw_hint(ui, &g);
        }
    }

    fn draw_hint(&self, ui: &Ui, g: &Painter) {
        let pal = self.pal;
        let text = if platform::coarse_pointer() {
            "Example pattern: press play to hear it. Two fingers scroll and pinch to zoom; drag the ruler or the keys to scroll with one. New clears it."
        } else {
            "Example pattern: press play or Space to hear it. Scroll with the wheel; Ctrl+wheel zooms time and Alt+wheel zooms pitch. Drag the ruler or the keys to scroll too. New clears it."
        };
        let r = &self.roll;
        let maxw = (380f32).min(r.w - 80.0).max(60.0);
        let gal = ui.painter().layout_job(widgets::job(text, theme::text(12.5), pal.ink2, 0.0, maxw - 20.0));
        let o = r.cv.min + vec2(r.keys_w + 8.0, r.grid_t + 8.0);
        let bx = Rect::from_min_size(o, gal.size() + vec2(20.0, 16.0));
        g.rect_filled(bx.translate(vec2(0.0, 2.0)).expand(2.0), 10.0, alpha(Color32::BLACK, 0.08));
        g.rect_filled(bx, 8.0, pal.panel);
        g.galley(o + vec2(10.0, 8.0), gal, pal.ink2);
    }

    fn tb_items(&self) -> Vec<Vec<Tb>> {
        vec![
            vec![Tb::Play, Tb::Rec, Tb::Metro],
            vec![Tb::Bpm, Tb::Bars, Tb::Snap],
            vec![Tb::Draw, Tb::Select, Tb::Bend],
            vec![Tb::Undo, Tb::Redo, Tb::Quant, Tb::Del, Tb::New, Tb::Midi],
            vec![Tb::Keys],
            vec![Tb::Panel, Tb::Close],
        ]
    }

    /// The toolbar. Wide rolls get one row; narrow ones two (transport and view on top, editing
    /// below); short screens keep one row of narrower buttons. Returns its height.
    fn toolbar(&mut self, ui: &mut Ui, rect: Rect, short_screen: bool) -> f32 {
        let w = rect.width();
        let groups = self.tb_items();
        let wide = w >= 860.0;
        let one_row = wide || short_screen;
        let (pad, bh, gap_in, gap_out) = if wide { (6.0, 38.0, 4.0, 8.0) } else { (5.0, 36.0, 3.0, 6.0) };
        let bw: f32 = if wide {
            38.0
        } else if short_screen {
            ((w - 250.0) / 15.0).clamp(24.0, 38.0)
        } else {
            ((w - 44.0) / 10.0).clamp(26.0, 38.0)
        };
        let num_w: f32 = if wide {
            54.0
        } else if short_screen {
            46.0
        } else {
            ((w - 38.0 - 5.0 * bw) / 3.0 - 1.0).min(60.0)
        };
        let gw = |g: &Vec<Tb>| -> f32 {
            let each = if matches!(g[0], Tb::Bpm) { num_w + if wide { 6.0 } else { 0.0 } } else { bw };
            each * g.len() as f32 + gap_in * (g.len() as f32 - 1.0)
        };
        // (group index, x, row)
        let mut place: Vec<(usize, f32, usize)> = Vec::new();
        if one_row {
            let mut x = rect.left() + pad;
            for i in 0..4 {
                place.push((i, x, 0));
                x += gw(&groups[i]) + gap_out;
            }
            let right = rect.right() - pad;
            let vx = right - gw(&groups[5]);
            place.push((5, vx, 0));
            let kx = vx - gap_out - gw(&groups[4]);
            place.push((4, kx.max(x), 0));
        } else {
            let mut x = rect.left() + pad;
            for i in [0, 1] {
                place.push((i, x, 0));
                x += gw(&groups[i]) + gap_out;
            }
            place.push((5, rect.right() - pad - gw(&groups[5]), 0));
            let mut x = rect.left() + pad;
            for i in [2, 3] {
                place.push((i, x, 1));
                x += gw(&groups[i]) + gap_out;
            }
            place.push((4, rect.right() - pad - gw(&groups[4]), 1));
        }
        let row_y = |r: usize| rect.top() + pad + r as f32 * (bh + 5.0);
        for (gi, x0, row) in place {
            let mut x = x0;
            for &b in &groups[gi] {
                let is_num = matches!(b, Tb::Bpm | Tb::Bars | Tb::Snap);
                let bwid = if is_num { num_w + if wide { 6.0 } else { 0.0 } } else { bw };
                let r = Rect::from_min_size(pos2(x, row_y(row)), vec2(bwid, bh));
                self.tb_button(ui, b, r);
                x += bwid + gap_in;
            }
        }
        if one_row {
            bh + 2.0 * pad
        } else {
            2.0 * bh + 5.0 + 2.0 * pad
        }
    }

    fn tb_button(&mut self, ui: &mut Ui, b: Tb, r: Rect) {
        let pal = self.pal;
        let id = Id::unique(("rtb", b as u8));
        let is_num = matches!(b, Tb::Bpm | Tb::Bars | Tb::Snap);
        let enabled = match b {
            Tb::Undo => !self.roll.undo.is_empty(),
            Tb::Redo => !self.roll.redo.is_empty(),
            Tb::Del => !self.roll.sel.is_empty(),
            Tb::Quant => !self.song.notes.is_empty(),
            _ => true,
        };
        let sense = if b == Tb::Bpm {
            Sense::click_and_drag()
        } else if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let resp = ui.interact(r, id, sense);
        let tip = match b {
            Tb::Play => {
                if self.roll.playing {
                    "Stop (Space)"
                } else {
                    "Play (Space)"
                }
            }
            Tb::Rec => "Record what you play on the keyboard, bends and slides included",
            Tb::Metro => "Metronome",
            Tb::Bpm => "Tempo: drag up or down",
            Tb::Bars => "Loop length",
            Tb::Snap => "Snap to grid",
            Tb::Draw => "Draw: tap to add a note or remove one, drag to move or stretch it",
            Tb::Select => "Select: tap notes to pick them, or drag a box around several",
            Tb::Bend => "Bend: drag along a note to draw its pitch bend",
            Tb::Undo => "Undo",
            Tb::Redo => "Redo",
            Tb::Quant => "Quantize: snap the selected notes (or every note) to the grid",
            Tb::Del => "Delete selected notes",
            Tb::New => "New pattern (undo brings the old one back)",
            Tb::Midi => "Export or import a MIDI file",
            Tb::Keys => "Show the keyboard below the roll",
            Tb::Panel => "Sound, mod, arpeggiator and keyboard controls",
            Tb::Close => "Close the piano roll",
        };
        let resp = resp.on_hover_text(tip);
        let p = ui.painter();
        let down = enabled && resp.is_pointer_button_down_on();
        let rr = if down && !is_num { r.translate(vec2(0.0, 1.0)) } else { r };
        if is_num {
            widgets::lcd_box(p, &pal, rr);
            let (v, cap) = match b {
                Tb::Bpm => (self.song.bpm.to_string(), "BPM"),
                Tb::Bars => (self.song.bars.to_string(), if self.song.bars == 1 { "bar" } else { "bars" }),
                _ => (SNAPS[self.song.snap].1.to_string(), "snap"),
            };
            let fs = if r.width() < 50.0 { 13.0 } else { 14.0 };
            p.text(pos2(rr.center().x, rr.center().y - 5.0), Align2::CENTER_CENTER, v, theme::mono(fs), pal.lcd_ink);
            caps(
                p,
                pos2(rr.center().x, rr.center().y + 9.0),
                Align2::CENTER_CENTER,
                cap,
                theme::mono(9.0),
                alpha(pal.lcd_ink, 0.75),
                0.08,
            );
        } else {
            let pressed = match b {
                Tb::Rec => self.recording(),
                Tb::Metro => self.song.metro,
                Tb::Draw => self.roll_ui.tool == Tool::Draw,
                Tb::Select => self.roll_ui.tool == Tool::Select,
                Tb::Bend => self.roll_ui.tool == Tool::Bend,
                Tb::Keys => self.roll.view == View::Split,
                _ => false,
            };
            let (bg, fg) = if pressed && b == Tb::Rec {
                (pal.modc, pal.on_accent)
            } else if pressed {
                (pal.ink, pal.panel)
            } else {
                (pal.panel2, if b == Tb::Rec { pal.modc } else { pal.ink })
            };
            if !pressed {
                p.rect_filled(rr, 7.0, alpha(Color32::BLACK, 0.08));
                p.rect_filled(Rect::from_min_max(rr.min, pos2(rr.max.x, rr.max.y - 2.0)), 7.0, bg);
            } else {
                p.rect_filled(rr, 7.0, bg);
            }
            let fg = if enabled { fg } else { alpha(fg, 0.38) };
            let ic = match b {
                Tb::Play => Some(if self.roll.playing { Icon::Stop } else { Icon::Play }),
                Tb::Rec => Some(Icon::Rec),
                Tb::Metro => Some(Icon::Metro),
                Tb::Draw => Some(Icon::Draw),
                Tb::Select => Some(Icon::Select),
                Tb::Bend => Some(Icon::Bend),
                Tb::Undo => Some(Icon::Undo),
                Tb::Redo => Some(Icon::Redo),
                Tb::Del => Some(Icon::Trash),
                Tb::New => Some(Icon::New),
                Tb::Midi => Some(Icon::Midi),
                Tb::Keys => Some(Icon::Keys),
                Tb::Panel => Some(Icon::Sliders),
                Tb::Close => Some(Icon::Close),
                _ => None,
            };
            let isz = if r.width() < 38.0 { 18.0 } else { 19.0 };
            match ic {
                Some(ic) => icon(p, ic, Rect::from_center_size(rr.center(), vec2(isz, isz)), fg),
                None => {
                    p.text(rr.center(), Align2::CENTER_CENTER, "Q", theme::display(17.0), fg);
                }
            }
        }
        // actions
        if b == Tb::Bpm {
            if resp.drag_started() {
                self.roll.bpm_drag = Some((resp.interact_pointer_pos().unwrap_or(r.center()), self.song.bpm, false));
            }
            if let (Some((p0, v0, moved)), Some(pp)) = (self.roll.bpm_drag, resp.interact_pointer_pos()) {
                let d = (p0.y - pp.y) + (pp.x - p0.x) * 0.5;
                let moved = moved || d.abs() > 3.0;
                self.roll.bpm_drag = Some((p0, v0, moved));
                if moved && resp.dragged() {
                    self.set_tempo(v0 as f64 + d as f64 * 0.25);
                }
            }
            if resp.drag_stopped() || resp.clicked() {
                if !self.roll.bpm_drag.is_some_and(|d| d.2) {
                    self.toast("Drag up or down on the tempo to change it");
                }
                self.roll.bpm_drag = None;
            }
            if resp.hovered() {
                let (up, down) = ui.input(|i| {
                    (
                        i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::ArrowRight),
                        i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowLeft),
                    )
                });
                if up && self.roll.sel.is_empty() {
                    self.set_tempo(self.song.bpm as f64 + 1.0);
                }
                if down && self.roll.sel.is_empty() {
                    self.set_tempo(self.song.bpm as f64 - 1.0);
                }
            }
            return;
        }
        if b == Tb::Midi {
            self.midi_menu(&resp);
            return;
        }
        if !resp.clicked() || !enabled {
            return;
        }
        match b {
            Tb::Play => {
                if self.roll.playing {
                    self.stop_transport()
                } else {
                    self.start_transport(false)
                }
            }
            Tb::Rec => {
                if !self.roll.playing {
                    self.start_transport(true);
                } else if self.roll.rec {
                    self.finish_recording();
                } else {
                    self.start_recording();
                }
            }
            Tb::Metro => {
                self.song.metro = !self.song.metro;
                let m = self.song.metro;
                if let Some(a) = self.audio.as_mut() {
                    a.send(Msg::Metro(m));
                }
                self.save_soon();
            }
            Tb::Bars => {
                let i = BARS.iter().position(|&x| x == self.song.bars).unwrap_or(2);
                self.song.bars = BARS[(i + 1) % BARS.len()];
                if self.roll.from >= self.song_len() {
                    self.roll.from = 0.0;
                }
                self.send_seq_now();
                self.clamp_view();
                self.save_soon();
            }
            Tb::Snap => {
                self.song.snap = (self.song.snap + 1) % SNAPS.len();
                self.save_soon();
            }
            Tb::Draw | Tb::Select | Tb::Bend => {
                let (t, k) = match b {
                    Tb::Draw => (Tool::Draw, "draw"),
                    Tb::Select => (Tool::Select, "select"),
                    _ => (Tool::Bend, "bend"),
                };
                if self.roll_ui.tool != t {
                    self.tip_once(k);
                }
                self.roll_ui.tool = t;
                self.save_soon();
            }
            Tb::Undo => self.undo(),
            Tb::Redo => self.redo(),
            Tb::Quant => self.quantize(),
            Tb::Del => self.delete_selected(),
            Tb::New => self.new_pattern(),
            Tb::Keys => {
                let v = if self.roll.view == View::Split { View::Roll } else { View::Split };
                self.set_view(v);
            }
            Tb::Panel => self.panel_open = !self.panel_open,
            Tb::Close => self.set_view(View::Keys),
            Tb::Bpm | Tb::Midi => {}
        }
    }

    fn midi_menu(&mut self, resp: &egui::Response) {
        let pal = self.pal;
        let mut pick = None;
        if resp.clicked() {
            // The menu is sized on its first frame and shown on the next: make sure that comes.
            resp.ctx.request_repaint();
        }
        egui::Popup::menu(resp)
            .gap(6.0)
            .width(260.0)
            .frame(egui::Frame::new().fill(pal.panel).stroke(Stroke::new(1.0, pal.line)).corner_radius(10.0).inner_margin(8.0))
            .show(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let items = [
                    ("Export MIDI file", "The pattern and tempo. Each note gets its own channel (MPE), keeping its bend and slide."),
                    ("Import MIDI file", "Replaces the pattern (undo brings it back). Bends and the mod wheel or CC 74 become each note’s curves."),
                ];
                if let Some(i) = widgets::option_list(ui, &pal, &items, usize::MAX) {
                    pick = Some(i);
                    ui.close();
                }
            });
        match pick {
            Some(0) => self.export_midi(),
            Some(1) => crate::files::open("MIDI file", &["mid", "midi"], &resp.ctx),
            _ => {}
        }
    }

    fn export_midi(&mut self) {
        let bytes = crate::midi::export(&self.song);
        match crate::files::save("pattern.mid", "MIDI file", &["mid", "midi"], &bytes) {
            Ok(Some(name)) => self.toast(&format!("Saved {name}")),
            Ok(None) => {}
            Err(e) => self.toast(&e),
        }
    }

    /// Replace the pattern with a MIDI file's notes, tempo and length.
    pub fn import_midi(&mut self, name: &str, bytes: &[u8]) {
        let im = match crate::midi::import(bytes) {
            Ok(im) => im,
            Err(e) => {
                self.toast(&format!("{name}: {e}"));
                return;
            }
        };
        let before = self.notes_json();
        if self.roll.playing {
            self.stop_transport();
        }
        let n = im.notes.len();
        self.song.notes = im.notes;
        self.song.bars = im.bars;
        self.roll.sel.clear();
        self.roll.from = 0.0;
        if let Some(bpm) = im.bpm {
            self.set_tempo(bpm);
        }
        self.song_changed(true);
        self.commit_undo(Some(before));
        self.send_seq_now();
        self.clamp_view();
        self.fit_time();
        self.fit_pitch();
        self.toast(&if im.dropped > 0 {
            format!("Imported {n} notes from {name}; {} past 16 bars were left out", im.dropped)
        } else {
            format!("Imported {n} notes from {name}")
        });
    }

    /// Where the lane bar's buttons go this frame (screen coordinates).
    fn layout_lane_bar(&mut self, ui: &Ui) {
        let r = &self.roll;
        let open = self.lane_open();
        let narrow = r.w < 520.0;
        let y = r.cv.top() + r.grid_b + (r.bar_h - 28.0) / 2.0;
        let mut out = Vec::new();
        let font = theme::ui(11.0);
        let wid = |t: &str| widgets::caps_width(ui, t, font.clone(), 0.08) + if narrow { 16.0 } else { 20.0 };
        if !open {
            let s = (r.keys_w - 8.0).min(36.0);
            let rr = Rect::from_min_size(pos2(r.cv.left() + (r.keys_w - s) / 2.0, r.cv.top() + r.h - s - 6.0), vec2(s, s));
            self.roll.lane_bar = vec![(rr, LaneBtn::Unfold)];
            return;
        }
        let s = (r.keys_w - 12.0).min(28.0);
        out.push((Rect::from_min_size(pos2(r.cv.left() + (r.keys_w - s) / 2.0, y), vec2(s, 28.0)), LaneBtn::Fold));
        let mut x = r.cv.left() + r.keys_w + 6.0;
        for (lane, l, s) in [(Lane::Vel, "Velocity", "Vel"), (Lane::Bend, "Bend", "Bend"), (Lane::Mod, "Mod", "Mod")] {
            let w = wid(if narrow { s } else { l });
            out.push((Rect::from_min_size(pos2(x, y), vec2(w, 28.0)), LaneBtn::Lane(lane)));
            x += w + 4.0;
        }
        {
            let mut xr = r.cv.right() - 6.0;
            let reset = self.reset_label(narrow);
            let w = wid(reset);
            xr -= w;
            out.push((Rect::from_min_size(pos2(xr, y), vec2(w, 28.0)), LaneBtn::Reset));
            if self.roll_ui.lane == Lane::Bend {
                let w = wid(&format!("±{} st", self.roll_ui.range));
                xr -= w + 4.0;
                out.push((Rect::from_min_size(pos2(xr.max(x), y), vec2(w, 28.0)), LaneBtn::Range));
            }
        }
        self.roll.lane_bar = out;
    }
    fn reset_label(&self, narrow: bool) -> &'static str {
        if self.roll.sel.is_empty() {
            "Reset all"
        } else if narrow {
            "Reset sel."
        } else {
            "Reset selected"
        }
    }

    fn lane_bar_ui(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let open = self.lane_open();
        let narrow = self.roll.w < 520.0;
        let items = self.roll.lane_bar.clone();
        for (r, b) in items {
            let resp = ui.interact(r, Id::unique(("lane", format!("{b:?}"))), Sense::click());
            let on = matches!(b, LaneBtn::Lane(l) if open && l == self.roll_ui.lane);
            let p = ui.painter();
            let rr = if resp.is_pointer_button_down_on() { r.translate(vec2(0.0, 1.0)) } else { r };
            if matches!(b, LaneBtn::Fold | LaneBtn::Unfold) {
                let up = b == LaneBtn::Unfold;
                if up {
                    p.rect_filled(rr.translate(vec2(0.0, 1.0)), 7.0, alpha(Color32::BLACK, 0.18));
                }
                p.rect_filled(rr, 7.0, pal.panel2);
                // A lollipop (the lane's velocity stalks) with a chevron saying which way it goes.
                let c = rr.center();
                let k = rr.height() / 28.0;
                let ink = pal.ink2;
                let st = Stroke::new(1.6 * k, ink);
                let (stem_top, chev_y, dir) = if up { (c.y - 1.0 * k, c.y - 7.5 * k, -1.0) } else { (c.y - 6.0 * k, c.y + 7.0 * k, 1.0) };
                let sx = c.x - 4.0 * k;
                p.line_segment([pos2(sx, stem_top), pos2(sx, c.y + if up { 9.0 } else { 3.0 } * k)], st);
                p.circle_filled(pos2(sx, stem_top), 2.6 * k, ink);
                let cx = c.x + 5.0 * k;
                let cy = if up { c.y + 3.0 * k } else { chev_y - 6.0 * k };
                p.add(Shape::line(
                    vec![pos2(cx - 3.5 * k, cy - 2.0 * k * dir), pos2(cx, cy + 2.0 * k * dir), pos2(cx + 3.5 * k, cy - 2.0 * k * dir)],
                    st,
                ));
                let resp = resp.on_hover_text(if up { "Show the velocity, bend and mod lane" } else { "Fold the lane away" });
                if resp.clicked() {
                    self.roll_ui.lane_open = Some(up);
                    self.roll_geom();
                    self.clamp_view();
                    self.save_soon();
                }
                continue;
            }
            p.rect_filled(rr, 6.0, if on { pal.ink } else { pal.panel2 });
            let text = match b {
                LaneBtn::Lane(Lane::Vel) => if narrow { "Vel" } else { "Velocity" }.to_string(),
                LaneBtn::Lane(Lane::Bend) => "Bend".into(),
                LaneBtn::Lane(Lane::Mod) => "Mod".into(),
                LaneBtn::Range => format!("±{} st", self.roll_ui.range),
                LaneBtn::Reset => self.reset_label(narrow).into(),
                LaneBtn::Fold | LaneBtn::Unfold => String::new(),
            };
            caps(p, rr.center(), Align2::CENTER_CENTER, &text, theme::ui(11.0), if on { pal.panel } else { pal.ink2 }, 0.08);
            let resp = if on { resp.on_hover_text("Tap again to fold the lane away") } else { resp };
            if resp.clicked() {
                match b {
                    LaneBtn::Lane(l) => {
                        if open && self.roll_ui.lane == l {
                            self.roll_ui.lane_open = Some(false);
                        } else {
                            self.roll_ui.lane = l;
                            self.roll_ui.lane_open = Some(true);
                            self.tip_once(match l {
                                Lane::Vel => "lane-vel",
                                Lane::Bend => "lane-bend",
                                Lane::Mod => "lane-mod",
                            });
                        }
                        self.roll_geom();
                        self.clamp_view();
                        self.save_soon();
                    }
                    LaneBtn::Range => {
                        self.roll_ui.range = if self.roll_ui.range == 2 { 12 } else { 2 };
                        self.save_soon();
                    }
                    LaneBtn::Reset => self.reset_lane(),
                    LaneBtn::Fold | LaneBtn::Unfold => {}
                }
            }
        }
    }

    fn draw_playhead(&self, g: &Painter) {
        if !self.roll.playing {
            return;
        }
        let r = &self.roll;
        let o = r.cv.min.to_vec2();
        let x = self.x_of(self.play_beat());
        if x < r.keys_w - 6.0 || x > r.w + 6.0 {
            return;
        }
        let c = g.with_clip_rect(Rect::from_min_max(pos2(r.keys_w, 0.0) + o, pos2(r.w, r.h) + o).intersect(g.clip_rect()));
        let col = self.pal.roll_sel;
        c.rect_filled(Rect::from_min_max(pos2(x - 0.75, 0.0) + o, pos2(x + 0.75, r.grid_b) + o), 0.0, col);
        if r.lane_b > r.lane_t {
            c.rect_filled(Rect::from_min_max(pos2(x - 0.75, r.lane_t) + o, pos2(x + 0.75, r.lane_b) + o), 0.0, col);
        }
        c.add(Shape::convex_polygon(
            vec![pos2(x - 6.0, 0.0) + o, pos2(x + 6.0, 0.0) + o, pos2(x, 8.0) + o],
            col,
            Stroke::NONE,
        ));
    }

    /// Pages the view along when the playhead leaves it (not while a finger is working on it).
    pub fn follow_playhead(&mut self) {
        if !self.roll.playing || self.roll.view == View::Keys || self.roll.rg.is_some() || self.roll.w < 4.0 {
            return;
        }
        let span = (self.roll.w - self.roll.keys_w) as f64 / self.roll.ppb;
        let b0 = self.play_beat();
        if b0 < self.roll.x0 || b0 > self.roll.x0 + span * 0.94 {
            self.roll.x0 = b0 - span * 0.06;
            self.clamp_view();
        }
    }

    fn curve_pts(&self, pts: &[[f64; 2]], d: f64, x: impl Fn(f64) -> f32, y: impl Fn(f64) -> f32) -> Vec<Pos2> {
        let mut out = vec![pos2(x(0.0), y(pts[0][1]))];
        for q in pts {
            if q[0] <= d {
                out.push(pos2(x(q[0]), y(q[1])));
            }
        }
        out.push(pos2(x(d), y(curve(pts, d))));
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_roll_note(&self, g: &Painter, n: &Note, playing: bool, sel: bool, beyond: bool, recording: bool, o: egui::Vec2) {
        let pal = &self.pal;
        let r = &self.roll;
        let x = self.x_of(n.s);
        let w = (3f32).max((n.d * r.ppb) as f32);
        let y = self.y_of(n.p as f64);
        let h = r.row_h as f32;
        let in_view = !(x > r.w || x + w < r.keys_w || y > r.grid_b || y + h < r.grid_t);
        // Notes that play part B (as the split sends them) take B's colour.
        let part_b = self.split.route(self.edit, n.p, None, None, n.parts) == crate::engine::PART_B;
        let col = if recording {
            pal.modc
        } else if part_b {
            if playing {
                theme::mix(pal.part_b, pal.ink, 0.25)
            } else {
                pal.part_b
            }
        } else if playing {
            pal.glow
        } else {
            pal.note
        };
        if in_view {
            let inset = if h >= 10.0 { 1.0 } else { 0.5 };
            let rect = Rect::from_min_size(pos2(x + 0.5, y + inset) + o, vec2(w - 1.0, h - 2.0 * inset));
            let rad = (4f32).min(h / 3.0);
            let a = if beyond { 0.3 } else { 0.5 + 0.5 * n.v as f32 };
            g.rect_filled(rect, rad, alpha(col, a));
            if sel {
                g.rect_stroke(rect, rad, Stroke::new(2.0, pal.roll_sel), StrokeKind::Middle);
            }
            if let Some(m) = &n.m {
                if h >= 9.0 {
                    let pts = self.curve_pts(m, n.d, |t| self.x_of(n.s + t) + o.x, |v| y + h - 2.0 - ((v as f32 + 1.0) / 2.0) * (h - 4.0) + o.y);
                    g.add(Shape::line(pts, Stroke::new(1.5, pal.lfo)));
                }
            }
        }
        if let Some(b) = &n.b {
            let pts = self.curve_pts(b, n.d, |t| self.x_of(n.s + t) + o.x, |v| self.y_of(n.p as f64 + v) + h / 2.0 + o.y);
            g.add(Shape::line(pts, Stroke::new(2.0, pal.modc)));
            g.circle_filled(pos2(self.x_of(n.s + n.d), self.y_of(n.p as f64 + curve(b, n.d)) + h / 2.0) + o, 2.6, pal.modc);
        }
        if in_view && w > 34.0 && h >= 11.0 {
            // The name sits on top of any bend line, with a halo in the note colour so both stay readable.
            let fs = (h * 0.62).clamp(8.0, 12.0);
            let pos = pos2(x + 5.0, y + h / 2.0 + 0.5) + o;
            let name = note_name(n.p);
            let halo = if beyond {
                theme::mix(pal.roll_bg, col, 0.3)
            } else {
                theme::mix(pal.roll_bg, col, 0.5 + 0.5 * n.v as f32)
            };
            for d in [vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, -1.0), vec2(0.0, 1.0)] {
                g.text(pos + d, Align2::LEFT_CENTER, &name, theme::ui(fs), halo);
            }
            g.text(pos, Align2::LEFT_CENTER, name, theme::ui(fs), pal.note_ink);
        }
    }

    fn draw_roll(&self, g: &Painter) {
        let pal = &self.pal;
        let r = &self.roll;
        let o = r.cv.min.to_vec2();
        let (w, h) = (r.w, r.h);
        if w < 4.0 {
            return;
        }
        let l = self.song_len();
        let step = self.snap_step();
        let (gl, gt, gb, lt, lb) = (r.keys_w, r.grid_t, r.grid_b, r.lane_t, r.lane_b);
        let (b_l, b_r) = (self.b_at(gl), self.b_at(w));
        let playing_notes: HashSet<u64> = r.playing_ids.values().copied().collect();
        let rect = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(x0, y0) + o, pos2(x1, y1) + o);
        g.rect_filled(rect(0.0, 0.0, w, h), 0.0, pal.roll_bg);

        // grid: pitch rows, octave lines, time lines, loop shading, notes
        let gg = g.with_clip_rect(rect(gl, gt, w, gb).intersect(g.clip_rect()));
        let (p_lo, p_hi) = self.pitch_range();
        for p in p_lo..=p_hi {
            let y = self.y_of(p as f64);
            if is_black(p) {
                gg.rect_filled(rect(gl, y, w, y + r.row_h as f32), 0.0, pal.roll_alt);
            }
            if pc_of(p) == 0 {
                let yy = (y + r.row_h as f32).round() - 1.0;
                gg.rect_filled(rect(gl, yy, w, yy + 1.0), 0.0, pal.roll_beat);
            }
        }
        let y127 = self.y_of(127.0);
        if y127 > gt {
            gg.rect_filled(rect(gl, gt, w, y127), 0.0, pal.roll_out);
        }
        let ym1 = self.y_of(-1.0);
        if ym1 < gb {
            gg.rect_filled(rect(gl, ym1, w, gb), 0.0, pal.roll_out);
        }
        if step > 0.0 && step * r.ppb >= 8.0 {
            let mut k = (b_l / step).ceil();
            while k * step <= b_r {
                let x = self.x_of(k * step).round();
                gg.rect_filled(rect(x, gt, x + 1.0, gb), 0.0, pal.roll_line);
                k += 1.0;
            }
        }
        if r.ppb >= 10.0 {
            let mut b = b_l.ceil();
            while b <= b_r {
                let x = self.x_of(b).round();
                gg.rect_filled(rect(x, gt, x + 1.0, gb), 0.0, pal.roll_beat);
                b += 1.0;
            }
        }
        let mut b = (b_l / 4.0).ceil() * 4.0;
        while b <= b_r {
            let x = self.x_of(b).round() - 0.5;
            gg.rect_filled(rect(x, gt, x + 1.5, gb), 0.0, pal.roll_bar);
            b += 4.0;
        }
        let out = alpha(pal.roll_out, 0.55 * pal.roll_out.a() as f32 / 255.0);
        if self.x_of(0.0) > gl {
            gg.rect_filled(rect(gl, gt, self.x_of(0.0), gb), 0.0, out);
        }
        if self.x_of(l) < w {
            gg.rect_filled(rect(self.x_of(l), gt, w, gb), 0.0, out);
        }
        for n in &self.song.notes {
            self.draw_roll_note(&gg, n, playing_notes.contains(&n.id), r.sel.contains(&n.id), n.s >= l, false, o);
        }
        if !r.live.is_empty() {
            let nb = self.rec_beat();
            for lv in r.live.values() {
                let e = if nb >= lv.s { nb } else { l };
                let n = Note {
                    id: 0,
                    s: lv.s,
                    d: (0.05f64).max(e - lv.s),
                    p: lv.p,
                    v: lv.v,
                    b: if lv.b.len() > 1 || lv.b[0][1] != 0.0 { Some(lv.b.clone()) } else { None },
                    m: if lv.m.len() > 1 || lv.m[0][1] != 0.0 { Some(lv.m.clone()) } else { None },
                    parts: lv.parts,
                };
                self.draw_roll_note(&gg, &n, false, false, false, true, o);
            }
        }
        if let Some(rg) = &r.rg {
            if rg.kind == GKind::Marquee && rg.moved {
                let mr = rect(rg.x0.min(rg.x1), rg.y0.min(rg.y1), rg.x0.max(rg.x1), rg.y0.max(rg.y1));
                gg.rect_filled(mr, 0.0, alpha(pal.car, 0.14));
                gg.rect_stroke(mr, 0.0, Stroke::new(1.0, pal.car), StrokeKind::Inside);
            }
        }

        // ruler: bar numbers, beat ticks, loop band, start marker
        g.rect_filled(rect(0.0, 0.0, w, gt), 0.0, pal.roll_ruler);
        let gr = g.with_clip_rect(rect(gl, 0.0, w, gt).intersect(g.clip_rect()));
        gr.rect_filled(rect(self.x_of(0.0), gt - 4.0, self.x_of(l), gt), 0.0, alpha(pal.car, 0.3));
        let mut b = (b_l / 4.0).ceil().max(0.0) * 4.0;
        while b <= b_r {
            let x = self.x_of(b).round();
            gr.rect_filled(rect(x, 5.0, x + 1.0, gt - 4.0), 0.0, pal.ink2);
            gr.text(
                pos2(x + 4.0, 16.0) + o,
                Align2::LEFT_BOTTOM,
                format!("{}", (b / 4.0) as i64 + 1),
                theme::mono(11.0),
                pal.ink2,
            );
            b += 4.0;
        }
        if r.ppb >= 10.0 {
            let mut b = b_l.ceil().max(0.0);
            while b <= b_r {
                if (b as i64) % 4 != 0 {
                    let x = self.x_of(b).round();
                    gr.rect_filled(rect(x, gt - 9.0, x + 1.0, gt - 4.0), 0.0, pal.ink2);
                }
                b += 1.0;
            }
        }
        let xf = self.x_of(r.from);
        gr.add(Shape::convex_polygon(
            vec![pos2(xf - 5.0, gt - 10.0) + o, pos2(xf + 5.0, gt - 10.0) + o, pos2(xf, gt - 3.0) + o],
            pal.ink2,
            Stroke::NONE,
        ));

        self.draw_keys_col(g, o);

        // expression lane
        g.rect_filled(rect(0.0, gb, w, lt), 0.0, pal.roll_ruler);
        g.rect_filled(rect(0.0, lt, gl, lb), 0.0, pal.roll_ruler);
        if lb - lt > 4.0 {
            self.draw_lane(g, o, b_l, b_r);
        }
    }

    /// The key column: pitches that are sounding now light up.
    fn draw_keys_col(&self, g: &Painter, o: egui::Vec2) {
        let pal = &self.pal;
        let r = &self.roll;
        let (gl, gt, gb) = (r.keys_w, r.grid_t, r.grid_b);
        let (p_lo, p_hi) = self.pitch_range();
        let sounding: HashSet<i32> = self.vis.values().filter(|v| v.t_off.is_none()).map(|v| v.note).collect();
        let rect = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(x0, y0) + o, pos2(x1, y1) + o);
        let gk = g.with_clip_rect(rect(0.0, gt, gl, gb).intersect(g.clip_rect()));
        gk.rect_filled(rect(0.0, gt, gl, gb), 0.0, pal.roll_key_b);
        let rh = r.row_h as f32;
        for p in p_lo..=p_hi {
            let y = self.y_of(p as f64);
            let black = is_black(p);
            if black {
                gk.rect_filled(rect(0.0, y + 0.5, gl * 0.62, y + rh - 0.5), 0.0, pal.roll_key_b);
                gk.rect_filled(rect(gl * 0.62, y + 0.5, gl - 1.0, y + rh - 0.5), 0.0, pal.roll_key_w);
            } else {
                gk.rect_filled(rect(0.0, y + 0.5, gl - 1.0, y + rh - 0.5), 0.0, pal.roll_key_w);
            }
            if sounding.contains(&p) {
                gk.rect_filled(rect(0.0, y + 0.5, gl - 1.0, y + rh - 0.5), 0.0, alpha(pal.glow, 0.75));
            }
            if pc_of(p) == 0 && rh >= 9.0 {
                gk.text(
                    pos2(gl - 4.0, y + rh / 2.0 + 0.5) + o,
                    Align2::RIGHT_CENTER,
                    note_name(p),
                    theme::ui((rh * 0.6).clamp(8.0, 11.0)),
                    pal.ink2,
                );
            }
        }
        g.rect_filled(rect(gl - 1.0, gt, gl, gb), 0.0, pal.roll_bar);
    }

    fn draw_lane(&self, g: &Painter, o: egui::Vec2, b_l: f64, b_r: f64) {
        let pal = &self.pal;
        let r = &self.roll;
        let (w, gl, lt, lb) = (r.w, r.keys_w, r.lane_t, r.lane_b);
        let lane = self.roll_ui.lane;
        let rect = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(x0, y0) + o, pos2(x1, y1) + o);
        let gl_ = g.with_clip_rect(rect(gl, lt, w, lb).intersect(g.clip_rect()));
        let range = self.roll_ui.range as f64;
        let marks: Vec<f64> = match lane {
            Lane::Vel => vec![0.0, 0.5, 1.0],
            Lane::Bend => vec![-range, -range / 2.0, 0.0, range / 2.0, range],
            Lane::Mod => vec![-1.0, -0.5, 0.0, 0.5, 1.0],
        };
        for m in marks {
            let y = self.lane_y(m).round();
            gl_.rect_filled(rect(gl, y, w, y + 1.0), 0.0, if m == 0.0 && lane != Lane::Vel { pal.roll_bar } else { pal.roll_line });
        }
        let mut b = (b_l / 4.0).ceil() * 4.0;
        while b <= b_r {
            let x = self.x_of(b).round();
            gl_.rect_filled(rect(x, lt, x + 1.0, lb), 0.0, pal.roll_bar);
            b += 4.0;
        }
        let any_sel = !r.sel.is_empty();
        for n in &self.song.notes {
            let (x, x2) = (self.x_of(n.s), self.x_of(n.s + n.d));
            if x2 < gl || x > w {
                continue;
            }
            let sel = r.sel.contains(&n.id);
            let strong = sel || !any_sel;
            if lane == Lane::Vel {
                let y = self.lane_y(n.v);
                let a = if strong { 1.0 } else { 0.3 };
                let c = alpha(if sel { pal.roll_sel } else { pal.note }, a);
                gl_.rect_filled(rect(x.round(), y, x.round() + 2.0, lb - 8.0), 0.0, c);
                gl_.circle_filled(pos2(x + 1.0, y) + o, 3.5, c);
            } else {
                let pts = if lane == Lane::Bend { &n.b } else { &n.m };
                let col = if lane == Lane::Bend { pal.modc } else { pal.lfo };
                let line = match pts {
                    Some(pts) => self.curve_pts(pts, n.d, |t| self.x_of(n.s + t) + o.x, |v| self.lane_y(v) + o.y),
                    None => vec![pos2(x, self.lane_y(0.0)) + o, pos2(x2, self.lane_y(0.0)) + o],
                };
                let a = if strong {
                    if pts.is_some() {
                        1.0
                    } else {
                        0.35
                    }
                } else {
                    0.2
                };
                gl_.add(Shape::line(line, Stroke::new(if sel { 2.6 } else { 1.6 }, alpha(col, a))));
                let y0 = self.lane_y(pts.as_ref().map_or(0.0, |p| curve(p, 0.0)));
                gl_.rect_filled(rect(x.round(), y0 - 3.0, x.round() + 1.5, y0 + 3.0), 0.0, alpha(col, if strong { 0.7 } else { 0.2 }));
            }
        }
        let labels: Vec<(f64, String)> = match lane {
            Lane::Vel => vec![(1.0, "100".into()), (0.0, "0".into())],
            Lane::Bend => vec![(range, format!("+{}", self.roll_ui.range)), (0.0, "0".into()), (-range, format!("−{}", self.roll_ui.range))],
            Lane::Mod => vec![(1.0, "+1".into()), (0.0, "0".into()), (-1.0, "−1".into())],
        };
        for (v, t) in labels {
            let y = self.lane_y(v).clamp(lt + 7.0, lb - 7.0);
            g.text(pos2(gl - 5.0, y) + o, Align2::RIGHT_CENTER, t, theme::mono(10.0), pal.ink2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simplify_keeps_shape_and_drops_flat() {
        assert_eq!(simplify_curve(&[[0.0, 0.0], [0.5, 0.005]], 1.0, 0.02), None);
        let pts: Vec<[f64; 2]> = (0..=100).map(|i| [i as f64 / 100.0, i as f64 / 100.0]).collect();
        let s = simplify_curve(&pts, 1.0, 0.02).unwrap();
        assert_eq!(s, vec![[0.0, 0.0], [1.0, 1.0]]);
        let mut tri: Vec<[f64; 2]> = (0..=50).map(|i| [i as f64 / 100.0, i as f64 / 50.0]).collect();
        tri.extend((51..=100).map(|i| [i as f64 / 100.0, (100 - i) as f64 / 50.0]));
        let s = simplify_curve(&tri, 1.0, 0.02).unwrap();
        assert_eq!(s.len(), 3);
        assert_eq!(s[1], [0.5, 1.0]);
    }

    #[test]
    fn paint_replaces_a_stretch() {
        let mut c = None;
        paint_curve(&mut c, 2.0, 0.5, 1.0, 1.0, 2.0);
        assert_eq!(c, Some(vec![[0.0, 0.0], [0.5, 1.0], [1.0, 2.0]]));
        paint_curve(&mut c, 2.0, 0.4, 0.0, 1.2, 0.0);
        assert_eq!(c, Some(vec![[0.0, 0.0], [0.4, 0.0], [1.2, 0.0]]));
        // Past the note: clipped to its length.
        paint_curve(&mut c, 2.0, 1.5, 1.0, 3.5, 3.0);
        assert_eq!(c.as_ref().unwrap().last(), Some(&[2.0, 1.5]));
    }

    #[test]
    fn rec_points_merge_close_samples() {
        let mut a = vec![[0.0, 0.0]];
        rec_point(&mut a, 0.001, 0.5);
        assert_eq!(a.len(), 2);
        rec_point(&mut a, 0.002, 0.7);
        assert_eq!(a, vec![[0.0, 0.0], [0.001, 0.7]]);
        rec_point(&mut a, 0.5, 1.0);
        assert_eq!(a.len(), 3);
    }
}
