//! The controls panel: header, LCD screen with the oscilloscope, tabs and the four pages.

use crate::app::App;
use crate::audio::SCOPE_LEN;
use crate::engine::Msg;
use crate::keyboard::{hex_field, piano_span};
use crate::platform::now;
use crate::presets::{self, P, PRESETS, SYNTH_NAMES};
use synth::wavetable::{self, TABLE_NAMES};
use crate::state::*;
use crate::theme::{self, alpha};
use crate::widgets::{self, caps, icon, Icon};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2};

const S3: f32 = 1.732_050_8;

pub fn wave_fn(i: usize, x: f64) -> f64 {
    let s = (2.0 * std::f64::consts::PI * x).sin();
    match i {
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
                (2.0 * std::f64::consts::PI * f).sin()
            } else {
                0.0
            }
        }
        _ => s,
    }
}
const SH_STEPS: [f64; 6] = [0.55, -0.35, 0.95, -0.8, 0.15, -0.55];
pub fn lfo_fn(i: usize, x: f64) -> f64 {
    if i == 4 {
        return SH_STEPS[((x * 6.0).floor() as usize).min(5)];
    }
    crate::engine::lfo_shape(i as i32, x, 0.0)
}

#[derive(Clone, Copy)]
enum Layout2 {
    Octaves,
    PianoSeq,
    Fourths,
    Thirds,
    Fifths,
    GridSeq,
    Wicki,
    Harmonic,
    Janko,
}
fn layout_presets(t: LayoutKind) -> &'static [(&'static str, Layout2)] {
    match t {
        LayoutKind::Piano => &[("Octave rows", Layout2::Octaves), ("Sequential", Layout2::PianoSeq)],
        LayoutKind::Grid => &[
            ("Fourths", Layout2::Fourths),
            ("Thirds", Layout2::Thirds),
            ("Fifths", Layout2::Fifths),
            ("Sequential", Layout2::GridSeq),
        ],
        LayoutKind::Hex => &[("Wicki–Hayden", Layout2::Wicki), ("Harmonic table", Layout2::Harmonic), ("Jankó", Layout2::Janko)],
    }
}
/// What a layout preset sets: (orient, colStride, rowStride).
fn preset_set(p: Layout2, c: &LayoutCfg) -> (Option<Orient>, Option<i32>, i32) {
    match p {
        Layout2::Octaves => (None, None, 12),
        Layout2::PianoSeq => (None, None, piano_span(c)),
        Layout2::Fourths => (None, Some(1), 5),
        Layout2::Thirds => (None, Some(1), 4),
        Layout2::Fifths => (None, Some(1), 7),
        Layout2::GridSeq => (None, Some(1), c.cols),
        Layout2::Wicki => (Some(Orient::Rows), Some(2), 7),
        Layout2::Harmonic => (Some(Orient::Cols), Some(4), 7),
        Layout2::Janko => (Some(Orient::Rows), Some(2), 1),
    }
}

pub struct ScopeState {
    pub buf: Box<[f32; SCOPE_LEN]>,
    pub gain: f32,
    pub quiet: u32,
}
impl Default for ScopeState {
    fn default() -> Self {
        ScopeState {
            buf: Box::new([0.0; SCOPE_LEN]),
            gain: 4.0,
            quiet: 0,
        }
    }
}

impl App {
    pub fn set_param(&mut self, key: P, v: f64) {
        if self.synth[key] == v {
            return;
        }
        self.synth[key] = v;
        self.params_dirty = true;
        if !matches!(key, P::Vol | P::Rev | P::Lvl) {
            self.modified = true;
        }
        self.save_soon();
    }

    pub fn apply_preset(&mut self, name: &str) {
        self.synth = {
            let mut p = self.synth;
            if let Some(pr) = presets::preset(name) {
                pr.apply_to(&mut p);
            }
            // The part's level is its place in the mix: a new sound keeps it.
            p[P::Lvl] = self.synth[P::Lvl];
            p
        };
        self.preset = name.to_string();
        self.modified = false;
        self.params_dirty = true;
        self.save_soon();
    }

    pub fn wavetable(&self) -> bool {
        self.synth[P::Synth] >= 0.5
    }

    /// Switch between the synths. Each keeps its own settings and preset name; one whose preset
    /// was never changed gets that preset afresh.
    pub fn set_synth(&mut self, wt: bool) {
        if wt == self.wavetable() {
            return;
        }
        if let Some(au) = self.audio.as_mut() {
            au.send(Msg::AllOff);
        }
        let name = std::mem::replace(&mut self.preset, self.other_preset.clone());
        self.other_preset = name;
        std::mem::swap(&mut self.modified, &mut self.other_modified);
        self.synth[P::Synth] = if wt { 1.0 } else { 0.0 };
        if !self.modified {
            let name = self.preset.clone();
            self.apply_preset(&name);
        }
        self.params_dirty = true;
        self.save_soon();
    }

    /// The header's synth name, which opens the menu to pick the synth.
    fn synth_menu(&mut self, ui: &mut Ui, at: Pos2) {
        let pal = self.pal;
        let p = ui.painter().clone();
        let (a, b) = if self.wavetable() { ("Wave", "table") } else { ("Two-Op", "FM") };
        let r1 = caps(&p, at, Align2::LEFT_CENTER, a, theme::display(13.0), pal.modc, 0.02);
        let r2 = caps(&p, pos2(r1.right() + 4.0, at.y), Align2::LEFT_CENTER, b, theme::display(13.0), pal.ink, 0.02);
        let chev = Rect::from_center_size(pos2(r2.right() + 12.0, at.y + 1.0), vec2(9.0, 5.0));
        let hit = Rect::from_min_max(pos2(r1.left() - 6.0, at.y - 18.0), pos2(chev.right() + 8.0, at.y + 18.0));
        let resp = ui.interact(hit, Id::unique("synth-menu"), Sense::click()).on_hover_text("Choose the synth");
        let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
        if resp.hovered() || open {
            p.rect_filled(hit, 6.0, alpha(pal.ink, 0.06));
        }
        p.add(Shape::line(
            vec![chev.left_top(), pos2(chev.center().x, chev.bottom()), chev.right_top()],
            Stroke::new(1.8, pal.ink2),
        ));
        let mut pick = None;
        if resp.clicked() {
            // The menu is sized on its first frame and shown on the next: make sure that comes.
            ui.ctx().request_repaint();
        }
        egui::Popup::menu(&resp)
            .gap(6.0)
            .width(250.0)
            .frame(egui::Frame::new().fill(pal.panel).stroke(Stroke::new(1.0, pal.line)).corner_radius(10.0).inner_margin(8.0))
            .show(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let items = [
                    (SYNTH_NAMES[0], "Two operators, phase modulation with feedback, OPL-style waveforms."),
                    (SYNTH_NAMES[1], "Two morphing wavetable oscillators with unison, and two filters."),
                ];
                if let Some(i) = widgets::option_list(ui, &pal, &items, self.wavetable() as usize) {
                    pick = Some(i == 1);
                    ui.close();
                }
            });
        if let Some(wt) = pick {
            self.set_synth(wt);
        }
    }

    pub fn send_arp(&mut self) {
        let a = self.arp.engine_params();
        if let Some(au) = self.audio.as_mut() {
            au.send(Msg::Arp(a));
        }
    }

    fn set_arp(&mut self, f: impl FnOnce(&mut Arp)) {
        let before = self.arp;
        f(&mut self.arp);
        if self.arp != before {
            self.send_arp();
            self.save_soon();
        }
    }

    pub fn kb_changed(&mut self) {
        self.rebuild_layout();
        self.save_soon();
    }

    fn set_cfg(&mut self, which: &str, v: i32) {
        let lim = limits(self.kb.layout);
        let piano = self.kb.layout == LayoutKind::Piano;
        let c = self.kb.cfg_mut();
        let range = match which {
            "rows" => lim.rows,
            "cols" => lim.cols,
            "colStride" => COL_STRIDE,
            "rowStride" => ROW_STRIDE,
            _ => BASE,
        };
        let mut nv = v.clamp(range.0, range.1);
        if which == "base" && piano && c.snap && is_black(nv) {
            nv -= 1;
        }
        let slot = match which {
            "rows" => &mut c.rows,
            "cols" => &mut c.cols,
            "colStride" => &mut c.col_stride,
            "rowStride" => &mut c.row_stride,
            _ => &mut c.base,
        };
        if *slot == nv {
            return;
        }
        *slot = nv;
        self.kb_changed();
    }

    fn step_base(&mut self, d: i32) {
        let c = *self.kb.cfg();
        let mut n = c.base + d;
        if self.kb.layout == LayoutKind::Piano && c.snap {
            while is_black(n) {
                n += d;
            }
        }
        self.set_cfg("base", n);
    }

    /// Changing hex orientation keeps the hexagon size and refills the keyboard area.
    fn refit_hex(&mut self, orient: Orient) {
        let (w, h) = (self.app_size.x.max(100.0), self.app_size.y.max(100.0));
        let c = &mut self.kb.hex;
        let (uw, uh) = hex_field(c.orient, c.rows, c.cols);
        let s = (w / uw).min(h / uh);
        let maxc = limits(LayoutKind::Hex).cols.1;
        let maxr = limits(LayoutKind::Hex).rows.1;
        if orient == Orient::Cols {
            c.cols = (((w / s - 2.0) / 1.5 + 1.0).round() as i32).clamp(1, maxc);
            c.rows = ((h / (S3 * s) - 0.5).round() as i32).clamp(1, maxr);
        } else {
            c.cols = ((w / (S3 * s) - 0.5).round() as i32).clamp(1, maxc);
            c.rows = (((h / s - 2.0) / 1.5 + 1.0).round() as i32).clamp(1, maxr);
        }
        c.orient = orient;
    }

    fn set_layout(&mut self, t: LayoutKind) {
        if self.kb.layout == t {
            return;
        }
        self.release_all();
        self.kb.layout = t;
        self.kb_changed();
    }

    /* ---------------- panel frame ---------------- */
    pub fn panel_ui(&mut self, ui: &mut Ui, rect: Rect, compact: bool) {
        let pal = self.pal;
        let p = ui.painter().clone();
        p.rect_filled(rect.expand(1.0), 11.0, pal.line);
        p.rect_filled(rect, 10.0, pal.panel);
        let mut y = rect.top();

        // header
        let ph = if compact { 6.0 + 40.0 + 4.0 } else { 10.0 + 40.0 + 8.0 };
        let head = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), ph));
        let by = head.top() + if compact { 6.0 } else { 10.0 };
        self.synth_menu(ui, pos2(rect.left() + 14.0, by + 20.0));
        let mut bx = rect.right() - 10.0 - 40.0;
        let mut buttons: Vec<(Icon, &str)> = vec![(Icon::Close, "close")];
        if self.fullscreen_ok {
            buttons.push((Icon::Fullscreen, "fs"));
        }
        buttons.push((Icon::Panic, "panic"));
        for (ic, what) in buttons {
            let r = Rect::from_min_size(pos2(bx, by), vec2(40.0, 40.0));
            let resp = ui.interact(r, Id::unique(("phead", what)), Sense::click());
            p.rect_filled(r, 8.0, if resp.is_pointer_button_down_on() { pal.panel3 } else { pal.panel2 });
            icon(&p, ic, Rect::from_center_size(r.center(), vec2(18.0, 18.0)), pal.ink);
            let resp = resp.on_hover_text(match what {
                "close" => "Hide controls",
                "fs" => "Full screen",
                _ => "Stop all notes",
            });
            if what == "fs" && resp.is_pointer_button_down_on() {
                self.fullscreen_pressed();
            }
            if resp.clicked() {
                match what {
                    "close" => self.panel_open = false,
                    "fs" => self.fullscreen_clicked(ui.ctx()),
                    _ => self.panic(),
                }
            }
            bx -= 46.0;
        }
        y += ph;

        // parts
        let sh = if compact { 34.0 } else { 40.0 };
        self.part_strip(ui, Rect::from_min_size(pos2(rect.left() + 10.0, y), vec2(rect.width() - 20.0, sh)));
        y += sh + if compact { 6.0 } else { 10.0 };

        // screen
        let sh = if compact { 40.0 } else { 76.0 };
        let scr = Rect::from_min_size(pos2(rect.left() + 10.0, y), vec2(rect.width() - 20.0, sh));
        self.draw_screen(&p, scr, compact);
        y += sh;

        // tabs
        let tabs = Rect::from_min_size(
            pos2(rect.left() + 10.0, y + if compact { 6.0 } else { 10.0 }),
            vec2(rect.width() - 20.0, if compact { 40.0 } else { 44.0 }),
        );
        p.rect_filled(tabs, 8.0, pal.panel2);
        let tw = (tabs.width() - 6.0 - 9.0) / 4.0;
        for (i, t) in TABS.iter().enumerate() {
            let r = Rect::from_min_size(pos2(tabs.left() + 3.0 + i as f32 * (tw + 3.0), tabs.top() + 3.0), vec2(tw, tabs.height() - 6.0));
            let resp = ui.interact(r, Id::unique(("tab", i)), Sense::click());
            let sel = self.tab == *t;
            if sel {
                p.rect_filled(r.translate(vec2(0.0, 1.0)), 6.0, alpha(Color32::BLACK, 0.12));
                p.rect_filled(r, 6.0, pal.panel);
            }
            let name = match t {
                Tab::Sound => "Sound",
                Tab::Mod => "Mod",
                Tab::Arp => "Arp",
                Tab::Keys => "Keys",
            };
            let col = if sel { pal.ink } else { pal.ink2 };
            if *t == Tab::Arp {
                let w = widgets::caps_width(ui, name, theme::ui(12.0), 0.08) + 12.0;
                let x0 = r.center().x - w / 2.0;
                caps(&p, pos2(x0, r.center().y), Align2::LEFT_CENTER, name, theme::ui(12.0), col, 0.08);
                let c = pos2(x0 + w - 3.0, r.center().y);
                let flash = now() < self.arp_flash_until;
                if self.arp.on && flash {
                    p.circle_filled(c, 7.0, alpha(pal.car, 0.35));
                }
                p.circle_filled(c, 3.0, if self.arp.on { pal.car } else { pal.led_off });
            } else {
                caps(&p, r.center(), Align2::CENTER_CENTER, name, theme::ui(12.0), col, 0.08);
            }
            if resp.clicked() && !sel {
                self.tab = *t;
                self.save_soon();
            }
        }
        y = tabs.bottom() + 4.0;

        // pages
        let body = Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), rect.bottom() - 4.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(body);
        egui::ScrollArea::vertical()
            .id_salt(("pane", self.tab.key()))
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let inner = Rect::from_min_size(ui.cursor().min + vec2(14.0, 0.0), vec2(ui.available_width() - 28.0, 0.0));
                let mut page = ui.new_child(
                    UiBuilder::new()
                        .max_rect(Rect::from_min_size(inner.min, vec2(inner.width(), f32::INFINITY)))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                page.spacing_mut().item_spacing = vec2(6.0, 6.0);
                match self.tab {
                    Tab::Sound => self.sound_page(&mut page),
                    Tab::Mod => self.mod_page(&mut page),
                    Tab::Arp => self.arp_page(&mut page),
                    Tab::Keys => self.keys_page(&mut page),
                }
                page.add_space(20.0);
                let used = page.min_rect();
                ui.allocate_space(vec2(ui.available_width(), used.height()));
            });
    }

    /// Whether part `i` sounds with the current split.
    pub fn part_sounds(&self, i: usize) -> bool {
        self.split.mode != SplitMode::Single || i == self.edit
    }

    /// Parts A and B side by side: each shows its sound, and picking one edits it. The badge is
    /// lit while the part sounds.
    fn part_strip(&mut self, ui: &mut Ui, r: Rect) {
        let pal = self.pal;
        let p = ui.painter().clone();
        p.rect_filled(r, 8.0, pal.panel2);
        let w = (r.width() - 9.0) / 2.0;
        let parts = self.parts();
        let mut pick = None;
        for (i, part) in parts.iter().enumerate() {
            let b = Rect::from_min_size(pos2(r.left() + 3.0 + i as f32 * (w + 3.0), r.top() + 3.0), vec2(w, r.height() - 6.0));
            let name = ["A", "B"][i];
            let resp = ui.interact(b, Id::unique(("part", i)), Sense::click()).on_hover_text(format!("Edit part {name}"));
            let sel = self.edit == i;
            if sel {
                p.rect_filled(b.translate(vec2(0.0, 1.0)), 6.0, alpha(Color32::BLACK, 0.12));
                p.rect_filled(b, 6.0, pal.panel);
            } else if resp.hovered() {
                p.rect_filled(b, 6.0, alpha(pal.ink, 0.05));
            }
            let col = if i == 0 { pal.glow } else { pal.part_b };
            let side = (b.height() - 10.0).min(22.0);
            let badge = Rect::from_min_size(pos2(b.left() + 6.0, b.center().y - side / 2.0), vec2(side, side));
            if self.part_sounds(i) {
                p.rect_filled(badge, 4.0, col);
                p.text(badge.center(), Align2::CENTER_CENTER, name, theme::mono(13.0), pal.on_accent);
            } else {
                p.rect_stroke(badge, 4.0, Stroke::new(1.5, alpha(col, 0.7)), StrokeKind::Inside);
                p.text(badge.center(), Align2::CENTER_CENTER, name, theme::mono(13.0), col);
            }
            let text = format!("{}{}", part.preset, if part.modified { " *" } else { "" });
            let maxw = b.right() - 6.0 - (badge.right() + 7.0);
            let ink = if sel { pal.ink } else { pal.ink2 };
            let font = theme::ui(13.0);
            let mut t = text.clone();
            let mut g = p.layout_no_wrap(t.clone(), font.clone(), ink);
            while g.size().x > maxw && t.chars().count() > 2 {
                t.pop();
                g = p.layout_no_wrap(format!("{}…", t.trim_end()), font.clone(), ink);
            }
            p.galley(pos2(badge.right() + 7.0, b.center().y - g.size().y / 2.0), g, ink);
            if resp.clicked() {
                pick = Some(i);
            }
        }
        if let Some(i) = pick {
            self.set_edit(i);
        }
    }

    /// How the parts share the keyboard, and their levels.
    fn parts_section(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let sp = self.split;
        widgets::section(
            ui,
            &pal,
            true,
            |ui| widgets::heading(ui, &pal, "Parts"),
            |ui| {
                let items: Vec<(String, bool)> = SPLIT_MODES.iter().map(|(m, name)| (name.to_string(), *m == sp.mode)).collect();
                if let Some(i) = widgets::chips(ui, &pal, &items) {
                    self.set_split(Split { mode: SPLIT_MODES[i].0, ..sp });
                }
                let (lo, hi) = if sp.swap { ("B", "A") } else { ("A", "B") };
                let explain = match sp.mode {
                    SplitMode::Single => "Only the part you are editing plays. Pick A or B above to switch.".to_string(),
                    SplitMode::Layer => "Every note plays both parts.".to_string(),
                    SplitMode::Key => {
                        let d = widgets::stepper(ui, &pal, "Split at", &note_name(sp.key), "", true);
                        if d != 0 {
                            self.set_split(Split { key: (sp.key + d).clamp(0, 127), ..sp });
                        }
                        format!("Notes below {} play {lo}; {} and above play {hi}.", note_name(sp.key), note_name(sp.key))
                    }
                    SplitMode::Row => {
                        let d = widgets::stepper(ui, &pal, "Split at row", &(sp.row + 1).to_string(), "", true);
                        if d != 0 {
                            self.set_split(Split { row: (sp.row + d).clamp(SPLIT_ROWS.0, SPLIT_ROWS.1), ..sp });
                        }
                        format!(
                            "Rows below row {} play {lo}; it and the rows above play {hi}. Rows count from the bottom; the computer keyboard’s two rows are rows 1 and 2.",
                            sp.row + 1
                        )
                    }
                    SplitMode::Col => {
                        let d = widgets::stepper(ui, &pal, "Split at column", &(sp.col + 1).to_string(), "", true);
                        if d != 0 {
                            self.set_split(Split { col: (sp.col + d).clamp(SPLIT_COLS.0, SPLIT_COLS.1), ..sp });
                        }
                        format!(
                            "Columns left of column {} play {lo}; it and the columns to its right play {hi}. On a piano, columns are white keys; a black key goes with the white key to its right.",
                            sp.col + 1
                        )
                    }
                };
                if matches!(sp.mode, SplitMode::Key | SplitMode::Row | SplitMode::Col) && widgets::toggle(ui, &pal, "Swap sides", sp.swap, true) {
                    self.set_split(Split { swap: !sp.swap, ..sp });
                }
                let spec = spec_of(P::Lvl);
                for i in 0..2 {
                    let col = if i == 0 { pal.glow } else { pal.part_b };
                    let v = self.part_patch(i)[P::Lvl];
                    let label = ["A level", "B level"][i];
                    if let Some(nv) = widgets::slider_row(ui, &pal, Id::unique(("part-lvl", i)), label, &spec, v, col, &|x| (spec.fmt)(x)) {
                        self.part_patch_mut(i)[P::Lvl] = nv;
                        self.params_dirty = true;
                        self.save_soon();
                    }
                }
                widgets::note(ui, &pal, &format!("{explain} Notes in the piano roll keep the part they were played or drawn with, unless the split decides it."));
            },
        );
    }

    fn draw_screen(&mut self, p: &egui::Painter, scr: Rect, compact: bool) {
        let pal = self.pal;
        p.rect_filled(scr, 6.0, pal.lcd);
        p.rect_filled(
            Rect::from_min_size(scr.min, vec2(scr.width(), 3.0)),
            CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 },
            alpha(Color32::BLACK, 0.15),
        );
        let sp = p.with_clip_rect(scr);
        let mid = scr.center().y;
        sp.line_segment([pos2(scr.left(), mid), pos2(scr.right(), mid)], Stroke::new(1.0, alpha(pal.lcd_dim, 0.6)));
        let peak = self.draw_scope(&sp, scr);
        if peak > 1e-4 || self.audio.as_ref().is_some_and(|a| a.voices > 0) {
            self.scope.quiet = 0;
        } else {
            self.scope.quiet = self.scope.quiet.saturating_add(1);
        }
        let font = theme::mono(12.5);
        let label = |pos: Pos2, anchor: Align2, text: &str, maxw: f32| {
            let mut t = text.to_string();
            let mut g = sp.layout_no_wrap(t.clone(), font.clone(), pal.lcd_ink);
            while g.size().x > maxw && t.chars().count() > 2 {
                t.pop();
                let tt = format!("{}…", t.trim_end());
                g = sp.layout_no_wrap(tt, font.clone(), pal.lcd_ink);
            }
            let r = anchor.anchor_size(pos, g.size() + vec2(6.0, 2.0));
            sp.rect_filled(r, 2.0, pal.lcd);
            sp.galley(r.min + vec2(3.0, 1.0), g, pal.lcd_ink);
        };
        let eng = match &self.audio {
            None => "Audio off".to_string(),
            Some(a) => {
                let st = a.state();
                format!(
                    "{:.1} kHz · {}{}",
                    a.sample_rate / 1000.0,
                    a.kind(),
                    if st == "running" {
                        String::new()
                    } else if st == "suspended" && a.idle {
                        " · idle".into()
                    } else {
                        format!(" · {st}")
                    }
                )
            }
        };
        let voices = format!("{:02}/16 voices", self.audio.as_ref().map_or(0, |a| a.voices));
        label(pos2(scr.left() + 7.0, scr.top() + 6.0), Align2::LEFT_TOP, &eng, scr.width() * 0.6);
        label(pos2(scr.right() - 7.0, scr.top() + 6.0), Align2::RIGHT_TOP, &voices, scr.width() * 0.4);
        if !compact {
            let note = match self.last_note {
                None => "--".to_string(),
                Some(n) => format!("{}  {:.2} Hz", note_name(n), self.synth[P::Tune] * 2f64.powf((n as f64 - 69.0) / 12.0)),
            };
            let patch = format!("{}{}{}", if self.arp.on { "Arp · " } else { "" }, self.preset, if self.modified { " *" } else { "" });
            label(pos2(scr.left() + 7.0, scr.bottom() - 6.0), Align2::LEFT_BOTTOM, &note, scr.width() * 0.5);
            label(pos2(scr.right() - 7.0, scr.bottom() - 6.0), Align2::RIGHT_BOTTOM, &patch, scr.width() * 0.45);
        }
    }

    /// The oscilloscope: a rising-edge triggered trace with slow automatic gain.
    fn draw_scope(&mut self, p: &egui::Painter, r: Rect) -> f32 {
        let Some(a) = &self.audio else { return 0.0 };
        a.scope_copy(&mut self.scope.buf);
        let buf = &self.scope.buf;
        let mut trig = 0;
        for i in 1..1024 {
            if buf[i - 1] < 0.0 && buf[i] >= 0.0 {
                trig = i;
                break;
            }
        }
        let peak = buf.iter().fold(0f32, |m, x| m.max(x.abs()));
        if peak <= 1e-4 {
            return peak;
        }
        self.scope.gain += (0.85 / peak.max(0.04) - self.scope.gain) * 0.15;
        let (w, h) = (r.width(), r.height());
        let span = 1000;
        let amp = (h / 2.0 - 6.0) * self.scope.gain;
        let pts: Vec<Pos2> = (0..span)
            .step_by(2)
            .map(|i| {
                pos2(
                    r.left() + (i as f32 / (span - 2) as f32) * w,
                    r.center().y - buf.get(trig + i).copied().unwrap_or(0.0) * amp,
                )
            })
            .collect();
        p.add(Shape::line(pts, Stroke::new(1.4, self.pal.lcd_ink)));
        peak
    }

    /// Whether the scope still needs frames.
    pub fn scope_live(&self) -> bool {
        self.panel_open && self.audio.is_some() && self.scope.quiet < 20
    }

    /* ---------------- pages ---------------- */
    fn param(&mut self, ui: &mut Ui, key: P, col: Color32) {
        let sp = spec_of(key);
        let v = self.synth[key];
        if let Some(nv) = widgets::slider_row(ui, &self.pal, Id::unique(("prm", key.key())), sp.label, &sp, v, col, &|x| (sp.fmt)(x)) {
            self.set_param(key, nv);
        }
    }

    fn op_heading(pal: theme::Pal, ui: &mut Ui, num: &str, title: &str, col: Color32, ratio: &str) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        let p = ui.painter();
        let b = Rect::from_min_size(r.min, vec2(22.0, 22.0));
        p.rect_filled(b, 4.0, col);
        p.text(b.center(), Align2::CENTER_CENTER, num, theme::mono(14.0), pal.on_accent);
        caps(p, pos2(b.right() + 8.0, r.center().y), Align2::LEFT_CENTER, title, theme::ui(12.0), pal.ink2, 0.12);
        p.text(pos2(r.right(), r.center().y), Align2::RIGHT_CENTER, ratio, theme::mono(14.0), pal.ink);
    }

    fn env_block(&mut self, ui: &mut Ui, op: char, col: Color32) {
        let keys = match op {
            'm' => [P::MA, P::MD, P::MS, P::MR],
            'e' => [P::EA, P::ED, P::ES, P::ER],
            'a' => [P::AA, P::AD, P::AS, P::AR],
            _ => [P::CA, P::CD, P::CS, P::CR],
        };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
        let [ka, kd, ks, kr] = keys;
        self.draw_env(ui.painter(), r, self.synth[ka], self.synth[kd], self.synth[ks], self.synth[kr], col);
        for k in [ka, kd, ks, kr] {
            self.param(ui, k, col);
        }
    }

    fn draw_env(&self, g: &egui::Painter, r: Rect, a: f64, d: f64, s: f64, rel: f64, col: Color32) {
        let pal = self.pal;
        g.rect_filled(r, 6.0, pal.panel2);
        let (w, h) = (r.width(), r.height());
        // Segment widths grow with the cube root of time so short and long stages both read.
        let wa = (a / 10.0).cbrt() as f32 + 0.02;
        let wd = (d / 10.0).cbrt() as f32 + 0.02;
        let wh = 0.3;
        let wr = (rel / 10.0).cbrt() as f32 + 0.02;
        let (pad, top, bot) = (8.0, r.top() + 8.0, r.top() + h - 8.0);
        let sx = (w - 2.0 * pad) / (wa + wd + wh + wr);
        let yy = |l: f64| bot - l as f32 * (bot - top);
        let x = |v: f32| r.left() + v;
        let mut pts = vec![pos2(x(pad), yy(0.0)), pos2(x(pad + wa * sx), yy(1.0))];
        let mut x0 = pad + wa * sx;
        for i in 1..=32 {
            let u = i as f64 / 32.0;
            pts.push(pos2(x(x0 + u as f32 * wd * sx), yy(s + (1.0 - s) * (-6.9 * u).exp())));
        }
        x0 += wd * sx;
        let ls = s + (1.0 - s) * (-6.9f64).exp();
        pts.push(pos2(x(x0 + wh * sx), yy(ls)));
        x0 += wh * sx;
        let x_off = x(x0);
        for i in 1..=32 {
            let u = i as f64 / 32.0;
            pts.push(pos2(x(x0 + u as f32 * wr * sx), yy(ls * (-6.9 * u).exp())));
        }
        g.add(Shape::dashed_line(&[pos2(x_off, top - 2.0), pos2(x_off, bot + 2.0)], Stroke::new(1.0, pal.line), 3.0, 3.0));
        // fill under the curve as vertical strips (the outline is not convex)
        let fill = alpha(col, 0.18);
        let mut mesh = egui::epaint::Mesh::default();
        for wnd in pts.windows(2) {
            let (p0, p1) = (wnd[0], wnd[1]);
            let i = mesh.vertices.len() as u32;
            mesh.colored_vertex(p0, fill);
            mesh.colored_vertex(p1, fill);
            mesh.colored_vertex(pos2(p1.x, bot), fill);
            mesh.colored_vertex(pos2(p0.x, bot), fill);
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i, i + 2, i + 3);
        }
        g.add(Shape::mesh(mesh));
        g.add(Shape::line(pts, Stroke::new(2.0, col)));
    }

    fn algo(&self, ui: &mut Ui) {
        let pal = self.pal;
        let w = ui.available_width().min(360.0);
        let s = w / 330.0;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 82.0 * s + 4.0), Sense::hover());
        let o = pos2(r.center().x - w / 2.0, r.top() + 2.0);
        let pt = |x: f32, y: f32| o + vec2(x, y) * s;
        let p = ui.painter();
        let wire = Stroke::new(1.6, pal.ink2);
        let arrow = |tip: Pos2, dir: Vec2| {
            let d = dir.normalized();
            let n = vec2(-d.y, d.x);
            let l = 7.0 * s;
            p.add(Shape::convex_polygon(
                vec![tip, tip - d * l + n * l * 0.5, tip - d * l - n * l * 0.5],
                pal.ink2,
                Stroke::NONE,
            ));
        };
        p.add(Shape::line(
            vec![pt(106.0, 46.0), pt(116.0, 46.0), pt(116.0, 10.0), pt(6.0, 10.0), pt(6.0, 46.0), pt(15.0, 46.0)],
            wire,
        ));
        arrow(pt(18.0, 46.0), vec2(1.0, 0.0));
        p.text(
            pt(61.0, 21.0),
            Align2::CENTER_CENTER,
            format!("FB {}%", (self.synth[P::MFb] * 100.0).round()),
            theme::mono(11.0 * s),
            pal.ink2,
        );
        let modr = Rect::from_min_size(pt(18.0, 32.0), vec2(88.0, 40.0) * s);
        p.rect(modr, 6.0 * s, alpha(pal.modc, 0.14), Stroke::new(1.6, pal.modc), StrokeKind::Middle);
        p.text(pt(30.0, 52.0), Align2::LEFT_CENTER, "2", theme::mono(17.0 * s), pal.modc);
        p.text(
            pt(98.0, 52.0),
            Align2::RIGHT_CENTER,
            fmt_ratio(self.synth[P::MCoarse], self.synth[P::MFine]),
            theme::mono(13.0 * s),
            pal.ink,
        );
        p.line_segment([pt(106.0, 58.0), pt(176.0, 58.0)], wire);
        arrow(pt(180.0, 58.0), vec2(1.0, 0.0));
        p.text(
            pt(142.0, 46.0),
            Align2::CENTER_CENTER,
            format!("I {:.2}", self.synth[P::MIndex]),
            theme::mono(11.0 * s),
            pal.ink2,
        );
        let car = Rect::from_min_size(pt(180.0, 32.0), vec2(88.0, 40.0) * s);
        p.rect(car, 6.0 * s, alpha(pal.car, 0.14), Stroke::new(1.6, pal.car), StrokeKind::Middle);
        p.text(pt(192.0, 52.0), Align2::LEFT_CENTER, "1", theme::mono(17.0 * s), pal.car);
        p.text(
            pt(260.0, 52.0),
            Align2::RIGHT_CENTER,
            fmt_ratio(self.synth[P::CCoarse], self.synth[P::CFine]),
            theme::mono(13.0 * s),
            pal.ink,
        );
        p.line_segment([pt(268.0, 52.0), pt(294.0, 52.0)], wire);
        arrow(pt(298.0, 52.0), vec2(1.0, 0.0));
        p.text(pt(300.0, 52.0), Align2::LEFT_CENTER, "OUT", theme::mono(11.0 * s), pal.ink2);
    }

    fn presets_section(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let wt = self.wavetable() as u8;
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Presets"),
            |ui| {
                let list: Vec<&presets::Preset> = PRESETS.iter().filter(|p| p.synth == wt).collect();
                let items: Vec<(String, bool)> = list.iter().map(|p| (p.name.to_string(), p.name == self.preset)).collect();
                if let Some(i) = widgets::chips(ui, &pal, &items) {
                    self.apply_preset(list[i].name);
                }
                widgets::note(
                    ui,
                    &pal,
                    if wt == 1 {
                        "Presets set the oscillators, filters, envelopes, the LFO and the slide routing. The arpeggiator and keyboard settings stay as they are."
                    } else {
                        "Presets set the operators, the LFO and the slide routing. The arpeggiator and keyboard settings stay as they are."
                    },
                );
            },
        );
    }

    fn osc_section(&mut self, ui: &mut Ui, n: usize) {
        let pal = self.pal;
        let (col, k) = if n == 1 {
            (pal.car, [P::W1Wave, P::W1Pos, P::W1Semi, P::W1Fine, P::W1Lvl, P::W1Uni, P::W1Det])
        } else {
            (pal.modc, [P::W2Wave, P::W2Pos, P::W2Semi, P::W2Fine, P::W2Lvl, P::W2Uni, P::W2Det])
        };
        let table = (self.synth[k[0]] as usize).min(TABLE_NAMES.len() - 1);
        let pos = self.synth[k[1]];
        let right = format!("{}{}", TABLE_NAMES[table], if self.synth[k[5]] > 1.5 { format!(" ×{}", self.synth[k[5]].round()) } else { String::new() });
        widgets::section(
            ui,
            &pal,
            false,
            |ui| Self::op_heading(pal, ui, &n.to_string(), &format!("Oscillator {n}"), col, &right),
            |ui| {
                let cap = format!("{} table · position {}%", TABLE_NAMES[table], (pos * 100.0).round());
                if let Some(i) = widgets::wave_picker(ui, &pal, TABLE_NAMES.len(), &|i, x| wavetable::shape(i, pos, x), table, col, &cap) {
                    self.set_param(k[0], i as f64);
                }
                self.param(ui, k[1], col);
                self.morph_strip(ui, table, pos, col);
                for &key in &k[2..] {
                    self.param(ui, key, col);
                }
                if n == 1 {
                    self.param(ui, P::WFm, col);
                    widgets::note(
                        ui,
                        &pal,
                        "Position morphs through the table. Voices stacks detuned copies (a “super” oscillator); detune is the outermost copies’ offset. FM from 2 lets oscillator 2 modulate this one’s phase.",
                    );
                }
            },
        );
    }

    /// The table's frames side by side, with the current position marked.
    fn morph_strip(&self, ui: &mut Ui, table: usize, pos: f64, col: Color32) {
        let pal = self.pal;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(r, 6.0, pal.panel2);
        let n = 9;
        let w = r.width() / n as f32;
        for f in 0..n {
            let fp = f as f64 / (n - 1) as f64;
            let cell = Rect::from_min_size(pos2(r.left() + f as f32 * w, r.top()), vec2(w, r.height())).shrink2(vec2(3.0, 7.0));
            let near = (fp - pos).abs() < 0.5 / (n - 1) as f64;
            let ink = if near { col } else { alpha(pal.ink2, 0.55) };
            let pts: Vec<Pos2> = (0..=32)
                .map(|j| {
                    let x = j as f64 / 32.0;
                    pos2(cell.left() + x as f32 * cell.width(), cell.center().y - wavetable::shape(table, fp, x.min(0.9999)) as f32 * cell.height() * 0.5)
                })
                .collect();
            p.add(Shape::line(pts, Stroke::new(if near { 1.8 } else { 1.2 }, ink)));
        }
        let x = r.left() + w * 0.5 + (r.width() - w) * pos as f32;
        p.line_segment([pos2(x, r.top() + 2.0), pos2(x, r.bottom() - 2.0)], Stroke::new(1.0, alpha(col, 0.6)));
    }

    fn filter_block(&mut self, ui: &mut Ui, n: usize, col: Color32) {
        let pal = self.pal;
        let k = if n == 1 {
            [P::F1Mode, P::F1Cut, P::F1Res, P::F1Env, P::F1Key]
        } else {
            [P::F2Mode, P::F2Cut, P::F2Res, P::F2Env, P::F2Key]
        };
        widgets::sub_heading(ui, &pal, &format!("Filter {n}"));
        let mode = (self.synth[k[0]] as usize).min(4);
        if let Some(i) = widgets::segmented(ui, &pal, &FILTER_MODES, Some(mode)) {
            self.set_param(k[0], i as f64);
        }
        if mode != 0 {
            for &key in &k[1..] {
                self.param(ui, key, col);
            }
        }
    }

    fn wt_sound_page(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        self.parts_section(ui);
        self.presets_section(ui);
        self.osc_section(ui, 1);
        self.osc_section(ui, 2);
        let col = pal.lfo;
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Filters"),
            |ui| {
                self.filter_block(ui, 1, col);
                self.filter_block(ui, 2, col);
                widgets::sub_heading(ui, &pal, "Routing");
                let par = self.synth[P::FRoute] >= 0.5;
                if let Some(i) = widgets::segmented(ui, &pal, &["1 then 2", "1 and 2 mixed"], Some(par as usize)) {
                    self.set_param(P::FRoute, i as f64);
                }
                widgets::note(
                    ui,
                    &pal,
                    "State-variable filters. Mod env is how far the mod envelope moves the cutoff; key track makes the cutoff follow the note.",
                );
            },
        );
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Mod envelope"),
            |ui| {
                self.env_block(ui, 'e', col);
                self.param(ui, P::EPos, col);
                widgets::note(ui, &pal, "Sweeps the filters (by their Mod env amounts) and, by Position, both oscillators’ wavetable position.");
            },
        );
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Amp envelope"),
            |ui| {
                self.env_block(ui, 'a', pal.car);
                self.param(ui, P::AVel, pal.car);
            },
        );
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Output"),
            |ui| {
                for k in [P::Vol, P::Rev, P::WSpread, P::Tune] {
                    self.param(ui, k, pal.ink2);
                }
            },
        );
    }

    fn sound_page(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        if self.wavetable() {
            self.wt_sound_page(ui);
            return;
        }
        self.parts_section(ui);
        self.presets_section(ui);
        widgets::section(ui, &pal, false, |ui| widgets::heading(ui, &pal, "Algorithm"), |ui| self.algo(ui));
        let mratio = fmt_ratio(self.synth[P::MCoarse], self.synth[P::MFine]);
        widgets::section(
            ui,
            &pal,
            false,
            |ui| Self::op_heading(pal, ui, "2", "Modulator", pal.modc, &mratio),
            |ui| {
                let w = self.synth[P::MWave] as usize;
                let cap = format!("{}{}", WAVE_NAMES[w.min(3)], if w > 0 { " (OPL-style)" } else { "" });
                if let Some(i) = widgets::wave_picker(ui, &pal, 4, &wave_fn, w, pal.modc, &cap) {
                    self.set_param(P::MWave, i as f64);
                }
                for k in [P::MCoarse, P::MFine, P::MIndex, P::MFb] {
                    self.param(ui, k, pal.modc);
                }
                self.env_block(ui, 'm', pal.modc);
                self.param(ui, P::MVel, pal.modc);
                self.param(ui, P::MKey, pal.modc);
                widgets::note(
                    ui,
                    &pal,
                    "Index is the peak phase deviation in radians. Key scale lowers it above middle C so high notes stay clean.",
                );
            },
        );
        let cratio = fmt_ratio(self.synth[P::CCoarse], self.synth[P::CFine]);
        widgets::section(
            ui,
            &pal,
            false,
            |ui| Self::op_heading(pal, ui, "1", "Carrier", pal.car, &cratio),
            |ui| {
                let w = self.synth[P::CWave] as usize;
                let cap = format!("{}{}", WAVE_NAMES[w.min(3)], if w > 0 { " (OPL-style)" } else { "" });
                if let Some(i) = widgets::wave_picker(ui, &pal, 4, &wave_fn, w, pal.car, &cap) {
                    self.set_param(P::CWave, i as f64);
                }
                self.param(ui, P::CCoarse, pal.car);
                self.param(ui, P::CFine, pal.car);
                self.env_block(ui, 'c', pal.car);
                self.param(ui, P::CVel, pal.car);
            },
        );
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Output"),
            |ui| {
                for k in [P::Vol, P::Rev, P::Tune] {
                    self.param(ui, k, pal.ink2);
                }
            },
        );
    }

    fn mod_page(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let col = pal.lfo;
        widgets::section(
            ui,
            &pal,
            true,
            |ui| widgets::heading(ui, &pal, "LFO"),
            |ui| {
                let w = (self.synth[P::LWave] as usize).min(4);
                if let Some(i) = widgets::wave_picker(ui, &pal, 5, &lfo_fn, w, col, LFO_NAMES[w]) {
                    self.set_param(P::LWave, i as f64);
                }
                self.param(ui, P::LRate, col);
                self.param(ui, P::LDelay, col);
                let on = self.synth[P::LSync] != 0.0;
                if widgets::toggle(ui, &pal, "Restart with each note", on, true) {
                    self.set_param(P::LSync, if on { 0.0 } else { 1.0 });
                }
                widgets::sub_heading(ui, &pal, "Always on");
                let wt = self.wavetable();
                let keys: &[P] = if wt { &[P::LPitch, P::LCut, P::LPos, P::LAmp] } else { &[P::LPitch, P::LIndex, P::LAmp] };
                for &k in keys {
                    self.param(ui, k, col);
                }
                widgets::note(
                    ui,
                    &pal,
                    if wt {
                        "Vibrato is in cents. Cutoff wobbles both filters (in octaves), position sweeps the wavetables, and tremolo dips the level. Delay fades the LFO in after each note starts."
                    } else {
                        "Vibrato is in cents. Index wobbles the modulation depth for a moving timbre, and tremolo dips the level. Delay fades the LFO in after each note starts."
                    },
                );
            },
        );
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Slide up and down"),
            |ui| {
                // meter
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
                let p = ui.painter();
                caps(p, pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Slide now", theme::ui(11.5), pal.ink2, 0.07);
                let m = Rect::from_min_max(pos2(r.left() + 86.0, r.center().y - 6.0), pos2(r.right() - 80.0, r.center().y + 6.0));
                p.rect_filled(m, 6.0, pal.panel3);
                let e = self.meter as f32;
                let x = m.center().x + e * m.width() / 2.0;
                let (a, b) = (x.min(m.center().x), x.max(m.center().x));
                p.with_clip_rect(m).rect_filled(Rect::from_min_max(pos2(a, m.top()), pos2(b, m.bottom())), 0.0, col);
                p.rect_filled(Rect::from_center_size(m.center(), vec2(2.0, 12.0)), 0.0, alpha(pal.ink2, 0.6));
                let txt = format!(
                    "{}{:.2}",
                    if e > 0.004 {
                        "+"
                    } else if e < -0.004 {
                        "−"
                    } else {
                        ""
                    },
                    e.abs()
                );
                p.text(pos2(r.right(), r.center().y), Align2::RIGHT_CENTER, txt, theme::mono(13.5), pal.ink);
                widgets::note(
                    ui,
                    &pal,
                    "Each finger’s vertical slide is its own mod wheel. These set how far each destination moves at full slide; vibrato uses the LFO’s shape and rate.",
                );
                let keys = if self.wavetable() {
                    [P::SCut, P::SVib, P::SPitch, P::SPos, P::SAmp, P::SRate]
                } else {
                    [P::SIndex, P::SVib, P::SPitch, P::SFb, P::SAmp, P::SRate]
                };
                for k in keys {
                    self.param(ui, k, col);
                }
                widgets::note(
                    ui,
                    &pal,
                    "How far you slide, and where the slide starts from, are set on the Keys page under Touch. In the piano roll, the Mod lane draws this slide for each note.",
                );
            },
        );
    }

    fn arp_page(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let col = pal.car;
        widgets::section(
            ui,
            &pal,
            true,
            |ui| widgets::heading(ui, &pal, "Arpeggiator"),
            |ui| {
                if widgets::toggle(ui, &pal, "Arpeggiate held keys", self.arp.on, true) {
                    self.set_arp(|a| a.on = !a.on);
                }
                widgets::note(
                    ui,
                    &pal,
                    "Hold keys and they play one at a time in tempo, in the order of the pattern. Sliding a held finger up or down still shapes the sound.",
                );
            },
        );
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Pattern"),
            |ui| {
                let items: Vec<(String, bool)> = ARP_PATS.iter().enumerate().map(|(i, n)| (n.to_string(), i == self.arp.pat)).collect();
                if let Some(i) = widgets::chips(ui, &pal, &items) {
                    self.set_arp(|a| a.pat = i);
                }
            },
        );
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Timing"),
            |ui| {
                let sp = widgets::plain_spec(Kind::Int, 40.0, 240.0);
                if let Some(v) = widgets::slider_row(ui, &pal, Id::unique("arpBpm"), "Tempo", &sp, self.song.bpm as f64, col, &|v| format!("{} BPM", v.round())) {
                    self.set_tempo(v);
                }
                let div = ARP_DIVS[self.arp.div];
                let sub = format!("{} ms per step · shared tempo with the piano roll", (60000.0 / self.song.bpm as f64 / div.0).round());
                let d = widgets::stepper(ui, &pal, "Step length", div.1, &sub, true);
                if d != 0 {
                    self.set_arp(|a| a.div = (a.div as i32 + d).clamp(0, ARP_DIVS.len() as i32 - 1) as usize);
                }
                let sp = widgets::plain_spec(Kind::Lin, 0.5, 0.75);
                if let Some(v) = widgets::slider_row(ui, &pal, Id::unique("arpSwing"), "Swing", &sp, self.arp.swing, col, &|v| {
                    format!("{}%", (v * 100.0).round())
                }) {
                    self.set_arp(|a| a.swing = v);
                }
                let sp = widgets::plain_spec(Kind::Lin, 0.05, 1.0);
                if let Some(v) = widgets::slider_row(ui, &pal, Id::unique("arpGate"), "Gate", &sp, self.arp.gate, col, &|v| format!("{}%", (v * 100.0).round())) {
                    self.set_arp(|a| a.gate = v);
                }
                widgets::note(ui, &pal, "Swing at 50% is straight; 66% gives a triplet shuffle. Gate is how long each step sounds.");
            },
        );
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Range and hold"),
            |ui| {
                let oct = self.arp.oct;
                let sub = if oct > 1 {
                    format!("Repeats the held notes {} octave{} up", oct - 1, if oct > 2 { "s" } else { "" })
                } else {
                    "Held notes only".into()
                };
                let d = widgets::stepper(ui, &pal, "Octaves", &oct.to_string(), &sub, true);
                if d != 0 {
                    self.set_arp(|a| a.oct = (a.oct + d).clamp(1, 4));
                }
                if widgets::toggle(ui, &pal, "Latch", self.arp.latch, true) {
                    self.set_arp(|a| a.latch = !a.latch);
                }
                widgets::note(ui, &pal, "With latch on, the notes keep playing after you let go. Touching new keys starts a new chord.");
            },
        );
    }

    fn keys_page(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let t = self.kb.layout;
        let piano = t == LayoutKind::Piano;
        widgets::section(
            ui,
            &pal,
            true,
            |ui| widgets::heading(ui, &pal, "Layout"),
            |ui| {
                let sel = [LayoutKind::Piano, LayoutKind::Grid, LayoutKind::Hex].iter().position(|k| *k == t);
                if let Some(i) = widgets::segmented(ui, &pal, &["Piano", "Grid", "Hex"], sel) {
                    self.set_layout([LayoutKind::Piano, LayoutKind::Grid, LayoutKind::Hex][i]);
                }
                let c = *self.kb.cfg();
                let ps = layout_presets(self.kb.layout);
                let items: Vec<(String, bool)> = ps
                    .iter()
                    .map(|(name, p)| {
                        let (o, cs, rs) = preset_set(*p, &c);
                        let on = o.is_none_or(|o| o == c.orient) && cs.is_none_or(|cs| cs == c.col_stride) && rs == c.row_stride;
                        (name.to_string(), on)
                    })
                    .collect();
                if let Some(i) = widgets::chips(ui, &pal, &items) {
                    let (o, cs, rs) = preset_set(ps[i].1, &c);
                    if let Some(o) = o {
                        if o != self.kb.hex.orient {
                            self.refit_hex(o);
                        }
                    }
                    let c = self.kb.cfg_mut();
                    if let Some(cs) = cs {
                        c.col_stride = cs;
                    }
                    c.row_stride = rs;
                    self.kb_changed();
                }
            },
        );
        let c = *self.kb.cfg();
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Size"),
            |ui| {
                let d = widgets::stepper(ui, &pal, "Rows", &c.rows.to_string(), "", true);
                if d != 0 {
                    self.set_cfg("rows", c.rows + d);
                }
                let d = widgets::stepper(ui, &pal, if piano { "White keys" } else { "Columns" }, &c.cols.to_string(), "", true);
                if d != 0 {
                    self.set_cfg("cols", c.cols + d);
                }
            },
        );
        let c = *self.kb.cfg();
        let (dcol, drow, ddiag) = match (t, c.orient) {
            (LayoutKind::Grid, _) => ("→", "↑", ""),
            (LayoutKind::Hex, Orient::Rows) => ("→", "↗", "↖"),
            (LayoutKind::Hex, Orient::Cols) => ("↗", "↑", "↖"),
            _ => ("", "↑", ""),
        };
        let stride_text = |dir: &str, n: i32| format!("{} {} st · {}", dir, signed(n), iv_name(n));
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Strides"),
            |ui| {
                if t == LayoutKind::Hex {
                    let sel = if c.orient == Orient::Rows { 0 } else { 1 };
                    if let Some(i) = widgets::segmented(ui, &pal, &["Hex rows", "Hex columns"], Some(sel)) {
                        let o = if i == 0 { Orient::Rows } else { Orient::Cols };
                        if o != self.kb.hex.orient {
                            self.refit_hex(o);
                            self.kb_changed();
                        }
                    }
                }
                let c = *self.kb.cfg();
                let d = widgets::stepper(
                    ui,
                    &pal,
                    "Column stride",
                    &if piano { "—".to_string() } else { signed(c.col_stride) },
                    &if piano {
                        "Piano rows are chromatic".to_string()
                    } else {
                        stride_text(dcol, c.col_stride)
                    },
                    !piano,
                );
                if d != 0 {
                    self.set_cfg("colStride", c.col_stride + d);
                }
                let c = *self.kb.cfg();
                let d = widgets::stepper(ui, &pal, "Row stride", &signed(c.row_stride), &stride_text(drow, c.row_stride), true);
                if d != 0 {
                    self.set_cfg("rowStride", c.row_stride + d);
                }
                let c = *self.kb.cfg();
                if piano {
                    if widgets::toggle(ui, &pal, "Rows start on white keys", c.snap, true) {
                        let p = &mut self.kb.piano;
                        p.snap = !p.snap;
                        if p.snap && is_black(p.base) {
                            p.base -= 1;
                        }
                        self.kb_changed();
                    }
                    let c = self.kb.piano;
                    widgets::note(
                        ui,
                        &pal,
                        &format!(
                            "Each row starts {} semitones above the one below it{} A row of {} white keys spans {} semitones.",
                            c.row_stride,
                            if c.snap {
                                ", moved down to a white key when it would land on a black key.".to_string()
                            } else {
                                format!(", black keys included, so every row is exactly {} semitones apart.", c.row_stride)
                            },
                            c.cols,
                            piano_span(&c)
                        ),
                    );
                } else {
                    self.nmap(ui);
                    if t == LayoutKind::Grid {
                        widgets::note(
                            ui,
                            &pal,
                            "Each pad is the lowest note plus column × column stride plus row × row stride. Rows read upward from the bottom.",
                        );
                    } else {
                        widgets::note(
                            ui,
                            &pal,
                            &format!(
                                "The third neighbour follows from the other two: {}. Every key has the same six neighbours, so a chord shape plays the same anywhere.",
                                stride_text(ddiag, c.row_stride - c.col_stride)
                            ),
                        );
                    }
                }
            },
        );
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Range"),
            |ui| {
                let c = *self.kb.cfg();
                let d = widgets::stepper(ui, &pal, "Lowest note", &note_name(c.base), "", true);
                if d != 0 {
                    self.step_base(d);
                }
                let c = *self.kb.cfg();
                let d = widgets::stepper(ui, &pal, "Octave", &(c.base.div_euclid(12) - 1).to_string(), "", true);
                if d != 0 {
                    self.set_cfg("base", c.base + 12 * d);
                }
                let notes: Vec<i32> = self.layout.keys.iter().filter(|k| !k.off).map(|k| k.note).collect();
                let txt = if notes.is_empty() {
                    "Every key is outside the MIDI range. Raise the lowest note.".to_string()
                } else {
                    let lo = *notes.iter().min().unwrap();
                    let hi = *notes.iter().max().unwrap();
                    let mut distinct = notes.clone();
                    distinct.sort();
                    distinct.dedup();
                    format!(
                        "Range {} to {} · {} keys, {} distinct pitches.",
                        note_name(lo),
                        note_name(hi),
                        self.layout.keys.len(),
                        distinct.len()
                    )
                };
                widgets::note(ui, &pal, &txt);
            },
        );
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Note names"),
            |ui| {
                let sel = match self.kb.labels {
                    Labels::Off => 0,
                    Labels::C => 1,
                    Labels::All => 2,
                };
                if let Some(i) = widgets::segmented(ui, &pal, &["Off", "C only", "All"], Some(sel)) {
                    self.kb.labels = [Labels::Off, Labels::C, Labels::All][i];
                    self.save_soon();
                }
            },
        );
        widgets::section(
            ui,
            &pal,
            false,
            |ui| widgets::heading(ui, &pal, "Touch"),
            |ui| {
                if widgets::toggle(ui, &pal, "Key position sets velocity", self.kb.vel_pos, true) {
                    self.kb.vel_pos = !self.kb.vel_pos;
                    self.save_soon();
                }
                widgets::sub_heading(ui, &pal, "Sliding sideways");
                let sel = match self.kb.x_pitch {
                    XPitch::Step => 0,
                    XPitch::Round => 1,
                    XPitch::Cont => 2,
                };
                if let Some(i) = widgets::option_list(
                    ui,
                    &pal,
                    &[
                        ("Steps", "The pitch jumps to each key you cross."),
                        ("Rounded glide", "Bends between keys and settles on each key’s pitch across the middle half of the key."),
                        (
                            "Continuous glide",
                            "Pitch follows your finger exactly, like a fretless string. Rocking your finger gives vibrato.",
                        ),
                    ],
                    sel,
                ) {
                    self.kb.x_pitch = [XPitch::Step, XPitch::Round, XPitch::Cont][i];
                    self.save_soon();
                }
                let (a, b) = widgets::pair(
                    ui,
                    &pal,
                    ("Retrigger each key", self.kb.x_retrig, true),
                    ("Start notes in tune", self.kb.x_tune, self.kb.x_pitch != XPitch::Step),
                );
                if a {
                    self.kb.x_retrig = !self.kb.x_retrig;
                    self.save_soon();
                }
                if b {
                    self.kb.x_tune = !self.kb.x_tune;
                    self.save_soon();
                }
                widgets::sub_heading(ui, &pal, "Sliding up and down");
                if widgets::toggle(ui, &pal, "Retrigger each row", self.kb.y_retrig, true) {
                    self.kb.y_retrig = !self.kb.y_retrig;
                    self.save_soon();
                }
                let sel = if self.kb.y_from == YFrom::Touch { 0 } else { 1 };
                if let Some(i) = widgets::segmented(ui, &pal, &["From touch", "From bottom"], Some(sel)) {
                    self.kb.y_from = if i == 0 { YFrom::Touch } else { YFrom::Bottom };
                    self.save_soon();
                }
                widgets::note(ui, &pal, &self.touch_text());
            },
        );
    }

    fn touch_text(&self) -> String {
        let kb = &self.kb;
        let side = if kb.x_pitch == XPitch::Step {
            if kb.x_retrig {
                "Sideways, each key you cross plays a new note.".to_string()
            } else {
                "Sideways, the pitch steps to each key you cross without restarting the note.".to_string()
            }
        } else {
            format!(
                "{}{}",
                if kb.x_retrig {
                    "Sideways, the pitch glides and the note restarts at each key it reaches."
                } else {
                    "Sideways, the pitch glides without restarting the note."
                },
                if kb.x_tune {
                    " Each note starts on its key’s pitch wherever you touch, then follows your finger once you move about a key’s width."
                } else {
                    " Each note starts at the pitch under your finger, so an off-centre touch starts slightly sharp or flat."
                }
            )
        };
        let up = if kb.y_retrig {
            "Moving onto another row plays a new note, so the slide spans one key."
        } else {
            "Each finger stays on the row it started in, so the slide spans the whole keyboard height."
        };
        let from = if kb.y_from == YFrom::Touch {
            "The slide reads zero where you touch; up is positive."
        } else if kb.y_retrig {
            "The slide reads 0 at the bottom of a key and 1 at its top."
        } else {
            "The slide reads 0 at the bottom of the keyboard and 1 at the top."
        };
        format!("{side} {up} {from} The Mod page sets what the slide changes.")
    }

    /// The intervals to a key's neighbours.
    fn nmap(&self, ui: &mut Ui) {
        let pal = self.pal;
        let c = *self.kb.cfg();
        struct Cell {
            x: f32,
            y: f32,
            v: i32,
            root: bool,
        }
        let cell = |x: f32, y: f32, v: i32| Cell { x, y, v, root: false };
        let mut cells = Vec::new();
        let (shape, vb) = if self.kb.layout == LayoutKind::Grid {
            for dy in [1, 0, -1] {
                for dx in [-1, 0, 1] {
                    cells.push(Cell {
                        x: dx as f32 * 66.0,
                        y: -dy as f32 * 48.0,
                        v: dx * c.col_stride + dy * c.row_stride,
                        root: dx == 0 && dy == 0,
                    });
                }
            }
            (0, vec2(200.0, 144.0))
        } else if c.orient != Orient::Cols {
            let (r, w) = (32.0, S3 * 32.0);
            cells.push(Cell { x: 0.0, y: 0.0, v: 0, root: true });
            cells.push(cell(w, 0.0, c.col_stride));
            cells.push(cell(-w, 0.0, -c.col_stride));
            cells.push(cell(w / 2.0, -1.5 * r, c.row_stride));
            cells.push(cell(-w / 2.0, -1.5 * r, c.row_stride - c.col_stride));
            cells.push(cell(-w / 2.0, 1.5 * r, -c.row_stride));
            cells.push(cell(w / 2.0, 1.5 * r, c.col_stride - c.row_stride));
            (1, vec2(176.0, 164.0))
        } else {
            let (r, h) = (32.0, S3 * 32.0);
            cells.push(Cell { x: 0.0, y: 0.0, v: 0, root: true });
            cells.push(cell(0.0, -h, c.row_stride));
            cells.push(cell(0.0, h, -c.row_stride));
            cells.push(cell(1.5 * r, -h / 2.0, c.col_stride));
            cells.push(cell(-1.5 * r, h / 2.0, -c.col_stride));
            cells.push(cell(-1.5 * r, -h / 2.0, c.row_stride - c.col_stride));
            cells.push(cell(1.5 * r, h / 2.0, c.col_stride - c.row_stride));
            (2, vec2(164.0, 176.0))
        };
        let w = ui.available_width().min(230.0);
        let s = w / vb.x;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), vb.y * s + 8.0), Sense::hover());
        let o = pos2(r.center().x, r.top() + 6.0 + vb.y * s / 2.0);
        let p = ui.painter();
        for cl in &cells {
            let ctr = o + vec2(cl.x, cl.y) * s;
            let (fill, stroke) = if cl.root { (alpha(pal.car, 0.18), pal.car) } else { (pal.panel2, pal.line) };
            if shape == 0 {
                p.rect(
                    Rect::from_center_size(ctr, vec2(60.0, 42.0) * s),
                    6.0 * s,
                    fill,
                    Stroke::new(1.0, stroke),
                    StrokeKind::Middle,
                );
            } else {
                let a0 = if shape == 1 { std::f32::consts::PI / 6.0 } else { 0.0 };
                let pts: Vec<Pos2> = (0..6)
                    .map(|i| {
                        let a = a0 + i as f32 * std::f32::consts::PI / 3.0;
                        ctr + vec2(a.cos(), a.sin()) * 30.0 * s
                    })
                    .collect();
                p.add(Shape::convex_polygon(pts, fill, Stroke::new(1.0, stroke)));
            }
            let label = if cl.root { NAMES[pc_of(c.base)].to_string() } else { signed(cl.v) };
            p.text(
                ctr + vec2(0.0, if cl.root { 0.0 } else { -4.0 } * s),
                Align2::CENTER_CENTER,
                label,
                theme::mono(13.0 * s.max(0.8)),
                pal.ink,
            );
            if !cl.root {
                p.text(ctr + vec2(0.0, 9.0 * s), Align2::CENTER_CENTER, iv_name(cl.v), theme::mono(9.5 * s.max(0.8)), pal.ink2);
            }
        }
    }
}
