use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{self, Color32, Rounding, Stroke, Vec2};

use crate::app::AppState;
use crate::audio::{
    get_audio_processes, list_audio_endpoints, AudioDeviceInfo, AudioSourceType, ProcessAudioInfo,
};
use crate::ui::i18n::{pick, shape_if_rtl, Lang};
use crate::ui::theme::{
    accent_button, bold_text, card_frame, nested_frame, secondary_button, status_badge, Palette,
};

struct ScanResult {
    processes: Vec<ProcessAudioInfo>,
    render_devices: Vec<AudioDeviceInfo>,
    capture_devices: Vec<AudioDeviceInfo>,
}

#[derive(Default)]
pub struct ProcessSelectorState {
    pub open: bool,
    pub tab: usize, // 0 = Application, 1 = Speaker / Output, 2 = Microphone / Input
    pub search: String,
    pub processes: Vec<ProcessAudioInfo>,
    pub selected_pid: Option<u32>,
    pub render_devices: Vec<AudioDeviceInfo>,
    pub selected_render_id: Option<String>,
    pub capture_devices: Vec<AudioDeviceInfo>,
    pub selected_capture_id: Option<String>,
    pub custom_mic_name: String,
    loading: bool,
    pending_rx: Option<Receiver<ScanResult>>,
}

impl ProcessSelectorState {
    pub fn open_and_refresh(&mut self, ctx: &egui::Context) {
        self.open = true;
        if self.selected_render_id.is_none() {
            self.selected_render_id = Some("default".to_string());
        }
        if self.selected_capture_id.is_none() {
            self.selected_capture_id = Some("default".to_string());
        }
        self.refresh_processes(ctx);
    }

    pub fn refresh_processes(&mut self, ctx: &egui::Context) {
        if self.loading {
            return;
        }
        // Run WASAPI session and endpoint enumeration asynchronously on a fresh MTA thread
        // so it never collides with winit's STA (OleInitialize) or blocks the GUI thread.
        self.loading = true;
        let (tx, rx) = mpsc::channel();
        let repaint_ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("ProcessEnum".to_string())
            .spawn(move || {
                let result = ScanResult {
                    processes: get_audio_processes(),
                    render_devices: list_audio_endpoints(false),
                    capture_devices: list_audio_endpoints(true),
                };
                let _ = tx.send(result);
                repaint_ctx.request_repaint();
            }) {
            Ok(_) => {
                self.pending_rx = Some(rx);
            }
            Err(_) => {
                self.loading = false;
                self.pending_rx = None;
            }
        }
    }

    fn poll_results(&mut self) {
        let Some(rx) = self.pending_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(scan) => {
                if let Some(pid) = self.selected_pid {
                    if !scan.processes.iter().any(|p| p.process_id == pid) {
                        self.selected_pid = None;
                    }
                }
                if let Some(ref id) = self.selected_render_id {
                    if id != "default" && !scan.render_devices.iter().any(|d| &d.id == id) {
                        self.selected_render_id = Some("default".to_string());
                    }
                } else {
                    self.selected_render_id = Some("default".to_string());
                }
                if let Some(ref id) = self.selected_capture_id {
                    if id != "default" && !scan.capture_devices.iter().any(|d| &d.id == id) {
                        self.selected_capture_id = Some("default".to_string());
                    }
                } else {
                    self.selected_capture_id = Some("default".to_string());
                }
                self.processes = scan.processes;
                self.render_devices = scan.render_devices;
                self.capture_devices = scan.capture_devices;
                self.loading = false;
                self.pending_rx = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.loading = false;
                self.pending_rx = None;
            }
        }
    }

    fn refresh_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, lang: Lang) {
        let refresh_label = if self.loading {
            pick(lang, "Scanning...", "در حال اسکن...")
        } else {
            pick(lang, "Refresh", "بروزرسانی")
        };
        if ui
            .add_enabled(
                !self.loading,
                egui::Button::new(refresh_label.as_ref()).min_size(Vec2::new(96.0, 28.0)),
            )
            .clicked()
        {
            self.refresh_processes(ctx);
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, state: &AppState, p: &Palette, lang: Lang) {
        self.poll_results();
        if !self.open {
            return;
        }
        let mut close_now = false;

        // Subtle dimmed scrim behind the fixed non-draggable centered dialog.
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("add_source_scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, Rounding::ZERO, Color32::from_black_alpha(150));
                if resp.clicked() {
                    close_now = true;
                }
            });

        egui::Window::new("add_source_fixed_modal")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .movable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(620.0, 500.0))
            .order(egui::Order::Foreground)
            .frame(
                egui::Frame::none()
                    .fill(p.page_bg)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(20.0)),
            )
            .show(ctx, |ui| {
                // Header
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(bold_text(
                            pick(
                                lang,
                                "Select Application / Speaker / Microphone",
                                "انتخاب برنامه / اسپیکر / میکروفون",
                            )
                            .as_ref(),
                            18.5,
                            p.text_primary,
                        ));
                        ui.label(
                            egui::RichText::new(
                                pick(
                                    lang,
                                    "Capture a specific application, speaker/output device, or microphone.",
                                    "یک برنامه، خروجی صدا (اسپیکر) یا میکروفون را برای ضبط انتخاب کنید.",
                                )
                                .as_ref(),
                            )
                            .size(11.5)
                            .color(p.text_secondary),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if secondary_button(ui, p, "×", p.text_primary, Vec2::new(30.0, 28.0))
                            .clicked()
                        {
                            close_now = true;
                        }
                    });
                });
                ui.add_space(12.0);

                // Mode selector (always LTR)
                card_frame(p)
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let modes = [
                                (0usize, pick(lang, "Application", "برنامه")),
                                (1usize, pick(lang, "Speaker / Output", "اسپیکر / خروجی")),
                                (2usize, pick(lang, "Microphone / Input", "میکروفون / ورودی")),
                            ];
                            for (idx, label) in modes {
                                let active = self.tab == idx;
                                let resp = ui.add(
                                    egui::Button::new(bold_text(
                                        label.as_ref(),
                                        12.0,
                                        if active {
                                            p.accent_text
                                        } else {
                                            p.text_primary
                                        },
                                    ))
                                    .fill(if active { p.accent } else { p.nested_bg })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if active { p.accent } else { p.border },
                                    ))
                                    .rounding(Rounding::same(5.0))
                                    .min_size(Vec2::new(0.0, 28.0)),
                                );
                                if resp.clicked() {
                                    self.tab = idx;
                                }
                            }
                        });
                    });

                ui.add_space(12.0);
                let group_idx = state.selected_group_idx();

                match self.tab {
                    0 => {
                        ui.horizontal(|ui| {
                            let search_w = (ui.available_width() - 106.0).max(120.0);
                            ui.add_sized(
                                [search_w, 28.0],
                                egui::TextEdit::singleline(&mut self.search).hint_text(
                                    pick(
                                        lang,
                                        "Search active processes...",
                                        "جست‌وجوی برنامه‌های فعال...",
                                    )
                                    .as_ref(),
                                ),
                            );
                            self.refresh_button(ui, ctx, lang);
                        });
                        ui.add_space(8.0);

                        let query = self.search.trim().to_ascii_lowercase();
                        nested_frame(p, 8.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let row_w = (ui.available_width() - 14.0).max(200.0);
                            egui::ScrollArea::vertical()
                                .id_salt("proc_list_scroll")
                                .max_height(235.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(row_w);
                                    let mut any_shown = false;
                                    for proc_info in &self.processes {
                                        if !query.is_empty()
                                            && !proc_info
                                                .process_name
                                                .to_ascii_lowercase()
                                                .contains(&query)
                                            && !proc_info
                                                .main_window_title
                                                .to_ascii_lowercase()
                                                .contains(&query)
                                            && !proc_info.process_id.to_string().contains(&query)
                                        {
                                            continue;
                                        }
                                        any_shown = true;
                                        let is_selected =
                                            self.selected_pid == Some(proc_info.process_id);
                                        let sub = if proc_info.main_window_title.trim().is_empty() {
                                            format!("PID {}", proc_info.process_id)
                                        } else {
                                            format!(
                                                "{} (PID {})",
                                                proc_info.main_window_title.trim(),
                                                proc_info.process_id
                                            )
                                        };
                                        let active_badge = proc_info
                                            .is_emitting_audio
                                            .then(|| pick(lang, "Active Audio", "صدای فعال"));
                                        if device_row(
                                            ui,
                                            p,
                                            row_w,
                                            "APP",
                                            &proc_info.process_name,
                                            &sub,
                                            active_badge.as_deref(),
                                            is_selected,
                                        )
                                        .clicked()
                                        {
                                            self.selected_pid = Some(proc_info.process_id);
                                        }
                                        ui.add_space(4.0);
                                    }
                                    if !any_shown {
                                        ui.add_space(16.0);
                                        let empty_msg = if self.loading && self.processes.is_empty()
                                        {
                                            pick(
                                                lang,
                                                "Scanning active applications...",
                                                "در حال جست‌وجوی برنامه‌های فعال...",
                                            )
                                        } else {
                                            pick(
                                                lang,
                                                "No matching running processes found.",
                                                "هیچ برنامه فعالی با این جست‌وجو پیدا نشد.",
                                            )
                                        };
                                        ui.label(
                                            egui::RichText::new(empty_msg.as_ref())
                                                .color(p.text_secondary),
                                        );
                                    }
                                });
                        });

                        ui.add_space(12.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_sized(
                                    [96.0, 32.0],
                                    egui::Button::new(pick(lang, "Cancel", "انصراف").as_ref()),
                                )
                                .clicked()
                            {
                                close_now = true;
                            }
                            let can_add = self.selected_pid.is_some();
                            let add_resp = ui.add_enabled(
                                can_add,
                                egui::Button::new(bold_text(
                                    pick(lang, "Add Application", "افزودن برنامه").as_ref(),
                                    12.5,
                                    if can_add {
                                        p.accent_text
                                    } else {
                                        p.text_secondary
                                    },
                                ))
                                .fill(if can_add { p.accent } else { p.nested_bg })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if can_add { p.accent } else { p.border },
                                ))
                                .rounding(Rounding::same(5.0))
                                .min_size(Vec2::new(136.0, 32.0)),
                            );
                            if add_resp.clicked() {
                                if let Some(pid) = self.selected_pid {
                                    if let Some(info) =
                                        self.processes.iter().find(|p| p.process_id == pid)
                                    {
                                        state.add_source_to_group(
                                            group_idx,
                                            AudioSourceType::ProcessLoopback,
                                            info.process_name.clone(),
                                            info.process_id,
                                            String::new(),
                                        );
                                        close_now = true;
                                    }
                                }
                            }
                        });
                    }
                    1 => {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(
                                    pick(
                                        lang,
                                        "Select a playback device (speaker / headphones) to capture:",
                                        "دستگاه خروجی (اسپیکر / هدفون) مورد نظر را انتخاب کنید:",
                                    )
                                    .as_ref(),
                                )
                                .size(11.5)
                                .color(p.text_secondary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    self.refresh_button(ui, ctx, lang);
                                },
                            );
                        });
                        ui.add_space(8.0);

                        let default_name = self
                            .render_devices
                            .iter()
                            .find(|d| d.is_default)
                            .map(|d| d.name.as_str())
                            .unwrap_or("");
                        let default_sub = if default_name.is_empty() {
                            pick(
                                lang,
                                "Follows the default Windows playback device",
                                "همگام با دستگاه خروجی پیش‌فرض ویندوز",
                            )
                            .into_owned()
                        } else {
                            format!(
                                "{} ({})",
                                pick(lang, "Follows Windows default", "پیش‌فرض ویندوز"),
                                default_name
                            )
                        };

                        nested_frame(p, 8.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let row_w = (ui.available_width() - 14.0).max(200.0);
                            egui::ScrollArea::vertical()
                                .id_salt("render_dev_scroll")
                                .max_height(235.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(row_w);
                                    let is_default_selected =
                                        self.selected_render_id.as_deref().unwrap_or("default")
                                            == "default";
                                    if device_row(
                                        ui,
                                        p,
                                        row_w,
                                        "SYS",
                                        pick(
                                            lang,
                                            "Default Output Device",
                                            "دستگاه خروجی پیش‌فرض",
                                        )
                                        .as_ref(),
                                        &default_sub,
                                        Some(pick(lang, "Dynamic", "پویا").as_ref()),
                                        is_default_selected,
                                    )
                                    .clicked()
                                    {
                                        self.selected_render_id = Some("default".to_string());
                                    }
                                    ui.add_space(4.0);

                                    for dev in &self.render_devices {
                                        let is_selected =
                                            self.selected_render_id.as_deref() == Some(&dev.id);
                                        let sub = pick(
                                            lang,
                                            "WASAPI output loopback",
                                            "ضبط خروجی صدا (WASAPI)",
                                        );
                                        let badge = dev
                                            .is_default
                                            .then(|| pick(lang, "Default", "پیش‌فرض"));
                                        if device_row(
                                            ui,
                                            p,
                                            row_w,
                                            "SPK",
                                            &dev.name,
                                            sub.as_ref(),
                                            badge.as_deref(),
                                            is_selected,
                                        )
                                        .clicked()
                                        {
                                            self.selected_render_id = Some(dev.id.clone());
                                        }
                                        ui.add_space(4.0);
                                    }

                                    if self.render_devices.is_empty() {
                                        ui.add_space(8.0);
                                        let msg = if self.loading {
                                            pick(
                                                lang,
                                                "Scanning playback devices...",
                                                "در حال جست‌وجوی خروجی‌های صدا...",
                                            )
                                        } else {
                                            pick(
                                                lang,
                                                "No active playback devices found.",
                                                "هیچ دستگاه خروجی فعالی پیدا نشد.",
                                            )
                                        };
                                        ui.label(
                                            egui::RichText::new(msg.as_ref())
                                                .size(11.5)
                                                .color(p.text_secondary),
                                        );
                                    }
                                });
                        });

                        ui.add_space(12.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_sized(
                                    [96.0, 32.0],
                                    egui::Button::new(pick(lang, "Cancel", "انصراف").as_ref()),
                                )
                                .clicked()
                            {
                                close_now = true;
                            }
                            if accent_button(
                                ui,
                                p,
                                pick(lang, "Add Speaker", "افزودن اسپیکر").as_ref(),
                                Vec2::new(150.0, 32.0),
                            )
                            .clicked()
                            {
                                let selected_id = self
                                    .selected_render_id
                                    .as_deref()
                                    .unwrap_or("default");
                                let (name, device_id) = if selected_id == "default" {
                                    (
                                        "System Audio (Default Output)".to_string(),
                                        "default".to_string(),
                                    )
                                } else if let Some(dev) =
                                    self.render_devices.iter().find(|d| d.id == selected_id)
                                {
                                    (dev.name.clone(), dev.id.clone())
                                } else {
                                    (
                                        "System Audio (Default Output)".to_string(),
                                        "default".to_string(),
                                    )
                                };
                                state.add_source_to_group(
                                    group_idx,
                                    AudioSourceType::SystemAudio,
                                    name,
                                    0,
                                    device_id,
                                );
                                close_now = true;
                            }
                        });
                    }
                    _ => {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(
                                    pick(
                                        lang,
                                        "Select a microphone or line-in recording device:",
                                        "میکروفون یا ورودی صدا مورد نظر را انتخاب کنید:",
                                    )
                                    .as_ref(),
                                )
                                .size(11.5)
                                .color(p.text_secondary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    self.refresh_button(ui, ctx, lang);
                                },
                            );
                        });
                        ui.add_space(8.0);

                        let default_name = self
                            .capture_devices
                            .iter()
                            .find(|d| d.is_default)
                            .map(|d| d.name.as_str())
                            .unwrap_or("");
                        let default_sub = if default_name.is_empty() {
                            pick(
                                lang,
                                "Follows the default Windows recording device",
                                "همگام با میکروفون پیش‌فرض ویندوز",
                            )
                            .into_owned()
                        } else {
                            format!(
                                "{} ({})",
                                pick(lang, "Follows Windows default", "پیش‌فرض ویندوز"),
                                default_name
                            )
                        };

                        nested_frame(p, 8.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let row_w = (ui.available_width() - 14.0).max(200.0);
                            egui::ScrollArea::vertical()
                                .id_salt("capture_dev_scroll")
                                .max_height(180.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width(row_w);
                                    let is_default_selected =
                                        self.selected_capture_id.as_deref().unwrap_or("default")
                                            == "default";
                                    if device_row(
                                        ui,
                                        p,
                                        row_w,
                                        "MIC",
                                        pick(
                                            lang,
                                            "Default Input Device",
                                            "دستگاه ورودی پیش‌فرض",
                                        )
                                        .as_ref(),
                                        &default_sub,
                                        Some(pick(lang, "Dynamic", "پویا").as_ref()),
                                        is_default_selected,
                                    )
                                    .clicked()
                                    {
                                        self.selected_capture_id = Some("default".to_string());
                                    }
                                    ui.add_space(4.0);

                                    for dev in &self.capture_devices {
                                        let is_selected =
                                            self.selected_capture_id.as_deref() == Some(&dev.id);
                                        let sub = pick(
                                            lang,
                                            "WASAPI input device",
                                            "دستگاه ورودی صدا (WASAPI)",
                                        );
                                        let badge = dev
                                            .is_default
                                            .then(|| pick(lang, "Default", "پیش‌فرض"));
                                        if device_row(
                                            ui,
                                            p,
                                            row_w,
                                            "MIC",
                                            &dev.name,
                                            sub.as_ref(),
                                            badge.as_deref(),
                                            is_selected,
                                        )
                                        .clicked()
                                        {
                                            self.selected_capture_id = Some(dev.id.clone());
                                        }
                                        ui.add_space(4.0);
                                    }

                                    if self.capture_devices.is_empty() {
                                        ui.add_space(8.0);
                                        let msg = if self.loading {
                                            pick(
                                                lang,
                                                "Scanning recording devices...",
                                                "در حال جست‌وجوی میکروفون‌ها...",
                                            )
                                        } else {
                                            pick(
                                                lang,
                                                "No active recording devices found.",
                                                "هیچ دستگاه ورودی فعالی پیدا نشد.",
                                            )
                                        };
                                        ui.label(
                                            egui::RichText::new(msg.as_ref())
                                                .size(11.5)
                                                .color(p.text_secondary),
                                        );
                                    }
                                });
                        });

                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(
                                pick(lang, "Custom Label (optional):", "نام دلخواه (اختیاری):")
                                    .as_ref(),
                            )
                            .size(11.5)
                            .color(p.text_secondary),
                        );
                        let hint_label = self
                            .selected_capture_id
                            .as_deref()
                            .filter(|id| *id != "default")
                            .and_then(|id| self.capture_devices.iter().find(|d| d.id == id))
                            .map(|d| d.name.as_str())
                            .unwrap_or("Default Microphone");
                        ui.add_sized(
                            [ui.available_width(), 28.0],
                            egui::TextEdit::singleline(&mut self.custom_mic_name)
                                .hint_text(hint_label),
                        );

                        ui.add_space(12.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_sized(
                                    [96.0, 32.0],
                                    egui::Button::new(pick(lang, "Cancel", "انصراف").as_ref()),
                                )
                                .clicked()
                            {
                                close_now = true;
                            }
                            if accent_button(
                                ui,
                                p,
                                pick(lang, "Add Microphone", "افزودن میکروفون").as_ref(),
                                Vec2::new(150.0, 32.0),
                            )
                            .clicked()
                            {
                                let selected_id = self
                                    .selected_capture_id
                                    .as_deref()
                                    .unwrap_or("default");
                                let (default_label, device_id) = if selected_id == "default" {
                                    ("Default Microphone".to_string(), "default".to_string())
                                } else if let Some(dev) =
                                    self.capture_devices.iter().find(|d| d.id == selected_id)
                                {
                                    (dev.name.clone(), dev.id.clone())
                                } else {
                                    ("Default Microphone".to_string(), "default".to_string())
                                };
                                let label = if self.custom_mic_name.trim().is_empty() {
                                    default_label
                                } else {
                                    self.custom_mic_name.trim().to_string()
                                };
                                state.add_source_to_group(
                                    group_idx,
                                    AudioSourceType::Microphone,
                                    label,
                                    0,
                                    device_id,
                                );
                                self.custom_mic_name.clear();
                                close_now = true;
                            }
                        });
                    }
                }
            });

        self.open = !close_now;
    }
}

fn device_row(
    ui: &mut egui::Ui,
    p: &Palette,
    row_w: f32,
    tag: &str,
    title: &str,
    subtitle: &str,
    badge: Option<&str>,
    is_selected: bool,
) -> egui::Response {
    // Keep selected rows readable across all themes/accent colors instead of flooding
    // the row with high-saturation accent fill behind light text and accent badges.
    let row_bg = if is_selected {
        if p.is_dark {
            let mix = |base: u8, tint: u8| -> u8 {
                (base as f32 * 0.78 + tint as f32 * 0.22)
                    .clamp(0.0, 255.0)
                    .round() as u8
            };
            Color32::from_rgb(
                mix(p.card_bg.r(), p.accent.r()),
                mix(p.card_bg.g(), p.accent.g()),
                mix(p.card_bg.b(), p.accent.b()),
            )
        } else {
            p.selected_bg
        }
    } else {
        p.card_bg
    };
    let row_stroke = if is_selected {
        Stroke::new(1.5_f32, p.accent)
    } else {
        Stroke::new(1.0_f32, p.border)
    };
    let (tag_bg, tag_fg) = if is_selected {
        (p.card_bg, p.text_primary)
    } else {
        (p.accent_bg, p.accent)
    };
    let title_fg = p.text_primary;
    let sub_fg = if is_selected {
        if p.is_dark {
            Color32::from_rgb(0xD0, 0xD4, 0xD0)
        } else {
            Color32::from_rgb(0x3F, 0x3F, 0x46)
        }
    } else {
        p.text_secondary
    };
    let inner_w = (row_w - 20.0).max(100.0);
    egui::Frame::none()
        .fill(row_bg)
        .stroke(row_stroke)
        .rounding(Rounding::same(5.0))
        .inner_margin(egui::Margin::symmetric(10.0, 7.0))
        .show(ui, |ui| {
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);
            ui.horizontal(|ui| {
                status_badge(ui, tag, tag_bg, tag_fg);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(badge_text) = badge {
                        status_badge(ui, badge_text, p.accent, p.accent_text);
                    }
                    let text_w = ui.available_width().max(20.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(text_w, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_max_width(text_w);
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add(
                                egui::Label::new(bold_text(
                                    shape_if_rtl(title).as_ref(),
                                    13.0,
                                    title_fg,
                                ))
                                .truncate(),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(shape_if_rtl(subtitle).as_ref())
                                        .size(10.5)
                                        .color(sub_fg),
                                )
                                .truncate(),
                            );
                        },
                    );
                });
            });
        })
        .response
        .interact(egui::Sense::click())
}
