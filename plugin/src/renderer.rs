use std::sync::OnceLock;

use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, Path, PathBuilder, Pixmap, Point, Rect,
    Shader, SpreadMode, Stroke, Transform,
};

use crate::text_shape::shape_if_rtl;

pub const KNOB_WIDTH: u32 = 200;
pub const KNOB_HEIGHT: u32 = 128;
pub const KEYPAD_WIDTH: u32 = 100;
pub const KEYPAD_HEIGHT: u32 = 100;

const BG_COLOR: (u8, u8, u8, u8) = (12, 16, 24, 255);
const CARD_BG: (u8, u8, u8, u8) = (22, 30, 46, 255);
const CARD_BORDER: (u8, u8, u8, u8) = (45, 60, 90, 255);
const TRACK_BG: (u8, u8, u8, u8) = (30, 41, 62, 255);
const TEXT_WHITE: (u8, u8, u8, u8) = (245, 247, 250, 255);
const TEXT_MUTED: (u8, u8, u8, u8) = (140, 155, 180, 255);
const ACTIVE_GREEN: (u8, u8, u8, u8) = (16, 185, 129, 255);
const MUTE_RED: (u8, u8, u8, u8) = (239, 68, 68, 255);
const ACCENT_BLUE: (u8, u8, u8, u8) = (56, 189, 248, 255);
const AMBER_MODE: (u8, u8, u8, u8) = (245, 158, 11, 255);

const VAZIR_REGULAR_TTF: &[u8] = include_bytes!("../../assets/Vazirmatn-Regular.ttf");
const VAZIR_BOLD_TTF: &[u8] = include_bytes!("../../assets/Vazirmatn-Bold.ttf");

struct FontPack {
    segoe_reg: FontArc,
    segoe_bold: FontArc,
    consolas_reg: FontArc,
    consolas_bold: FontArc,
    vazir_reg: FontArc,
    vazir_bold: FontArc,
}

#[derive(Clone, Copy)]
enum FontKind {
    UiRegular,
    UiBold,
    MonoRegular,
    MonoBold,
}

#[derive(Clone, Copy)]
enum HAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RectF {
    #[inline]
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    #[inline]
    fn right(&self) -> f32 {
        self.x + self.w
    }
    #[inline]
    fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

fn fonts() -> &'static FontPack {
    static PACK: OnceLock<FontPack> = OnceLock::new();
    PACK.get_or_init(|| {
        let vazir_reg = FontArc::try_from_slice(VAZIR_REGULAR_TTF).expect("embedded Vazirmatn-Regular invalid");
        let vazir_bold = FontArc::try_from_slice(VAZIR_BOLD_TTF).expect("embedded Vazirmatn-Bold invalid");

        let load_sys = |path: &str| -> Option<FontArc> {
            let bytes = std::fs::read(path).ok()?;
            FontArc::try_from_vec(bytes).ok()
        };

        let segoe_reg = load_sys(r"C:\Windows\Fonts\segoeui.ttf").unwrap_or_else(|| vazir_reg.clone());
        let segoe_bold = load_sys(r"C:\Windows\Fonts\segoeuib.ttf").unwrap_or_else(|| segoe_reg.clone());
        let consolas_reg = load_sys(r"C:\Windows\Fonts\consola.ttf").unwrap_or_else(|| segoe_reg.clone());
        let consolas_bold = load_sys(r"C:\Windows\Fonts\consolab.ttf").unwrap_or_else(|| consolas_reg.clone());

        FontPack {
            segoe_reg,
            segoe_bold,
            consolas_reg,
            consolas_bold,
            vazir_reg,
            vazir_bold,
        }
    })
}

fn pick_font_pair(kind: FontKind) -> (&'static FontArc, &'static FontArc) {
    let f = fonts();
    match kind {
        FontKind::UiRegular => (&f.segoe_reg, &f.vazir_reg),
        FontKind::UiBold => (&f.segoe_bold, &f.vazir_bold),
        FontKind::MonoRegular => (&f.consolas_reg, &f.vazir_reg),
        FontKind::MonoBold => (&f.consolas_bold, &f.vazir_bold),
    }
}

#[inline]
fn pt_to_px(pt: f32) -> f32 {
    pt * (96.0 / 72.0)
}

#[inline]
fn col(rgba: (u8, u8, u8, u8)) -> Color {
    Color::from_rgba8(rgba.0, rgba.1, rgba.2, rgba.3)
}

#[inline]
fn with_alpha(rgb: (u8, u8, u8, u8), a: u8) -> (u8, u8, u8, u8) {
    (rgb.0, rgb.1, rgb.2, a)
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let rad = r.clamp(0.0, (w.min(h)) * 0.5);
    let mut pb = PathBuilder::new();
    if rad <= 0.25 {
        let rect = Rect::from_xywh(x, y, w, h)?;
        pb.push_rect(rect);
        return pb.finish();
    }
    // Cubic Bézier quarter-circle constant.
    let k = 0.552_284_8 * rad;
    let right = x + w;
    let bottom = y + h;
    pb.move_to(x + rad, y);
    pb.line_to(right - rad, y);
    pb.cubic_to(right - rad + k, y, right, y + rad - k, right, y + rad);
    pb.line_to(right, bottom - rad);
    pb.cubic_to(right, bottom - rad + k, right - rad + k, bottom, right - rad, bottom);
    pb.line_to(x + rad, bottom);
    pb.cubic_to(x + rad - k, bottom, x, bottom - rad + k, x, bottom - rad);
    pb.line_to(x, y + rad);
    pb.cubic_to(x, y + rad - k, x + rad - k, y, x + rad, y);
    pb.close();
    pb.finish()
}

fn fill_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, rgba: (u8, u8, u8, u8)) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(rect) = Rect::from_xywh(x, y, w, h) {
        let mut paint = Paint::default();
        paint.set_color(col(rgba));
        paint.anti_alias = true;
        pm.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn fill_round_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, rgba: (u8, u8, u8, u8)) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(col(rgba));
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn stroke_round_rect(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    width: f32,
    rgba: (u8, u8, u8, u8),
) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(col(rgba));
        paint.anti_alias = true;
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

fn fill_circle(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, rgba: (u8, u8, u8, u8)) {
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        let mut paint = Paint::default();
        paint.set_color(col(rgba));
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn stroke_circle(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, width: f32, rgba: (u8, u8, u8, u8)) {
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        let mut paint = Paint::default();
        paint.set_color(col(rgba));
        paint.anti_alias = true;
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

fn fill_triangle(
    pm: &mut Pixmap,
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    rgba: (u8, u8, u8, u8),
) {
    let mut pb = PathBuilder::new();
    pb.move_to(p1.0, p1.1);
    pb.line_to(p2.0, p2.1);
    pb.line_to(p3.0, p3.1);
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(col(rgba));
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn draw_tiny_arrow_right(pm: &mut Pixmap, x: f32, cy: f32, size: f32, rgba: (u8, u8, u8, u8)) {
    fill_triangle(
        pm,
        (x, cy - size * 0.55),
        (x + size * 0.85, cy),
        (x, cy + size * 0.55),
        rgba,
    );
}

fn draw_tiny_arrow_down(pm: &mut Pixmap, cx: f32, y: f32, size: f32, rgba: (u8, u8, u8, u8)) {
    fill_triangle(
        pm,
        (cx - size * 0.55, y),
        (cx + size * 0.55, y),
        (cx, y + size * 0.8),
        rgba,
    );
}

fn draw_tiny_arrow_up(pm: &mut Pixmap, cx: f32, y: f32, size: f32, rgba: (u8, u8, u8, u8)) {
    fill_triangle(
        pm,
        (cx - size * 0.55, y + size * 0.8),
        (cx + size * 0.55, y + size * 0.8),
        (cx, y),
        rgba,
    );
}

fn draw_tiny_arrow_left(pm: &mut Pixmap, x: f32, cy: f32, size: f32, rgba: (u8, u8, u8, u8)) {
    fill_triangle(
        pm,
        (x + size * 0.8, cy - size * 0.55),
        (x + size * 0.8, cy + size * 0.55),
        (x, cy),
        rgba,
    );
}

#[inline]
fn blend_pixel(pm: &mut Pixmap, px: i32, py: i32, rgba: (u8, u8, u8, u8), cov: f32) {
    if px < 0 || py < 0 {
        return;
    }
    let w = pm.width() as i32;
    let h = pm.height() as i32;
    if px >= w || py >= h {
        return;
    }
    let sa = (rgba.3 as f32 / 255.0) * cov.clamp(0.0, 1.0);
    if sa <= 0.002 {
        return;
    }
    let idx = ((py as usize) * (w as usize) + (px as usize)) * 4;
    let data = pm.data_mut();
    // tiny-skia stores premultiplied RGBA
    let sr = (rgba.0 as f32 / 255.0) * sa;
    let sg = (rgba.1 as f32 / 255.0) * sa;
    let sb = (rgba.2 as f32 / 255.0) * sa;
    let inv = 1.0 - sa;
    let dr = data[idx] as f32 / 255.0;
    let dg = data[idx + 1] as f32 / 255.0;
    let db = data[idx + 2] as f32 / 255.0;
    let da = data[idx + 3] as f32 / 255.0;
    data[idx] = ((sr + dr * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
    data[idx + 1] = ((sg + dg * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
    data[idx + 2] = ((sb + db * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
    data[idx + 3] = ((sa + da * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
}

fn px_scale_for_font(font: &FontArc, pt_size: f32) -> PxScale {
    let em_px = pt_to_px(pt_size);
    if let Some(upm) = font.units_per_em() {
        let ratio = font.height_unscaled() / upm;
        if ratio.is_finite() && ratio > 0.5 && ratio < 2.5 {
            return PxScale::from(em_px * ratio);
        }
    }
    PxScale::from(em_px)
}

fn measure_text_px(text: &str, kind: FontKind, pt_size: f32) -> f32 {
    let shaped = shape_if_rtl(text);
    let (primary, fallback) = pick_font_pair(kind);
    let sp = primary.as_scaled(px_scale_for_font(primary, pt_size));
    let sf = fallback.as_scaled(px_scale_for_font(fallback, pt_size));
    let mut pen = 0.0f32;
    let mut prev_id: Option<(bool, ab_glyph::GlyphId)> = None;
    for ch in shaped.chars() {
        let gid_p = primary.glyph_id(ch);
        let use_primary = gid_p.0 != 0 || ch == ' ';
        let gid = if use_primary { gid_p } else { fallback.glyph_id(ch) };
        if let Some((prev_p, prev_g)) = prev_id {
            if prev_p == use_primary {
                pen += if use_primary {
                    sp.kern(prev_g, gid)
                } else {
                    sf.kern(prev_g, gid)
                };
            }
        }
        pen += if use_primary {
            sp.h_advance(gid)
        } else {
            sf.h_advance(gid)
        };
        prev_id = Some((use_primary, gid));
    }
    pen
}

fn ellipsize_to_width(text: &str, kind: FontKind, pt_size: f32, max_w: f32) -> String {
    if max_w <= 2.0 {
        return String::new();
    }
    if measure_text_px(text, kind, pt_size) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let ellipsis = "…";
    let mut len = chars.len();
    while len > 0 {
        len -= 1;
        let cand: String = chars[..len].iter().collect::<String>() + ellipsis;
        if measure_text_px(&cand, kind, pt_size) <= max_w {
            return cand;
        }
    }
    ellipsis.to_string()
}

fn draw_text_in_rect(
    pm: &mut Pixmap,
    text: &str,
    kind: FontKind,
    pt_size: f32,
    rgba: (u8, u8, u8, u8),
    rect: RectF,
    align: HAlign,
    trim: bool,
) {
    if text.is_empty() || rect.w <= 1.0 || rect.h <= 1.0 {
        return;
    }
    let display = if trim {
        ellipsize_to_width(text, kind, pt_size, rect.w)
    } else {
        text.to_string()
    };
    let shaped = shape_if_rtl(&display);
    let (primary, fallback) = pick_font_pair(kind);
    let scale_p = px_scale_for_font(primary, pt_size);
    let scale_f = px_scale_for_font(fallback, pt_size);
    let sp = primary.as_scaled(scale_p);
    let sf = fallback.as_scaled(scale_f);

    let text_w = measure_text_px(&display, kind, pt_size);
    let mut pen_x = match align {
        HAlign::Left => rect.x,
        HAlign::Center => rect.x + (rect.w - text_w) * 0.5,
        HAlign::Right => rect.x + rect.w - text_w,
    };
    // Center cap height visually within the line box.
    let ascent = sp.ascent();
    let descent = sp.descent();
    let baseline_y = rect.y + (rect.h + ascent + descent) * 0.5;

    let clip_left = rect.x.floor() as i32 - 1;
    let clip_right = rect.right().ceil() as i32 + 1;
    let clip_top = rect.y.floor() as i32 - 2;
    let clip_bottom = rect.bottom().ceil() as i32 + 2;

    let mut prev_id: Option<(bool, ab_glyph::GlyphId)> = None;
    for ch in shaped.chars() {
        let gid_p = primary.glyph_id(ch);
        let use_primary = gid_p.0 != 0 || ch == ' ';
        let font_ref: &FontArc = if use_primary { primary } else { fallback };
        let gid = if use_primary { gid_p } else { fallback.glyph_id(ch) };

        if let Some((prev_p, prev_g)) = prev_id {
            if prev_p == use_primary {
                pen_x += if use_primary {
                    sp.kern(prev_g, gid)
                } else {
                    sf.kern(prev_g, gid)
                };
            }
        }

        let glyph = gid.with_scale_and_position(
            if use_primary { scale_p } else { scale_f },
            ab_glyph::point(pen_x, baseline_y),
        );
        if let Some(outlined) = font_ref.outline_glyph(glyph) {
            let bb = outlined.px_bounds();
            let bx = bb.min.x as i32;
            let by = bb.min.y as i32;
            outlined.draw(|gx, gy, cov| {
                let px = bx + gx as i32;
                let py = by + gy as i32;
                if px >= clip_left && px <= clip_right && py >= clip_top && py <= clip_bottom {
                    blend_pixel(pm, px, py, rgba, cov);
                }
            });
        }

        pen_x += if use_primary {
            sp.h_advance(gid)
        } else {
            sf.h_advance(gid)
        };
        prev_id = Some((use_primary, gid));
    }
}

fn draw_text_at(
    pm: &mut Pixmap,
    text: &str,
    kind: FontKind,
    pt_size: f32,
    rgba: (u8, u8, u8, u8),
    x: f32,
    y: f32,
) {
    let px = pt_to_px(pt_size);
    let h = px * 1.4;
    let w = (pm.width() as f32 - x).max(1.0);
    draw_text_in_rect(pm, text, kind, pt_size, rgba, RectF::new(x, y, w, h), HAlign::Left, false);
}

#[derive(Debug, Clone)]
pub struct MultiMeterItem {
    pub name: String,
    pub volume_percent: i32,
    pub volume_tick_position: f32,
    pub is_muted: bool,
    pub meter_level: f32,
}

#[derive(Debug, Clone)]
pub struct MultiMeterOptions {
    pub is_knob: bool,
    pub orientation: String,
    pub layout_mode: String,
    pub text_align: String,
    pub label_truncate_mode: String,
    pub label_font_scale: i32,
    pub show_volume_percent: bool,
    pub volume_percent_position: String,
    pub volume_percent_font_scale: i32,
    pub show_volume_tick: bool,
    pub selected_index: usize,
    pub is_editing: bool,
    pub edit_remaining_seconds: i32,
    pub all_muted_visual: bool,
    pub subfolder_header: String,
}

#[derive(Debug, Clone)]
pub struct FlatListItem {
    pub name: String,
    pub volume_percent: i32,
    pub is_muted: bool,
}

pub fn slider_to_gain(slider: f32, curve_name: Option<&str>) -> f32 {
    let s = slider.clamp(0.0, 1.0);
    if s <= 0.0 {
        return 0.0;
    }
    match curve_name.unwrap_or("Quadratic").trim().to_ascii_lowercase().as_str() {
        "linear" => s,
        "cubic" | "obs" => s * s * s,
        _ => s * s,
    }
}

pub fn volume_percent_to_meter_ceiling(volume_percent: i32, curve_name: Option<&str>) -> f32 {
    if volume_percent <= 0 {
        return 0.0;
    }
    if volume_percent >= 100 {
        return 1.0;
    }
    let gain = slider_to_gain(volume_percent as f32 / 100.0, curve_name);
    amplitude_to_meter_level(gain)
}

pub fn amplitude_to_meter_level(linear_peak: f32) -> f32 {
    if linear_peak <= 0.00001 {
        return 0.0;
    }
    let db = 20.0 * linear_peak.clamp(0.00001, 1.0).log10();
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

pub fn truncate_compact_label(name: &str, truncate_mode: &str) -> String {
    let clean = name.trim();
    if clean.is_empty() {
        return String::new();
    }
    if truncate_mode == "firstChar" {
        return clean
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_default();
    }
    let count = clean.chars().count();
    if count <= 4 {
        return clean.to_string();
    }
    match truncate_mode {
        "fourDot" => format!("{}.", clean.chars().take(4).collect::<String>()),
        "fourCut" => clean.chars().take(4).collect(),
        _ => format!("{}.", clean.chars().take(3).collect::<String>()),
    }
}

fn truncate_string(s: &str, max_len: usize) -> String {
    if s.is_empty() || max_len == 0 {
        return String::new();
    }
    if s.chars().count() <= max_len {
        return s.to_string();
    }
    format!("{}…", s.chars().take(max_len - 1).collect::<String>())
}

fn parse_alignment(align: &str) -> HAlign {
    match align.trim().to_ascii_lowercase().as_str() {
        "center" => HAlign::Center,
        "right" => HAlign::Right,
        _ => HAlign::Left,
    }
}

fn obs_gradient_stops() -> Vec<GradientStop> {
    vec![
        GradientStop::new(0.00, col(ACTIVE_GREEN)),
        GradientStop::new(0.66, col(ACTIVE_GREEN)),
        GradientStop::new(0.67, col(AMBER_MODE)),
        GradientStop::new(0.84, col(AMBER_MODE)),
        GradientStop::new(0.85, col(MUTE_RED)),
        GradientStop::new(1.00, col(MUTE_RED)),
    ]
}

fn draw_obs_meter_bar_horizontal(
    pm: &mut Pixmap,
    rect: RectF,
    meter_level: f32,
    tick_frac: f32,
    is_muted: bool,
    show_volume_tick: bool,
    radius: f32,
) {
    if rect.w <= 1.0 || rect.h <= 1.0 {
        return;
    }
    let rx = rect.x.round();
    let ry = rect.y.round();
    let rw = rect.w.round().max(1.0);
    let rh = rect.h.round().max(1.0);
    let rad = radius.round().clamp(1.0, rw.min(rh) * 0.5);
    let clamped_tick = tick_frac.clamp(0.0, 1.0);

    let bg = if is_muted { (46, 26, 32, 255) } else { TRACK_BG };
    fill_round_rect(pm, rx, ry, rw, rh, rad, bg);

    let clamped = meter_level.clamp(0.0, 1.0);
    let fill_w = (rw * clamped).round();
    if fill_w >= 1.0 && !is_muted {
        let fw = fill_w.min(rw);
        if let Some(shader) = LinearGradient::new(
            Point::from_xy(rx, ry),
            Point::from_xy(rx + rw, ry),
            obs_gradient_stops(),
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            draw_clipped_pill_gradient(pm, rx, ry, rw, rh, rx, ry, fw, rh, rad, shader);
        }
    } else if is_muted {
        let muted_w = (rw * clamped_tick).round().max(rad * 2.0).min(rw);
        fill_round_rect(pm, rx, ry, muted_w, rh, rad, with_alpha(MUTE_RED, 105));
    }

    if show_volume_tick {
        let tick_x = rx + (rw - 2.0) * clamped_tick;
        let tick_col = if is_muted {
            with_alpha(MUTE_RED, 190)
        } else {
            ACCENT_BLUE
        };
        fill_rect(pm, tick_x, ry - 1.0, 2.0, rh + 2.0, tick_col);
    }
}

fn draw_obs_meter_bar_vertical(
    pm: &mut Pixmap,
    rect: RectF,
    meter_level: f32,
    tick_frac: f32,
    is_muted: bool,
    show_volume_tick: bool,
    radius: f32,
) {
    if rect.w <= 1.0 || rect.h <= 1.0 {
        return;
    }
    let rx = rect.x.round();
    let ry = rect.y.round();
    let rw = rect.w.round().max(1.0);
    let rh = rect.h.round().max(1.0);
    let rad = radius.round().clamp(1.0, rw.min(rh) * 0.5);
    let clamped_tick = tick_frac.clamp(0.0, 1.0);

    let bg = if is_muted { (46, 26, 32, 255) } else { TRACK_BG };
    fill_round_rect(pm, rx, ry, rw, rh, rad, bg);

    let clamped = meter_level.clamp(0.0, 1.0);
    let fill_h = (rh * clamped).round();
    if fill_h >= 1.0 && !is_muted {
        let fh = fill_h.min(rh);
        if let Some(shader) = LinearGradient::new(
            Point::from_xy(rx, ry + rh),
            Point::from_xy(rx, ry),
            obs_gradient_stops(),
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            draw_clipped_pill_gradient(
                pm,
                rx,
                ry,
                rw,
                rh,
                rx,
                ry + rh - fh,
                rw,
                fh,
                rad,
                shader,
            );
        }
    } else if is_muted {
        let muted_h = (rh * clamped_tick).round().max(rad * 2.0).min(rh);
        fill_round_rect(
            pm,
            rx,
            ry + rh - muted_h,
            rw,
            muted_h,
            rad,
            with_alpha(MUTE_RED, 105),
        );
    }

    if show_volume_tick {
        let tick_y = ry + rh - 2.0 - (rh - 2.0) * clamped_tick;
        let tick_col = if is_muted {
            with_alpha(MUTE_RED, 190)
        } else {
            ACCENT_BLUE
        };
        fill_rect(pm, rx - 1.0, tick_y, rw + 2.0, 2.0, tick_col);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_clipped_pill_gradient(
    pm: &mut Pixmap,
    track_x: f32,
    track_y: f32,
    track_w: f32,
    track_h: f32,
    fill_x: f32,
    fill_y: f32,
    fill_w: f32,
    fill_h: f32,
    rad: f32,
    shader: Shader<'_>,
) {
    let mut mask = match tiny_skia::Mask::new(pm.width(), pm.height()) {
        Some(m) => m,
        None => return,
    };
    let Some(track_path) = rounded_rect_path(track_x, track_y, track_w, track_h, rad) else {
        return;
    };
    mask.fill_path(&track_path, FillRule::Winding, true, Transform::identity());

    let Some(fill_rect_skia) = Rect::from_xywh(fill_x, fill_y, fill_w, fill_h) else {
        return;
    };
    let mut paint = Paint {
        shader,
        anti_alias: true,
        ..Paint::default()
    };
    pm.fill_rect(fill_rect_skia, &paint, Transform::identity(), Some(&mask));
    let _ = &mut paint;
}

fn new_canvas(w: u32, h: u32, bg: (u8, u8, u8, u8)) -> Pixmap {
    let mut pm = Pixmap::new(w, h).expect("pixmap allocation failed");
    pm.fill(col(bg));
    pm
}

pub fn encode_png_bytes(pm: &Pixmap) -> Vec<u8> {
    let w = pm.width();
    let h = pm.height();
    // Un-premultiply RGBA for crisp standard PNG output
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for px in pm.data().chunks_exact(4) {
        let a = px[3];
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            rgba.extend_from_slice(px);
        } else {
            let af = a as f32 / 255.0;
            rgba.push((px[0] as f32 / af).round().clamp(0.0, 255.0) as u8);
            rgba.push((px[1] as f32 / af).round().clamp(0.0, 255.0) as u8);
            rgba.push((px[2] as f32 / af).round().clamp(0.0, 255.0) as u8);
            rgba.push(a);
        }
    }

    let mut out = Vec::with_capacity(4096);
    {
        let mut encoder = png::Encoder::new(&mut out, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(&rgba).expect("png data");
    }
    out
}

pub fn to_data_uri(pm: &Pixmap) -> String {
    let bytes = encode_png_bytes(pm);
    format!("data:image/png;base64,{}", BASE64.encode(bytes))
}

fn render_offline(pm: &mut Pixmap, w: f32, h: f32) {
    draw_text_in_rect(
        pm,
        "WeWill VBAN",
        FontKind::UiBold,
        8.5,
        TEXT_MUTED,
        RectF::new(0.0, h * 0.5 - 16.0, w, 16.0),
        HAlign::Center,
        false,
    );
    draw_text_in_rect(
        pm,
        "Offline",
        FontKind::UiRegular,
        7.5,
        MUTE_RED,
        RectF::new(0.0, h * 0.5 + 2.0, w, 16.0),
        HAlign::Center,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn render_knob(
    title: &str,
    subtitle: &str,
    volume_percent: i32,
    is_muted: bool,
    peak_level: f32,
    is_connected: bool,
    badge: &str,
    is_vol_mode: bool,
    footer_hint: &str,
) -> String {
    let mut pm = new_canvas(KNOB_WIDTH, KNOB_HEIGHT, BG_COLOR);
    let w = KNOB_WIDTH as f32;
    let h = KNOB_HEIGHT as f32;

    if !is_connected {
        render_offline(&mut pm, w, h);
        return to_data_uri(&pm);
    }

    let border_col = if is_vol_mode {
        AMBER_MODE
    } else if is_muted {
        MUTE_RED
    } else {
        CARD_BORDER
    };
    fill_round_rect(&mut pm, 2.0, 2.0, w - 4.0, h - 4.0, 7.0, CARD_BG);
    stroke_round_rect(
        &mut pm,
        2.0,
        2.0,
        w - 4.0,
        h - 4.0,
        7.0,
        if is_vol_mode { 1.8 } else { 1.2 },
        border_col,
    );

    let top_tag = if badge.is_empty() {
        subtitle.to_uppercase()
    } else {
        badge.to_uppercase()
    };
    let tag_col = if is_vol_mode { AMBER_MODE } else { ACCENT_BLUE };
    draw_text_at(&mut pm, &truncate_string(&top_tag, 20), FontKind::UiBold, 8.5, tag_col, 10.0, 9.0);

    // Status pill
    let pill_bg = if is_muted { MUTE_RED } else { ACTIVE_GREEN };
    let pill_rect = RectF::new(w - 50.0, 9.0, 40.0, 16.0);
    fill_round_rect(&mut pm, pill_rect.x, pill_rect.y, pill_rect.w, pill_rect.h, 8.0, pill_bg);
    draw_text_in_rect(
        &mut pm,
        if is_muted { "MUTED" } else { "ON" },
        FontKind::UiBold,
        7.6,
        TEXT_WHITE,
        pill_rect,
        HAlign::Center,
        false,
    );

    draw_text_at(&mut pm, &truncate_string(title, 17), FontKind::UiBold, 12.0, TEXT_WHITE, 10.0, 31.0);

    // Volume bar
    let bar_x = 10.0;
    let bar_y = 62.0;
    let bar_w = w - 20.0;
    let bar_h = 11.0;
    fill_round_rect(&mut pm, bar_x, bar_y, bar_w, bar_h, 5.0, (40, 50, 75, 255));
    let fill_w = (bar_w * (volume_percent.clamp(0, 100) as f32 / 100.0)).round();
    if fill_w > 4.0 {
        let fill_col = if is_muted {
            (120, 140, 160, 255)
        } else if is_vol_mode {
            AMBER_MODE
        } else {
            ACCENT_BLUE
        };
        fill_round_rect(&mut pm, bar_x, bar_y, fill_w, bar_h, 5.0, fill_col);
    }

    draw_text_at(
        &mut pm,
        &format!("{volume_percent}%"),
        FontKind::UiBold,
        12.5,
        TEXT_WHITE,
        10.0,
        79.0,
    );

    let meter_val = peak_level.clamp(0.0, 1.0);
    draw_obs_meter_bar_horizontal(
        &mut pm,
        RectF::new(72.0, 86.0, w - 82.0, 7.0),
        meter_val,
        volume_percent as f32 / 100.0,
        is_muted,
        false,
        3.5,
    );

    let hint = if !footer_hint.is_empty() {
        footer_hint
    } else if is_vol_mode {
        "Turn: Vol | Click: Mute"
    } else if badge.contains("NAV") {
        "Click: Mute | Companion: Vol"
    } else {
        ""
    };
    if !hint.is_empty() {
        draw_text_at(&mut pm, hint, FontKind::UiRegular, 7.6, TEXT_MUTED, 10.0, 104.0);
    }

    to_data_uri(&pm)
}

fn draw_tree_branch(pm: &mut Pixmap, x: f32, row_y: f32, row_h: f32, is_last: bool, rgba: (u8, u8, u8, u8)) {
    let vx = (x + 3.0).round();
    let mid_y = (row_y + row_h * 0.5).round();
    if is_last {
        fill_rect(pm, vx, row_y, 1.5, mid_y - row_y + 1.0, rgba);
    } else {
        fill_rect(pm, vx, row_y, 1.5, row_h, rgba);
    }
    fill_rect(pm, vx, mid_y, 9.0, 1.5, rgba);
}

pub fn render_terminal_tree_knob(
    _current_path: &str,
    items: &[String],
    selected_index: usize,
    muted_flags: Option<&[bool]>,
    is_connected: bool,
    _footer_hint: &str,
) -> String {
    let mut pm = new_canvas(KNOB_WIDTH, KNOB_HEIGHT, (11, 15, 23, 255));
    let w = KNOB_WIDTH as f32;
    let h = KNOB_HEIGHT as f32;

    if !is_connected {
        render_offline(&mut pm, w, h);
        return to_data_uri(&pm);
    }

    fill_round_rect(&mut pm, 2.0, 2.0, w - 4.0, h - 4.0, 6.0, (15, 23, 42, 255));
    stroke_round_rect(&mut pm, 2.0, 2.0, w - 4.0, h - 4.0, 6.0, 1.2, (30, 41, 59, 255));

    let total = items.len();
    if total == 0 {
        draw_text_in_rect(
            &mut pm,
            "(Empty)",
            FontKind::MonoBold,
            13.0,
            (148, 163, 184, 255),
            RectF::new(0.0, 0.0, w, h),
            HAlign::Center,
            false,
        );
        return to_data_uri(&pm);
    }

    let max_visible = 3usize;
    let start_idx = if total > max_visible {
        selected_index
            .saturating_sub(1)
            .min(total - max_visible)
    } else {
        0
    };
    let visible_count = max_visible.min(total - start_idx);
    let row_h = 38.0;
    let row_gap = 3.0;
    let total_rows_h = visible_count as f32 * row_h + (visible_count - 1) as f32 * row_gap;
    let start_y = ((h - total_rows_h) * 0.5).max(4.0);

    for k in 0..visible_count {
        let idx = start_idx + k;
        let is_sel = idx == selected_index;
        let is_last = idx == total - 1;
        let row_y = start_y + k as f32 * (row_h + row_gap);

        if is_sel {
            fill_round_rect(&mut pm, 5.0, row_y, w - 10.0, row_h, 5.0, (24, 45, 78, 255));
            stroke_round_rect(&mut pm, 5.0, row_y, w - 10.0, row_h, 5.0, 1.4, ACCENT_BLUE);
        }

        let is_muted = muted_flags
            .and_then(|f| f.get(idx).copied())
            .unwrap_or(false);
        let branch_col = if is_sel { ACCENT_BLUE } else { (100, 116, 139, 255) };
        if is_sel {
            draw_tiny_arrow_right(&mut pm, 9.0, row_y + row_h * 0.5, 6.0, ACCENT_BLUE);
        }
        draw_tree_branch(&mut pm, 17.0, row_y, row_h, is_last, branch_col);

        let name_x = 34.0;
        let mute_reserve = if is_muted { 30.0 } else { 14.0 };
        let name = truncate_string(&items[idx], if is_muted { 11 } else { 14 });
        let font_kind = if is_sel {
            FontKind::MonoBold
        } else {
            FontKind::MonoRegular
        };
        let name_col = if is_sel {
            (255, 255, 255, 255)
        } else {
            (148, 163, 184, 255)
        };
        draw_text_in_rect(
            &mut pm,
            &name,
            font_kind,
            12.2,
            name_col,
            RectF::new(name_x, row_y, w - name_x - mute_reserve, row_h),
            HAlign::Left,
            true,
        );
        if is_muted {
            draw_text_in_rect(
                &mut pm,
                "[M]",
                FontKind::MonoBold,
                11.0,
                MUTE_RED,
                RectF::new(w - 36.0, row_y, 26.0, row_h),
                HAlign::Right,
                false,
            );
        }
    }

    if start_idx > 0 {
        draw_tiny_arrow_up(&mut pm, w - 11.0, 5.0, 5.5, (100, 116, 139, 255));
    }
    if start_idx + visible_count < total {
        draw_tiny_arrow_down(&mut pm, w - 11.0, h - 10.0, 5.5, (100, 116, 139, 255));
    }

    to_data_uri(&pm)
}

pub fn render_flat_list_knob(
    items: &[FlatListItem],
    selected_index: usize,
    is_connected: bool,
    is_editing: bool,
    seconds_remaining: i32,
) -> String {
    let mut pm = new_canvas(KNOB_WIDTH, KNOB_HEIGHT, (11, 15, 23, 255));
    let w = KNOB_WIDTH as f32;
    let h = KNOB_HEIGHT as f32;

    if !is_connected {
        render_offline(&mut pm, w, h);
        return to_data_uri(&pm);
    }

    fill_round_rect(&mut pm, 2.0, 2.0, w - 4.0, h - 4.0, 6.0, (15, 23, 42, 255));
    stroke_round_rect(
        &mut pm,
        2.0,
        2.0,
        w - 4.0,
        h - 4.0,
        6.0,
        if is_editing { 1.6 } else { 1.2 },
        if is_editing { AMBER_MODE } else { (30, 41, 59, 255) },
    );

    let total = items.len();
    if total == 0 {
        draw_text_in_rect(
            &mut pm,
            "(Empty)",
            FontKind::MonoBold,
            13.0,
            (148, 163, 184, 255),
            RectF::new(0.0, 0.0, w, h),
            HAlign::Center,
            false,
        );
        return to_data_uri(&pm);
    }

    let max_visible = 3usize;
    let start_idx = if total > max_visible {
        selected_index
            .saturating_sub(1)
            .min(total - max_visible)
    } else {
        0
    };
    let visible_count = max_visible.min(total - start_idx);
    let row_h = 36.0;
    let row_gap = 2.0;
    let total_rows_h = visible_count as f32 * row_h + (visible_count - 1) as f32 * row_gap;
    let start_y = ((h - total_rows_h) * 0.5).max(4.0);

    for k in 0..visible_count {
        let idx = start_idx + k;
        let item = &items[idx];
        let is_sel = idx == selected_index;
        let row_y = start_y + k as f32 * (row_h + row_gap);

        if is_sel {
            let (bg, border) = if is_editing {
                ((55, 38, 12, 255), AMBER_MODE)
            } else {
                ((24, 45, 78, 255), ACCENT_BLUE)
            };
            fill_round_rect(&mut pm, 5.0, row_y, w - 10.0, row_h, 5.0, bg);
            stroke_round_rect(&mut pm, 5.0, row_y, w - 10.0, row_h, 5.0, if is_editing { 1.6 } else { 1.4 }, border);
            draw_tiny_arrow_right(
                &mut pm,
                10.0,
                row_y + row_h * 0.5,
                6.0,
                if is_editing { AMBER_MODE } else { ACCENT_BLUE },
            );
        }

        let name_x = 20.0;
        let right_w = if is_sel && is_editing { 78.0 } else { 46.0 };
        let max_chars = if is_sel && is_editing { 9 } else { 11 };
        let name = truncate_string(&item.name, max_chars);
        draw_text_in_rect(
            &mut pm,
            &name,
            if is_sel {
                FontKind::MonoBold
            } else {
                FontKind::MonoRegular
            },
            11.8,
            if is_sel {
                (255, 255, 255, 255)
            } else {
                (148, 163, 184, 255)
            },
            RectF::new(name_x, row_y, w - name_x - right_w - 8.0, row_h),
            HAlign::Left,
            true,
        );

        let right_rect = RectF::new(w - right_w - 8.0, row_y, right_w, row_h);
        if item.is_muted {
            if is_sel && is_editing {
                draw_text_in_rect(
                    &mut pm,
                    &format!("[M] ({seconds_remaining}s)"),
                    FontKind::MonoBold,
                    10.2,
                    MUTE_RED,
                    right_rect,
                    HAlign::Right,
                    false,
                );
            } else {
                draw_text_in_rect(
                    &mut pm,
                    "[M]",
                    FontKind::MonoBold,
                    11.5,
                    MUTE_RED,
                    right_rect,
                    HAlign::Right,
                    false,
                );
            }
        } else if is_sel && is_editing {
            draw_text_in_rect(
                &mut pm,
                &format!("{}% ({seconds_remaining}s)", item.volume_percent),
                FontKind::MonoBold,
                10.2,
                (251, 191, 36, 255),
                right_rect,
                HAlign::Right,
                false,
            );
        } else {
            draw_text_in_rect(
                &mut pm,
                &format!("{}%", item.volume_percent),
                if is_sel {
                    FontKind::MonoBold
                } else {
                    FontKind::MonoRegular
                },
                10.8,
                if is_sel {
                    ACCENT_BLUE
                } else {
                    (148, 163, 184, 255)
                },
                right_rect,
                HAlign::Right,
                false,
            );
        }
    }

    if start_idx > 0 {
        draw_tiny_arrow_up(&mut pm, w - 11.0, 5.0, 5.5, (100, 116, 139, 255));
    }
    if start_idx + visible_count < total {
        draw_tiny_arrow_down(&mut pm, w - 11.0, h - 10.0, 5.5, (100, 116, 139, 255));
    }

    to_data_uri(&pm)
}

pub fn render_capture_active_keypad(
    group_name: &str,
    main_title: &str,
    pill_text: &str,
    mode_state: &str,
    meter_level: f32,
    is_connected: bool,
) -> String {
    let mut pm = new_canvas(KEYPAD_WIDTH, KEYPAD_HEIGHT, BG_COLOR);
    let w = KEYPAD_WIDTH as f32;
    let h = KEYPAD_HEIGHT as f32;

    if !is_connected {
        render_offline(&mut pm, w, h);
        return to_data_uri(&pm);
    }

    let (border_col, accent_col) = match mode_state {
        "live" | "added" => (ACTIVE_GREEN, ACTIVE_GREEN),
        "removed" => (MUTE_RED, MUTE_RED),
        "error" => (AMBER_MODE, AMBER_MODE),
        _ => (CARD_BORDER, ACCENT_BLUE),
    };

    fill_round_rect(&mut pm, 3.0, 3.0, w - 6.0, h - 6.0, 9.0, CARD_BG);
    stroke_round_rect(
        &mut pm,
        3.0,
        3.0,
        w - 6.0,
        h - 6.0,
        9.0,
        if mode_state == "idle" { 1.2 } else { 1.7 },
        border_col,
    );

    let tag = if group_name.is_empty() {
        "DEFAULT".to_string()
    } else {
        group_name.to_uppercase()
    };
    draw_text_in_rect(
        &mut pm,
        &truncate_string(&tag, 12),
        FontKind::UiBold,
        6.5,
        accent_col,
        RectF::new(6.0, 9.0, w - 12.0, 13.0),
        HAlign::Center,
        true,
    );

    if mode_state == "idle" {
        stroke_circle(&mut pm, w * 0.5, 38.0, 12.0, 1.8, ACCENT_BLUE);
        fill_circle(&mut pm, w * 0.5, 38.0, 5.0, ACCENT_BLUE);
        draw_text_in_rect(
            &mut pm,
            &truncate_string(main_title, 11),
            FontKind::UiBold,
            8.2,
            TEXT_WHITE,
            RectF::new(6.0, 53.0, w - 12.0, 16.0),
            HAlign::Center,
            true,
        );
    } else {
        let t_col = if mode_state == "removed" {
            accent_col
        } else {
            TEXT_WHITE
        };
        draw_text_in_rect(
            &mut pm,
            &truncate_string(main_title, 11),
            FontKind::UiBold,
            9.6,
            t_col,
            RectF::new(6.0, 26.0, w - 12.0, 24.0),
            HAlign::Center,
            true,
        );
        if mode_state == "live" {
            draw_obs_meter_bar_horizontal(
                &mut pm,
                RectF::new(10.0, 54.0, w - 20.0, 7.0),
                meter_level,
                1.0,
                false,
                false,
                3.5,
            );
        }
    }

    let pill_rect = RectF::new(16.0, 72.0, w - 32.0, 17.0);
    let pill_bg = if mode_state == "idle" {
        with_alpha(ACCENT_BLUE, 40)
    } else {
        accent_col
    };
    let pill_fg = if mode_state == "idle" {
        ACCENT_BLUE
    } else if mode_state == "error" {
        (15, 20, 30, 255)
    } else {
        TEXT_WHITE
    };
    fill_round_rect(&mut pm, pill_rect.x, pill_rect.y, pill_rect.w, pill_rect.h, 8.0, pill_bg);
    draw_text_in_rect(&mut pm, pill_text, FontKind::UiBold, 6.5, pill_fg, pill_rect, HAlign::Center, false);

    to_data_uri(&pm)
}

#[allow(clippy::too_many_arguments)]
pub fn render_companion_keypad(
    title: &str,
    subtitle: &str,
    volume_percent: i32,
    tick_position: f32,
    is_muted: bool,
    meter_level: f32,
    is_connected: bool,
    is_edit_mode: bool,
) -> String {
    let mut pm = new_canvas(KEYPAD_WIDTH, KEYPAD_HEIGHT, BG_COLOR);
    let w = KEYPAD_WIDTH as f32;
    let h = KEYPAD_HEIGHT as f32;

    if !is_connected {
        render_offline(&mut pm, w, h);
        return to_data_uri(&pm);
    }

    let border_col = if is_edit_mode {
        AMBER_MODE
    } else if is_muted {
        MUTE_RED
    } else {
        CARD_BORDER
    };
    fill_round_rect(&mut pm, 3.0, 3.0, w - 6.0, h - 6.0, 9.0, CARD_BG);
    stroke_round_rect(
        &mut pm,
        3.0,
        3.0,
        w - 6.0,
        h - 6.0,
        9.0,
        if is_edit_mode {
            1.8
        } else if is_muted {
            1.5
        } else {
            1.1
        },
        border_col,
    );

    let tag = if is_edit_mode {
        "EDITING".to_string()
    } else if subtitle.is_empty() {
        "FOCUS".to_string()
    } else {
        subtitle.to_uppercase()
    };
    let tag_col = if is_edit_mode { AMBER_MODE } else { ACCENT_BLUE };
    draw_text_in_rect(
        &mut pm,
        &truncate_string(&tag, 9),
        FontKind::UiBold,
        6.2,
        tag_col,
        RectF::new(8.0, 8.0, 52.0, 13.0),
        HAlign::Left,
        true,
    );

    let pill_rect = RectF::new(w - 36.0, 8.0, 28.0, 13.0);
    let pill_bg = if is_muted {
        MUTE_RED
    } else if is_edit_mode {
        AMBER_MODE
    } else {
        ACTIVE_GREEN
    };
    let pill_fg = if is_edit_mode && !is_muted {
        (15, 20, 30, 255)
    } else {
        TEXT_WHITE
    };
    let pill_txt = if is_muted {
        "MUTE"
    } else if is_edit_mode {
        "EDIT"
    } else {
        "ON"
    };
    fill_round_rect(&mut pm, pill_rect.x, pill_rect.y, pill_rect.w, pill_rect.h, 6.0, pill_bg);
    draw_text_in_rect(&mut pm, pill_txt, FontKind::UiBold, 5.5, pill_fg, pill_rect, HAlign::Center, false);

    draw_text_in_rect(
        &mut pm,
        &truncate_string(title, 11),
        FontKind::UiBold,
        10.0,
        if is_muted { MUTE_RED } else { TEXT_WHITE },
        RectF::new(7.0, 26.0, w - 14.0, 24.0),
        HAlign::Center,
        true,
    );

    draw_obs_meter_bar_horizontal(
        &mut pm,
        RectF::new(9.0, 55.0, w - 18.0, 8.0),
        meter_level,
        tick_position,
        is_muted,
        true,
        4.0,
    );

    let vol_txt = if is_muted {
        "MUTED".to_string()
    } else {
        format!("{volume_percent}%")
    };
    let vol_col = if is_muted {
        MUTE_RED
    } else if is_edit_mode {
        AMBER_MODE
    } else {
        TEXT_WHITE
    };
    draw_text_in_rect(
        &mut pm,
        &vol_txt,
        FontKind::UiBold,
        13.0,
        vol_col,
        RectF::new(6.0, 68.0, w - 12.0, 22.0),
        HAlign::Center,
        false,
    );

    to_data_uri(&pm)
}

pub fn render_keypad(
    title: &str,
    subtitle: &str,
    _volume_percent: i32,
    is_muted: bool,
    is_connected: bool,
) -> String {
    let mut pm = new_canvas(KEYPAD_WIDTH, KEYPAD_HEIGHT, BG_COLOR);
    let w = KEYPAD_WIDTH as f32;
    let h = KEYPAD_HEIGHT as f32;

    if !is_connected {
        render_offline(&mut pm, w, h);
        return to_data_uri(&pm);
    }

    let border_col = if is_muted { MUTE_RED } else { ACTIVE_GREEN };
    fill_round_rect(&mut pm, 4.0, 4.0, w - 8.0, h - 8.0, 10.0, CARD_BG);
    stroke_round_rect(&mut pm, 4.0, 4.0, w - 8.0, h - 8.0, 10.0, 1.5, border_col);

    draw_text_in_rect(
        &mut pm,
        &truncate_string(subtitle, 12),
        FontKind::UiRegular,
        7.5,
        TEXT_MUTED,
        RectF::new(6.0, 10.0, w - 12.0, 14.0),
        HAlign::Center,
        true,
    );
    draw_text_in_rect(
        &mut pm,
        &truncate_string(title, 11),
        FontKind::UiBold,
        9.5,
        TEXT_WHITE,
        RectF::new(6.0, 26.0, w - 12.0, 28.0),
        HAlign::Center,
        true,
    );

    let badge_rect = RectF::new(14.0, 58.0, w - 28.0, 18.0);
    fill_round_rect(&mut pm, badge_rect.x, badge_rect.y, badge_rect.w, badge_rect.h, 9.0, border_col);
    draw_text_in_rect(
        &mut pm,
        if is_muted { "MUTED" } else { "LIVE" },
        FontKind::UiBold,
        8.5,
        TEXT_WHITE,
        badge_rect,
        HAlign::Center,
        false,
    );

    to_data_uri(&pm)
}

pub fn render_multi_meter(items: &[MultiMeterItem], opts: &MultiMeterOptions, is_connected: bool) -> String {
    let pm = render_multi_meter_pixmap(items, opts, is_connected);
    to_data_uri(&pm)
}

pub fn render_multi_meter_pixmap(
    items: &[MultiMeterItem],
    opts: &MultiMeterOptions,
    is_connected: bool,
) -> Pixmap {
    let width = if opts.is_knob { KNOB_WIDTH } else { KEYPAD_WIDTH };
    let height = if opts.is_knob { KNOB_HEIGHT } else { KEYPAD_HEIGHT };
    let w = width as f32;
    let h = height as f32;
    let mut pm = new_canvas(width, height, BG_COLOR);

    if !is_connected {
        render_offline(&mut pm, w, h);
        return pm;
    }

    let margin = if opts.is_knob { 2.0 } else { 3.0 };
    let card = RectF::new(margin, margin, w - margin * 2.0, h - margin * 2.0);
    let card_r = if opts.is_knob { 7.0 } else { 9.0 };
    let border_col = if opts.is_editing {
        AMBER_MODE
    } else if opts.all_muted_visual {
        MUTE_RED
    } else {
        CARD_BORDER
    };
    let border_w = if opts.is_editing {
        1.8
    } else if opts.all_muted_visual {
        1.5
    } else {
        1.1
    };
    fill_round_rect(&mut pm, card.x, card.y, card.w, card.h, card_r, CARD_BG);
    stroke_round_rect(&mut pm, card.x, card.y, card.w, card.h, card_r, border_w, border_col);

    if items.is_empty() {
        draw_text_in_rect(
            &mut pm,
            "No Sources",
            FontKind::UiBold,
            if opts.is_knob { 9.5 } else { 8.0 },
            TEXT_MUTED,
            RectF::new(0.0, h * 0.25, w, h * 0.3),
            HAlign::Center,
            false,
        );
        draw_text_in_rect(
            &mut pm,
            "Select in PI",
            FontKind::UiRegular,
            if opts.is_knob { 7.5 } else { 6.5 },
            TEXT_MUTED,
            RectF::new(0.0, h * 0.52, w, h * 0.2),
            HAlign::Center,
            false,
        );
        return pm;
    }

    let sel_idx = opts.selected_index.min(items.len() - 1);
    if opts.orientation.eq_ignore_ascii_case("vertical") {
        render_multi_meter_vertical(&mut pm, card, items, opts, sel_idx);
    } else {
        render_multi_meter_horizontal(&mut pm, card, items, opts, sel_idx);
    }

    if opts.is_knob && !opts.subfolder_header.is_empty() {
        let crumb = format!("‹ {}", truncate_string(&opts.subfolder_header, 14));
        let cw = (measure_text_px(&crumb, FontKind::UiBold, 6.8) + 8.0).min(115.0);
        let c_rect = RectF::new(card.x + 5.0, card.y + 3.0, cw, 13.0);
        fill_round_rect(&mut pm, c_rect.x, c_rect.y, c_rect.w, c_rect.h, 5.0, with_alpha(ACCENT_BLUE, 40));
        draw_text_in_rect(&mut pm, &crumb, FontKind::UiBold, 6.8, ACCENT_BLUE, c_rect, HAlign::Center, false);
    }

    if opts.is_knob && opts.is_editing {
        let active = &items[sel_idx];
        let edit_txt = format!("{}% · {}s", active.volume_percent, opts.edit_remaining_seconds);
        let pw = measure_text_px(&edit_txt, FontKind::UiBold, 6.8) + 10.0;
        let p_rect = RectF::new(card.right() - pw - 4.0, card.y + 3.0, pw, 13.0);
        fill_round_rect(&mut pm, p_rect.x, p_rect.y, p_rect.w, p_rect.h, 6.0, with_alpha(AMBER_MODE, 230));
        draw_text_in_rect(
            &mut pm,
            &edit_txt,
            FontKind::UiBold,
            6.8,
            (15, 20, 30, 255),
            p_rect,
            HAlign::Center,
            false,
        );
    }

    pm
}

fn resolve_effective_vol_position(pos: &str, text_align: &str, is_compact_h: bool, is_vertical: bool) -> String {
    let p = pos.trim();
    if p.is_empty() || p.eq_ignore_ascii_case("opposite") {
        if is_vertical {
            return "aboveBar".to_string();
        }
        if is_compact_h {
            return "barRight".to_string();
        }
        return if text_align.eq_ignore_ascii_case("right") {
            "left".to_string()
        } else {
            "right".to_string()
        };
    }
    p.to_string()
}

fn vol_text_color(is_muted: bool, is_selected: bool) -> (u8, u8, u8, u8) {
    if is_muted {
        MUTE_RED
    } else if is_selected {
        (205, 234, 255, 255)
    } else {
        (155, 180, 208, 255)
    }
}

fn render_multi_meter_horizontal(
    pm: &mut Pixmap,
    card: RectF,
    items: &[MultiMeterItem],
    opts: &MultiMeterOptions,
    sel_idx: usize,
) {
    let total = items.len();
    let pad_x = if opts.is_knob { 7.0 } else { 6.0 };
    let has_top_strip = opts.is_knob && (opts.is_editing || !opts.subfolder_header.is_empty());
    let pad_y = if opts.is_knob {
        if has_top_strip { 18.0 } else { 6.0 }
    } else {
        5.0
    };
    let inner_x = card.x + pad_x;
    let inner_y = card.y + pad_y;
    let inner_w = card.w - pad_x * 2.0;
    let inner_h = card.h - pad_y - if opts.is_knob { 6.0 } else { 5.0 };

    let spacious_threshold = if opts.is_knob { 4 } else { 3 };
    let is_compact = match opts.layout_mode.as_str() {
        "compact" => true,
        "spacious" => false,
        _ => total > spacious_threshold,
    };

    let max_visible = if is_compact { 6 } else if opts.is_knob { 4 } else { 3 };
    let start_idx = if opts.is_knob && total > max_visible {
        sel_idx.saturating_sub(max_visible / 2).min(total - max_visible)
    } else {
        0
    };
    let visible_count = max_visible.min(total - start_idx);

    let row_gap = if is_compact {
        if opts.is_knob { 2.5 } else { 2.0 }
    } else if opts.is_knob {
        4.0
    } else {
        3.0
    };
    let row_h = (inner_h - row_gap * (visible_count - 1) as f32) / visible_count as f32;
    let total_block_h = visible_count as f32 * row_h + (visible_count - 1) as f32 * row_gap;
    let start_y = inner_y + ((inner_h - total_block_h) * 0.5).max(0.0);

    let align = parse_alignment(&opts.text_align);
    let arrow_zone = if opts.is_knob { 7.0 } else { 0.0 };
    let avail_cw = inner_w - arrow_zone;

    let font_scale = opts.label_font_scale.clamp(75, 160) as f32 / 100.0;
    let vol_font_scale = opts.volume_percent_font_scale.clamp(70, 160) as f32 / 100.0;
    let mut show_vol = opts.show_volume_percent;
    let vol_pos = resolve_effective_vol_position(&opts.volume_percent_position, &opts.text_align, is_compact, false);
    let is_vol_left = vol_pos.eq_ignore_ascii_case("left");
    let is_vol_right = vol_pos.eq_ignore_ascii_case("right");
    let is_vol_before = vol_pos.eq_ignore_ascii_case("beforeName");
    let is_vol_after = vol_pos.eq_ignore_ascii_case("afterName");
    let is_vol_bar_right = vol_pos.eq_ignore_ascii_case("barRight");

    let base_compact_sz = if opts.is_knob {
        (row_h * 0.44).clamp(6.8, 9.0)
    } else {
        (row_h * 0.46).clamp(6.0, 7.6)
    };
    let compact_font_sz = (base_compact_sz * font_scale).clamp(5.2, (row_h * 0.72).max(6.5));

    let mut measured_label_w = 0.0f32;
    if is_compact {
        for k in 0..visible_count {
            let lbl = truncate_compact_label(&items[start_idx + k].name, &opts.label_truncate_mode);
            let mw = measure_text_px(&lbl, FontKind::MonoBold, compact_font_sz);
            if mw > measured_label_w {
                measured_label_w = mw;
            }
        }
        let max_cap = if opts.is_knob { 62.0 } else { 44.0 };
        let min_cap = if opts.label_truncate_mode == "firstChar" { 7.0 } else { 16.0 };
        measured_label_w = (measured_label_w + 1.0).clamp(min_cap, max_cap);
    }

    let mut vol_font_sz = 0.0f32;
    let mut max_vol_w = 0.0f32;
    let vol_gap = if opts.is_knob { 4.0 } else { 3.0 };
    if show_vol {
        vol_font_sz = if !is_compact {
            let base = if is_vol_bar_right {
                if opts.is_knob { (row_h * 0.25).clamp(6.4, 8.6) } else { (row_h * 0.25).clamp(5.8, 7.6) }
            } else if opts.is_knob {
                (row_h * 0.28).clamp(6.8, 9.4)
            } else {
                (row_h * 0.27).clamp(6.2, 8.2)
            };
            (base * vol_font_scale).clamp(5.4, if opts.is_knob { 16.0 } else { 13.5 })
        } else {
            let base = if opts.is_knob {
                (row_h * 0.40).clamp(6.0, 8.4)
            } else {
                (row_h * 0.42).clamp(5.4, 7.0)
            };
            (base * vol_font_scale).clamp(4.9, (row_h * 0.70).max(6.2))
        };

        let vk = if is_compact { FontKind::MonoBold } else { FontKind::UiBold };
        for k in 0..visible_count {
            let vt = format!("{}%", items[start_idx + k].volume_percent);
            let mw = measure_text_px(&vt, vk, vol_font_sz);
            if mw > max_vol_w {
                max_vol_w = mw;
            }
        }
        max_vol_w += 1.5;

        if is_compact {
            let min_bar_w = if opts.is_knob { 22.0 } else { 14.0 };
            let gap_x = if opts.is_knob { 5.0 } else { 3.5 };
            if avail_cw - measured_label_w - gap_x - max_vol_w - vol_gap < min_bar_w {
                show_vol = false;
            }
        } else if is_vol_bar_right && avail_cw - max_vol_w - vol_gap < 22.0 {
            show_vol = false;
        }
    }

    for k in 0..visible_count {
        let idx = start_idx + k;
        let item = &items[idx];
        let is_sel = opts.is_knob && idx == sel_idx;
        let ry = start_y + k as f32 * (row_h + row_gap);

        if is_sel {
            let hl_col = if opts.is_editing {
                with_alpha(AMBER_MODE, 40)
            } else {
                with_alpha(ACTIVE_GREEN, 26)
            };
            fill_round_rect(pm, inner_x - 2.0, ry - 1.0, inner_w + 4.0, (row_h + 2.0).max(8.0), 4.0, hl_col);
            draw_tiny_arrow_right(
                pm,
                inner_x - 1.0,
                ry + row_h * 0.5,
                if is_compact { 5.2 } else { 6.2 },
                if opts.is_editing { AMBER_MODE } else { ACTIVE_GREEN },
            );
        }

        let cx = inner_x + arrow_zone;
        let cw = avail_cw;
        let vol_text = format!("{}%", item.volume_percent);
        let v_col = vol_text_color(item.is_muted, is_sel);

        if !is_compact {
            let base_name_sz = if opts.is_knob {
                (row_h * 0.33).clamp(7.5, 10.5)
            } else {
                (row_h * 0.32).clamp(6.8, 8.8)
            };
            let name_font_sz = (base_name_sz * font_scale).clamp(6.0, if opts.is_knob { 18.0 } else { 15.0 });
            let header_max = if show_vol && !is_vol_bar_right {
                name_font_sz.max(vol_font_sz)
            } else {
                name_font_sz
            };
            let max_label_h = row_h * 0.68;
            let label_h = (header_max * 1.48).clamp(15.0_f32.min(row_h * 0.54), max_label_h);
            let bar_h = (row_h - label_h - 3.0).clamp(4.5, if opts.is_knob { 8.5 } else { 7.0 });
            let bar_y = ry + label_h + ((row_h - label_h - bar_h) * 0.5).max(1.0);

            let n_kind = if is_sel { FontKind::UiBold } else { FontKind::UiRegular };
            let n_col = if item.is_muted { MUTE_RED } else { TEXT_WHITE };
            let v_kind = if is_sel { FontKind::UiBold } else { FontKind::UiRegular };

            if show_vol && is_vol_bar_right {
                draw_text_in_rect(pm, &item.name, n_kind, name_font_sz, n_col, RectF::new(cx, ry, cw, label_h), align, true);
                let bar_w = (cw - max_vol_w - vol_gap).max(16.0);
                draw_obs_meter_bar_horizontal(
                    pm,
                    RectF::new(cx, bar_y, bar_w, bar_h),
                    item.meter_level,
                    item.volume_tick_position,
                    item.is_muted,
                    opts.show_volume_tick,
                    bar_h * 0.5,
                );
                let vh = (bar_h + 4.0).max(vol_font_sz * 1.45);
                let vy = bar_y + (bar_h - vh) * 0.5;
                draw_text_in_rect(
                    pm,
                    &vol_text,
                    v_kind,
                    vol_font_sz,
                    v_col,
                    RectF::new(cx + cw - max_vol_w - 1.0, vy, max_vol_w + 2.0, vh),
                    HAlign::Right,
                    false,
                );
            } else {
                if show_vol {
                    let this_vol_w = measure_text_px(&vol_text, v_kind, vol_font_sz) + 1.5;
                    if is_vol_left {
                        draw_text_in_rect(pm, &vol_text, v_kind, vol_font_sz, v_col, RectF::new(cx, ry, max_vol_w + 1.0, label_h), HAlign::Left, false);
                        draw_text_in_rect(pm, &item.name, n_kind, name_font_sz, n_col, RectF::new(cx + max_vol_w + vol_gap, ry, (cw - max_vol_w - vol_gap).max(10.0), label_h), align, true);
                    } else if is_vol_right {
                        draw_text_in_rect(pm, &item.name, n_kind, name_font_sz, n_col, RectF::new(cx, ry, (cw - max_vol_w - vol_gap).max(10.0), label_h), align, true);
                        draw_text_in_rect(pm, &vol_text, v_kind, vol_font_sz, v_col, RectF::new(cx + cw - max_vol_w - 1.0, ry, max_vol_w + 2.0, label_h), HAlign::Right, false);
                    } else {
                        let inline_gap = if opts.is_knob { 4.0 } else { 3.0 };
                        let max_name_w = (cw - this_vol_w - inline_gap).max(8.0);
                        let name_w = (measure_text_px(&item.name, n_kind, name_font_sz) + 1.0).min(max_name_w);
                        let total_w = name_w + inline_gap + this_vol_w;
                        let pair_x = match align {
                            HAlign::Center => cx + ((cw - total_w) * 0.5).max(0.0),
                            HAlign::Right => cx + (cw - total_w).max(0.0),
                            HAlign::Left => cx,
                        };
                        if is_vol_before {
                            draw_text_in_rect(pm, &vol_text, v_kind, vol_font_sz, v_col, RectF::new(pair_x, ry, this_vol_w + 1.0, label_h), HAlign::Left, false);
                            draw_text_in_rect(pm, &item.name, n_kind, name_font_sz, n_col, RectF::new(pair_x + this_vol_w + inline_gap, ry, max_name_w + 1.0, label_h), HAlign::Left, true);
                        } else {
                            draw_text_in_rect(pm, &item.name, n_kind, name_font_sz, n_col, RectF::new(pair_x, ry, name_w + 1.0, label_h), HAlign::Left, true);
                            draw_text_in_rect(pm, &vol_text, v_kind, vol_font_sz, v_col, RectF::new(pair_x + name_w + inline_gap, ry, this_vol_w + 2.0, label_h), HAlign::Left, false);
                        }
                    }
                } else {
                    draw_text_in_rect(pm, &item.name, n_kind, name_font_sz, n_col, RectF::new(cx, ry, cw, label_h), align, true);
                }

                draw_obs_meter_bar_horizontal(
                    pm,
                    RectF::new(cx, bar_y, cw, bar_h),
                    item.meter_level,
                    item.volume_tick_position,
                    item.is_muted,
                    opts.show_volume_tick,
                    bar_h * 0.5,
                );
            }
        } else {
            let gap_x = if opts.is_knob { 5.0 } else { 3.5 };
            let bar_h = (row_h * 0.56).clamp(4.0, if opts.is_knob { 8.5 } else { 6.5 });
            let bar_y = ry + (row_h - bar_h) * 0.5;
            let short_name = truncate_compact_label(&item.name, &opts.label_truncate_mode);
            let l_kind = if is_sel { FontKind::MonoBold } else { FontKind::MonoRegular };
            let l_col = if item.is_muted {
                MUTE_RED
            } else if is_sel {
                TEXT_WHITE
            } else {
                TEXT_MUTED
            };

            let mut bar_x = cx + measured_label_w + gap_x;
            let mut bar_w = (cw - measured_label_w - gap_x).max(14.0);

            if show_vol {
                let v_kind = if is_sel { FontKind::MonoBold } else { FontKind::MonoRegular };
                if is_vol_left {
                    draw_text_in_rect(pm, &vol_text, v_kind, vol_font_sz, v_col, RectF::new(cx, ry, max_vol_w + 1.0, row_h), HAlign::Left, false);
                    let lbl_x = cx + max_vol_w + vol_gap;
                    draw_text_in_rect(pm, &short_name, l_kind, compact_font_sz, l_col, RectF::new(lbl_x, ry, measured_label_w + 2.0, row_h), HAlign::Left, false);
                    bar_x = lbl_x + measured_label_w + gap_x;
                    bar_w = (cx + cw - bar_x).max(14.0);
                } else if is_vol_before {
                    let this_vol_w = measure_text_px(&vol_text, v_kind, vol_font_sz) + 1.5;
                    let this_lbl_w = measure_text_px(&short_name, l_kind, compact_font_sz) + 1.0;
                    let inline_gap = if opts.is_knob { 3.0 } else { 2.0 };
                    draw_text_in_rect(pm, &vol_text, v_kind, vol_font_sz, v_col, RectF::new(cx, ry, this_vol_w + 1.0, row_h), HAlign::Left, false);
                    draw_text_in_rect(pm, &short_name, l_kind, compact_font_sz, l_col, RectF::new(cx + this_vol_w + inline_gap, ry, this_lbl_w + 2.0, row_h), HAlign::Left, false);
                    bar_x = cx + (max_vol_w + vol_gap + measured_label_w).max(this_vol_w + inline_gap + this_lbl_w) + gap_x;
                    bar_w = (cx + cw - bar_x).max(14.0);
                } else if is_vol_after {
                    let this_lbl_w = measure_text_px(&short_name, l_kind, compact_font_sz) + 1.0;
                    let inline_gap = if opts.is_knob { 3.0 } else { 2.0 };
                    draw_text_in_rect(pm, &short_name, l_kind, compact_font_sz, l_col, RectF::new(cx, ry, this_lbl_w + 1.0, row_h), HAlign::Left, false);
                    draw_text_in_rect(pm, &vol_text, v_kind, vol_font_sz, v_col, RectF::new(cx + this_lbl_w + inline_gap, ry, max_vol_w + 2.0, row_h), HAlign::Left, false);
                    bar_x = cx + measured_label_w + inline_gap + max_vol_w + gap_x;
                    bar_w = (cx + cw - bar_x).max(14.0);
                } else {
                    draw_text_in_rect(pm, &short_name, l_kind, compact_font_sz, l_col, RectF::new(cx, ry, measured_label_w + 2.0, row_h), HAlign::Left, false);
                    bar_x = cx + measured_label_w + gap_x;
                    bar_w = (cw - measured_label_w - gap_x - max_vol_w - vol_gap).max(14.0);
                    draw_text_in_rect(pm, &vol_text, v_kind, vol_font_sz, v_col, RectF::new(cx + cw - max_vol_w - 1.0, ry, max_vol_w + 2.0, row_h), HAlign::Right, false);
                }
            } else {
                draw_text_in_rect(pm, &short_name, l_kind, compact_font_sz, l_col, RectF::new(cx, ry, measured_label_w + 2.0, row_h), HAlign::Left, false);
            }

            draw_obs_meter_bar_horizontal(
                pm,
                RectF::new(bar_x, bar_y, bar_w, bar_h),
                item.meter_level,
                item.volume_tick_position,
                item.is_muted,
                opts.show_volume_tick,
                bar_h * 0.5,
            );
        }
    }

    if opts.is_knob && total > max_visible {
        let s_col = with_alpha(TEXT_MUTED, 140);
        if start_idx > 0 {
            draw_tiny_arrow_up(pm, card.right() - 7.0, card.y + 3.0, 4.5, s_col);
        }
        if start_idx + visible_count < total {
            draw_tiny_arrow_down(pm, card.right() - 7.0, card.bottom() - 7.0, 4.5, s_col);
        }
    }
}

fn render_multi_meter_vertical(
    pm: &mut Pixmap,
    card: RectF,
    items: &[MultiMeterItem],
    opts: &MultiMeterOptions,
    sel_idx: usize,
) {
    let total = items.len();
    let pad_x = if opts.is_knob { 7.0 } else { 5.0 };
    let has_top_strip = opts.is_knob && (opts.is_editing || !opts.subfolder_header.is_empty());
    let pad_top = if opts.is_knob {
        if has_top_strip { 18.0 } else { 7.0 }
    } else {
        6.0
    };
    let pad_bottom = if opts.is_knob { 6.0 } else { 5.0 };

    let inner_x = card.x + pad_x;
    let inner_y = card.y + pad_top;
    let inner_w = card.w - pad_x * 2.0;
    let inner_h = card.h - pad_top - pad_bottom;

    let spacious_threshold = if opts.is_knob { 5 } else { 3 };
    let is_compact = match opts.layout_mode.as_str() {
        "compact" => true,
        "spacious" => false,
        _ => total > spacious_threshold,
    };

    let max_visible = if is_compact {
        if opts.is_knob { 8 } else { 6 }
    } else if opts.is_knob {
        5
    } else {
        3
    };
    let start_idx = if opts.is_knob && total > max_visible {
        sel_idx.saturating_sub(max_visible / 2).min(total - max_visible)
    } else {
        0
    };
    let visible_count = max_visible.min(total - start_idx);

    let col_gap = if is_compact {
        if opts.is_knob { 4.0 } else { 2.5 }
    } else if opts.is_knob {
        6.0
    } else {
        5.0
    };
    let col_w = (inner_w - col_gap * (visible_count - 1) as f32) / visible_count as f32;
    let arrow_reserve = if opts.is_knob { 7.0 } else { 0.0 };
    let font_scale = opts.label_font_scale.clamp(75, 160) as f32 / 100.0;
    let vol_font_scale = opts.volume_percent_font_scale.clamp(70, 160) as f32 / 100.0;

    let vol_pos = resolve_effective_vol_position(&opts.volume_percent_position, &opts.text_align, false, true);
    let vol_below = vol_pos.eq_ignore_ascii_case("beforeName") || vol_pos.eq_ignore_ascii_case("afterName");
    let vol_after = vol_pos.eq_ignore_ascii_case("afterName");

    let base_vol_sz = if is_compact {
        if opts.is_knob { 5.8 } else { 5.0 }
    } else if opts.is_knob {
        6.8
    } else {
        5.8
    };
    let vol_font_sz = (base_vol_sz * vol_font_scale).clamp(4.8, if opts.is_knob { 11.5 } else { 9.5 });

    let show_vol = opts.show_volume_percent && col_w >= if opts.is_knob { 19.0 } else { 17.0 };
    let vol_band_h = if show_vol {
        (vol_font_sz * 1.55).clamp(9.0, if opts.is_knob { 17.0 } else { 14.0 })
    } else {
        0.0
    };

    let base_label_h = if is_compact {
        if opts.is_knob { 14.0 } else { 12.0 }
    } else if opts.is_knob {
        17.0
    } else {
        14.0
    };
    let label_h = (base_label_h * if font_scale > 1.0 { font_scale.min(1.45) } else { 1.0 })
        .clamp(11.0, if opts.is_knob { 25.0 } else { 20.0 });
    let top_vol_gap = if opts.is_knob && show_vol && !vol_below { 2.0 } else { 0.0 };
    let top_vol_h = if show_vol && !vol_below { vol_band_h + top_vol_gap } else { 0.0 };
    let bot_vol_h = if show_vol && vol_below { vol_band_h + 1.0 } else { 0.0 };

    let bar_top = inner_y + arrow_reserve + top_vol_h;
    let bar_h = (inner_h - arrow_reserve - top_vol_h - label_h - bot_vol_h - 3.0).max(14.0);
    let align = parse_alignment(&opts.text_align);

    for k in 0..visible_count {
        let idx = start_idx + k;
        let item = &items[idx];
        let is_sel = opts.is_knob && idx == sel_idx;
        let col_x = inner_x + k as f32 * (col_w + col_gap);

        if is_sel {
            let hl_col = if opts.is_editing {
                with_alpha(AMBER_MODE, 40)
            } else {
                with_alpha(ACTIVE_GREEN, 26)
            };
            fill_round_rect(pm, col_x - 2.0, inner_y - 1.0, col_w + 4.0, inner_h + 2.0, 4.0, hl_col);
            draw_tiny_arrow_down(
                pm,
                col_x + col_w * 0.5,
                inner_y,
                5.5,
                if opts.is_editing { AMBER_MODE } else { ACTIVE_GREEN },
            );
        }

        let v_kind = if is_compact {
            if is_sel { FontKind::MonoBold } else { FontKind::MonoRegular }
        } else if is_sel {
            FontKind::UiBold
        } else {
            FontKind::UiRegular
        };
        let v_col = vol_text_color(item.is_muted, is_sel);
        let vol_text = format!("{}%", item.volume_percent);

        if show_vol && !vol_below {
            draw_text_in_rect(
                pm,
                &vol_text,
                v_kind,
                vol_font_sz,
                v_col,
                RectF::new(col_x - 3.0, inner_y + arrow_reserve + top_vol_gap - 1.0, col_w + 6.0, vol_band_h),
                align,
                false,
            );
        }

        let bar_w = if is_compact {
            (col_w * 0.56).clamp(5.0, 11.0)
        } else {
            (col_w * 0.42).clamp(7.0, if opts.is_knob { 13.0 } else { 11.0 })
        };
        let bar_x = col_x + (col_w - bar_w) * 0.5;
        draw_obs_meter_bar_vertical(
            pm,
            RectF::new(bar_x, bar_top, bar_w, bar_h),
            item.meter_level,
            item.volume_tick_position,
            item.is_muted,
            opts.show_volume_tick,
            bar_w * 0.5,
        );

        let lbl = if !is_compact {
            let max_len = if opts.is_knob { 7 } else { 5 };
            if item.name.chars().count() <= max_len {
                item.name.clone()
            } else {
                truncate_compact_label(&item.name, &opts.label_truncate_mode)
            }
        } else {
            truncate_compact_label(&item.name, &opts.label_truncate_mode)
        };

        let base_sz = if is_compact {
            if opts.is_knob { 6.2 } else { 5.4 }
        } else if opts.is_knob {
            7.8
        } else {
            6.6
        };
        let font_sz = (base_sz * font_scale).clamp(5.0, if opts.is_knob { 12.5 } else { 10.5 });
        let l_kind = if is_compact {
            if is_sel { FontKind::MonoBold } else { FontKind::MonoRegular }
        } else if is_sel {
            FontKind::UiBold
        } else {
            FontKind::UiRegular
        };
        let l_col = if item.is_muted {
            MUTE_RED
        } else if is_sel {
            TEXT_WHITE
        } else {
            TEXT_MUTED
        };

        if show_vol && vol_below {
            if vol_after {
                draw_text_in_rect(pm, &lbl, l_kind, font_sz, l_col, RectF::new(col_x - 2.0, bar_top + bar_h + 1.0, col_w + 4.0, label_h), align, false);
                draw_text_in_rect(pm, &vol_text, v_kind, vol_font_sz, v_col, RectF::new(col_x - 3.0, bar_top + bar_h + label_h, col_w + 6.0, vol_band_h), align, false);
            } else {
                draw_text_in_rect(pm, &vol_text, v_kind, vol_font_sz, v_col, RectF::new(col_x - 3.0, bar_top + bar_h + 1.0, col_w + 6.0, vol_band_h), align, false);
                draw_text_in_rect(pm, &lbl, l_kind, font_sz, l_col, RectF::new(col_x - 2.0, bar_top + bar_h + vol_band_h, col_w + 4.0, label_h), align, false);
            }
        } else {
            draw_text_in_rect(pm, &lbl, l_kind, font_sz, l_col, RectF::new(col_x - 2.0, bar_top + bar_h + 2.0, col_w + 4.0, label_h), align, false);
        }
    }

    if opts.is_knob && total > max_visible {
        let s_col = with_alpha(TEXT_MUTED, 145);
        if start_idx > 0 {
            draw_tiny_arrow_left(pm, card.x + 1.0, card.y + inner_h * 0.5, 5.0, s_col);
        }
        if start_idx + visible_count < total {
            draw_tiny_arrow_right(pm, card.right() - 6.0, card.y + inner_h * 0.5, 5.0, s_col);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_curves_and_dbfs_match_csharp() {
        assert!((slider_to_gain(0.5, Some("Linear")) - 0.5).abs() < 1e-6);
        assert!((slider_to_gain(0.5, Some("Quadratic")) - 0.25).abs() < 1e-6);
        assert!((slider_to_gain(0.5, Some("Cubic")) - 0.125).abs() < 1e-6);
        assert!((slider_to_gain(0.5, Some("OBS")) - 0.125).abs() < 1e-6);
        assert_eq!(amplitude_to_meter_level(0.0), 0.0);
        assert!((amplitude_to_meter_level(1.0) - 1.0).abs() < 1e-5);
        assert!((amplitude_to_meter_level(0.1) - (40.0 / 60.0)).abs() < 1e-4);
        assert_eq!(volume_percent_to_meter_ceiling(0, Some("Quadratic")), 0.0);
        assert_eq!(volume_percent_to_meter_ceiling(100, Some("Quadratic")), 1.0);
        assert!((volume_percent_to_meter_ceiling(50, Some("Quadratic")) - 0.7993).abs() < 0.01);
    }

    #[test]
    fn truncate_compact_label_all_modes() {
        assert_eq!(truncate_compact_label("Spotify", "firstChar"), "S");
        assert_eq!(truncate_compact_label("Spotify", "threeDot"), "Spo.");
        assert_eq!(truncate_compact_label("Spotify", "fourDot"), "Spot.");
        assert_eq!(truncate_compact_label("Spotify", "fourCut"), "Spot");
        assert_eq!(truncate_compact_label("Mic", "threeDot"), "Mic");
        assert_eq!(truncate_compact_label("Game", "fourDot"), "Game");
    }

    #[test]
    fn render_contact_sheet_png_is_valid() {
        let items = vec![
            MultiMeterItem {
                name: "Microphone".into(),
                volume_percent: 85,
                volume_tick_position: volume_percent_to_meter_ceiling(85, Some("Quadratic")),
                is_muted: false,
                meter_level: 0.72,
            },
            MultiMeterItem {
                name: "Spotify".into(),
                volume_percent: 30,
                volume_tick_position: volume_percent_to_meter_ceiling(30, Some("Quadratic")),
                is_muted: false,
                meter_level: 0.42,
            },
            MultiMeterItem {
                name: "Discord".into(),
                volume_percent: 100,
                volume_tick_position: 1.0,
                is_muted: true,
                meter_level: 0.0,
            },
        ];
        let opts = MultiMeterOptions {
            is_knob: true,
            orientation: "horizontal".into(),
            layout_mode: "auto".into(),
            text_align: "left".into(),
            label_truncate_mode: "threeDot".into(),
            label_font_scale: 100,
            show_volume_percent: true,
            volume_percent_position: "opposite".into(),
            volume_percent_font_scale: 100,
            show_volume_tick: true,
            selected_index: 0,
            is_editing: true,
            edit_remaining_seconds: 4,
            all_muted_visual: false,
            subfolder_header: "Games".into(),
        };
        let uri = render_multi_meter(&items, &opts, true);
        assert!(uri.starts_with("data:image/png;base64,"));
        let decoded = BASE64.decode(&uri["data:image/png;base64,".len()..]).unwrap();
        assert_eq!(&decoded[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn emit_sample_pngs_if_requested() {
        let Ok(out_dir) = std::env::var("WEWILL_RENDER_SAMPLES") else {
            return;
        };
        let dir = std::path::Path::new(&out_dir);
        let _ = std::fs::create_dir_all(dir);
        let save_uri = |name: &str, uri: String| {
            let b64 = uri.strip_prefix("data:image/png;base64,").unwrap();
            let bytes = BASE64.decode(b64).unwrap();
            std::fs::write(dir.join(name), bytes).unwrap();
        };

        let sample_3 = vec![
            MultiMeterItem { name: "Microphone".into(), volume_percent: 85, volume_tick_position: volume_percent_to_meter_ceiling(85, Some("Quadratic")), is_muted: false, meter_level: 0.72 },
            MultiMeterItem { name: "Spotify".into(), volume_percent: 30, volume_tick_position: volume_percent_to_meter_ceiling(30, Some("Quadratic")), is_muted: false, meter_level: 0.42 },
            MultiMeterItem { name: "Discord".into(), volume_percent: 100, volume_tick_position: 1.0, is_muted: true, meter_level: 0.0 },
        ];
        let sample_6 = vec![
            MultiMeterItem { name: "Microphone".into(), volume_percent: 90, volume_tick_position: volume_percent_to_meter_ceiling(90, Some("Quadratic")), is_muted: false, meter_level: 0.78 },
            MultiMeterItem { name: "Deadlock".into(), volume_percent: 70, volume_tick_position: volume_percent_to_meter_ceiling(70, Some("Quadratic")), is_muted: false, meter_level: 0.61 },
            MultiMeterItem { name: "Spotify".into(), volume_percent: 25, volume_tick_position: volume_percent_to_meter_ceiling(25, Some("Quadratic")), is_muted: false, meter_level: 0.35 },
            MultiMeterItem { name: "Discord".into(), volume_percent: 100, volume_tick_position: 1.0, is_muted: true, meter_level: 0.0 },
            MultiMeterItem { name: "Chrome".into(), volume_percent: 55, volume_tick_position: volume_percent_to_meter_ceiling(55, Some("Quadratic")), is_muted: false, meter_level: 0.49 },
            MultiMeterItem { name: "Telegram".into(), volume_percent: 80, volume_tick_position: volume_percent_to_meter_ceiling(80, Some("Quadratic")), is_muted: false, meter_level: 0.22 },
        ];
        let base_opts = |is_knob: bool, ori: &str, vol: bool| MultiMeterOptions {
            is_knob,
            orientation: ori.into(),
            layout_mode: "auto".into(),
            text_align: "left".into(),
            label_truncate_mode: "threeDot".into(),
            label_font_scale: 100,
            show_volume_percent: vol,
            volume_percent_position: "opposite".into(),
            volume_percent_font_scale: 100,
            show_volume_tick: true,
            selected_index: 1,
            is_editing: false,
            edit_remaining_seconds: 4,
            all_muted_visual: false,
            subfolder_header: String::new(),
        };

        save_uri("rs_key_h_spacious_3.png", render_multi_meter(&sample_3, &base_opts(false, "horizontal", true), true));
        save_uri("rs_key_h_compact_6.png", render_multi_meter(&sample_6, &base_opts(false, "horizontal", true), true));
        save_uri("rs_key_v_obs_3.png", render_multi_meter(&sample_3, &base_opts(false, "vertical", true), true));
        save_uri("rs_knob_h_compact_6.png", render_multi_meter(&sample_6, &base_opts(true, "horizontal", true), true));
        let mut sub_opts = base_opts(true, "horizontal", true);
        sub_opts.is_editing = true;
        sub_opts.subfolder_header = "Games".into();
        save_uri("rs_knob_subfolder_edit.png", render_multi_meter(&sample_3, &sub_opts, true));
        save_uri("rs_knob_v_obs_6.png", render_multi_meter(&sample_6, &base_opts(true, "vertical", true), true));

        save_uri("rs_cap_idle.png", render_capture_active_keypad("Games", "ADD / REM", "FOCUS", "idle", 0.0, true));
        save_uri("rs_cap_live.png", render_capture_active_keypad("Games", "Deadlock", "STOP", "live", 0.65, true));
        save_uri("rs_companion_key.png", render_companion_keypad("Spotify", "MUSIC", 35, 0.56, false, 0.44, true, false));
        save_uri("rs_nav_tree.png", render_terminal_tree_knob("root/", &["mic/".into(), "Games/".into(), "Music/".into(), "Voice Chat/".into()], 1, Some(&[false, false, true, false]), true, ""));
        save_uri("rs_selector_flat.png", render_flat_list_knob(&[
            FlatListItem { name: "Microphone".into(), volume_percent: 85, is_muted: false },
            FlatListItem { name: "Spotify".into(), volume_percent: 30, is_muted: false },
            FlatListItem { name: "Discord".into(), volume_percent: 100, is_muted: true },
        ], 1, true, true, 4));
        save_uri("rs_knob_inline_vol.png", render_knob("Spotify", "Music", 30, false, 0.48, true, "VOL & MUTE", true, "Turn: Vol | 1x Mute | Exit: Repeat"));
        save_uri("rs_key_master.png", render_keypad("MASTER", "ALL GROUPS", 100, false, true));
    }
}
