//! Persisted settings and the song, with the same JSON shape (and the same forgiving
//! sanitizing) as the web version's saved state.

use crate::engine::{SeqNote, BOTH, PART_A, PART_B};
use crate::presets::{self, Patch, P};
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicU64, Ordering};

pub type Note = SeqNote;

pub const STORAGE_KEY: &str = "two-op-fm-keys/v1";

/* ---------------- music helpers ---------------- */
pub const NAMES: [&str; 12] = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];
pub const BLACK: [bool; 12] = [false, true, false, true, false, false, true, false, true, false, true, false];
const IVN: [&str; 25] = [
    "P1", "m2", "M2", "m3", "M3", "P4", "TT", "P5", "m6", "M6", "m7", "M7", "P8", "m9", "M9", "m10", "M10", "P11", "TT+8", "P12", "m13", "M13", "m14", "M14", "2 oct",
];
pub fn pc_of(n: i32) -> usize {
    n.rem_euclid(12) as usize
}
pub fn is_black(n: i32) -> bool {
    BLACK[pc_of(n)]
}
pub fn note_name(n: i32) -> String {
    format!("{}{}", NAMES[pc_of(n)], n.div_euclid(12) - 1)
}
pub fn signed(n: i32) -> String {
    format!(
        "{}{}",
        if n > 0 {
            "+"
        } else if n < 0 {
            "−"
        } else {
            ""
        },
        n.abs()
    )
}
pub fn iv_name(st: i32) -> String {
    let a = st.unsigned_abs() as usize;
    let s = if a < IVN.len() { IVN[a].to_string() } else { format!("{a} st") };
    if st < 0 {
        format!("↓{s}")
    } else {
        s
    }
}

pub const FILTER_MODES: [&str; 5] = ["Off", "Low", "Band", "High", "Notch"];
pub const WAVE_NAMES: [&str; 4] = ["Sine", "Half-sine", "Abs-sine", "Quarter-sine"];
pub const LFO_NAMES: [&str; 5] = ["Sine", "Triangle", "Square", "Saw down", "Random steps"];
pub const ARP_DIVS: [(f64, &str); 6] = [(1.0, "1/4"), (2.0, "1/8"), (3.0, "1/8T"), (4.0, "1/16"), (6.0, "1/16T"), (8.0, "1/32")];
pub const ARP_PATS: [&str; 5] = ["Up", "Down", "Up-down", "Random", "As played"];
pub const SNAPS: [(f64, &str); 7] = [
    (0.0, "off"),
    (1.0, "1/4"),
    (0.5, "1/8"),
    (0.25, "1/16"),
    (0.125, "1/32"),
    (1.0 / 3.0, "1/8T"),
    (1.0 / 6.0, "1/16T"),
];
pub const BARS: [i32; 5] = [1, 2, 4, 8, 16];

static NOTE_SEQ: AtomicU64 = AtomicU64::new(0);
pub fn next_note_id() -> u64 {
    NOTE_SEQ.fetch_add(1, Ordering::Relaxed) + 1
}
pub fn bump_note_seq(id: u64) {
    NOTE_SEQ.fetch_max(id, Ordering::Relaxed);
}

/* ---------------- parameter specs ---------------- */
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Int,
    Lin,
    Pow(i32),
    Time,
    Log,
    Wave,
    Bool,
}

#[derive(Clone, Copy)]
pub struct Spec {
    pub label: &'static str,
    pub kind: Kind,
    pub min: f64,
    pub max: f64,
    pub bipolar: bool,
    pub snap: f64,
    pub fmt: fn(f64) -> String,
}

fn pct(v: f64) -> String {
    format!("{}%", (v * 100.0).round())
}
fn sgn(v: f64, eps: f64) -> &'static str {
    if v > eps {
        "+"
    } else if v < -eps {
        "−"
    } else {
        ""
    }
}
pub fn fmt_time(v: f64) -> String {
    if v < 0.0005 {
        "0 ms".into()
    } else if v < 1.0 {
        format!("{} ms", (v * 1000.0).round())
    } else {
        format!("{v:.2} s")
    }
}
fn fmt_db(v: f64) -> String {
    if v <= 0.0005 {
        "−∞ dB".into()
    } else {
        format!("{:.1} dB", 20.0 * v.log10()).replace('-', "−")
    }
}
pub fn fmt_ratio(c: f64, f: f64) -> String {
    format!("×{:.2}", (if c <= 0.0 { 0.5 } else { c }) * (1.0 + f / 100.0))
}
fn fmt_hz(v: f64) -> String {
    if v < 10.0 {
        format!("{v:.2} Hz")
    } else {
        format!("{v:.1} Hz")
    }
}
fn fmt_cents(v: f64) -> String {
    format!("{} ct", v.round())
}
fn fmt_spct(v: f64) -> String {
    format!("{}{}%", sgn(v, 0.004), (v.abs() * 100.0).round())
}
fn fmt_oct(v: f64) -> String {
    format!("{}{:.2} oct", sgn(v, 0.004), v.abs())
}
fn fmt_st(v: f64) -> String {
    format!("{}{:.1} st", sgn(v, 0.04), v.abs())
}
fn fmt_coarse(v: f64) -> String {
    if v == 0.0 {
        "×0.5".into()
    } else {
        format!("×{}", v.round())
    }
}
fn fmt_fine(v: f64) -> String {
    format!("+{}%", v.round())
}
fn fmt_index(v: f64) -> String {
    format!("{v:.2} rad")
}
fn fmt_tune(v: f64) -> String {
    format!("{v:.1} Hz")
}
fn fmt_none(_: f64) -> String {
    String::new()
}
fn fmt_semi(v: f64) -> String {
    format!("{}{} st", sgn(v, 0.5), v.abs().round())
}
fn fmt_scents(v: f64) -> String {
    format!("{}{} ct", sgn(v, 0.5), v.abs().round())
}
fn fmt_count(v: f64) -> String {
    format!("{}", v.round())
}
fn fmt_freq(v: f64) -> String {
    if v < 1000.0 {
        format!("{} Hz", v.round())
    } else {
        format!("{:.2} kHz", v / 1000.0)
    }
}

const fn spec(label: &'static str, kind: Kind, min: f64, max: f64, fmt: fn(f64) -> String) -> Spec {
    Spec {
        label,
        kind,
        min,
        max,
        bipolar: false,
        snap: 0.0,
        fmt,
    }
}
const fn bi(label: &'static str, min: f64, max: f64, fmt: fn(f64) -> String) -> Spec {
    Spec {
        label,
        kind: Kind::Lin,
        min,
        max,
        bipolar: true,
        snap: 0.0,
        fmt,
    }
}

pub fn spec_of(p: P) -> Spec {
    use Kind::*;
    use P::*;
    match p {
        MCoarse | CCoarse => spec("Coarse", Int, 0.0, 16.0, fmt_coarse),
        MFine | CFine => spec("Fine", Int, 0.0, 99.0, fmt_fine),
        MWave | CWave => spec("", Wave, 0.0, 3.0, fmt_none),
        MIndex => spec("Index", Pow(2), 0.0, 12.0, fmt_index),
        MFb => spec("Feedback", Lin, 0.0, 1.0, pct),
        MA | CA => spec("Attack", Time, 0.0, 5.0, fmt_time),
        MD | CD => spec("Decay", Time, 0.005, 10.0, fmt_time),
        MS | CS => spec("Sustain", Lin, 0.0, 1.0, pct),
        MR | CR => spec("Release", Time, 0.005, 10.0, fmt_time),
        MVel | CVel => spec("Velocity", Lin, 0.0, 1.0, pct),
        MKey => spec("Key scale", Lin, 0.0, 1.0, pct),
        LWave => spec("", Wave, 0.0, 4.0, fmt_none),
        LRate => spec("Rate", Log, 0.05, 20.0, fmt_hz),
        LDelay => spec("Delay", Time, 0.0, 4.0, fmt_time),
        LSync => spec("", Bool, 0.0, 1.0, fmt_none),
        LPitch => spec("Vibrato", Lin, 0.0, 100.0, fmt_cents),
        LIndex => spec("Index", Lin, 0.0, 1.0, pct),
        LAmp => spec("Tremolo", Lin, 0.0, 1.0, pct),
        SIndex => bi("Index", -2.0, 2.0, fmt_oct),
        SVib => spec("Vibrato", Lin, 0.0, 100.0, fmt_cents),
        SPitch => Spec {
            snap: 0.1,
            ..bi("Pitch", -12.0, 12.0, fmt_st)
        },
        SFb => bi("Feedback", -1.0, 1.0, fmt_spct),
        SAmp => bi("Level", -1.0, 1.0, fmt_spct),
        SRate => bi("LFO rate", -2.0, 2.0, fmt_oct),
        Synth => spec("", Int, 0.0, 1.0, fmt_none),
        W1Wave | W2Wave => spec("", Wave, 0.0, 4.0, fmt_none),
        W1Pos | W2Pos => spec("Position", Lin, 0.0, 1.0, pct),
        W1Semi | W2Semi => spec("Pitch", Int, -24.0, 24.0, fmt_semi),
        W1Fine | W2Fine => bi("Fine", -50.0, 50.0, fmt_scents),
        W1Lvl | W2Lvl => spec("Level", Lin, 0.0, 1.0, pct),
        W1Uni | W2Uni => spec("Voices", Int, 1.0, 7.0, fmt_count),
        W1Det | W2Det => spec("Detune", Pow(2), 0.0, 100.0, fmt_cents),
        WFm => spec("FM from 2", Pow(2), 0.0, 1.0, pct),
        WSpread => spec("Stereo width", Lin, 0.0, 1.0, pct),
        F1Mode | F2Mode => spec("", Int, 0.0, 4.0, fmt_none),
        F1Cut | F2Cut => spec("Cutoff", Log, 20.0, 20000.0, fmt_freq),
        F1Res | F2Res => spec("Resonance", Lin, 0.0, 1.0, pct),
        F1Env | F2Env => bi("Mod env", -6.0, 6.0, fmt_oct),
        F1Key | F2Key => spec("Key track", Lin, 0.0, 1.0, pct),
        FRoute => spec("", Int, 0.0, 1.0, fmt_none),
        EA | AA => spec("Attack", Time, 0.0, 5.0, fmt_time),
        ED | AD => spec("Decay", Time, 0.005, 10.0, fmt_time),
        ES | AS => spec("Sustain", Lin, 0.0, 1.0, pct),
        ER | AR => spec("Release", Time, 0.005, 10.0, fmt_time),
        EPos => bi("Position", -1.0, 1.0, fmt_spct),
        AVel => spec("Velocity", Lin, 0.0, 1.0, pct),
        SCut => bi("Cutoff", -4.0, 4.0, fmt_oct),
        SPos => bi("Position", -1.0, 1.0, fmt_spct),
        LCut => spec("Cutoff", Lin, 0.0, 4.0, fmt_oct),
        LPos => spec("Position", Lin, 0.0, 1.0, pct),
        Vol => spec("Volume", Pow(2), 0.0, 1.0, fmt_db),
        Rev => spec("Reverb", Lin, 0.0, 1.0, pct),
        Tune => Spec {
            snap: 0.1,
            ..spec("A4 pitch", Lin, 415.0, 466.0, fmt_tune)
        },
        Lvl => spec("Level", Pow(2), 0.0, 1.0, fmt_db),
    }
}

/// Settings shared by both parts; each part's patch carries a copy, kept the same.
pub const GLOBAL_PARAMS: [P; 3] = [P::Vol, P::Rev, P::Tune];

impl Spec {
    /// Slider positions: integers for Int, otherwise 0..1000.
    pub fn range(&self) -> (f64, f64) {
        if self.kind == Kind::Int {
            (self.min, self.max)
        } else {
            (0.0, 1000.0)
        }
    }
    pub fn to_pos(&self, v: f64) -> f64 {
        let s = self;
        match s.kind {
            Kind::Int => v.round(),
            Kind::Pow(k) => ((v / s.max).clamp(0.0, 1.0).powf(1.0 / k as f64) * 1000.0).round(),
            Kind::Time => (((v - s.min) / (s.max - s.min)).clamp(0.0, 1.0).cbrt() * 1000.0).round(),
            Kind::Log => (((v.clamp(s.min, s.max) / s.min).ln() / (s.max / s.min).ln()) * 1000.0).round(),
            _ => (((v - s.min) / (s.max - s.min)) * 1000.0).round(),
        }
    }
    pub fn from_pos(&self, p: f64) -> f64 {
        let s = self;
        let mut v = match s.kind {
            Kind::Int => p,
            Kind::Pow(k) => s.max * (p / 1000.0).powi(k),
            Kind::Time => s.min + (s.max - s.min) * (p / 1000.0).powi(3),
            Kind::Log => s.min * (s.max / s.min).powf(p / 1000.0),
            _ => s.min + ((s.max - s.min) * p) / 1000.0,
        };
        if s.snap > 0.0 {
            v = (v / s.snap).round() * s.snap;
        }
        if s.bipolar && p == 500.0 {
            v = 0.0;
        }
        v
    }
}

/* ---------------- keyboard settings ---------------- */
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayoutKind {
    Piano,
    Grid,
    Hex,
}
impl LayoutKind {
    pub fn key(self) -> &'static str {
        match self {
            LayoutKind::Piano => "piano",
            LayoutKind::Grid => "grid",
            LayoutKind::Hex => "hex",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Labels {
    Off,
    C,
    All,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum XPitch {
    Step,
    Round,
    Cont,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum YFrom {
    Touch,
    Bottom,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Orient {
    Rows,
    Cols,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LayoutCfg {
    pub rows: i32,
    pub cols: i32,
    pub col_stride: i32,
    pub row_stride: i32,
    pub base: i32,
    pub snap: bool,
    pub orient: Orient,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Kb {
    pub layout: LayoutKind,
    pub labels: Labels,
    pub vel_pos: bool,
    pub x_retrig: bool,
    pub x_pitch: XPitch,
    pub x_tune: bool,
    pub y_retrig: bool,
    pub y_from: YFrom,
    pub piano: LayoutCfg,
    pub grid: LayoutCfg,
    pub hex: LayoutCfg,
}

pub struct Limits {
    pub rows: (i32, i32),
    pub cols: (i32, i32),
}
pub fn limits(k: LayoutKind) -> Limits {
    match k {
        LayoutKind::Piano => Limits { rows: (1, 6), cols: (2, 36) },
        LayoutKind::Grid => Limits { rows: (1, 12), cols: (1, 24) },
        LayoutKind::Hex => Limits { rows: (1, 16), cols: (1, 24) },
    }
}
pub const COL_STRIDE: (i32, i32) = (-12, 12);
pub const ROW_STRIDE: (i32, i32) = (-24, 36);
pub const BASE: (i32, i32) = (0, 120);

impl Kb {
    pub fn default_for(portrait: bool) -> Kb {
        let c = |rows, cols, col_stride, row_stride, base| LayoutCfg {
            rows,
            cols,
            col_stride,
            row_stride,
            base,
            snap: true,
            orient: Orient::Rows,
        };
        Kb {
            layout: LayoutKind::Piano,
            labels: Labels::C,
            vel_pos: true,
            x_retrig: true,
            x_pitch: XPitch::Step,
            x_tune: true,
            y_retrig: true,
            y_from: YFrom::Touch,
            piano: if portrait { c(3, 7, 1, 12, 48) } else { c(2, 14, 1, 24, 48) },
            grid: if portrait { c(8, 5, 1, 5, 40) } else { c(5, 12, 1, 5, 48) },
            hex: if portrait { c(9, 4, 2, 7, 36) } else { c(6, 10, 2, 7, 43) },
        }
    }
    pub fn cfg(&self) -> &LayoutCfg {
        match self.layout {
            LayoutKind::Piano => &self.piano,
            LayoutKind::Grid => &self.grid,
            LayoutKind::Hex => &self.hex,
        }
    }
    pub fn cfg_mut(&mut self) -> &mut LayoutCfg {
        match self.layout {
            LayoutKind::Piano => &mut self.piano,
            LayoutKind::Grid => &mut self.grid,
            LayoutKind::Hex => &mut self.hex,
        }
    }

    pub fn to_json(&self) -> Value {
        let cfg = |c: &LayoutCfg| json!({ "rows": c.rows, "cols": c.cols, "colStride": c.col_stride, "rowStride": c.row_stride, "base": c.base });
        let mut piano = cfg(&self.piano);
        piano["snap"] = json!(self.piano.snap);
        let mut hex = cfg(&self.hex);
        hex["orient"] = json!(if self.hex.orient == Orient::Cols { "cols" } else { "rows" });
        json!({
            "layout": self.layout.key(),
            "labels": match self.labels { Labels::Off => "off", Labels::C => "c", Labels::All => "all" },
            "velPos": self.vel_pos,
            "xRetrig": self.x_retrig,
            "xPitch": match self.x_pitch { XPitch::Step => "step", XPitch::Round => "round", XPitch::Cont => "cont" },
            "xTune": self.x_tune,
            "yRetrig": self.y_retrig,
            "yFrom": if self.y_from == YFrom::Bottom { "bottom" } else { "touch" },
            "piano": piano,
            "grid": cfg(&self.grid),
            "hex": hex,
        })
    }

    pub fn from_json(s: Option<&Value>, portrait: bool) -> Kb {
        let mut d = Kb::default_for(portrait);
        let Some(s) = s.and_then(|s| s.as_object()) else { return d };
        let st = |k: &str| s.get(k).and_then(|v| v.as_str());
        d.layout = match st("layout") {
            Some("grid") => LayoutKind::Grid,
            Some("hex") => LayoutKind::Hex,
            Some("piano") => LayoutKind::Piano,
            _ => d.layout,
        };
        d.labels = match st("labels") {
            Some("off") => Labels::Off,
            Some("all") => Labels::All,
            Some("c") => Labels::C,
            _ => d.labels,
        };
        d.vel_pos = bool_in(s.get("velPos"), d.vel_pos);
        d.x_retrig = bool_in(s.get("xRetrig"), d.x_retrig);
        d.x_pitch = match st("xPitch") {
            Some("step") => XPitch::Step,
            Some("round") => XPitch::Round,
            Some("cont") => XPitch::Cont,
            _ if s.get("xBend") == Some(&Value::Bool(true)) => XPitch::Round,
            _ => d.x_pitch,
        };
        d.x_tune = bool_in(s.get("xTune"), d.x_tune);
        d.y_retrig = bool_in(s.get("yRetrig"), d.y_retrig);
        d.y_from = if st("yFrom") == Some("bottom") { YFrom::Bottom } else { YFrom::Touch };
        for (t, kind) in [("piano", LayoutKind::Piano), ("grid", LayoutKind::Grid), ("hex", LayoutKind::Hex)] {
            let src = s.get(t).and_then(|v| v.as_object());
            let lim = limits(kind);
            let c = match kind {
                LayoutKind::Piano => &mut d.piano,
                LayoutKind::Grid => &mut d.grid,
                LayoutKind::Hex => &mut d.hex,
            };
            let g = |k: &str| src.and_then(|o| o.get(k));
            c.rows = int_in(g("rows"), lim.rows, c.rows);
            c.cols = int_in(g("cols"), lim.cols, c.cols);
            c.col_stride = int_in(g("colStride"), COL_STRIDE, c.col_stride);
            c.row_stride = int_in(g("rowStride"), ROW_STRIDE, c.row_stride);
            c.base = int_in(g("base"), BASE, c.base);
            if kind == LayoutKind::Hex {
                match g("orient").and_then(|v| v.as_str()) {
                    Some("cols") => c.orient = Orient::Cols,
                    Some("rows") => c.orient = Orient::Rows,
                    _ => {}
                }
            }
            if kind == LayoutKind::Piano {
                c.snap = bool_in(g("snap"), true);
                if c.snap && is_black(c.base) {
                    c.base -= 1;
                }
            }
        }
        d
    }
}

fn num(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) if !s.trim().is_empty() => s.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|x| x.is_finite())
}
fn int_in(v: Option<&Value>, lim: (i32, i32), d: i32) -> i32 {
    num(v).map_or(d, |x| (x.round() as i64).clamp(lim.0 as i64, lim.1 as i64) as i32)
}
fn bool_in(v: Option<&Value>, d: bool) -> bool {
    v.and_then(|v| v.as_bool()).unwrap_or(d)
}

/* ---------------- arpeggiator ---------------- */
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Arp {
    pub on: bool,
    pub pat: usize,
    pub div: usize,
    pub oct: i32,
    pub gate: f64,
    pub swing: f64,
    pub latch: bool,
}
impl Default for Arp {
    fn default() -> Self {
        Arp {
            on: false,
            pat: 0,
            div: 3,
            oct: 1,
            gate: 0.55,
            swing: 0.5,
            latch: false,
        }
    }
}
impl Arp {
    pub fn to_json(&self) -> Value {
        json!({ "on": self.on, "pat": self.pat, "div": self.div, "oct": self.oct, "gate": self.gate, "swing": self.swing, "latch": self.latch })
    }
    pub fn from_json(s: Option<&Value>) -> Arp {
        let d = Arp::default();
        let Some(s) = s.and_then(|s| s.as_object()) else { return d };
        Arp {
            on: bool_in(s.get("on"), d.on),
            pat: int_in(s.get("pat"), (0, ARP_PATS.len() as i32 - 1), d.pat as i32) as usize,
            div: int_in(s.get("div"), (0, ARP_DIVS.len() as i32 - 1), d.div as i32) as usize,
            oct: int_in(s.get("oct"), (1, 4), d.oct),
            gate: num(s.get("gate")).map_or(d.gate, |x| x.clamp(0.05, 1.0)),
            swing: num(s.get("swing")).map_or(d.swing, |x| x.clamp(0.5, 0.75)),
            latch: bool_in(s.get("latch"), d.latch),
        }
    }
    pub fn engine_params(&self) -> crate::engine::ArpParams {
        crate::engine::ArpParams {
            on: self.on,
            pat: self.pat as u8,
            div: ARP_DIVS[self.div].0,
            oct: self.oct,
            gate: self.gate,
            swing: self.swing,
            latch: self.latch,
        }
    }
}

/* ---------------- synth ---------------- */
pub fn patch_to_json(p: &Patch) -> Value {
    let mut m = Map::new();
    for &k in P::ALL {
        m.insert(k.key().into(), json!(p[k]));
    }
    Value::Object(m)
}
pub fn patch_from_json(s: Option<&Value>) -> Patch {
    let mut out = presets::patch_for("E-Piano");
    let Some(s) = s.and_then(|s| s.as_object()) else { return out };
    for &k in P::ALL {
        let sp = spec_of(k);
        if let Some(v) = num(s.get(k.key())) {
            out[k] = if matches!(sp.kind, Kind::Int | Kind::Wave | Kind::Bool) {
                v.round().clamp(sp.min, sp.max)
            } else {
                v.clamp(sp.min, sp.max)
            };
        }
    }
    out
}

/* ---------------- song ---------------- */
#[derive(Clone, PartialEq, Debug)]
pub struct Song {
    pub bpm: i32,
    pub bars: i32,
    pub snap: usize,
    pub metro: bool,
    pub notes: Vec<Note>,
    pub example: bool,
}

/// The example: Am7 – Fmaj7 – C – G with a lead line. The lead's D5 bends up a whole tone, the B3
/// inside the last chord bends to C4 and back on its own, and slide curves brighten other notes.
pub fn example_notes() -> Vec<Note> {
    type C = Option<Vec<[f64; 2]>>;
    let n = |s: f64, d: f64, p: i32, v: f64, b: C, m: C| Note {
        id: next_note_id(),
        s,
        d,
        p,
        v,
        b,
        m,
        parts: PART_A,
    };
    let mut out = Vec::new();
    for (s, ps) in [
        (0.0, &[45, 60, 64, 67][..]),
        (4.0, &[41, 57, 60, 64][..]),
        (8.0, &[48, 55, 60, 64][..]),
        (12.0, &[43, 55, 62][..]),
    ] {
        for &p in ps {
            out.push(n(s, 4.0, p, 0.6, None, None));
        }
    }
    let c = |pts: &[[f64; 2]]| Some(pts.to_vec());
    out.push(n(12.0, 4.0, 59, 0.6, c(&[[0.0, 0.0], [1.5, 0.0], [2.0, 1.0], [3.0, 1.0], [3.5, 0.0]]), None));
    out.push(n(0.5, 1.5, 76, 0.86, None, c(&[[0.0, 0.0], [1.5, 0.8]])));
    out.push(n(2.0, 0.5, 74, 0.8, None, None));
    out.push(n(2.5, 0.5, 72, 0.78, None, None));
    out.push(n(4.0, 2.5, 74, 0.88, c(&[[0.0, 0.0], [0.75, 0.0], [1.25, 2.0]]), c(&[[0.0, 0.2], [2.5, 0.9]])));
    out.push(n(6.5, 1.5, 72, 0.8, None, None));
    out.push(n(8.0, 1.0, 79, 0.86, None, None));
    out.push(n(9.0, 1.0, 76, 0.8, None, None));
    out.push(n(10.0, 2.0, 79, 0.86, None, c(&[[0.0, 0.0], [0.5, 0.9], [1.0, 0.1], [1.5, 0.9], [2.0, 0.0]])));
    out.push(n(12.0, 0.5, 81, 0.86, None, None));
    out.push(n(12.5, 0.5, 79, 0.8, None, None));
    out.push(n(13.0, 3.0, 74, 0.86, c(&[[0.0, 0.0], [2.2, 0.0], [3.0, -2.0]]), None));
    out
}

fn sanitize_curve(c: Option<&Value>, lim: f64) -> Option<Vec<[f64; 2]>> {
    let arr = c?.as_array()?;
    let mut out: Vec<[f64; 2]> = Vec::new();
    for q in arr {
        let Some(q) = q.as_array() else { continue };
        let (Some(t), Some(v)) = (num(q.first()), num(q.get(1))) else { continue };
        out.push([t.max(0.0), v.clamp(-lim, lim)]);
        if out.len() >= 600 {
            break;
        }
    }
    out.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap_or(std::cmp::Ordering::Equal));
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}
fn sanitize_note(n: &Value) -> Option<Note> {
    let o = n.as_object()?;
    let (s, d, p) = (num(o.get("s"))?, num(o.get("d"))?, num(o.get("p"))?);
    if d <= 0.0 {
        return None;
    }
    Some(Note {
        id: next_note_id(),
        s: s.clamp(0.0, 1024.0),
        d: d.clamp(1.0 / 64.0, 256.0),
        p: p.round().clamp(0.0, 127.0) as i32,
        v: num(o.get("v")).map_or(0.8, |v| v.clamp(0.05, 1.0)),
        b: sanitize_curve(o.get("b"), 48.0),
        m: sanitize_curve(o.get("m"), 1.0),
        parts: num(o.get("parts")).map_or(PART_A, |v| (v as u8).clamp(PART_A, BOTH)),
    })
}
pub fn note_to_json(n: &Note) -> Value {
    let mut v = json!({ "id": n.id, "s": n.s, "d": n.d, "p": n.p, "v": n.v, "b": n.b, "m": n.m });
    if n.parts != PART_A {
        v["parts"] = json!(n.parts);
    }
    v
}
pub fn notes_to_json(notes: &[Note]) -> String {
    Value::Array(notes.iter().map(note_to_json).collect()).to_string()
}
/// Restores notes saved by [`notes_to_json`], keeping their ids (used by undo).
pub fn notes_from_json(s: &str) -> Vec<Note> {
    let v: Value = serde_json::from_str(s).unwrap_or(Value::Null);
    let mut out = Vec::new();
    for n in v.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        if let Some(mut note) = sanitize_note(n) {
            if let Some(id) = n.get("id").and_then(|i| i.as_u64()) {
                note.id = id;
                bump_note_seq(id);
            }
            out.push(note);
        }
    }
    out
}

impl Song {
    pub fn len(&self) -> f64 {
        self.bars as f64 * 4.0
    }
    pub fn to_json(&self) -> Value {
        json!({
            "bpm": self.bpm, "bars": self.bars, "snap": self.snap, "metro": self.metro,
            "notes": self.notes.iter().map(note_to_json).collect::<Vec<_>>(),
            "example": self.example,
        })
    }
    pub fn from_json(s: Option<&Value>, legacy_bpm: Option<&Value>) -> Song {
        let bpm = int_in(legacy_bpm, (40, 240), 120);
        let Some(s) = s.and_then(|s| s.as_object()) else {
            return Song {
                bpm,
                bars: 4,
                snap: 3,
                metro: false,
                notes: example_notes(),
                example: true,
            };
        };
        let bars = num(s.get("bars")).map(|b| b as i32).filter(|b| BARS.contains(b)).unwrap_or(4);
        Song {
            bpm: int_in(s.get("bpm"), (40, 240), bpm),
            bars,
            snap: int_in(s.get("snap"), (0, SNAPS.len() as i32 - 1), 3) as usize,
            metro: bool_in(s.get("metro"), false),
            notes: match s.get("notes").and_then(|n| n.as_array()) {
                Some(a) => a.iter().take(4000).filter_map(sanitize_note).collect(),
                None => example_notes(),
            },
            example: s.get("example") == Some(&Value::Bool(true)),
        }
    }
}

/* ---------------- piano roll ui ---------------- */
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Draw,
    Select,
    Bend,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lane {
    Vel,
    Bend,
    Mod,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RollUi {
    pub tool: Tool,
    pub lane: Lane,
    pub range: i32,
    pub lane_open: Option<bool>,
}
impl RollUi {
    pub fn to_json(&self) -> Value {
        json!({
            "tool": match self.tool { Tool::Draw => "draw", Tool::Select => "select", Tool::Bend => "bend" },
            "lane": match self.lane { Lane::Vel => "vel", Lane::Bend => "bend", Lane::Mod => "mod" },
            "range": self.range,
            "laneOpen": self.lane_open,
        })
    }
    pub fn from_json(s: Option<&Value>) -> RollUi {
        let o = s.and_then(|s| s.as_object());
        let st = |k: &str| o.and_then(|o| o.get(k)).and_then(|v| v.as_str());
        RollUi {
            tool: match st("tool") {
                Some("select") => Tool::Select,
                Some("bend") => Tool::Bend,
                _ => Tool::Draw,
            },
            lane: match st("lane") {
                Some("bend") => Lane::Bend,
                Some("mod") => Lane::Mod,
                _ => Lane::Vel,
            },
            range: if num(o.and_then(|o| o.get("range"))) == Some(12.0) { 12 } else { 2 },
            lane_open: o.and_then(|o| o.get("laneOpen")).and_then(|v| v.as_bool()),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Sound,
    Mod,
    Arp,
    Keys,
}
pub const TABS: [Tab; 4] = [Tab::Sound, Tab::Mod, Tab::Arp, Tab::Keys];
impl Tab {
    pub fn key(self) -> &'static str {
        match self {
            Tab::Sound => "sound",
            Tab::Mod => "mod",
            Tab::Arp => "arp",
            Tab::Keys => "keys",
        }
    }
}

/* ---------------- parts ---------------- */
/// One part: its patch, the preset it came from, and the other synth's preset kept for
/// switching back.
#[derive(Clone, PartialEq, Debug)]
pub struct Part {
    pub synth: Patch,
    pub preset: String,
    pub modified: bool,
    pub other_preset: String,
    pub other_modified: bool,
}

impl Part {
    /// A part reading `synth`, `preset`, `modified`, `otherPreset` and `otherModified` from `o`
    /// (part A keeps them at the top level, as before parts existed).
    fn from_json(o: Option<&Value>, default_preset: &str) -> Part {
        let g = |k: &str| o.and_then(|o| o.get(k));
        let synth = match g("synth") {
            Some(s) => patch_from_json(Some(s)),
            None => presets::patch_for(default_preset),
        };
        let wt = synth[P::Synth] >= 0.5;
        let named = |k: &str, wt: bool| {
            g(k).and_then(|p| p.as_str())
                .filter(|p| presets::preset(p).is_some_and(|pr| (pr.synth == 1) == wt))
                .unwrap_or(if wt { "Supersaw" } else { "E-Piano" })
                .to_string()
        };
        Part {
            preset: if g("synth").is_none() { default_preset.to_string() } else { named("preset", wt) },
            other_preset: named("otherPreset", !wt),
            modified: g("modified").and_then(|m| m.as_bool()).unwrap_or(false),
            other_modified: g("otherModified").and_then(|m| m.as_bool()).unwrap_or(false),
            synth,
        }
    }
    fn write(&self, m: &mut Value) {
        m["synth"] = patch_to_json(&self.synth);
        m["preset"] = json!(self.preset);
        m["modified"] = json!(self.modified);
        m["otherPreset"] = json!(self.other_preset);
        m["otherModified"] = json!(self.other_modified);
    }
}

/// How notes are shared between the parts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SplitMode {
    /// Only the part being edited plays.
    Single,
    /// Both parts play every note.
    Layer,
    /// Notes from the split note up play part B.
    Key,
    /// Rows from the split row up play part B (piano rows, grid and hex rows).
    Row,
    /// Columns from the split column rightwards play part B.
    Col,
}
pub const SPLIT_MODES: [(SplitMode, &str); 5] = [
    (SplitMode::Single, "Single"),
    (SplitMode::Layer, "Layer"),
    (SplitMode::Key, "Key"),
    (SplitMode::Row, "Row"),
    (SplitMode::Col, "Column"),
];
impl SplitMode {
    pub fn key(self) -> &'static str {
        match self {
            SplitMode::Single => "single",
            SplitMode::Layer => "layer",
            SplitMode::Key => "key",
            SplitMode::Row => "row",
            SplitMode::Col => "col",
        }
    }
}

/// The split: its mode, the first note, row and column of the upper (right) side, and whether
/// part A takes that side instead of B.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Split {
    pub mode: SplitMode,
    pub key: i32,
    pub row: i32,
    pub col: i32,
    pub swap: bool,
}
impl Default for Split {
    fn default() -> Self {
        Split {
            mode: SplitMode::Single,
            key: 60,
            row: 1,
            col: 4,
            swap: false,
        }
    }
}
pub const SPLIT_ROWS: (i32, i32) = (1, 11);
pub const SPLIT_COLS: (i32, i32) = (1, 47);
impl Split {
    /// The part mask for a note with this pitch, row and column, played while `edit` is the part
    /// being edited. Without a row or column (computer keys, the roll), those modes use `stored`.
    pub fn route(&self, edit: usize, note: i32, row: Option<i32>, col: Option<i32>, stored: u8) -> u8 {
        let side = |upper: bool| if upper != self.swap { PART_B } else { PART_A };
        match self.mode {
            SplitMode::Single => 1 << edit.min(1),
            SplitMode::Layer => BOTH,
            SplitMode::Key => side(note >= self.key),
            SplitMode::Row => row.map_or(stored, |r| side(r >= self.row)),
            SplitMode::Col => col.map_or(stored, |c| side(c >= self.col)),
        }
    }
    pub fn to_json(&self) -> Value {
        json!({ "mode": self.mode.key(), "key": self.key, "row": self.row, "col": self.col, "swap": self.swap })
    }
    pub fn from_json(s: Option<&Value>) -> Split {
        let d = Split::default();
        let o = s.and_then(|s| s.as_object());
        let g = |k: &str| o.and_then(|o| o.get(k));
        Split {
            mode: SPLIT_MODES
                .iter()
                .find(|m| g("mode").and_then(|v| v.as_str()) == Some(m.0.key()))
                .map_or(d.mode, |m| m.0),
            key: int_in(g("key"), (0, 127), d.key),
            row: int_in(g("row"), SPLIT_ROWS, d.row),
            col: int_in(g("col"), SPLIT_COLS, d.col),
            swap: bool_in(g("swap"), d.swap),
        }
    }
}

/// Everything that is saved between sessions.
pub struct Saved {
    /// Parts A and B.
    pub parts: [Part; 2],
    /// The part the controls edit.
    pub edit: usize,
    pub split: Split,
    pub kb: Kb,
    pub arp: Arp,
    pub song: Song,
    pub roll: RollUi,
    pub tab: Tab,
}

impl Saved {
    pub fn load(text: Option<&str>, portrait: bool) -> Saved {
        let v: Option<Value> = text.and_then(|t| serde_json::from_str(t).ok()).filter(|v: &Value| v.get("v") == Some(&json!(1)));
        let g = |k: &str| v.as_ref().and_then(|v| v.get(k));
        let a = Part::from_json(v.as_ref(), "E-Piano");
        let mut b = Part::from_json(g("partB"), "PWM Strings");
        // The shared settings follow part A.
        for k in GLOBAL_PARAMS {
            b.synth[k] = a.synth[k];
        }
        Saved {
            parts: [a, b],
            edit: if g("edit").and_then(|e| e.as_u64()) == Some(1) { 1 } else { 0 },
            split: Split::from_json(g("split")),
            kb: Kb::from_json(g("kb"), portrait),
            arp: Arp::from_json(g("arp")),
            song: Song::from_json(g("song"), g("arp").and_then(|a| a.get("bpm"))),
            roll: RollUi::from_json(g("roll")),
            tab: match g("tab").and_then(|t| t.as_str()) {
                Some("mod") => Tab::Mod,
                Some("arp") => Tab::Arp,
                Some("keys") => Tab::Keys,
                _ => Tab::Sound,
            },
        }
    }
    pub fn to_json(&self) -> String {
        let mut v = json!({
            "v": 1,
            "kb": self.kb.to_json(),
            "arp": self.arp.to_json(),
            "song": self.song.to_json(),
            "roll": self.roll.to_json(),
            "tab": self.tab.key(),
            "edit": self.edit,
            "split": self.split.to_json(),
            "partB": {},
        });
        self.parts[0].write(&mut v);
        self.parts[1].write(&mut v["partB"]);
        v.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_without_saved_state() {
        let s = Saved::load(None, false);
        assert_eq!(s.parts[0].preset, "E-Piano");
        assert_eq!(s.parts[1].preset, "PWM Strings");
        assert_eq!(s.parts[1].synth[P::Synth], 1.0);
        assert_eq!(s.split.mode, SplitMode::Single);
        assert!(s.song.example && !s.song.notes.is_empty());
        assert_eq!(s.kb.piano.rows, 2);
        assert_eq!(s.parts[0].synth[P::MIndex], 1.9);
    }

    #[test]
    fn round_trip_keeps_everything() {
        let mut s = Saved::load(None, true);
        s.kb.layout = LayoutKind::Hex;
        s.kb.hex.orient = Orient::Cols;
        s.arp.on = true;
        s.song.bpm = 97;
        s.song.example = false;
        s.roll.tool = Tool::Bend;
        s.tab = Tab::Keys;
        s.edit = 1;
        s.split = Split { mode: SplitMode::Col, key: 55, row: 2, col: 6, swap: true };
        s.parts[1].synth[P::W1Pos] = 0.3;
        s.parts[1].modified = true;
        s.song.notes[3].parts = PART_B;
        let t = s.to_json();
        let r = Saved::load(Some(&t), false);
        assert_eq!(r.kb, s.kb);
        assert_eq!(r.arp, s.arp);
        assert_eq!(r.song.bpm, 97);
        assert_eq!(r.song.notes.len(), s.song.notes.len());
        assert_eq!(r.song.notes[20].b, s.song.notes[20].b);
        assert_eq!(r.roll, s.roll);
        assert_eq!(r.tab, Tab::Keys);
        assert_eq!(r.edit, 1);
        assert_eq!(r.split, s.split);
        assert_eq!(r.parts, s.parts);
        assert_eq!(r.song.notes[3].parts, PART_B);
        assert_eq!(r.song.notes[4].parts, PART_A);
    }

    #[test]
    fn older_saves_become_part_a() {
        // Saved before parts existed: the patch and presets are part A's.
        let t = r#"{"v":1,"synth":{"synth":1,"w1Pos":0.4,"vol":0.5},"preset":"Acid Bass","modified":true,"otherPreset":"Bells"}"#;
        let s = Saved::load(Some(t), false);
        assert_eq!(s.parts[0].preset, "Acid Bass");
        assert!(s.parts[0].modified);
        assert_eq!(s.parts[0].synth[P::W1Pos], 0.4);
        assert_eq!(s.parts[1].preset, "PWM Strings");
        // Shared settings follow part A.
        assert_eq!(s.parts[1].synth[P::Vol], 0.5);
        assert_eq!(s.edit, 0);
    }

    #[test]
    fn split_routes_notes() {
        let mut sp = Split { mode: SplitMode::Key, key: 60, ..Default::default() };
        assert_eq!(sp.route(0, 59, None, None, PART_A), PART_A);
        assert_eq!(sp.route(0, 60, None, None, PART_A), PART_B);
        sp.swap = true;
        assert_eq!(sp.route(0, 60, None, None, PART_A), PART_A);
        sp = Split { mode: SplitMode::Row, row: 1, ..Default::default() };
        assert_eq!(sp.route(0, 60, Some(0), None, PART_A), PART_A);
        assert_eq!(sp.route(0, 60, Some(2), None, PART_A), PART_B);
        // Without a row (the roll), the note's own part.
        assert_eq!(sp.route(0, 60, None, None, PART_B), PART_B);
        sp.mode = SplitMode::Col;
        assert_eq!(sp.route(0, 60, Some(0), Some(3), PART_A), PART_A);
        assert_eq!(sp.route(0, 60, Some(0), Some(4), PART_A), PART_B);
        sp.mode = SplitMode::Single;
        assert_eq!(sp.route(1, 60, None, None, PART_A), PART_B);
        sp.mode = SplitMode::Layer;
        assert_eq!(sp.route(0, 60, None, None, PART_A), BOTH);
    }

    #[test]
    fn sanitizes_bad_values() {
        let t = r#"{"v":1,"kb":{"layout":"nope","piano":{"rows":99,"base":49}},"arp":{"gate":7,"div":"2"},
            "song":{"bpm":1000,"bars":3,"notes":[{"s":1,"d":0,"p":60},{"s":-1,"d":1,"p":300,"b":[[0,99],["x",1]]}]},"synth":{"mIndex":99}}"#;
        let s = Saved::load(Some(t), false);
        assert_eq!(s.kb.layout, LayoutKind::Piano);
        assert_eq!(s.kb.piano.rows, 6);
        assert_eq!(s.kb.piano.base, 48); // moved off the black key
        assert_eq!(s.arp.gate, 1.0);
        assert_eq!(s.arp.div, 2);
        assert_eq!(s.song.bpm, 240);
        assert_eq!(s.song.bars, 4);
        assert_eq!(s.song.notes.len(), 1);
        assert_eq!(s.song.notes[0].p, 127);
        assert_eq!(s.song.notes[0].b, Some(vec![[0.0, 48.0]]));
        assert_eq!(s.parts[0].synth[P::MIndex], 12.0);
    }

    #[test]
    fn slider_positions_round_trip() {
        for &p in P::ALL {
            let sp = spec_of(p);
            if matches!(sp.kind, Kind::Wave | Kind::Bool) {
                continue;
            }
            for pos in [0.0, 250.0, 500.0, 1000.0] {
                let pos = if sp.kind == Kind::Int { sp.min + (sp.max - sp.min) * pos / 1000.0 } else { pos };
                let pos = pos.round();
                let v = sp.from_pos(pos);
                assert!((sp.to_pos(v) - pos).abs() <= 1.0 + if sp.snap > 0.0 { 3.0 } else { 0.0 }, "{p:?} {pos} {v}");
            }
        }
    }
}
