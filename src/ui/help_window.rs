use eframe::egui::{self, Vec2};

use crate::network::NetworkBandwidthSnapshot;
use crate::ui::i18n::{pick, shape_fa, Lang};
use crate::ui::theme::{
    accent_button, bold_text, card_frame, nested_frame, option_button, secondary_button,
    status_badge, underline_tab, Palette,
};

/// Renders the bilingual Help & Technical Manual dialog (`WeWillVBAN.UI.HelpWindow`).
/// Layout always stays LTR; Persian text uses contextual shaping + Vazirmatn.
#[derive(Default)]
pub struct HelpWindowState {
    pub open: bool,
    pub language_override: Option<Lang>,
    pub tab_idx: usize,
}

impl HelpWindowState {
    /// Renders Help & Guide as a fixed, docked full-height panel inside the right workspace.
    pub fn show_panel(
        &mut self,
        ui: &mut egui::Ui,
        p: &Palette,
        app_lang: Lang,
        bw: &NetworkBandwidthSnapshot,
    ) {
        let lang = self.language_override.unwrap_or(app_lang);
        let mut close_now = false;

        // Pinned Header + language switch + back/close (always LTR)
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(bold_text(
                    pick(lang, "Help & Setup Guide", "راهنمای راه‌اندازی و استفاده").as_ref(),
                    20.0,
                    p.text_primary,
                ));
                ui.label(
                    egui::RichText::new(
                        pick(
                            lang,
                            "Step-by-step instructions for OBS Studio, Voicemeeter, Stream Deck, and LAN tuning.",
                            "آموزش مرحله‌به‌مرحله برای OBS Studio، Voicemeeter، Stream Deck و شبکه محلی.",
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
                let fa_sel = lang == Lang::Fa;
                if option_button(ui, p, &shape_fa("فارسی"), fa_sel).clicked() {
                    self.language_override = Some(Lang::Fa);
                }
                if option_button(ui, p, "English", !fa_sel).clicked() {
                    self.language_override = Some(Lang::En);
                }
            });
        });

        ui.add_space(10.0);

        // 6 Tabs matching HelpWindow.xaml with Fluent underline indicator (always LTR)
        let tabs = [
            (0usize, pick(lang, "Quick Start", "شروع سریع")),
            (1usize, pick(lang, "Groups & Mixer", "گروه‌ها و میکسر")),
            (2usize, pick(lang, "OBS Studio", "OBS Studio")),
            (3usize, pick(lang, "Stream Deck", "Stream Deck")),
            (4usize, pick(lang, "Hotkeys", "کلیدهای میانبر")),
            (5usize, pick(lang, "Technical & Network", "فنی و شبکه")),
        ];
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (idx, label) in tabs {
                if underline_tab(ui, p, label.as_ref(), self.tab_idx == idx).clicked() {
                    self.tab_idx = idx;
                }
            }
        });
        ui.separator();
        ui.add_space(8.0);

        egui::ScrollArea::vertical()
            .id_salt("help_content_scroll")
            .show(ui, |ui| match self.tab_idx {
                0 => show_quick_start(ui, p, lang),
                1 => show_groups_mixer(ui, p, lang),
                2 => show_obs_voicemeeter(ui, p, lang),
                3 => show_stream_deck(ui, p, lang),
                4 => show_hotkeys(ui, p, lang),
                _ => show_network(ui, p, lang, bw),
            });

        if close_now {
            self.open = false;
        }
    }
}

fn bullet(ui: &mut egui::Ui, p: &Palette, lang: Lang, en: &'static str, fa: &'static str) {
    ui.label(
        egui::RichText::new(pick(lang, en, fa).as_ref())
            .size(12.0)
            .color(p.text_primary),
    );
}

fn section_title(ui: &mut egui::Ui, p: &Palette, lang: Lang, en: &'static str, fa: &'static str) {
    ui.label(bold_text(
        pick(lang, en, fa).as_ref(),
        14.0,
        p.text_primary,
    ));
    ui.add_space(4.0);
}

fn show_quick_start(ui: &mut egui::Ui, p: &Palette, lang: Lang) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, p, lang, "Quick Start (4 Steps)", "شروع سریع (۴ مرحله)");
        bullet(
            ui,
            p,
            lang,
            "1. Create an Audio Group on the left sidebar (e.g. Games, Music, Voice Chat, Mic).",
            "۱. از پنل سمت چپ یک گروه صوتی بسازید (مثلاً Games، Music، Voice Chat یا Mic).",
        );
        bullet(
            ui,
            p,
            lang,
            "2. Click '+ Add Application / Source' to capture specific apps, system output, or a microphone.",
            "۲. با دکمه Add Application / Source یک برنامه، صدای سیستم یا میکروفون را اضافه کنید.",
        );
        bullet(
            ui,
            p,
            lang,
            "3. Enter Target IP (127.0.0.1 for same PC, or receiver PC LAN IP), Port (6980), and a unique Stream Name.",
            "۳. آی‌پی مقصد (127.0.0.1 برای همین سیستم یا IP شبکه دستگاه مقصد)، پورت (6980) و نام Stream یکتا را وارد کنید.",
        );
        bullet(
            ui,
            p,
            lang,
            "4. Enable 'Streaming Active' and configure OBS (obs-vban) or Voicemeeter with the same values.",
            "۴. Streaming Active را روشن کنید و در OBS (obs-vban) یا Voicemeeter دقیقاً همان مقادیر را وارد کنید.",
        );
    });
    ui.add_space(10.0);
    nested_frame(p, 12.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        status_badge(ui, "TIP", p.accent_bg, p.accent);
        ui.add_space(4.0);
        bullet(
            ui,
            p,
            lang,
            "Click the IP pill in the top bar anytime to copy your physical LAN IP address for OBS / Voicemeeter.",
            "با کلیک روی کپسول IP در نوار بالا می‌توانید آی‌پی شبکه محلی خود را مستقیم کپی کنید.",
        );
    });
}

fn show_groups_mixer(ui: &mut egui::Ui, p: &Palette, lang: Lang) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, p, lang, "Audio Groups & Submixes", "گروه‌های صوتی و ساب‌میکس");
        bullet(
            ui,
            p,
            lang,
            "• Each group mixes all its sources into one 48 kHz, 16-bit Stereo VBAN UDP stream (~1.6 Mbps).",
            "• هر گروه همه سورس‌های داخلش را به یک استریم VBAN استریو 48 kHz و 16-bit تبدیل می‌کند (~1.6 Mbps).",
        );
        bullet(
            ui,
            p,
            lang,
            "• Prefer fewer groups by combining related apps (e.g. all games in 'Games') to minimize UDP packet overhead.",
            "• برای کاهش فشار UDP و جیتر شبکه، برنامه‌های مشابه را در یک گروه مشترک جمع کنید.",
        );
        bullet(
            ui,
            p,
            lang,
            "• Change Perceptual Volume Curve in Settings -> General (Balanced x², OBS x³, or Linear).",
            "• منحنی تغییر صدا را می‌توانید در Settings -> General بین Balanced x²، OBS x³ یا Linear انتخاب کنید.",
        );
        bullet(
            ui,
            p,
            lang,
            "• OBS VU Meter colors: Green (-∞..-15 dB), Amber (-15..-6 dB), Red (-6..0 dB).",
            "• رنگ‌بندی VU Meter مطابق OBS: سبز (محدوده نرمال)، زرد (هشدار)، قرمز (اوج صدا).",
        );
    });
}

fn show_obs_voicemeeter(ui: &mut egui::Ui, p: &Palette, lang: Lang) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, p, lang, "OBS Studio (obs-vban Plugin)", "OBS Studio (پلاگین obs-vban)");
        bullet(
            ui,
            p,
            lang,
            "• Install the obs-vban plugin on the receiving PC (or same PC).",
            "• پلاگین obs-vban را روی سیستم دریافت‌کننده نصب کنید.",
        );
        bullet(
            ui,
            p,
            lang,
            "• Add a 'VBAN Receptor' source in OBS and match IP From, UDP Port (6980), Stream Name, 48000 Hz, 2 Channels.",
            "• یک سورس VBAN Receptor بسازید و IP From، پورت 6980، نام Stream، 48000 Hz و 2 کانال را دقیق وارد کنید.",
        );
        bullet(
            ui,
            p,
            lang,
            "• Standard format: 16-bit PCM (0x01) for OBS Standard, or 0x10 for VBCA Codec.",
            "• فرمت پیشنهادی برای OBS مقدار 0x01 و برای VBCA مقدار 0x10 است.",
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if accent_button(ui, p, "OBS Studio Download", Vec2::new(0.0, 30.0)).clicked() {
                let _ = open::that("https://obsproject.com/download");
            }
            if ui.button("obs-vban GitHub Releases").clicked() {
                let _ = open::that("https://github.com/norihiro/obs-vban/releases");
            }
        });
    });

    ui.add_space(10.0);

    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, p, lang, "Voicemeeter / VB-Audio Tools", "Voicemeeter و ابزارهای VB-Audio");
        bullet(
            ui,
            p,
            lang,
            "• Enable VBAN on Voicemeeter and add an Incoming Stream matching IP, Port (6980), and Stream Name.",
            "• در Voicemeeter بخش VBAN را فعال کنید و یک Incoming Stream با همان IP، پورت 6980 و نام Stream بسازید.",
        );
        bullet(
            ui,
            p,
            lang,
            "• Route the stream to headphones, speakers, or VB-Cable as needed.",
            "• سپس خروجی استریم را به هدفون، اسپیکر یا VB-Cable مسیریابی کنید.",
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Voicemeeter").clicked() {
                let _ = open::that("https://vb-audio.com/Voicemeeter/");
            }
            if ui.button("VB-Audio VBAN Tools").clicked() {
                let _ = open::that("https://vb-audio.com/Voicemeeter/vban.htm");
            }
            if ui.button("VB-CABLE").clicked() {
                let _ = open::that("https://vb-audio.com/Cable/");
            }
        });
    });
}

fn show_stream_deck(ui: &mut egui::Ui, p: &Palette, lang: Lang) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(
            ui,
            p,
            lang,
            "Elgato Stream Deck / Redragon StreamDock",
            "پلاگین Stream Deck و StreamDock",
        );
        bullet(
            ui,
            p,
            lang,
            r"• Enable Named Pipe IPC (\\.\pipe\WeWillVBAN_IPC) inside Settings -> Stream Deck.",
            "• در Settings -> Stream Deck گزینه IPC را روشن کنید.",
        );
        bullet(
            ui,
            p,
            lang,
            "• Use Install/Uninstall buttons for detected controllers or set a custom plugins directory.",
            "• از دکمه‌های Install / Uninstall استفاده کنید یا مسیر دستی پوشه پلاگین را وارد نمایید.",
        );
        bullet(
            ui,
            p,
            lang,
            "• Includes Multi Volume Meter, Source Navigator Smart Knob, Group/Source Volume & Mute, and Capture Active Window Audio.",
            "• شامل دکمه‌های Multi Volume Meter، ناب هوشمند Source Navigator، کنترل صدا/میوت و کپچر پنجره فعال است.",
        );
    });
}

fn show_hotkeys(ui: &mut egui::Ui, p: &Palette, lang: Lang) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, p, lang, "Global Hotkeys", "کلیدهای میانبر سراسری");
        bullet(
            ui,
            p,
            lang,
            "• Configure system-wide shortcuts inside Settings -> Hotkeys.",
            "• میانبرهای سراسری را در Settings -> Hotkeys تنظیم کنید.",
        );
        bullet(
            ui,
            p,
            lang,
            "• Click a key button, press your desired combination (Ctrl/Alt/Shift + key), then click Apply Hotkeys.",
            "• روی دکمه میانبر کلیک کنید، ترکیب کلید را بزنید و سپس Apply Hotkeys را بزنید.",
        );
        bullet(
            ui,
            p,
            lang,
            "• Hotkeys work even while WeWill VBAN is closed to the system tray.",
            "• این میانبرها حتی وقتی برنامه در Tray بسته است کار می‌کنند.",
        );
    });
}

fn show_network(ui: &mut egui::Ui, p: &Palette, lang: Lang, bw: &NetworkBandwidthSnapshot) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, p, lang, "Live Bandwidth Breakdown", "تفکیک زنده پهنای باند");
        ui.columns(4, |cols| {
            let tiles = [
                (
                    pick(lang, "WeWill VBAN (App)", "مصرف WeWill VBAN"),
                    format!("{:.2} Mbps", bw.vban_audio_mbps),
                    pick(lang, "VBAN UDP audio sent", "ارسال صوتی UDP برنامه"),
                    p.accent,
                ),
                (
                    pick(lang, "Total PC Traffic", "کل ترافیک سیستم"),
                    format!("{:.1} Mbps", bw.current_usage_mbps),
                    pick(lang, "All apps & downloads", "همه برنامه‌ها و دانلودها"),
                    p.text_primary,
                ),
                (
                    pick(lang, "Link Capacity", "ظرفیت لینک"),
                    format!("{:.0} Mbps", bw.total_link_capacity_mbps),
                    std::borrow::Cow::Owned(bw.interface_name.clone()),
                    p.text_primary,
                ),
                (
                    pick(lang, "Free Bandwidth", "پهنای باند خالی"),
                    format!("{:.1} Mbps", bw.free_bandwidth_mbps),
                    pick(lang, "Headroom remaining", "ظرفیت آزاد باقی‌مانده"),
                    p.green,
                ),
            ];
            for (i, (label, val, sub, color)) in tiles.into_iter().enumerate() {
                nested_frame(p, 10.0).show(&mut cols[i], |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        egui::RichText::new(label.as_ref())
                            .size(10.5)
                            .color(p.text_secondary),
                    );
                    ui.add_space(2.0);
                    ui.label(bold_text(val, 15.0, color));
                    ui.label(
                        egui::RichText::new(sub.as_ref())
                            .size(10.0)
                            .color(p.text_secondary),
                    );
                });
            }
        });
        ui.add_space(8.0);
        bullet(
            ui,
            p,
            lang,
            "• The Stream Deck / StreamDock plugin connects over 127.0.0.1 loopback and uses 0 Mbps on your LAN card.",
            "• پلاگین Stream Deck / StreamDock فقط روی 127.0.0.1 loopback کار می‌کند و 0 Mbps از کارت شبکه مصرف می‌کند.",
        );
    });

    ui.add_space(12.0);

    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, p, lang, "Network, VPN Bypass & Bandwidth", "شبکه، عبور از VPN و پهنای باند");
        bullet(
            ui,
            p,
            lang,
            "• Each active 48 kHz 16-bit Stereo VBAN group sends ~1.6 Mbps (~189 UDP packets/sec).",
            "• هر گروه فعال حدود 1.6 Mbps پهنای باند و حدود 189 پکت UDP در ثانیه مصرف می‌کند.",
        );
        bullet(
            ui,
            p,
            lang,
            "• AutoLAN mode automatically binds to your physical Ethernet/Wi-Fi adapter to bypass VPN tunnels.",
            "• حالت AutoLAN به‌صورت خودکار روی کارت شبکه فیزیکی می‌نشیند تا از VPN عبور کند.",
        );
        bullet(
            ui,
            p,
            lang,
            "• Warning triggers at >= 70% link usage or < 15 Mbps free; Critical at >= 85% or < 5 Mbps free.",
            "• هشدار زرد در مصرف >= 70% یا کمتر از 15 Mbps خالی؛ هشدار قرمز در >= 85% یا کمتر از 5 Mbps خالی.",
        );
        bullet(
            ui,
            p,
            lang,
            "• Prefer wired Ethernet over Wi-Fi between two PCs and allow inbound UDP port 6980 in Windows Firewall.",
            "• بین دو سیستم ترجیحاً از کابل Ethernet استفاده کنید و پورت UDP 6980 را در فایروال مقصد باز بگذارید.",
        );
    });
}
