//! Hand-drawn widgets in the hardware look: membrane buttons with LEDs, sliders with a
//! coloured fill, steppers with an LCD readout, wave pickers and toolbar icons.

use crate::platform::now;
use crate::state::{Kind, Spec};
use crate::theme::{self, alpha, Pal};
use egui::text::{LayoutJob, TextFormat};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};

pub fn job(text: &str, font: FontId, color: Color32, spacing: f32, wrap: f32) -> LayoutJob {
    let mut j = LayoutJob::single_section(
        text.to_string(),
        TextFormat {
            font_id: font,
            color,
            extra_letter_spacing: spacing,
            ..Default::default()
        },
    );
    j.wrap.max_width = wrap;
    j
}

/// Upper-case label text with letter spacing (em fraction of the font size).
pub fn caps(painter: &Painter, pos: Pos2, anchor: Align2, text: &str, font: FontId, color: Color32, em: f32) -> Rect {
    let sp = font.size * em;
    let g = painter.layout_job(job(&text.to_uppercase(), font, color, sp, f32::INFINITY));
    let r = anchor.anchor_size(pos, g.size());
    painter.galley(r.min, g, color);
    r
}

pub fn caps_width(ui: &Ui, text: &str, font: FontId, em: f32) -> f32 {
    let sp = font.size * em;
    ui.painter().layout_job(job(&text.to_uppercase(), font, Color32::WHITE, sp, f32::INFINITY)).size().x
}

fn led(p: &Painter, pal: &Pal, c: Pos2, on: bool) {
    if on {
        p.circle_filled(c, 7.0, alpha(pal.car, 0.18));
        p.circle_filled(c, 4.0, alpha(pal.car, 0.6));
        p.circle_filled(c, 3.0, pal.car);
    } else {
        p.circle_filled(c, 3.0, pal.led_off);
    }
}

/// The membrane button face: panel-2 with a darker lip, pushed down while pressed.
pub fn mb_face(p: &Painter, pal: &Pal, rect: Rect, resp: &Response, enabled: bool) -> Rect {
    let down = enabled && resp.is_pointer_button_down_on();
    let r = if down { rect.translate(vec2(0.0, 1.0)) } else { rect };
    let fill = if resp.hovered() && enabled {
        theme::mix(pal.panel2, pal.panel3, 0.25)
    } else {
        pal.panel2
    };
    p.rect_filled(r, 6.0, alpha(Color32::BLACK, 0.09));
    p.rect_filled(Rect::from_min_max(r.min, pos2(r.max.x, r.max.y - if down { 1.0 } else { 2.0 })), 6.0, fill);
    r
}

/// A membrane button with an optional LED. Returns the click response.
pub fn mb(ui: &mut Ui, pal: &Pal, text: &str, led_on: Option<bool>, enabled: bool, size: Vec2) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter().clone();
    let r = mb_face(&p, pal, rect, &resp, enabled);
    let fade = if enabled { 1.0 } else { 0.45 };
    let tx = if led_on.is_some() { r.left() + 24.0 } else { r.center().x };
    if let Some(on) = led_on {
        led(&p, pal, pos2(r.left() + 13.0, r.center().y), on);
    }
    let anchor = if led_on.is_some() { Align2::LEFT_CENTER } else { Align2::CENTER_CENTER };
    caps(&p, pos2(tx, r.center().y), anchor, text, theme::ui(12.0), alpha(pal.ink, fade), 0.07);
    if !enabled {
        p.rect_filled(rect, 6.0, alpha(pal.panel, 0.5));
    }
    resp
}

pub fn mb_width(ui: &Ui, text: &str, led: bool) -> f32 {
    caps_width(ui, text, theme::ui(12.0), 0.07) + if led { 35.0 } else { 24.0 }
}

/// Buttons that wrap onto as many lines as they need. Returns the index clicked.
pub fn chips(ui: &mut Ui, pal: &Pal, items: &[(String, bool)]) -> Option<usize> {
    let w = ui.available_width();
    let mut clicked = None;
    let widths: Vec<f32> = items.iter().map(|(t, _)| mb_width(ui, t, true)).collect();
    let mut i = 0;
    while i < items.len() {
        let mut line = vec![i];
        let mut used = widths[i];
        while i + line.len() < items.len() && used + 6.0 + widths[i + line.len()] <= w {
            used += 6.0 + widths[i + line.len()];
            line.push(i + line.len());
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for &j in &line {
                if mb(ui, pal, &items[j].0, Some(items[j].1), true, vec2(widths[j], 38.0)).clicked() {
                    clicked = Some(j);
                }
            }
        });
        i += line.len();
    }
    clicked
}

/// Equal-width buttons in one row. Returns the index clicked.
pub fn segmented(ui: &mut Ui, pal: &Pal, items: &[&str], selected: Option<usize>) -> Option<usize> {
    let n = items.len().max(1) as f32;
    let w = (ui.available_width() - 6.0 * (n - 1.0)) / n;
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (i, t) in items.iter().enumerate() {
            if mb(ui, pal, t, Some(selected == Some(i)), true, vec2(w, 40.0)).clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// A full-width on/off button.
pub fn toggle(ui: &mut Ui, pal: &Pal, text: &str, on: bool, enabled: bool) -> bool {
    let w = ui.available_width();
    mb(ui, pal, text, Some(on), enabled, vec2(w, 44.0)).clicked()
}

/// Two toggles side by side; returns which was clicked.
pub fn pair(ui: &mut Ui, pal: &Pal, a: (&str, bool, bool), b: (&str, bool, bool)) -> (bool, bool) {
    let w = (ui.available_width() - 6.0) / 2.0;
    let mut out = (false, false);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        out.0 = mb(ui, pal, a.0, Some(a.1), a.2, vec2(w, 44.0)).clicked();
        out.1 = mb(ui, pal, b.0, Some(b.1), b.2, vec2(w, 44.0)).clicked();
    });
    out
}

/// Option buttons with a title and a description each. Returns the index clicked.
pub fn option_list(ui: &mut Ui, pal: &Pal, items: &[(&str, &str)], selected: usize) -> Option<usize> {
    let w = ui.available_width();
    let mut clicked = None;
    for (i, (title, desc)) in items.iter().enumerate() {
        let g = ui.painter().layout_job(job(desc, theme::text(12.5), pal.ink2, 0.0, w - 38.0));
        let h = (g.size().y + 36.0).max(52.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        let p = ui.painter();
        let r = mb_face(p, pal, rect, &resp, true);
        led(p, pal, pos2(r.left() + 13.0, r.top() + 18.0), selected == i);
        caps(p, pos2(r.left() + 26.0, r.top() + 10.0), Align2::LEFT_TOP, title, theme::ui(12.0), pal.ink, 0.07);
        p.galley(pos2(r.left() + 26.0, r.top() + 28.0), g, pal.ink2);
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Small explanatory text.
pub fn note(ui: &mut Ui, pal: &Pal, text: &str) {
    let w = ui.available_width().min(330.0);
    let g = ui.painter().layout_job(job(text, theme::text(12.5), pal.ink2, 0.0, w));
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 2.0), Sense::hover());
    ui.painter().galley(rect.min + vec2(0.0, 2.0), g, pal.ink2);
}

pub fn sub_heading(ui: &mut Ui, pal: &Pal, text: &str) {
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, text, theme::ui(13.0), pal.ink);
}

/// A section: a rule above (except the first), a small caps heading, then the contents.
pub fn section<R>(ui: &mut Ui, pal: &Pal, first: bool, heading: impl FnOnce(&mut Ui), add: impl FnOnce(&mut Ui) -> R) -> R {
    if !first {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(r, 0.0, pal.line);
        ui.add_space(14.0);
    } else {
        ui.add_space(10.0);
    }
    heading(ui);
    ui.add_space(2.0);
    let out = add(ui);
    ui.add_space(14.0);
    out
}

pub fn heading(ui: &mut Ui, pal: &Pal, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    caps(ui.painter(), rect.left_center(), Align2::LEFT_CENTER, text, theme::ui(12.0), pal.ink2, 0.12);
}

/// A parameter row: label, slider, value. Returns a new value when the slider moved.
#[allow(clippy::too_many_arguments)]
pub fn slider_row(ui: &mut Ui, pal: &Pal, id: Id, label: &str, spec: &Spec, value: f64, col: Color32, fmt: &dyn Fn(f64) -> String) -> Option<f64> {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 38.0), Sense::hover());
    let p = ui.painter().clone();
    if !label.is_empty() {
        caps(&p, pos2(rect.left(), rect.center().y), Align2::LEFT_CENTER, label, theme::ui(11.5), pal.ink2, 0.07);
    }
    p.text(pos2(rect.right(), rect.center().y), Align2::RIGHT_CENTER, fmt(value), theme::mono(13.5), pal.ink);
    let track = Rect::from_min_max(pos2(rect.left() + 86.0 + 11.0, rect.top()), pos2(rect.right() - 80.0 - 11.0, rect.bottom()));
    let hit = track.expand2(vec2(11.0, 0.0));
    let resp = ui.interact(hit, id, Sense::click_and_drag());
    let (lo, hi) = spec.range();
    let pos = spec.to_pos(value).clamp(lo, hi);
    let mut out = None;
    if resp.double_clicked() && spec.bipolar {
        out = Some(0.0);
    } else if resp.dragged() || resp.clicked() || resp.drag_started() {
        if let Some(pp) = resp.interact_pointer_pos() {
            let f = ((pp.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0) as f64;
            let np = (lo + (hi - lo) * f).round();
            if np != pos {
                out = Some(spec.from_pos(np));
            }
        }
    }
    let shown = out.map_or(pos, |v| spec.to_pos(v).clamp(lo, hi));
    let f = ((shown - lo) / (hi - lo)) as f32;
    let tr = Rect::from_center_size(pos2(track.center().x, rect.center().y), vec2(track.width(), 6.0));
    p.rect_filled(tr, 3.0, pal.panel3);
    let x = tr.left() + f * tr.width();
    let (a, b) = if spec.bipolar { (x.min(tr.center().x), x.max(tr.center().x)) } else { (tr.left(), x) };
    p.rect_filled(Rect::from_min_max(pos2(a, tr.top()), pos2(b, tr.bottom())), 3.0, col);
    if spec.bipolar {
        p.rect_filled(Rect::from_center_size(tr.center(), vec2(2.0, 6.0)), 0.0, pal.ink2);
    }
    let c = pos2(x, rect.center().y);
    p.circle_filled(c + vec2(0.0, 1.0), 11.0, alpha(Color32::BLACK, 0.2));
    p.circle_filled(c, 11.0, col);
    p.circle_filled(c, 8.0, pal.panel);
    if resp.has_focus() {
        p.circle_stroke(c, 13.0, Stroke::new(2.0, pal.car));
    }
    out
}

/// Repeats while held: once on press, then after 400 ms every 75 ms.
fn repeat_press(ui: &Ui, resp: &Response) -> bool {
    let id = resp.id.with("repeat");
    let t = now();
    if resp.is_pointer_button_down_on() {
        let next: Option<f64> = ui.ctx().data(|d| d.get_temp(id));
        match next {
            None => {
                ui.ctx().data_mut(|d| d.insert_temp(id, t + 0.4));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
                return true;
            }
            Some(n) if t >= n => {
                ui.ctx().data_mut(|d| d.insert_temp(id, t + 0.075));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(75));
                return true;
            }
            Some(n) => {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((n - t).max(0.0)));
            }
        }
    } else {
        ui.ctx().data_mut(|d| d.remove::<f64>(id));
    }
    false
}

/// A labelled − value + row with a line of detail below. Returns −1, 0 or +1.
pub fn stepper(ui: &mut Ui, pal: &Pal, label: &str, value: &str, sub: &str, enabled: bool) -> i32 {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 44.0), Sense::hover());
    let p = ui.painter().clone();
    let fade = if enabled { 1.0 } else { 0.5 };
    caps(
        &p,
        pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::ui(11.5),
        alpha(pal.ink2, fade),
        0.07,
    );
    let inc = Rect::from_min_size(pos2(rect.right() - 44.0, rect.top() + 2.0), vec2(44.0, 40.0));
    let val = Rect::from_min_size(pos2(inc.left() - 6.0 - 86.0, rect.top() + 3.0), vec2(86.0, 38.0));
    let dec = Rect::from_min_size(pos2(val.left() - 6.0 - 44.0, rect.top() + 2.0), vec2(44.0, 40.0));
    let mut d = 0;
    for (r, sign, txt) in [(dec, -1, "−"), (inc, 1, "+")] {
        let resp = ui.interact(r, ui.scope_id().with((label, sign)), if enabled { Sense::click() } else { Sense::hover() });
        let rr = mb_face(&p, pal, r, &resp, enabled);
        p.text(rr.center(), Align2::CENTER_CENTER, txt, theme::mono(20.0), alpha(pal.ink, if enabled { 1.0 } else { 0.45 }));
        if enabled && repeat_press(ui, &resp) {
            d = sign;
        }
    }
    lcd_box(&p, pal, val);
    p.text(val.center(), Align2::CENTER_CENTER, value, theme::mono(15.0), alpha(pal.lcd_ink, fade));
    if !sub.is_empty() {
        let g = p.layout_job(job(sub, theme::mono(12.0), pal.ink2, 0.0, w));
        let (r2, _) = ui.allocate_exact_size(vec2(w, g.size().y + 2.0), Sense::hover());
        p.galley(r2.min, g, pal.ink2);
    }
    d
}

pub fn lcd_box(p: &Painter, pal: &Pal, r: Rect) {
    p.rect_filled(r, 4.0, pal.lcd);
    p.rect_filled(
        Rect::from_min_size(r.min, vec2(r.width(), 2.0)),
        CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 },
        alpha(Color32::BLACK, 0.12),
    );
}

/// A row of waveform buttons with the selected one's name below. Returns the index clicked.
pub fn wave_picker(ui: &mut Ui, pal: &Pal, n: usize, f: &dyn Fn(usize, f64) -> f64, selected: usize, col: Color32, caption: &str) -> Option<usize> {
    let w = (ui.available_width() - 6.0 * (n as f32 - 1.0)) / n as f32;
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for i in 0..n {
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
            let p = ui.painter();
            let on = i == selected;
            let r = if on {
                p.rect_filled(rect, 6.0, col);
                rect
            } else {
                mb_face(p, pal, rect, &resp, true)
            };
            let ink = if on { pal.on_accent } else { pal.ink2 };
            let box_ = Rect::from_center_size(r.center(), vec2(40f32.min(w * 0.8), 18.0));
            p.line_segment([box_.left_center(), box_.right_center()], Stroke::new(1.0, alpha(ink, 0.3)));
            let pts: Vec<Pos2> = (0..=96)
                .map(|j| {
                    let x = j as f64 / 96.0;
                    pos2(box_.left() + x as f32 * box_.width(), box_.center().y - f(i, x.min(0.9999)) as f32 * 9.0)
                })
                .collect();
            p.add(Shape::line(pts, Stroke::new(2.0, ink)));
            if resp.clicked() {
                clicked = Some(i);
            }
        }
    });
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, caption, theme::text(11.5), pal.ink2);
    clicked
}

/* ---------------- icons ---------------- */
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Play,
    Stop,
    Rec,
    Metro,
    Draw,
    Select,
    Bend,
    Undo,
    Redo,
    Trash,
    New,
    Keys,
    Sliders,
    Close,
    Fullscreen,
    Panic,
    Roll,
    Midi,
}

/// Draws an icon from the web version's 24×24 SVGs into `rect`.
pub fn icon(p: &Painter, ic: Icon, rect: Rect, col: Color32) {
    let s = rect.width().min(rect.height()) / 24.0;
    let o = rect.center() - vec2(12.0, 12.0) * s;
    let pt = |x: f32, y: f32| o + vec2(x, y) * s;
    let st = |w: f32| Stroke::new(w * s, col);
    let poly = |pts: &[(f32, f32)], w: f32, closed: bool| {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| pt(x, y)).collect();
        if closed {
            p.add(Shape::closed_line(v, st(w)));
        } else {
            p.add(Shape::line(v, st(w)));
        }
    };
    let arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32| -> Vec<(f32, f32)> {
        (0..=24)
            .map(|i| {
                let a = (a0 + (a1 - a0) * i as f32 / 24.0).to_radians();
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect()
    };
    match ic {
        Icon::Play => {
            p.add(Shape::convex_polygon(vec![pt(7.0, 5.0), pt(19.0, 12.0), pt(7.0, 19.0)], col, Stroke::NONE));
        }
        Icon::Stop | Icon::Panic => {
            p.rect_filled(Rect::from_min_max(pt(6.0, 6.0), pt(18.0, 18.0)), 1.5 * s, col);
        }
        Icon::Rec => {
            p.circle_filled(pt(12.0, 12.0), 6.5 * s, col);
        }
        Icon::Metro => {
            poly(&[(9.0, 3.0), (15.0, 3.0), (19.0, 21.0), (5.0, 21.0)], 1.8, true);
            poly(&[(12.0, 15.0), (17.0, 7.0)], 1.8, false);
            poly(&[(7.5, 17.0), (16.5, 17.0)], 1.8, false);
        }
        Icon::Draw => {
            poly(&[(4.0, 20.0), (5.2, 15.4), (15.6, 5.0), (19.0, 8.4), (8.6, 18.8)], 1.8, true);
            poly(&[(13.4, 7.2), (16.8, 10.6)], 1.8, false);
        }
        Icon::Select => {
            let v = [(6.0, 3.5), (18.0, 12.0), (12.4, 13.2), (15.6, 19.8), (13.0, 21.0), (9.8, 14.4), (6.0, 18.5)];
            // concave arrow: draw as two convex parts
            p.add(Shape::convex_polygon(
                vec![pt(v[0].0, v[0].1), pt(v[1].0, v[1].1), pt(v[2].0, v[2].1), pt(v[5].0, v[5].1), pt(v[6].0, v[6].1)],
                col,
                Stroke::NONE,
            ));
            p.add(Shape::convex_polygon(
                vec![pt(v[2].0, v[2].1), pt(v[3].0, v[3].1), pt(v[4].0, v[4].1), pt(v[5].0, v[5].1)],
                col,
                Stroke::NONE,
            ));
        }
        Icon::Bend => {
            let mut v = vec![(3.0, 17.0), (8.0, 17.0)];
            for i in 1..=12 {
                let t = i as f32 / 12.0;
                // cubic from (8,17) c(11.5,17) (12,7) to (16,7)
                let u = 1.0 - t;
                let x = u * u * u * 8.0 + 3.0 * u * u * t * 11.5 + 3.0 * u * t * t * 12.0 + t * t * t * 16.0;
                let y = u * u * u * 17.0 + 3.0 * u * u * t * 17.0 + 3.0 * u * t * t * 7.0 + t * t * t * 7.0;
                v.push((x, y));
            }
            v.push((20.0, 7.0));
            poly(&v, 2.2, false);
            p.circle_filled(pt(20.0, 7.0), 2.0 * s, col);
        }
        Icon::Undo | Icon::Redo => {
            let flip = ic == Icon::Redo;
            let fx = |x: f32| if flip { 24.0 - x } else { x };
            poly(&[(fx(9.0), 8.0), (fx(4.0), 8.0), (fx(4.0), 3.0)], 2.0, false);
            let a: Vec<(f32, f32)> = arc(12.0, 12.0, 8.0, 210.0, 495.0).into_iter().map(|(x, y)| (fx(x), y)).collect();
            poly(&a, 2.0, false);
        }
        Icon::Trash => {
            poly(&[(4.5, 7.0), (19.5, 7.0)], 1.8, false);
            poly(&[(10.0, 7.0), (10.0, 4.5), (14.0, 4.5), (14.0, 7.0)], 1.8, false);
            poly(&[(6.5, 7.0), (7.5, 20.0), (16.5, 20.0), (17.5, 7.0)], 1.8, false);
        }
        Icon::New => {
            poly(&[(6.0, 3.0), (14.0, 3.0), (18.0, 7.0), (18.0, 21.0), (6.0, 21.0)], 1.8, true);
            poly(&[(14.0, 3.0), (14.0, 7.0), (18.0, 7.0)], 1.8, false);
            poly(&[(12.0, 11.0), (12.0, 17.0)], 1.8, false);
            poly(&[(9.0, 14.0), (15.0, 14.0)], 1.8, false);
        }
        Icon::Keys => {
            p.rect_stroke(Rect::from_min_max(pt(2.5, 6.0), pt(21.5, 18.0)), 1.5 * s, st(1.6), StrokeKind::Middle);
            for x in [7.0, 11.0, 15.0, 19.0] {
                poly(&[(x, 6.0), (x, 13.0)], 2.2, false);
            }
        }
        Icon::Sliders => {
            for y in [6.0, 12.0, 18.0] {
                poly(&[(4.0, y), (20.0, y)], 1.8, false);
            }
            p.circle_filled(pt(9.0, 6.0), 2.4 * s, col);
            p.circle_filled(pt(15.5, 12.0), 2.4 * s, col);
            p.circle_filled(pt(7.0, 18.0), 2.4 * s, col);
        }
        Icon::Close => {
            poly(&[(6.0, 6.0), (18.0, 18.0)], 2.2, false);
            poly(&[(18.0, 6.0), (6.0, 18.0)], 2.2, false);
        }
        Icon::Fullscreen => {
            poly(&[(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)], 2.0, false);
            poly(&[(20.0, 9.0), (20.0, 4.0), (15.0, 4.0)], 2.0, false);
            poly(&[(4.0, 15.0), (4.0, 20.0), (9.0, 20.0)], 2.0, false);
            poly(&[(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)], 2.0, false);
        }
        Icon::Midi => {
            // a five-pin DIN socket
            p.circle_stroke(pt(12.0, 12.0), 9.0 * s, st(1.8));
            for a in [180.0f32, 225.0, 270.0, 315.0, 0.0] {
                let r = a.to_radians();
                p.circle_filled(pt(12.0 + 5.0 * r.cos(), 13.0 + 5.0 * r.sin()), 1.4 * s, col);
            }
            p.rect_filled(Rect::from_min_max(pt(10.5, 19.0), pt(13.5, 21.5)), 0.0, col);
        }
        Icon::Roll => {
            p.rect_stroke(Rect::from_min_max(pt(3.0, 4.0), pt(21.0, 20.0)), 2.0 * s, st(1.6), StrokeKind::Middle);
            for (a, b, y) in [(6.0, 11.0, 8.5), (9.0, 16.0, 12.0), (5.5, 9.5, 15.5), (12.5, 17.5, 15.5)] {
                p.line_segment([pt(a, y), pt(b, y)], st(2.2));
            }
        }
    }
}

/// A slider spec for values the panel owns (tempo, swing, gate).
pub fn plain_spec(kind: Kind, min: f64, max: f64) -> Spec {
    Spec {
        label: "",
        kind,
        min,
        max,
        bipolar: false,
        snap: 0.0,
        fmt: |_| String::new(),
    }
}
