//! Colours (light and dark, as in the web version's CSS variables) and fonts.

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::sync::Arc;

const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    // premultiplied
    let a8 = (a * 255.0 + 0.5) as u32;
    Color32::from_rgba_premultiplied(
        ((r as u32 * a8 + 127) / 255) as u8,
        ((g as u32 * a8 + 127) / 255) as u8,
        ((b as u32 * a8 + 127) / 255) as u8,
        a8 as u8,
    )
}

#[derive(Clone, Copy)]
pub struct Pal {
    pub chassis: Color32,
    pub chassis_hi: Color32,
    pub bed: Color32,
    pub felt: Color32,
    pub ivory: Color32,
    pub ivory_shade: Color32,
    pub ivory_lip: Color32,
    pub ebony: Color32,
    pub ebony_face: Color32,
    pub ebony_face2: Color32,
    pub ebony_lip: Color32,
    pub key_shadow: Color32,
    pub key_ink: Color32,
    pub key_ink_black: Color32,
    pub pad_nat: Color32,
    pub pad_acc: Color32,
    pub pad_root: Color32,
    pub pad_off: Color32,
    pub pad_edge: Color32,
    pub pad_ink: Color32,
    pub pad_ink_acc: Color32,
    pub pad_ink_root: Color32,
    pub glow: Color32,
    pub glow_ink: Color32,
    /// Part B: its notes, glow and split side.
    pub part_b: Color32,
    pub panel: Color32,
    pub panel2: Color32,
    pub panel3: Color32,
    pub ink: Color32,
    pub ink2: Color32,
    pub line: Color32,
    pub car: Color32,
    pub modc: Color32,
    pub lfo: Color32,
    pub on_accent: Color32,
    pub lcd: Color32,
    pub lcd_ink: Color32,
    pub lcd_dim: Color32,
    pub led_off: Color32,
    pub fab_bg: Color32,
    pub fab_ink: Color32,
    pub scrim: Color32,
    pub roll_bg: Color32,
    pub roll_alt: Color32,
    pub roll_line: Color32,
    pub roll_beat: Color32,
    pub roll_bar: Color32,
    pub roll_ruler: Color32,
    pub roll_out: Color32,
    pub note: Color32,
    pub note_ink: Color32,
    pub roll_sel: Color32,
    pub roll_key_w: Color32,
    pub roll_key_b: Color32,
}

pub const LIGHT: Pal = Pal {
    chassis: hex(0xd4d1c9),
    chassis_hi: hex(0xe7e4dd),
    bed: hex(0x34302d),
    felt: hex(0x93304a),
    ivory: hex(0xf7f4ed),
    ivory_shade: hex(0xd6cfc1),
    ivory_lip: hex(0xe2dccf),
    ebony: hex(0x1c1a19),
    ebony_face: hex(0x423c39),
    ebony_face2: hex(0x262321),
    ebony_lip: hex(0x5b544f),
    key_shadow: rgba(20, 14, 10, 0.30),
    key_ink: hex(0x6f675e),
    key_ink_black: hex(0xb9b1a7),
    pad_nat: hex(0xefece5),
    pad_acc: hex(0x67615b),
    pad_root: hex(0xebc6d1),
    pad_off: hex(0x48433f),
    pad_edge: rgba(255, 255, 255, 0.5),
    pad_ink: hex(0x4a443f),
    pad_ink_acc: hex(0xece7df),
    pad_ink_root: hex(0x7d1f3a),
    glow: hex(0x12a89b),
    glow_ink: hex(0xffffff),
    part_b: hex(0x5b5bd6),
    panel: hex(0xedebe5),
    panel2: hex(0xe0ddd5),
    panel3: hex(0xccc8be),
    ink: hex(0x1f1c1a),
    ink2: hex(0x5f5a54),
    line: hex(0xcbc7be),
    car: hex(0x0b8176),
    modc: hex(0xb9345c),
    lfo: hex(0x9e5a0c),
    on_accent: hex(0xffffff),
    lcd: hex(0xc2ceb6),
    lcd_ink: hex(0x1c2a1a),
    lcd_dim: hex(0x788a70),
    led_off: hex(0xb0aba1),
    fab_bg: rgba(24, 21, 19, 0.74),
    fab_ink: hex(0xf4f0e9),
    scrim: rgba(24, 21, 19, 0.38),
    roll_bg: hex(0xf4f2ed),
    roll_alt: hex(0xe9e6df),
    roll_line: hex(0xe2dfd7),
    roll_beat: hex(0xd0ccc2),
    roll_bar: hex(0xaaa59a),
    roll_ruler: hex(0xe3e0d8),
    roll_out: hex(0xd5d1c8),
    note: hex(0x0b8176),
    note_ink: hex(0xffffff),
    roll_sel: hex(0x1f1c1a),
    roll_key_w: hex(0xfbf9f4),
    roll_key_b: hex(0x3b3633),
};

pub const DARK: Pal = Pal {
    chassis: hex(0x161312),
    chassis_hi: hex(0x24201d),
    bed: hex(0x0b0909),
    felt: hex(0x6a1d33),
    ivory: hex(0xe3ded3),
    ivory_shade: hex(0xa9a193),
    ivory_lip: hex(0xc5bdaf),
    ebony: hex(0x121010),
    ebony_face: hex(0x3a3532),
    ebony_face2: hex(0x1c1918),
    ebony_lip: hex(0x4c4541),
    key_shadow: rgba(0, 0, 0, 0.5),
    key_ink: hex(0x6b645b),
    key_ink_black: hex(0x9d958b),
    pad_nat: hex(0x47413c),
    pad_acc: hex(0x211e1c),
    pad_root: hex(0x5b2638),
    pad_off: hex(0x141211),
    pad_edge: rgba(255, 255, 255, 0.07),
    pad_ink: hex(0xddd6cc),
    pad_ink_acc: hex(0x958d84),
    pad_ink_root: hex(0xf4b9c9),
    glow: hex(0x33d0c2),
    glow_ink: hex(0x04211e),
    part_b: hex(0x9a9cff),
    panel: hex(0x1f1b19),
    panel2: hex(0x2b2623),
    panel3: hex(0x3d3632),
    ink: hex(0xeee8e0),
    ink2: hex(0xa8a097),
    line: hex(0x3a3330),
    car: hex(0x3ccbbd),
    modc: hex(0xf0708f),
    lfo: hex(0xe8a545),
    on_accent: hex(0x0f0d0c),
    lcd: hex(0x111916),
    lcd_ink: hex(0x7fdcc0),
    lcd_dim: hex(0x3b6457),
    led_off: hex(0x4b4440),
    fab_bg: rgba(24, 21, 19, 0.74),
    fab_ink: hex(0xf4f0e9),
    scrim: rgba(0, 0, 0, 0.45),
    roll_bg: hex(0x151211),
    roll_alt: hex(0x1c1917),
    roll_line: hex(0x221f1c),
    roll_beat: hex(0x2e2926),
    roll_bar: hex(0x4b443f),
    roll_ruler: hex(0x201c1a),
    roll_out: hex(0x0c0a09),
    note: hex(0x2fb3a6),
    note_ink: hex(0x04201d),
    roll_sel: hex(0xf3eee6),
    roll_key_w: hex(0xd9d3c9),
    roll_key_b: hex(0x1b1817),
};

/// A colour at a fraction of its opacity.
pub fn alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

/// Linear blend of two opaque colours.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

pub fn ui(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name("ui".into()))
}
pub fn text(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name("text".into()))
}
pub fn display(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name("display".into()))
}
pub fn mono(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name("mono".into()))
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallbacks: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8], family: &str| {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let mut list = vec![name.to_string()];
        list.extend(fallbacks.iter().cloned());
        fonts.families.insert(FontFamily::Name(family.into()), list);
    };
    add(&mut fonts, "ArchivoUI", include_bytes!("../assets/fonts/ArchivoUI.ttf"), "ui");
    add(&mut fonts, "ArchivoText", include_bytes!("../assets/fonts/ArchivoText.ttf"), "text");
    add(&mut fonts, "ArchivoDisplay", include_bytes!("../assets/fonts/ArchivoDisplay.ttf"), "display");
    add(&mut fonts, "ShareTechMono", include_bytes!("../assets/fonts/ShareTechMono.ttf"), "mono");
    if let Some(p) = fonts.families.get_mut(&FontFamily::Proportional) {
        p.insert(0, "ArchivoText".into());
    }
    if let Some(m) = fonts.families.get_mut(&FontFamily::Monospace) {
        m.insert(0, "ShareTechMono".into());
    }
    ctx.set_fonts(fonts);
}
