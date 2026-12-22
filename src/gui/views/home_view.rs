use eframe::egui::{self, Align2, FontId, Margin, Rect, RichText, Stroke, Vec2};
use crate::gui::components::button::{m3_small_button, m3_small_button_colored};
use crate::gui::components::confirm::request_delete;
use crate::gui::components::logo::draw_lapse_logo_flipped;
use crate::gui::components::rewind_egg::{paint_rewind, REWIND_SECS};
use crate::gui::components::thumb::clip_thumbnail;
use crate::gui::i18n::t;
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::gui::components::button::{m3_danger_button_sized, m3_filled_button_sized, m3_outlined_button};
use crate::gui::components::card::{m3_card, m3_game_capsule};
use crate::gui::components::chip::m3_badge;
use crate::gui::components::icon::{draw_vector_icon, m3_vector_icon, IconKind};
use crate::gui::state::NavigationTab;
use crate::gui::theme::{M3Shapes, MonetTheme};
use crate::gui::views::hotkey_view::format_hotkey;
use crate::gui::views::library_view::{refresh_clips, ClipMetadata};
use crate::gui::views::player_view::PlayerState;
use crate::hardware::gpu::GpuDevice;
use crate::gui::components::motion::{ease_out, hover_t, lerp_color, live_pill, FAST};
use crate::ipc;
use crate::update::{get_update_state, UpdateStatus};

/// Everything the home page sections need.
pub struct Home<'a> {
    pub config: &'a mut Config,
    pub clips: &'a mut Vec<ClipMetadata>,
    pub active_tab: &'a mut NavigationTab,
    pub selected_game_filter: &'a mut Option<String>,
    pub mic_enabled: &'a mut bool,
    pub desktop_audio_enabled: &'a mut bool,
    pub player_state: &'a mut Option<PlayerState>,
    pub status: Option<&'a ipc::StatusResponse>,
    pub gpus: &'a [GpuDevice],
    pub theme: &'a MonetTheme,
    pub on_command: &'a dyn Fn(ipc::Command),
    /// Rows of recent clips; 0 = as many as the classic page shows.
    pub recent_rows: usize,
}

#[allow(clippy::too_many_arguments)]
pub fn render_home(
    config: &mut Config,
    clips: &mut Vec<ClipMetadata>,
    last_refresh: &mut Instant,
    active_tab: &mut NavigationTab,
    selected_game_filter: &mut Option<String>,
    mic_enabled: &mut bool,
    desktop_audio_enabled: &mut bool,
    player_state: &mut Option<PlayerState>,
    status: Option<&ipc::StatusResponse>,
    gpus: &[GpuDevice],
    theme: &MonetTheme,
    ui: &mut egui::Ui,
    on_command: impl Fn(ipc::Command),
) {
    refresh_clips(clips, last_refresh, &config.save_path);
    let beta = config.beta_ui;
    let mut h = Home {
        config,
        clips,
        active_tab,
        selected_game_filter,
        mic_enabled,
        desktop_audio_enabled,
        player_state,
        status,
        gpus,
        theme,
        on_command: &on_command,
        recent_rows: if beta { 2 } else { 0 },
    };
    if beta {
        super::home_cards::show(ui, &mut h);
        return;
    }
    let scrolled = egui::ScrollArea::vertical()
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            let top = ui.cursor().top();
            status_section(ui, &mut h);
            ui.add_space(14.0);
            controls_section(ui, &mut h);
            ui.add_space(20.0);
            if summary_section(ui, &mut h) {
                ui.add_space(20.0);
            }
            recent_section(ui, &mut h);
            ui.add_space(20.0);
            games_section(ui, &mut h);
            ui.add_space(20.0);
            ui.cursor().top() - top
        });
    remember_spare_height(ui, &scrolled);
}

const SPARE_ID: &str = "home_spare_height";

/// How much of the home page is left empty below everything (negative when it scrolls),
/// so Recent Clips can grow into it on the next frame. The scroll area's content is the
/// height the page used.
pub(super) fn remember_spare_height(ui: &egui::Ui, scrolled: &egui::scroll_area::ScrollAreaOutput<f32>) {
    let spare = scrolled.inner_rect.height() - scrolled.inner;
    ui.data_mut(|d| d.insert_temp(egui::Id::new(SPARE_ID), spare));
}

/// Rows of recent clips: `base`, plus as many as fill the empty space under the page.
fn fill_rows(ui: &egui::Ui, base: usize, columns: usize, clip_count: usize) -> usize {
    let extra_id = egui::Id::new("home_recent_extra_rows");
    let row_h: f32 = ui.data(|d| d.get_temp(egui::Id::new("home_recent_row_h"))).unwrap_or(0.0);
    let spare: f32 = ui.data(|d| d.get_temp(egui::Id::new(SPARE_ID))).unwrap_or(0.0);
    let mut extra: usize = ui.data(|d| d.get_temp(extra_id)).unwrap_or(0);
    if row_h > 1.0 {
        if spare >= row_h {
            extra += (spare / row_h).floor() as usize;
        } else if spare < 0.0 {
            extra = extra.saturating_sub((-spare / row_h).ceil() as usize);
        }
    }
    // No more rows than there are clips for.
    let all_rows = clip_count.div_ceil(columns.max(1));
    extra = extra.min(all_rows.saturating_sub(base));
    ui.data_mut(|d| d.insert_temp(extra_id, extra));
    base + extra
}

pub(super) fn status_section(ui: &mut egui::Ui, h: &mut Home<'_>) {
    update_banner(ui, h);
    status_hero(ui, h);
    problems_section(ui, h);
}

/// A new release, if there is one.
pub(super) fn update_banner(ui: &mut egui::Ui, h: &mut Home<'_>) {
    let theme = h.theme;
    let update_banner = {
        get_update_state().lock().ok().and_then(|g| match &*g {
            UpdateStatus::Available { version, url } => Some((version.clone(), url.clone())),
            _ => None,
        })
    };
    let update_banner = update_banner.filter(|(version, _)| *version != h.config.skipped_update);
    if let Some((version, url)) = update_banner {
        egui::Frame::none()
            .fill(theme.primary_container)
            .rounding(M3Shapes::MEDIUM)
            .inner_margin(Margin::symmetric(16.0, 10.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    m3_vector_icon(ui, IconKind::Update, 15.0, theme.on_primary_container);
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("{} ({})", t("A new version of Lapse is available"), version)).size(13.0).strong().color(theme.on_primary_container));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if m3_small_button_colored(ui, theme, t("View Release ->"), theme.primary).clicked() {
                            let _ = open::that(url);
                        }
                        if m3_small_button_colored(ui, theme, t("Skip this version"), theme.on_primary_container).clicked() {
                            h.config.skipped_update = version.clone();
                            let _ = h.config.save();
                        }
                    });
                });
            });
        ui.add_space(10.0);
    }

}

pub(super) fn status_hero(ui: &mut egui::Ui, h: &mut Home<'_>) {
    let theme = h.theme;
    let status = h.status;
    let on_command = h.on_command;
    let config = &mut *h.config;
    let is_recording = status.map(|s| s.recording).unwrap_or(false);
    let is_continuous = status.map(|s| s.mode == "Continuous").unwrap_or(false);
    let hotkey_str = format_hotkey(config.hotkey_replay, config.hotkey_replay_mod);
    let mut rewind_t = None;
    egui::Frame::none()
        .fill(theme.surface_container)
        .stroke(Stroke::new(1.0_f32, theme.outline_variant))
        .rounding(M3Shapes::LARGE)
        .inner_margin(Margin::same(20.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (logo_slot, _) = ui.allocate_exact_size(Vec2::splat(56.0), egui::Sense::hover());
                ui.add_space(16.0);
                let title_block = ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(t("Gameplay Replay Studio")).size(24.0).strong().color(theme.on_surface));
                        ui.add_space(8.0);
                        let waiting = status.map(|s| s.waiting_for_game).unwrap_or(false);
                        if is_continuous {
                            live_pill(ui, theme, t("RECORDING"), theme.error, true);
                        } else if is_recording {
                            live_pill(ui, theme, t("REPLAY BUFFER LIVE"), theme.success, true);
                        } else if waiting {
                            live_pill(ui, theme, t("WAITING FOR GAME"), theme.outline, false);
                        } else {
                            live_pill(ui, theme, t("STANDBY"), theme.outline, false);
                        }
                        if let Some(game) = status.and_then(|s| s.game.as_ref()) {
                            ui.add_space(4.0);
                            live_pill(ui, theme, game, theme.primary, false);
                        }
                    });

                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "{} {} {}: {}",
                            t("Save the last"),
                            config.replay_seconds,
                            t("seconds with"),
                            hotkey_str
                        ))
                        .size(13.0)
                        .color(theme.on_surface_variant),
                    );

                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        if is_continuous {
                            // A full recording has no replay to save: the one button stops it
                            // (and the replay buffer comes back if it was on before).
                            if m3_danger_button_sized(ui, theme, t("Stop Recording"), Vec2::new(190.0, 38.0)).clicked() {
                                on_command(ipc::Command::Stop);
                            }
                        } else if is_recording {
                            if m3_filled_button_sized(ui, theme, t("Save Instant Replay"), Vec2::new(190.0, 38.0)).clicked() {
                                on_command(ipc::Command::SaveReplay);
                            }
                            ui.add_space(8.0);
                            if m3_outlined_button(ui, theme, t("Stop Replay Buffer")).clicked() {
                                on_command(ipc::Command::Stop);
                            }
                        } else if m3_filled_button_sized(ui, theme, t("Start Replay Buffer"), Vec2::new(190.0, 38.0)).clicked() {
                            on_command(ipc::Command::StartReplay);
                        }
                    });
                });
                let rect = Rect::from_center_size(
                    egui::pos2(logo_slot.center().x, title_block.response.rect.center().y),
                    Vec2::splat(56.0),
                );
                let (flip, elapsed) = logo_flip_egg(ui, rect);
                rewind_t = elapsed;
                draw_lapse_logo_flipped(ui.painter(), rect, theme.surface_container_highest, theme.on_surface, flip);
            });
        });

    if let Some((t, seed)) = rewind_t {
        paint_rewind(ui.ctx(), theme, t, seed);
    }

}

/// Recorder errors and warnings, a failed hotkey, the dual GPU strip.
pub(super) fn problems_section(ui: &mut egui::Ui, h: &mut Home<'_>) {
    let theme = h.theme;
    let status = h.status;
    let gpus = h.gpus;
    let config = &mut *h.config;
    if let Some(st) = status {
        if let Some(err) = &st.last_error {
            ui.add_space(10.0);
            notice_banner(ui, theme, theme.error, IconKind::Warning, &format!("{}: {}", t("Recorder problem"), err), true);
        }
        for w in &st.warnings {
            ui.add_space(8.0);
            notice_banner(ui, theme, egui::Color32::from_rgb(240, 180, 60), IconKind::Warning, w, false);
        }
    }

    if let Some(err) = crate::hotkeys::last_hotkey_error() {
        ui.add_space(8.0);
        notice_banner(ui, theme, egui::Color32::from_rgb(240, 180, 60), IconKind::Warning, &err, false);
    }

    // Empty while the cards are still being looked up, right after the window opens.
    if !cfg!(windows) && config.dual_gpu && !gpus.is_empty() {
        ui.add_space(10.0);
        render_dual_gpu_strip(ui, theme, config, gpus, status);
    }

}

pub(super) fn controls_section(ui: &mut egui::Ui, h: &mut Home<'_>) {
    let theme = h.theme;
    let status = h.status;
    let on_command = h.on_command;
    let config = &mut *h.config;
    let mic_enabled = &mut *h.mic_enabled;
    let desktop_audio_enabled = &mut *h.desktop_audio_enabled;
    let is_continuous = status.map(|s| s.mode == "Continuous").unwrap_or(false);
    let is_replay = status.map(|s| s.mode == "Replay").unwrap_or(false);
    let available_w = ui.available_width();
    let card_spacing = 10.0;
    // Four in a row when they fit, fewer in a narrow panel. Each card gets a fixed slot
    // (a wrapping row decided by fractions of a pixel, so the last card kept jumping
    // down and back up as the scrollbar came and went), and the number per row only
    // goes up again once there is clearly room, for the same reason.
    let fits = |w: f32| ((w + card_spacing) / (150.0 + card_spacing)).floor().clamp(1.0, 4.0);
    let per_row_id = egui::Id::new("home_controls_per_row");
    let before: f32 = ui.data(|d| d.get_temp(per_row_id)).unwrap_or(4.0);
    let per_row = if fits(available_w) > before { fits(available_w - 24.0).max(before) } else { fits(available_w) };
    ui.data_mut(|d| d.insert_temp(per_row_id, per_row));
    let card_width = ((available_w - card_spacing * (per_row - 1.0)) / per_row).floor();
    let rows = (4.0 / per_row).ceil();
    let card_h = 68.0;
    let (block, _) = ui.allocate_exact_size(Vec2::new(available_w, rows * card_h + (rows - 1.0) * card_spacing), egui::Sense::hover());
    let mut next = 0usize;
    let mut slot = |ui: &mut egui::Ui| {
        let (col, row) = ((next as f32) % per_row, ((next as f32) / per_row).floor());
        next += 1;
        let min = block.min + Vec2::new(col * (card_width + card_spacing), row * (card_h + card_spacing));
        ui.child_ui(egui::Rect::from_min_size(min, Vec2::new(card_width, card_h)), egui::Layout::left_to_right(egui::Align::Min))
    };

    let mut toggle_mic = false;
    let mut toggle_desktop = false;
    {

        let (rep_st, rep_active) = if is_replay { (t("BUFFER ACTIVE"), true) } else { (t("OFF"), false) };
        render_expressive_stat_card(
            &mut slot(ui),
            theme,
            IconKind::Timer,
            t("Replay Buffer"),
            rep_st,
            rep_active,
            card_width,
            || {
                if is_replay {
                    on_command(ipc::Command::Stop);
                } else {
                    on_command(ipc::Command::StartReplay);
                }
            },
        );

        let (rec_st, rec_active) = if is_continuous { (t("RECORDING"), true) } else { (t("READY"), false) };
        render_expressive_stat_card(
            &mut slot(ui),
            theme,
            IconKind::RecordDot,
            t("Continuous Rec"),
            rec_st,
            rec_active,
            card_width,
            || {
                if is_continuous {
                    on_command(ipc::Command::Stop);
                } else {
                    on_command(ipc::Command::StartRecording);
                }
            },
        );

        let (mic_st, mic_active) = if *mic_enabled { (t("ACTIVE"), true) } else { (t("MUTED"), false) };
        render_expressive_stat_card(
            &mut slot(ui),
            theme,
            IconKind::Mic,
            t("Microphone"),
            mic_st,
            mic_active,
            card_width,
            || {
                toggle_mic = true;
            },
        );

        let (aud_st, aud_active) = if *desktop_audio_enabled { (t("ACTIVE"), true) } else { (t("MUTED"), false) };
        render_expressive_stat_card(
            &mut slot(ui),
            theme,
            IconKind::Audio,
            t("Desktop Audio"),
            aud_st,
            aud_active,
            card_width,
            || {
                toggle_desktop = true;
            },
        );
    }

    if toggle_mic {
        *mic_enabled = !*mic_enabled;
        toggle_audio_source(ui, config, true, *mic_enabled, &on_command);
    }
    if toggle_desktop {
        *desktop_audio_enabled = !*desktop_audio_enabled;
        toggle_audio_source(ui, config, false, *desktop_audio_enabled, &on_command);
    }

}

/// The weekly summary card; false when there is nothing to sum up.
pub(super) fn summary_section(ui: &mut egui::Ui, h: &mut Home<'_>) -> bool {
    crate::gui::views::week_summary::render(ui, h.theme, h.clips)
}

pub(super) fn recent_section(ui: &mut egui::Ui, h: &mut Home<'_>) {
    let theme = h.theme;
    let config = &mut *h.config;
    let clips = &mut *h.clips;
    let active_tab = &mut *h.active_tab;
    let player_state = &mut *h.player_state;
    let hotkey_str = format_hotkey(config.hotkey_replay, config.hotkey_replay_mod);
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("Recent Clips")).size(18.0).strong().color(theme.on_surface));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if m3_small_button_colored(ui, theme, t("View Library ->"), theme.primary).clicked() {
                *active_tab = NavigationTab::Library;
            }
        });
    });

    ui.add_space(10.0);

    // As many columns as fit at about 256 px, then stretched to use the full width,
    // so a narrow or odd-sized panel has no empty strip on the right.
    let grid_spacing = 14.0_f32;
    let avail_w = ui.available_width();
    let columns = ((avail_w + grid_spacing) / (256.0 + grid_spacing)).floor().max(1.0) as usize;
    // A couple of pixels are kept back per card: the frame's border and rounding to
    // whole pixels make each one a little wider than asked, and seven of them used to
    // spill over the card's edge into the next one.
    let card_outer_width = ((avail_w - grid_spacing * (columns as f32 - 1.0)) / columns as f32 - 3.0).clamp(160.0_f32.min(avail_w), 560.0);
    let base_rows = if h.recent_rows > 0 { h.recent_rows } else { 2.max(6usize.div_ceil(columns)) };
    let max_recent = columns * fill_rows(ui, base_rows, columns, clips.len());

    let recent_clips: Vec<_> = clips.iter().take(max_recent).cloned().collect();
    if recent_clips.is_empty() {
        m3_card(ui, theme, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(28.0);
                ui.label(RichText::new(t("No gameplay clips recorded yet.")).size(15.0).color(theme.on_surface_variant));
                ui.add_space(6.0);
                ui.label(RichText::new(format!("{} {} {}", t("Press"), hotkey_str, t("while playing to save your first clip!"))).size(13.0).color(theme.outline));
                ui.add_space(28.0);
            });
        });
    } else {
        let inner_w = card_outer_width - 20.0;
        let aspect_height = inner_w * 0.5625;

        let shown_rows = recent_clips.len().div_ceil(columns).max(1);
        let grid = egui::Grid::new("home_recent_grid_v3")
            .spacing(Vec2::new(grid_spacing, grid_spacing))
            .min_col_width(card_outer_width)
            .max_col_width(card_outer_width)
            .show(ui, |ui| {
                for (i, clip) in recent_clips.iter().enumerate() {
                    if i > 0 && i % columns == 0 {
                        ui.end_row();
                    }

                    ui.allocate_ui(Vec2::new(card_outer_width, aspect_height + 120.0), |ui| {
                        egui::Frame::none()
                            .fill(theme.surface_container_low)
                            .stroke(Stroke::new(1.0_f32, theme.outline_variant))
                            .rounding(M3Shapes::LARGE)
                            .inner_margin(Margin::same(10.0))
                            .show(ui, |ui| {
                                ui.set_width(inner_w);
                                ui.vertical(|ui| {
                                    if clip_thumbnail(ui, theme, clip, Vec2::new(inner_w, aspect_height), &config.save_path) {
                                        *player_state = PlayerState::new(clip.path.clone());
                                    }

                                    ui.add_space(8.0);
                                    super::clip_card::clip_title(ui, theme, clip, &config.save_path);

                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        m3_badge(ui, theme, &clip.game_tag, Some(theme.primary_container));
                                        ui.add_space(4.0);
                                        ui.label(RichText::new(format!("{:.1} MB", clip.size_mb)).size(11.0).color(theme.on_surface_variant));
                                    });

                                    ui.add_space(8.0);
                                    super::clip_card::clip_card_actions(ui, theme, clip);
                                });
                            });
                    });
                }
            });
        // One row with the gap under it, for filling empty space.
        let row_h = (grid.response.rect.height() + grid_spacing) / shown_rows as f32;
        ui.data_mut(|d| d.insert_temp(egui::Id::new("home_recent_row_h"), row_h));
    }

}

pub(super) fn games_section(ui: &mut egui::Ui, h: &mut Home<'_>) {
    let theme = h.theme;
    let clips = &mut *h.clips;
    let active_tab = &mut *h.active_tab;
    let selected_game_filter = &mut *h.selected_game_filter;
    let mut game_list: Vec<String> = clips.iter().map(|c| c.game_tag.clone()).collect();
    game_list.sort();
    game_list.dedup();
    crate::gui::playlist_order::apply(&mut game_list, |g| g);

    if !game_list.is_empty() {
        ui.label(RichText::new(t("Game Playlists")).size(16.0).strong().color(theme.on_surface));
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
            for game in &game_list {
                let count = clips.iter().filter(|c| c.game_tag == *game).count();
                if m3_game_capsule(ui, theme, IconKind::Gamepad, game, count, false, None).clicked() {
                    *selected_game_filter = Some(game.clone());
                    *active_tab = NavigationTab::Library;
                }
            }
        });
    }

}

/// 5 rapid clicks on the home logo flip the hourglass to "rewind" while the full-window
/// rewind plays. Returns the logo's flip, and the seconds since the egg started with a
/// seed that differs for each run.
pub(crate) fn logo_flip_egg(ui: &egui::Ui, rect: Rect) -> (f32, Option<(f32, u64)>) {
    const FLIP_SECS: f64 = 0.8;
    const HOLD_SECS: f64 = REWIND_SECS as f64 - FLIP_SECS;
    const TOTAL_SECS: f64 = FLIP_SECS + HOLD_SECS + FLIP_SECS;

    // Fixed ids: the classic and the new home page share the egg.
    let resp = ui.interact(rect, egui::Id::new("logo_egg"), egui::Sense::click());
    let clicks_id = egui::Id::new("logo_egg_clicks");
    let anim_id = egui::Id::new("logo_egg_start");
    let now = ui.ctx().input(|i| i.time);

    let mut anim_start = ui.data(|d| d.get_temp::<Option<f64>>(anim_id)).flatten();
    if anim_start.is_none() && resp.clicked() {
        let (mut count, last) = ui.data(|d| d.get_temp::<(u8, f64)>(clicks_id)).unwrap_or((0, -10.0));
        if now - last > 1.5 {
            count = 0;
        }
        count += 1;
        if count >= 5 {
            anim_start = Some(now);
            if !cfg!(test) {
                crate::sound::play_rewind();
            }
            ui.data_mut(|d| {
                d.insert_temp(anim_id, anim_start);
                d.insert_temp(clicks_id, (0u8, now));
            });
        } else {
            ui.data_mut(|d| d.insert_temp(clicks_id, (count, now)));
        }
    }

    let Some(start) = anim_start else {
        return (1.0, None);
    };
    let elapsed = (now - start).max(0.0);
    let seed = (start * 1000.0) as u64;
    if elapsed < FLIP_SECS {
        ui.ctx().request_repaint();
        ((std::f32::consts::PI * (elapsed / FLIP_SECS) as f32).cos(), Some((elapsed as f32, seed)))
    } else if elapsed < FLIP_SECS + HOLD_SECS {
        ui.ctx().request_repaint();
        (-1.0, Some((elapsed as f32, seed)))
    } else if elapsed < TOTAL_SECS {
        ui.ctx().request_repaint();
        let t = ((elapsed - FLIP_SECS - HOLD_SECS) / FLIP_SECS) as f32;
        (-(std::f32::consts::PI * t).cos(), Some((elapsed as f32, seed)))
    } else {
        ui.data_mut(|d| d.insert_temp(anim_id, Option::<f64>::None));
        (1.0, None)
    }
}

/// Mutes/unmutes the microphone or desktop audio by editing the recorder's audio sources.
/// The previous device is remembered so unmuting restores it.
fn toggle_audio_source(
    ui: &egui::Ui,
    config: &mut Config,
    is_mic: bool,
    enable: bool,
    on_command: &impl Fn(ipc::Command),
) {
    let mem_id = egui::Id::new(if is_mic { "last_mic_device" } else { "last_output_device" });
    let field = if is_mic { &mut config.audio_input } else { &mut config.audio_output };
    if enable {
        let fallback = if is_mic {
            if cfg!(windows) { "" } else { "default_input" }
        } else {
            if cfg!(windows) { "" } else { "default_output" }
        };
        let restored: String = ui.data(|d| d.get_temp(mem_id)).unwrap_or_else(|| fallback.to_string());
        *field = restored;
    } else {
        if field.as_str() != "None" && !field.is_empty() {
            let prev = field.clone();
            ui.data_mut(|d| d.insert_temp(mem_id, prev));
        }
        *field = "None".into();
    }
    let _ = config.save();
    on_command(ipc::Command::ReloadConfig);
}

fn notice_banner(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    color: egui::Color32,
    icon: IconKind,
    text: &str,
    show_log: bool,
) {
    egui::Frame::none()
        .fill(color.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.5)))
        .rounding(M3Shapes::MEDIUM)
        .inner_margin(Margin::symmetric(14.0, 10.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                m3_vector_icon(ui, icon, 16.0, color);
                ui.add_space(6.0);
                ui.add(egui::Label::new(RichText::new(text).size(12.5).color(theme.on_surface)).wrap(true));
                if show_log {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if m3_small_button(ui, theme, t("Open Log")).clicked() {
                            let _ = open::that(crate::recorder::log_path());
                        }
                    });
                }
            });
        });
}

/// Compact "Game GPU → Encoder GPU" strip shown on the home page when dual GPU is on.
fn render_dual_gpu_strip(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &Config,
    gpus: &[GpuDevice],
    status: Option<&ipc::StatusResponse>,
) {
    let report = crate::hardware::gpu::dual_gpu_report(gpus, &config.game_gpu, &config.gpu, &config.monitor);
    let live_card = status.map(|s| s.encode_card.clone()).unwrap_or_default();
    let ok = report.problems.is_empty();
    let accent = if ok { theme.success } else { egui::Color32::from_rgb(240, 180, 60) };

    egui::Frame::none()
        .fill(theme.surface_container)
        .stroke(Stroke::new(1.0_f32, theme.outline_variant))
        .rounding(M3Shapes::MEDIUM)
        .inner_margin(Margin::symmetric(14.0, 10.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                m3_vector_icon(ui, IconKind::Chip, 18.0, theme.primary);
                ui.add_space(4.0);
                ui.label(RichText::new(t("DUAL GPU")).size(11.0).strong().color(theme.outline));
                ui.add_space(8.0);
                let game = report.game_gpu.as_ref().map(|g| g.short_name()).unwrap_or_else(|| "not set".into());
                let enc = report.encode_gpu.as_ref().map(|g| g.short_name()).unwrap_or_else(|| "not set".into());
                ui.label(RichText::new(format!("{}: {}", t("Game"), game)).size(12.5).strong().color(theme.on_surface));
                ui.label(RichText::new(t(">")).size(14.0).strong().color(accent));
                ui.label(RichText::new(format!("{}: {}", t("Record"), enc)).size(12.5).strong().color(theme.on_surface));
                if !live_card.is_empty() {
                    ui.label(RichText::new(format!("({} {})", t("encoding on"), live_card)).size(11.0).color(theme.outline));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if ok { t("READY") } else { t("CHECK SETTINGS") };
                    live_pill(ui, theme, label, accent, false);
                });
            });
        });
}

fn render_expressive_stat_card(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    icon: IconKind,
    title: &str,
    status_text: &str,
    is_active: bool,
    width: f32,
    on_click: impl FnOnce(),
) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 68.0), egui::Sense::click());
    let hover = hover_t(ui, &resp);
    let active = ease_out(ui.ctx().animate_bool_with_time(resp.id.with("active"), is_active, FAST * 2.0));
    let press = ui.ctx().animate_bool_with_time(resp.id.with("press"), resp.is_pointer_button_down_on(), 0.08);

    // Slight lift on hover, slight sink on press.
    let rect = rect.translate(Vec2::new(0.0, -2.0 * hover + 1.5 * press)).shrink(press * 1.5);

    let idle_bg = lerp_color(theme.surface_container_high, theme.surface_container_highest, hover);
    let bg = lerp_color(idle_bg, theme.primary_container, active);
    let border_color = lerp_color(
        lerp_color(theme.outline_variant, theme.outline, hover),
        theme.primary,
        active,
    );

    if hover > 0.01 {
        ui.painter().rect_filled(
            rect.translate(Vec2::new(0.0, 3.0)),
            M3Shapes::MEDIUM,
            egui::Color32::from_black_alpha((40.0 * hover) as u8),
        );
    }
    ui.painter().rect_filled(rect, M3Shapes::MEDIUM, bg);
    ui.painter().rect_stroke(rect, M3Shapes::MEDIUM, Stroke::new(1.0_f32 + 0.5 * active, border_color));

    let icon_fg = lerp_color(theme.primary, theme.on_primary_container, active);
    draw_vector_icon(
        ui.painter(),
        egui::pos2(rect.min.x + 26.0, rect.center().y),
        20.0 + 1.5 * hover,
        icon,
        icon_fg,
    );

    let fg_title = lerp_color(theme.on_surface, theme.on_primary_container, active);
    ui.painter().text(
        egui::pos2(rect.min.x + 52.0, rect.center().y - 10.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(13.0),
        fg_title,
    );

    let fg_status = lerp_color(theme.outline, theme.primary, active);
    ui.painter().text(
        egui::pos2(rect.min.x + 52.0, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        status_text,
        FontId::proportional(11.0),
        fg_status,
    );

    if resp.clicked() {
        on_click();
    }
}

#[cfg(test)]
mod egg_tests {
    use eframe::egui::{self, pos2, Event, PointerButton, RawInput, Rect, Vec2};

    #[test]
    fn five_quick_clicks_on_the_logo_start_the_rewind() {
        let ctx = egui::Context::default();
        let logo = Rect::from_min_size(pos2(40.0, 40.0), Vec2::splat(52.0));
        let p = logo.center();
        let mut started = false;
        let mut time = 0.0;
        for frame in 0..30 {
            time += 0.05;
            let mut input = RawInput { time: Some(time), ..Default::default() };
            input.events.push(Event::PointerMoved(p));
            // Press on even frames, release on odd ones: five clicks.
            if frame < 10 {
                input.events.push(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: frame % 2 == 0, modifiers: Default::default() });
            }
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (_, rewind) = super::logo_flip_egg(ui, logo);
                    started |= rewind.is_some();
                });
            });
        }
        assert!(started, "the rewind never started");
    }
}
