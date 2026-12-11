//! Exports keep running after the trimmer closes. This small card shows them on every
//! page and runs what was to follow (the notification, a Discord send, ...) when they end.

use eframe::egui::{self, Color32, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};
use std::path::PathBuf;
use std::time::Duration;

use crate::export::{ExportJob, ExportState};
use crate::gui::components::icon::{draw_vector_icon, IconKind};
use crate::gui::i18n::t;
use crate::gui::theme::{M3Shapes, MonetTheme};
use crate::gui::views::player_view::PlayerState;
use crate::gui::views::trimmer::export_panel::{after_export, after_export_failed, PostExportAction};

/// How long a finished export stays on the card.
const KEEP_SECS: f64 = 8.0;

struct BackgroundExport {
    job: ExportJob,
    name: String,
    source: PathBuf,
    action: PostExportAction,
    /// The selection it exports, so reopening the trimmer shows it again.
    trim: (Duration, Duration),
    /// When it ended (egui time), and the clip it saved if it is one to open.
    ended: Option<(f64, Result<Option<PathBuf>, ()>)>,
}

#[derive(Default)]
pub struct BackgroundExports {
    items: Vec<BackgroundExport>,
}

/// What the user clicked on the card.
pub enum Opened {
    /// A saved clip.
    Clip(PathBuf),
    /// A running export, to show again in its trimmer.
    Running(ResumedExport),
}

pub struct ResumedExport(BackgroundExport);

impl ResumedExport {
    /// Reopens the clip in the trimmer with the export still attached, so its progress
    /// and Cancel button show there. Gives the export back if the clip can't be opened.
    pub fn into_player(self) -> Result<PlayerState, Self> {
        let Some(mut player) = PlayerState::new(self.0.source.clone()) else { return Err(self) };
        let item = self.0;
        (player.trim_start, player.trim_end) = item.trim;
        player.export.job = Some(item.job);
        player.export.post_action = item.action;
        Ok(player)
    }
}

impl BackgroundExports {
    /// Takes over a still running export from a trimmer that is closing.
    pub fn adopt(&mut self, player: &mut PlayerState) {
        if !player.export.job.as_ref().is_some_and(|j| j.is_running()) {
            return;
        }
        let Some(job) = player.export.job.take() else { return };
        self.items.push(BackgroundExport {
            job,
            name: player.video_path.file_stem().unwrap_or_default().to_string_lossy().to_string(),
            source: player.video_path.clone(),
            action: player.export.take_action(),
            trim: (player.trim_start, player.trim_end),
            ended: None,
        });
    }

    /// Takes back an export that could not be shown in the trimmer.
    pub fn restore(&mut self, resumed: ResumedExport) {
        self.items.push(resumed.0);
    }

    /// Follows the exports and draws the card in the bottom-left corner of `area`.
    /// Returns what the user clicked, to open it in the trimmer.
    pub fn show(&mut self, ctx: &egui::Context, theme: &MonetTheme, area: Rect) -> Option<Opened> {
        let now = ctx.input(|i| i.time);
        for item in &mut self.items {
            if item.ended.is_some() {
                continue;
            }
            match item.job.state() {
                ExportState::Done { path, .. } => {
                    let open = (!crate::export::is_share_temp(&path)).then(|| path.clone());
                    let duration = item.trim.1.saturating_sub(item.trim.0).as_secs_f64();
                    after_export(ctx, item.action, &item.source, path, duration);
                    item.ended = Some((now, Ok(open)));
                }
                ExportState::Failed(e) => {
                    after_export_failed(item.action, &item.source, &e);
                    item.ended = Some((now, Err(())));
                }
                ExportState::Cancelled => item.ended = Some((now - KEEP_SECS, Err(()))),
                ExportState::Running { .. } => {}
            }
        }
        self.items.retain(|i| i.ended.as_ref().map_or(true, |(at, _)| now - at < KEEP_SECS));
        if self.items.is_empty() {
            return None;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));

        let width = 300.0_f32.min(area.width() - 32.0);
        let row_h = 46.0;
        let height = row_h * self.items.len() as f32 + 34.0;
        let min = Pos2::new(area.left() + 16.0, area.bottom() - 16.0 - height);
        let mut clicked = None;
        let mut cancel = None;

        egui::Area::new(Id::new("lapse_background_exports"))
            .order(egui::Order::Foreground)
            .fixed_pos(min)
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
                let p = ui.painter();
                p.rect_filled(r.translate(Vec2::new(0.0, 4.0)), M3Shapes::MEDIUM, Color32::from_black_alpha(60));
                p.rect_filled(r, M3Shapes::MEDIUM, theme.surface_container_highest);
                p.rect_stroke(r, M3Shapes::MEDIUM, Stroke::new(1.0_f32, theme.outline_variant));
                p.text(
                    r.min + Vec2::new(14.0, 17.0),
                    egui::Align2::LEFT_CENTER,
                    t("Exports"),
                    FontId::proportional(12.0),
                    theme.on_surface_variant,
                );

                for (idx, item) in self.items.iter().enumerate() {
                    let row = Rect::from_min_size(r.min + Vec2::new(0.0, 30.0 + idx as f32 * row_h), Vec2::new(width, row_h));
                    let (status, color, fraction) = match (&item.ended, item.job.state()) {
                        (Some((_, Ok(Some(_)))), _) => (t("Saved").to_string(), theme.success, 1.0),
                        (Some((_, Ok(None))), _) => (t("Done").to_string(), theme.success, 1.0),
                        (Some((_, Err(()))), _) => (t("Export failed").to_string(), theme.error, 1.0),
                        (None, ExportState::Running { fraction, .. }) => {
                            (format!("{} {:.0}%", t("Exporting"), fraction * 100.0), theme.primary, fraction)
                        }
                        (None, _) => (String::new(), theme.primary, 0.0),
                    };
                    let icon = match &item.ended {
                        Some((_, Ok(_))) => IconKind::Check,
                        Some((_, Err(()))) => IconKind::Close,
                        None => IconKind::Scissors,
                    };
                    draw_vector_icon(p, Pos2::new(row.left() + 22.0, row.top() + 15.0), 14.0, icon, color);
                    let name = p.layout(item.name.clone(), FontId::proportional(12.5), theme.on_surface, width - 120.0);
                    let name_rect = name.rect;
                    p.galley(Pos2::new(row.left() + 38.0, row.top() + 15.0 - name_rect.height() / 2.0), name, theme.on_surface);
                    // A running export gets a cancel button at the right end of its row.
                    let running = item.ended.is_none();
                    let cancel_rect = Rect::from_center_size(Pos2::new(row.right() - 22.0, row.top() + 15.0), Vec2::splat(22.0));
                    let status_right = if running { cancel_rect.left() - 6.0 } else { row.right() - 14.0 };
                    p.text(
                        Pos2::new(status_right, row.top() + 15.0),
                        egui::Align2::RIGHT_CENTER,
                        status,
                        FontId::proportional(12.0),
                        color,
                    );
                    let track = Rect::from_min_size(Pos2::new(row.left() + 38.0, row.top() + 30.0), Vec2::new(width - 52.0, 4.0));
                    p.rect_filled(track, 2.0, theme.surface_container);
                    p.rect_filled(
                        Rect::from_min_size(track.min, Vec2::new(track.width() * fraction.clamp(0.0, 1.0), 4.0)),
                        2.0,
                        color,
                    );

                    let mut click_rect = row;
                    if running {
                        click_rect.max.x = cancel_rect.left() - 2.0;
                        let cancel_resp = ui
                            .interact(cancel_rect, Id::new("lapse_background_export_cancel").with(idx), Sense::click())
                            .on_hover_text(t("Cancel"));
                        let bg = if cancel_resp.hovered() { theme.error.gamma_multiply(0.2) } else { theme.surface_container };
                        p.circle_filled(cancel_rect.center(), 11.0, bg);
                        draw_vector_icon(p, cancel_rect.center(), 11.0, IconKind::Close, theme.error);
                        if cancel_resp.clicked() {
                            cancel = Some(idx);
                        }
                    }
                    let resp = ui.interact(click_rect, Id::new("lapse_background_export").with(idx), Sense::click());
                    let opens = matches!(&item.ended, None | Some((_, Ok(Some(_)))));
                    if opens && resp.on_hover_text(t("Open in the trimmer")).clicked() {
                        clicked = Some(idx);
                    }
                }
            });

        if let Some(idx) = cancel {
            self.items[idx].job.cancel();
            return None;
        }
        let item = self.items.remove(clicked?);
        match &item.ended {
            Some((_, Ok(Some(path)))) => Some(Opened::Clip(path.clone())),
            _ => Some(Opened::Running(ResumedExport(item))),
        }
    }
}
