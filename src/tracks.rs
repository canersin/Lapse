//! Per-track metadata for recorded audio tracks in a clip: an array of track identifier
//! strings, e.g. ["mix", "game", "mic"]. Kept as `<clip name>.tracks.json` in the hidden
//! thumbnails folder, and written into the video itself as each track's name, so it
//! survives the clip being moved. (Older clips have the file next to them; it is moved
//! into the hidden folder when the clip is next opened.)

use std::path::{Path, PathBuf};

pub const TRACK_GAME: &str = "game";
pub const TRACK_CHAT: &str = "chat";
pub const TRACK_MIC: &str = "mic";
/// All the other tracks mixed, first in the file for players and Discord.
pub const TRACK_MIX: &str = "mix";

/// Returns the path to the sidecar file next to the clip video file.
pub fn path_for_clip(video: &Path) -> PathBuf {
    let filename = video.file_name().unwrap_or_default().to_string_lossy();
    video.with_file_name(format!("{}.tracks.json", filename))
}

/// Fallback path in thumb directory (like markers).
pub fn path_for_thumb(save_path: &Path, video: &Path) -> PathBuf {
    let name = video.file_name().unwrap_or_default().to_string_lossy();
    crate::clip_index::thumb_dir(save_path).join(format!("{}.tracks.json", name))
}

/// Saves the track names for a clip in the (hidden) thumbnails directory.
pub fn save(save_path: &Path, video: &Path, tracks: &[String]) {
    if tracks.is_empty() {
        return;
    }
    let thumb_sidecar = path_for_thumb(save_path, video);
    if let Some(parent) = thumb_sidecar.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_vec(tracks) {
        let _ = std::fs::write(&thumb_sidecar, &json);
    }
}

/// Moves the track-name files older versions left next to clips into the hidden
/// thumbnails folder, so the clips folders only hold videos. Nothing is deleted.
pub fn tidy(save_path: &Path) {
    fn walk(root: &Path, dir: &Path, depth: usize) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() && depth < 3 && !name.starts_with('.') {
                walk(root, &p, depth + 1);
            } else if let Some(video_name) = name.strip_suffix(".tracks.json").filter(|v| !name.starts_with('.') && [".mp4", ".mkv", ".mov", ".webm"].iter().any(|x| v.ends_with(x))) {
                let hidden = path_for_thumb(root, &dir.join(video_name));
                if let Some(parent) = hidden.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::rename(&p, &hidden);
            }
        }
    }
    walk(save_path, save_path, 0);
}

/// Loads track identifiers for a clip.
/// If no sidecar file exists, falls back to default track assignment based on track_count:
/// 0 => []
/// 1 => ["game"]
/// 2 => ["game", "mic"]
/// 3 => ["game", "chat", "mic"]
pub fn load_for(video: &Path, track_count: usize) -> Vec<String> {
    // 1. Older clips: next to the clip. Moved into the hidden folder, so the clips
    // folder only holds videos.
    let p1 = path_for_clip(video);
    if let Ok(data) = std::fs::read(&p1) {
        if let Ok(list) = serde_json::from_slice::<Vec<String>>(&data) {
            if !list.is_empty() {
                // The clips folder's hidden folder: one up for clips in a game's folder.
                let parent = video.parent();
                let dir = [parent.and_then(|p| p.parent()), parent].into_iter().flatten().find(|d| d.join(".thumbnails").is_dir()).or(parent);
                if let Some(dir) = dir {
                    let hidden = path_for_thumb(dir, video);
                    if std::fs::create_dir_all(dir.join(".thumbnails")).is_ok() && std::fs::rename(&p1, &hidden).is_err() {
                        eprintln!("[tracks] could not move {}", p1.display());
                    }
                }
                return list;
            }
        }
    }
    // 2. Try <clip>.tracks.json (without .mp4 extension)
    let p2 = video.with_extension("tracks.json");
    if p2 != p1 {
        if let Ok(data) = std::fs::read(&p2) {
            if let Ok(list) = serde_json::from_slice::<Vec<String>>(&data) {
                if !list.is_empty() {
                    return list;
                }
            }
        }
    }
    // 3. Try in thumb dir
    let candidates = [video.parent(), video.parent().and_then(|p| p.parent())];
    for dir in candidates.into_iter().flatten() {
        let p3 = path_for_thumb(dir, video);
        if let Ok(data) = std::fs::read(&p3) {
            if let Ok(list) = serde_json::from_slice::<Vec<String>>(&data) {
                if !list.is_empty() {
                    return list;
                }
            }
        }
    }

    // 4. The names written into the video (a clip moved without its folder).
    let inside = names_in_video(video);
    if !inside.is_empty() && (track_count == 0 || inside.len() == track_count) {
        return inside;
    }

    // 5. A trimmed copy made before exports kept the names: use the original clip's.
    if let Some(original) = untrimmed(video) {
        let list = load_for(&original, 0);
        if !list.is_empty() && (track_count == 0 || list.len() == track_count) {
            return list;
        }
    }
    // Default fallback based on track_count:
    default_tracks_for_count(track_count)
}

/// "Clip_trim_015005.mp4" -> "Clip.mp4": the clip a trimmer export was cut from.
fn untrimmed(video: &Path) -> Option<PathBuf> {
    let stem = video.file_stem()?.to_str()?;
    let (base, stamp) = stem.rsplit_once("_trim_")?;
    if stamp.len() != 6 || !stamp.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let ext = video.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
    Some(video.with_file_name(format!("{}.{}", base, ext)))
}

/// The name each track has inside the video: what players show (VLC, mpv). Also how the
/// names come back for a clip moved without its hidden folder.
fn written_name(track: &str) -> String {
    match track {
        TRACK_MIX => "All sounds".to_string(),
        TRACK_GAME => "Game & desktop".to_string(),
        TRACK_CHAT => "Chat & music".to_string(),
        TRACK_MIC => "Microphone".to_string(),
        other => other.to_string(),
    }
}

fn from_written_name(name: &str) -> String {
    match name {
        "All sounds" => TRACK_MIX.to_string(),
        "Game & desktop" => TRACK_GAME.to_string(),
        "Chat & music" => TRACK_CHAT.to_string(),
        "Microphone" => TRACK_MIC.to_string(),
        other => other.to_string(),
    }
}

/// Track names read back from the video, when every track has one of Lapse's names.
fn names_in_video(video: &Path) -> Vec<String> {
    let Ok(out) = crate::utils::ffprobe_cmd()
        .args(["-v", "error", "-select_streams", "a", "-show_entries", "stream_tags=handler_name", "-of", "csv=p=0"])
        .arg(video)
        .output()
    else {
        return Vec::new();
    };
    let names: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(|l| from_written_name(l.trim())).collect();
    let known = |n: &String| [TRACK_MIX, TRACK_GAME, TRACK_CHAT, TRACK_MIC].contains(&n.as_str()) || n.starts_with("app:");
    if names.len() > 1 && names.iter().all(known) {
        names
    } else {
        Vec::new()
    }
}

/// Writes the track names into the video (a quick copy, nothing is encoded again).
pub fn write_into_video(video: &Path, tracks: &[String]) {
    if tracks.len() < 2 {
        return;
    }
    let name = video.file_name().unwrap_or_default().to_string_lossy();
    let tmp = video.with_file_name(format!(".{}.names.mp4", name));
    let mut cmd = crate::utils::ffmpeg_cmd();
    cmd.args(["-y", "-loglevel", "error", "-i"]).arg(video).args(["-map", "0", "-c", "copy"]);
    for (i, t) in tracks.iter().enumerate() {
        cmd.arg(format!("-metadata:s:a:{i}")).arg(format!("handler_name={}", written_name(t)));
    }
    let ok = cmd.arg(&tmp).status().is_ok_and(|s| s.success());
    if !(ok && std::fs::rename(&tmp, video).is_ok()) {
        let _ = std::fs::remove_file(&tmp);
    }
}

pub fn default_tracks_for_count(track_count: usize) -> Vec<String> {
    match track_count {
        0 => Vec::new(),
        1 => vec![TRACK_GAME.into()],
        2 => vec![TRACK_GAME.into(), TRACK_MIC.into()],
        3 => vec![TRACK_GAME.into(), TRACK_CHAT.into(), TRACK_MIC.into()],
        // More tracks than Lapse's old fixed three: which is which can't be guessed.
        _ => (0..track_count).map(|i| format!("track_{}", i)).collect(),
    }
}

/// User-facing label for a track kind.
pub fn label_for_track(kind: &str) -> &'static str {
    match kind {
        TRACK_GAME => "Game & desktop",
        TRACK_CHAT => "Chat & music",
        TRACK_MIC => "Microphone",
        TRACK_MIX => "All sounds",
        _ => "Audio track",
    }
}

/// User-facing label for a track name, handling known kinds (translated) and "app:<name>".
pub fn track_label(name: &str) -> String {
    if let Some(app) = name.strip_prefix("app:") {
        #[cfg(not(windows))]
        if let Some(id) = crate::audio_apps::identity(app).filter(|i| !i.name.is_empty()) {
            return id.name;
        }
        let app = app.strip_suffix(".exe").or_else(|| app.strip_suffix(".EXE")).unwrap_or(app);
        let mut chars = app.chars();
        match chars.next() {
            None => String::new(),
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        }
    } else if let Some(n) = name.strip_prefix("track_").and_then(|n| n.parse::<usize>().ok()) {
        format!("{} {}", crate::gui::i18n::tr_any("Audio track"), n + 1)
    } else {
        crate::gui::i18n::tr_any(label_for_track(name)).to_string()
    }
}

/// For each audio track of `video`: true when it is an app track ("app:...") that stays
/// silent for the whole clip. An app on the list that never played (or isn't installed)
/// still gets a track; the trimmer hides those.
pub fn silent_app_tracks(video: &Path, tracks: &[String]) -> Vec<bool> {
    let mut silent = vec![false; tracks.len()];
    let apps: Vec<usize> = (0..tracks.len()).filter(|&i| tracks[i].starts_with("app:")).collect();
    if apps.is_empty() {
        return silent;
    }
    let graph: Vec<String> = apps.iter().enumerate().map(|(n, i)| format!("[0:a:{i}]volumedetect[o{n}]")).collect();
    let mut cmd = crate::utils::ffmpeg_cmd();
    cmd.args(["-nostdin", "-hide_banner", "-vn", "-i"]).arg(video).arg("-filter_complex").arg(graph.join(";"));
    for n in 0..apps.len() {
        cmd.args(["-map", &format!("[o{n}]"), "-f", "null", "-"]);
    }
    let Ok(out) = cmd.output() else { return silent };
    for (n, max) in parse_max_volumes(&String::from_utf8_lossy(&out.stderr)) {
        if let Some(&i) = apps.get(n) {
            // ffmpeg reports digital silence as -91 dB.
            silent[i] = max <= -90.0;
        }
    }
    silent
}

/// (filter index, max_volume dB) from ffmpeg volumedetect output.
fn parse_max_volumes(stderr: &str) -> Vec<(usize, f64)> {
    stderr
        .lines()
        .filter_map(|l| {
            let idx = l.split("Parsed_volumedetect_").nth(1)?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
            let db = l.split("max_volume:").nth(1)?.trim().trim_end_matches("dB").trim().parse().ok()?;
            Some((idx, db))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_max_volumes() {
        let s = "[Parsed_volumedetect_0 @ 0x1] max_volume: -91.0 dB\n[Parsed_volumedetect_1 @ 0x2] mean_volume: -30.2 dB\n[Parsed_volumedetect_1 @ 0x2] max_volume: -0.8 dB";
        assert_eq!(parse_max_volumes(s), vec![(0, -91.0), (1, -0.8)]);
    }

    #[test]
    fn test_default_tracks_fallback() {
        assert_eq!(default_tracks_for_count(0), Vec::<String>::new());
        assert_eq!(default_tracks_for_count(1), vec!["game"]);
        assert_eq!(default_tracks_for_count(2), vec!["game", "mic"]);
        assert_eq!(default_tracks_for_count(3), vec!["game", "chat", "mic"]);
    }

    #[test]
    fn test_save_and_load_tracks() {
        let temp_dir = std::env::temp_dir().join("lapse_test_tracks");
        let _ = std::fs::create_dir_all(&temp_dir);
        let clip_path = temp_dir.join("test_clip.mp4");
        let tracks = vec!["game".to_string(), "chat".to_string(), "mic".to_string()];

        save(&temp_dir, &clip_path, &tracks);

        let loaded = load_for(&clip_path, 3);
        assert_eq!(loaded, tracks);

        // Cleanup
        let _ = std::fs::remove_file(path_for_clip(&clip_path));
        let _ = std::fs::remove_file(path_for_thumb(&temp_dir, &clip_path));
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_track_labels() {
        assert_eq!(label_for_track(TRACK_GAME), "Game & desktop");
        assert_eq!(label_for_track(TRACK_CHAT), "Chat & music");
        assert_eq!(label_for_track(TRACK_MIC), "Microphone");
        assert_eq!(track_label(TRACK_GAME), "Game & desktop");
        assert_eq!(track_label(TRACK_CHAT), "Chat & music");
        assert_eq!(track_label(TRACK_MIC), "Microphone");
        assert_eq!(track_label("app:discord"), "Discord");
        assert_eq!(track_label("app:spotify"), "Spotify");
        assert_eq!(track_label("app:"), "");
        assert_eq!(track_label("other"), "Audio track");
        assert_eq!(track_label("track_3"), "Audio track 4");
        assert_eq!(default_tracks_for_count(5), vec!["track_0", "track_1", "track_2", "track_3", "track_4"]);
    }

    #[test]
    fn trimmed_copy_finds_its_original() {
        let p = std::path::Path::new("/c/Deadlock/Deadlock_2026-12-03_01-35-06_trim_015005_trim_161705.mp4");
        assert_eq!(super::untrimmed(p).unwrap(), std::path::Path::new("/c/Deadlock/Deadlock_2026-12-03_01-35-06_trim_015005.mp4"));
        assert!(super::untrimmed(std::path::Path::new("/c/Replay_2026-12-03.mp4")).is_none());
    }
}

#[cfg(test)]
mod mix_track {
    /// Needs ffmpeg: `cargo test mix_track -- --ignored`.
    #[test]
    #[ignore]
    fn names_go_into_the_video_and_exports_leave_the_mix_out() {
        let dir = std::env::temp_dir().join(format!("lapse-mixtrack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("Replay_test.mp4");
        // "All sounds" = the game tone; "game" = the same tone; "mic" = silence.
        let ok = crate::utils::ffmpeg_cmd()
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=320x240:d=3", "-f", "lavfi", "-i", "sine=f=440:d=3", "-f", "lavfi", "-i", "sine=f=440:d=3", "-f", "lavfi", "-i", "anullsrc=d=3"])
            .args(["-map", "0", "-map", "1", "-map", "2", "-map", "3", "-shortest", "-c:v", "libx264", "-c:a", "aac"])
            .arg(&clip)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let names: Vec<String> = ["mix", "game", "mic"].map(String::from).to_vec();
        super::write_into_video(&clip, &names);
        assert_eq!(super::names_in_video(&clip), names);
        // No file next to the clip; the names are found in the video.
        assert_eq!(super::load_for(&clip, 3), names);
        assert!(std::fs::read_dir(&dir).unwrap().count() == 1);

        // A Discord-size export mixes game and mic only: as loud as the tone, not twice.
        let loudness = |path: &std::path::Path| -> f64 {
            let out = crate::utils::ffmpeg_cmd().args(["-nostdin", "-i"]).arg(path).args(["-map", "0:a:0", "-af", "volumedetect", "-f", "null", "-"]).output().unwrap();
            let text = String::from_utf8_lossy(&out.stderr).to_string();
            text.lines().find_map(|l| l.split("max_volume:").nth(1)).and_then(|v| v.trim().trim_end_matches(" dB").parse().ok()).unwrap()
        };
        let out = dir.join("out.mp4");
        let job = crate::export::start(crate::export::ExportRequest {
            effects: Default::default(),
            input: clip.clone(),
            start: 0.0,
            end: 3.0,
            preset: crate::export::ExportPreset::Web,
            audio: crate::export::AudioMix::default(),
            output: out.clone(),
            crop: None,
            overlays: Vec::new(),
        });
        while job.is_running() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let (src, exported) = (loudness(&clip), loudness(&out));
        assert!((exported - src).abs() < 1.5, "source {src} dB, export {exported} dB");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
