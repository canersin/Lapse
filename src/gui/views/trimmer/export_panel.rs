//! The "Export" card of the trimmer: compact action row, share targets, and collapsible settings.

use eframe::egui::{self, Margin, Pos2, Rect, RichText, Rounding, Sense, Stroke, Vec2};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::engine::{format_file_size, PlayerState};
use super::format_time;
use crate::export::{self, AudioFormat, AudioMix, CropAspect, CropRect, ExportJob, ExportPreset, ExportRequest, ExportState, SizeTarget};
use crate::gui::components::number_field::{m3_number_field_u32, NumberOpts};
use crate::gui::components::button::{m3_filled_button_sized, m3_outlined_button, m3_small_button};
use crate::gui::components::chip::m3_chip;
use crate::gui::components::dropdown::m3_dropdown_sized;
use crate::gui::components::icon::{draw_vector_icon, m3_vector_icon, IconKind};
use crate::gui::components::motion::{hover_t, lerp_color, m3_switch, m3_switch_labeled, pulse, MEDIUM};
use crate::gui::components::segmented::segmented;
use crate::gui::components::slider::{m3_slider, SliderOpts};
use crate::gui::i18n::t;
use crate::gui::theme::{M3Shapes, MonetTheme};
use super::overlays::{self, Overlay};

/// Settings > Services, where the Discord webhook and Streamable accounts are set.
const SERVICES_TAB: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PostExportAction {
    None,
    SaveOnly,
    Discord,
    Streamable,
    LiveShare,
    CopyPath,
    /// Put the exported file on the clipboard, to paste into a chat.
    CopyFile,
    /// Upload to catbox.moe or the user's own uploader and copy the link.
    Upload,
}

pub struct ExportPanel {
    pub preset: ExportPreset,
    pub audio: AudioMix,
    /// File name without extension; empty means "pick one automatically".
    pub name: String,
    pub job: Option<ExportJob>,
    pub crop: Option<CropRect>,
    pub crop_aspect: CropAspect,
    pub last_preset: ExportPreset,
    /// Send the result to Discord once the running export is done.
    pub send_to_discord: bool,
    pub post_action: PostExportAction,
    pub overlays: Vec<Overlay>,
    pub selected: Option<usize>,
    pub last_exported_path: Option<PathBuf>,
    pub last_exported_bytes: u64,
    /// The size settings, kept while another format is picked.
    pub size_target: SizeTarget,
    /// Cut-out parts, speed and motion blur.
    pub effects: crate::effects::Effects,
}

impl Default for ExportPanel {
    fn default() -> Self {
        Self {
            preset: ExportPreset::Fast,
            audio: AudioMix::default(),
            name: String::new(),
            job: None,
            crop: None,
            crop_aspect: CropAspect::Free,
            last_preset: ExportPreset::Fast,
            send_to_discord: false,
            post_action: PostExportAction::None,
            overlays: Vec::new(),
            selected: None,
            last_exported_path: None,
            last_exported_bytes: 0,
            size_target: SizeTarget::DEFAULT,
            effects: crate::effects::Effects::default(),
        }
    }
}

fn output_path(state: &PlayerState) -> PathBuf {
    let auto = export::default_output(&state.video_path, state.export.preset);
    let name = state.export.name.trim();
    if name.is_empty() {
        return auto;
    }
    let safe: String = name.chars().map(|c| if c == '/' || c == '\\' { '_' } else { c }).collect();
    auto.with_file_name(format!("{}.{}", safe, state.export.preset.extension()))
}

fn estimate(state: &PlayerState) -> String {
    let sel = state.trim_end.saturating_sub(state.trim_start).as_secs_f64();
    let ratio = (sel / state.duration.as_secs_f64().max(0.001)).clamp(0.0, 1.0);
    match state.export.preset {
        ExportPreset::Fast => format!("~{}", format_file_size((state.file_size_bytes as f64 * ratio) as u64)),
        ExportPreset::Discord => "< 10 MB".into(),
        ExportPreset::Size(target) => if target.exact { format!("≈ {} MB", target.mb) } else { format!("≤ {} MB", target.ceiling_mb()) },
        ExportPreset::Audio(fmt) => {
            let bps = match fmt {
                AudioFormat::Mp3 => 190_000.0,
                AudioFormat::Opus => 160_000.0,
                AudioFormat::Aac => 192_000.0,
                AudioFormat::Flac => 900_000.0,
                AudioFormat::Wav => 1_411_000.0,
            };
            format!("~{}", format_file_size((sel * bps / 8.0) as u64))
        }
        _ => String::new(),
    }
}

fn render_letter_badge(ui: &mut egui::Ui, theme: &MonetTheme, rect: Rect, label: &str) {
    ui.painter().rect_filled(rect, Rounding::same(3.0), theme.primary);
    let ch = label.chars().next().unwrap_or('A').to_uppercase().to_string();
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        &ch,
        egui::FontId::proportional(11.0),
        theme.on_primary,
    );
}

fn render_track_icon(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    rect: Rect,
    track_name: &str,
    label: &str,
) {
    if let Some(app) = track_name.strip_prefix("app:") {
        #[cfg(not(windows))]
        let icon = crate::audio_apps::identity(app)
            .and_then(|i| [i.desktop_id, i.binary].into_iter().filter(|v| !v.is_empty()).find_map(|v| crate::app_icons::get_app_icon(&v)))
            .or_else(|| crate::app_icons::get_app_icon(app));
        #[cfg(windows)]
        let icon = crate::app_icons::get_app_icon(app);
        if let Some(icon_path) = icon {
            egui::Image::new(format!("file://{}", icon_path.display()))
                .rounding(Rounding::same(3.0))
                .paint_at(ui, rect);
            return;
        }
        render_letter_badge(ui, theme, rect, label);
        return;
    }

    match track_name {
        "game" => {
            draw_vector_icon(ui.painter(), rect.center(), 18.0, IconKind::Gamepad, theme.primary);
        }
        "mic" => {
            draw_vector_icon(ui.painter(), rect.center(), 18.0, IconKind::Mic, theme.primary);
        }
        "chat" => {
            render_letter_badge(ui, theme, rect, label);
        }
        _ => {
            draw_vector_icon(ui.painter(), rect.center(), 18.0, IconKind::Audio, theme.primary);
        }
    }
}

/// Sound switches: game, microphone (+ 0..300% level with limiter) when recorded separately.
/// Plus loudness normalization.
fn effects_body(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) {
    ui.spacing_mut().item_spacing.y = 6.0;
    edits_group(ui, theme, state);
    group_gap(ui);
    speed_group(ui, theme, state);
    group_gap(ui);
    moments_group(ui, theme, state);
    group_gap(ui);
    fades_group(ui, theme, state);
    group_gap(ui);
    egui::CollapsingHeader::new(egui::RichText::new(t("More")).size(12.5).color(theme.on_surface_variant))
        .id_source("fx_more")
        .show(ui, |ui| more_group(ui, theme, state));

    if !state.export.effects.is_plain() {
        group_gap(ui);
        let out = crate::effects::output_duration(state.trim_start.as_secs_f64(), state.trim_end.as_secs_f64(), &state.export.effects);
        ui.label(egui::RichText::new(format!("{} {}", t("Result length:"), secs(out))).size(12.5).color(theme.primary));
        preview_result(ui, theme, state);
        if m3_small_button(ui, theme, t("Reset effects")).clicked() {
            state.export.effects = crate::effects::Effects::default();
        }
    }
}

fn group_gap(ui: &mut egui::Ui) {
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(2.0);
}

fn group_title(ui: &mut egui::Ui, theme: &MonetTheme, text: &str) {
    ui.label(egui::RichText::new(text).size(13.0).strong().color(theme.on_surface));
}

fn hint(ui: &mut egui::Ui, theme: &MonetTheme, text: &str) {
    ui.label(egui::RichText::new(text).size(11.5).color(theme.outline));
}

fn time_label(ui: &mut egui::Ui, theme: &MonetTheme, text: String) {
    ui.label(egui::RichText::new(text).size(12.5).color(theme.on_surface));
}

fn secs(t: f64) -> String {
    format_time(std::time::Duration::from_secs_f64(t.max(0.0)))
}

fn short_secs(t: f64) -> String {
    format!("{:.1} s", t.max(0.0))
}

/// The video that fills a cut: one put in where the cut starts.
fn filling(fx: &crate::effects::Effects, cut: (f64, f64)) -> Option<usize> {
    fx.inserts.iter().position(|ins| (ins.at - cut.0).abs() < 0.01)
}

/// The source length of a video, read once per file.
fn media_len(ui: &egui::Ui, path: &Path) -> f64 {
    let id = egui::Id::new(("insert_len", path.to_path_buf()));
    ui.data(|d| d.get_temp(id)).unwrap_or_else(|| {
        let l = crate::clip_index::probe_duration(path);
        ui.data_mut(|d| d.insert_temp(id, l));
        l
    })
}

fn pick_video(ui: &egui::Ui, slot: &'static str) {
    let exts = ["mp4", "MP4", "webm", "WEBM", "mov", "MOV", "mkv", "MKV"];
    crate::gui::file_pick::open(ui.ctx(), slot, move || {
        rfd::FileDialog::new().set_title(t("Choose a video")).add_filter(t("Videos"), &exts).pick_file()
    });
}

/// Cuts and videos, in clip order, as one list: cut a part out, then (if you like) put a
/// video in its place, or put a video in anywhere with the clip pausing around it.
fn edits_group(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) {
    group_title(ui, theme, t("Cuts and videos"));
    let now = state.current_time.as_secs_f64();

    // Files picked last frame.
    let cut_target: Option<(f64, f64)> = ui.data(|d| d.get_temp(egui::Id::new("fx_fill_cut")));
    if let (Some(path), Some(cut)) = (crate::gui::file_pick::take("trimmer_fill_cut"), cut_target) {
        let len = crate::clip_index::probe_duration(&path);
        if len >= 0.1 {
            let has_audio = crate::export::audio_stream_count(&path) > 0;
            let mut ins = crate::effects::Insert::new(cut.0, path, 0.0, len.min(cut.1 - cut.0), has_audio);
            // In place of a cut part the clip's own sound usually goes on, like in an edit.
            ins.clip_sound = true;
            let fx = &mut state.export.effects;
            if let Some(old) = filling(fx, cut) {
                fx.inserts.remove(old);
            }
            fx.inserts.push(ins);
        }
    }
    if let Some(path) = crate::gui::file_pick::take("trimmer_insert_video") {
        let len = crate::clip_index::probe_duration(&path);
        if len >= 0.1 {
            let has_audio = crate::export::audio_stream_count(&path) > 0;
            state.export.effects.inserts.push(crate::effects::Insert::new(now, path, 0.0, len, has_audio));
        }
    }

    // The two ways in.
    let cut_id = egui::Id::new("fx_cut_from");
    ui.horizontal_wrapped(|ui| {
        match ui.data(|d| d.get_temp::<f64>(cut_id)) {
            Some(from) => {
                if m3_small_button(ui, theme, t("End cut here")).clicked() {
                    let (a, b) = if from <= now { (from, now) } else { (now, from) };
                    if b - a >= 0.1 {
                        state.export.effects.cuts.push((a, b));
                    }
                    ui.data_mut(|d| d.remove::<f64>(cut_id));
                }
                if m3_small_button(ui, theme, t("Cancel")).clicked() {
                    ui.data_mut(|d| d.remove::<f64>(cut_id));
                }
                time_label(ui, theme, format!("{} {}", t("from"), secs(from)));
            }
            None => {
                if m3_small_button(ui, theme, t("Start cut here"))
                    .on_hover_text(t("Play or seek to where the boring part starts, press this, then go to where it ends."))
                    .clicked()
                {
                    ui.data_mut(|d| d.insert_temp(cut_id, now));
                }
                if m3_small_button(ui, theme, t("Add a video at the playhead"))
                    .on_hover_text(t("The clip pauses at the playhead, the video plays, then the clip goes on."))
                    .clicked()
                {
                    pick_video(ui, "trimmer_insert_video");
                }
            }
        }
    });

    // A quick highlight: only the moments around the kills (or your own marks) stay.
    let marks = super::timeline::all_marks(state);
    let kills: Vec<f64> = marks.iter().filter(|(_, m)| *m == super::timeline::MarkSource::Kill).map(|(t, _)| *t).collect();
    let own: Vec<f64> = marks.iter().filter(|(_, m)| *m == super::timeline::MarkSource::Marker).map(|(t, _)| *t).collect();
    let (moments, label) = if !kills.is_empty() { (kills, t("Keep only the kills")) } else { (own, t("Keep only around my marks")) };
    if !moments.is_empty()
        && m3_small_button(ui, theme, label)
            .on_hover_text(t("Cuts out everything except 4 seconds before and 2 seconds after each one. Undo with Ctrl+Z."))
            .clicked()
    {
        let (a, b) = (state.trim_start.as_secs_f64(), state.trim_end.as_secs_f64());
        let fx = &mut state.export.effects;
        fx.cuts = crate::effects::cuts_keeping(a, b, &moments, 4.0, 2.0);
        // Videos that filled the old cuts would land somewhere random now.
        let cuts = fx.cuts.clone();
        fx.inserts.retain(|ins| !cuts.iter().any(|&(c, d)| ins.at > c + 0.01 && ins.at < d));
    }

    // The list, in clip order.
    enum Item {
        Cut(usize),
        Video(usize),
    }
    let fx = &state.export.effects;
    let mut items: Vec<(f64, Item)> = fx.cuts.iter().enumerate().map(|(i, c)| (c.0.min(c.1), Item::Cut(i))).collect();
    for (i, ins) in fx.inserts.iter().enumerate() {
        let in_cut = fx.cuts.iter().any(|&(a, b)| (ins.at - a.min(b)).abs() < 0.01);
        if !in_cut {
            items.push((ins.at, Item::Video(i)));
        }
    }
    items.sort_by(|a, b| a.0.total_cmp(&b.0));
    if items.is_empty() {
        hint(ui, theme, t("Cut out boring parts, or put another video in. Each can get a video of its own."));
    }

    let fx = &mut state.export.effects;
    if !fx.cuts.is_empty() || !fx.inserts.is_empty() {
        ui.horizontal_wrapped(|ui| {
            crate::gui::components::motion::m3_switch(ui, theme, &mut fx.smooth);
            ui.label(egui::RichText::new(t("Soft transitions")).size(12.5).color(theme.on_surface));
            hint(ui, theme, t("(a short fade where parts meet)"));
        });
    }

    let mut remove_cut = None;
    let mut remove_video = None;
    let mut seek_to = None;
    for (_, item) in items {
        egui::Frame::none()
            .fill(theme.surface_container_high)
            .rounding(M3Shapes::SMALL)
            .inner_margin(Margin::symmetric(10.0, 6.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                match item {
                    Item::Cut(ci) => {
                        let (a, b) = state.export.effects.cuts[ci];
                        let cut = (a.min(b), a.max(b));
                        let fill = filling(&state.export.effects, cut);
                        ui.horizontal_wrapped(|ui| {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
                            draw_vector_icon(ui.painter(), r.center(), 14.0, IconKind::Scissors, if fill.is_some() { theme.secondary } else { theme.error });
                            if ui.link(egui::RichText::new(format!("{} – {}", secs(cut.0), secs(cut.1))).size(12.5)).clicked() {
                                seek_to = Some(cut.0);
                            }
                            ui.label(egui::RichText::new(format!("({})", short_secs(cut.1 - cut.0))).size(12.0).color(theme.on_surface_variant));
                            if fill.is_none() && m3_small_button(ui, theme, t("Put a video in its place")).clicked() {
                                ui.data_mut(|d| d.insert_temp(egui::Id::new("fx_fill_cut"), cut));
                                pick_video(ui, "trimmer_fill_cut");
                            }
                            if m3_small_button(ui, theme, "×").on_hover_text(t("Remove")).clicked() {
                                remove_cut = Some(ci);
                                remove_video = fill;
                            }
                        });
                        if let Some(vi) = fill {
                            if video_row(ui, theme, state, vi, Some(cut.1 - cut.0)) {
                                remove_video = Some(vi);
                            }
                        }
                    }
                    Item::Video(vi) => {
                        ui.horizontal_wrapped(|ui| {
                            let at = state.export.effects.inserts[vi].at;
                            if ui.link(egui::RichText::new(format!("{} {}", t("at"), secs(at))).size(12.5)).clicked() {
                                seek_to = Some(at);
                            }
                            if m3_small_button(ui, theme, t("Move to playhead")).clicked() {
                                state.export.effects.inserts[vi].at = now;
                            }
                        });
                        if video_row(ui, theme, state, vi, None) {
                            remove_video = Some(vi);
                        }
                    }
                }
            });
    }
    let fx = &mut state.export.effects;
    if let Some(i) = remove_cut {
        fx.cuts.remove(i);
    }
    if let Some(i) = remove_video {
        if i < fx.inserts.len() {
            fx.inserts.remove(i);
        }
    }
    if let Some(t) = seek_to {
        state.request_seek(std::time::Duration::from_secs_f64(t));
    }
}

/// One video: its name, where its sound comes from, and which part of it plays. In a cut
/// (`fits`) it plays for the cut's length. Returns true to remove it.
fn video_row(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState, vi: usize, fits: Option<f64>) -> bool {
    let len = media_len(ui, &state.export.effects.inserts[vi].path.clone());
    let ins = &mut state.export.effects.inserts[vi];
    let mut remove = false;
    ui.horizontal_wrapped(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
        draw_vector_icon(ui.painter(), r.center(), 14.0, IconKind::Video, theme.secondary);
        let name = ins.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        ui.label(egui::RichText::new(name).size(12.5).strong().color(theme.on_surface));
        let what = if fits.is_some() { t("Remove video") } else { "×" };
        if m3_small_button(ui, theme, what).clicked() {
            remove = true;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(t("Sound")).size(12.0).color(theme.on_surface_variant));
        let mut from_clip = ins.clip_sound;
        segmented(ui, theme, &format!("fx_ins_sound{}", vi), &mut from_clip, &[(true, t("Clip")), (false, t("Video"))], 64.0);
        ins.clip_sound = from_clip;
        if !from_clip {
            if ins.has_audio {
                let mut v = ins.volume as f64;
                if m3_slider(ui, theme, &mut v, 0.0..=2.0, 90.0, SliderOpts::default()).changed() {
                    ins.volume = v as f32;
                }
                ui.label(egui::RichText::new(format!("{:.0}%", ins.volume * 100.0)).size(12.0).color(theme.on_surface_variant));
            } else {
                hint(ui, theme, t("(the video has no sound)"));
            }
        }
    });
    ui.horizontal_wrapped(|ui| match fits {
        Some(gap) => {
            // Same length as the cut; only where in the video to start is chosen.
            ui.label(egui::RichText::new(t("Start the video at")).size(12.0).color(theme.on_surface_variant));
            let hi = (len - 0.1).max(0.0);
            let mut from = ins.from;
            ui.add(egui::DragValue::new(&mut from).clamp_range(0.0..=hi).speed(0.05).suffix(" s").max_decimals(1));
            ins.from = from;
            ins.to = (from + gap).min(len.max(from + 0.1));
            let short = gap - (ins.to - ins.from);
            if short > 0.05 {
                ui.label(egui::RichText::new(format!("{} {}", short_secs(short), t("shorter than the cut"))).size(12.0).color(theme.error));
            }
        }
        None => {
            ui.label(egui::RichText::new(t("Play")).size(12.0).color(theme.on_surface_variant));
            let hi = (ins.to - 0.1).max(0.0);
            ui.add(egui::DragValue::new(&mut ins.from).clamp_range(0.0..=hi).speed(0.05).suffix(" s").max_decimals(1));
            ui.label(egui::RichText::new("–").size(12.0).color(theme.on_surface_variant));
            let lo = ins.from + 0.1;
            ui.add(egui::DragValue::new(&mut ins.to).clamp_range(lo..=len.max(lo)).speed(0.05).suffix(" s").max_decimals(1));
        }
    });
    remove
}

/// Whole-clip speed, and slow motion for a moment only.
fn speed_group(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) {
    group_title(ui, theme, t("Speed of the whole clip"));
    let mut speed = state.export.effects.speed;
    segmented(ui, theme, "fx_speed", &mut speed, &[(0.5, "0.5×"), (1.0, "1×"), (1.5, "1.5×"), (2.0, "2×"), (3.0, "3×"), (4.0, "4×")], 48.0);
    state.export.effects.speed = speed;

    let from_id = egui::Id::new("fx_slow_from");
    let now = state.current_time.as_secs_f64();
    ui.horizontal_wrapped(|ui| match ui.data(|d| d.get_temp::<f64>(from_id)) {
        Some(from) => {
            if m3_small_button(ui, theme, t("End slow motion here")).clicked() {
                let (a, b) = if from <= now { (from, now) } else { (now, from) };
                if b - a >= 0.1 {
                    state.export.effects.slow.push(crate::effects::SlowPart { from: a, to: b, factor: 0.5 });
                }
                ui.data_mut(|d| d.remove::<f64>(from_id));
            }
            if m3_small_button(ui, theme, t("Cancel")).clicked() {
                ui.data_mut(|d| d.remove::<f64>(from_id));
            }
            time_label(ui, theme, format!("{} {}", t("from"), secs(from)));
        }
        None => {
            if m3_small_button(ui, theme, t("Slow motion for a moment"))
                .on_hover_text(t("Go to where the moment starts, press this, then go to where it ends."))
                .clicked()
            {
                ui.data_mut(|d| d.insert_temp(from_id, now));
            }
        }
    });
    let mut remove = None;
    for (i, part) in state.export.effects.slow.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            time_label(ui, theme, format!("{} – {}", secs(part.from), secs(part.to)));
            segmented(ui, theme, &format!("fx_slow_factor{}", i), &mut part.factor, &[(0.25, "0.25×"), (0.5, "0.5×"), (0.75, "0.75×")], 52.0);
            if m3_small_button(ui, theme, "×").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        state.export.effects.slow.remove(i);
    }
    let fx = &mut state.export.effects;
    if !fx.slow.is_empty() {
        ui.horizontal_wrapped(|ui| {
            crate::gui::components::motion::m3_switch(ui, theme, &mut fx.ease_slow);
            ui.label(egui::RichText::new(t("Ease in and out")).size(12.5).color(theme.on_surface));
            hint(ui, theme, t("(slows down and speeds up gradually)"));
        });
    }
}

/// Freeze the picture for a moment, or play the last seconds backwards, at the playhead.
fn moments_group(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) {
    group_title(ui, theme, t("Freeze and rewind"));
    let now = state.current_time.as_secs_f64();
    let start = state.trim_start.as_secs_f64();
    let fx = &mut state.export.effects;
    ui.horizontal_wrapped(|ui| {
        if m3_small_button(ui, theme, t("Freeze here"))
            .on_hover_text(t("The picture stops at the playhead for a moment, then the clip goes on."))
            .clicked()
        {
            fx.freezes.push((now, 1.0));
        }
        if m3_small_button(ui, theme, t("Rewind here"))
            .on_hover_text(t("At the playhead, the last seconds play backwards, then the clip goes on."))
            .clicked()
            && now - start >= 0.5
        {
            fx.rewinds.push(((now - 2.0).max(start), now));
        }
    });
    let mut remove_freeze = None;
    for (i, (at, len)) in fx.freezes.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            time_label(ui, theme, format!("{} {}", t("Freeze at"), secs(*at)));
            segmented(ui, theme, &format!("fx_freeze{}", i), len, &[(0.5, "0.5 s"), (1.0, "1 s"), (2.0, "2 s"), (3.0, "3 s")], 44.0);
            if m3_small_button(ui, theme, "×").clicked() {
                remove_freeze = Some(i);
            }
        });
    }
    if let Some(i) = remove_freeze {
        fx.freezes.remove(i);
    }
    let mut remove_rewind = None;
    for (i, (from, to)) in fx.rewinds.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            time_label(ui, theme, format!("{} {}", t("Rewind at"), secs(*to)));
            let mut back = ((*to - *from) * 2.0).round() / 2.0;
            segmented(ui, theme, &format!("fx_rewind{}", i), &mut back, &[(1.0, "1 s"), (2.0, "2 s"), (3.0, "3 s")], 44.0);
            *from = (*to - back).max(start);
            if m3_small_button(ui, theme, "×").clicked() {
                remove_rewind = Some(i);
            }
        });
    }
    if let Some(i) = remove_rewind {
        fx.rewinds.remove(i);
    }
}

fn fades_group(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) {
    group_title(ui, theme, t("Start and end"));
    let fades: &[(f32, &str)] = &[(0.0, t("Off")), (0.5, "0.5 s"), (1.0, "1 s"), (2.0, "2 s")];
    let fx = &mut state.export.effects;
    egui::Grid::new("fx_fades").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(egui::RichText::new(t("Fade in")).size(12.0).color(theme.on_surface_variant));
        segmented(ui, theme, "fx_fade_in", &mut fx.fade_in, fades, 50.0);
        ui.end_row();
        ui.label(egui::RichText::new(t("Fade out")).size(12.0).color(theme.on_surface_variant));
        segmented(ui, theme, "fx_fade_out", &mut fx.fade_out, fades, 50.0);
        ui.end_row();
    });
    hint(ui, theme, t("The picture fades from or to black and the sound with it."));
    card_rows(ui, theme, fx);
}

/// Your card (name and/or logo) for 2 seconds before or after the clip. The card is the
/// same for every clip, so it is kept apart from the clip's edits.
fn card_rows(ui: &mut egui::Ui, theme: &MonetTheme, fx: &mut crate::effects::Effects) {
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        // Each switch stays next to its words when the row wraps.
        ui.horizontal(|ui| {
            crate::gui::components::motion::m3_switch(ui, theme, &mut fx.intro);
            ui.label(egui::RichText::new(t("My card at the start")).size(12.5).color(theme.on_surface));
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            crate::gui::components::motion::m3_switch(ui, theme, &mut fx.outro);
            ui.label(egui::RichText::new(t("at the end")).size(12.5).color(theme.on_surface));
        });
    });
    if !(fx.intro || fx.outro) {
        return;
    }
    let id = egui::Id::new("my_card");
    let mut card: crate::card::Card = ui.data(|d| d.get_temp(id)).unwrap_or_else(crate::card::Card::load);
    let before = card.clone();
    if let Some(logo) = crate::gui::file_pick::take("trimmer_card_logo") {
        card.logo = Some(logo);
    }
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut card.text).hint_text(t("Your name or channel")).desired_width(170.0));
        let logo_label = if card.logo.is_some() { t("Change logo") } else { t("Add logo") };
        if m3_small_button(ui, theme, logo_label).clicked() {
            let exts = ["png", "PNG", "jpg", "JPG", "jpeg", "JPEG", "webp", "WEBP"];
            crate::gui::file_pick::open(ui.ctx(), "trimmer_card_logo", move || {
                rfd::FileDialog::new().set_title(t("Choose a logo")).add_filter(t("Images"), &exts).pick_file()
            });
        }
        if card.logo.is_some() && m3_small_button(ui, theme, t("No logo")).clicked() {
            card.logo = None;
        }
    });
    if card.text.trim().is_empty() && card.logo.is_none() {
        hint(ui, theme, t("Write a name or add a logo; an empty card is left out."));
    } else {
        hint(ui, theme, t("2 seconds, the same card for every clip."));
    }
    if card != before {
        card.save();
    }
    ui.data_mut(|d| d.insert_temp(id, card));
}

/// Less used: motion blur and color.
fn more_group(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) {
    let fx = &mut state.export.effects;
    ui.label(egui::RichText::new(t("Motion blur")).size(12.0).color(theme.on_surface_variant));
    segmented(ui, theme, "fx_blur", &mut fx.blur, &[(0, t("Off")), (1, t("Light")), (2, t("Strong"))], 72.0);
    hint(ui, theme, t("Strongest on 120 or 144 fps recordings."));
    ui.add_space(4.0);
    let c = &mut fx.color;
    egui::Grid::new("fx_color_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        for (label, v, lo, hi) in [
            (t("Brightness"), &mut c.brightness, -0.3, 0.3),
            (t("Contrast"), &mut c.contrast, 0.5, 1.5),
            (t("Saturation"), &mut c.saturation, 0.0, 2.0),
        ] {
            ui.label(egui::RichText::new(label).size(12.0).color(theme.on_surface_variant));
            let mut val = *v as f64;
            if m3_slider(ui, theme, &mut val, lo..=hi, 140.0, SliderOpts::default()).changed() {
                *v = val as f32;
            }
            ui.end_row();
        }
    });
    if !c.is_neutral() && m3_small_button(ui, theme, t("Reset color")).clicked() {
        *c = crate::effects::ColorAdjust::default();
    }
}

/// The player shows the clip as recorded; this renders the edit (videos put in, slow
/// motion, fades) quickly and opens it in the system's video player.
static PREVIEW: std::sync::Mutex<Option<(export::ExportJob, PathBuf)>> = std::sync::Mutex::new(None);

fn preview_result(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) {
    let fx = &state.export.effects;
    if fx.inserts.is_empty() && fx.slow.is_empty() && fx.fade_in == 0.0 && fx.fade_out == 0.0 && fx.color.is_neutral() && fx.cuts.is_empty() {
        return;
    }
    ui.add_space(4.0);
    let mut slot = PREVIEW.lock().unwrap_or_else(|e| e.into_inner());
    let running = match slot.as_ref().map(|(job, path)| (job.state(), path.clone())) {
        Some((export::ExportState::Running { fraction, .. }, _)) => {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("{} {:.0}%", t("Making the preview…"), fraction * 100.0)).size(12.5).color(theme.primary));
                if m3_small_button(ui, theme, t("Cancel")).clicked() {
                    if let Some((job, _)) = slot.as_ref() {
                        job.cancel();
                    }
                }
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            true
        }
        Some((export::ExportState::Done { .. }, path)) => {
            let _ = open::that(&path);
            *slot = None;
            false
        }
        Some((export::ExportState::Failed(e), _)) => {
            ui.label(egui::RichText::new(format!("{} {}", t("The preview failed:"), e)).size(12.0).color(theme.error));
            false
        }
        _ => false,
    };
    if !running
        && m3_small_button(ui, theme, t("Preview the result"))
            .on_hover_text(t("The player shows the clip as recorded. This makes a quick copy with every change and plays it."))
            .clicked()
    {
        let dir = std::env::temp_dir().join("lapse-preview");
        let _ = std::fs::create_dir_all(&dir);
        let output = dir.join("preview.mp4");
        let req = ExportRequest {
            effects: state.export.effects.clone(),
            input: state.video_path.clone(),
            start: state.trim_start.as_secs_f64(),
            end: state.trim_end.as_secs_f64(),
            preset: ExportPreset::Web,
            audio: state.export.audio.clone(),
            output: output.clone(),
            crop: state.export.crop,
            overlays: state.export.overlays.clone(),
        };
        state.pause();
        *slot = Some((export::start(req), output));
    }
}

fn mixer_frame_id() -> egui::Id {
    egui::Id::new("sound_mixer_frame")
}

/// True when the sound panel was drawn in the last frame.
fn mixer_shown(ctx: &egui::Context) -> bool {
    let now = ctx.frame_nr();
    ctx.data(|d| d.get_temp::<u64>(mixer_frame_id())).is_some_and(|f| f + 1 >= now)
}

/// Below this width the mixer stands its faders up side by side, as in a narrow column.
const MIXER_UPRIGHT_BELOW: f32 = 420.0;

/// The sound of the export as its own panel (new interface): a row per track when the
/// panel is wide, upright faders side by side when it is a narrow column.
pub fn mixer(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) {
    // Read outside `data_mut`: asking the context inside its own lock would hang the window.
    let frame = ui.ctx().frame_nr();
    ui.ctx().data_mut(|d| d.insert_temp(mixer_frame_id(), frame));
    let silent = state.silent_tracks.lock().map(|s| s.clone()).unwrap_or_default();
    let audio = &mut state.export.audio;
    if state.audio_tracks <= 1 || ui.available_width() >= MIXER_UPRIGHT_BELOW {
        audio_row(ui, theme, audio, state.audio_tracks, &state.track_names, &silent);
        return;
    }
    if audio.tracks.is_empty() {
        audio.init_tracks(&state.track_names);
    }
    const FADER_H: f32 = 170.0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 10.0);
        for (i, track) in audio.tracks.iter_mut().enumerate() {
            if silent.get(i).copied().unwrap_or(false) || track.name == crate::tracks::TRACK_MIX {
                continue;
            }
            let label = crate::tracks::track_label(&track.name);
            ui.allocate_ui_with_layout(Vec2::new(62.0, FADER_H + 90.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.set_width(62.0);
                ui.label(RichText::new(format!("{:.0}%", track.volume * 100.0)).size(11.5).color(if track.enabled { theme.on_surface } else { theme.outline }));
                fader(ui, theme, &mut track.volume, track.enabled, FADER_H, &label);
                // On/off as a round button under the fader.
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), egui::Sense::click());
                let fill = if track.enabled { theme.primary_container } else { theme.surface_container_highest };
                ui.painter().circle_filled(r.center(), 14.0, if resp.hovered() { lerp_color(fill, theme.primary, 0.25) } else { fill });
                render_track_icon(ui, theme, Rect::from_center_size(r.center(), Vec2::splat(16.0)), &track.name, &label);
                if !track.enabled {
                    ui.painter().line_segment([r.left_top() + Vec2::splat(8.0), r.right_bottom() - Vec2::splat(8.0)], Stroke::new(2.0_f32, theme.error));
                }
                if resp.on_hover_text(if track.enabled { t("Mute") } else { t("Unmute") }).clicked() {
                    track.enabled = !track.enabled;
                }
                ui.add(egui::Label::new(RichText::new(&label).size(11.0).color(theme.on_surface_variant)).truncate(true));
            });
        }
    });
    if let Some(g) = audio.tracks.iter().find(|t| t.name == "game") {
        audio.game = g.enabled;
    }
    if let Some(m) = audio.tracks.iter().find(|t| t.name == "mic") {
        audio.mic = m.enabled;
        audio.mic_volume = m.volume;
    }
    ui.add_space(6.0);
    m3_switch_labeled(ui, theme, &mut audio.normalize, t("Even out loudness"))
        .on_hover_text(t("Normalizes the volume so every clip is about as loud (EBU R128)."));
    if audio.tracks.iter().any(|t| t.name == "mic") {
        m3_switch_labeled(ui, theme, &mut audio.denoise, t("Clean up mic noise"))
            .on_hover_text(t("Takes hum, fan and keyboard noise out of the microphone in the saved clip."));
    }
}

/// An upright volume fader, 0 to 300 %, with a mark at 100 %. Double-click resets it.
fn fader(ui: &mut egui::Ui, theme: &MonetTheme, volume: &mut f32, enabled: bool, height: f32, label: &str) {
    const MAX: f32 = 3.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(36.0, height), egui::Sense::click_and_drag());
    let track = Rect::from_center_size(rect.center(), Vec2::new(6.0, height - 14.0));
    let y_of = |v: f32| track.bottom() - (v / MAX).clamp(0.0, 1.0) * track.height();
    if resp.dragged() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            *volume = ((track.bottom() - p.y) / track.height() * MAX).clamp(0.0, MAX);
            // Snaps to 100 % near it.
            if (*volume - 1.0).abs() < 0.06 {
                *volume = 1.0;
            }
        }
    }
    if resp.double_clicked() {
        *volume = 1.0;
    }
    let painter = ui.painter();
    let accent = if enabled { theme.primary } else { theme.outline };
    painter.rect_filled(track, 3.0, theme.surface_container_highest);
    painter.rect_filled(Rect::from_min_max(egui::pos2(track.left(), y_of(*volume)), track.max), 3.0, accent.gamma_multiply(0.85));
    let unity = y_of(1.0);
    painter.line_segment([egui::pos2(rect.left() + 4.0, unity), egui::pos2(rect.right() - 4.0, unity)], Stroke::new(1.0_f32, theme.outline));
    let knob = Rect::from_center_size(egui::pos2(rect.center().x, y_of(*volume)), Vec2::new(30.0, 12.0));
    let hot = resp.hovered() || resp.dragged();
    painter.rect_filled(knob, 6.0, if hot { theme.primary } else { theme.on_surface });
    resp.on_hover_text(format!("{} {}", label, t("level in the export")));
}

fn audio_row(ui: &mut egui::Ui, theme: &MonetTheme, audio: &mut AudioMix, tracks: usize, track_names: &[String], silent: &[bool]) {
    if tracks == 0 {
        ui.label(RichText::new(t("This clip has no sound.")).size(12.0).color(theme.outline));
        return;
    }

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;

        if tracks > 1 {
            if audio.tracks.is_empty() {
                audio.init_tracks(track_names);
            }
            for (i, track) in audio.tracks.iter_mut().enumerate() {
                if silent.get(i).copied().unwrap_or(false) || track.name == crate::tracks::TRACK_MIX {
                    continue;
                }
                let label = crate::tracks::track_label(&track.name);
                ui.horizontal(|ui| {
                    ui.set_min_height(26.0);
                    ui.spacing_mut().item_spacing.x = 8.0;

                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                    render_track_icon(ui, theme, icon_rect, &track.name, &label);

                    // Fixed-width, left-aligned name column so the switches line up.
                    let lbl = ui
                        .allocate_ui_with_layout(
                            Vec2::new(130.0, 26.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(130.0);
                                ui.add(
                                    egui::Label::new(RichText::new(&label).size(12.5).color(theme.on_surface))
                                        .truncate(true)
                                        .sense(egui::Sense::click()),
                                )
                            },
                        )
                        .inner;
                    if lbl.clicked() {
                        track.enabled = !track.enabled;
                    }

                    m3_switch(ui, theme, &mut track.enabled);

                    if track.enabled {
                        let mut v = track.volume as f64;
                        let opts = SliderOpts::default();
                        if m3_slider(ui, theme, &mut v, 0.0..=3.0, 110.0, opts)
                            .on_hover_text(format!("{} {}", label, t("level in the export")))
                            .changed()
                        {
                            track.volume = v as _;
                        }
                        ui.label(
                            RichText::new(format!("{:.0}%", track.volume * 100.0))
                                .size(12.0)
                                .color(theme.on_surface_variant),
                        );
                    }
                });
            }

            // Keep legacy fields synchronized
            if let Some(g) = audio.tracks.iter().find(|t| t.name == "game") {
                audio.game = g.enabled;
            }
            if let Some(m) = audio.tracks.iter().find(|t| t.name == "mic") {
                audio.mic = m.enabled;
                audio.mic_volume = m.volume;
            }
        } else {
            ui.horizontal(|ui| {
                ui.set_min_height(26.0);
                ui.spacing_mut().item_spacing.x = 8.0;

                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                draw_vector_icon(ui.painter(), icon_rect.center(), 18.0, IconKind::Gamepad, theme.primary);

                let label = t("Sound");
                let lbl = ui.add_sized(
                    [120.0, 26.0],
                    egui::Label::new(RichText::new(label).size(12.5).color(theme.on_surface))
                        .sense(egui::Sense::click()),
                );
                if lbl.clicked() {
                    audio.game = !audio.game;
                }

                m3_switch(ui, theme, &mut audio.game);
            });
        }

        ui.add_space(2.0);
        m3_switch_labeled(ui, theme, &mut audio.normalize, t("Even out loudness"))
            .on_hover_text(t("Normalizes the volume so every clip is about as loud (EBU R128)."));
        if tracks > 1 {
            m3_switch_labeled(ui, theme, &mut audio.denoise, t("Clean up mic noise"))
                .on_hover_text(t("Takes hum, fan and keyboard noise out of the microphone in the saved clip."));
        }
    });
}

/// Collapsible section container: closed by default, open state remembered per session in egui temp data.
fn collapsible_section<R>(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    id: egui::Id,
    icon: IconKind,
    title: &str,
    badge: Option<&str>,
    force_open: bool,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let mut is_open: bool = ui.ctx().data_mut(|d| d.get_temp(id)).unwrap_or(false);
    if force_open {
        is_open = true;
        ui.ctx().data_mut(|d| d.insert_temp(id, true));
    }

    egui::Frame::none()
        .fill(theme.surface_container_low)
        .stroke(Stroke::new(1.0_f32, theme.outline_variant))
        .rounding(M3Shapes::MEDIUM)
        .inner_margin(Margin::symmetric(14.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let header_w = ui.available_width();
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(header_w, 24.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                is_open = !is_open;
                ui.ctx().data_mut(|d| d.insert_temp(id, is_open));
            }
            let h = hover_t(ui, &resp);
            let painter = ui.painter();
            let title_color = lerp_color(theme.on_surface, theme.primary, h);

            let mut x = rect.left();
            draw_vector_icon(painter, Pos2::new(x + 9.0, rect.center().y), 16.0, icon, theme.primary);
            x += 24.0;
            let title_galley = painter.layout_no_wrap(title.to_string(), egui::FontId::proportional(13.0), title_color);
            let title_w = title_galley.size().x;
            painter.galley(Pos2::new(x, rect.center().y - title_galley.size().y / 2.0), title_galley, title_color);
            x += title_w + 12.0;

            if let Some(b) = badge {
                let badge_galley = painter.layout_no_wrap(b.to_string(), egui::FontId::proportional(11.5), theme.on_surface_variant);
                painter.galley(Pos2::new(x, rect.center().y - badge_galley.size().y / 2.0), badge_galley, theme.on_surface_variant);
            }

            let turn = ui.ctx().animate_bool_with_time(id.with("turn"), is_open, MEDIUM);
            let c = Pos2::new(rect.right() - 10.0, rect.center().y);
            let dir = 1.0 - 2.0 * turn;
            let pts = vec![c + Vec2::new(-4.0, -2.0 * dir), c + Vec2::new(0.0, 2.0 * dir), c + Vec2::new(4.0, -2.0 * dir)];
            painter.add(egui::Shape::line(pts, Stroke::new(1.8_f32, lerp_color(theme.on_surface_variant, theme.primary, h.max(turn)))));

            if is_open {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                Some(content(ui))
            } else {
                None
            }
        })
        .inner
}

/// Returns a path to open in the player when the user clicks "Play" on a finished export.
pub fn render_export_panel(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) -> Option<PathBuf> {
    let mut open_result = None;

    // Handle completed export and background share tasks
    handle_export_events(ui, state);

    // One compact action row: Save clip button, Share dropdown, inline progress and
    // results. It stays in view; only the sections below it scroll.
    let top = ui.cursor().top();
    action_row(ui, theme, state, &mut open_result);
    ui.add_space(8.0);
    let header = ui.cursor().top() - top;

    // Collapsible sections: Format, Crop, Text & media, Effects
    let out = egui::ScrollArea::vertical()
        .id_source("export_sections")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            render_collapsible_sections(ui, theme, state);
        });
    ui.ctx().data_mut(|d| d.insert_temp(wanted_id(), header + out.content_size.y));

    open_result
}

fn wanted_id() -> egui::Id {
    egui::Id::new("export_panel_wanted_height")
}

/// The height the whole Export panel would like (Save clip row and every open section).
pub fn wanted_height(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|d| d.get_temp(wanted_id()))
}

fn handle_export_events(ui: &mut egui::Ui, state: &mut PlayerState) {
    let duration = state.trim_end.saturating_sub(state.trim_start).as_secs_f64();
    match state.export.job.as_ref().map(|j| j.state()) {
        Some(ExportState::Done { path, bytes }) => {
            let action = state.export.take_action();
            if action != PostExportAction::None {
                if !crate::export::is_share_temp(&path) {
                    state.export.last_exported_path = Some(path.clone());
                    state.export.last_exported_bytes = bytes;
                } else {
                    state.export.last_exported_path = None;
                }
                after_export(ui.ctx(), action, &state.video_path, path, duration);
            }
        }
        Some(ExportState::Failed(e)) => {
            let action = state.export.take_action();
            after_export_failed(action, &state.video_path, &e);
        }
        Some(ExportState::Cancelled) => {
            state.export.take_action();
        }
        _ => {}
    }
}

impl ExportPanel {
    /// The step to run once the export ends; afterwards there is none.
    pub fn take_action(&mut self) -> PostExportAction {
        let action = std::mem::replace(&mut self.post_action, PostExportAction::None);
        let discord = std::mem::take(&mut self.send_to_discord);
        if action == PostExportAction::None && discord {
            PostExportAction::Discord
        } else {
            action
        }
    }
}

/// Runs what follows a finished export: the share step it was started for, or a
/// "Clip Saved" notification for a plain save.
pub fn after_export(ctx: &egui::Context, action: PostExportAction, source: &Path, path: PathBuf, duration: f64) {
    match action {
        PostExportAction::Discord => crate::discord::send_as(source.to_path_buf(), path, webhook_url()),
        PostExportAction::Streamable => crate::streamable::upload_or_shrink_as(source.to_path_buf(), path, duration),
        PostExportAction::LiveShare => crate::share::start_live_share(path),
        PostExportAction::CopyPath => {
            let path_str = path.to_string_lossy().to_string();
            ctx.output_mut(|o| o.copied_text = path_str.clone());
            crate::streamable::copy_to_clipboard(&path_str);
            crate::utils::send_notification("Lapse", &t("Path copied"), "emblem-shared");
        }
        PostExportAction::CopyFile => match crate::clipfile::copy_file(&path) {
            Ok(()) => crate::utils::send_notification("Lapse", &t("Clip copied, paste it into a chat"), "emblem-shared"),
            Err(e) => crate::utils::send_notification("Lapse", &format!("{}: {}", t("Couldn't copy the clip"), e), "dialog-error"),
        },
        PostExportAction::Upload => {
            crate::utils::send_notification("Lapse", &t("Uploading the clip…"), "emblem-shared");
            crate::upload::upload_and_copy_link(path);
        }
        PostExportAction::SaveOnly => {
            let mut body = format!("Saved to {}", path.file_name().unwrap_or_default().to_string_lossy());
            if let Some(note) = crate::easter::length_note(duration) {
                body.push('\n');
                body.push_str(note);
            }
            // An exported clip is already cut to what was wanted.
            crate::utils::send_clip_notification("Lapse - Clip Saved", &body, path, false);
        }
        PostExportAction::None => {}
    }
}

/// Marks a share that was waiting on a failed export as failed.
pub fn after_export_failed(action: PostExportAction, source: &Path, error: &str) {
    match action {
        PostExportAction::Discord => crate::discord::mark_failed(source, &format!("shrinking failed: {}", error)),
        PostExportAction::Streamable => crate::streamable::mark_failed(source, &format!("shrinking failed: {}", error)),
        _ => {}
    }
}

fn action_row(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    state: &mut PlayerState,
    open_result: &mut Option<PathBuf>,
) {
    let running = state.export.job.as_ref().map(|j| j.is_running()).unwrap_or(false);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
        ui.set_min_height(34.0);

        if running {
            ui.add_enabled_ui(false, |ui| {
                m3_filled_button_sized(ui, theme, t("Save clip"), Vec2::new(105.0, 34.0))
            });
            ui.add_enabled_ui(false, |ui| {
                m3_outlined_button(ui, theme, t("Share"))
            });

            if let Some(ExportState::Running { fraction, pass }) = state.export.job.as_ref().map(|j| j.state()) {
                let label = if pass > 1 {
                    format!("{} {:.0}% ({} {})", t("Exporting"), fraction * 100.0, t("pass"), pass)
                } else {
                    format!("{} {:.0}%", t("Exporting"), fraction * 100.0)
                };
                let w = (ui.available_width() - 90.0).clamp(120.0, 240.0);
                ui.add(egui::ProgressBar::new(fraction.max(0.02)).desired_width(w).text(label).animate(true));
                if m3_outlined_button(ui, theme, t("Cancel")).clicked() {
                    if let Some(job) = &state.export.job {
                        job.cancel();
                    }
                }
            }
            let _ = pulse(ui, 1.0);
        } else {
            // Primary button "Save clip"
            if m3_filled_button_sized(ui, theme, t("Save clip"), Vec2::new(105.0, 34.0))
                .on_hover_text(t("Export the current selection"))
                .clicked()
            {
                state.export.post_action = PostExportAction::SaveOnly;
                start_export(state);
            }

            // Share dropdown
            render_share_dropdown(ui, theme, state);

            // Inline results / status
            render_inline_status(ui, theme, state, open_result);
        }
    });
}

fn render_share_dropdown(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) {
    let webhook = webhook_url();
    let has_webhook = !webhook.is_empty();
    let has_streamable = crate::streamable::is_configured();

    m3_dropdown_sized(ui, theme, "trimmer_action_share", t("Share"), 105.0, 34.0, |ui| {
        // Send to Discord
        let discord_hint = if !has_webhook {
            t("Set a webhook in Settings > Services first.")
        } else {
            t("Exports the selection to fit Discord, then sends it.")
        };
        if ui.selectable_label(false, t("Send to Discord")).on_hover_text(discord_hint).clicked() {
            if has_webhook {
                export_for_discord(state);
            } else {
                crate::gui::components::notice::request_setup(
                    ui.ctx(),
                    t("Discord isn't set up yet"),
                    t("To send clips to a Discord channel, paste the channel's webhook link in Settings > Services > Discord."),
                    SERVICES_TAB,
                );
            }
        }

        // Upload to Streamable
        let streamable_hint = if !has_streamable {
            t("Configure your Streamable account in Settings > Services first.")
        } else {
            t("Exports the selection, then uploads to Streamable.")
        };
        if ui.selectable_label(false, t("Upload to Streamable")).on_hover_text(streamable_hint).clicked() {
            if has_streamable {
                export_for_streamable(state);
            } else {
                crate::gui::components::notice::request_setup(
                    ui.ctx(),
                    t("Streamable isn't set up yet"),
                    t("To upload clips to Streamable, enter your account email and password in Settings > Services > Streamable."),
                    SERVICES_TAB,
                );
            }
        }

        // Share link
        if ui
            .selectable_label(false, t("Share link"))
            .on_hover_text(t("Streams the clip through a Cloudflare proxy. Anyone with the link can watch."))
            .clicked()
        {
            export_for_live_share(state);
        }

        // Copy the file itself
        if ui
            .selectable_label(false, t("Copy clip"))
            .on_hover_text(t("Exports the selection and puts the file on the clipboard, to paste into Discord or a file manager."))
            .clicked()
        {
            if !state.export.job.as_ref().is_some_and(|j| j.is_running()) {
                state.export.post_action = PostExportAction::CopyFile;
                start_export(state);
            }
        }

        // Upload and copy the link
        if ui
            .selectable_label(false, t("Upload and copy link"))
            .on_hover_text(t("Exports the selection, uploads it to catbox.moe (or your own uploader from Settings > Services) and copies the link. Anyone with the link can watch."))
            .clicked()
        {
            if !state.export.job.as_ref().is_some_and(|j| j.is_running()) {
                state.export.post_action = PostExportAction::Upload;
                start_export(state);
            }
        }

        // Copy path
        if ui
            .selectable_label(false, t("Copy path"))
            .on_hover_text(t("Exports the clip and copies the file path to clipboard."))
            .clicked()
        {
            export_for_copy_path(state);
        }
    });
}

fn render_inline_status(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    state: &mut PlayerState,
    open_result: &mut Option<PathBuf>,
) {
    let mut shown_status = false;

    // Discord status
    let discord_state = crate::discord::state_for(&state.video_path)
        .or_else(|| state.export.last_exported_path.as_ref().and_then(|p| crate::discord::state_for(p)));

    if let Some(ds) = discord_state {
        match ds {
            crate::discord::SendState::Shrinking => {
                ui.label(RichText::new(t("Shrinking for Discord...")).size(12.0).color(theme.primary));
                ui.ctx().request_repaint_after(Duration::from_millis(250));
                shown_status = true;
            }
            crate::discord::SendState::Sending => {
                ui.label(RichText::new(t("Sending to Discord...")).size(12.0).color(theme.primary));
                ui.ctx().request_repaint_after(Duration::from_millis(250));
                shown_status = true;
            }
            crate::discord::SendState::Sent => {
                ui.horizontal(|ui| {
                    m3_vector_icon(ui, IconKind::Check, 14.0, theme.success);
                    ui.label(RichText::new(t("Sent to Discord")).size(12.0).color(theme.success));
                });
                shown_status = true;
            }
            crate::discord::SendState::Failed(e) => {
                ui.label(RichText::new(format!("{} {}", t("Discord:"), e)).size(12.0).color(theme.error));
                shown_status = true;
            }
        }
    }

    // Streamable status
    let streamable_state = state
        .export
        .last_exported_path
        .as_ref()
        .and_then(|p| crate::streamable::state_for(p))
        .or_else(|| crate::streamable::state_for(&state.video_path));

    if let Some(ss) = streamable_state {
        match ss {
            crate::streamable::UploadState::Shrinking => {
                ui.label(RichText::new(t("Shrinking for Streamable...")).size(12.0).color(theme.primary));
                ui.ctx().request_repaint_after(Duration::from_millis(250));
                shown_status = true;
            }
            crate::streamable::UploadState::Uploading => {
                ui.label(RichText::new(t("Uploading to Streamable...")).size(12.0).color(theme.primary));
                ui.ctx().request_repaint_after(Duration::from_millis(250));
                shown_status = true;
            }
            crate::streamable::UploadState::Done(url) => {
                ui.horizontal(|ui| {
                    m3_vector_icon(ui, IconKind::Check, 14.0, theme.success);
                    ui.add(egui::Label::new(RichText::new(&url).size(11.5).color(theme.success)).truncate(true));
                    if m3_small_button(ui, theme, t("Copy")).clicked() {
                        crate::streamable::copy_to_clipboard(&url);
                        crate::utils::send_notification("Lapse", "Streamable link copied", "emblem-shared");
                    }
                });
                shown_status = true;
            }
            crate::streamable::UploadState::Failed(e) => {
                ui.label(RichText::new(format!("{} {}", t("Streamable:"), e)).size(12.0).color(theme.error));
                shown_status = true;
            }
        }
    }

    // If export is done and no upload in progress taking precedence
    if !shown_status {
        if let Some(ExportState::Done { path, bytes }) = state.export.job.as_ref().map(|j| j.state()) {
            if !crate::export::is_share_temp(&path) {
                ui.horizontal(|ui| {
                    m3_vector_icon(ui, IconKind::Check, 14.0, theme.success);
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    // A long name is cut short so the buttons after it stay on screen.
                    let name_width = (ui.available_width() - 400.0).max(120.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(name_width, 18.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(format!("{} ({})", name, format_file_size(bytes))).size(12.0).color(theme.on_surface))
                                    .truncate(true),
                            )
                            .on_hover_text(name.as_ref());
                        },
                    );
                    if m3_small_button(ui, theme, t("Play")).clicked() {
                        *open_result = Some(path.clone());
                    }
                    if m3_small_button(ui, theme, t("Show in folder")).clicked() {
                        let _ = open::that(path.parent().unwrap_or(&path));
                    }
                    if m3_small_button(ui, theme, t("Copy path")).clicked() {
                        let p_str = path.to_string_lossy().to_string();
                        ui.output_mut(|o| o.copied_text = p_str.clone());
                        crate::streamable::copy_to_clipboard(&p_str);
                        crate::utils::send_notification("Lapse", &t("Path copied"), "emblem-shared");
                    }
                    let duration = (state.trim_end - state.trim_start).as_secs_f64();
                    discord_button(ui, theme, &path, bytes, duration);
                });
                let duration = (state.trim_end - state.trim_start).as_secs_f64();
                if let Some(note) = crate::easter::length_note(duration) {
                    ui.label(RichText::new(t(note)).size(12.0).strong().color(theme.primary));
                }
                shown_status = true;
            }
        } else if let Some(ExportState::Failed(msg)) = state.export.job.as_ref().map(|j| j.state()) {
            ui.label(RichText::new(format!("{}: {}", t("Export failed"), msg)).size(12.0).color(theme.error));
            shown_status = true;
        }
    }

    // If completely idle
    if !shown_status {
        let est = estimate(state);
        if !est.is_empty() {
            ui.label(RichText::new(est).size(12.0).color(theme.on_surface_variant));
        }
    }
}

/// Whether the export will carry sound with the current track settings.
fn has_sound(audio: &AudioMix) -> bool {
    if audio.tracks.is_empty() {
        audio.game || audio.mic
    } else {
        audio.tracks.iter().any(|t| t.enabled)
    }
}

fn bitrate_text(kbps: f64) -> String {
    if kbps >= 1000.0 {
        format!("{:.1} Mbps", kbps / 1000.0)
    } else {
        format!("{:.0} kbps", kbps)
    }
}

/// Target size, resolution and frame rate, with what the result will look like.
fn size_target_controls(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) {
    let mut target = state.export.size_target;
    let sel = state.trim_end.saturating_sub(state.trim_start).as_secs_f64().max(0.5);
    let ratio = (sel / state.duration.as_secs_f64().max(0.001)).clamp(0.0, 1.0);
    let part_bytes = state.file_size_bytes as f64 * ratio;
    // The picture after the crop, if there is one.
    let (src_w, src_h) = match state.export.crop {
        Some(c) => {
            let (w, h, _, _) = c.to_pixels(state.orig_width as u32, state.orig_height as u32);
            (w as f64, h as f64)
        }
        None => (state.orig_width as f64, state.orig_height as f64),
    };
    let aspect = if src_h > 0.0 { src_w / src_h } else { 16.0 / 9.0 };

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(t("Target size")).size(12.5).color(theme.on_surface));
        let opts = NumberOpts { suffix: " MB", speed: 1.0, width: 96.0, ..Default::default() };
        m3_number_field_u32(ui, theme, "size_target_mb", &mut target.mb, 1..=100_000, opts);
        for mb in [10, 25, 50, 100, 500] {
            if m3_chip(ui, theme, &format!("{} MB", mb), target.mb == mb).clicked() {
                target.mb = mb;
            }
        }
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(t("Resolution")).size(12.5).color(theme.on_surface));
        if m3_chip(ui, theme, t("Automatic"), target.height == 0).clicked() {
            target.height = 0;
        }
        for h in [2160u32, 1440, 1080, 720, 480] {
            if (h as f64) <= src_h.max(480.0) && m3_chip(ui, theme, &format!("{}p", h), target.height == h).clicked() {
                target.height = h;
            }
        }
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(t("Frame rate")).size(12.5).color(theme.on_surface));
        if m3_chip(ui, theme, t("Automatic"), target.fps == 0).clicked() {
            target.fps = 0;
        }
        for f in [60u32, 30] {
            if (f as f64) <= state.fps.max(30.0) + 1.0 && m3_chip(ui, theme, &format!("{} fps", f), target.fps == f).clicked() {
                target.fps = f;
            }
        }
    });
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        m3_switch_labeled(ui, theme, &mut target.exact, t("Hit the size exactly (slower)"));
        ui.add_space(10.0);
        ui.label(RichText::new(t("Never over")).size(12.5).color(theme.on_surface));
        let same = t("target");
        let opts = NumberOpts { suffix: " MB", speed: 1.0, width: 96.0, zero_text: Some(same), ..Default::default() };
        m3_number_field_u32(ui, theme, "size_target_max", &mut target.max_mb, 0..=100_000, opts);
    });
    if target.max_mb != 0 && target.max_mb < target.mb {
        target.max_mb = 0;
    }
    state.export.size_target = target;
    state.export.preset = ExportPreset::Size(target);

    let plan = export::size_target_plan(target, sel, has_sound(&state.export.audio), src_h as u32, state.fps, 1.0);
    let out_h = plan.height as f64;
    let out_w = ((out_h * aspect) / 2.0).round() * 2.0;
    let source_kbps = part_bytes * 8.0 / sel / 1000.0;

    ui.add_space(8.0);
    egui::Grid::new("size_target_plan").num_columns(2).spacing([12.0, 3.0]).show(ui, |ui| {
        let row = |ui: &mut egui::Ui, label: &str, text: String, color: egui::Color32| {
            ui.label(RichText::new(label).size(12.0).color(theme.on_surface_variant));
            ui.label(RichText::new(text).size(12.0).color(color));
            ui.end_row();
        };
        row(
            ui,
            t("Now"),
            format!("{} · {:.0}×{:.0} · {:.0} fps · {}", format_file_size(part_bytes as u64), src_w, src_h, state.fps, bitrate_text(source_kbps)),
            theme.on_surface,
        );
        let size_text = match (target.exact, target.ceiling_mb() > target.mb) {
            (true, true) => format!("≈ {} MB ({} {} MB)", target.mb, t("at most"), target.ceiling_mb()),
            (true, false) => format!("≈ {} MB", target.mb),
            (false, _) => format!("≤ {} MB", target.ceiling_mb()),
        };
        let sound = if plan.audio_kbps > 0 { format!(" + {} {}", bitrate_text(plan.audio_kbps as f64), t("sound")) } else { String::new() };
        row(
            ui,
            t("After"),
            format!(
                "{} · {:.0}×{:.0} · {} fps · {}{} {}{}",
                size_text,
                out_w,
                out_h,
                plan.fps,
                if target.exact { "≥ " } else { "" },
                bitrate_text(plan.video_kbps as f64),
                t("video"),
                sound
            ),
            theme.primary,
        );
        let bpp = plan.bits_per_pixel(aspect);
        let (quality, color) = if bpp >= 0.09 {
            (t("Looks almost like the original"), theme.success)
        } else if bpp >= 0.05 {
            (t("Good"), theme.success)
        } else if bpp >= 0.03 {
            (t("Fine, a little soft in fast motion"), theme.on_surface)
        } else {
            (t("Blocky in motion: try a lower resolution or 30 fps"), theme.error)
        };
        row(ui, t("Picture"), quality.to_string(), color);
    });
    if target.mb as f64 * 1024.0 * 1024.0 >= part_bytes * 0.9 {
        ui.add_space(4.0);
        ui.label(
            RichText::new(t("This part is already about that small. Fast or Precise keep the original quality."))
                .size(12.0)
                .color(theme.on_surface_variant),
        );
    }
}

fn render_collapsible_sections(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) {
    let running = state.export.job.as_ref().map(|j| j.is_running()).unwrap_or(false);

    ui.add_enabled_ui(!running, |ui| {
        // 1. Format section
        let format_id = ui.id().with("section_format");
        let preset_label = t(state.export.preset.label());
        collapsible_section(ui, theme, format_id, IconKind::Video, &t("Format"), Some(preset_label), false, |ui| {
            let prev_preset = state.export.preset;
            ui.horizontal_wrapped(|ui| {
                let options: Vec<(ExportPreset, &str)> = ExportPreset::ALL.iter().map(|p| (*p, t(p.label()))).collect();
                let mut picker_preset = match state.export.preset {
                    ExportPreset::Audio(_) => ExportPreset::Audio(AudioFormat::Mp3),
                    ExportPreset::Size(_) => ExportPreset::Size(SizeTarget::DEFAULT),
                    other => other,
                };
                if segmented(ui, theme, "export_preset", &mut picker_preset, &options, 76.0).is_some() {
                    state.export.preset = match picker_preset {
                        ExportPreset::Audio(_) => match state.export.preset {
                            ExportPreset::Audio(fmt) => ExportPreset::Audio(fmt),
                            _ => ExportPreset::Audio(AudioFormat::Mp3),
                        },
                        ExportPreset::Size(_) => ExportPreset::Size(state.export.size_target),
                        other => other,
                    };
                }
            });
            if state.export.preset != prev_preset || state.export.preset != state.export.last_preset {
                if state.export.preset == ExportPreset::Vertical {
                    state.export.crop_aspect = CropAspect::Vertical9x16;
                    state.export.crop = Some(CropRect::default_for_aspect(
                        state.orig_width,
                        state.orig_height,
                        CropAspect::Vertical9x16,
                    ));
                } else if state.export.last_preset == ExportPreset::Vertical {
                    // Leaving TikTok & Shorts takes its 9:16 frame and blurred fill with
                    // it, so the clip is back to its own shape.
                    if state.export.crop_aspect == CropAspect::Vertical9x16 {
                        state.export.crop = None;
                        state.export.crop_aspect = CropAspect::Free;
                    }
                    state.export.effects.vertical_fill = false;
                }
                state.export.last_preset = state.export.preset;
            } else if state.export.preset == ExportPreset::Vertical && state.export.crop.is_none() && !state.export.effects.vertical_fill {
                state.export.crop_aspect = CropAspect::Vertical9x16;
                state.export.crop = Some(CropRect::default_for_aspect(
                    state.orig_width,
                    state.orig_height,
                    CropAspect::Vertical9x16,
                ));
            }

            ui.add_space(4.0);
            ui.label(RichText::new(t(state.export.preset.description())).size(12.0).color(theme.on_surface_variant));

            if state.export.preset == ExportPreset::Vertical {
                ui.add_space(4.0);
                let mut fill = state.export.effects.vertical_fill;
                segmented(ui, theme, "vertical_fill", &mut fill, &[(false, t("Crop to fit")), (true, t("Blurred background"))], 130.0);
                if fill != state.export.effects.vertical_fill {
                    state.export.effects.vertical_fill = fill;
                    // The whole picture is kept, so the crop frame goes away (and comes back).
                    if fill {
                        state.export.crop = None;
                    }
                }
                if fill {
                    hint(ui, theme, t("The whole picture in the middle, a blurred copy above and below."));
                }
            }

            if let ExportPreset::Size(_) = state.export.preset {
                ui.add_space(6.0);
                size_target_controls(ui, theme, state);
            }

            if let ExportPreset::Audio(current_fmt) = state.export.preset {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for &fmt in &AudioFormat::ALL {
                        let sel = current_fmt == fmt;
                        if m3_chip(ui, theme, fmt.label(), sel).clicked() {
                            state.export.preset = ExportPreset::Audio(fmt);
                        }
                    }
                });
            }

            ui.add_space(8.0);

            ui.horizontal(|ui| {
                let w = (ui.available_width() - 60.0).clamp(140.0, 320.0);
                crate::gui::components::text_field::m3_text_field(
                    ui,
                    theme,
                    &mut state.export.name,
                    crate::gui::components::text_field::TextFieldOpts {
                        hint: t("File name (automatic)"),
                        width: Some(w),
                        ..Default::default()
                    },
                );
                ui.label(RichText::new(format!(".{}", state.export.preset.extension())).monospace().size(12.0).color(theme.outline));
            });
        });

        ui.add_space(6.0);

        // 2. Crop section
        let crop_id = ui.id().with("section_crop");
        let is_video = !matches!(state.export.preset, ExportPreset::Audio(_));
        let crop_active = is_video && state.export.crop.is_some();
        let crop_badge = if crop_active { t(state.export.crop_aspect.label()) } else { t("Off") };
        collapsible_section(ui, theme, crop_id, IconKind::Scissors, &t("Crop"), Some(crop_badge), crop_active, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let mut crop_on = is_video && state.export.crop.is_some();
                if m3_switch_labeled(ui, theme, &mut crop_on, t("Crop")).changed() {
                    if crop_on {
                        let aspect = if state.export.preset == ExportPreset::Vertical {
                            CropAspect::Vertical9x16
                        } else {
                            state.export.crop_aspect
                        };
                        state.export.crop_aspect = aspect;
                        state.export.crop = Some(CropRect::default_for_aspect(
                            state.orig_width,
                            state.orig_height,
                            aspect,
                        ));
                    } else if state.export.preset != ExportPreset::Vertical {
                        state.export.crop = None;
                    }
                }
                if is_video && state.export.crop.is_some() {
                    for aspect in CropAspect::ALL {
                        let sel = state.export.crop_aspect == aspect;
                        let chip_text = t(aspect.label());
                        if m3_chip(ui, theme, chip_text, sel).clicked() {
                            state.export.crop_aspect = aspect;
                            if let Some(c) = state.export.crop.as_mut() {
                                *c = c.adjust_to_aspect(state.orig_width, state.orig_height, aspect);
                            }
                        }
                    }
                    if m3_small_button(ui, theme, t("Reset")).clicked() {
                        state.export.crop = Some(CropRect::default_for_aspect(
                            state.orig_width,
                            state.orig_height,
                            state.export.crop_aspect,
                        ));
                    }
                }
            });
        });

        ui.add_space(6.0);

        // 3. Text & media section
        let overlays_id = ui.id().with("section_overlays");
        let overlay_count = state.export.overlays.len();
        let overlay_badge = if overlay_count > 0 { Some(format!("{}", overlay_count)) } else { None };
        let overlay_force = state.export.selected.is_some();
        collapsible_section(
            ui,
            theme,
            overlays_id,
            IconKind::Pencil,
            &t("Text & media"),
            overlay_badge.as_deref(),
            overlay_force,
            |ui| {
                overlays::render_export_panel_overlays(ui, theme, state);
            },
        );

        ui.add_space(6.0);

        // 4. Audio section
        let audio_id = ui.id().with("section_audio");
        let mic_str;
        let is_gif = !state.export.preset.has_audio_option() && !matches!(state.export.preset, ExportPreset::Audio(_));
        let audio_badge: Option<&str> = if is_gif {
            Some(t("Muted (GIF)"))
        } else if state.audio_tracks == 0 {
            Some(t("No sound"))
        } else if !state.export.audio.tracks.is_empty() {
            // Only the tracks changed from their default, e.g. "Game & desktop 50% · Chat & music off".
            mic_str = state
                .export
                .audio
                .tracks
                .iter()
                .filter(|tr| !tr.enabled || (tr.volume - 1.0).abs() >= 0.005)
                .map(|tr| {
                    let label = crate::tracks::track_label(&tr.name);
                    if tr.enabled {
                        format!("{} {:.0}%", label, tr.volume * 100.0)
                    } else {
                        format!("{} {}", label, t("off"))
                    }
                })
                .collect::<Vec<_>>()
                .join(" · ");
            (!mic_str.is_empty()).then_some(mic_str.as_str())
        } else if state.audio_tracks > 1 && state.export.audio.mic {
            mic_str = format!("Mic {:.0}%", state.export.audio.mic_volume * 100.0);
            Some(&mic_str)
        } else {
            None
        };
        let fx_badge = (!state.export.effects.is_plain()).then(|| t("On"));
        collapsible_section(ui, theme, egui::Id::new("export_fx_section"), IconKind::Scissors, &t("Effects"), fx_badge, false, |ui| {
            effects_body(ui, theme, state)
        });
        // The sound panel of the new interface shows the same controls; don't repeat them.
        if mixer_shown(ui.ctx()) {
            return;
        }
        collapsible_section(
            ui,
            theme,
            audio_id,
            IconKind::Audio,
            &t("Audio"),
            audio_badge,
            false,
            |ui| {
                if is_gif {
                    ui.label(RichText::new(t("GIF exports have no audio.")).size(12.0).color(theme.outline));
                } else {
                    let silent = state.silent_tracks.lock().map(|s| s.clone()).unwrap_or_default();
                    audio_row(ui, theme, &mut state.export.audio, state.audio_tracks, &state.track_names, &silent);
                }
            },
        );
    });
}

/// "Send to Discord" through the webhook set in Settings > Services.
/// Never disabled for big files: automatically uses send_or_shrink.
fn discord_button(ui: &mut egui::Ui, theme: &MonetTheme, path: &std::path::Path, bytes: u64, duration: f64) {
    let webhook = webhook_url();
    if webhook.is_empty() {
        return;
    }
    match crate::discord::state_for(path) {
        Some(crate::discord::SendState::Shrinking) => {
            ui.label(RichText::new(t("Shrinking for Discord...")).size(12.0).color(theme.primary));
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        Some(crate::discord::SendState::Sending) => {
            ui.label(RichText::new(t("Sending to Discord...")).size(12.0).color(theme.primary));
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        Some(crate::discord::SendState::Sent) => {
            ui.label(RichText::new(t("Sent to Discord")).size(12.0).color(theme.success));
        }
        Some(crate::discord::SendState::Failed(e)) => {
            ui.label(RichText::new(format!("{} {}", t("Discord:"), e)).size(12.0).color(theme.error));
        }
        None => {
            let hint = if bytes > crate::discord::MAX_BYTES {
                t("Over 10 MB: the clip is shrunk with the Discord preset, then sent.")
            } else {
                t("Uploads the clip to your Discord channel.")
            };
            if m3_small_button(ui, theme, t("Send to Discord")).on_hover_text(hint).clicked() {
                crate::discord::send_or_shrink(path.to_path_buf(), webhook, duration);
            }
        }
    }
}

pub(super) use crate::gui::views::share_menu::webhook_url;

fn start_export_req(state: &mut PlayerState, preset: ExportPreset, output: PathBuf) {
    state.pause();
    let overlays = state.export.overlays.clone();
    let req = ExportRequest { effects: state.export.effects.clone(),
        input: state.video_path.clone(),
        start: state.trim_start.as_secs_f64(),
        end: state.trim_end.as_secs_f64(),
        preset,
        audio: if preset == ExportPreset::Gif { AudioMix::muted() } else { state.export.audio.clone() },
        output,
        crop: if matches!(preset, ExportPreset::Audio(_)) { None } else { state.export.crop },
        overlays,
    };
    state.export.job = Some(export::start(req));
}

fn start_export(state: &mut PlayerState) {
    start_export_req(state, state.export.preset, output_path(state));
}

/// Exports the selection with the Discord preset (under 10 MB) and sends it when done.
pub fn export_for_discord(state: &mut PlayerState) {
    if state.export.job.as_ref().is_some_and(|j| j.is_running()) {
        return;
    }
    state.export.post_action = PostExportAction::Discord;
    state.export.send_to_discord = true;
    crate::discord::mark_shrinking(&state.video_path);
    let output = export::share_output(&state.video_path, ExportPreset::Discord);
    start_export_req(state, ExportPreset::Discord, output);
}

/// Exports the selection and uploads to Streamable when done.
pub fn export_for_streamable(state: &mut PlayerState) {
    if state.export.job.as_ref().is_some_and(|j| j.is_running()) {
        return;
    }
    let selection_secs = state.trim_end.saturating_sub(state.trim_start).as_secs_f64();
    if selection_secs > crate::streamable::MAX_DURATION_SECS {
        crate::streamable::mark_failed(
            &state.video_path,
            "Clip is longer than Streamable's 10-minute limit, trim it first",
        );
        return;
    }
    let clip_secs = state.duration.as_secs_f64().max(0.001);
    let estimated_bytes = (state.file_size_bytes as f64 * (selection_secs / clip_secs)) as u64;
    let preset = if estimated_bytes > crate::streamable::MAX_BYTES {
        ExportPreset::Streamable
    } else {
        state.export.preset
    };
    state.export.post_action = PostExportAction::Streamable;
    crate::streamable::mark_shrinking(&state.video_path);
    let output = export::share_output(&state.video_path, preset);
    start_export_req(state, preset, output);
}

/// Exports the selection and starts live share when done.
pub fn export_for_live_share(state: &mut PlayerState) {
    if state.export.job.as_ref().is_some_and(|j| j.is_running()) {
        return;
    }
    state.export.post_action = PostExportAction::LiveShare;
    start_export(state);
}

/// Exports the selection and copies the file path to clipboard when done.
pub fn export_for_copy_path(state: &mut PlayerState) {
    if state.export.job.as_ref().is_some_and(|j| j.is_running()) {
        return;
    }
    state.export.post_action = PostExportAction::CopyPath;
    start_export(state);
}
