//! "Your week" card on the home page: clips of the last 7 days, the most played game,
//! the longest clip, and how that compares with the week before.

use eframe::egui::{self, RichText};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crate::clip_index::ClipMetadata;
use crate::gui::components::button::m3_small_button;
use crate::gui::components::card::m3_card;
use crate::gui::i18n::t;
use crate::gui::theme::MonetTheme;

const WEEK: Duration = Duration::from_secs(7 * 86400);

#[derive(Debug, PartialEq)]
pub struct WeekSummary {
    pub clips: usize,
    pub previous_week: usize,
    pub seconds: f64,
    pub megabytes: f64,
    /// Game with the most clips, and how many (clips not sorted into a game folder don't count).
    pub top_game: Option<(String, usize)>,
    /// (clip, length in seconds)
    pub longest: Option<(PathBuf, String, f64)>,
}

/// Clips saved in the 7 days before `now`, or None when there are none.
pub fn summarize(clips: &[ClipMetadata], now: SystemTime) -> Option<WeekSummary> {
    let age = |c: &ClipMetadata| now.duration_since(c.modified_time).unwrap_or_default();
    let week: Vec<&ClipMetadata> = clips.iter().filter(|c| age(c) < WEEK).collect();
    if week.is_empty() {
        return None;
    }
    let previous_week = clips.iter().filter(|c| (WEEK..WEEK * 2).contains(&age(c))).count();

    let mut games: Vec<(String, usize)> = Vec::new();
    for c in &week {
        if c.game_tag.is_empty() || c.game_tag == "Gameplay" {
            continue;
        }
        match games.iter_mut().find(|(g, _)| *g == c.game_tag) {
            Some((_, n)) => *n += 1,
            None => games.push((c.game_tag.clone(), 1)),
        }
    }
    // Most clips first; on a tie the game seen first (the newest clips) wins.
    let top_game = games.into_iter().fold(None, |best: Option<(String, usize)>, g| match &best {
        Some((_, n)) if *n >= g.1 => best,
        _ => Some(g),
    });
    let longest = week
        .iter()
        .max_by(|a, b| a.duration_secs.total_cmp(&b.duration_secs))
        .filter(|c| c.duration_secs > 0.0)
        .map(|c| (c.path.clone(), c.name.clone(), c.duration_secs));

    Some(WeekSummary {
        clips: week.len(),
        previous_week,
        seconds: week.iter().map(|c| c.duration_secs.max(0.0)).sum(),
        megabytes: week.iter().map(|c| c.size_mb).sum(),
        top_game,
        longest,
    })
}

fn length(secs: f64) -> String {
    let s = secs.round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Draws the card; false when there were no clips this week (nothing drawn).
pub fn render(ui: &mut egui::Ui, theme: &MonetTheme, clips: &[ClipMetadata]) -> bool {
    let Some(w) = summarize(clips, SystemTime::now()) else { return false };
    m3_card(ui, theme, |ui| body(ui, theme, &w, true));
    true
}

/// The same without its card and title, for a card that has its own.
pub fn render_stats(ui: &mut egui::Ui, theme: &MonetTheme, clips: &[ClipMetadata]) -> bool {
    let Some(w) = summarize(clips, SystemTime::now()) else { return false };
    body(ui, theme, &w, false);
    true
}

fn body(ui: &mut egui::Ui, theme: &MonetTheme, w: &WeekSummary, title: bool) {
        ui.horizontal_wrapped(|ui| {
            if title {
                ui.label(RichText::new(t("Your last 7 days")).size(16.0).strong().color(theme.on_surface));
            }
            let diff = w.clips as i64 - w.previous_week as i64;
            let (text, color) = match diff {
                d if d > 0 => (format!("+{} {}", d, t("vs. the week before")), theme.success),
                d if d < 0 => (format!("{} {}", d, t("vs. the week before")), theme.on_surface_variant),
                _ => (t("same as the week before").to_string(), theme.on_surface_variant),
            };
            if w.previous_week > 0 || diff != 0 {
                ui.label(RichText::new(text).size(12.0).color(color));
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 28.0;
            let stat = |ui: &mut egui::Ui, big: String, small: &str| {
                // Unwrapped, so a narrow card moves a whole figure to the next line
                // instead of breaking a game name into one letter per line. The wrapped
                // row can't see how wide a nested column is, so measure it first.
                let wide = |text: &str, size: f32| ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(size), theme.primary).size().x;
                let need = wide(&big, 22.0).max(wide(small, 12.0));
                let used = ui.cursor().left() - ui.max_rect().left();
                if used > 1.0 && used + need > ui.max_rect().width() {
                    ui.end_row();
                }
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(RichText::new(big).size(22.0).strong().color(theme.primary)).wrap(false));
                    ui.add(egui::Label::new(RichText::new(small).size(12.0).color(theme.on_surface_variant)).wrap(false));
                });
            };
            stat(ui, w.clips.to_string(), t("clips"));
            stat(ui, length(w.seconds), t("of gameplay"));
            let size = if w.megabytes >= 1024.0 { format!("{:.1} GB", w.megabytes / 1024.0) } else { format!("{:.0} MB", w.megabytes) };
            stat(ui, size, t("on disk"));
            if let Some((game, n)) = &w.top_game {
                stat(ui, game.clone(), &format!("{} ({} {})", t("most played"), n, t("clips")));
            }
        });
        if let Some((path, name, secs)) = &w.longest {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{} {} ({})", t("Longest clip:"), name, length(*secs))).size(12.5).color(theme.on_surface));
                if m3_small_button(ui, theme, t("Open")).clicked() {
                    // The app polls this request file and opens the clip in the trimmer.
                    let _ = std::fs::write(crate::utils::open_request_path(), path.to_string_lossy().as_bytes());
                }
            });
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(name: &str, game: &str, secs: f64, days_ago: f64, now: SystemTime) -> ClipMetadata {
        ClipMetadata {
            path: PathBuf::from(format!("/c/{}", name)),
            name: name.into(),
            size_mb: 100.0,
            thumb_path: PathBuf::new(),
            game_tag: game.into(),
            created_str: String::new(),
            duration_str: String::new(),
            duration_secs: secs,
            modified_time: now - Duration::from_secs_f64(days_ago * 86400.0),
        }
    }

    #[test]
    fn counts_the_last_week_and_compares() {
        let now = SystemTime::now();
        let clips = vec![
            clip("a.mp4", "Deadlock", 30.0, 0.5, now),
            clip("b.mp4", "Deadlock", 300.0, 2.0, now),
            clip("c.mp4", "Hades II", 60.0, 3.0, now),
            clip("d.mp4", "Gameplay", 90.0, 6.9, now),
            clip("e.mp4", "Hades II", 60.0, 8.0, now),
            clip("f.mp4", "Hades II", 60.0, 20.0, now),
        ];
        let w = summarize(&clips, now).unwrap();
        assert_eq!(w.clips, 4);
        assert_eq!(w.previous_week, 1);
        assert_eq!(w.seconds, 480.0);
        assert_eq!(w.megabytes, 400.0);
        assert_eq!(w.top_game, Some(("Deadlock".to_string(), 2)));
        assert_eq!(w.longest.as_ref().map(|l| l.1.as_str()), Some("b.mp4"));
        assert_eq!(length(480.0), "8:00");
        assert_eq!(length(3725.0), "1:02:05");
    }

    #[test]
    fn nothing_this_week_means_no_card() {
        let now = SystemTime::now();
        assert_eq!(summarize(&[clip("x.mp4", "Deadlock", 30.0, 9.0, now)], now), None);
        // Only unsorted clips: no "most played".
        let w = summarize(&[clip("y.mp4", "Gameplay", 30.0, 1.0, now)], now).unwrap();
        assert_eq!(w.top_game, None);
    }
}
