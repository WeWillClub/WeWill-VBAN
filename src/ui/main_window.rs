use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Rounding, Stroke, Vec2};

use crate::app::AppState;
use crate::audio::AudioSourceType;
use crate::ipc::IpcHost;
use crate::network::BandwidthState;
use crate::platform::{log_message, HotkeyService, UpdateCheckStatus};
use crate::ui::help_window::HelpWindowState;
use crate::ui::i18n::{pick, shape_if_rtl, Lang};
use crate::ui::process_selector::ProcessSelectorState;
use crate::ui::settings_window::SettingsWindowState;
use crate::ui::theme::{
    accent_button, accent_check_button, accent_slider, apply_dwm_window_theme, apply_theme,
    bold_text, card_frame, contrast_text_for, draw_bw_icon, draw_check_icon, draw_copy_icon,
    draw_obs_vu_meter, load_logo_texture, nested_frame, pill_frame, read_system_theme,
    resolve_palette, secondary_button, semibold_text, status_badge, toggle_button, Palette,
    SystemThemeSnapshot,
};
use crate::ui::tray::{hide_host_window_win32, restore_window_win32, SystemTray, WINDOW_TITLE};

const MAIN_VIEWPORT_ID: &str = "wewill_vban_main_window";

/// Shared mutable UI state rendered inside a deferred child viewport so the hidden ROOT
/// viewport stays completely asleep while the window is open (zero double swap_buffers)
/// and destroys the child OpenGL surface cleanly when closed (~0.16% CPU in tray).
struct WeWillVbanUi {
    state: Arc<AppState>,
    hotkeys: Option<Arc<HotkeyService>>,
    logo_texture: Option<egui::TextureHandle>,
    process_selector: ProcessSelectorState,
    settings_window: SettingsWindowState,
    help_window: HelpWindowState,
    ip_edit_buf: String,
    port_edit_buf: String,
    stream_edit_buf: String,
    name_edit_buf: String,
    last_synced_group_id: String,
    copied_ip_until: Option<Instant>,
    applied_palette: Option<Palette>,
    sys_theme: SystemThemeSnapshot,
    last_sys_poll: Option<Instant>,
    dwm_apply_frames: u8,
}

impl WeWillVbanUi {
    fn sync_selected_group_buffers(&mut self) {
        let groups = self.state.groups();
        let idx = self.state.selected_group_idx();
        if let Some(g) = groups.get(idx) {
            self.last_synced_group_id = g.id.clone();
            self.name_edit_buf = g.name();
            self.ip_edit_buf = g.target_ip();
            self.port_edit_buf = g.target_port().to_string();
            self.stream_edit_buf = g.stream_name();
        }
    }
}

/// Main desktop application using an invisible idle ROOT viewport + destructible deferred child viewport.
/// Closing the window completely destroys the visible OpenGL surface (~0.16% CPU in tray) while
/// keeping a single winit EventLoop so the window can be reopened infinitely many times.
pub struct WeWillVbanApp {
    state: Arc<AppState>,
    tray: Option<SystemTray>,
    ui: Arc<Mutex<WeWillVbanUi>>,
    window_open: bool,
    child_closed_flag: Arc<AtomicBool>,
    pending_trim_frames: u8,
    poll_guard_until: Option<Instant>,
    root_frame_count: u8,
    host_hidden: bool,
}

impl WeWillVbanApp {
    pub fn new(
        state: Arc<AppState>,
        tray: Option<SystemTray>,
        hotkeys: Option<Arc<HotkeyService>>,
        start_open: bool,
    ) -> Self {
        state.gui_open.store(start_open, Ordering::Release);
        state.window_visible.store(start_open, Ordering::Release);
        let mut ui = WeWillVbanUi {
            state: Arc::clone(&state),
            hotkeys,
            logo_texture: None,
            process_selector: ProcessSelectorState::default(),
            settings_window: SettingsWindowState::default(),
            help_window: HelpWindowState::default(),
            ip_edit_buf: String::new(),
            port_edit_buf: String::new(),
            stream_edit_buf: String::new(),
            name_edit_buf: String::new(),
            last_synced_group_id: String::new(),
            copied_ip_until: None,
            applied_palette: None,
            sys_theme: read_system_theme(),
            last_sys_poll: None,
            dwm_apply_frames: 3,
        };
        ui.sync_selected_group_buffers();
        Self {
            state,
            tray,
            ui: Arc::new(Mutex::new(ui)),
            window_open: start_open,
            child_closed_flag: Arc::new(AtomicBool::new(false)),
            pending_trim_frames: if start_open { 0 } else { 2 },
            poll_guard_until: None,
            root_frame_count: 0,
            host_hidden: false,
        }
    }
}

impl eframe::App for WeWillVbanApp {
    fn update(&mut self, root_ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(tray) = &self.tray {
            tray.set_root_context(root_ctx.clone());
        }

        // eframe calls window.set_visible(true) unconditionally after frame 0 inside post_rendering().
        // Schedule one extra ROOT tick and hide the tiny offscreen host window via Win32 SW_HIDE
        // + WS_EX_TOOLWINDOW without invoking egui's Visible(false) command.
        if !self.host_hidden {
            if self.root_frame_count == 0 {
                self.root_frame_count = 1;
                root_ctx.request_repaint_of(egui::ViewportId::ROOT);
            } else {
                self.host_hidden = true;
                hide_host_window_win32();
            }
        }

        if self.state.exit_requested.load(Ordering::Acquire) {
            log_message("ROOT: exit_requested detected; closing host viewport.");
            root_ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            // ViewportCommand::Close only enqueues ViewportEvent::Close; request one more
            // ROOT frame so epi_integration marks should_close() = true and runs on_exit().
            root_ctx.request_repaint_of(egui::ViewportId::ROOT);
            return;
        }

        if self.child_closed_flag.swap(false, Ordering::AcqRel) {
            log_message("ROOT: destroying deferred child viewport.");
            self.window_open = false;
            self.pending_trim_frames = 2;
            // Keep one ROOT wakeup alive past any pending child repaint timers (33ms / short fade).
            // Otherwise eframe 0.29 (run.rs:158-172) sets ControlFlow::Poll when the destroyed
            // child's timer expires with an empty map, pegging 1 CPU core forever.
            self.poll_guard_until = Some(Instant::now() + Duration::from_millis(300));
            self.state.gui_open.store(false, Ordering::Release);
            self.state.window_visible.store(false, Ordering::Release);
        }

        if self.state.show_window_requested.swap(false, Ordering::AcqRel) {
            if self.window_open {
                restore_window_win32();
            } else {
                log_message("ROOT: reopening deferred child viewport.");
                self.window_open = true;
                self.child_closed_flag.store(false, Ordering::Release);
                self.pending_trim_frames = 0;
                self.poll_guard_until = None;
                if let Ok(mut ui_state) = self.ui.lock() {
                    ui_state.dwm_apply_frames = 3;
                    ui_state.last_sys_poll = None;
                }
                self.state.gui_open.store(true, Ordering::Release);
                self.state.window_visible.store(true, Ordering::Release);
            }
        }

        if !self.window_open {
            if self.pending_trim_frames > 0 {
                self.pending_trim_frames -= 1;
                if self.pending_trim_frames == 0 {
                    trim_working_set();
                } else {
                    root_ctx.request_repaint_of(egui::ViewportId::ROOT);
                }
            }
            if let Some(deadline) = self.poll_guard_until {
                let now = Instant::now();
                if now < deadline {
                    root_ctx.request_repaint_after_for(deadline - now, egui::ViewportId::ROOT);
                } else {
                    self.poll_guard_until = None;
                    trim_working_set();
                }
            }
            return;
        }

        let mut builder = egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_inner_size([1120.0, 780.0])
            .with_min_inner_size([880.0, 620.0])
            .with_visible(true)
            .with_taskbar(true);
        if let Some(icon) = crate::ui::theme::load_window_icon() {
            builder = builder.with_icon(Arc::new(icon));
        }

        let child_id = egui::ViewportId::from_hash_of(MAIN_VIEWPORT_ID);
        let ui_ref = Arc::clone(&self.ui);
        let state_ref = Arc::clone(&self.state);
        let closed_ref = Arc::clone(&self.child_closed_flag);

        root_ctx.show_viewport_deferred(child_id, builder, move |ctx, _class| {
            if ctx.input(|i| i.viewport().close_requested()) {
                log_message("Child viewport received close_requested; notifying ROOT.");
                closed_ref.store(true, Ordering::Release);
                state_ref.gui_open.store(false, Ordering::Release);
                state_ref.window_visible.store(false, Ordering::Release);
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                return;
            }

            if let Ok(mut ui_state) = ui_ref.lock() {
                ui_state.render_main_ui(ctx);
            }
            ctx.request_repaint_after(Duration::from_millis(33));
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        log_message("on_exit: destroying tray...");
        if let Some(tray) = &self.tray {
            tray.destroy();
        }
        log_message("on_exit: calling state.shutdown()...");
        self.state.exit_requested.store(true, Ordering::Release);
        self.state.shutdown();
        log_message("on_exit: complete.");
    }
}

impl WeWillVbanUi {
    fn render_main_ui(&mut self, ctx: &egui::Context) {
        // Poll Windows Dark/Light + DWM Accent color every 2s while window is open (0 cost in tray).
        let should_poll = self
            .last_sys_poll
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        if should_poll {
            self.last_sys_poll = Some(Instant::now());
            self.sys_theme = read_system_theme();
        }

        let current_theme = self.state.theme();
        let current_accent = self.state.accent_preset();
        let lang = Lang::parse(&self.state.language());
        let p = resolve_palette(&current_theme, &current_accent, self.sys_theme);

        if self.applied_palette != Some(p) {
            apply_theme(ctx, &p);
            self.applied_palette = Some(p);
            self.dwm_apply_frames = 2;
        }

        if self.dwm_apply_frames > 0 {
            self.dwm_apply_frames -= 1;
            apply_dwm_window_theme(WINDOW_TITLE, p.is_dark, p.chrome_bg);
        }

        if self.logo_texture.is_none() {
            self.logo_texture = load_logo_texture(ctx);
        }

        // ------------------------------------------------------------------
        // Top Navigation Bar (matches real_app_raw.png / MainWindow.xaml)
        // ------------------------------------------------------------------
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::none()
                    .fill(p.chrome_bg)
                    .inner_margin(egui::Margin::symmetric(18.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;

                    // Brand & Logo
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if let Some(tex) = &self.logo_texture {
                            ui.image((tex.id(), Vec2::new(36.0, 36.0)));
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(bold_text("WeWill VBAN", 16.0, p.text_primary));
                            if ui
                                .add(
                                    egui::Label::new(
                                        RichText::new("made in wewill creators")
                                            .size(11.0)
                                            .color(p.text_secondary),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_text("Visit creators.wewill.club")
                                .clicked()
                            {
                                let _ = open::that("https://creators.wewill.club");
                            }
                        });
                    });

                    ui.add_space(10.0);

                    // Local IP Pill (exact 32px height matching top-bar buttons + vector Copy icon)
                    let local_ip = self.state.local_ip();
                    let copied = self
                        .copied_ip_until
                        .is_some_and(|until| Instant::now() < until);
                    let ip_resp = pill_frame(
                        p.card_bg,
                        if copied {
                            p.accent
                        } else if p.is_dark {
                            Color32::from_rgb(0x46, 0x46, 0x46)
                        } else {
                            p.border
                        },
                    )
                    .show(ui, |ui| {
                        ui.set_min_height(30.0);
                        ui.horizontal(|ui| {
                            ui.set_height(30.0);
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if copied {
                                draw_check_icon(ui, p.accent);
                                ui.label(bold_text(
                                    format!("{} {local_ip}", pick(lang, "Copied", "کپی شد")),
                                    11.5,
                                    p.accent,
                                ));
                            } else {
                                ui.label(bold_text(
                                    format!(
                                        "{} {local_ip}",
                                        pick(lang, "ip address from:", "ip:")
                                    ),
                                    11.5,
                                    p.accent,
                                ));
                                draw_copy_icon(ui, p.text_secondary);
                                ui.label(
                                    RichText::new(
                                        pick(
                                            lang,
                                            "(Enter this in OBS / Receptor)",
                                            "(در OBS وارد کنید)",
                                        )
                                        .as_ref(),
                                    )
                                    .size(11.0)
                                    .color(p.text_secondary),
                                );
                            }
                        });
                    })
                    .response
                    .interact(egui::Sense::click())
                    .on_hover_text(
                        pick(
                            lang,
                            "Click to copy IP address (Enter this in OBS / Receptor)",
                            "برای کپی کردن آی‌پی کلیک کنید",
                        )
                        .as_ref(),
                    );
                    if ip_resp.clicked() {
                        ctx.copy_text(local_ip);
                        self.copied_ip_until = Some(Instant::now() + Duration::from_secs(2));
                    }

                    // Bandwidth Pill (exact 32px height matching IP pill and buttons + crisp vector indicator)
                    let bw = self.state.bandwidth_snapshot();
                    let is_bw_warn = matches!(bw.state, BandwidthState::Warning | BandwidthState::Critical);
                    let (bw_fg, bw_border, bw_bg) = match bw.state {
                        BandwidthState::Critical => (p.red, p.red, p.red_bg),
                        BandwidthState::Warning => (p.amber, p.amber, p.amber_bg),
                        BandwidthState::Normal => (
                            p.green,
                            if p.is_dark {
                                Color32::from_rgb(0x46, 0x46, 0x46)
                            } else {
                                p.border
                            },
                            if p.is_dark {
                                Color32::from_rgb(0x28, 0x2F, 0x2C)
                            } else {
                                p.green_bg
                            },
                        ),
                    };
                    let bw_resp = pill_frame(bw_bg, bw_border)
                        .show(ui, |ui| {
                            ui.set_min_height(30.0);
                            ui.horizontal(|ui| {
                                ui.set_height(30.0);
                                ui.spacing_mut().item_spacing.x = 5.0;
                                draw_bw_icon(ui, is_bw_warn, bw_fg);
                                ui.label(semibold_text(
                                    format!("VBAN {:.1}", bw.vban_audio_mbps),
                                    11.5,
                                    p.text_primary,
                                ));
                                ui.label(
                                    RichText::new("·")
                                        .size(11.5)
                                        .color(p.text_secondary),
                                );
                                ui.label(semibold_text(
                                    format!(
                                        "Sys {:.1}/{:.0} Mbps",
                                        bw.current_usage_mbps,
                                        bw.total_link_capacity_mbps
                                    ),
                                    11.5,
                                    bw_fg,
                                ));
                                ui.label(
                                    RichText::new(format!(
                                        "({:.1} free)",
                                        bw.free_bandwidth_mbps
                                    ))
                                    .size(11.0)
                                    .color(p.text_secondary),
                                );
                            });
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_text(
                            format!(
                                "{}: {:.2} Mbps\n{}: {:.1} / {:.0} Mbps ({})\n{}: {:.1} Mbps\n\n{}",
                                pick(lang, "WeWill VBAN (UDP audio)", "مصرف WeWill VBAN"),
                                bw.vban_audio_mbps,
                                pick(lang, "Total PC network traffic", "کل ترافیک سیستم"),
                                bw.current_usage_mbps,
                                bw.total_link_capacity_mbps,
                                bw.interface_name,
                                pick(lang, "Free bandwidth", "پهنای باند خالی"),
                                bw.free_bandwidth_mbps,
                                pick(
                                    lang,
                                    "Click for detailed network breakdown (StreamDock plugin uses 0 Mbps LAN).",
                                    "برای جزئیات کامل شبکه کلیک کنید (پلاگین StreamDock صفر Mbps شبکه مصرف می‌کند).",
                                )
                            ),
                        );
                    if bw_resp.clicked() {
                        self.help_window.tab_idx = 5;
                        self.help_window.open = true;
                        self.settings_window.open = false;
                    }

                    // Right Controls: Settings, Help & Guide, Update Pill (always LTR)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let settings_open = self.settings_window.open;
                        let settings_resp = if settings_open {
                            accent_button(
                                ui,
                                &p,
                                pick(lang, "Settings", "تنظیمات").as_ref(),
                                Vec2::new(78.0, 32.0),
                            )
                        } else {
                            secondary_button(
                                ui,
                                &p,
                                pick(lang, "Settings", "تنظیمات").as_ref(),
                                p.text_primary,
                                Vec2::new(78.0, 32.0),
                            )
                        };
                        if settings_resp.clicked() {
                            if settings_open {
                                self.settings_window.open = false;
                            } else {
                                self.help_window.open = false;
                                self.settings_window.open(&self.state);
                            }
                        }

                        let help_open = self.help_window.open;
                        let help_resp = if help_open {
                            accent_button(
                                ui,
                                &p,
                                pick(lang, "? Help & Guide", "? راهنما").as_ref(),
                                Vec2::new(108.0, 32.0),
                            )
                        } else {
                            secondary_button(
                                ui,
                                &p,
                                pick(lang, "? Help & Guide", "? راهنما").as_ref(),
                                p.text_primary,
                                Vec2::new(108.0, 32.0),
                            )
                        };
                        if help_resp.clicked() {
                            if help_open {
                                self.help_window.open = false;
                            } else {
                                self.settings_window.open = false;
                                self.help_window.open = true;
                            }
                        }

                        if let Some(upd) = self.state.latest_update() {
                            if upd.status == UpdateCheckStatus::UpdateAvailable
                                && ui
                                    .add(
                                        egui::Button::new(bold_text(
                                            format!("↑ {}", upd.latest_version_tag),
                                            11.0,
                                            p.green,
                                        ))
                                        .fill(p.green_bg)
                                        .stroke(Stroke::new(1.0_f32, p.green))
                                        .rounding(Rounding::same(2.0))
                                        .min_size(Vec2::new(0.0, 32.0)),
                                    )
                                    .clicked()
                            {
                                let _ = open::that(&upd.release_url);
                            }
                        }
                    });
                });
            });

        // Subtle 1px horizontal separator below Top Bar (matches real_app_raw.png)
        egui::TopBottomPanel::top("top_bar_sep")
            .exact_height(1.0)
            .frame(egui::Frame::none().fill(p.border))
            .show(ctx, |_| {});

        // ------------------------------------------------------------------
        // Left Sidebar: Audio Groups (290 px, matches real_app_raw.png)
        // ------------------------------------------------------------------
        let groups = self.state.groups();
        let selected_idx = self.state.selected_group_idx();

        egui::SidePanel::left("groups_panel")
            .resizable(true)
            .default_width(290.0)
            .width_range(240.0..=360.0)
            .frame(
                egui::Frame::none()
                    .fill(p.chrome_bg)
                    .inner_margin(egui::Margin::symmetric(12.0, 14.0)),
            )
            .show(ctx, |ui| {
                if self.state.is_master_muted() {
                    if ui
                        .add(
                            egui::Button::new(bold_text(
                                pick(lang, "Master Muted", "میوت کل فعال").as_ref(),
                                12.0,
                                Color32::WHITE,
                            ))
                            .fill(p.red)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::same(2.0))
                            .min_size(Vec2::new(ui.available_width(), 30.0)),
                        )
                        .clicked()
                    {
                        self.state.toggle_master_mute();
                    }
                    ui.add_space(10.0);
                }

                ui.label(bold_text(
                    pick(lang, "AUDIO GROUPS", "گروه‌های صوتی").as_ref(),
                    11.0,
                    p.text_secondary,
                ));
                ui.add_space(6.0);

                let bottom_btn_h = 46.0;
                let scroll_h = (ui.available_height() - bottom_btn_h - 8.0).max(100.0);

                egui::ScrollArea::vertical()
                    .max_height(scroll_h)
                    .show(ui, |ui| {
                        for (idx, g) in groups.iter().enumerate() {
                            let is_selected = idx == selected_idx
                                && !self.settings_window.open
                                && !self.help_window.open;
                            let border_color = if is_selected { p.accent } else { p.border };
                            let border_w = if is_selected { 1.5_f32 } else { 1.0_f32 };
                            let bg = if is_selected {
                                p.selected_bg
                            } else {
                                p.card_bg
                            };
                            let sel_fg = contrast_text_for(p.selected_bg);
                            let title_fg = if is_selected {
                                sel_fg
                            } else if g.is_muted() {
                                p.red
                            } else {
                                p.text_primary
                            };
                            let sub_fg = if is_selected {
                                Color32::from_rgba_unmultiplied(sel_fg.r(), sel_fg.g(), sel_fg.b(), 215)
                            } else {
                                p.text_secondary
                            };
                            let (badge_bg, badge_fg) = if is_selected {
                                if sel_fg == Color32::WHITE {
                                    (Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 105), Color32::WHITE)
                                } else {
                                    (Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 150), sel_fg)
                                }
                            } else {
                                (p.accent, p.accent_text)
                            };

                            let resp = egui::Frame::none()
                                .fill(bg)
                                .stroke(Stroke::new(border_w, border_color))
                                .rounding(Rounding::same(6.0))
                                .inner_margin(egui::Margin::symmetric(12.0, 10.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let gname = g.name();
                                        let name_shaped = shape_if_rtl(&gname);
                                        let name_text = if g.is_muted() {
                                            format!("[M] {name_shaped}")
                                        } else {
                                            name_shaped.into_owned()
                                        };
                                        let stream_label = {
                                            let s = g.stream_name();
                                            if s.trim().is_empty() {
                                                "stream".to_string()
                                            } else {
                                                s
                                            }
                                        };
                                        let galley = ui.painter().layout_no_wrap(
                                            stream_label.clone(),
                                            egui::FontId::new(
                                                10.0,
                                                egui::FontFamily::Name("bold".into()),
                                            ),
                                            badge_fg,
                                        );
                                        let badge_w = galley.size().x + 12.0;

                                        // Group name on left, stream badge pinned FLUSH RIGHT (matches real_app_raw.png)
                                        ui.label(bold_text(name_text, 13.5, title_fg));
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                let (badge_rect, _) = ui.allocate_exact_size(
                                                    Vec2::new(badge_w, 17.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().rect_filled(
                                                    badge_rect,
                                                    Rounding::same(3.0),
                                                    badge_bg,
                                                );
                                                ui.painter().text(
                                                    badge_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    &stream_label,
                                                    egui::FontId::new(
                                                        10.0,
                                                        egui::FontFamily::Name("bold".into()),
                                                    ),
                                                    badge_fg,
                                                );
                                            },
                                        );
                                    });
                                    ui.add_space(2.0);
                                    let count = g.sources().len();
                                    let src_label = match lang {
                                        Lang::En => format!("{count} Audio Sources"),
                                        Lang::Fa => format!(
                                            "{count} {}",
                                            pick(lang, "Sources", "منبع صدا")
                                        ),
                                    };
                                    ui.label(RichText::new(src_label).size(11.0).color(sub_fg));
                                    ui.add_space(5.0);
                                    draw_obs_vu_meter(
                                        ui,
                                        &p,
                                        g.peak_meter_level(),
                                        ui.available_width(),
                                        4.0,
                                    );
                                })
                                .response
                                .interact(egui::Sense::click());

                            if resp.clicked() {
                                self.state.set_selected_group_idx(idx);
                                self.sync_selected_group_buffers();
                                self.settings_window.open = false;
                                self.help_window.open = false;
                            }
                            ui.add_space(6.0);
                        }
                    });

                ui.add_space(8.0);
                if accent_button(
                    ui,
                    &p,
                    pick(lang, "+ New Audio Group", "+ گروه صوتی جدید").as_ref(),
                    Vec2::new(ui.available_width(), 38.0),
                )
                .clicked()
                {
                    self.state.add_new_group();
                    self.sync_selected_group_buffers();
                    self.settings_window.open = false;
                    self.help_window.open = false;
                }
            });

        // Subtle 1px vertical separator between Sidebar and Right Area (matches real_app_raw.png)
        egui::SidePanel::left("sidebar_sep")
            .exact_width(1.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(p.border))
            .show(ctx, |_| {});

        // ------------------------------------------------------------------
        // Right Workspace: Docked Settings Panel / Help Panel / Mixer Cards
        // ------------------------------------------------------------------
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(p.page_bg)
                    .inner_margin(egui::Margin::same(20.0)),
            )
            .show(ctx, |ui| {
                if self.settings_window.open {
                    self.settings_window.show_panel(
                        ctx,
                        ui,
                        &self.state,
                        self.hotkeys.as_deref(),
                        &p,
                        lang,
                        self.logo_texture.as_ref(),
                    );
                    return;
                }
                if self.help_window.open {
                    let bw_live = self.state.bandwidth_snapshot();
                    self.help_window.show_panel(ui, &p, lang, &bw_live);
                    return;
                }

                let groups = self.state.groups();
                let idx = self.state.selected_group_idx();
                let Some(group) = groups.get(idx).cloned() else {
                    ui.label(
                        pick(
                            lang,
                            "No audio groups configured. Click '+ New Audio Group' to create one.",
                            "هیچ گروه صوتی ساخته نشده است. روی «گروه صوتی جدید» کلیک کنید.",
                        )
                        .as_ref(),
                    );
                    return;
                };

                if group.id != self.last_synced_group_id {
                    self.sync_selected_group_buffers();
                }

                egui::ScrollArea::vertical().show(ui, |ui| {
                    // --- CARD 1: Group Header Card ---
                    card_frame(&p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let name_dirty = self.name_edit_buf.trim() != group.name();
                            ui.add(
                                egui::TextEdit::singleline(&mut self.name_edit_buf)
                                    .font(egui::FontId::new(
                                        19.0,
                                        egui::FontFamily::Name("bold".into()),
                                    ))
                                    .desired_width(240.0),
                            );
                            if name_dirty
                                && accent_check_button(ui, &p, Vec2::new(34.0, 30.0)).clicked()
                            {
                                group.set_name(self.name_edit_buf.trim());
                                self.state.save_configuration();
                            }

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if secondary_button(
                                        ui,
                                        &p,
                                        pick(lang, "Delete Group", "حذف گروه").as_ref(),
                                        p.danger_text,
                                        Vec2::new(0.0, 30.0),
                                    )
                                    .clicked()
                                    {
                                        self.state.remove_group(idx);
                                        self.sync_selected_group_buffers();
                                    }

                                    let is_muted = group.is_muted();
                                    if toggle_button(
                                        ui,
                                        &p,
                                        pick(lang, "MUTE GROUP", "میوت گروه").as_ref(),
                                        is_muted,
                                        p.red,
                                        Color32::WHITE,
                                    )
                                    .clicked()
                                    {
                                        group.set_muted(!is_muted);
                                        self.state
                                            .notify_manual_mute_changed(Some(&group.id), None);
                                    }
                                },
                            );
                        });

                        ui.add_space(14.0);

                        // Master Volume Slider
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(112.0, 22.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label(bold_text(
                                        pick(lang, "Master Volume", "ولوم مستر").as_ref(),
                                        13.0,
                                        p.text_primary,
                                    ));
                                },
                            );
                            let mut vol = group.master_volume();
                            let slider_w = (ui.available_width() - 62.0).max(80.0);
                            if accent_slider(ui, &p, &mut vol, slider_w) {
                                group.set_master_volume(vol);
                            }
                            ui.allocate_ui_with_layout(
                                Vec2::new(48.0, 22.0),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(bold_text(
                                        format!("{}%", group.master_volume_percent()),
                                        12.5,
                                        p.text_primary,
                                    ));
                                },
                            );
                        });

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(
                                    pick(
                                        lang,
                                        "VU Master Peak (dBFS)",
                                        "سطح اوج صدا (dBFS)",
                                    )
                                    .as_ref(),
                                )
                                .size(11.0)
                                .color(p.text_secondary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(bold_text(group.peak_db_text(), 11.0, p.accent));
                                },
                            );
                        });
                        ui.add_space(3.0);
                        draw_obs_vu_meter(
                            ui,
                            &p,
                            group.peak_meter_level(),
                            ui.available_width(),
                            8.0,
                        );
                    });

                    ui.add_space(14.0);

                    // --- CARD 2: VBAN Streaming Engine Card ---
                    card_frame(&p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(bold_text(
                                pick(
                                    lang,
                                    "VBAN Streaming Engine (OBS Studio Compatible)",
                                    "موتور ارسال VBAN (سازگار با OBS Studio)",
                                )
                                .as_ref(),
                                14.5,
                                p.text_primary,
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let streaming = group.is_streaming();
                                    let label = if streaming {
                                        pick(lang, "Streaming Active", "ارسال فعال")
                                    } else {
                                        pick(lang, "Streaming Paused", "ارسال متوقف")
                                    };
                                    if toggle_button(
                                        ui,
                                        &p,
                                        label.as_ref(),
                                        streaming,
                                        p.accent,
                                        p.accent_text,
                                    )
                                    .clicked()
                                    {
                                        group.set_streaming(!streaming);
                                        self.state.save_configuration();
                                    }
                                },
                            );
                        });

                        ui.add_space(12.0);

                        // 4-Column Inputs Row
                        ui.columns(4, |cols| {
                            cols[0].label(
                                RichText::new(
                                    pick(lang, "Target IP (Receiver PC):", "آی‌پی مقصد:")
                                        .as_ref(),
                                )
                                .size(11.0)
                                .color(p.text_secondary),
                            );
                            cols[0].horizontal(|ui| {
                                let dirty = self.ip_edit_buf.trim() != group.target_ip();
                                let w = (ui.available_width() - if dirty { 38.0 } else { 4.0 }).max(70.0);
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.ip_edit_buf)
                                        .desired_width(w),
                                );
                                if dirty
                                    && accent_check_button(ui, &p, Vec2::new(28.0, 26.0)).clicked()
                                {
                                    group.set_target_ip(self.ip_edit_buf.trim());
                                    self.state.save_configuration();
                                }
                            });

                            cols[1].label(
                                RichText::new(
                                    pick(lang, "UDP Port:", "پورت UDP:").as_ref(),
                                )
                                .size(11.0)
                                .color(p.text_secondary),
                            );
                            cols[1].horizontal(|ui| {
                                let dirty = self.port_edit_buf.trim()
                                    != group.target_port().to_string();
                                let w = (ui.available_width() - if dirty { 38.0 } else { 4.0 }).max(60.0);
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.port_edit_buf)
                                        .desired_width(w),
                                );
                                if dirty
                                    && accent_check_button(ui, &p, Vec2::new(28.0, 26.0)).clicked()
                                {
                                    if let Ok(port) = self.port_edit_buf.trim().parse::<u16>() {
                                        group.set_target_port(port);
                                        self.state.save_configuration();
                                    }
                                }
                            });

                            cols[2].label(
                                RichText::new(
                                    pick(
                                        lang,
                                        "Stream Name (16-char ASCII):",
                                        "نام Stream (حداکثر ۱۶ کاراکتر):",
                                    )
                                    .as_ref(),
                                )
                                .size(11.0)
                                .color(p.text_secondary),
                            );
                            cols[2].horizontal(|ui| {
                                let dirty = self.stream_edit_buf.trim() != group.stream_name();
                                let w = (ui.available_width() - if dirty { 38.0 } else { 4.0 }).max(70.0);
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.stream_edit_buf)
                                        .char_limit(16)
                                        .desired_width(w),
                                );
                                if dirty
                                    && accent_check_button(ui, &p, Vec2::new(28.0, 26.0)).clicked()
                                {
                                    group.set_stream_name(self.stream_edit_buf.trim());
                                    self.state.save_configuration();
                                }
                            });

                            cols[3].label(
                                RichText::new(
                                    pick(lang, "PCM Bit Format:", "فرمت صوتی PCM:").as_ref(),
                                )
                                .size(11.0)
                                .color(p.text_secondary),
                            );
                            let fmt_bit = group.format_bit();
                            let fmt_label = if fmt_bit == 0x10 {
                                "16-bit PCM (0x10 - VBCA)"
                            } else {
                                "16-bit PCM (0x01 - OBS)"
                            };
                            egui::ComboBox::from_id_salt("pcm_format_combo")
                                .width(cols[3].available_width())
                                .selected_text(fmt_label)
                                .show_ui(&mut cols[3], |ui| {
                                    if ui
                                        .selectable_label(
                                            fmt_bit != 0x10,
                                            "16-bit PCM (0x01 - OBS Standard)",
                                        )
                                        .clicked()
                                    {
                                        group.set_format_bit(0x01);
                                        self.state.save_configuration();
                                    }
                                    if ui
                                        .selectable_label(
                                            fmt_bit == 0x10,
                                            "16-bit PCM (0x10 - VBCA Codec)",
                                        )
                                        .clicked()
                                    {
                                        group.set_format_bit(0x10);
                                        self.state.save_configuration();
                                    }
                                });
                        });

                        ui.add_space(14.0);

                        // Network Metrics Pill
                        nested_frame(&p, 10.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(bold_text("Protocol: VBAN Audio", 12.0, p.text_primary));
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("48000 Hz Stereo")
                                        .size(12.0)
                                        .color(p.text_secondary),
                                );
                                ui.add_space(8.0);
                                ui.label(bold_text(
                                    format!("Packets: {:.1} /s", group.packets_per_second()),
                                    12.0,
                                    p.accent,
                                ));
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(format!(
                                        "Bitrate: {:.1} kbps",
                                        group.bitrate_kbps()
                                    ))
                                    .size(12.0)
                                    .color(p.text_primary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(bold_text(
                                            "OBS: VBAN Receptor Ready",
                                            11.0,
                                            p.accent,
                                        ));
                                    },
                                );
                            });
                        });
                    });

                    ui.add_space(14.0);

                    // --- CARD 3: Submix Audio Sources Card ---
                    card_frame(&p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let sources = group.sources();

                        ui.horizontal(|ui| {
                            ui.label(bold_text(
                                pick(lang, "Submix Audio Sources", "منابع صوتی این گروه").as_ref(),
                                14.5,
                                p.text_primary,
                            ));
                            ui.label(bold_text(
                                format!("({})", sources.len()),
                                14.5,
                                p.accent,
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if accent_button(
                                        ui,
                                        &p,
                                        pick(
                                            lang,
                                            "+ Add Application / Source",
                                            "+ افزودن برنامه / منبع",
                                        )
                                        .as_ref(),
                                        Vec2::new(190.0, 32.0),
                                    )
                                    .clicked()
                                    {
                                        self.process_selector.open_and_refresh(ui.ctx());
                                    }
                                },
                            );
                        });

                        ui.add_space(12.0);

                        if sources.is_empty() {
                            ui.label(
                                RichText::new(
                                    pick(
                                        lang,
                                        "No audio sources added to this group yet. Click '+ Add Application / Source' above to capture specific applications, system output, or microphones.",
                                        "هنوز هیچ منبعی به این گروه اضافه نشده است. روی «افزودن برنامه / منبع» کلیک کنید.",
                                    )
                                    .as_ref(),
                                )
                                .color(p.text_secondary),
                            );
                        } else {
                            for src in sources {
                                nested_frame(&p, 14.0).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let type_tag = match src.source_type {
                                            AudioSourceType::ProcessLoopback => "APP",
                                            AudioSourceType::SystemAudio => "SYS",
                                            AudioSourceType::Microphone => "MIC",
                                        };
                                        status_badge(ui, type_tag, p.accent_bg, p.accent);
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 1.0;
                                            ui.label(bold_text(
                                                shape_if_rtl(&src.name()).as_ref(),
                                                13.5,
                                                p.text_primary,
                                            ));
                                            ui.label(
                                                RichText::new(
                                                    shape_if_rtl(&src.status_text()).as_ref(),
                                                )
                                                .size(11.0)
                                                .color(p.text_secondary),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if secondary_button(
                                                    ui,
                                                    &p,
                                                    "×",
                                                    p.danger_text,
                                                    Vec2::new(32.0, 30.0),
                                                )
                                                .clicked()
                                                {
                                                    self.state
                                                        .remove_source_from_group(idx, &src.id);
                                                }

                                                let s_muted = src.is_muted();
                                                if toggle_button(
                                                    ui,
                                                    &p,
                                                    pick(lang, "Mute", "میوت").as_ref(),
                                                    s_muted,
                                                    p.red,
                                                    Color32::WHITE,
                                                )
                                                .clicked()
                                                {
                                                    src.set_muted(!s_muted);
                                                    self.state.notify_manual_mute_changed(
                                                        None,
                                                        Some(&src.id),
                                                    );
                                                }
                                            },
                                        );
                                    });

                                    ui.add_space(10.0);

                                    // Volume slider row
                                    ui.horizontal(|ui| {
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(65.0, 20.0),
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(
                                                        pick(lang, "Volume", "ولوم").as_ref(),
                                                    )
                                                    .size(12.0)
                                                    .color(p.text_secondary),
                                                );
                                            },
                                        );
                                        let mut vol = src.volume();
                                        let slider_w = (ui.available_width() - 56.0).max(80.0);
                                        if accent_slider(ui, &p, &mut vol, slider_w) {
                                            src.set_volume(vol);
                                        }
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(44.0, 20.0),
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(bold_text(
                                                    format!("{}%", src.volume_percent()),
                                                    12.0,
                                                    p.text_primary,
                                                ));
                                            },
                                        );
                                    });

                                    ui.add_space(4.0);

                                    // Source VU meter + dB readout
                                    ui.horizontal(|ui| {
                                        ui.add_space(73.0);
                                        let meter_w = (ui.available_width() - 62.0).max(60.0);
                                        draw_obs_vu_meter(
                                            ui,
                                            &p,
                                            src.peak_meter_level(),
                                            meter_w,
                                            4.0,
                                        );
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(52.0, 14.0),
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(src.peak_db_text())
                                                        .size(10.0)
                                                        .color(p.text_secondary),
                                                );
                                            },
                                        );
                                    });
                                });
                                ui.add_space(10.0);
                            }
                        }
                    });
                });
            });

        // Fixed non-draggable centered Add Source dialog (Settings & Help are docked right panels above).
        self.process_selector.show(ctx, &self.state, &p, lang);
    }
}

#[cfg(windows)]
pub fn trim_working_set() {
    use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
    use windows::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}

#[cfg(not(windows))]
pub fn trim_working_set() {}
