use std::sync::atomic::Ordering;

use eframe::egui::{self, Color32, Rounding, Stroke, Vec2};

use crate::app::AppState;
use crate::config::{export_config, import_config, KeybindItemConfig};
use crate::network::get_available_adapters;
use crate::platform::{
    check_for_updates, detect_installations, install_plugin, uninstall_plugin, HotkeyService,
    KeyModifiers, UpdateCheckStatus, CURRENT_VERSION_TAG, MOD_ALT, MOD_CONTROL, MOD_SHIFT,
    RELEASES_PAGE_URL,
};
use crate::ui::i18n::{pick, shape_fa, shape_if_rtl, Lang};
use crate::ui::theme::{
    accent_button, bold_text, card_frame, nested_frame, option_button, secondary_button,
    status_badge, underline_tab, Palette, ACCENT_PRESETS,
};

#[derive(Default)]
pub struct SettingsWindowState {
    pub open: bool,
    pub tab: usize, // 0=General, 1=Hotkeys, 2=Stream Deck, 3=Note, 4=About (matches WPF SettingsWindow.xaml)
    pub status_message: String,
    pub status_is_error: bool,
    pub custom_path_buf: String,
    pub keybind_rows: Vec<KeybindItemConfig>,
    pub recording_action: Option<String>,
    keybinds_dirty: bool,
}

impl SettingsWindowState {
    pub fn open(&mut self, state: &AppState) {
        self.open = true;
        self.custom_path_buf = state.custom_stream_deck_plugins_path();
        self.keybind_rows = state.effective_keybinds();
        self.recording_action = None;
        self.keybinds_dirty = false;
        self.status_message.clear();
        self.status_is_error = false;
    }

    fn save_and_reload_keybinds(
        &mut self,
        state: &AppState,
        hotkeys: Option<&HotkeyService>,
        lang: Lang,
    ) {
        state.set_keybinds(self.keybind_rows.clone());
        self.keybinds_dirty = false;
        if let Some(svc) = hotkeys {
            let report = svc.reload(self.keybind_rows.clone());
            if report.failed.is_empty() {
                self.status_is_error = false;
                self.status_message = match lang {
                    Lang::En => format!("Global hotkeys saved ({} active).", report.registered),
                    Lang::Fa => {
                        format!("کلیدهای میانبر ذخیره شدند ({} مورد فعال).", report.registered)
                    }
                };
            } else {
                self.status_is_error = true;
                let list = report.failed.join(", ");
                self.status_message = match lang {
                    Lang::En => format!(
                        "Saved ({} active), failed to register (already in use?): {list}",
                        report.registered
                    ),
                    Lang::Fa => format!(
                        "ذخیره شد ({} فعال)، ثبت نشد (احتمالاً در برنامه دیگری استفاده می‌شود): {list}",
                        report.registered
                    ),
                };
            }
        } else {
            self.status_is_error = false;
            self.status_message = pick(
                lang,
                "Global hotkeys saved.",
                "کلیدهای میانبر ذخیره شدند.",
            )
            .into_owned();
        }
    }

    /// Renders Settings as a fixed, docked full-height panel inside the right workspace
    /// (zero floating draggable windows inside the app).
    pub fn show_panel(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        state: &AppState,
        hotkeys: Option<&HotkeyService>,
        p: &Palette,
        lang: Lang,
        logo_tex: Option<&egui::TextureHandle>,
    ) {
        let mut close_now = false;

        // Pinned Header
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(bold_text(
                    pick(lang, "Settings & Hotkeys", "تنظیمات و کلیدهای میانبر").as_ref(),
                    20.0,
                    p.text_primary,
                ));
                ui.label(
                    egui::RichText::new(
                        pick(
                            lang,
                            "Configure app behavior, Windows-synced appearance, language, and global shortcuts.",
                            "پیکربندی رفتار برنامه، ظاهر هماهنگ با ویندوز، زبان و میانبرهای سراسری.",
                        )
                        .as_ref(),
                    )
                    .size(11.5)
                    .color(p.text_secondary),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(ui, p, "×", p.text_primary, Vec2::new(32.0, 30.0)).clicked() {
                    close_now = true;
                }
            });
        });
        ui.add_space(10.0);

        // Exact 5 WPF Tabs with underline indicator (always LTR!)
        let tabs = [
            (0usize, pick(lang, "General", "عمومی")),
            (1usize, pick(lang, "Hotkeys", "کلیدهای میانبر")),
            (2usize, pick(lang, "Stream Deck", "Stream Deck")),
            (3usize, pick(lang, "Note", "نکات فنی")),
            (4usize, pick(lang, "About", "درباره برنامه")),
        ];
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (idx, label) in tabs {
                if underline_tab(ui, p, label.as_ref(), self.tab == idx).clicked() {
                    self.tab = idx;
                }
            }
        });
        ui.separator();
        ui.add_space(8.0);

        let footer_h = if self.status_message.is_empty() {
            48.0
        } else {
            74.0
        };
        let body_h = (ui.available_height() - footer_h).max(160.0);

        egui::ScrollArea::vertical()
            .id_salt("settings_tab_scroll")
            .max_height(body_h)
            .show(ui, |ui| {
                match self.tab {
                    0 => self.show_general(ui, state, p, lang),
                    1 => self.show_keybinds(ctx, ui, state, hotkeys, p, lang),
                    2 => self.show_stream_deck(ui, state, p, lang),
                    3 => self.show_notes(ui, p, lang),
                    _ => self.show_about(ui, state, p, lang, logo_tex),
                }
                ui.add_space(8.0);
            });

        if !self.status_message.is_empty() {
            ui.add_space(4.0);
            let color = if self.status_is_error { p.red } else { p.green };
            ui.label(
                egui::RichText::new(shape_if_rtl(&self.status_message).as_ref())
                    .size(11.5)
                    .color(color),
            );
        }

        ui.add_space(6.0);
        ui.separator();

        // Pinned Footer matching SettingsWindow.xaml (buttons centered vertically without growing footer)
        let footer_inner_h = ui.available_height().max(32.0);
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), footer_inner_h),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if secondary_button(
                    ui,
                    p,
                    pick(lang, "Restore Defaults", "بازنشانی پیش‌فرض").as_ref(),
                    p.text_primary,
                    Vec2::new(0.0, 32.0),
                )
                .clicked()
                {
                    state.set_theme("System");
                    state.set_accent_preset("System");
                    state.set_volume_curve("Quadratic");
                    state.set_network_adapter_binding("AutoLAN");
                    self.status_is_error = false;
                    self.status_message = pick(
                        lang,
                        "Restored default theme, accent, curve, and AutoLAN settings.",
                        "تنظیمات تم، رنگ، منحنی صدا و AutoLAN به حالت پیش‌فرض برگشت.",
                    )
                    .into_owned();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if accent_button(
                        ui,
                        p,
                        pick(lang, "Apply & Close", "ذخیره و بستن").as_ref(),
                        Vec2::new(124.0, 32.0),
                    )
                    .clicked()
                    {
                        if self.keybinds_dirty {
                            self.save_and_reload_keybinds(state, hotkeys, lang);
                        } else {
                            state.save_configuration();
                        }
                        close_now = true;
                    }
                });
            },
        );

        if close_now {
            self.open = false;
        }
    }

    fn show_general(&mut self, ui: &mut egui::Ui, state: &AppState, p: &Palette, lang: Lang) {
        // 1. APPEARANCE (Theme Mode + Windows Accent + Presets + Language)
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold_text(
                pick(lang, "APPEARANCE & LANGUAGE", "ظاهر و زبان").as_ref(),
                10.5,
                p.text_secondary,
            ));
            ui.add_space(10.0);

            // Application Theme (System / Dark / Light)
            let theme = state.theme();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(bold_text(
                        pick(lang, "Application Theme", "تم برنامه").as_ref(),
                        13.0,
                        p.text_primary,
                    ));
                    ui.label(
                        egui::RichText::new(
                            pick(
                                lang,
                                "Follows Windows Dark/Light mode by default.",
                                "به‌صورت پیش‌فرض هماهنگ با حالت تیره/روشن ویندوز است.",
                            )
                            .as_ref(),
                        )
                        .size(11.0)
                        .color(p.text_secondary),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (id, en, fa) in [
                        ("Light", "Light", "روشن"),
                        ("Dark", "Dark", "تیره"),
                        ("System", "Windows", "ویندوز"),
                    ] {
                        let sel = theme.eq_ignore_ascii_case(id);
                        if option_button(ui, p, pick(lang, en, fa).as_ref(), sel).clicked() {
                            state.set_theme(id);
                        }
                    }
                });
            });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            // Accent Color (Default: live Windows Accent + 6 presets)
            let current_preset = state.accent_preset();
            ui.label(bold_text(
                pick(lang, "Accent Color", "رنگ اصلی (Accent)").as_ref(),
                13.0,
                p.text_primary,
            ));
            ui.label(
                egui::RichText::new(
                    pick(
                        lang,
                        "Default syncs live with your Windows Accent color. You can also pick a preset.",
                        "پیش‌فرض به‌صورت زنده با رنگ ویندوز شما هماهنگ می‌شود؛ همچنین می‌توانید رنگ دیگری انتخاب کنید.",
                    )
                    .as_ref(),
                )
                .size(11.0)
                .color(p.text_secondary),
            );
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for &(id, en_label, opt_color) in ACCENT_PRESETS {
                    let is_sel = current_preset.eq_ignore_ascii_case(id);
                    let swatch_color = opt_color.unwrap_or_else(|| {
                        crate::ui::theme::read_system_theme().accent
                    });
                    let fa_label = match id {
                        "System" => "رنگ ویندوز",
                        "WeWillGreen" => "سبز WeWill",
                        "Blue" => "آبی",
                        "Purple" => "بنفش",
                        "Cyan" => "فیروزه‌ای",
                        "Amber" => "کهربایی",
                        "Rose" => "صورتی",
                        _ => en_label,
                    };
                    let text = pick(lang, en_label, fa_label);
                    let resp = egui::Frame::none()
                        .fill(if is_sel { p.selected_bg } else { p.nested_bg })
                        .stroke(Stroke::new(
                            if is_sel { 1.5_f32 } else { 1.0_f32 },
                            if is_sel { swatch_color } else { p.border },
                        ))
                        .rounding(Rounding::same(5.0))
                        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let (dot_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(11.0, 11.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter()
                                    .circle_filled(dot_rect.center(), 5.5, swatch_color);
                                ui.label(
                                    egui::RichText::new(text.as_ref())
                                        .size(11.5)
                                        .color(p.text_primary),
                                );
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    if resp.clicked() {
                        state.set_accent_preset(id);
                    }
                }
            });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            // Language (Strictly LTR layout in both EN and FA!)
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(bold_text(
                        pick(lang, "Interface Language", "زبان برنامه").as_ref(),
                        13.0,
                        p.text_primary,
                    ));
                    ui.label(
                        egui::RichText::new(
                            pick(
                                lang,
                                "Translates labels to Persian while keeping buttons and layout left-to-right.",
                                "متن‌ها فارسی می‌شوند ولی جای دکمه‌ها و کنترل‌ها دقیقاً چپ‌به‌راست (LTR) می‌ماند.",
                            )
                            .as_ref(),
                        )
                        .size(11.0)
                        .color(p.text_secondary),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if option_button(ui, p, &shape_fa("فارسی"), lang == Lang::Fa).clicked() {
                        state.set_language("fa");
                    }
                    if option_button(ui, p, "English", lang == Lang::En).clicked() {
                        state.set_language("en");
                    }
                });
            });
        });

        ui.add_space(12.0);

        // 2. STARTUP & INTEGRATION
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold_text(
                pick(lang, "STARTUP & INTEGRATION", "اجرا همراه ویندوز").as_ref(),
                10.5,
                p.text_secondary,
            ));
            ui.add_space(8.0);
            let mut startup = state.start_with_windows();
            if ui
                .checkbox(
                    &mut startup,
                    pick(
                        lang,
                        "Start with Windows (minimized to system tray --tray)",
                        "اجرای خودکار با ویندوز (مخفی در Tray با آرگومان --tray)",
                    )
                    .as_ref(),
                )
                .changed()
            {
                state.set_start_with_windows(startup);
            }
        });

        ui.add_space(12.0);

        // 3. VOLUME CURVE
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold_text(
                pick(lang, "AUDIO VOLUME CURVE", "منحنی تغییر صدا").as_ref(),
                10.5,
                p.text_secondary,
            ));
            ui.add_space(6.0);
            let curve = state.volume_curve();
            ui.horizontal(|ui| {
                for (mode, en, fa) in [
                    ("Quadratic", "Balanced (x²)", "متعادل (x²)"),
                    ("Cubic", "OBS Studio (x³)", "مشابه OBS (x³)"),
                    ("Linear", "Linear (x)", "خطی (x)"),
                ] {
                    if option_button(
                        ui,
                        p,
                        pick(lang, en, fa).as_ref(),
                        curve.eq_ignore_ascii_case(mode),
                    )
                    .clicked()
                    {
                        state.set_volume_curve(mode);
                    }
                }
            });
            ui.add_space(4.0);
            let hint = match curve.as_str() {
                "Cubic" => pick(
                    lang,
                    "Matches OBS Studio fader feel — very fine control at low background volumes.",
                    "دقیقاً شبیه فیدر OBS Studio؛ کنترل خیلی دقیق روی ولوم‌های کم.",
                ),
                "Linear" => pick(
                    lang,
                    "Direct mathematical gain ratio (50% slider = 50% amplitude).",
                    "نسبت مستقیم ریاضی (۵۰٪ اسلایدر = ۵۰٪ دامنه صدا).",
                ),
                _ => pick(
                    lang,
                    "Smooth perceptual balance between low music beds and loud speech.",
                    "تعادل نرم و طبیعی بین صدای کم موزیک پس‌زمینه و صدای بلند.",
                ),
            };
            ui.label(
                egui::RichText::new(hint.as_ref())
                    .size(11.0)
                    .color(p.text_secondary),
            );
        });

        ui.add_space(12.0);

        // 4. NETWORK ADAPTER & VPN BYPASS
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold_text(
                pick(
                    lang,
                    "NETWORK ADAPTER & VPN BYPASS",
                    "کارت شبکه و عبور از VPN",
                )
                .as_ref(),
                10.5,
                p.text_secondary,
            ));
            ui.add_space(8.0);
            let current = state.network_adapter_binding();
            let adapters = get_available_adapters();
            let selected_text = adapters
                .iter()
                .find(|a| a.binding_value.eq_ignore_ascii_case(&current))
                .map(|a| a.display_name.as_str())
                .unwrap_or(&current);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(
                        pick(lang, "Outbound Interface:", "کارت شبکه خروجی:").as_ref(),
                    )
                    .color(p.text_primary),
                );
                egui::ComboBox::from_id_salt("network_adapter_combo")
                    .width(340.0)
                    .selected_text(selected_text)
                    .show_ui(ui, |ui| {
                        for adapter in &adapters {
                            if ui
                                .selectable_label(
                                    current.eq_ignore_ascii_case(&adapter.binding_value),
                                    &adapter.display_name,
                                )
                                .clicked()
                            {
                                state.set_network_adapter_binding(&adapter.binding_value);
                            }
                        }
                    });
            });
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "{}: {}",
                    pick(lang, "Detected Local IP", "آی‌پی محلی شناسایی‌شده"),
                    state.local_ip()
                ))
                .size(11.5)
                .color(p.accent),
            );
        });

        ui.add_space(12.0);

        // 5. BACKUP & MIGRATION
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold_text(
                pick(lang, "BACKUP & MIGRATION", "بکاپ و انتقال تنظیمات").as_ref(),
                10.5,
                p.text_secondary,
            ));
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(
                    pick(
                        lang,
                        "Compatible bidirectionally with WeWill VBAN (C# & Rust) JSON backups.",
                        "کاملاً سازگار با فایل بکاپ JSON نسخه اصلی C# و نسخه Rust.",
                    )
                    .as_ref(),
                )
                .size(11.0)
                .color(p.text_secondary),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .button(pick(lang, "Export Config...", "خروجی گرفتن از تنظیمات...").as_ref())
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("wewill-vban-backup.json")
                        .add_filter("JSON", &["json"])
                        .save_file()
                    {
                        match export_config(&state.build_config_snapshot(), &path) {
                            Ok(()) => {
                                self.status_is_error = false;
                                self.status_message = format!("Exported to {}", path.display());
                            }
                            Err(e) => {
                                self.status_is_error = true;
                                self.status_message = format!("Export failed: {e}");
                            }
                        }
                    }
                }
                if ui
                    .button(pick(lang, "Import Config...", "وارد کردن تنظیمات...").as_ref())
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("JSON", &["json"])
                        .pick_file()
                    {
                        match import_config(&path) {
                            Ok(cfg) => {
                                let group_count = cfg.groups.len();
                                state.apply_imported_config(cfg);
                                self.custom_path_buf = state.custom_stream_deck_plugins_path();
                                self.keybind_rows = state.effective_keybinds();
                                self.status_is_error = false;
                                self.status_message = format!(
                                    "Imported {group_count} group(s) successfully (previous saved as .pre-import.bak)."
                                );
                            }
                            Err(e) => {
                                self.status_is_error = true;
                                self.status_message = format!("Import failed: {e}");
                            }
                        }
                    }
                }
            });
        });
    }

    fn show_stream_deck(&mut self, ui: &mut egui::Ui, state: &AppState, p: &Palette, lang: Lang) {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut enabled = state.ipc_enabled.load(Ordering::Relaxed);
            ui.horizontal(|ui| {
                ui.label(bold_text(
                    pick(
                        lang,
                        "STREAM DECK & HARDWARE INTEGRATION",
                        "اتصال Stream Deck و سخت‌افزار",
                    )
                    .as_ref(),
                    10.5,
                    p.text_secondary,
                ));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if enabled {
                        status_badge(ui, "Active & Ready", p.accent, p.accent_text);
                    } else {
                        status_badge(ui, "Disabled", p.nested_bg, p.text_secondary);
                    }
                });
            });
            ui.add_space(8.0);
            if ui
                .checkbox(
                    &mut enabled,
                    r"Enable Named Pipe IPC (\\.\pipe\WeWillVBAN_IPC)",
                )
                .changed()
            {
                state.ipc_enabled.store(enabled, Ordering::Relaxed);
                state.save_configuration();
            }
            ui.label(
                egui::RichText::new(
                    pick(
                        lang,
                        "Allows the Stream Deck / StreamDock plugin to read levels and control mute/volume.",
                        "به پلاگین Stream Deck / StreamDock اجازه می‌دهد وضعیت صدا را بخواند و میوت/ولوم را کنترل کند.",
                    )
                    .as_ref(),
                )
                .size(11.0)
                .color(p.text_secondary),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(pick(lang, "Custom Plugins Folder:", "پوشه دستی پلاگین:").as_ref());
                let w = (ui.available_width() - 80.0).max(120.0);
                ui.add_sized([w, 26.0], egui::TextEdit::singleline(&mut self.custom_path_buf));
                if ui.button(pick(lang, "Save", "ذخیره").as_ref()).clicked() {
                    state.set_custom_stream_deck_plugins_path(&self.custom_path_buf);
                    self.status_is_error = false;
                    self.status_message = pick(
                        lang,
                        "Custom Stream Deck plugins folder saved.",
                        "مسیر دستی پوشه پلاگین ذخیره شد.",
                    )
                    .into_owned();
                }
            });
        });

        ui.add_space(12.0);
        ui.label(bold_text(
            pick(
                lang,
                "DETECTED CONTROLLERS & SOFTWARE",
                "نرم‌افزارها و کنترلرهای شناسایی‌شده",
            )
            .as_ref(),
            10.5,
            p.text_secondary,
        ));
        ui.add_space(6.0);

        let installs = detect_installations(Some(&self.custom_path_buf));
        for info in installs {
            card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(bold_text(&info.name, 13.5, p.text_primary));
                    if info.is_software_detected {
                        status_badge(ui, "Detected", p.green_bg, p.green);
                    } else {
                        status_badge(ui, "Not Detected", p.nested_bg, p.text_secondary);
                    }
                    if info.is_plugin_installed {
                        let ver = info.installed_version.as_deref().unwrap_or("1.0.0");
                        status_badge(ui, &format!("Plugin v{ver}"), p.accent, p.accent_text);
                    } else {
                        status_badge(ui, "Not Installed", p.red_bg, p.red);
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(info.plugins_directory.display().to_string())
                        .size(10.5)
                        .color(p.text_secondary),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if accent_button(
                        ui,
                        p,
                        pick(lang, "Install Plugin", "نصب پلاگین").as_ref(),
                        Vec2::new(112.0, 28.0),
                    )
                    .clicked()
                    {
                        match install_plugin(&info.plugins_directory) {
                            Ok(dest) => {
                                self.status_is_error = false;
                                self.status_message = format!("Installed to {}", dest.display());
                            }
                            Err(e) => {
                                self.status_is_error = true;
                                self.status_message = e;
                            }
                        }
                    }
                    if ui
                        .button(pick(lang, "Uninstall", "حذف پلاگین").as_ref())
                        .clicked()
                    {
                        match uninstall_plugin(&info.plugins_directory) {
                            Ok(()) => {
                                self.status_is_error = false;
                                self.status_message = "Plugin removed.".to_string();
                            }
                            Err(e) => {
                                self.status_is_error = true;
                                self.status_message = e;
                            }
                        }
                    }
                });
            });
            ui.add_space(8.0);
        }
    }

    fn show_keybinds(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        state: &AppState,
        hotkeys: Option<&HotkeyService>,
        p: &Palette,
        lang: Lang,
    ) {
        if let Some(target_action) = self.recording_action.clone() {
            let captured = ctx.input(|i| {
                let to_mods = |m: egui::Modifiers| -> u32 {
                    let mut bits = 0u32;
                    if m.ctrl || m.command {
                        bits |= MOD_CONTROL;
                    }
                    if m.alt {
                        bits |= MOD_ALT;
                    }
                    if m.shift {
                        bits |= MOD_SHIFT;
                    }
                    bits
                };
                for ev in &i.events {
                    match ev {
                        egui::Event::Copy => return Some(("C".to_string(), to_mods(i.modifiers) | MOD_CONTROL)),
                        egui::Event::Cut => return Some(("X".to_string(), to_mods(i.modifiers) | MOD_CONTROL)),
                        egui::Event::Paste(_) => return Some(("V".to_string(), to_mods(i.modifiers) | MOD_CONTROL)),
                        egui::Event::Key {
                            key,
                            physical_key,
                            pressed: true,
                            repeat: false,
                            modifiers,
                        } => {
                            let effective = physical_key.unwrap_or(*key);
                            if effective == egui::Key::Escape {
                                return Some(("__CANCEL__".to_string(), 0));
                            }
                            if effective == egui::Key::Backspace || effective == egui::Key::Delete {
                                return Some(("None".to_string(), 0));
                            }
                            if let Some(name) = egui_key_to_name(effective) {
                                let mods = to_mods(*modifiers) | to_mods(i.modifiers);
                                return Some((name.to_string(), mods));
                            }
                        }
                        _ => {}
                    }
                }
                None
            });

            if let Some((key_name, mods)) = captured {
                if key_name != "__CANCEL__" {
                    if let Some(row) = self
                        .keybind_rows
                        .iter_mut()
                        .find(|r| r.action_id == target_action)
                    {
                        row.key = key_name;
                        row.modifiers = mods;
                    }
                    self.recording_action = None;
                    self.save_and_reload_keybinds(state, hotkeys, lang);
                } else {
                    self.recording_action = None;
                }
            }
        }

        ui.label(
            egui::RichText::new(
                pick(
                    lang,
                    "Click a shortcut button and press your key combination (Esc to cancel, Backspace to clear).",
                    "روی دکمه میانبر کلیک کنید و کلید دلخواه را بزنید (Esc انصراف، Backspace پاک‌کردن).",
                )
                .as_ref(),
            )
            .size(11.5)
            .color(p.text_secondary),
        );
        ui.add_space(8.0);

        let mut clear_clicked = false;
        nested_frame(p, 10.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for row in &mut self.keybind_rows {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(shape_if_rtl(&row.action_name).as_ref())
                            .color(p.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(pick(lang, "Clear", "پاک").as_ref())
                            .clicked()
                        {
                            row.key = "None".to_string();
                            row.modifiers = 0;
                            if self.recording_action.as_deref() == Some(&row.action_id) {
                                self.recording_action = None;
                            }
                            clear_clicked = true;
                        }
                        let is_rec = self.recording_action.as_deref() == Some(&row.action_id);
                        let btn_text = if is_rec {
                            pick(lang, "[Press keys...]", "[کلید بزنید...]").into_owned()
                        } else {
                            KeyModifiers(row.modifiers).format_display(&row.key)
                        };
                        let resp = ui.add(
                            egui::Button::new(bold_text(
                                btn_text,
                                11.5,
                                if is_rec {
                                    p.accent_text
                                } else {
                                    p.text_primary
                                },
                            ))
                            .fill(if is_rec { p.accent } else { p.card_bg })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if is_rec { p.accent } else { p.border },
                            ))
                            .rounding(Rounding::same(5.0))
                            .min_size(Vec2::new(120.0, 26.0)),
                        );
                        if resp.clicked() {
                            self.recording_action = Some(row.action_id.clone());
                        }
                    });
                });
                ui.separator();
            }
        });

        if clear_clicked {
            self.save_and_reload_keybinds(state, hotkeys, lang);
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if accent_button(
                ui,
                p,
                pick(lang, "Apply Hotkeys", "اعمال میانبرها").as_ref(),
                Vec2::new(128.0, 30.0),
            )
            .clicked()
            {
                self.save_and_reload_keybinds(state, hotkeys, lang);
            }
            if ui
                .button(pick(lang, "Reset to Defaults", "بازنشانی پیش‌فرض").as_ref())
                .clicked()
            {
                let gids: Vec<String> = state.groups().iter().map(|g| g.id.clone()).collect();
                let sids: Vec<String> = state
                    .groups()
                    .iter()
                    .flat_map(|g| g.sources().into_iter().map(|s| s.id.clone()))
                    .collect();
                self.keybind_rows = crate::platform::default_keybinds(&gids, &sids);
                self.recording_action = None;
                self.keybinds_dirty = true;
                self.status_is_error = false;
                self.status_message = pick(
                    lang,
                    "Reset to defaults — click Apply Hotkeys or Apply & Close to save.",
                    "بازنشانی شد — برای ذخیره Apply Hotkeys یا Apply & Close را بزنید.",
                )
                .into_owned();
            }
        });
    }

    fn show_notes(&mut self, ui: &mut egui::Ui, p: &Palette, lang: Lang) {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold_text(
                pick(
                    lang,
                    "Technical Notes & Bandwidth Guide",
                    "نکات فنی و راهنمای پهنای باند",
                )
                .as_ref(),
                14.0,
                p.text_primary,
            ));
            ui.add_space(10.0);

            ui.columns(3, |cols| {
                let cards = [
                    (
                        pick(lang, "1 Active Group", "۱ گروه فعال"),
                        "~1.6 Mbps",
                        "189 pkt/s",
                    ),
                    (
                        pick(lang, "3 Active Groups", "۳ گروه فعال"),
                        "~4.8 Mbps",
                        "567 pkt/s",
                    ),
                    (
                        pick(lang, "6 Active Groups", "۶ گروه فعال"),
                        "~9.6 Mbps",
                        "1,134 pkt/s",
                    ),
                ];
                for (i, (title, rate, pkts)) in cards.iter().enumerate() {
                    nested_frame(p, 10.0).show(&mut cols[i], |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new(title.as_ref())
                                    .size(11.5)
                                    .color(p.text_primary),
                            );
                            ui.label(bold_text(*rate, 15.0, p.accent));
                            ui.label(
                                egui::RichText::new(*pkts)
                                    .size(10.5)
                                    .color(p.text_secondary),
                            );
                        });
                    });
                }
            });

            ui.add_space(10.0);
            egui::Frame::none()
                .fill(p.amber_bg)
                .stroke(Stroke::new(1.0_f32, p.amber))
                .rounding(Rounding::same(6.0))
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(bold_text(
                        pick(
                            lang,
                            "Golden Tip for Lower Jitter & Better Stability:",
                            "پیشنهاد طلایی برای کیفیت و ثبات بالاتر:",
                        )
                        .as_ref(),
                        12.0,
                        p.amber,
                    ));
                    ui.label(
                        egui::RichText::new(
                            pick(
                                lang,
                                "Create fewer Audio Groups by grouping related apps together. Fewer groups reduce UDP packet traffic on your router and prevent jitter.",
                                "تعداد گروه‌های کمتری بسازید و برنامه‌های هم‌جهت را داخل یک گروه مشترک تجمیع کنید تا ترافیک UDP و جیتر شبکه کاهش یابد.",
                            )
                            .as_ref(),
                        )
                        .size(11.5)
                        .color(p.text_primary),
                    );
                });
        });

        ui.add_space(12.0);

        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold_text(
                pick(
                    lang,
                    "Limitations & Best Practices (Do's & Don'ts)",
                    "محدودیت‌ها و نکات کلیدی",
                )
                .as_ref(),
                13.0,
                p.text_primary,
            ));
            ui.add_space(6.0);
            for (en, fa) in [
                (
                    "• Wired Ethernet: Prefer LAN cable over Wi-Fi between two PCs for near-zero jitter.",
                    "• کابل شبکه (Ethernet): بین دو سیستم ترجیحاً از کابل LAN استفاده کنید تا نوسان پکت صفر شود.",
                ),
                (
                    "• Windows Firewall: Ensure inbound UDP port 6980 is allowed on the receiving PC.",
                    "• فایروال ویندوز: پورت UDP 6980 نباید روی سیستم مقصد مسدود باشد.",
                ),
                (
                    "• Sample Rate: Keep Windows audio devices at 48,000 Hz to avoid resampling overhead.",
                    "• نرخ نمونه‌برداری: کارت‌های صوتی را روی 48,000 Hz بگذارید.",
                ),
                (
                    "• Unused Groups: Remove unused groups since active silent streams still emit UDP packets.",
                    "• گروه‌های بلااستفاده: گروه‌های بدون استفاده را حذف کنید تا ترافیک خالی UDP قطع شود.",
                ),
            ] {
                ui.label(
                    egui::RichText::new(pick(lang, en, fa).as_ref())
                        .size(11.5)
                        .color(p.text_primary),
                );
            }
        });
    }

    fn show_about(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        p: &Palette,
        lang: Lang,
        logo_tex: Option<&egui::TextureHandle>,
    ) {
        // Brand & Links Card
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if let Some(tex) = logo_tex {
                    ui.image((tex.id(), Vec2::new(46.0, 46.0)));
                }
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(bold_text("WeWill VBAN", 18.0, p.text_primary));
                        status_badge(ui, CURRENT_VERSION_TAG, p.accent_bg, p.accent);
                        status_badge(ui, "RUST NATIVE", p.nested_bg, p.text_secondary);
                    });
                    ui.label(
                        egui::RichText::new(
                            "Virtual Audio Network Streamer & Stream Deck Controller",
                        )
                        .size(12.0)
                        .color(p.text_secondary),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Designed & built by WeWill Creators for ultra-low latency studio audio routing.",
                        )
                        .size(11.0)
                        .color(p.text_secondary),
                    );
                });
            });
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                if accent_button(ui, p, "creators.wewill.club", Vec2::new(0.0, 30.0)).clicked() {
                    let _ = open::that("https://creators.wewill.club");
                }
                if ui.button("Terms of Service (wewill.club/tos)").clicked() {
                    let _ = open::that("https://wewill.club/tos");
                }
                if ui.button("GitHub Releases").clicked() {
                    let _ = open::that(RELEASES_PAGE_URL);
                }
            });
        });

        ui.add_space(12.0);

        // Updates Card
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold_text(
                "UPDATES (GITHUB RELEASES)",
                10.5,
                p.text_secondary,
            ));
            ui.add_space(8.0);
            let mut auto_check = state.check_updates_on_startup();
            if ui
                .checkbox(
                    &mut auto_check,
                    pick(
                        lang,
                        "Auto-check on startup & when online (no background polling)",
                        "بررسی خودکار هنگام اجرا (بدون پولینگ پس‌زمینه)",
                    )
                    .as_ref(),
                )
                .changed()
            {
                state.set_check_updates_on_startup(auto_check);
            }
            ui.add_space(6.0);
            nested_frame(p, 10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let upd_text = state
                    .latest_update()
                    .map(|u| (u.status, u.message, u.release_url))
                    .unwrap_or_else(|| {
                        (
                            UpdateCheckStatus::Unavailable,
                            format!("Current version: {CURRENT_VERSION_TAG}"),
                            RELEASES_PAGE_URL.to_string(),
                        )
                    });
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(shape_if_rtl(&upd_text.1).as_ref())
                            .size(11.5)
                            .color(p.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(pick(lang, "Check for Updates", "بررسی آپدیت").as_ref())
                            .clicked()
                        {
                            let res = check_for_updates();
                            self.status_is_error = false;
                            self.status_message = res.message.clone();
                            state.set_latest_update(res);
                        }
                        if upd_text.0 == UpdateCheckStatus::UpdateAvailable
                            && accent_button(
                                ui,
                                p,
                                pick(lang, "Download Update", "دانلود آپدیت").as_ref(),
                                Vec2::new(0.0, 26.0),
                            )
                            .clicked()
                        {
                            let _ = open::that(&upd_text.2);
                        }
                    });
                });
            });
        });

        ui.add_space(12.0);

        // System & Runtime Report Card
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold_text(
                pick(
                    lang,
                    "SYSTEM & RUNTIME REPORT",
                    "گزارش وضعیت کارکرد برنامه",
                )
                .as_ref(),
                10.5,
                p.text_secondary,
            ));
            ui.add_space(8.0);
            egui::Grid::new("runtime_report_grid")
                .num_columns(2)
                .spacing([18.0, 6.0])
                .show(ui, |ui| {
                    ui.label(bold_text("Local IP Address:", 12.0, p.text_primary));
                    ui.label(
                        egui::RichText::new(state.local_ip())
                            .monospace()
                            .size(12.0)
                            .color(p.accent),
                    );
                    ui.end_row();

                    ui.label(bold_text("Audio Engine:", 12.0, p.text_primary));
                    ui.label(
                        egui::RichText::new("48,000 Hz, 16-bit PCM Stereo (256 samples / 5.33 ms)")
                            .size(12.0)
                            .color(p.text_primary),
                    );
                    ui.end_row();

                    ui.label(bold_text("Active Groups:", 12.0, p.text_primary));
                    ui.label(
                        egui::RichText::new(format!(
                            "{} Audio Group(s) Configured",
                            state.groups().len()
                        ))
                        .size(12.0)
                        .color(p.text_primary),
                    );
                    ui.end_row();

                    ui.label(bold_text("Stream Deck IPC Pipe:", 12.0, p.text_primary));
                    ui.label(
                        egui::RichText::new(r"\\.\pipe\WeWillVBAN_IPC")
                            .monospace()
                            .size(12.0)
                            .color(p.text_primary),
                    );
                    ui.end_row();

                    ui.label(bold_text("Runtime Engine:", 12.0, p.text_primary));
                    ui.label(
                        egui::RichText::new("Rust Native + eframe/egui (glow OpenGL)")
                            .size(12.0)
                            .color(p.text_primary),
                    );
                    ui.end_row();
                });
        });

        ui.add_space(10.0);
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new("© 2026 WeWill Creators. All rights reserved.")
                    .size(11.0)
                    .color(p.text_secondary),
            );
        });
    }
}

fn egui_key_to_name(key: egui::Key) -> Option<&'static str> {
    use egui::Key::*;
    Some(match key {
        A => "A", B => "B", C => "C", D => "D", E => "E", F => "F", G => "G",
        H => "H", I => "I", J => "J", K => "K", L => "L", M => "M", N => "N",
        O => "O", P => "P", Q => "Q", R => "R", S => "S", T => "T", U => "U",
        V => "V", W => "W", X => "X", Y => "Y", Z => "Z",
        Num0 => "D0", Num1 => "D1", Num2 => "D2", Num3 => "D3", Num4 => "D4",
        Num5 => "D5", Num6 => "D6", Num7 => "D7", Num8 => "D8", Num9 => "D9",
        Space => "Space", ArrowUp => "Up", ArrowDown => "Down",
        ArrowLeft => "Left", ArrowRight => "Right", Enter => "Enter", Tab => "Tab",
        Insert => "Insert", Home => "Home", End => "End",
        PageUp => "PageUp", PageDown => "PageDown",
        Minus => "Minus", Equals => "Equals", Plus => "Plus",
        Comma => "Comma", Period => "Period", Slash => "Slash", Backslash => "Backslash",
        Semicolon => "Semicolon", Quote => "Quote",
        OpenBracket => "OpenBracket", CloseBracket => "CloseBracket", Backtick => "Backtick",
        F1 => "F1", F2 => "F2", F3 => "F3", F4 => "F4", F5 => "F5", F6 => "F6",
        F7 => "F7", F8 => "F8", F9 => "F9", F10 => "F10", F11 => "F11", F12 => "F12",
        _ => return None,
    })
}

#[allow(dead_code)]
fn _unused_color_ref() -> Color32 {
    Color32::TRANSPARENT
}
