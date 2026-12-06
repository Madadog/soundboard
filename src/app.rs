//! The app shell: window layout, input routing, the start gate, floating buttons, toasts,
//! engine events, idle sleep and saving.

use crate::audio::Audio;
use crate::engine::{Ev, Msg, NoteId};
use crate::keyboard::{qwerty, Finger, Layout, PtrId, Vis};
use crate::panel::ScopeState;
use crate::platform::{self, now};
use crate::presets::Patch;
use crate::roll::{RollState, View};
use crate::state::*;
use crate::theme::{self, alpha, Pal};
use crate::widgets::{self, icon, Icon};
use egui::{pos2, vec2, Align2, Color32, Event, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use std::collections::HashMap;

const IDLE_SECS: f64 = 30.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Bed,
    Roll,
}

pub struct App {
    pub pal: Pal,
    /// The part being edited (`edit`): its patch, preset and the other synth's preset. The other
    /// part waits in `other_part`; [`App::set_edit`] swaps them.
    pub synth: Patch,
    pub preset: String,
    pub modified: bool,
    pub other_preset: String,
    pub other_modified: bool,
    pub other_part: Part,
    /// 0 for part A, 1 for part B.
    pub edit: usize,
    pub split: Split,
    pub kb: Kb,
    pub arp: Arp,
    pub song: Song,
    pub roll_ui: RollUi,
    pub tab: Tab,

    pub audio: Option<Audio>,
    audio_err: Option<String>,
    /// Desktop audio starts by itself on the first frame; the start card only shows if it fails.
    tried_audio: bool,

    pub layout: Layout,
    pub layout_id: u64,
    /// The keyboard area, in screen points.
    pub bed: Rect,
    pub stage: Rect,
    pub app_size: Vec2,
    pub vis: HashMap<NoteId, Vis>,
    pub ptrs: HashMap<PtrId, Finger>,
    pub vid_seq: NoteId,
    pub qdown: HashMap<egui::Key, NoteId>,

    pub panel_open: bool,
    pub last_note: Option<i32>,
    pub meter: f64,
    pub params_dirty: bool,
    pub fullscreen_ok: bool,
    pub arp_flash_until: f64,
    pub scope: ScopeState,
    pub roll: RollState,
    pub ui_focus: bool,

    toast: Option<(String, f64)>,
    save_at: Option<f64>,
    last_active: f64,
    touch_until: f64,
    routes: HashMap<PtrId, Target>,
    hit_ui: Vec<Rect>,
    #[cfg(not(target_arch = "wasm32"))]
    fullscreen: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> App {
        theme::install_fonts(&cc.egui_ctx);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        cc.egui_ctx.all_styles_mut(|s| {
            s.interaction.selectable_labels = false;
            s.interaction.tooltip_delay = 0.6;
        });
        let saved_text = cc.storage.and_then(|s| s.get_string(STORAGE_KEY));
        let portrait = platform::portrait();
        let s = Saved::load(saved_text.as_deref(), portrait);
        let kb = s.kb.clone();
        let [a, b] = s.parts.clone();
        let (cur, other) = if s.edit == 1 { (b, a) } else { (a, b) };
        let layout = Layout::build(&kb, 100.0, 100.0, 1);
        let dark = cc.egui_ctx.theme() == egui::Theme::Dark;
        App {
            pal: if dark { theme::DARK } else { theme::LIGHT },
            synth: cur.synth,
            preset: cur.preset,
            modified: cur.modified,
            other_preset: cur.other_preset,
            other_modified: cur.other_modified,
            other_part: other,
            edit: s.edit,
            split: s.split,
            kb,
            arp: s.arp,
            song: s.song,
            roll_ui: s.roll,
            tab: s.tab,
            audio: None,
            audio_err: None,
            tried_audio: false,
            layout,
            layout_id: 1,
            bed: Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0)),
            stage: Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0)),
            app_size: vec2(100.0, 100.0),
            vis: HashMap::new(),
            ptrs: HashMap::new(),
            vid_seq: 0,
            qdown: HashMap::new(),
            panel_open: false,
            last_note: None,
            meter: 0.0,
            params_dirty: false,
            #[cfg(target_arch = "wasm32")]
            fullscreen_ok: platform::fullscreen_available(),
            // The Android app always runs full screen.
            #[cfg(target_os = "android")]
            fullscreen_ok: false,
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            fullscreen_ok: true,
            arp_flash_until: 0.0,
            scope: ScopeState::default(),
            roll: RollState::default(),
            ui_focus: false,
            toast: None,
            save_at: None,
            last_active: 0.0,
            touch_until: 0.0,
            routes: HashMap::new(),
            hit_ui: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            fullscreen: false,
        }
    }

    fn saved(&self) -> Saved {
        Saved {
            parts: self.parts(),
            edit: self.edit,
            split: self.split,
            kb: self.kb.clone(),
            arp: self.arp,
            song: self.song.clone(),
            roll: self.roll_ui,
            tab: self.tab,
        }
    }

    /// The part being edited, as stored.
    fn cur_part(&self) -> Part {
        Part {
            synth: self.synth,
            preset: self.preset.clone(),
            modified: self.modified,
            other_preset: self.other_preset.clone(),
            other_modified: self.other_modified,
        }
    }

    /// Parts A and B.
    pub fn parts(&self) -> [Part; 2] {
        let (cur, other) = (self.cur_part(), self.other_part.clone());
        if self.edit == 1 {
            [other, cur]
        } else {
            [cur, other]
        }
    }

    /// A part's patch, whichever is being edited.
    pub fn part_patch(&self, part: usize) -> &Patch {
        if part == self.edit {
            &self.synth
        } else {
            &self.other_part.synth
        }
    }
    pub fn part_patch_mut(&mut self, part: usize) -> &mut Patch {
        if part == self.edit {
            &mut self.synth
        } else {
            &mut self.other_part.synth
        }
    }

    /// Edit the other part: the controls then show and change it.
    pub fn set_edit(&mut self, part: usize) {
        let part = part.min(1);
        if part == self.edit {
            return;
        }
        let cur = self.cur_part();
        let next = std::mem::replace(&mut self.other_part, cur);
        self.synth = next.synth;
        self.preset = next.preset;
        self.modified = next.modified;
        self.other_preset = next.other_preset;
        self.other_modified = next.other_modified;
        self.edit = part;
        // In Single mode the edited part is the one that plays.
        if self.split.mode == SplitMode::Single {
            self.send_seq_now();
        }
        self.save_soon();
    }

    /// Change the split, re-sending the pattern's parts.
    pub fn set_split(&mut self, split: Split) {
        if split != self.split {
            self.split = split;
            self.send_seq_now();
            self.save_soon();
        }
    }

    /// Which parts play a note with this pitch, keyboard row and column.
    pub fn route(&self, note: i32, row: Option<i32>, col: Option<i32>) -> u8 {
        self.split.route(self.edit, note, row, col, 1 << self.edit)
    }

    /// Send both parts' patches, after copying the shared settings across.
    fn send_patches(&mut self) {
        for k in GLOBAL_PARAMS {
            self.other_part.synth[k] = self.synth[k];
        }
        let (e, o) = (self.edit as u8, 1 - self.edit as u8);
        let (cur, other) = (self.synth, self.other_part.synth);
        if let Some(a) = self.audio.as_mut() {
            a.send(Msg::Patch(e, cur));
            a.send(Msg::Patch(o, other));
        }
    }

    pub fn save_soon(&mut self) {
        if self.save_at.is_none() {
            self.save_at = Some(now() + 0.35);
        }
    }

    pub fn toast(&mut self, msg: &str) {
        let secs = (2.6f64).max(msg.chars().count() as f64 * 0.055);
        self.toast = Some((msg.to_string(), now() + secs));
    }

    /// Something happened: push the idle sleep back and wake the audio if it was asleep.
    pub fn mark_active(&mut self) {
        self.last_active = now();
        if let Some(a) = self.audio.as_mut() {
            if a.idle || !a.running() {
                a.resume();
            }
        }
    }

    /// After a quiet spell (nothing sounding, no transport, no keys down) the audio stops so
    /// the hardware and the reverb tail stop costing power; the next touch or key wakes it.
    fn sleep_if_idle(&mut self, t: f64) {
        let busy = self.roll.playing || !self.ptrs.is_empty() || !self.qdown.is_empty();
        let Some(a) = self.audio.as_mut() else { return };
        if !a.running() || t - self.last_active < IDLE_SECS {
            return;
        }
        if a.voices > 0 || busy {
            self.last_active = t;
            return;
        }
        a.suspend();
    }

    fn start_audio(&mut self, ctx: &egui::Context) {
        match Audio::start(ctx.clone()) {
            Ok(mut a) => {
                a.send(Msg::Tempo(self.song.bpm as f64));
                a.send(Msg::Metro(self.song.metro));
                self.audio = Some(a);
                self.send_patches();
                self.send_arp();
                self.send_seq_now();
                self.audio_err = None;
                self.mark_active();
            }
            Err(e) => self.audio_err = Some(e),
        }
    }

    pub fn panic(&mut self) {
        if self.roll.playing {
            self.stop_transport();
        }
        for s in self.ptrs.values_mut() {
            s.vid = 0;
        }
        self.qdown.clear();
        self.vis.clear();
        if let Some(a) = self.audio.as_mut() {
            a.send(Msg::Kill);
        }
        self.meter = 0.0;
        self.toast("All notes stopped");
    }

    /// Full screen has to be requested inside the press on the web, so it is armed on the way
    /// down and happens as the button is released.
    pub fn fullscreen_pressed(&mut self) {
        #[cfg(target_arch = "wasm32")]
        platform::request_fullscreen_toggle();
    }
    pub fn fullscreen_clicked(&mut self, ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.fullscreen = !ctx.input(|i| i.viewport().fullscreen.unwrap_or(self.fullscreen));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        #[cfg(target_arch = "wasm32")]
        let _ = ctx;
    }

    fn on_engine(&mut self, ev: Ev) {
        match ev {
            Ev::NoteStart { id, n, nid, parts } => {
                self.mark_active();
                self.vis.insert(
                    id,
                    Vis {
                        note: n,
                        parts,
                        key: -1,
                        lid: self.layout_id,
                        t_on: now(),
                        t_off: None,
                        g: 0.0,
                        held: false,
                    },
                );
                self.last_note = Some(n);
                if nid.is_none() {
                    self.arp_flash_until = now() + 0.09;
                }
                self.roll_note_start(id, n, nid, parts);
            }
            Ev::NoteEnd { id } => {
                if let Some(v) = self.vis.get_mut(&id) {
                    if v.t_off.is_none() {
                        v.t_off = Some(now());
                    }
                }
                self.roll_note_end(id);
            }
            Ev::Pos(b) => self.roll_pos(b),
            Ev::Voices(_) => {}
        }
    }

    /* ---------------- input ---------------- */
    fn is_ui_point(&self, p: Pos2) -> bool {
        self.hit_ui.iter().any(|r| r.contains(p))
    }

    fn target_at(&self, p: Pos2) -> Option<Target> {
        if self.audio.is_none() || self.is_ui_point(p) {
            return None;
        }
        if self.roll.view != View::Keys && self.roll.cv.contains(p) {
            return Some(Target::Roll);
        }
        if self.roll.view != View::Roll && self.bed.contains(p) {
            return Some(Target::Bed);
        }
        None
    }

    fn ptr_down(&mut self, id: PtrId, p: Pos2, mouse: bool, middle: bool) {
        let Some(t) = self.target_at(p) else { return };
        if middle && t != Target::Roll {
            return;
        }
        self.routes.insert(id, t);
        match t {
            Target::Bed => {
                let l = p - self.bed.min.to_vec2();
                self.finger_down(id, l.x, l.y);
            }
            Target::Roll => {
                let l = p - self.roll.cv.min.to_vec2();
                self.roll_down(id, l, mouse, middle);
            }
        }
    }
    fn ptr_move(&mut self, id: PtrId, p: Pos2) {
        match self.routes.get(&id) {
            Some(Target::Bed) => {
                let l = p - self.bed.min.to_vec2();
                self.finger_move(id, l.x, l.y);
            }
            Some(Target::Roll) => {
                let l = p - self.roll.cv.min.to_vec2();
                self.roll_move(id, l);
            }
            None => {}
        }
    }
    fn ptr_up(&mut self, id: PtrId, completed: bool) {
        match self.routes.remove(&id) {
            Some(Target::Bed) => self.finger_up(id),
            Some(Target::Roll) => self.roll_up(id, completed),
            None => {}
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let t = now();
        let (events, any_touches, hover) = ctx.input(|i| (i.events.clone(), i.any_touches(), i.pointer.latest_pos()));
        self.ui_focus = ctx.memory(|m| m.focused().is_some());
        for ev in events {
            match ev {
                Event::Touch { id, phase, pos, .. } => {
                    self.touch_until = t + 0.6;
                    let pid = PtrId::Touch(id.0);
                    match phase {
                        egui::TouchPhase::Start => self.ptr_down(pid, pos, false, false),
                        egui::TouchPhase::Move => self.ptr_move(pid, pos),
                        egui::TouchPhase::End => self.ptr_up(pid, true),
                        egui::TouchPhase::Cancel => self.ptr_up(pid, false),
                    }
                }
                Event::PointerButton { pos, button, pressed, .. } => {
                    if self.touch_pointer(t, any_touches) {
                        continue;
                    }
                    let middle = button == egui::PointerButton::Middle;
                    if button != egui::PointerButton::Primary && !middle {
                        continue;
                    }
                    if pressed {
                        if !self.routes.contains_key(&PtrId::Mouse) {
                            self.ptr_down(PtrId::Mouse, pos, true, middle);
                        }
                    } else {
                        self.ptr_move(PtrId::Mouse, pos);
                        self.ptr_up(PtrId::Mouse, true);
                    }
                }
                Event::PointerMoved(pos) => {
                    if !self.touch_pointer(t, any_touches) {
                        self.ptr_move(PtrId::Mouse, pos);
                    }
                }
                Event::MouseWheel { unit, delta, modifiers, .. } => {
                    let Some(p) = hover else { continue };
                    if self.roll.view == View::Keys || !self.roll.cv.contains(p) || self.is_ui_point(p) {
                        continue;
                    }
                    let k = match unit {
                        egui::MouseWheelUnit::Point => 1.0,
                        egui::MouseWheelUnit::Line => 40.0,
                        egui::MouseWheelUnit::Page => 240.0,
                    };
                    // egui's delta moves the content; the browser's moves the view.
                    let (dx, dy) = (-delta.x * k, -delta.y * k);
                    self.roll_wheel(p, dx, dy, modifiers.ctrl || modifiers.command, modifiers.alt, modifiers.shift);
                }
                Event::Zoom(f) => {
                    let Some(p) = hover else { continue };
                    if self.roll.view != View::Keys && self.roll.cv.contains(p) {
                        self.roll_zoom(p, f);
                    }
                }
                Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    modifiers,
                } => {
                    let k = physical_key.unwrap_or(key);
                    if pressed {
                        if key == egui::Key::Escape && self.panel_open {
                            self.panel_open = false;
                            continue;
                        }
                        if self.roll_key(key, modifiers, repeat) {
                            continue;
                        }
                        if modifiers.ctrl || modifiers.alt || modifiers.command || modifiers.mac_cmd {
                            continue;
                        }
                        if let Some(off) = qwerty(k) {
                            if !repeat && self.audio.is_some() {
                                self.qwerty_down(k, off);
                            }
                        }
                    } else {
                        self.qwerty_up(k);
                    }
                }
                Event::WindowFocused(false) => {
                    self.release_all();
                    let ids: Vec<PtrId> = self.routes.keys().copied().collect();
                    for id in ids {
                        self.ptr_up(id, false);
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether pointer events now come from a finger (egui also reports touches as a pointer).
    fn touch_pointer(&self, t: f64, any_touches: bool) -> bool {
        any_touches || t < self.touch_until || platform::last_pointer_is_touch()
    }

    /* ---------------- frame ---------------- */
    fn frame(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = now();
        let dark = ctx.theme() == egui::Theme::Dark;
        self.pal = if dark { theme::DARK } else { theme::LIGHT };
        let pal = self.pal;

        // engine events
        if let Some(a) = self.audio.as_mut() {
            for ev in a.poll() {
                self.on_engine(ev);
            }
        }

        // a file the user picked to open (MIDI import), or a save that finished later
        while let Some(d) = crate::files::take_done() {
            match d {
                crate::files::Done::Opened(name, bytes) => self.import_midi(&name, &bytes),
                crate::files::Done::Saved(name) => self.toast(&format!("Saved {name}")),
                crate::files::Done::Failed(e) => self.toast(&e),
            }
        }

        // layout
        let screen = ui.max_rect();
        let compact = screen.height() <= 520.0;
        let short = screen.height() <= 500.0;
        let app = Rect::from_min_max(screen.min + vec2(16.0, 12.0), screen.max - vec2(16.0, 12.0));
        let (stage, panel) = if self.panel_open {
            if screen.width() < 720.0 {
                let ph = (app.height() * 0.56).min(600.0);
                (
                    Rect::from_min_max(app.min, pos2(app.right(), app.bottom() - ph - 12.0)),
                    Some(Rect::from_min_max(pos2(app.left(), app.bottom() - ph), app.max)),
                )
            } else {
                let pw = (screen.width() * 0.32).clamp(300.0, 380.0);
                (
                    Rect::from_min_max(app.min, pos2(app.right() - pw - 12.0, app.bottom())),
                    Some(Rect::from_min_max(pos2(app.right() - pw, app.top()), app.max)),
                )
            }
        } else {
            (app, None)
        };
        self.stage = stage;
        let (roll_rect, bed) = match self.roll.view {
            View::Keys => (None, Some(stage)),
            View::Roll => (Some(stage), None),
            View::Split => {
                let rh = (stage.height() * 0.58).round();
                (
                    Some(Rect::from_min_size(stage.min, vec2(stage.width(), rh))),
                    Some(Rect::from_min_max(pos2(stage.left(), stage.top() + rh + 10.0), stage.max)),
                )
            }
        };
        if let Some(b) = bed {
            let b = Rect::from_min_max(b.min.round(), b.max.round());
            let resized = b.size() != self.bed.size();
            self.bed = b;
            self.app_size = b.size();
            if resized || self.layout.w != b.width() || self.layout.h != b.height() {
                self.rebuild_layout();
            }
        }

        // what sits over the keyboard and the roll takes its own input
        self.hit_ui.clear();
        // Browsers only allow sound after a press, so the web version waits for the start card.
        if cfg!(not(target_arch = "wasm32")) && !self.tried_audio {
            self.tried_audio = true;
            self.start_audio(&ctx);
        }
        let gate = self.audio.is_none();
        let fabs = !gate && !self.panel_open && self.roll.view == View::Keys;
        let fab_rects = [
            Rect::from_min_size(pos2(stage.right() - 10.0 - 42.0 - 8.0 - 42.0, stage.top() + 10.0), vec2(42.0, 42.0)),
            Rect::from_min_size(pos2(stage.right() - 10.0 - 42.0, stage.top() + 10.0), vec2(42.0, 42.0)),
        ];
        if fabs {
            self.hit_ui.extend(fab_rects);
        }
        self.hit_ui.extend(self.roll.lane_bar.iter().map(|(r, _)| *r));
        self.handle_input(&ctx);

        // timers
        self.roll_tick(t);
        self.follow_playhead();
        self.sleep_if_idle(t);

        // paint
        let p = ui.painter().clone();
        p.rect_filled(screen, 0.0, pal.chassis);
        if let Some(r) = roll_rect {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            self.roll_ui(&mut child, r, short);
            corner_mask(&p, r, 10.0, pal.chassis);
            p.rect_stroke(r.expand(0.5), 10.5, Stroke::new(1.0, pal.line), egui::StrokeKind::Middle);
        }
        if let Some(b) = bed {
            let kp = p.with_clip_rect(b);
            self.draw_keyboard(&kp);
            corner_mask(&p, b, 10.0, pal.chassis);
            p.rect_stroke(b.expand(0.5), 10.5, Stroke::new(1.0, alpha(Color32::BLACK, 0.22)), egui::StrokeKind::Middle);
            p.line_segment(
                [pos2(b.left() + 10.0, b.bottom() + 1.5), pos2(b.right() - 10.0, b.bottom() + 1.5)],
                Stroke::new(1.0, pal.chassis_hi),
            );
        }
        if let Some(r) = panel {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            self.panel_ui(&mut child, r, compact);
            corner_mask(&p, r, 10.0, pal.chassis);
            p.rect_stroke(r.expand(0.5), 10.5, Stroke::new(1.0, pal.line), egui::StrokeKind::Middle);
        }
        if fabs {
            self.fabs_ui(ui, fab_rects);
        }
        if let Some((msg, until)) = self.toast.clone() {
            if t < until {
                self.draw_toast(ui, stage, &msg);
            } else {
                self.toast = None;
            }
        }
        if gate {
            self.gate_ui(ui, stage, compact);
        }

        // send what changed this frame
        if self.params_dirty {
            self.params_dirty = false;
            self.send_patches();
        }
        if let Some(a) = self.audio.as_mut() {
            a.flush();
        }
        if self.save_at.is_some_and(|s| t >= s) {
            self.save_at = None;
            if let Some(st) = frame.storage_mut() {
                st.set_string(STORAGE_KEY, self.saved().to_json());
                st.flush();
            }
        }
        self.schedule(&ctx, t);
    }

    fn schedule(&self, ctx: &egui::Context, t: f64) {
        if self.roll.playing && self.roll.view != View::Keys {
            ctx.request_repaint();
            return;
        }
        if !self.ptrs.is_empty() || self.glow_animating(t) {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        let mut wake: Vec<f64> = Vec::new();
        if self.scope_live() || self.roll_busy() && self.recording() {
            wake.push(t + 0.033);
        }
        if self.recording() {
            wake.push(t + 0.05);
        }
        if let Some((_, u)) = &self.toast {
            wake.push(*u);
        }
        if let Some(s) = self.save_at {
            wake.push(s);
        }
        if let Some(w) = self.roll_next_wake() {
            wake.push(w);
        }
        if self.arp_flash_until > t {
            wake.push(self.arp_flash_until);
        }
        if self.audio.as_ref().is_some_and(|a| a.running()) {
            wake.push(self.last_active + IDLE_SECS + 0.05);
        }
        if let Some(w) = wake.into_iter().reduce(f64::min) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((w - t).max(0.0)));
        }
    }

    fn fabs_ui(&mut self, ui: &mut Ui, rects: [Rect; 2]) {
        let pal = self.pal;
        for (i, r) in rects.into_iter().enumerate() {
            let resp = ui.interact(r, Id::unique(("fab", i)), Sense::click());
            let rr = if resp.is_pointer_button_down_on() { r.shrink(1.0) } else { r };
            let p = ui.painter();
            p.rect_filled(rr, 11.0, pal.fab_bg);
            icon(
                p,
                if i == 0 { Icon::Roll } else { Icon::Sliders },
                Rect::from_center_size(rr.center(), vec2(22.0, 22.0)),
                pal.fab_ink,
            );
            if i == 0 && self.roll.playing {
                let c = pos2(rr.right() - 10.0, rr.top() + 10.0);
                p.circle_filled(c, 6.0, pal.fab_bg);
                p.circle_filled(c, 4.0, if self.recording() { pal.modc } else { pal.car });
            }
            let resp = resp.on_hover_text(if i == 0 { "Piano roll" } else { "Controls" });
            if resp.clicked() {
                if i == 0 {
                    self.open_roll();
                } else {
                    self.panel_open = true;
                }
            }
        }
    }

    fn draw_toast(&self, ui: &Ui, stage: Rect, msg: &str) {
        let pal = self.pal;
        let p = ui.painter();
        let maxw = stage.width() - 32.0 - 28.0;
        let g = p.layout_job(widgets::job(msg, theme::text(13.0), pal.fab_ink, 0.0, maxw));
        let size = g.size() + vec2(28.0, 18.0);
        let r = Rect::from_min_size(pos2(stage.center().x - size.x / 2.0, stage.bottom() - 14.0 - size.y), size);
        p.rect_filled(r, 8.0, pal.fab_bg);
        p.galley(r.min + vec2(14.0, 9.0), g, pal.fab_ink);
    }

    fn gate_ui(&mut self, ui: &mut Ui, stage: Rect, compact: bool) {
        let pal = self.pal;
        let p = ui.painter().clone();
        // The scrim takes every press outside the card.
        let _ = ui.interact(stage, Id::unique("gate-scrim"), Sense::click());
        p.rect_filled(stage, 10.0, pal.scrim);
        let w = (stage.width() - 32.0).min(440.0);
        let (pad_x, pad_t, pad_b, gap) = if compact { (18.0, 16.0, 16.0, 10.0) } else { (22.0, 22.0, 20.0, 14.0) };
        let inner = w - 2.0 * pad_x;
        let spec = p.layout_job(widgets::job("2 OPERATORS · LFO · ARPEGGIATOR · PIANO ROLL", theme::mono(12.0), pal.ink2, 1.2, inner));
        let bsize = if compact { 28.0 } else { (stage.width() * 0.07).clamp(30.0, 44.0) };
        let brand_job = |wrap: bool| {
            let mut j = egui::text::LayoutJob::default();
            let fmt = |c: Color32| egui::TextFormat {
                font_id: theme::display(bsize),
                color: c,
                extra_letter_spacing: -0.01 * bsize,
                line_height: Some(bsize * 0.98),
                ..Default::default()
            };
            j.append("TWO-OP", 0.0, fmt(pal.modc));
            j.append(if wrap { "\n" } else { " " }, 0.0, fmt(pal.ink));
            j.append("FM KEYS", 0.0, fmt(pal.ink));
            j
        };
        let mut brand = p.layout_job(brand_job(false));
        if brand.size().x > inner {
            brand = p.layout_job(brand_job(true));
        }
        let tag = p.layout_job(widgets::job(
            "A two-operator FM synth on a multitouch keyboard. Play it as a piano, a grid of pads, or a hexagonal isomorphic layout, and slide your fingers to bend and shape each note. Record and edit it all, per-note bends included, in the piano roll.",
            theme::text(if compact { 13.5 } else { 14.5 }),
            pal.ink2,
            0.0,
            inner.min(42.0 * 8.0),
        ));
        let hint_text = match &self.audio_err {
            Some(e) => e.clone(),
            None => "Sound, modulation, arpeggiator and layout controls open from the slider button in the top corner. On a computer, the Z and Q letter rows play notes too."
                .to_string(),
        };
        let hint = (!compact || self.audio_err.is_some()).then(|| p.layout_job(widgets::job(&hint_text, theme::text(12.5), pal.ink2, 0.0, inner)));
        let btn_h = 52.0;
        let mut h = pad_t + spec.size().y + gap + brand.size().y + gap + tag.size().y + gap + btn_h + pad_b;
        if let Some(hh) = &hint {
            h += gap + hh.size().y;
        }
        let card = Rect::from_center_size(stage.center(), vec2(w, h));
        p.rect_filled(card.translate(vec2(0.0, 14.0)).expand(6.0), 18.0, alpha(Color32::BLACK, 0.12));
        p.rect_filled(card, 12.0, pal.panel);
        let mut y = card.top() + pad_t;
        let x = card.left() + pad_x;
        let sh = spec.size().y;
        p.galley(pos2(x, y), spec, pal.ink2);
        y += sh + gap;
        let bh = brand.size().y;
        p.galley(pos2(x, y), brand, pal.ink);
        y += bh + gap;
        let th = tag.size().y;
        p.galley(pos2(x, y), tag, pal.ink2);
        y += th + gap;
        let br = Rect::from_min_size(pos2(x, y), vec2(inner, btn_h));
        let resp = ui.interact(br, Id::unique("start"), Sense::click());
        let down = resp.is_pointer_button_down_on();
        let rr = if down { br.translate(vec2(0.0, 1.0)) } else { br };
        p.rect_filled(rr, 8.0, theme::mix(pal.car, Color32::BLACK, 0.18));
        p.rect_filled(Rect::from_min_max(rr.min, pos2(rr.max.x, rr.max.y - if down { 1.0 } else { 3.0 })), 8.0, pal.car);
        widgets::caps(
            &p,
            rr.center(),
            Align2::CENTER_CENTER,
            if self.audio_err.is_some() { "Try again" } else { "Start audio" },
            theme::ui(15.0),
            pal.on_accent,
            0.1,
        );
        y += btn_h + gap;
        if let Some(hh) = hint {
            p.galley(pos2(x, y), hh, pal.ink2);
        }
        if resp.clicked() {
            self.start_audio(ui.ctx());
        }
    }
}

/// Covers the outside of a rounded corner with the background, so a rectangular drawing reads
/// as clipped to a rounded box.
fn corner_mask(p: &Painter, r: Rect, rad: f32, col: Color32) {
    let n = 8;
    for (c, sx, sy) in [
        (r.left_top(), 1.0, 1.0),
        (r.right_top(), -1.0, 1.0),
        (r.right_bottom(), -1.0, -1.0),
        (r.left_bottom(), 1.0, -1.0),
    ] {
        let centre = c + vec2(sx * rad, sy * rad);
        let mut mesh = egui::epaint::Mesh::default();
        mesh.colored_vertex(c, col);
        for i in 0..=n {
            let a = std::f32::consts::FRAC_PI_2 * i as f32 / n as f32;
            let v = vec2(-sx * a.cos(), -sy * a.sin()) * rad;
            mesh.colored_vertex(centre + v, col);
        }
        for i in 0..n as u32 {
            mesh.add_triangle(0, 1 + i, 2 + i);
        }
        p.add(Shape::mesh(mesh));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.frame(ui, frame);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string(STORAGE_KEY, self.saved().to_json());
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(10)
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.pal.chassis.to_normalized_gamma_f32()
    }
}
