use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, RichText, Rounding, Stroke, Vec2};

/// Embedded original logo PNG (`assets/logo_icon.png`).
pub const LOGO_ICON_PNG: &[u8] = include_bytes!("../../assets/logo_icon.png");

/// Embedded Vazirmatn Persian/Arabic fonts (SIL Open Font License 1.1).
const VAZIRMATN_REGULAR_TTF: &[u8] = include_bytes!("../../assets/Vazirmatn-Regular.ttf");
const VAZIRMATN_BOLD_TTF: &[u8] = include_bytes!("../../assets/Vazirmatn-Bold.ttf");

/// Default fallback accent when Windows DWM accent cannot be read.
pub const DEFAULT_FALLBACK_ACCENT: Color32 = Color32::from_rgb(0x64, 0xC8, 0x00);

/// Built-in accent color presets (default is `"System"`, tracking live Windows DWM accent).
pub const ACCENT_PRESETS: &[(&str, &str, Option<Color32>)] = &[
    ("System", "Windows Accent", None),
    ("WeWillGreen", "WeWill Green", Some(Color32::from_rgb(0x64, 0xC8, 0x00))),
    ("Blue", "Fluent Blue", Some(Color32::from_rgb(0x00, 0x78, 0xD4))),
    ("Purple", "Violet", Some(Color32::from_rgb(0x8B, 0x5C, 0xF6))),
    ("Cyan", "Cyan", Some(Color32::from_rgb(0x06, 0xB6, 0xD4))),
    ("Amber", "Amber", Some(Color32::from_rgb(0xF5, 0x9E, 0x0B))),
    ("Rose", "Rose", Some(Color32::from_rgb(0xF4, 0x3F, 0x5E))),
];

/// Snapshot of the host OS appearance used to detect live Windows theme/accent changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SystemThemeSnapshot {
    pub is_dark: bool,
    pub accent: Color32,
}

/// Reads the live Windows Dark/Light app preference and DWM Accent color.
pub fn read_system_theme() -> SystemThemeSnapshot {
    SystemThemeSnapshot {
        is_dark: read_windows_is_dark(),
        accent: read_windows_accent_color().unwrap_or(DEFAULT_FALLBACK_ACCENT),
    }
}

#[cfg(windows)]
fn read_registry_u32(subkey: &str, value_name: &str) -> Option<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
        REG_VALUE_TYPE,
    };

    let subkey_w: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
    let val_w: Vec<u16> = value_name.encode_utf16().chain(Some(0)).collect();
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut data: u32 = 0;
        let mut data_size: u32 = std::mem::size_of::<u32>() as u32;
        let mut value_type = REG_VALUE_TYPE::default();
        let status = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut value_type),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut data_size),
        );
        let _ = RegCloseKey(hkey);
        if status.is_ok() && value_type == REG_DWORD && data_size == 4 {
            Some(data)
        } else {
            None
        }
    }
}

#[cfg(windows)]
fn read_windows_is_dark() -> bool {
    // AppsUseLightTheme: 0 = Dark, 1 = Light.
    read_registry_u32(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    )
    .map(|v| v == 0)
    .unwrap_or(true)
}

#[cfg(not(windows))]
fn read_windows_is_dark() -> bool {
    true
}

#[cfg(windows)]
fn read_windows_accent_color() -> Option<Color32> {
    // DWM\AccentColor is stored as ABGR (0xAABBGGRR).
    if let Some(abgr) = read_registry_u32(r"Software\Microsoft\Windows\DWM", "AccentColor") {
        let r = (abgr & 0xFF) as u8;
        let g = ((abgr >> 8) & 0xFF) as u8;
        let b = ((abgr >> 16) & 0xFF) as u8;
        return Some(Color32::from_rgb(r, g, b));
    }
    // Fallback: DWM\ColorizationColor is stored as ARGB (0xAARRGGBB).
    if let Some(argb) = read_registry_u32(r"Software\Microsoft\Windows\DWM", "ColorizationColor") {
        let r = ((argb >> 16) & 0xFF) as u8;
        let g = ((argb >> 8) & 0xFF) as u8;
        let b = (argb & 0xFF) as u8;
        return Some(Color32::from_rgb(r, g, b));
    }
    None
}

#[cfg(not(windows))]
fn read_windows_accent_color() -> Option<Color32> {
    None
}

/// Resolves theme mode (`"System"`, `"Dark"`, `"Light"`) and accent preset against Windows settings.
pub fn resolve_palette(theme_mode: &str, accent_preset: &str, sys: SystemThemeSnapshot) -> Palette {
    let is_dark = if theme_mode.eq_ignore_ascii_case("Light") {
        false
    } else if theme_mode.eq_ignore_ascii_case("Dark") {
        true
    } else {
        sys.is_dark
    };

    let raw_accent = ACCENT_PRESETS
        .iter()
        .find(|(id, _, _)| id.eq_ignore_ascii_case(accent_preset))
        .and_then(|(_, _, color)| *color)
        .unwrap_or(sys.accent);

    Palette::build(is_dark, raw_accent)
}

/// Applies native Windows 10/11 dark/light mode, rounded corners, and matching caption bar color.
#[cfg(windows)]
pub fn apply_dwm_window_theme(title: &str, is_dark: bool, caption_bg: Color32) {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWCP_ROUND, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE,
    };
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

    let title_w: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    unsafe {
        if let Ok(hwnd) = FindWindowW(None, PCWSTR(title_w.as_ptr())) {
            if !hwnd.0.is_null() {
                let dark_val: i32 = if is_dark { 1 } else { 0 };
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    &dark_val as *const i32 as *const core::ffi::c_void,
                    std::mem::size_of::<i32>() as u32,
                );
                let corner_val: i32 = DWMWCP_ROUND.0;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &corner_val as *const i32 as *const core::ffi::c_void,
                    std::mem::size_of::<i32>() as u32,
                );
                // DWMWA_CAPTION_COLOR expects COLORREF (0x00BBGGRR).
                let colorref: u32 =
                    (caption_bg.r() as u32) | ((caption_bg.g() as u32) << 8) | ((caption_bg.b() as u32) << 16);
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_CAPTION_COLOR,
                    &colorref as *const u32 as *const core::ffi::c_void,
                    std::mem::size_of::<u32>() as u32,
                );
            }
        }
    }
}

#[cfg(not(windows))]
pub fn apply_dwm_window_theme(_title: &str, _is_dark: bool, _caption_bg: Color32) {}

fn shift_color(c: Color32, delta: f32) -> Color32 {
    let apply = |ch: u8| -> u8 {
        if delta >= 0.0 {
            let v = ch as f32 + (255.0 - ch as f32) * delta;
            v.clamp(0.0, 255.0).round() as u8
        } else {
            let v = ch as f32 * (1.0 + delta);
            v.clamp(0.0, 255.0).round() as u8
        }
    };
    Color32::from_rgb(apply(c.r()), apply(c.g()), apply(c.b()))
}

fn mix_color(base: Color32, tint: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| -> u8 {
        (a as f32 * (1.0 - t) + b as f32 * t).clamp(0.0, 255.0).round() as u8
    };
    Color32::from_rgb(
        mix(base.r(), tint.r()),
        mix(base.g(), tint.g()),
        mix(base.b(), tint.b()),
    )
}

pub fn contrast_text_for(bg: Color32) -> Color32 {
    // Perceived luminance (sRGB approximation) for crisp text on any Windows accent color.
    let lum = 0.2126 * (bg.r() as f32 / 255.0)
        + 0.7152 * (bg.g() as f32 / 255.0)
        + 0.0722 * (bg.b() as f32 / 255.0);
    if lum > 0.50 {
        Color32::from_rgb(0x0B, 0x10, 0x08)
    } else {
        Color32::WHITE
    }
}

/// Semantic color palette matching ModernWpfUI (`MainWindow.xaml`) and live Windows accent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub is_dark: bool,
    pub page_bg: Color32,
    pub chrome_bg: Color32,
    pub card_bg: Color32,
    pub nested_bg: Color32,
    pub hover_bg: Color32,
    pub selected_bg: Color32,
    pub border: Color32,
    pub input_bg: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_dim: Color32,
    pub accent_text: Color32,
    pub accent_bg: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub green: Color32,
    pub amber: Color32,
    pub red: Color32,
    pub danger_text: Color32,
    pub vu_track: Color32,
    pub green_bg: Color32,
    pub amber_bg: Color32,
    pub red_bg: Color32,
}

impl Palette {
    pub fn build(is_dark: bool, accent: Color32) -> Self {
        let accent_hover = if is_dark {
            shift_color(accent, 0.16)
        } else {
            shift_color(accent, -0.08)
        };
        let accent_dim = shift_color(accent, -0.18);
        let accent_text = contrast_text_for(accent);
        let accent_bg = Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            if is_dark { 26 } else { 22 },
        );

        if is_dark {
            // Exact ModernWpfUI Dark theme measured from real_app_raw.png:
            // chrome/page = #1F1F1F, cards/inputs = #000000, nested = #1E1E1E, border = #333333.
            let page_bg = Color32::from_rgb(0x1F, 0x1F, 0x1F);
            let card_bg = Color32::from_rgb(0x00, 0x00, 0x00);
            Self {
                is_dark: true,
                page_bg,
                chrome_bg: Color32::from_rgb(0x1F, 0x1F, 0x1F),
                card_bg,
                nested_bg: Color32::from_rgb(0x1D, 0x1D, 0x1D),
                hover_bg: Color32::from_rgb(0x3E, 0x3E, 0x3E),
                selected_bg: mix_color(Color32::from_rgb(0x0E, 0x0E, 0x0E), accent, 0.72),
                border: Color32::from_rgb(0x33, 0x33, 0x33),
                input_bg: Color32::from_rgb(0x00, 0x00, 0x00),
                accent,
                accent_hover,
                accent_dim,
                accent_text,
                accent_bg,
                text_primary: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                text_secondary: Color32::from_rgb(0xAD, 0xAD, 0xAD),
                green: Color32::from_rgb(0x10, 0xB9, 0x81),
                amber: Color32::from_rgb(0xF5, 0x9E, 0x0B),
                red: Color32::from_rgb(0xEF, 0x44, 0x44),
                danger_text: Color32::from_rgb(0xFF, 0x52, 0x52),
                vu_track: Color32::from_rgb(0x2B, 0x2B, 0x2B),
                green_bg: Color32::from_rgba_unmultiplied(0x10, 0xB9, 0x81, 30),
                amber_bg: Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 36),
                red_bg: Color32::from_rgba_unmultiplied(0xEF, 0x44, 0x44, 42),
            }
        } else {
            let card_bg = Color32::from_rgb(0xFF, 0xFF, 0xFF);
            Self {
                is_dark: false,
                page_bg: Color32::from_rgb(0xF3, 0xF3, 0xF3),
                chrome_bg: Color32::from_rgb(0xEC, 0xEC, 0xEC),
                card_bg,
                nested_bg: Color32::from_rgb(0xF6, 0xF6, 0xF6),
                hover_bg: Color32::from_rgb(0xE8, 0xE8, 0xE8),
                selected_bg: mix_color(card_bg, accent, 0.14),
                border: Color32::from_rgb(0xD4, 0xD4, 0xD4),
                input_bg: Color32::from_rgb(0xFB, 0xFB, 0xFB),
                accent,
                accent_hover,
                accent_dim,
                accent_text,
                accent_bg,
                text_primary: Color32::from_rgb(0x18, 0x18, 0x1B),
                text_secondary: Color32::from_rgb(0x5A, 0x5A, 0x62),
                green: Color32::from_rgb(0x05, 0x96, 0x69),
                amber: Color32::from_rgb(0xD9, 0x77, 0x06),
                red: Color32::from_rgb(0xDC, 0x26, 0x26),
                danger_text: Color32::from_rgb(0xDC, 0x26, 0x26),
                vu_track: Color32::from_rgb(0xDF, 0xDF, 0xE4),
                green_bg: Color32::from_rgba_unmultiplied(0x10, 0xB9, 0x81, 24),
                amber_bg: Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 34),
                red_bg: Color32::from_rgba_unmultiplied(0xEF, 0x44, 0x44, 38),
            }
        }
    }

    pub fn dark() -> Self {
        Self::build(true, DEFAULT_FALLBACK_ACCENT)
    }

    pub fn light() -> Self {
        Self::build(false, DEFAULT_FALLBACK_ACCENT)
    }

    pub fn for_theme(name: &str) -> Self {
        resolve_palette(name, "System", read_system_theme())
    }
}

/// Installs native Windows `Segoe UI` + embedded `Vazirmatn` (Persian/Arabic) fonts.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    // Load native Windows Segoe UI at runtime (0 KB binary cost) for exact WPF Latin look.
    let mut has_segoe = false;
    let mut has_segoe_sb = false;
    let mut has_segoe_bold = false;
    #[cfg(windows)]
    {
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
            fonts
                .font_data
                .insert("segoe_ui".to_owned(), FontData::from_owned(bytes));
            has_segoe = true;
        }
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisb.ttf") {
            fonts
                .font_data
                .insert("segoe_ui_semibold".to_owned(), FontData::from_owned(bytes));
            has_segoe_sb = true;
        }
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeuib.ttf") {
            fonts
                .font_data
                .insert("segoe_ui_bold".to_owned(), FontData::from_owned(bytes));
            has_segoe_bold = true;
        }
    }

    fonts.font_data.insert(
        "vazirmatn_regular".to_owned(),
        FontData::from_static(VAZIRMATN_REGULAR_TTF),
    );
    fonts.font_data.insert(
        "vazirmatn_bold".to_owned(),
        FontData::from_static(VAZIRMATN_BOLD_TTF),
    );

    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.insert(0, "vazirmatn_regular".to_owned());
        if has_segoe {
            family.insert(0, "segoe_ui".to_owned());
        }
    }
    if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
        family.push("vazirmatn_regular".to_owned());
    }

    // Custom bold family combining Segoe UI Bold + Vazirmatn Bold for crisp headings/badges.
    let mut bold_chain = Vec::new();
    if has_segoe_bold {
        bold_chain.push("segoe_ui_bold".to_owned());
    } else if has_segoe {
        bold_chain.push("segoe_ui".to_owned());
    }
    bold_chain.push("vazirmatn_bold".to_owned());
    if let Some(default_prop) = fonts.families.get(&FontFamily::Proportional) {
        for f in default_prop {
            if !bold_chain.contains(f) {
                bold_chain.push(f.clone());
            }
        }
    }
    fonts
        .families
        .insert(FontFamily::Name("bold".into()), bold_chain);

    // Lighter semibold family (Segoe UI Semibold + Vazirmatn Regular) for crisp buttons & small badges.
    let mut sb_chain = Vec::new();
    if has_segoe_sb {
        sb_chain.push("segoe_ui_semibold".to_owned());
    } else if has_segoe {
        sb_chain.push("segoe_ui".to_owned());
    }
    sb_chain.push("vazirmatn_regular".to_owned());
    if let Some(default_prop) = fonts.families.get(&FontFamily::Proportional) {
        for f in default_prop {
            if !sb_chain.contains(f) {
                sb_chain.push(f.clone());
            }
        }
    }
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), sb_chain);

    ctx.set_fonts(fonts);
}

/// Convenience helper for lighter semibold `RichText` (`Segoe UI Semibold` + `Vazirmatn Regular`)
/// used on buttons and compact badges so letters stay airy and crisp.
pub fn semibold_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .family(FontFamily::Name("semibold".into()))
        .size(size)
        .color(color)
}

/// Convenience helper for bold `RichText` using native `Segoe UI Bold` + `Vazirmatn Bold`.
pub fn bold_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .family(FontFamily::Name("bold".into()))
        .size(size)
        .color(color)
}

/// Applies the ModernWpfUI-inspired visual theme, rounding, spacing, and live accent color to `egui`.
pub fn apply_theme(ctx: &egui::Context, p: &Palette) {
    let mut visuals = if p.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = p.page_bg;
    visuals.window_fill = p.card_bg;
    visuals.extreme_bg_color = p.input_bg;
    visuals.faint_bg_color = p.chrome_bg;
    visuals.window_rounding = Rounding::same(8.0);
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent_text);
    visuals.slider_trailing_fill = true;

    visuals.widgets.noninteractive.bg_fill = p.card_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.rounding = Rounding::same(2.0);

    // ModernWpfUI default button/textbox crisp 2px corners + #333333 flat button fill
    let btn_idle = if p.is_dark {
        Color32::from_rgb(0x33, 0x33, 0x33)
    } else {
        Color32::from_rgb(0xE6, 0xE6, 0xE6)
    };
    let input_stroke = if p.is_dark {
        Color32::from_rgb(0x66, 0x66, 0x66)
    } else {
        Color32::from_rgb(0x88, 0x88, 0x88)
    };
    visuals.widgets.inactive.bg_fill = btn_idle;
    visuals.widgets.inactive.weak_bg_fill = btn_idle;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, input_stroke);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.rounding = Rounding::same(2.0);

    visuals.widgets.hovered.bg_fill = p.hover_bg;
    visuals.widgets.hovered.weak_bg_fill = p.hover_bg;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.rounding = Rounding::same(2.0);

    visuals.widgets.active.bg_fill = p.selected_bg;
    visuals.widgets.active.weak_bg_fill = p.selected_bg;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.active.rounding = Rounding::same(2.0);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(12.0, 5.0);
    style.spacing.slider_rail_height = 2.0;
    style.spacing.interact_size.y = 28.0;
    // Match native desktop/WPF behavior: static UI labels are not drag-selectable (TextEdit stays selectable).
    style.interaction.selectable_labels = false;
    ctx.set_style(style);
}

/// Custom Fluent-style horizontal slider matching ModernWpfUI (thin 2px rail + 9px solid thumb).
pub fn accent_slider(ui: &mut egui::Ui, p: &Palette, value: &mut f32, width: f32) -> bool {
    let height = 22.0;
    let rail_h = 2.2;
    let thumb_r = 9.0;
    let (rect, mut response) =
        ui.allocate_exact_size(Vec2::new(width.max(60.0), height), egui::Sense::click_and_drag());

    let min_x = rect.min.x + thumb_r;
    let max_x = (rect.max.x - thumb_r).max(min_x + 1.0);
    let span = max_x - min_x;

    let mut changed = false;
    if (response.dragged() || response.clicked()) && span > 0.0 {
        if let Some(pos) = response.interact_pointer_pos() {
            let new_val = ((pos.x - min_x) / span).clamp(0.0, 1.0);
            if (new_val - *value).abs() > 1e-4 {
                *value = new_val;
                changed = true;
                response.mark_changed();
            }
        }
    }

    let t = value.clamp(0.0, 1.0);
    let cy = rect.center().y;
    let thumb_x = min_x + t * span;

    let painter = ui.painter();
    let rail_rect = egui::Rect::from_min_max(
        egui::pos2(min_x, cy - rail_h * 0.5),
        egui::pos2(max_x, cy + rail_h * 0.5),
    );
    painter.rect_filled(
        rail_rect,
        Rounding::same(rail_h * 0.5),
        if p.is_dark {
            Color32::from_rgb(0x5A, 0x5A, 0x5A)
        } else {
            Color32::from_rgb(0xC2, 0xC2, 0xC2)
        },
    );

    if t > 0.001 {
        let filled_rect = egui::Rect::from_min_max(
            egui::pos2(min_x, cy - rail_h * 0.5),
            egui::pos2(thumb_x, cy + rail_h * 0.5),
        );
        painter.rect_filled(filled_rect, Rounding::same(rail_h * 0.5), p.accent);
    }

    let hovered_or_dragged = response.hovered() || response.dragged();
    let r = if response.dragged() {
        thumb_r + 0.5
    } else if hovered_or_dragged {
        thumb_r + 0.25
    } else {
        thumb_r
    };
    let thumb_color = if hovered_or_dragged {
        p.accent_hover
    } else {
        p.accent
    };
    painter.circle_filled(egui::pos2(thumb_x, cy), r, thumb_color);

    changed
}

/// Renders an exact OBS-style 3-zone dBFS VU meter matching `ObsVuGradientBrush`:
/// - `0.00..0.66`: `#10B981` (Emerald Green)
/// - `0.66..0.84`: `#F59E0B` (Amber)
/// - `0.84..1.00`: `#EF4444` (Red)
pub fn draw_obs_vu_meter(ui: &mut egui::Ui, p: &Palette, level: f32, width: f32, height: f32) {
    let clamped = level.clamp(0.0, 1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width.max(10.0), height), egui::Sense::hover());
    let painter = ui.painter();
    let rounding = Rounding::same((height * 0.5).min(3.0));

    painter.rect_filled(rect, rounding, p.vu_track);

    if clamped > 0.001 {
        let clip_rect =
            egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * clamped, rect.height()));
        let clipped = painter.with_clip_rect(clip_rect);
        let total_w = rect.width();

        let z1_end = total_w * 0.66;
        let z2_end = total_w * 0.84;

        clipped.rect_filled(
            egui::Rect::from_min_max(rect.min, egui::pos2(rect.min.x + z1_end, rect.max.y)),
            rounding,
            p.green,
        );
        clipped.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.min.x + z1_end, rect.min.y),
                egui::pos2(rect.min.x + z2_end, rect.max.y),
            ),
            Rounding::ZERO,
            p.amber,
        );
        clipped.rect_filled(
            egui::Rect::from_min_max(egui::pos2(rect.min.x + z2_end, rect.min.y), rect.max),
            rounding,
            p.red,
        );
    }

    if height >= 7.0 {
        let tick_color = Color32::from_black_alpha(110);
        for frac in [0.66_f32, 0.84_f32] {
            let x = rect.min.x + rect.width() * frac;
            painter.line_segment(
                [egui::pos2(x, rect.min.y), egui::pos2(x, rect.max.y)],
                Stroke::new(1.0_f32, tick_color),
            );
        }
    }
}

/// Primary Fluent-style accent button matching `AccentButtonStyle` (`CornerRadius=2`).
pub fn accent_button(ui: &mut egui::Ui, p: &Palette, text: &str, min_size: Vec2) -> egui::Response {
    ui.add(
        egui::Button::new(semibold_text(text, 12.5, p.accent_text))
            .fill(p.accent)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(2.0))
            .min_size(min_size),
    )
}

/// Borderless selectable option button matching `accent_button` when active and `secondary_button` when inactive.
pub fn option_button(
    ui: &mut egui::Ui,
    p: &Palette,
    text: &str,
    selected: bool,
) -> egui::Response {
    let (fill, fg) = if selected {
        (p.accent, p.accent_text)
    } else {
        (
            if p.is_dark {
                Color32::from_rgb(0x33, 0x33, 0x33)
            } else {
                Color32::from_rgb(0xE6, 0xE6, 0xE6)
            },
            p.text_primary,
        )
    };
    ui.add(
        egui::Button::new(semibold_text(text, 12.0, fg))
            .fill(fill)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(2.0))
            .min_size(Vec2::new(0.0, 26.0)),
    )
}

/// Primary Fluent-style accent button with a crisp vector checkmark (avoids missing `✓` glyph in Segoe UI).
pub fn accent_check_button(ui: &mut egui::Ui, p: &Palette, size: Vec2) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let fill = if resp.is_pointer_button_down_on() {
        p.accent_dim
    } else if resp.hovered() {
        p.accent_hover
    } else {
        p.accent
    };
    ui.painter().rect_filled(rect, Rounding::same(2.0), fill);
    let c = rect.center();
    let s = (size.x.min(size.y) * 0.24).clamp(4.5, 7.0);
    let p1 = egui::pos2(c.x - s, c.y + s * 0.08);
    let p2 = egui::pos2(c.x - s * 0.22, c.y + s * 0.78);
    let p3 = egui::pos2(c.x + s * 1.02, c.y - s * 0.65);
    let stroke = Stroke::new(2.0_f32, p.accent_text);
    ui.painter().line_segment([p1, p2], stroke);
    ui.painter().line_segment([p2, p3], stroke);
    resp
}

/// Secondary flat ModernWpfUI button (`#333333` dark / `#E6E6E6` light, `CornerRadius=2`, no border).
pub fn secondary_button(
    ui: &mut egui::Ui,
    p: &Palette,
    text: &str,
    fg: Color32,
    min_size: Vec2,
) -> egui::Response {
    let fill = if p.is_dark {
        Color32::from_rgb(0x33, 0x33, 0x33)
    } else {
        Color32::from_rgb(0xE6, 0xE6, 0xE6)
    };
    ui.add(
        egui::Button::new(semibold_text(text, 12.0, fg))
            .fill(fill)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(2.0))
            .min_size(min_size),
    )
}

/// Fluent underline tab matching ModernWpfUI `TabControl` (crisp bottom accent indicator).
pub fn underline_tab(ui: &mut egui::Ui, p: &Palette, label: &str, active: bool) -> egui::Response {
    let fg = if active {
        p.text_primary
    } else {
        p.text_secondary
    };
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
        fg,
    );
    let desired = Vec2::new(galley.size().x + 16.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    if resp.hovered() && !active {
        ui.painter()
            .rect_filled(rect, Rounding::same(2.0), p.hover_bg.linear_multiply(0.35));
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
        if active || resp.hovered() {
            p.text_primary
        } else {
            p.text_secondary
        },
    );
    if active {
        let bar = egui::Rect::from_min_max(
            egui::pos2(rect.min.x + 4.0, rect.max.y - 2.5),
            egui::pos2(rect.max.x - 4.0, rect.max.y),
        );
        ui.painter().rect_filled(bar, Rounding::same(1.0), p.accent);
    }
    resp
}

/// Fluent toggle button styled like ModernWpfUI `ToggleButton` (`CornerRadius=2`).
pub fn toggle_button(
    ui: &mut egui::Ui,
    p: &Palette,
    text: &str,
    active: bool,
    active_bg: Color32,
    active_fg: Color32,
) -> egui::Response {
    let (fill, fg) = if active {
        (active_bg, active_fg)
    } else {
        (
            if p.is_dark {
                Color32::from_rgb(0x33, 0x33, 0x33)
            } else {
                Color32::from_rgb(0xE6, 0xE6, 0xE6)
            },
            p.text_primary,
        )
    };
    ui.add(
        egui::Button::new(semibold_text(text, 12.0, fg))
            .fill(fill)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(2.0))
            .min_size(Vec2::new(0.0, 30.0)),
    )
}

/// Pill container used for IP address and bandwidth readouts (`CornerRadius=16`, exact `32px` height).
pub fn pill_frame(bg: Color32, border: Color32) -> egui::Frame {
    egui::Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(16.0))
        .inner_margin(egui::Margin::symmetric(12.0, 0.0))
}

/// Crisp vector copy icon (two overlapping rounded rectangles) — zero font-glyph dependency.
pub fn draw_copy_icon(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(13.0, 14.0), egui::Sense::hover());
    let stroke = Stroke::new(1.3_f32, color);
    let back = egui::Rect::from_min_size(
        egui::pos2(rect.min.x + 1.0, rect.min.y + 1.0),
        Vec2::new(7.5, 9.0),
    );
    let front = egui::Rect::from_min_size(
        egui::pos2(rect.min.x + 4.5, rect.min.y + 4.0),
        Vec2::new(7.5, 9.0),
    );
    ui.painter().rect_stroke(back, Rounding::same(1.5), stroke);
    ui.painter().rect_filled(front, Rounding::same(1.5), ui.visuals().window_fill);
    ui.painter().rect_stroke(front, Rounding::same(1.5), stroke);
}

/// Crisp vector checkmark icon for copy confirmation.
pub fn draw_check_icon(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(13.0, 13.0), egui::Sense::hover());
    let c = rect.center();
    let stroke = Stroke::new(1.8_f32, color);
    ui.painter().line_segment(
        [egui::pos2(c.x - 4.5, c.y + 0.5), egui::pos2(c.x - 1.2, c.y + 3.8)],
        stroke,
    );
    ui.painter().line_segment(
        [egui::pos2(c.x - 1.2, c.y + 3.8), egui::pos2(c.x + 4.8, c.y - 3.6)],
        stroke,
    );
}

/// Crisp vector bandwidth state indicator (circle dot for Normal, triangle for Warning/Critical).
pub fn draw_bw_icon(ui: &mut egui::Ui, is_warning_or_crit: bool, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(12.0, 12.0), egui::Sense::hover());
    let c = rect.center();
    if is_warning_or_crit {
        let pts = vec![
            egui::pos2(c.x, c.y - 5.2),
            egui::pos2(c.x + 5.5, c.y + 4.5),
            egui::pos2(c.x - 5.5, c.y + 4.5),
        ];
        ui.painter()
            .add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        let bar_col = Color32::from_rgb(0x11, 0x11, 0x11);
        ui.painter().line_segment(
            [egui::pos2(c.x, c.y - 2.0), egui::pos2(c.x, c.y + 1.3)],
            Stroke::new(1.4_f32, bar_col),
        );
        ui.painter()
            .circle_filled(egui::pos2(c.x, c.y + 3.0), 0.85, bar_col);
    } else {
        ui.painter().circle_filled(c, 4.0, color);
    }
}

/// Small colored status badge (`CornerRadius=4`, lighter semibold font for crisp legibility).
pub fn status_badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    egui::Frame::none()
        .fill(bg)
        .rounding(Rounding::same(4.0))
        .inner_margin(egui::Margin::symmetric(8.0, 2.5))
        .show(ui, |ui| {
            ui.label(semibold_text(text, 10.5, fg));
        });
}

/// Fluent card frame (`CornerRadius=8`, `Padding=18`, `1px` border).
pub fn card_frame(p: &Palette) -> egui::Frame {
    egui::Frame::none()
        .fill(p.card_bg)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(18.0))
}

/// Nested card frame used for sources and metric bars (`CornerRadius=6`).
pub fn nested_frame(p: &Palette, padding: f32) -> egui::Frame {
    egui::Frame::none()
        .fill(p.nested_bg)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(6.0))
        .inner_margin(egui::Margin::same(padding))
}

/// Decodes the embedded `logo_icon.png` resized to `size×size` RGBA bytes `(rgba, width, height)`.
/// Keeping window icons ≤ 256px is required for Win32 `CreateIconIndirect` / taskbar icons.
pub fn decode_logo_rgba_sized(size: u32) -> Option<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory_with_format(LOGO_ICON_PNG, image::ImageFormat::Png).ok()?;
    let resized = image::imageops::resize(&img.to_rgba8(), size, size, image::imageops::FilterType::Lanczos3);
    let (w, h) = resized.dimensions();
    Some((resized.into_raw(), w, h))
}

/// Decodes the embedded `logo_icon.png` into RGBA bytes `(rgba, width, height)`.
pub fn decode_logo_rgba() -> Option<(Vec<u8>, u32, u32)> {
    decode_logo_rgba_sized(64)
}

/// Loads the embedded `logo_icon.png` (64×64) as an `eframe::egui::IconData` for the window/taskbar.
pub fn load_window_icon() -> Option<egui::IconData> {
    let (rgba, width, height) = decode_logo_rgba_sized(64)?;
    Some(egui::IconData {
        rgba,
        width,
        height,
    })
}

/// Loads the embedded `logo_icon.png` (64×64) as an `egui::TextureHandle` for the top bar brand icon.
pub fn load_logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let (rgba, w, h) = decode_logo_rgba_sized(64)?;
    let color_image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
    Some(ctx.load_texture("wewill_logo_icon", color_image, egui::TextureOptions::LINEAR))
}
