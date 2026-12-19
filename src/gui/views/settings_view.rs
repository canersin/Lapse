use eframe::egui::{self, Align2, Color32, FontId, Margin, Rect, RichText, Stroke, Vec2};
use crate::gui::i18n::t;
use rfd::FileDialog;

use crate::config::Config;
use crate::gui::components::dropdown::{m3_dropdown, m3_dropdown_sized};
use crate::gui::components::motion::{ease_out, hover_t, lerp_color, m3_switch, pulse, slide_rect, FAST, MEDIUM};
use crate::hotkeys::HotkeyEvent;
use crate::hardware::audio::AudioDevice;
use crate::hardware::gpu::GpuDevice;
use crate::hardware::monitor::MonitorDevice;
use crate::ipc;

use crate::gui::components::button::{
    m3_filled_button_sized, m3_outlined_button, m3_small_button_colored, m3_tonal_button_sized,
};
use crate::gui::components::card::m3_section_card;
use crate::gui::components::chip::{m3_badge, m3_keycap};
use crate::gui::components::header::m3_page_header;
use crate::gui::components::icon::{m3_vector_icon, IconKind};
use crate::gui::components::input::{
    m3_bitrate_slider_input, m3_duration_slider_input, m3_fps_slider_input, m3_setting_row,
};
use crate::gui::components::text_field::{m3_text_field, TextFieldOpts};
use crate::gui::theme::{M3Shapes, M3Typography, MonetPaletteKind, MonetTheme};
use crate::gui::views::capture_settings_view as capture;
use crate::gui::views::hotkey_view::format_hotkey;
use crate::update::{check_for_updates, get_update_state, UpdateStatus};

#[derive(Clone, Copy)]
pub struct SettingsHardwareContext<'a> {
    pub available_outputs: &'a [AudioDevice],
    pub available_inputs: &'a [AudioDevice],
    pub available_monitors: &'a [MonitorDevice],
    pub available_gpus: &'a [GpuDevice],
    pub status: Option<&'a ipc::StatusResponse>,
}

/// Splits items of the given widths into rows no wider than `width`.
fn wrap_rows(widths: &[f32], width: f32, gap: f32) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut used = 0.0;
    for (idx, w) in widths.iter().enumerate() {
        match rows.last_mut() {
            Some(row) if used + gap + w <= width => {
                row.push(idx);
                used += gap + w;
            }
            _ => {
                rows.push(vec![idx]);
                used = *w;
            }
        }
    }
    rows
}

pub fn render_settings(
    config: &mut Config,
    hardware: SettingsHardwareContext<'_>,
    binding_hotkey: &mut Option<HotkeyEvent>,
    palette_kind: &mut MonetPaletteKind,
    theme: &MonetTheme,
    status_banner: &mut Option<(String, std::time::Instant)>,
    ui: &mut egui::Ui,
    on_command: impl Fn(ipc::Command),
) {
    m3_page_header(
        ui,
        theme,
        t("Settings"),
        t("Tune hardware encoders, custom replay buffer durations, audio channels and autostart"),
        |ui| {
            let prev_mode = config.advanced_settings;
            crate::gui::components::segmented::segmented(
                ui,
                theme,
                "settings_mode",
                &mut config.advanced_settings,
                &[(false, t("Basic")), (true, t("Advanced"))],
                96.0,
            );
            if config.advanced_settings != prev_mode {
                let _ = config.save();
            }
        },
    );

    let initial_config = config.clone();

    let running = hardware.status.is_some_and(|s| s.recording);
    let tab_id = egui::Id::new("m3_settings_tab_idx");
    let mut current_tab: usize = ui.data_mut(|d| d.get_temp(tab_id).unwrap_or(0));

    if config.advanced_settings {
        let tabs = [
            (IconKind::Video, "Recording"),
            (IconKind::Gamepad, "Games"),
            (IconKind::Audio, "Audio"),
            (IconKind::Keyboard, "Hotkeys"),
            (IconKind::Gear, "Services"),
            (IconKind::Palette, "Appearance"),
            (IconKind::Update, "Updates"),
            (IconKind::Chip, "Advanced"),
        ];

        egui::Frame::none()
            .fill(theme.surface_container_low)
            .stroke(Stroke::new(1.0_f32, theme.outline_variant))
            .rounding(M3Shapes::LARGE)
            .inner_margin(Margin::same(6.0))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                    let hover_slot = ui.painter().add(egui::Shape::Noop);
                    let pill_slot = ui.painter().add(egui::Shape::Noop);
                    let mut hover_shapes = Vec::new();
                    let mut active_rect = None;

                    // Tabs that don't fit go on the next row, so a narrow window never pushes
                    // the page wider than itself. Widths are the ones drawn last frame.
                    let widths_id = tab_id.with("widths");
                    let mut widths: Vec<f32> = ui
                        .data(|d| d.get_temp(widths_id))
                        .filter(|w: &Vec<f32>| w.len() == tabs.len())
                        .unwrap_or_else(|| tabs.iter().map(|(_, title)| 52.0 + 8.0 * t(title).chars().count() as f32).collect());
                    let rows = wrap_rows(&widths, ui.available_width(), ui.spacing().item_spacing.x);

                    for row in rows {
                        ui.horizontal(|ui| {
                            for idx in row {
                                let (icon_kind, title) = &tabs[idx];
                                let active = ui.ctx().animate_bool_with_time(tab_id.with(idx), current_tab == idx, MEDIUM);
                                let fg = lerp_color(theme.on_surface_variant, theme.on_primary_container, active);

                                let resp = egui::Frame::none()
                                    .rounding(M3Shapes::FULL)
                                    .inner_margin(Margin::symmetric(14.0, 8.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            m3_vector_icon(ui, *icon_kind, 15.0, fg);
                                            ui.add_space(5.0);
                                            ui.label(RichText::new(t(title)).size(13.0).strong().color(fg));
                                        });
                                    });

                                let click_resp = resp.response.interact(egui::Sense::click());
                                widths[idx] = click_resp.rect.width();
                                if click_resp.clicked() {
                                    current_tab = idx;
                                    ui.data_mut(|d| d.insert_temp(tab_id, idx));
                                }
                                if current_tab == idx {
                                    active_rect = Some(click_resp.rect);
                                }
                                let hover = ease_out(ui.ctx().animate_bool_with_time(
                                    tab_id.with(("hover", idx)),
                                    click_resp.hovered() && current_tab != idx,
                                    FAST,
                                ));
                                if hover > 0.0 {
                                    hover_shapes.push(egui::Shape::rect_filled(
                                        click_resp.rect,
                                        M3Shapes::FULL,
                                        theme.surface_container.gamma_multiply(hover),
                                    ));
                                }
                            }
                        });
                    }
                    ui.data_mut(|d| d.insert_temp(widths_id, widths));

                    if !hover_shapes.is_empty() {
                        ui.painter().set(hover_slot, egui::Shape::Vec(hover_shapes));
                    }
                    if let Some(target) = active_rect {
                        // Kept inside the bar, so a far jump squashes against its end.
                        let pill = crate::gui::components::motion::slide_rect_in(ui.ctx(), tab_id.with("pill"), target, ui.min_rect());
                        ui.painter().set(
                            pill_slot,
                            egui::Shape::Rect(egui::epaint::RectShape::new(
                                pill,
                                M3Shapes::FULL,
                                theme.primary_container,
                                Stroke::new(1.0_f32, theme.primary),
                            )),
                        );
                    }
                });
            });

        ui.add_space(16.0);
    }

    egui::ScrollArea::vertical()
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            if config.advanced_settings {
                let mut cx = CardCx { theme, hardware, binding_hotkey, palette_kind };
                let mut card = |ui: &mut egui::Ui, config: &mut Config, card: BasicCard| tracked(ui, config, card, &mut cx);
                match current_tab {
                    0 => {
                        capture::render_quality_and_buffer(ui, theme, config, hardware.available_monitors);
                        if !cfg!(windows) {
                            ui.add_space(14.0);
                            card(ui, config, BasicCard::Hdr);
                        }
                        ui.add_space(14.0);
                        card(ui, config, BasicCard::Recording);
                        ui.add_space(14.0);
                        capture::render_save_behavior(ui, theme, config);
                    }
                    1 => {
                        // What to record is on the Basic page already; the rest can be kept.
                        let tab: u8 = ui.data(|d| d.get_temp(egui::Id::new("lapse_games_subtab"))).unwrap_or(0);
                        card(ui, config, if tab == 0 { BasicCard::Games } else { BasicCard::AutoClips });
                    }
                    2 => {
                        card(ui, config, BasicCard::Audio);
                        if !cfg!(windows) {
                            ui.add_space(14.0);
                            card(ui, config, BasicCard::AudioTracks);
                        }
                        ui.add_space(14.0);
                        card(ui, config, BasicCard::AudioSync);
                    }
                    3 => {
                        card(ui, config, BasicCard::Hotkeys);
                        ui.add_space(14.0);
                        card(ui, config, BasicCard::Voice);
                    }
                    4 => {
                        render_services_tab(ui, theme, config);
                        ui.add_space(14.0);
                        card(ui, config, BasicCard::Storage);
                        ui.add_space(14.0);
                        card(ui, config, BasicCard::Discord);
                        ui.add_space(14.0);
                        render_streamable(ui, theme);
                        ui.add_space(14.0);
                        card(ui, config, BasicCard::Sharing);
                    }
                    5 => {
                        capture::render_language(ui, theme, config);
                        ui.add_space(14.0);
                        card(ui, config, BasicCard::Interface);
                        ui.add_space(14.0);
                        card(ui, config, BasicCard::Appearance);
                    }
                    6 => card(ui, config, BasicCard::Updates),
                    _ => card(ui, config, BasicCard::System),
                }
            } else {
                let mut cx = CardCx { theme, hardware, binding_hotkey, palette_kind };
                render_basic_page(ui, config, &mut cx);
            }
            let palette_name = format!("{:?}", palette_kind);
            if config.theme_palette != palette_name {
                config.theme_palette = palette_name;
            }

            ui.add_space(24.0);
        });

    // Debounced autosave: applying a change restarts the recorder, so wait until the user
    // stops dragging/typing instead of restarting it on every slider tick.
    let pending_id = egui::Id::new("lapse_settings_pending_save");
    let now = ui.input(|i| i.time);
    if *config != initial_config {
        ui.data_mut(|d| d.insert_temp(pending_id, now));
    }
    if let Some(changed_at) = ui.data(|d| d.get_temp::<f64>(pending_id)) {
        let pointer_down = ui.input(|i| i.pointer.any_down());
        if now - changed_at > 0.8 && !pointer_down {
            ui.data_mut(|d| d.remove::<f64>(pending_id));
            if apply_settings(ui.ctx(), config, running, &on_command) {
                *status_banner = Some((
                    t("Settings saved & applied").into(),
                    std::time::Instant::now(),
                ));
            }
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

/// Advanced settings cards that also show on the Basic page once you change something
/// in them (the Basic page stays short until you need more).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BasicCard {
    Hdr,
    Recording,
    Games,
    AutoClips,
    Audio,
    AudioTracks,
    AudioSync,
    Hotkeys,
    Voice,
    Storage,
    Discord,
    Sharing,
    Interface,
    Appearance,
    Updates,
    System,
}

impl BasicCard {
    const ALL: [BasicCard; 16] = [
        BasicCard::Hdr, BasicCard::Recording, BasicCard::Games, BasicCard::AutoClips, BasicCard::Audio,
        BasicCard::AudioTracks, BasicCard::AudioSync, BasicCard::Hotkeys, BasicCard::Voice, BasicCard::Storage,
        BasicCard::Discord, BasicCard::Sharing, BasicCard::Interface, BasicCard::Appearance, BasicCard::Updates,
        BasicCard::System,
    ];

    fn id(self) -> &'static str {
        match self {
            BasicCard::Hdr => "hdr",
            BasicCard::Recording => "recording",
            BasicCard::Games => "games",
            BasicCard::AutoClips => "auto_clips",
            BasicCard::Audio => "audio",
            BasicCard::AudioTracks => "audio_tracks",
            BasicCard::AudioSync => "audio_sync",
            BasicCard::Hotkeys => "hotkeys",
            BasicCard::Voice => "voice",
            BasicCard::Storage => "storage",
            BasicCard::Discord => "discord",
            BasicCard::Sharing => "sharing",
            BasicCard::Interface => "interface",
            BasicCard::Appearance => "appearance",
            BasicCard::Updates => "updates",
            BasicCard::System => "system",
        }
    }

    fn from_id(id: &str) -> Option<BasicCard> {
        BasicCard::ALL.into_iter().find(|c| c.id() == id)
    }
}

/// What the settings cards need besides the config.
struct CardCx<'a, 'h> {
    theme: &'a MonetTheme,
    hardware: SettingsHardwareContext<'h>,
    binding_hotkey: &'a mut Option<HotkeyEvent>,
    palette_kind: &'a mut MonetPaletteKind,
}

fn draw_card(ui: &mut egui::Ui, config: &mut Config, card: BasicCard, cx: &mut CardCx) {
    let theme = cx.theme;
    let status = cx.hardware.status;
    match card {
        BasicCard::Hdr => capture::render_hdr(ui, theme, config),
        BasicCard::Recording => render_recording_tab(ui, theme, config, cx.hardware),
        BasicCard::Games => crate::gui::views::games_view::render_games_tab(ui, theme, config, status),
        BasicCard::AutoClips => crate::gui::views::games_view::render_auto_clips(ui, theme, config, status),
        BasicCard::Audio => render_audio_tab(ui, theme, config, cx.hardware),
        BasicCard::AudioTracks => capture::render_audio_tracks(ui, theme, config),
        BasicCard::AudioSync => crate::gui::views::sync_view::render_audio_sync(ui, theme, config, status),
        BasicCard::Hotkeys => render_hotkeys_tab(ui, theme, config, cx.binding_hotkey),
        BasicCard::Voice => render_voice_trigger_card(ui, theme, config),
        BasicCard::Storage => capture::render_storage_limit(ui, theme, config),
        BasicCard::Discord => capture::render_discord(ui, theme, config),
        BasicCard::Sharing => render_sharing(ui, theme, config),
        BasicCard::Interface => render_interface_card(ui, theme, config),
        BasicCard::Appearance => render_appearance_tab(ui, theme, cx.palette_kind, config),
        BasicCard::Updates => render_updates_tab(ui, theme, config),
        BasicCard::System => render_advanced_tab(ui, theme, config, cx.hardware),
    }
}

/// Draws an Advanced card; when the user changes something in it, it joins the Basic page.
fn tracked(ui: &mut egui::Ui, config: &mut Config, card: BasicCard, cx: &mut CardCx) {
    let before = config.clone();
    let palette = *cx.palette_kind;
    draw_card(ui, config, card, cx);
    // Only the user's own clicks and keys count, not a card tidying a value up.
    let by_user = ui.input(|i| {
        i.pointer.any_down()
            || i.pointer.any_released()
            || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::Text(_) | egui::Event::Paste(_)))
    });
    let mut after = config.clone();
    // What to record is on the Basic page already.
    after.capture_mode = before.capture_mode.clone();
    let changed = after != before || *cx.palette_kind != palette;
    if changed && by_user && !config.basic_cards.iter().any(|c| c == card.id()) {
        config.basic_cards.push(card.id().to_string());
    }
}

fn render_basic_page(ui: &mut egui::Ui, config: &mut Config, cx: &mut CardCx) {
    let theme = cx.theme;
    let kept: Vec<BasicCard> = config.basic_cards.iter().filter_map(|id| BasicCard::from_id(id)).collect();
    capture::render_quality_and_buffer(ui, theme, config, cx.hardware.available_monitors);
    ui.add_space(14.0);

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Timer),
        t("Essentials"),
        Some(t("The settings most people need.")),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                t("Replay length"),
                t("How much of the last moments a save keeps."),
                |ui| {
                    let options = [(30u32, "30 s"), (60, "1 min"), (120, "2 min"), (300, "5 min")];
                    crate::gui::components::segmented::segmented(
                        ui,
                        theme,
                        "basic_replay_seconds",
                        &mut config.replay_seconds,
                        &options,
                        62.0,
                    );
                },
            );

            ui.separator();

            m3_setting_row(ui, theme, t("What to record"), t("Record everything, or only while a game is open."), |ui| {
                let options = [("desktop".to_string(), t("Desktop")), ("game".to_string(), t("Games only"))];
                crate::gui::components::segmented::segmented(ui, theme, "basic_capture_mode", &mut config.capture_mode, &options, 110.0);
            });

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                t("Record my microphone"),
                t("Your voice goes into the clips."),
                |ui| {
                    let mut mic_on = !config.audio_input.eq_ignore_ascii_case("none");
                    if m3_switch(ui, theme, &mut mic_on).changed() {
                        config.audio_input = if mic_on { String::new() } else { "None".into() };
                    }
                },
            );

            ui.separator();

            clips_folder_row(ui, theme, config);

            ui.separator();

            autostart_row(ui, theme, config);
        },
    );
    ui.add_space(14.0);

    if kept.contains(&BasicCard::Hotkeys) {
        kept_card(ui, config, BasicCard::Hotkeys, cx);
    } else {
        let binding_hotkey = &mut *cx.binding_hotkey;
        m3_section_card(ui, theme, Some(IconKind::Keyboard), t("Shortcuts"), None, |ui| {
            hotkey_error_banner(ui, theme);
            shortcut_reach_note(ui, theme, config);
            hotkey_row(ui, theme, config, binding_hotkey, HotkeyEvent::SaveReplay,
                t("Save Instant Replay Buffer"), t("Saves recent gameplay buffer to your clips library directory"));
            ui.separator();
            hotkey_row(ui, theme, config, binding_hotkey, HotkeyEvent::ToggleRecord,
                t("Toggle Manual Recording"), t("Starts or stops manual continuous gameplay video capture"));
            if config.extra_hotkeys {
                ui.separator();
                hotkey_row(ui, theme, config, binding_hotkey, HotkeyEvent::SaveShort,
                    t("Save the last seconds"), t("Keeps the buffer running; good for quick moments."));
                m3_setting_row(ui, theme, t("Length"), "", |ui| {
                    let options = [(300u32, "5 min"), (60u32, "60 s"), (30u32, "30 s"), (10u32, "10 s")];
                    crate::gui::components::segmented::segmented(ui, theme, "short_save_seconds", &mut config.short_save_seconds, &options, 62.0);
                });
            }
        });
    }
    ui.add_space(14.0);

    if kept.contains(&BasicCard::AutoClips) {
        kept_card(ui, config, BasicCard::AutoClips, cx);
    } else {
        m3_section_card(ui, theme, Some(IconKind::Bolt), t("Automatic clips"),
            Some(t("Saves your kills by itself, through the games' official interfaces. More options are in Advanced > Games.")), |ui| {
            for (name, on) in [
                ("Counter-Strike 2", &mut config.cs2_auto_clip),
                ("Dota 2", &mut config.dota_auto_clip),
                ("League of Legends", &mut config.lol_auto_clip),
            ] {
                m3_setting_row(ui, theme, name, "", |ui| {
                    m3_switch(ui, theme, on);
                });
            }
        });
    }
    ui.add_space(14.0);

    capture::render_save_behavior(ui, theme, config);
    ui.add_space(14.0);

    capture::render_language(ui, theme, config);
    ui.add_space(14.0);

    for card in kept {
        if !matches!(card, BasicCard::Hotkeys | BasicCard::AutoClips) {
            kept_card(ui, config, card, cx);
            ui.add_space(14.0);
        }
    }

    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(t("Encoders, audio tracks, games, services and more are in Advanced. A card you change there shows here too."))
                .size(12.5)
                .color(theme.on_surface_variant),
        );
    });
}

/// A card kept from Advanced, with a way to take it off the Basic page again.
fn kept_card(ui: &mut egui::Ui, config: &mut Config, card: BasicCard, cx: &mut CardCx) {
    draw_card(ui, config, card, cx);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        let remove = ui.add(egui::Button::new(RichText::new(t("Remove from Basic")).size(12.0).color(cx.theme.on_surface_variant)).frame(false));
        if remove.clicked() {
            config.basic_cards.retain(|c| c != card.id());
        }
    });
}

fn render_recording_tab(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
    hardware: SettingsHardwareContext<'_>,
) {
    let subtitle = if cfg!(windows) {
        t("Hardware-accelerated video encoding via Media Foundation (H.264, H.265, AV1)")
    } else {
        t("Select GPU encoder codec (AV1, H.265/HEVC, H.264) according to your graphics card")
    };
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Video),
        t("Video Encoder & GPU Hardware Acceleration"),
        Some(subtitle),
        |ui| {
            if cfg!(windows) {
                #[cfg(windows)]
                let (hevc_supported, av1_supported) = (
                    crate::recorder_windows::capture::hevc_supported(),
                    crate::recorder_windows::capture::av1_supported(),
                );
                #[cfg(not(windows))]
                let (hevc_supported, av1_supported) = (false, false);

                egui::Frame::none()
                    .fill(theme.surface_container_highest)
                    .rounding(M3Shapes::MEDIUM)
                    .inner_margin(Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            m3_badge(ui, theme, t("Encoder"), Some(theme.primary));
                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(t("Windows Media Foundation"))
                                        .size(13.0)
                                        .strong()
                                        .color(theme.on_surface),
                                );
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    m3_badge(ui, theme, t("H.264 HW Supported"), Some(theme.success));
                                    if hevc_supported {
                                        ui.add_space(4.0);
                                        m3_badge(
                                            ui,
                                            theme,
                                            t("HEVC / H.265 HW Supported"),
                                            Some(theme.success),
                                        );
                                    }
                                    if av1_supported {
                                        ui.add_space(4.0);
                                        m3_badge(
                                            ui,
                                            theme,
                                            "AV1 Next-Gen HW Supported",
                                            Some(Color32::from_rgb(0, 200, 255)),
                                        );
                                    }
                                });
                            });
                        });
                    });

                ui.add_space(10.0);

                m3_setting_row(
                    ui,
                    theme,
                    t("Video Encoder Codec"),
                    t("H.265 and AV1 make smaller files at the same quality; H.264 plays everywhere. Auto uses H.264."),
                    |ui| {
                        let codec_label = match config.video_codec.as_str() {
                            "auto" | "" => t("Auto (Recommended)"),
                            "hevc" => t("HEVC / H.265 (Efficient)"),
                            "av1" => t("AV1 (Next-Gen High Quality)"),
                            "h264" => t("H.264 (Standard Compatibility)"),
                            other => other,
                        }
                        .to_string();
                        m3_dropdown(ui, theme, "win_codec_selector", codec_label, 320.0, |ui| {
                            ui.selectable_value(&mut config.video_codec, "auto".into(), t("Auto (Recommended)"));
                            ui.selectable_value(&mut config.video_codec, "h264".into(), t("H.264 (Standard Compatibility)"));
                            let choices = [
                                ("hevc", t("HEVC / H.265 (Efficient)"), hevc_supported, t("Your graphics card has no hardware H.265 encoder")),
                                ("av1", t("AV1 (Next-Gen High Quality)"), av1_supported, t("Needs a graphics card with an AV1 encoder (RTX 40, RX 7000, Intel Arc or newer) and Windows 11 24H2")),
                            ];
                            for (value, label, supported, why_not) in choices {
                                if supported {
                                    ui.selectable_value(&mut config.video_codec, value.into(), label);
                                } else {
                                    ui.add_enabled(false, egui::SelectableLabel::new(config.video_codec == value, label))
                                        .on_disabled_hover_text(why_not);
                                }
                            }
                        });
                    },
                );

                #[cfg(windows)]
                if !crate::recorder_windows::capture::border_removable() {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(t("Windows 10 shows a yellow border around the screen while recording. It is not in your clips, and Windows 11 doesn't show it."))
                            .size(11.5)
                            .color(theme.on_surface_variant),
                    );
                }

                ui.separator();
            } else {
                let active_gpu = if config.gpu.eq_ignore_ascii_case("auto") {
                    hardware
                        .available_gpus
                        .iter()
                        .find(|g| g.is_primary)
                        .or_else(|| hardware.available_gpus.first())
                } else {
                    hardware
                        .available_gpus
                        .iter()
                        .find(|g| g.matches(&config.gpu))
                        .or_else(|| hardware.available_gpus.first())
                };
                let gpu_name = active_gpu
                    .map(|g| g.display_name())
                    .unwrap_or_else(|| "Generic Linux GPU".into());
                let supports_av1 = active_gpu.map(|g| g.supports_av1()).unwrap_or(false);
                let supports_hevc = active_gpu.map(|g| g.supports_hevc()).unwrap_or(true);

                egui::Frame::none()
                    .fill(theme.surface_container_highest)
                    .rounding(M3Shapes::MEDIUM)
                    .inner_margin(Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            m3_badge(ui, theme, t("GPU"), Some(theme.primary));
                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!("{}: {}", t("Active GPU"), gpu_name))
                                        .size(13.0)
                                        .strong()
                                        .color(theme.on_surface),
                                );
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    m3_badge(ui, theme, t("H.264 HW Supported"), Some(theme.success));
                                    ui.add_space(4.0);
                                    if supports_hevc {
                                        m3_badge(
                                            ui,
                                            theme,
                                            "HEVC / H.265 HW Supported",
                                            Some(theme.success),
                                        );
                                        ui.add_space(4.0);
                                    }
                                    if supports_av1 {
                                        m3_badge(
                                            ui,
                                            theme,
                                            "AV1 Next-Gen HW Supported",
                                            Some(Color32::from_rgb(0, 200, 255)),
                                        );
                                    }
                                });
                            });
                        });
                    });

                ui.add_space(10.0);

                if !config.dual_gpu {
                    m3_setting_row(
                        ui,
                        theme,
                        t("Target Graphics Card (GPU)"),
                        t("Select which graphics card handles hardware encoding and replay buffer capture"),
                        |ui| {
                            let current_text = if config.gpu.eq_ignore_ascii_case("auto") {
                                if let Some(gpu) = active_gpu {
                                    format!("Auto (Active: {})", gpu.display_name())
                                } else {
                                    "Auto (Recommended)".to_string()
                                }
                            } else if let Some(gpu) = active_gpu {
                                gpu.display_name()
                            } else {
                                config.gpu.clone()
                            };

                            m3_dropdown(ui, theme, "gpu_selector", current_text, 320.0, |ui| {
                                ui.selectable_value(
                                    &mut config.gpu,
                                    "Auto".into(),
                                    t("Auto (Recommended - Active Display GPU)"),
                                );
                                for g in hardware.available_gpus {
                                    ui.selectable_value(
                                        &mut config.gpu,
                                        g.pci_id.clone(),
                                        g.display_name(),
                                    );
                                }
                            });
                        },
                    );

                    ui.separator();
                }

                m3_setting_row(
                    ui,
                    theme,
                    t("Video Encoder Codec"),
                    t("AV1 offers best quality at smaller size; HEVC is widely compatible; H.264 is legacy"),
                    |ui| {
                        let codec_label = match config.video_codec.as_str() {
                            "auto" | "" => t("Auto (Recommended)"),
                            "av1" => "AV1",
                            "hevc" => "HEVC / H.265",
                            "h264" => "H.264",
                            "hevc_hdr" => "HEVC HDR",
                            "av1_hdr" => "AV1 HDR",
                            "hevc_10bit" => "HEVC 10-bit",
                            "av1_10bit" => "AV1 10-bit",
                            other => other,
                        }
                        .to_string();
                        m3_dropdown(ui, theme, "codec_selector", codec_label, 320.0, |ui| {
                            ui.selectable_value(&mut config.video_codec, "auto".into(), t("Auto (Recommended)"));
                            ui.selectable_value(&mut config.video_codec, "av1".into(), t("AV1 (Next-Gen High Quality)"));
                            ui.selectable_value(&mut config.video_codec, "hevc".into(), t("HEVC / H.265 (Efficient)"));
                            ui.selectable_value(&mut config.video_codec, "h264".into(), t("H.264 (Standard Compatibility)"));
                            ui.separator();
                            ui.selectable_value(&mut config.video_codec, "hevc_hdr".into(), t("HEVC HDR (needs HDR monitor)"));
                            ui.selectable_value(&mut config.video_codec, "av1_hdr".into(), t("AV1 HDR (needs HDR monitor)"));
                            ui.selectable_value(&mut config.video_codec, "hevc_10bit".into(), t("HEVC 10-bit (less banding)"));
                            ui.selectable_value(&mut config.video_codec, "av1_10bit".into(), t("AV1 10-bit (less banding)"));
                        });
                    },
                );

                ui.separator();
            }

            m3_setting_row(
                ui,
                theme,
                t("Encoding Quality & Bitrate Profile"),
                t("Select a standard bitrate profile or custom CBR / constant-quality (QP) mode"),
                |ui| {
                    let preset_label = t(match config.quality.as_str() {
                        "lossless_80" => "Extreme 4K60 (80 Mbps - ~600 MB/min)",
                        "ultra" => "Ultra 4K/1440p (50 Mbps - ~375 MB/min)",
                        "high" => "High Default (25 Mbps - ~188 MB/min)",
                        "medium" => "Medium Balanced (15 Mbps - ~112 MB/min)",
                        "low" => "Compact Share (8 Mbps - ~60 MB/min)",
                        "qp_ultra" => "Variable Bitrate QP (Ultra Constant Quality)",
                        "qp_very_high" => "Variable Bitrate QP (Very High Constant Quality)",
                        _ => "Custom Bitrate (Manual Mbps / kbps)",
                    });

                    let prev_q = config.quality.clone();
                    m3_dropdown(ui, theme, "quality_selector", preset_label, 320.0, |ui| {
                            if ui
                                .selectable_value(
                                    &mut config.quality,
                                    "lossless_80".into(),
                                    t("Extreme 4K60 (80 Mbps - ~600 MB/min)"),
                                )
                                .clicked()
                            {
                                config.bitrate_kbps = 80000;
                            }
                            if ui
                                .selectable_value(
                                    &mut config.quality,
                                    "ultra".into(),
                                    t("Ultra 4K/1440p (50 Mbps - ~375 MB/min)"),
                                )
                                .clicked()
                            {
                                config.bitrate_kbps = 50000;
                            }
                            if ui
                                .selectable_value(
                                    &mut config.quality,
                                    "high".into(),
                                    t("High Default (25 Mbps - ~188 MB/min)"),
                                )
                                .clicked()
                            {
                                config.bitrate_kbps = 25000;
                            }
                            if ui
                                .selectable_value(
                                    &mut config.quality,
                                    "medium".into(),
                                    t("Medium Balanced (15 Mbps - ~112 MB/min)"),
                                )
                                .clicked()
                            {
                                config.bitrate_kbps = 15000;
                            }
                            if ui
                                .selectable_value(
                                    &mut config.quality,
                                    "low".into(),
                                    t("Compact Share (8 Mbps - ~60 MB/min)"),
                                )
                                .clicked()
                            {
                                config.bitrate_kbps = 8000;
                            }
                            ui.separator();
                            ui.selectable_value(
                                &mut config.quality,
                                "custom".into(),
                                t("Custom Bitrate (Manual Mbps / kbps)"),
                            );
                            ui.selectable_value(
                                &mut config.quality,
                                "qp_ultra".into(),
                                t("Variable Bitrate QP (Ultra Constant Quality)"),
                            );
                            ui.selectable_value(
                                &mut config.quality,
                                "qp_very_high".into(),
                                t("Variable Bitrate QP (Very High Constant Quality)"),
                            );
                        });
                    let _ = prev_q;
                },
            );

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                t("Maximum Video Bitrate"),
                t("The encoder never goes above this. Calm scenes use less, so clips are usually smaller."),
                |ui| {
                    if m3_bitrate_slider_input(
                        ui,
                        theme,
                        &mut config.bitrate_kbps,
                        config.replay_seconds,
                        crate::clip_index::index().recent_average_kbps(),
                    ) {
                        config.quality = match config.bitrate_kbps {
                            80000 => "lossless_80".into(),
                            50000 => "ultra".into(),
                            25000 => "high".into(),
                            15000 => "medium".into(),
                            8000 => "low".into(),
                            _ => "custom".into(),
                        };
                    }
                },
            );
        },
    );

    ui.add_space(16.0);

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Timer),
        t("Buffer Duration & Capture Fidelity"),
        Some(t("Set custom duration in seconds, framerate, and target display")),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                t("Buffer Duration"),
                t("Drag slider or type exact seconds (e.g. 600 for 10 min, 3600 for 1 hour)"),
                |ui| {
                    m3_duration_slider_input(ui, theme, &mut config.replay_seconds);
                },
            );

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                t("Frame Rate"),
                t("Drag slider or type custom FPS (up to 500 FPS)"),
                |ui| {
                    m3_fps_slider_input(ui, theme, &mut config.fps);
                },
            );

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                t("Resolution"),
                t("Record at a lower resolution to save space and load. Native records the monitor as it is."),
                |ui| {
                    const SIZES: &[&str] = &["3840x2160", "2560x1440", "1920x1080", "1600x900", "1280x720"];
                    let current = if config.resolution.is_empty() || config.resolution == "Native" {
                        t("Native").to_string()
                    } else {
                        config.resolution.clone()
                    };
                    m3_dropdown(ui, theme, "resolution_selector", current, 320.0, |ui| {
                        ui.selectable_value(&mut config.resolution, "Native".into(), t("Native"));
                        for size in SIZES {
                            ui.selectable_value(&mut config.resolution, size.to_string(), *size);
                        }
                    });
                },
            );

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                t("Target Display"),
                t("Screen to capture (Auto captures active screen from target GPU)"),
                |ui| {
                    let current_text = if config.monitor.is_empty()
                        || config.monitor.to_lowercase() == "focused"
                        || config.monitor.to_lowercase() == "auto"
                        || config.monitor.to_lowercase() == "screen"
                    {
                        "Auto (Primary Active Display)".to_string()
                    } else if let Some(m) = hardware
                        .available_monitors
                        .iter()
                        .find(|m| m.name == config.monitor)
                    {
                        format!("{} ({}) - {}", m.name, m.card_name, m.resolution)
                    } else {
                        config.monitor.clone()
                    };

                    m3_dropdown(ui, theme, "monitor_selector", current_text, 320.0, |ui| {
                            ui.selectable_value(
                                &mut config.monitor,
                                "focused".into(),
                                t("Auto (Primary Active Display)"),
                            );
                            for m in hardware.available_monitors {
                                ui.selectable_value(
                                    &mut config.monitor,
                                    m.name.clone(),
                                    format!("{} ({}) - {}", m.name, m.card_name, m.resolution),
                                );
                            }
                        });
                },
            );
        },
    );
}


fn render_audio_tab(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
    hardware: SettingsHardwareContext<'_>,
) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Audio),
        t("Desktop Audio & Game Sound"),
        Some(t("Capture system sound effects, Discord, and game audio")),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                t("Desktop Output Sink"),
                if cfg!(windows) {
                    t("Target audio playback device")
                } else {
                    t("Target audio playback device from PipeWire / PulseAudio")
                },
                |ui| {
                    if cfg!(windows) {
                        let is_default = ["", "default", "default_output"].contains(&config.audio_output.as_str());
                        let cur = if is_default { t("Default output").to_string() } else { config.audio_output.clone() };
                        m3_dropdown(ui, theme, "audio_desktop_sink", cur, 320.0, |ui| {
                            ui.selectable_value(
                                &mut config.audio_output,
                                "".into(),
                                t("Default output"),
                            );
                            for dev in hardware.available_outputs {
                                ui.selectable_value(&mut config.audio_output, dev.name.clone(), &dev.description);
                            }
                        });
                    } else {
                        let cur_desc = if config.audio_output.is_empty() {
                            "Default System Sink".to_string()
                        } else {
                            hardware
                                .available_outputs
                                .iter()
                                .find(|d| d.name == config.audio_output)
                                .map(|d| d.description.clone())
                                .unwrap_or_else(|| config.audio_output.clone())
                        };

                        m3_dropdown(ui, theme, "audio_desktop_sink", cur_desc, 320.0, |ui| {
                            ui.selectable_value(
                                &mut config.audio_output,
                                "".into(),
                                t("Default System Sink"),
                            );
                            for dev in hardware.available_outputs {
                                ui.selectable_value(
                                    &mut config.audio_output,
                                    dev.name.clone(),
                                    &dev.description,
                                );
                            }
                        });
                    }
                },
            );
        },
    );

    ui.add_space(16.0);

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Mic),
        t("Microphone & Voice Input"),
        Some(t("Mix microphone voice track into recorded gameplay clips")),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                t("Microphone Source"),
                if cfg!(windows) {
                    t("Input microphone device")
                } else {
                    t("Input microphone device from PipeWire / PulseAudio")
                },
                |ui| {
                    if cfg!(windows) {
                        let cur_desc = if config.audio_input.eq_ignore_ascii_case("none") {
                            t("None").to_string()
                        } else if ["", "default", "default_input"].contains(&config.audio_input.as_str()) {
                            t("Default microphone").to_string()
                        } else {
                            config.audio_input.clone()
                        };
                        m3_dropdown(ui, theme, "audio_mic_source", cur_desc, 320.0, |ui| {
                            ui.selectable_value(
                                &mut config.audio_input,
                                "".into(),
                                t("Default microphone"),
                            );
                            ui.selectable_value(
                                &mut config.audio_input,
                                "None".into(),
                                t("None"),
                            );
                            for dev in hardware.available_inputs {
                                ui.selectable_value(&mut config.audio_input, dev.name.clone(), &dev.description);
                            }
                        });
                    } else {
                        let cur_desc = if config.audio_input.is_empty() {
                            "Default System Microphone".to_string()
                        } else {
                            hardware
                                .available_inputs
                                .iter()
                                .find(|d| d.name == config.audio_input)
                                .map(|d| d.description.clone())
                                .unwrap_or_else(|| config.audio_input.clone())
                        };

                        m3_dropdown(ui, theme, "audio_mic_source", cur_desc, 320.0, |ui| {
                            ui.selectable_value(
                                &mut config.audio_input,
                                "".into(),
                                t("Default System Microphone"),
                            );
                            ui.selectable_value(
                                &mut config.audio_input,
                                "None".into(),
                                t("Disabled (Mute Microphone)"),
                            );
                            for dev in hardware.available_inputs {
                                ui.selectable_value(
                                    &mut config.audio_input,
                                    dev.name.clone(),
                                    &dev.description,
                                );
                            }
                        });
                    }
                },
            );

            if !cfg!(windows) {
                ui.separator();

                m3_setting_row(
                    ui,
                    theme,
                    t("Noise suppression"),
                    t("Adds a microphone named “Virtual-Microphone”. Pick it in Discord, games or as Lapse's mic."),
                    |ui| {
                        m3_switch(ui, theme, &mut config.noise_suppression);
                    },
                );

                if config.noise_suppression {
                    ui.separator();

                    m3_setting_row(
                        ui,
                        theme,
                        t("Use as default microphone"),
                        t("Other apps like Discord will hear the cleaned-up microphone."),
                        |ui| {
                            m3_switch(ui, theme, &mut config.noise_as_default);
                        },
                    );

                    ui.separator();

                    m3_setting_row(
                        ui,
                        theme,
                        t("Source microphone"),
                        "",
                        |ui| {
                            let cur_desc = if config.noise_source.is_empty() || config.noise_source == "default_input" {
                                t("Default System Microphone").to_string()
                            } else {
                                hardware
                                    .available_inputs
                                    .iter()
                                    .find(|d| d.name == config.noise_source)
                                    .map(|d| d.description.clone())
                                    .unwrap_or_else(|| config.noise_source.clone())
                            };

                            m3_dropdown(ui, theme, "audio_noise_source", cur_desc, 320.0, |ui| {
                                ui.selectable_value(
                                    &mut config.noise_source,
                                    "default_input".into(),
                                    t("Default System Microphone"),
                                );
                                for dev in hardware.available_inputs.iter().filter(|d| d.name != "lapse_denoise") {
                                    ui.selectable_value(
                                        &mut config.noise_source,
                                        dev.name.clone(),
                                        &dev.description,
                                    );
                                }
                            });
                        },
                    );
                }
            }

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                t("Microphone boost"),
                t("Increase microphone recording volume with an automatic soft limiter to prevent clipping."),
                |ui| {
                    let mut pct = (config.mic_gain * 100.0).round() as f64;
                    let opts = crate::gui::components::slider::SliderOpts {
                        log: false,
                        step: 5.0,
                    };
                    ui.horizontal(|ui| {
                        if crate::gui::components::slider::m3_slider(
                            ui,
                            theme,
                            &mut pct,
                            100.0..=300.0,
                            170.0,
                            opts,
                        )
                        .changed()
                        {
                            config.mic_gain = ((pct / 100.0) as f32).clamp(1.0, 3.0);
                            let _ = config.save();
                            reload_daemon_config();
                        }
                        ui.label(
                            RichText::new(format!("{:.0}%", pct))
                                .size(12.5)
                                .monospace()
                                .color(theme.on_surface),
                        );
                    });
                },
            );
        },
    );

    ui.add_space(16.0);

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Audio),
        t("Separate app audio"),
        Some(t("Pick the apps you want on their own audio track, so you can mute them or change their volume while editing. Applies to new clips.")),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                t("Record apps on their own tracks"),
                t("Each app below gets its own audio track, so you can mute it or change its volume when editing a clip. Applies to new clips."),
                |ui| {
                    m3_switch(ui, theme, &mut config.separate_app_audio);
                },
            );

            if config.separate_app_audio {
                #[cfg(target_os = "linux")]
                {
                    ui.separator();
                    m3_setting_row(
                        ui,
                        theme,
                        t("Find apps automatically"),
                        t("Every app that plays sound gets its own track. An app heard for the first time joins right after your next saved clip."),
                        |ui| {
                            m3_switch(ui, theme, &mut config.auto_detect_apps);
                        },
                    );
                    if config.auto_detect_apps {
                        render_heard_apps(ui, theme);
                    }
                }
                ui.separator();

                ui.vertical(|ui| {
                    ui.label(RichText::new(t("Apps on their own track")).size(13.0).strong().color(theme.on_surface));
                    ui.add_space(4.0);

                    render_editable_chip_list(
                        ui,
                        theme,
                        &mut config.separate_apps,
                        &t("No apps separated yet."),
                    );

                    ui.add_space(6.0);
                    render_app_adder(
                        ui,
                        theme,
                        "pick_separate_app",
                        &mut config.separate_apps,
                    );
                });
            }

            ui.separator();

            ui.vertical(|ui| {
                ui.label(RichText::new(t("Never record")).size(13.0).strong().color(theme.on_surface));
                ui.label(
                    RichText::new(t("Apps in this list are completely excluded and will never be recorded in any audio track."))
                        .size(11.5)
                        .color(theme.on_surface_variant),
                );
                ui.add_space(4.0);

                render_editable_chip_list(
                    ui,
                    theme,
                    &mut config.excluded_apps,
                    &t("No apps excluded."),
                );

                ui.add_space(6.0);
                render_app_adder(
                    ui,
                    theme,
                    "pick_excluded_app",
                    &mut config.excluded_apps,
                );
            });
        },
    );
}

/// Apps found automatically (audio_apps.json). Removing one only forgets it until it plays again.
#[cfg(target_os = "linux")]
fn render_heard_apps(ui: &mut egui::Ui, theme: &MonetTheme) {
    let id = egui::Id::new("heard_audio_apps");
    let now = ui.input(|i| i.time);
    let mut apps = match ui.data(|d| d.get_temp::<(f64, Vec<String>)>(id)) {
        Some((at, apps)) if now - at < 3.0 => apps,
        _ => {
            let apps = crate::audio_apps::load();
            ui.data_mut(|d| d.insert_temp(id, (now, apps.clone())));
            apps
        }
    };
    ui.vertical(|ui| {
        ui.label(RichText::new(t("Found so far")).size(13.0).strong().color(theme.on_surface));
        ui.add_space(4.0);
        let before = apps.clone();
        render_editable_chip_list(ui, theme, &mut apps, &t("Nothing yet. Play something and it shows up here."));
        if let Some(gone) = before.iter().find(|a| !apps.contains(a)) {
            crate::audio_apps::forget(gone);
            ui.data_mut(|d| d.insert_temp(id, (now, apps.clone())));
        }
    });
}

/// What to call an app in the lists: its real name when Lapse learned one
/// ("Serein" rather than its audio name "cpal-pulseaudio-2").
fn app_label(app: &str) -> String {
    #[cfg(target_os = "linux")]
    {
        crate::audio_apps::display_name(&crate::audio_apps::resolve_key(app))
    }
    #[cfg(not(target_os = "linux"))]
    {
        app.to_string()
    }
}

fn render_editable_chip_list(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    apps: &mut Vec<String>,
    empty_msg: &str,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        if apps.is_empty() {
            ui.label(RichText::new(empty_msg).size(12.0).color(theme.outline));
            return;
        }
        let mut remove_idx = None;
        for (i, app) in apps.iter().enumerate() {
            let text = format!("{}  ×", app_label(app));
            let resp = ui.add(
                egui::Button::new(RichText::new(text).size(12.0).strong().color(theme.on_secondary_container))
                    .fill(theme.secondary_container)
                    .rounding(crate::gui::theme::M3Shapes::FULL)
            ).on_hover_text(t("Click to remove"));
            if resp.clicked() {
                remove_idx = Some(i);
            }
        }
        if let Some(i) = remove_idx {
            apps.remove(i);
        }
    });
}

fn render_app_adder(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    id_str: &str,
    target_list: &mut Vec<String>,
) {
    let mut picked = None;
    ui.push_id(id_str, |ui| {
        ui.horizontal(|ui| {
            m3_dropdown_sized(ui, theme, id_str, format!("+  {}", t("Add from playing apps")), 260.0, 40.0, |ui| {
                let id = egui::Id::new(id_str).with("list");
                let now = ui.input(|i| i.time);
                // (label, value to store): apps playing sound now, then every open window.
                type Lists = (Vec<(String, String)>, Vec<(String, String)>);
                let cached: Option<(f64, Lists)> = ui.data(|d| d.get_temp(id));
                let (playing, windows) = match cached {
                    Some((at, lists)) if now - at < 3.0 => lists,
                    _ => {
                        #[cfg(target_os = "linux")]
                        let playing: Vec<(String, String)> = crate::recorder::list_running_audio_apps()
                            .into_iter()
                            .filter(|a| !crate::audio_apps::is_ignored(a))
                            .map(|a| (app_label(&a), a))
                            .collect();
                        #[cfg(windows)]
                        let playing = crate::recorder_windows::audio::playing_apps();
                        #[cfg(not(any(target_os = "linux", windows)))]
                        let playing: Vec<(String, String)> = Vec::new();
                        let open = crate::hardware::game_detector::open_programs();
                        let windows: Vec<(String, String)> = open.into_iter().map(|a| (a.name, a.matcher)).collect();
                        let lists = (playing, windows);
                        ui.data_mut(|d| d.insert_temp(id, (now, lists.clone())));
                        lists
                    }
                };

                let mut section = |ui: &mut egui::Ui, title: &str, items: &[(String, String)], empty: &str| {
                    ui.label(RichText::new(title).size(11.0).strong().color(theme.on_surface_variant));
                    if items.is_empty() {
                        ui.label(RichText::new(empty).size(12.0).color(theme.outline));
                    }
                    for (label, value) in items {
                        let added = target_list.iter().any(|e| e.eq_ignore_ascii_case(value) || app_label(e) == *label);
                        let text = if added { format!("{}  ({})", label, t("added")) } else { label.clone() };
                        if ui.add_enabled(!added, egui::SelectableLabel::new(false, text)).clicked() {
                            picked = Some(value.to_lowercase());
                        }
                    }
                };
                if cfg!(target_os = "linux") {
                    section(ui, t("Playing audio right now"), &playing, t("No apps are playing audio right now."));
                    ui.add_space(6.0);
                }
                section(ui, t("Open windows"), &windows, t("No other programs are open."));
            });

            let text_id = egui::Id::new(id_str).with("type_input");
            let mut typed = ui.data(|d| d.get_temp::<String>(text_id)).unwrap_or_default();
            let resp = m3_text_field(
                ui,
                theme,
                &mut typed,
                TextFieldOpts::hint(t("or type app name...")).with_width(200.0),
            );
            let add_btn = m3_tonal_button_sized(ui, theme, t("Add"), egui::vec2(90.0, 40.0)).clicked();
            if add_btn || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                let clean = typed.trim().to_lowercase();
                if !clean.is_empty() && !target_list.iter().any(|e| e.eq_ignore_ascii_case(&clean)) {
                    picked = Some(clean);
                    typed.clear();
                }
            }
            ui.data_mut(|d| d.insert_temp(text_id, typed));
        });
    });

    if let Some(app) = picked {
        if !target_list.iter().any(|e| e.eq_ignore_ascii_case(&app)) {
            target_list.push(app);
        }
    }
}


fn hotkey_error_banner(ui: &mut egui::Ui, theme: &MonetTheme) {
    if let Some(err) = crate::hotkeys::last_hotkey_error() {
        egui::Frame::none()
            .fill(theme.error_container)
            .rounding(M3Shapes::MEDIUM)
            .inner_margin(Margin::symmetric(16.0, 10.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    m3_vector_icon(ui, IconKind::Warning, 16.0, theme.error);
                    ui.add_space(6.0);
                    ui.label(RichText::new(&err).color(theme.on_error_container).size(13.0));
                });
            });
        ui.add_space(8.0);
    }
}

/// Why shortcuts may only work while a game (or Lapse) is in front, and the one step
/// that fixes it: shown only when it applies.
fn shortcut_reach_note(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    if config.keyboard_hotkeys || cfg!(not(target_os = "linux")) {
        return;
    }
    use crate::hotkeys::reach;
    // Checked once a few seconds: KDE's file can change while Settings is open.
    let id = egui::Id::new("shortcut_reach");
    let now = ui.input(|i| i.time);
    let (lacks, kde) = match ui.data(|d| d.get_temp::<(f64, bool, bool)>(id)) {
        Some((at, l, k)) if now - at < 3.0 => (l, k),
        _ => {
            let v = (reach::here_lacks_global_shortcuts(), reach::kde_unapproved());
            ui.data_mut(|d| d.insert_temp(id, (now, v.0, v.1)));
            v
        }
    };
    if !lacks && !kde {
        return;
    }
    egui::Frame::none()
        .fill(theme.secondary_container)
        .rounding(M3Shapes::MEDIUM)
        .inner_margin(Margin::symmetric(16.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let text = |ui: &mut egui::Ui, s: &str| {
                ui.label(RichText::new(s).color(theme.on_secondary_container).size(13.0));
            };
            ui.horizontal(|ui| {
                m3_vector_icon(ui, IconKind::Info, 16.0, theme.on_secondary_container);
                ui.add_space(6.0);
                if kde {
                    text(ui, t("KDE hasn't been allowed to pass these shortcuts on to Lapse, so they only work while a game or Lapse is in front."));
                } else {
                    text(ui, t("This desktop doesn't pass shortcuts on to apps, so they only work while a game or Lapse is in front."));
                }
            });
            ui.add_space(6.0);
            if kde {
                if m3_outlined_button(ui, theme, t("Open KDE shortcut settings")).clicked() {
                    let ok = std::process::Command::new("systemsettings").arg("kcm_keys").spawn().is_ok();
                    if !ok {
                        let _ = std::process::Command::new("kcmshell6").arg("kcm_keys").spawn();
                    }
                }
                text(ui, t("Find Lapse in the list and give each action its key."));
            } else if reach::keyboards_readable() {
                if m3_outlined_button(ui, theme, t("Make them work everywhere")).clicked() {
                    config.keyboard_hotkeys = true;
                }
                text(ui, t("Turns on \"Read the keyboard directly\": Lapse only compares keys with your shortcuts and stores nothing."));
            } else {
                text(ui, t("To make them work everywhere, run this once, then log out and back in:"));
                ui.horizontal(|ui| {
                    let cmd = "sudo usermod -aG input $USER";
                    ui.label(RichText::new(cmd).monospace().size(13.0).color(theme.on_secondary_container));
                    if m3_outlined_button(ui, theme, t("Copy")).clicked() {
                        ui.output_mut(|o| o.copied_text = cmd.to_string());
                    }
                });
            }
        });
    ui.add_space(8.0);
}

fn clips_folder_row(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    let save_path_str = config.save_path.to_string_lossy().to_string();
    m3_setting_row(ui, theme, t("Clips Storage Folder"), &save_path_str, |ui| {
        let picking = crate::gui::file_pick::is_open("save_path");
        if ui.add_enabled_ui(!picking, |ui| m3_outlined_button(ui, theme, t("Browse..."))).inner.clicked() {
            let start = config.save_path.clone();
            crate::gui::file_pick::open(ui.ctx(), "save_path", move || {
                FileDialog::new().set_title(t("Choose where clips are saved")).set_directory(start).pick_folder()
            });
        }
        if let Some(path) = crate::gui::file_pick::take("save_path") {
            config.save_path = path;
        }
    });
}

fn render_hotkeys_tab(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
    binding_hotkey: &mut Option<HotkeyEvent>,
) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Keyboard),
        t("Global Shortcuts & Keybindings"),
        Some(t("Assign global hotkeys to save replays or toggle continuous recording")),
        |ui| {
            hotkey_error_banner(ui, theme);
            shortcut_reach_note(ui, theme, config);
            hotkey_row(ui, theme, config, binding_hotkey, HotkeyEvent::SaveReplay,
                t("Save Instant Replay Buffer"), t("Saves recent gameplay buffer to your clips library directory"));
            ui.separator();
            hotkey_row(ui, theme, config, binding_hotkey, HotkeyEvent::ToggleRecord,
                t("Toggle Manual Recording"), t("Starts or stops manual continuous gameplay video capture"));
            ui.separator();

            m3_setting_row(ui, theme, t("More shortcuts"), t("Save only the last seconds, take a screenshot, or mark a moment."), |ui| {
                m3_switch(ui, theme, &mut config.extra_hotkeys);
            });
            m3_setting_row(ui, theme, t("Double press"), t("Adds ×2 next to each shortcut: press the key twice quickly, so one key can do two things."), |ui| {
                if m3_switch(ui, theme, &mut config.double_press).changed() && !config.double_press {
                    // Off means plain presses again; a key now used twice keeps its first action.
                    for event in HotkeyEvent::ALL {
                        *config.hotkey_mut(event).1 &= !crate::config::DOUBLE_TAP;
                    }
                    config.clear_duplicate_hotkeys();
                }
            });
            if config.extra_hotkeys {
                ui.separator();
                hotkey_row(ui, theme, config, binding_hotkey, HotkeyEvent::SaveShort,
                    t("Save the last seconds"), t("Keeps the buffer running; good for quick moments."));
                m3_setting_row(ui, theme, t("Length"), "", |ui| {
                    let options = [(300u32, "5 min"), (60u32, "60 s"), (30u32, "30 s"), (10u32, "10 s")];
                    crate::gui::components::segmented::segmented(ui, theme, "short_save_seconds", &mut config.short_save_seconds, &options, 62.0);
                });
                ui.separator();
                hotkey_row(ui, theme, config, binding_hotkey, HotkeyEvent::Screenshot,
                    t("Screenshot"), t("Saves a PNG of the recorded monitor next to your clips."));
                ui.separator();
                hotkey_row(ui, theme, config, binding_hotkey, HotkeyEvent::Marker,
                    t("Mark this moment"), t("The mark shows on the trimmer timeline of the saved clip."));
            }

            ui.separator();
            render_gamepad_rows(ui, theme, config);
            ui.separator();

            let defaults = Config::default();
            let fields = |c: &Config| c.hotkey_bindings().into_iter().map(|(_, k, m)| (k, m)).collect::<Vec<_>>();
            let is_default = fields(config) == fields(&Config { extra_hotkeys: config.extra_hotkeys, ..defaults.clone() });
            m3_setting_row(ui, theme, t("Default shortcuts"), t("F10 saves the replay, F9 starts or stops recording."), |ui| {
                let reset = ui.add_enabled_ui(!is_default, |ui| m3_outlined_button(ui, theme, t("Reset to defaults"))).inner;
                if reset.clicked() {
                    for ev in [HotkeyEvent::SaveReplay, HotkeyEvent::ToggleRecord, HotkeyEvent::SaveShort, HotkeyEvent::Screenshot, HotkeyEvent::Marker] {
                        let mut d = defaults.clone();
                        let (dk, dm) = d.hotkey_mut(ev);
                        let (dk, dm) = (*dk, *dm);
                        let (k, m) = config.hotkey_mut(ev);
                        *k = dk;
                        *m = dm;
                    }
                    *binding_hotkey = None;
                    let _ = config.save();
                    Config::sync_autostart(config.autostart);
                    crate::gui::platform::sync_autostart_windows(config.autostart);
                }
            });

            ui.separator();

            clips_folder_row(ui, theme, config);
        },
    );
}


#[derive(Clone)]
struct VoiceWizardState {
    is_open: bool,
    testing: bool,
    takes_done: [bool; 6],
    current_take: usize,
    error_msg: Option<String>,
    last_test: Option<(bool, f32, f32, std::time::Instant)>,
    smoothed_level: f32,
    controller: std::sync::Arc<crate::voice::VoiceWizardController>,
}

impl Default for VoiceWizardState {
    fn default() -> Self {
        Self {
            is_open: false,
            testing: false,
            takes_done: [false; 6],
            current_take: 0,
            error_msg: None,
            last_test: None,
            smoothed_level: 0.0,
            controller: std::sync::Arc::new(crate::voice::VoiceWizardController::new()),
        }
    }
}

fn draw_level_meter(ui: &mut egui::Ui, theme: &MonetTheme, level: f32) {
    let desired_size = Vec2::new(ui.available_width().min(240.0), 8.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, M3Shapes::FULL, theme.surface_container_highest);

    let db = 20.0 * level.max(1e-6).log10();
    let progress = ((db - (-75.0)) / 60.0).clamp(0.0, 1.0);
    if progress > 0.01 {
        let filled_rect = Rect::from_min_size(
            rect.min,
            Vec2::new(rect.width() * progress, rect.height()),
        );
        let color = lerp_color(theme.primary.gamma_multiply(0.6), theme.primary, progress);
        painter.rect_filled(filled_rect, M3Shapes::FULL, color);
    }
}

fn voice_row<R>(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    row_key: &str,
    title: &str,
    description: &str,
    control: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let id = ui.id().with(row_key);
    let prev_h: f32 = ui.data(|d| d.get_temp(id.with("hov"))).unwrap_or(0.0);
    let bg = theme.surface_container_high.gamma_multiply(prev_h * 0.4);
    let frame_res = egui::Frame::none()
        .fill(bg)
        .rounding(M3Shapes::MEDIUM)
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            m3_setting_row(ui, theme, title, description, control)
        });
    let resp = ui.interact(frame_res.response.rect, id, egui::Sense::hover());
    let h = hover_t(ui, &resp);
    ui.data_mut(|d| d.insert_temp(id.with("hov"), h));
    if h > 0.001 && h < 0.999 {
        ui.ctx().request_repaint();
    }
    frame_res.inner
}

pub fn render_voice_trigger_card(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
) {
    let open_t = ease_out(ui.ctx().animate_bool_with_time(
        ui.id().with("voice_trigger_open"),
        config.voice_trigger_enabled,
        MEDIUM,
    ));
    let border = lerp_color(theme.outline_variant, theme.primary, open_t * 0.7);

    egui::Frame::none()
        .fill(theme.surface_container)
        .stroke(Stroke::new(1.0_f32 + open_t * 0.5, border))
        .rounding(M3Shapes::LARGE)
        .inner_margin(Margin::same(18.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                m3_vector_icon(ui, IconKind::Mic, 22.0, theme.primary);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(M3Typography::title_medium(t("Voice trigger"), theme.on_surface));
                    ui.label(M3Typography::body_medium(
                        t("Save a clip when you say a trigger word"),
                        theme.on_surface_variant,
                    ));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if m3_switch(ui, theme, &mut config.voice_trigger_enabled).changed() {
                        let _ = config.save();
                        reload_daemon_config();
                    }
                });
            });

            if open_t <= 0.01 {
                return;
            }

            if open_t < 0.999 {
                ui.ctx().request_repaint();
            }

            ui.add_space(14.0 * open_t);
            ui.separator();
            ui.add_space(12.0 * open_t);

            let wizard_id = ui.id().with("voice_wizard_state");
            let mut wizard: VoiceWizardState = ui.data_mut(|d| d.get_temp(wizard_id).unwrap_or_default());

            // Poll worker events without blocking the frame
            while let Some(evt) = wizard.controller.try_recv() {
                match evt {
                    crate::voice::WizardEvent::CaptureReady { .. } => {
                        wizard.error_msg = None;
                    }
                    crate::voice::WizardEvent::CaptureError(err) => {
                        wizard.error_msg = Some(err);
                    }
                    crate::voice::WizardEvent::TakeRecorded { index, next_take } => {
                        wizard.takes_done[index] = true;
                        wizard.current_take = next_take;
                        wizard.error_msg = None;
                    }
                    crate::voice::WizardEvent::EnrollmentSuccess => {
                        wizard.takes_done = [true; 6];
                        wizard.testing = true;
                        wizard.error_msg = None;
                        config.voice_trigger_enabled = true;
                        let _ = config.save();
                        reload_daemon_config();
                    }
                    crate::voice::WizardEvent::EnrollmentOutlier { take_index } => {
                        wizard.takes_done[take_index] = false;
                        wizard.current_take = take_index;
                        wizard.error_msg =
                            Some(t("A take was inconsistent with the others. Please repeat it.").into());
                    }
                    crate::voice::WizardEvent::EnrollmentFailed(err) => {
                        wizard.error_msg =
                            Some(format!("{}: {}", t("Enrollment failed. Please try again."), err));
                    }
                    crate::voice::WizardEvent::TestResult {
                        matched,
                        distance,
                        threshold,
                    } => {
                        wizard.last_test =
                            Some((matched, distance, threshold, std::time::Instant::now()));
                    }
                }
            }

            // Smoothed attack/release level tracking
            let raw_level = wizard.controller.current_level();
            let prev_smooth = wizard.smoothed_level;
            let smoothed = if raw_level > prev_smooth {
                prev_smooth + (raw_level - prev_smooth) * 0.45
            } else {
                prev_smooth + (raw_level - prev_smooth) * 0.12
            };
            wizard.smoothed_level = smoothed;

            let has_templates = Config::get_voice_templates_path()
                .map(|p| p.exists())
                .unwrap_or(false);

            let setup_text = if wizard.is_open {
                t("Close setup")
            } else {
                t("Set up")
            };

            voice_row(
                ui,
                theme,
                "voice_setup",
                t("Trigger word setup"),
                if has_templates {
                    t("Trigger word is configured. You can re-record it anytime.")
                } else {
                    t("Record your trigger word to enable voice-activated clipping.")
                },
                |ui| {
                    if m3_outlined_button(ui, theme, setup_text).clicked() {
                        wizard.is_open = !wizard.is_open;
                        if wizard.is_open {
                            wizard.testing = false;
                            wizard.takes_done = [false; 6];
                            wizard.current_take = 0;
                            wizard.error_msg = None;
                            wizard.last_test = None;
                            wizard.controller.send(crate::voice::WizardCmd::Start {
                                device_hint: config.audio_input.clone(),
                                sensitivity: config.voice_sensitivity,
                            });
                        } else {
                            wizard.controller.send(crate::voice::WizardCmd::Stop);
                        }
                    }
                },
            );

            // Animate wizard opening/closing with height & opacity ease
            let wizard_open_t = ease_out(ui.ctx().animate_bool_with_time(
                ui.id().with("voice_wizard_open"),
                wizard.is_open,
                MEDIUM,
            ));

            if wizard.is_open {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            } else if wizard_open_t > 0.001 {
                ui.ctx().request_repaint();
            }

            if wizard_open_t > 0.001 {
                ui.add_space(8.0 * wizard_open_t);

                let card_fill = theme.surface_container_low.gamma_multiply(wizard_open_t);
                let card_stroke =
                    Stroke::new(1.0f32, theme.outline_variant.gamma_multiply(wizard_open_t));

                egui::Frame::none()
                    .fill(card_fill)
                    .rounding(M3Shapes::MEDIUM)
                    .inner_margin(Margin::same(16.0))
                    .stroke(card_stroke)
                    .show(ui, |ui| {
                        if !wizard.testing {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(t("Say your trigger word"))
                                        .size(15.0)
                                        .strong()
                                        .color(theme.on_surface.gamma_multiply(wizard_open_t)),
                                );
                                ui.add_space(8.0);
                                draw_level_meter(ui, theme, wizard.smoothed_level);
                            });

                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(t(
                                    "Say your trigger word clearly. Recording auto-stops when you stop speaking.",
                                ))
                                .size(12.5)
                                .color(theme.on_surface_variant.gamma_multiply(wizard_open_t)),
                            );

                            if let Some(err) = &wizard.error_msg {
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    m3_vector_icon(ui, IconKind::Warning, 14.0, theme.error);
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(err).color(theme.error).size(12.5));
                                });
                            }

                            ui.add_space(10.0);

                            // Take indicators with animated filling dots and ✓ appearing
                            ui.horizontal(|ui| {
                                for i in 0..6 {
                                    let is_done = wizard.takes_done[i];
                                    let is_curr = i == wizard.current_take;
                                    let fill_t = ease_out(ui.ctx().animate_bool_with_time(
                                        ui.id().with(("take_dot_fill", i)),
                                        is_done,
                                        FAST * 2.0,
                                    ));
                                    let check_t = ease_out(ui.ctx().animate_bool_with_time(
                                        ui.id().with(("take_dot_chk", i)),
                                        is_done,
                                        FAST * 2.0,
                                    ));

                                    let dot_size = Vec2::splat(22.0);
                                    let (r, _) = ui.allocate_exact_size(dot_size, egui::Sense::hover());
                                    let p = ui.painter();
                                    let bg = lerp_color(
                                        theme.surface_container_highest,
                                        theme.primary,
                                        fill_t,
                                    );
                                    let border =
                                        lerp_color(theme.outline_variant, theme.primary, fill_t);
                                    p.circle_filled(r.center(), 10.0, bg);
                                    p.circle_stroke(r.center(), 10.0, Stroke::new(1.0_f32, border));

                                    if is_curr && !is_done {
                                        let k = pulse(ui, 1.4);
                                        p.circle_stroke(
                                            r.center(),
                                            10.0 + 3.0 * k,
                                            Stroke::new(
                                                1.5_f32,
                                                theme.primary.gamma_multiply(0.6 * (1.0 - k)),
                                            ),
                                        );
                                    }

                                    if check_t > 0.05 {
                                        crate::gui::components::icon::draw_vector_icon(
                                            p,
                                            r.center(),
                                            12.0 * check_t,
                                            IconKind::Check,
                                            theme.on_primary.gamma_multiply(check_t),
                                        );
                                    } else {
                                        p.text(
                                            r.center(),
                                            Align2::CENTER_CENTER,
                                            (i + 1).to_string(),
                                            FontId::proportional(11.0),
                                            if is_curr {
                                                theme.primary
                                            } else {
                                                theme.on_surface_variant
                                            },
                                        );
                                    }
                                    ui.add_space(4.0);
                                }
                            });

                            ui.add_space(10.0);
                            for i in 0..6 {
                                let row_id = ui.id().with(("take_row", i));
                                let prev_h: f32 = ui.data(|d| d.get_temp(row_id.with("hov"))).unwrap_or(0.0);
                                let bg = theme.surface_container_high.gamma_multiply(prev_h * 0.4);
                                let row_res = egui::Frame::none()
                                    .fill(bg)
                                    .rounding(M3Shapes::SMALL)
                                    .inner_margin(Margin::symmetric(8.0, 4.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let is_done = wizard.takes_done[i];
                                            let is_curr = i == wizard.current_take;
                                            let check_t = ease_out(ui.ctx().animate_bool_with_time(
                                                ui.id().with(("take_row_chk", i)),
                                                is_done,
                                                FAST * 2.0,
                                            ));

                                            if is_done {
                                                ui.label(
                                                    RichText::new(format!("{} {}", t("Take"), i + 1))
                                                        .color(theme.primary)
                                                        .strong()
                                                        .size(13.0),
                                                );
                                                if check_t > 0.05 {
                                                    m3_vector_icon(
                                                        ui,
                                                        IconKind::Check,
                                                        14.0 * check_t,
                                                        theme.primary.gamma_multiply(check_t),
                                                    );
                                                }
                                                ui.add_space(8.0);
                                                if crate::gui::components::button::m3_small_button(
                                                    ui,
                                                    theme,
                                                    t("Redo"),
                                                )
                                                .clicked()
                                                {
                                                    wizard.takes_done[i] = false;
                                                    wizard.current_take = i;
                                                    wizard.error_msg = None;
                                                    wizard.controller.send(crate::voice::WizardCmd::RedoTake(i));
                                                }
                                            } else if is_curr {
                                                let k = pulse(ui, 1.4);
                                                let dot_col = lerp_color(theme.primary, theme.primary_container, k);
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} {}: {}",
                                                        t("Take"),
                                                        i + 1,
                                                        t("Listening...")
                                                    ))
                                                    .color(dot_col)
                                                    .strong()
                                                    .size(13.0),
                                                );
                                            } else {
                                                ui.label(
                                                    RichText::new(format!("{} {}: —", t("Take"), i + 1))
                                                        .color(theme.on_surface_variant)
                                                        .size(13.0),
                                                );
                                            }
                                        });
                                    });
                                let resp = ui.interact(row_res.response.rect, row_id, egui::Sense::hover());
                                let h = hover_t(ui, &resp);
                                ui.data_mut(|d| d.insert_temp(row_id.with("hov"), h));
                                if h > 0.001 && h < 0.999 {
                                    ui.ctx().request_repaint();
                                }
                            }

                            ui.add_space(10.0);
                            if m3_outlined_button(ui, theme, t("Cancel")).clicked() {
                                wizard.is_open = false;
                                wizard.controller.send(crate::voice::WizardCmd::Stop);
                            }
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(t("Test your trigger word"))
                                        .size(15.0)
                                        .strong()
                                        .color(theme.on_surface.gamma_multiply(wizard_open_t)),
                                );
                                ui.add_space(8.0);
                                draw_level_meter(ui, theme, wizard.smoothed_level);
                            });

                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(t("Say your trigger word to test if Lapse recognizes it."))
                                    .size(12.5)
                                    .color(theme.on_surface_variant.gamma_multiply(wizard_open_t)),
                            );

                            ui.add_space(10.0);

                            // Animated flashing & fading match result
                            if let Some((matched, dist, thresh, at)) = wizard.last_test {
                                let elapsed = at.elapsed().as_secs_f32();
                                let display_dur = 2.8f32;
                                if elapsed < display_dur {
                                    ui.ctx().request_repaint();
                                    let flash = ease_out((elapsed / 0.12).min(1.0));
                                    let fade = ((display_dur - elapsed) / 1.0).clamp(0.0, 1.0);
                                    let alpha = (flash * fade).clamp(0.0, 1.0);

                                    let (color, icon, text) = if matched {
                                        (theme.success, IconKind::Check, t("Matched!"))
                                    } else {
                                        (theme.error, IconKind::Close, t("Not matched"))
                                    };

                                    let pill_fill = color.gamma_multiply(0.18 * alpha);
                                    let pill_stroke = Stroke::new(1.5_f32, color.gamma_multiply(0.7 * alpha));
                                    let fg = color.gamma_multiply(alpha);

                                    egui::Frame::none()
                                        .fill(pill_fill)
                                        .stroke(pill_stroke)
                                        .rounding(M3Shapes::MEDIUM)
                                        .inner_margin(Margin::symmetric(14.0, 10.0))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                m3_vector_icon(ui, icon, 20.0, fg);
                                                ui.add_space(8.0);
                                                ui.vertical(|ui| {
                                                    ui.label(
                                                        RichText::new(text).color(fg).strong().size(15.0),
                                                    );
                                                    ui.label(
                                                        RichText::new(format!("{:.3} / {:.3}", dist, thresh))
                                                            .color(theme.on_surface_variant.gamma_multiply(alpha))
                                                            .size(11.5),
                                                    );
                                                });
                                            });
                                        });
                                } else {
                                    ui.label(
                                        RichText::new(t("Waiting for trigger word..."))
                                            .size(13.0)
                                            .color(theme.on_surface_variant),
                                    );
                                }
                            } else {
                                ui.label(
                                    RichText::new(t("Waiting for trigger word..."))
                                        .size(13.0)
                                        .color(theme.on_surface_variant),
                                );
                            }

                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                if m3_outlined_button(ui, theme, t("Done")).clicked() {
                                    wizard.is_open = false;
                                    wizard.controller.send(crate::voice::WizardCmd::Stop);
                                }
                                ui.add_space(8.0);
                                if m3_outlined_button(ui, theme, t("Re-record")).clicked() {
                                    wizard.testing = false;
                                    wizard.takes_done = [false; 6];
                                    wizard.current_take = 0;
                                    wizard.error_msg = None;
                                    wizard.last_test = None;
                                    wizard.controller.send(crate::voice::WizardCmd::ResetEnrollment);
                                }
                            });
                        }
                    });
            }

            ui.data_mut(|d| d.insert_temp(wizard_id, wizard.clone()));

            ui.separator();

            voice_row(
                ui,
                theme,
                "voice_sensitivity",
                t("Sensitivity"),
                t("Adjust detection threshold (lower = stricter, higher = easier to trigger)."),
                |ui| {
                    let mut sens_val = config.voice_sensitivity as f64;
                    let opts = crate::gui::components::slider::SliderOpts {
                        log: false,
                        step: 0.05,
                    };
                    ui.horizontal(|ui| {
                        if crate::gui::components::slider::m3_slider(
                            ui,
                            theme,
                            &mut sens_val,
                            0.70..=1.30,
                            170.0,
                            opts,
                        )
                        .changed()
                        {
                            config.voice_sensitivity = (sens_val as f32).clamp(0.70, 1.30);
                            let _ = config.save();
                            reload_daemon_config();
                            wizard.controller.send(crate::voice::WizardCmd::UpdateSensitivity(config.voice_sensitivity));
                        }
                        ui.add_space(8.0);
                        egui::Frame::none()
                            .fill(theme.surface_container_highest)
                            .rounding(M3Shapes::FULL)
                            .inner_margin(Margin::symmetric(12.0, 5.0))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("{:.2}x", config.voice_sensitivity))
                                        .color(theme.primary)
                                        .size(12.0)
                                        .strong(),
                                );
                            });
                    });
                },
            );

            ui.separator();

            voice_row(
                ui,
                theme,
                "voice_beep",
                t("Beep when a clip is saved"),
                t("Play a sound notification when a clip is triggered by your voice."),
                |ui| {
                    if m3_switch(ui, theme, &mut config.voice_beep).changed() {
                        let _ = config.save();
                        reload_daemon_config();
                    }
                },
            );

            ui.separator();

            ui.horizontal(|ui| {
                m3_vector_icon(ui, IconKind::Info, 14.0, theme.on_surface_variant);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(t("Works best with a headset. Pick a word you don't say in normal conversation."))
                        .size(12.0)
                        .color(theme.on_surface_variant),
                );
            });
        },
    );
}


/// Gamepad: save a replay with a button combination.
fn render_gamepad_rows(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    m3_setting_row(ui, theme, t("Gamepad"), t("Save a replay by holding a button combination on your controller."), |ui| {
        m3_switch(ui, theme, &mut config.gamepad_hotkey);
    });
    if !config.gamepad_hotkey {
        return;
    }
    const COMBOS: [(&str, &[u16]); 4] = [
        ("Select + R3", &[314, 318]),
        ("Select + L3", &[314, 317]),
        ("L3 + R3", &[317, 318]),
        ("Select + Start", &[314, 315]),
    ];
    m3_setting_row(ui, theme, t("Buttons"), t("Select is Back / View / Share, R3 is pressing the right stick."), |ui| {
        let current = COMBOS.iter().find(|(_, b)| *b == config.gamepad_buttons.as_slice()).map(|(n, _)| *n).unwrap_or("Custom");
        m3_dropdown(ui, theme, "lapse_gamepad_combo", current, 200.0, |ui| {
                for (name, buttons) in COMBOS {
                    if ui.selectable_label(current == name, name).clicked() {
                        config.gamepad_buttons = buttons.to_vec();
                    }
                }
            });
    });
    // Scanning /proc is cheap, but not every frame.
    let id = egui::Id::new("lapse_gamepads_seen");
    let now = ui.input(|i| i.time);
    let cached: Option<(f64, Vec<String>)> = ui.data(|d| d.get_temp(id));
    let names = match cached {
        Some((at, names)) if now - at < 3.0 => names,
        _ => {
            let names = crate::hotkeys::connected_gamepads();
            ui.data_mut(|d| d.insert_temp(id, (now, names.clone())));
            names
        }
    };
    let text = if names.is_empty() {
        t("No controller with buttons found. Plug it in (or start Steam for Steam Input pads); you need to be in the \"input\" group.").to_string()
    } else {
        format!("{} {}", t("Found:"), names.join(", "))
    };
    ui.label(RichText::new(text).size(12.0).color(theme.on_surface_variant));
}

/// One shortcut: title, description, its key and a Change button.
fn hotkey_row(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
    binding: &mut Option<HotkeyEvent>,
    event: HotkeyEvent,
    title: &str,
    description: &str,
) {
    use crate::config::DOUBLE_TAP;
    use global_hotkey::hotkey::Code;
    let (code, mods) = { let (c, m) = config.hotkey_mut(event); (*c, *m) };
    let label = format_hotkey(code, mods);
    let waiting = *binding == Some(event);
    let double = mods & DOUBLE_TAP != 0;
    let description = if double {
        format!("{} {}", description, t("Press the key twice quickly. If one press of that key does something too, it waits a moment for the second."))
    } else {
        description.to_string()
    };
    m3_setting_row(ui, theme, title, &description, |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let text = if waiting { t("Press any key...") } else { t("Change Key") };
                if m3_outlined_button(ui, theme, text).clicked() {
                    *binding = if waiting { None } else { Some(event) };
                }
                ui.add_space(10.0);
                m3_keycap(ui, theme, &label);
                if code != Code::Unidentified && (config.double_press || double) {
                    ui.add_space(6.0);
                    let chip = ui.add(egui::SelectableLabel::new(double, RichText::new("×2").size(13.0)))
                        .on_hover_text(t("Double press: press the key twice quickly"));
                    if chip.clicked() {
                        crate::gui::views::hotkey_view::bind_hotkey(config, event, code, mods ^ DOUBLE_TAP);
                    }
                }
            });
            if waiting {
                // egui never reports these keys, so they can't be pressed here.
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t("Or pick:")).size(12.0).color(theme.on_surface_variant));
                    for (key, name) in [(Code::Pause, "Pause"), (Code::ScrollLock, "Scroll Lock")] {
                        if ui.small_button(name).clicked() {
                            let m = crate::gui::views::hotkey_view::keep_double(config, event, 0);
                            crate::gui::views::hotkey_view::bind_hotkey(config, event, key, m);
                            *binding = None;
                        }
                    }
                });
            }
        });
    });
}

fn autostart_row(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    let (title, desc) = if cfg!(windows) {
        (
            t("Start Lapse when Windows starts"),
            t("Starts the replay buffer when Windows starts"),
        )
    } else {
        (
            t("Launch on Login"),
            t("Starts the replay buffer when your desktop session starts"),
        )
    };

    m3_setting_row(ui, theme, title, desc, |ui| {
        let mut autostart = config.autostart;
        if m3_switch(ui, theme, &mut autostart).changed() {
            config.autostart = autostart;
            Config::sync_autostart(autostart);
            crate::gui::platform::sync_autostart_windows(autostart);
        }
    });
}

fn render_services_tab(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Gear),
        t("Autostart"),
        if cfg!(windows) {
            Some(t("Run Lapse in the background when Windows starts"))
        } else {
            Some(t("Run Lapse in the background when you log in"))
        },
        |ui| {
            autostart_row(ui, theme, config);
        },
    );
}

fn render_sharing(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    m3_section_card(ui, theme, Some(IconKind::Share), t("Quick sharing"), None, |ui| {
        m3_setting_row(ui, theme, t("Copy every saved clip"), t("Puts each new clip on the clipboard as a file, so Ctrl+V drops it into a Discord chat."), |ui| {
            m3_switch(ui, theme, &mut config.copy_saves);
        });
        m3_setting_row(ui, theme, t("Own uploader"), t("A ShareX custom uploader (.sxcu file) for \"Upload and copy link\". Leave empty to use catbox.moe."), |ui| {
            crate::gui::components::text_field::m3_text_field(
                ui,
                theme,
                &mut config.uploader,
                crate::gui::components::text_field::TextFieldOpts { hint: "~/uploader.sxcu", width: Some(280.0), ..Default::default() },
            );
        });
        let path = config.uploader.trim();
        if !path.is_empty() {
            let msg = match std::fs::read_to_string(crate::upload::uploader_path(path)).map_err(|e| e.to_string()).and_then(|t| crate::upload::parse_sxcu(&t)) {
                Ok(u) => (format!("{} {}", t("Uploads go to"), if u.name.is_empty() { &u.request_url } else { &u.name }), theme.success),
                Err(e) => (e, theme.error),
            };
            ui.label(RichText::new(msg.0).size(12.0).color(msg.1));
        }
    });
}

fn render_streamable(ui: &mut egui::Ui, theme: &MonetTheme) {
    let email_id = egui::Id::new("streamable_email_input");
    let pass_id = egui::Id::new("streamable_pass_input");
    let loaded_id = egui::Id::new("streamable_loaded");
    let status_id = egui::Id::new("streamable_status_msg");

    let is_loaded: bool = ui.data(|d| d.get_temp(loaded_id)).unwrap_or(false);
    let mut email: String = ui.data(|d| d.get_temp(email_id)).unwrap_or_default();
    let mut password: String = ui.data(|d| d.get_temp(pass_id)).unwrap_or_default();
    let mut status: Option<(String, bool)> = ui.data(|d| d.get_temp(status_id));

    if !is_loaded {
        if let Some(creds) = crate::streamable::load_credentials() {
            email = creds.email;
            password = creds.password;
        }
        ui.data_mut(|d| d.insert_temp(loaded_id, true));
    }

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Share),
        t("Streamable"),
        Some(t("Uploads go to your own Streamable account.")),
        |ui| {
            m3_setting_row(ui, theme, t("Email"), t("Streamable account email"), |ui| {
                crate::gui::components::text_field::m3_text_field(
                    ui,
                    theme,
                    &mut email,
                    crate::gui::components::text_field::TextFieldOpts {
                        hint: "user@example.com",
                        width: Some(280.0),
                        ..Default::default()
                    },
                );
            });
            m3_setting_row(ui, theme, t("Password"), t("Streamable account password"), |ui| {
                crate::gui::components::text_field::m3_text_field(
                    ui,
                    theme,
                    &mut password,
                    crate::gui::components::text_field::TextFieldOpts {
                        width: Some(280.0),
                        password: true,
                        ..Default::default()
                    },
                );
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(t("Signed up with Google or Facebook? Streamable only accepts an email and password here. If your account has no password, set one on streamable.com (try \"Forgot password\" on the log-in page with the same email), or use \"Upload in browser\" from the Share menu."))
                    .size(12.0)
                    .color(theme.on_surface_variant),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if crate::gui::components::button::m3_small_button(ui, theme, t("Save")).clicked() {
                    if let Err(e) = crate::streamable::save_credentials(&email, &password) {
                        crate::streamable::clear_check_state();
                        status = Some((e.to_string(), true));
                    } else {
                        status = None;
                        crate::streamable::start_check(&email, &password);
                    }
                }
                if crate::gui::components::button::m3_small_button(ui, theme, t("Check")).clicked() {
                    status = None;
                    crate::streamable::start_check(&email, &password);
                }
                if crate::gui::components::button::m3_small_button_colored(ui, theme, t("Remove"), theme.error).clicked() {
                    let _ = crate::streamable::remove_credentials();
                    email.clear();
                    password.clear();
                    crate::streamable::clear_check_state();
                    status = Some((t("Credentials removed").to_string(), false));
                }
                if let Some(check) = crate::streamable::check_state() {
                    match check {
                        crate::streamable::CheckState::Checking => {
                            ui.label(RichText::new(t("Checking account...")).size(12.0).color(theme.primary));
                            ui.ctx().request_repaint();
                        }
                        crate::streamable::CheckState::Ok => {
                            ui.label(RichText::new(t("Signed in to Streamable")).size(12.0).color(theme.success));
                        }
                        crate::streamable::CheckState::Failed(e) => {
                            ui.label(RichText::new(e).size(12.0).color(theme.error));
                        }
                    }
                } else if let Some((ref msg, is_err)) = status {
                    let color = if is_err { theme.error } else { theme.success };
                    ui.label(RichText::new(msg).size(12.0).color(color));
                }
            });
        },
    );

    ui.data_mut(|d| {
        d.insert_temp(email_id, email);
        d.insert_temp(pass_id, password);
        d.insert_temp(status_id, status);
    });
}

fn render_interface_card(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    m3_section_card(ui, theme, Some(IconKind::Palette), t("Interface"), None, |ui| {
        m3_setting_row(
            ui,
            theme,
            t("New interface (beta)"),
            t("Arrange the clip editor yourself: drag a panel's tab to move it, put panels side by side or stack them as tabs. Turn off to go back to the classic layout."),
            |ui| {
                m3_switch(ui, theme, &mut config.beta_ui);
            },
        );
        if config.beta_ui {
            use crate::config::SidebarSide;
            m3_setting_row(ui, theme, t("Menu position"), t("The edge of the window the menu sits on."), |ui| {
                let options = [
                    (SidebarSide::Left, t("Left")),
                    (SidebarSide::Right, t("Right")),
                    (SidebarSide::Top, t("Top")),
                    (SidebarSide::Bottom, t("Bottom")),
                ];
                crate::gui::components::segmented::segmented(ui, theme, "menu_side", &mut config.sidebar_side, &options, 70.0);
            });
        }
        m3_setting_row(
            ui,
            theme,
            t("Springy animations"),
            t("Selections bounce a little as they slide to a new place."),
            |ui| {
                m3_switch(ui, theme, &mut config.wobbly_motion);
            },
        );
        if config.wobbly_motion {
            m3_setting_row(ui, theme, t("Bounce"), t("How much selections bounce before they settle."), |ui| {
                let mut pct = (config.wobble_amount * 100.0).round() as u32;
                let before = pct;
                ui.horizontal(|ui| {
                    let mut v = pct as f64;
                    let slider = crate::gui::components::slider::SliderOpts { log: false, step: 1.0 };
                    if crate::gui::components::slider::m3_slider(ui, theme, &mut v, 0.0..=100.0, 170.0, slider).changed() {
                        pct = v.round() as u32;
                    }
                    ui.add_space(8.0);
                    let opts = crate::gui::components::number_field::NumberOpts { suffix: "%", speed: 0.5, width: 76.0, ..Default::default() };
                    crate::gui::components::number_field::m3_number_field_u32(ui, theme, "wobble_pct", &mut pct, 0..=100, opts);
                });
                if pct != before {
                    config.wobble_amount = pct as f32 / 100.0;
                }
            })
        }
        m3_setting_row(
            ui,
            theme,
            t("Keep playing after the editor"),
            t("A clip that is playing when you go back keeps playing small, in a corner of Lapse or in its own window."),
            |ui| {
                use crate::config::MiniPlayer;
                let options = [(MiniPlayer::Off, t("Off")), (MiniPlayer::Corner, t("In a corner")), (MiniPlayer::Window, t("In a window"))];
                crate::gui::components::segmented::segmented(ui, theme, "mini_player", &mut config.mini_player, &options, 90.0);
            },
        );
    });
}

fn render_appearance_tab(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    palette_kind: &mut MonetPaletteKind,
    config: &mut Config,
) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Palette),
        t("Material You Monet Aesthetics"),
        Some(t("Harmonious color schemes generated using Material 3 color algorithms")),
        |ui| {
            ui.label(M3Typography::title_medium(
                t("Color Palette Swatches"),
                theme.on_surface,
            ));
            ui.add_space(4.0);
            ui.label(M3Typography::body_medium(
                t("Choose your preferred dynamic Monet accent tone"),
                theme.on_surface_variant,
            ));
            ui.add_space(12.0);

            // As many columns as fit; each card's outer width (inner width + margins +
            // border) stays inside the section, so the right edge keeps its rounding.
            let spacing = 10.0;
            let avail = ui.available_width() - 4.0;
            let columns = (((avail + spacing) / (160.0 + spacing)).floor() as usize).clamp(1, 4);
            let outer_w = (avail - spacing * (columns as f32 - 1.0)) / columns as f32;
            let card_w = (outer_w - 24.0 - 4.0).max(60.0);

            egui::Grid::new("monet_palette_grid")
                .spacing(Vec2::new(spacing, spacing))
                .show(ui, |ui| {
                    for (i, kind) in MonetPaletteKind::ALL.iter().enumerate() {
                        let is_sel = *palette_kind == *kind;
                        let swatch = kind.swatch_color();

                        let (bg, border) = if is_sel {
                            (theme.primary_container, Stroke::new(2.0_f32, theme.primary))
                        } else {
                            (
                                theme.surface_container_high,
                                Stroke::new(1.0_f32, theme.outline_variant),
                            )
                        };

                        let resp = egui::Frame::none()
                            .fill(bg)
                            .stroke(border)
                            .rounding(M3Shapes::MEDIUM)
                            .inner_margin(Margin::symmetric(12.0, 10.0))
                            .show(ui, |ui| {
                                ui.set_width(card_w);
                                ui.horizontal(|ui| {
                                    let (circle_rect, _) = ui.allocate_exact_size(
                                        Vec2::splat(18.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter()
                                        .circle_filled(circle_rect.center(), 9.0, swatch);
                                    ui.painter().circle_stroke(
                                        circle_rect.center(),
                                        9.0,
                                        Stroke::new(1.0_f32, Color32::from_black_alpha(80)),
                                    );
                                    ui.add_space(6.0);
                                    let fg = if is_sel {
                                        theme.on_primary_container
                                    } else {
                                        theme.on_surface
                                    };
                                    ui.label(
                                        RichText::new(kind.display_name())
                                            .size(12.0)
                                            .strong()
                                            .color(fg),
                                    );
                                });
                            });

                        if resp.response.interact(egui::Sense::click()).clicked() {
                            *palette_kind = *kind;
                        }

                        if (i + 1) % columns == 0 {
                            ui.end_row();
                        }
                    }
                });

            ui.add_space(14.0);
            follow_desktop_row(ui, theme, palette_kind, config);
            ui.add_space(10.0);
            custom_color_row(ui, theme, palette_kind, config);
        },
    );
}

/// Two cards: the theme follows the wallpaper, or the desktop's accent color. Both
/// recolor by themselves when the wallpaper or accent changes.
fn follow_desktop_row(ui: &mut egui::Ui, theme: &MonetTheme, palette_kind: &mut MonetPaletteKind, config: &mut Config) {
    use crate::gui::theme::system_color;
    if let Some(picked) = crate::gui::file_pick::take("theme_wallpaper_pick") {
        config.theme_wallpaper = picked.to_string_lossy().into_owned();
        system_color::set_picked(&config.theme_wallpaper);
        *palette_kind = MonetPaletteKind::Wallpaper;
    }
    let cards = [
        (MonetPaletteKind::Wallpaper, system_color::wallpaper(), t("Wallpaper color"), t("Follows the main color of your wallpaper.")),
        (MonetPaletteKind::System, system_color::accent(), t("System accent color"), t("Follows your desktop's accent color (KDE, GNOME, qt6ct, gtk.css, Windows).")),
    ];
    let gap = 10.0;
    let card_w = ((ui.available_width() - 4.0 - gap) / 2.0 - 24.0 - 4.0).max(60.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (kind, color, title, note) in cards {
            let selected = *palette_kind == kind;
            let (bg, border) = if selected {
                (theme.primary_container, Stroke::new(2.0_f32, theme.primary))
            } else {
                (theme.surface_container_high, Stroke::new(1.0_f32, theme.outline_variant))
            };
            let fg = if selected { theme.on_primary_container } else { theme.on_surface };
            let resp = egui::Frame::none()
                .fill(bg)
                .stroke(border)
                .rounding(M3Shapes::MEDIUM)
                .inner_margin(Margin::symmetric(12.0, 10.0))
                .show(ui, |ui| {
                    ui.set_width(card_w);
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                        match color {
                            Some(c) => ui.painter().circle_filled(dot.center(), 9.0, c),
                            None => ui.painter().circle_stroke(dot.center(), 8.0, Stroke::new(1.5_f32, theme.outline)),
                        };
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(title).size(13.0).strong().color(fg));
                            let picked = kind == MonetPaletteKind::Wallpaper && !config.theme_wallpaper.is_empty();
                            let note = if picked {
                                let name = std::path::Path::new(&config.theme_wallpaper).file_name().unwrap_or_default().to_string_lossy().into_owned();
                                format!("{} {}", t("Picture:"), name)
                            } else if color.is_some() {
                                note.to_string()
                            } else {
                                t("Not found on this desktop yet.").to_string()
                            };
                            ui.label(RichText::new(note).size(11.5).color(theme.on_surface_variant));
                            // Where the wallpaper isn't found, a picture can be picked instead.
                            if kind == MonetPaletteKind::Wallpaper && (picked || color.is_none()) {
                                ui.horizontal(|ui| {
                                    if m3_small_button_colored(ui, theme, t("Choose picture…"), theme.primary).clicked() {
                                        crate::gui::file_pick::open(ui.ctx(), "theme_wallpaper_pick", || {
                                            rfd::FileDialog::new()
                                                .set_title(t("Choose your wallpaper"))
                                                .add_filter(t("Images"), &["png", "PNG", "jpg", "JPG", "jpeg", "JPEG", "webp", "WEBP", "bmp", "BMP"])
                                                .pick_file()
                                        });
                                    }
                                    if picked && m3_small_button_colored(ui, theme, t("Find automatically"), theme.primary).clicked() {
                                        config.theme_wallpaper.clear();
                                        system_color::set_picked("");
                                    }
                                });
                            }
                        });
                    });
                });
            if resp.response.interact(egui::Sense::click()).clicked() {
                *palette_kind = kind;
            }
        }
    });
}

/// "Your own color": a color picker and a hex box; the whole theme is grown from it.
/// Changing either switches to the custom theme.
fn custom_color_row(ui: &mut egui::Ui, theme: &MonetTheme, palette_kind: &mut MonetPaletteKind, config: &mut Config) {
    use crate::gui::theme::custom_color::{parse_hex, to_hex};
    let selected = *palette_kind == MonetPaletteKind::Custom;
    let current = parse_hex(&config.theme_custom_color).unwrap_or(MonetPaletteKind::Custom.swatch_color());
    // What is typed stays while it isn't a valid color yet.
    let text_id = egui::Id::new("custom_theme_hex");
    let mut text: String = ui.data(|d| d.get_temp(text_id)).unwrap_or_else(|| to_hex(current));

    let (bg, border) = if selected {
        (theme.primary_container, Stroke::new(2.0_f32, theme.primary))
    } else {
        (theme.surface_container_high, Stroke::new(1.0_f32, theme.outline_variant))
    };
    let resp = egui::Frame::none()
        .fill(bg)
        .stroke(border)
        .rounding(M3Shapes::MEDIUM)
        .inner_margin(Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.0);
            ui.horizontal_wrapped(|ui| {
                let fg = if selected { theme.on_primary_container } else { theme.on_surface };
                ui.vertical(|ui| {
                    ui.label(RichText::new(t("Your own color")).size(13.0).strong().color(fg));
                    ui.label(RichText::new(t("Pick any color or type its hex code; the theme is made from it.")).size(11.5).color(theme.on_surface_variant));
                });
                ui.add_space(12.0);
                let mut color = current;
                let picked = egui::color_picker::color_edit_button_srgba(ui, &mut color, egui::color_picker::Alpha::Opaque).changed();
                ui.add_space(6.0);
                let typed = ui.add(egui::TextEdit::singleline(&mut text).desired_width(90.0).char_limit(7).font(egui::TextStyle::Monospace));
                let valid = parse_hex(&text);
                if valid.is_none() {
                    ui.label(RichText::new(t("e.g. #8B5CF6")).size(11.5).color(theme.error));
                }
                if !selected && m3_small_button_colored(ui, theme, t("Use"), theme.primary).clicked() {
                    *palette_kind = MonetPaletteKind::Custom;
                }
                if picked {
                    config.theme_custom_color = to_hex(color);
                    text = to_hex(color);
                    *palette_kind = MonetPaletteKind::Custom;
                } else if typed.changed() {
                    if let Some(c) = valid {
                        config.theme_custom_color = to_hex(c);
                        *palette_kind = MonetPaletteKind::Custom;
                    }
                } else if !typed.has_focus() && valid.map(to_hex).as_deref() != Some(config.theme_custom_color.as_str()) {
                    // Left half-typed: show the color in use again.
                    text = to_hex(current);
                }
            });
        });
    if !selected && resp.response.interact(egui::Sense::click()).clicked() {
        *palette_kind = MonetPaletteKind::Custom;
    }
    ui.data_mut(|d| d.insert_temp(text_id, text));
}


fn render_updates_tab(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Update),
        t("Software Updates & Maintenance"),
        Some(t("GitHub release tracking and automatic version check")),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                t("Check for Updates"),
                t("Periodically check GitHub releases for new features and bugfixes"),
                |ui| {
                    m3_switch(ui, theme, &mut config.check_updates);
                },
            );

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                "Current Release",
                &format!("Installed build: v{}", env!("CARGO_PKG_VERSION")),
                |ui| {
                    ui.horizontal(|ui| {
                        if m3_outlined_button(ui, theme, t("Check Now")).clicked() {
                            check_for_updates();
                        }

                        ui.add_space(8.0);

                        let st_opt = get_update_state().lock().ok().map(|g| (*g).clone());
                        if let Some(st) = st_opt {
                            match st {
                                UpdateStatus::Idle => {
                                    ui.label(RichText::new(t("Idle")).size(12.0).color(theme.outline));
                                }
                                UpdateStatus::Checking => {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new(t("Checking..."))
                                            .size(12.0)
                                            .color(theme.primary),
                                    );
                                }
                                UpdateStatus::UpToDate => {
                                    m3_badge(ui, theme, t("Up to date"), Some(theme.success));
                                }
                                UpdateStatus::Available { version, url } => {
                                    m3_badge(
                                        ui,
                                        theme,
                                        &format!("v{} Available", version),
                                        Some(theme.error),
                                    );
                                    if ui
                                        .button(
                                            RichText::new(t("Download"))
                                                .size(11.0)
                                                .color(theme.primary),
                                        )
                                        .clicked()
                                    {
                                        let _ = open::that(url);
                                    }
                                }
                                UpdateStatus::Error(e) => {
                                    ui.label(
                                        RichText::new(e.as_str()).size(11.0).color(theme.outline),
                                    );
                                }
                            }
                        }
                    });
                },
            );
        },
    );
}


fn restart_prompt_id() -> egui::Id {
    egui::Id::new("lapse_restart_prompt")
}

/// Saves `config` and has the daemon apply it, unless that would restart a running
/// recorder and so empty the replay buffer: then it asks first (`render_restart_prompt`)
/// and returns false.
pub fn apply_settings(ctx: &egui::Context, config: &Config, running: bool, on_command: &impl Fn(ipc::Command)) -> bool {
    if ctx.data(|d| d.get_temp::<Config>(restart_prompt_id()).is_some()) {
        return false;
    }
    let saved = Config::load().unwrap_or_default();
    if running && crate::recorder::restarts_buffer(&saved, config) {
        ctx.data_mut(|d| d.insert_temp(restart_prompt_id(), saved));
        return false;
    }
    let _ = config.save();
    Config::sync_autostart(config.autostart);
    crate::gui::platform::sync_autostart_windows(config.autostart);
    on_command(ipc::Command::ReloadConfig);
    true
}

/// "Restart the replay buffer?" for a change `apply_settings` held back. Applying saves
/// and restarts; keeping the old setting puts the saved config back.
pub fn render_restart_prompt(ctx: &egui::Context, theme: &MonetTheme, config: &mut Config, on_command: &impl Fn(ipc::Command)) {
    let Some(saved) = ctx.data(|d| d.get_temp::<Config>(restart_prompt_id())) else { return };
    let screen = ctx.screen_rect();
    let mut answer = None;

    egui::Area::new(restart_prompt_id().with("scrim"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter().rect_filled(r, 0.0, egui::Color32::from_black_alpha(150));
        });

    let width = 420.0_f32.min(screen.width() - 32.0);
    egui::Area::new(restart_prompt_id().with("dialog"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(screen.center().x - width / 2.0, screen.center().y - 110.0))
        .show(ctx, |ui| {
            egui::Frame::none()
                .fill(theme.surface_container_high)
                .stroke(Stroke::new(1.0_f32, theme.outline_variant))
                .rounding(M3Shapes::LARGE)
                .inner_margin(Margin::same(20.0))
                .show(ui, |ui| {
                    ui.set_width(width - 40.0);
                    ui.horizontal(|ui| {
                        m3_vector_icon(ui, IconKind::Warning, 18.0, theme.primary);
                        ui.add_space(6.0);
                        ui.label(RichText::new(t("Restart the replay buffer?")).size(17.0).strong().color(theme.on_surface));
                    });
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(t("This change takes effect when recording restarts, so the replay buffer starts empty again. Save a clip first if you need what it holds now."))
                            .size(13.0)
                            .color(theme.on_surface_variant),
                    );
                    ui.add_space(16.0);
                    // A fixed-height row: a bare right-to-left layout here fills the whole
                    // screen height and the dialog grows to match.
                    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 36.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if m3_filled_button_sized(ui, theme, t("Restart and apply"), Vec2::new(170.0, 36.0)).clicked() {
                            answer = Some(true);
                        }
                        ui.add_space(8.0);
                        if m3_outlined_button(ui, theme, t("Keep the old setting")).clicked() {
                            answer = Some(false);
                        }
                    });
                });
        });

    match answer {
        Some(true) => {
            ctx.data_mut(|d| d.remove::<Config>(restart_prompt_id()));
            let _ = config.save();
            Config::sync_autostart(config.autostart);
            crate::gui::platform::sync_autostart_windows(config.autostart);
            on_command(ipc::Command::ReloadConfig);
        }
        Some(false) => {
            ctx.data_mut(|d| d.remove::<Config>(restart_prompt_id()));
            *config = saved;
        }
        None => {}
    }
}

/// Tells the daemon to re-read the config without blocking the frame (it may take
/// a moment to restart the voice listener).
fn reload_daemon_config() {
    std::thread::spawn(|| {
        let _ = crate::ipc::send(crate::ipc::Command::ReloadConfig);
    });
}

fn render_advanced_tab(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
    hardware: SettingsHardwareContext<'_>,
) {
    if !cfg!(windows) {
        crate::gui::views::dual_gpu_view::render_advanced(
            ui,
            theme,
            config,
            hardware.available_gpus,
            hardware.status,
        );
        ui.add_space(14.0);
    }

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Play),
        t("Trimmer Video Preview"),
        Some(t("Hardware-accelerated video playback in the trimmer")),
        |ui| {
            let mpv_avail = crate::gui::views::trimmer::mpv::mpv_available();
            let status_desc = if mpv_avail {
                t("mpv found: 4K preview on the GPU").to_string()
            } else if cfg!(windows) {
                let dir = crate::gui::views::trimmer::mpv::mpv_plugin_dir();
                format!("{} {}", t("Put libmpv-2.dll in"), dir.display())
            } else {
                t("Install mpv with your package manager").to_string()
            };

            m3_setting_row(
                ui,
                theme,
                t("GPU preview (mpv)"),
                &status_desc,
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    m3_switch(ui, theme, &mut config.mpv_preview);
                    if !mpv_avail && cfg!(windows) {
                        if crate::gui::components::button::m3_small_button(ui, theme, t("Open folder")).clicked() {
                            let dir = crate::gui::views::trimmer::mpv::mpv_plugin_dir();
                            let _ = std::fs::create_dir_all(&dir);
                            let _ = open::that(&dir);
                        }
                    }
                },
            );
        },
    );
    ui.add_space(14.0);

    if !cfg!(windows) {
        m3_section_card(
            ui,
            theme,
            Some(IconKind::Keyboard),
            t("System Integration"),
            None,
            |ui| {
                capture::render_hotkey_backend(ui, theme, config);
            },
        );
        ui.add_space(14.0);
    }

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Chip),
        t("Replay Buffer Internals"),
        None,
        |ui| {
            m3_setting_row(
                ui,
                theme,
                t("Replay buffer storage"),
                t("RAM is fastest. Disk saves memory for long or 4K buffers."),
                |ui| {
                    let options = [("ram".to_string(), t("RAM")), ("disk".to_string(), t("Disk"))];
                    crate::gui::components::segmented::segmented(ui, theme, "replay_storage_advanced", &mut config.replay_storage, &options, 80.0);
                },
            );
            if config.replay_storage == "ram" {
                ui.separator();
                m3_setting_row(
                    ui,
                    theme,
                    t("Protect against low memory"),
                    t("When free memory gets low during a game, the RAM buffer moves to disk instead of risking a crash."),
                    |ui| {
                        m3_switch(ui, theme, &mut config.low_memory_guard);
                    },
                );
            }
            ui.separator();
            m3_setting_row(
                ui,
                theme,
                t("Clear the buffer after saving"),
                t("Off: two saves close together share footage, nothing is lost. On: each clip only has what happened since the last save."),
                |ui| {
                    m3_switch(ui, theme, &mut config.restart_replay_on_save);
                },
            );
        },
    );
    ui.add_space(14.0);

    capture::render_share_privacy(ui, theme, config);
    ui.add_space(14.0);

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Info),
        t("Diagnostics & Logs"),
        Some(t("Log files for troubleshooting and error reporting")),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                t("Daemon Log"),
                &crate::report::show_path(&crate::daemon::log_path()),
                |ui| {
                    if crate::gui::components::button::m3_outlined_button(ui, theme, t("Open Log")).clicked() {
                        let _ = open::that(crate::daemon::log_path());
                    }
                },
            );
            ui.separator();
            m3_setting_row(
                ui,
                theme,
                t("Recorder Log"),
                &crate::report::show_path(&crate::recorder::log_path()),
                |ui| {
                    if crate::gui::components::button::m3_outlined_button(ui, theme, t("Open Log")).clicked() {
                        let _ = open::that(crate::recorder::log_path());
                    }
                },
            );
            ui.separator();
            let gui_log_path = crate::daemon::log_path().with_file_name("gui.log");
            m3_setting_row(
                ui,
                theme,
                t("Window Log"),
                &crate::report::show_path(&gui_log_path),
                |ui| {
                    if crate::gui::components::button::m3_outlined_button(ui, theme, t("Open Log")).clicked() {
                        let _ = open::that(&gui_log_path);
                    }
                },
            );
            ui.separator();
            let error_id = ui.id().with("report_error");
            m3_setting_row(
                ui,
                theme,
                t("Error report"),
                t("Writes lapse-report.txt with your system details and recent logs (user name removed) and opens a GitHub issue to attach it to."),
                |ui| {
                    if m3_small_button_colored(ui, theme, t("Report a bug"), theme.primary).clicked() {
                        match crate::report::open_bug_report() {
                            Ok(_) => {
                                ui.data_mut(|d| d.remove::<String>(error_id));
                            }
                            Err(e) => {
                                ui.data_mut(|d| d.insert_temp(error_id, e.to_string()));
                            }
                        }
                    }
                },
            );
            if let Some(err) = ui.data(|d| d.get_temp::<String>(error_id)) {
                ui.label(RichText::new(&err).size(12.0).color(theme.error));
                ui.add_space(4.0);
            }
        },
    );
}
