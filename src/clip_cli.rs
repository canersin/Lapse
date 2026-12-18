//! Clip commands for scripts and the Steam Gaming Mode (Decky) plugin: list, look at,
//! trim, send and manage clips without the window. Every command prints `[OK] ...` or
//! `[ERROR] ...` as its last line, because the plugin reads the text.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::config::Config;
use crate::export::{AudioMix, CropAspect, CropRect, ExportPreset, ExportRequest, ExportState};
use crate::gui::views::trimmer::overlays::{Overlay, OverlayKind};

fn ok(msg: impl std::fmt::Display) -> anyhow::Result<bool> {
    println!("\x1b[1;32m[OK]\x1b[0m {}", msg);
    Ok(true)
}

fn fail(msg: impl std::fmt::Display) -> anyhow::Result<bool> {
    eprintln!("\x1b[1;31m[ERROR]\x1b[0m {}", msg);
    Ok(true)
}

/// Newest clips first: path, size, time, length and thumbnail.
pub fn clips_json(limit: usize) -> anyhow::Result<bool> {
    let cfg = Config::load()?;
    let mut entries: Vec<(PathBuf, std::fs::Metadata)> = std::fs::read_dir(&cfg.save_path)
        .map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.extension().is_some_and(|x| x == "mp4"))
        .filter_map(|p| p.metadata().ok().map(|m| (p, m)))
        .collect();
    let modified = |m: &std::fs::Metadata| {
        m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
    };
    entries.sort_by_key(|(_, m)| std::cmp::Reverse(modified(m)));
    let list: Vec<serde_json::Value> = entries
        .into_iter()
        .take(limit)
        .map(|(p, m)| {
            let thumb = crate::clip_index::thumb_path_for(&cfg.save_path, &p);
            serde_json::json!({
                "path": p,
                "name": p.file_name().unwrap_or_default().to_string_lossy(),
                "bytes": m.len(),
                "modified": modified(&m),
                "duration": crate::clip_index::probe_duration(&p),
                "thumb": if thumb.exists() { thumb.to_string_lossy().to_string() } else { String::new() },
            })
        })
        .collect();
    println!("{}", serde_json::to_string(&list)?);
    Ok(true)
}

/// `lapse info <clip>`: length, picture size and audio tracks as JSON.
pub fn info(args: &[String]) -> anyhow::Result<bool> {
    let Some(input) = args.first().map(PathBuf::from).filter(|p| p.is_file()) else {
        return fail("Usage: lapse info <clip>");
    };
    let (w, h) = crate::export::probe_video_dimensions(&input);
    let tracks: Vec<serde_json::Value> = track_names(&input)
        .iter()
        .map(|n| serde_json::json!({ "name": n, "label": crate::tracks::track_label(n) }))
        .collect();
    let favorite = Config::load().map(|c| crate::favorites::is_favorite(&c.save_path, &input)).unwrap_or(false);
    println!(
        "{}",
        serde_json::json!({ "duration": crate::clip_index::probe_duration(&input), "width": w, "height": h, "tracks": tracks, "favorite": favorite })
    );
    Ok(true)
}

fn track_names(input: &Path) -> Vec<String> {
    crate::tracks::load_for(input, crate::export::audio_stream_count(input))
}

/// `lapse frame <clip> <seconds> [width]`: one JPEG picture of the clip on stdout.
pub fn frame(args: &[String]) -> anyhow::Result<bool> {
    use std::io::Write;
    let (Some(input), Some(at)) = (args.first(), args.get(1).and_then(|s| s.parse::<f64>().ok())) else {
        eprintln!("Usage: lapse frame <clip> <seconds> [width]");
        return Ok(true);
    };
    let width = args.get(2).and_then(|s| s.parse::<u32>().ok()).unwrap_or(640).clamp(64, 1920);
    let out = crate::utils::ffmpeg_cmd()
        .args(["-nostdin", "-loglevel", "error", "-ss", &format!("{:.3}", at.max(0.0)), "-i", input])
        .args(["-vf", &format!("scale={}:-2", width), "-frames:v", "1", "-q:v", "4", "-f", "image2", "-c:v", "mjpeg", "-"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()?;
    if out.stdout.is_empty() {
        return fail(format!("No picture at {:.1} s", at));
    }
    std::io::stdout().write_all(&out.stdout)?;
    Ok(true)
}

/// What the trimmer would change besides the cut: crop, a caption and the sound.
#[derive(Debug, Default, PartialEq)]
struct Edits {
    crop: Option<CropAspect>,
    text: Option<String>,
    /// Caption height on screen, 0.0 = top, 1.0 = bottom.
    text_y: f32,
    volumes: Vec<(String, f32)>,
    normalize: bool,
    effects: crate::effects::Effects,
}

impl Edits {
    fn any(&self) -> bool {
        self.crop.is_some() || self.text.is_some() || !self.volumes.is_empty() || self.normalize || !self.effects.is_plain()
    }
}

/// Positional arguments, then `--crop 9:16|1:1|16:9`, `--text T`, `--text-pos top|middle|bottom`,
/// `--volume TRACK=0..2` (repeatable; 0 leaves the track out), `--normalize`,
/// `--speed 0.5..4`, `--cut FROM-TO` (seconds in the clip, repeatable) and `--blur light|strong`.
fn parse_edits(args: &[String]) -> Result<(Vec<String>, Edits), String> {
    let mut plain = Vec::new();
    let mut e = Edits { text_y: 0.88, ..Edits::default() };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| format!("{} needs a value", a));
        match a.as_str() {
            "--crop" => {
                e.crop = match value()?.as_str() {
                    "none" | "" => None,
                    "9:16" => Some(CropAspect::Vertical9x16),
                    "1:1" => Some(CropAspect::Square),
                    "16:9" => Some(CropAspect::Wide16x9),
                    v => return Err(format!("unknown crop {}", v)),
                }
            }
            "--text" => {
                let t = value()?;
                e.text = Some(t.trim().to_string()).filter(|t| !t.is_empty());
            }
            "--text-pos" => {
                e.text_y = match value()?.as_str() {
                    "top" => 0.12,
                    "middle" => 0.5,
                    "bottom" => 0.88,
                    v => return Err(format!("unknown text position {}", v)),
                }
            }
            "--volume" => {
                let v = value()?;
                let (name, level) = v.split_once('=').ok_or("use --volume TRACK=LEVEL")?;
                let level: f32 = level.parse().map_err(|_| format!("bad volume {}", level))?;
                e.volumes.push((name.to_string(), level.clamp(0.0, 2.0)));
            }
            "--normalize" => e.normalize = true,
            "--speed" => {
                let v = value()?;
                let speed: f32 = v.trim_end_matches('x').parse().map_err(|_| format!("bad speed {}", v))?;
                if !(0.5..=4.0).contains(&speed) {
                    return Err("speed goes from 0.5 to 4".into());
                }
                e.effects.speed = speed;
            }
            "--cut" => {
                let v = value()?;
                let (a, b) = v.split_once('-').ok_or("use --cut FROM-TO (seconds)")?;
                let a: f64 = a.parse().map_err(|_| format!("bad cut {}", v))?;
                let b: f64 = b.parse().map_err(|_| format!("bad cut {}", v))?;
                if b <= a {
                    return Err(format!("the cut {} ends before it starts", v));
                }
                e.effects.cuts.push((a, b));
            }
            "--blur" => {
                e.effects.blur = match value()?.as_str() {
                    "light" | "1" => 1,
                    "strong" | "2" => 2,
                    "off" | "0" => 0,
                    other => return Err(format!("unknown blur {} (light, strong, off)", other)),
                }
            }
            s if s.starts_with("--") => return Err(format!("unknown option {}", s)),
            _ => plain.push(a.clone()),
        }
    }
    Ok((plain, e))
}

fn audio_for(input: &Path, edits: &Edits) -> AudioMix {
    let mut audio = AudioMix { normalize: edits.normalize, ..AudioMix::default() };
    audio.init_tracks(&track_names(input));
    apply_volumes(&mut audio, &edits.volumes);
    audio
}

fn apply_volumes(audio: &mut AudioMix, volumes: &[(String, f32)]) {
    for (name, level) in volumes {
        if let Some(t) = audio.tracks.iter_mut().find(|t| &t.name == name) {
            t.enabled = *level > 0.0;
            t.volume = *level;
        }
        match name.as_str() {
            "game" => audio.game = *level > 0.0,
            "mic" => {
                audio.mic = *level > 0.0;
                audio.mic_volume = *level;
            }
            _ => {}
        }
    }
}

fn request(input: &Path, start: f64, end: f64, preset: ExportPreset, edits: &Edits, output: PathBuf) -> ExportRequest {
    let crop = edits.crop.map(|aspect| {
        let (w, h) = crate::export::probe_video_dimensions(input);
        CropRect::default_for_aspect(w as usize, h as usize, aspect)
    });
    let overlays = edits
        .text
        .iter()
        .map(|text| {
            let mut o = Overlay::new_text(text.clone(), start, end);
            o.y = edits.text_y;
            if let OverlayKind::Text { size, .. } = &mut o.kind {
                *size = 0.07;
            }
            o
        })
        .collect();
    ExportRequest { effects: edits.effects.clone(), input: input.to_path_buf(), start, end, preset, audio: audio_for(input, edits), output, crop, overlays }
}

/// Runs the export to the end; returns the new file.
fn run(req: ExportRequest) -> Result<PathBuf, String> {
    let job = crate::export::start(req);
    loop {
        match job.state() {
            ExportState::Running { .. } => std::thread::sleep(Duration::from_millis(200)),
            ExportState::Done { path, .. } => return Ok(path),
            ExportState::Failed(e) => return Err(e),
            ExportState::Cancelled => return Err("Export cancelled.".into()),
        }
    }
}

/// The clip and the part of it to use: `<clip> [<start> <end>]`. Without a range it is the whole clip.
fn clip_and_range(plain: &[String]) -> Result<(PathBuf, f64, f64, bool), String> {
    let input = plain.first().map(PathBuf::from).ok_or("no clip given")?;
    if !input.is_file() {
        return Err(format!("Clip file does not exist: {}", input.display()));
    }
    let length = crate::clip_index::probe_duration(&input);
    let (start, end) = match (plain.get(1), plain.get(2)) {
        (Some(s), Some(e)) => (
            s.parse::<f64>().map_err(|_| format!("bad start {}", s))?,
            e.parse::<f64>().map_err(|_| format!("bad end {}", e))?,
        ),
        (None, None) => (0.0, length),
        _ => return Err("give both a start and an end".into()),
    };
    let end = if length > 0.0 { end.min(length) } else { end };
    if !(start >= 0.0 && end - start >= 0.5) {
        return Err("The end must come at least half a second after the start.".into());
    }
    let whole = start <= 0.05 && (length <= 0.0 || end >= length - 0.05);
    Ok((input, start, end, whole))
}

/// `lapse export <clip> <start> <end> [fast|precise|discord|web] [edits]`.
pub fn export(args: &[String]) -> anyhow::Result<bool> {
    let usage = "Usage: lapse export <clip> <start> <end> [fast|precise|discord|web|size:MB[:HEIGHT[:FPS]]] [--exact] [--max MB] [--crop 9:16|1:1|16:9] [--text T] [--text-pos top|middle|bottom] [--volume TRACK=0..2] [--normalize]";
    // Size options: --exact (get close to the size) and --max MB (never above it).
    let exact = args.iter().any(|a| a == "--exact");
    let max_mb: u32 = args.iter().position(|a| a == "--max").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut rest: Vec<String> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--exact" => {}
            "--max" => {
                it.next();
            }
            _ => rest.push(a.clone()),
        }
    }
    let (plain, edits) = match parse_edits(&rest) {
        Ok(v) => v,
        Err(e) => return fail(format!("{}\n{}", e, usage)),
    };
    if plain.len() < 3 {
        return fail(usage);
    }
    let preset = match plain.get(3).map(|s| s.to_ascii_lowercase()).as_deref() {
        None | Some("fast") => ExportPreset::Fast,
        Some("precise") => ExportPreset::Precise,
        Some("discord") => ExportPreset::Discord,
        Some("web") => ExportPreset::Web,
        // size:MB[:HEIGHT[:FPS]], e.g. size:100 or size:50:720:30
        Some(v) if v.starts_with("size:") => {
            let n: Vec<u32> = v[5..].split(':').map(|x| x.trim_end_matches('p').parse().unwrap_or(0)).collect();
            if n.first().copied().unwrap_or(0) == 0 {
                return fail(usage);
            }
            ExportPreset::Size(crate::export::SizeTarget {
                mb: n[0],
                height: n.get(1).copied().unwrap_or(0),
                fps: n.get(2).copied().unwrap_or(0),
                exact,
                max_mb,
            })
        }
        Some(_) => return fail(usage),
    };
    let (input, start, end, _) = match clip_and_range(&plain[..3]) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let output = crate::export::default_output(&input, preset);
    match run(request(&input, start, end, preset, &edits, output)) {
        Ok(path) => ok(path.display()),
        Err(e) => fail(e),
    }
}

/// `lapse discord <clip> [<start> <end>] [edits]`: sends the clip (or the part) to the
/// Discord webhook from the settings, shrunk under 10 MB when needed.
pub fn discord(args: &[String]) -> anyhow::Result<bool> {
    let (plain, edits) = match parse_edits(args) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let (input, start, end, whole) = match clip_and_range(&plain) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let webhook = Config::load().map(|c| c.discord_webhook).unwrap_or_default();
    if webhook.trim().is_empty() {
        return fail("Discord isn't set up. Paste a channel webhook in Lapse: Settings > Services > Discord.");
    }
    if !crate::discord::is_webhook(&webhook) {
        return fail("The Discord webhook in the settings doesn't look like a webhook link.");
    }
    if whole && !edits.any() {
        crate::discord::send_or_shrink(input.clone(), webhook, end);
    } else {
        println!("Making the clip...");
        let out = crate::export::share_output(&input, ExportPreset::Discord);
        match run(request(&input, start, end, ExportPreset::Discord, &edits, out)) {
            Ok(small) => crate::discord::send_as(input.clone(), small, webhook),
            Err(e) => return fail(e),
        }
    }
    use crate::discord::SendState;
    loop {
        match crate::discord::state_for(&input) {
            Some(SendState::Sent) => return ok("Sent to Discord"),
            Some(SendState::Failed(e)) => return fail(e),
            _ => std::thread::sleep(Duration::from_millis(250)),
        }
    }
}

/// `lapse streamable <clip> [<start> <end>] [edits]`: uploads to the Streamable account
/// from the settings and prints the link.
/// `lapse upload CLIP [START END] [edits]`: uploads to catbox.moe (or the uploader set in
/// the settings) and prints the link.
pub fn upload(args: &[String]) -> anyhow::Result<bool> {
    let (plain, edits) = match parse_edits(args) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let (input, start, end, whole) = match clip_and_range(&plain) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let (file, temp) = if whole && !edits.any() {
        (input.clone(), false)
    } else {
        println!("Making the clip...");
        let out = crate::export::share_output(&input, ExportPreset::Web);
        match run(request(&input, start, end, ExportPreset::Web, &edits, out)) {
            Ok(file) => (file, true),
            Err(e) => return fail(e),
        }
    };
    println!("Uploading...");
    let result = crate::upload::upload_with_settings(&file);
    if temp {
        crate::export::discard_share_temp(&file);
    }
    match result {
        Ok(link) => ok(link),
        Err(e) => fail(e),
    }
}

pub fn streamable(args: &[String]) -> anyhow::Result<bool> {
    let (plain, edits) = match parse_edits(args) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let (input, start, end, whole) = match clip_and_range(&plain) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    if !crate::streamable::is_configured() {
        return fail("Streamable isn't set up. Sign in to it in Lapse: Settings > Services > Streamable.");
    }
    if end - start > crate::streamable::MAX_DURATION_SECS {
        return fail("Streamable takes clips up to 10 minutes. Trim it first.");
    }
    if whole && !edits.any() {
        crate::streamable::upload_or_shrink(input.clone(), end);
    } else {
        println!("Making the clip...");
        let out = crate::export::share_output(&input, ExportPreset::Streamable);
        match run(request(&input, start, end, ExportPreset::Streamable, &edits, out)) {
            Ok(file) => crate::streamable::upload_or_shrink_as(input.clone(), file, end - start),
            Err(e) => return fail(e),
        }
    }
    use crate::streamable::UploadState;
    loop {
        match crate::streamable::state_for(&input) {
            Some(UploadState::Done(url)) => return ok(url),
            Some(UploadState::Failed(e)) => return fail(e),
            _ => std::thread::sleep(Duration::from_millis(250)),
        }
    }
}

/// `lapse preview <clip>`: a small VP9 copy for players that can't play the clip itself
/// (every Chromium, Steam's included, plays VP9).
pub fn preview(args: &[String]) -> anyhow::Result<bool> {
    let Some(input) = args.first().map(PathBuf::from).filter(|p| p.is_file()) else {
        return fail("Usage: lapse preview <clip>");
    };
    let dir = std::env::temp_dir().join("lapse-preview");
    std::fs::create_dir_all(&dir)?;
    let out = dir.join(format!("{}.webm", input.file_stem().unwrap_or_default().to_string_lossy()));
    let fresh = |p: &Path| {
        let m = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
        matches!((m(p), m(&input)), (Some(a), Some(b)) if a >= b)
    };
    if out.is_file() && fresh(&out) {
        return ok(out.display());
    }
    // Keep the three newest previews.
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir).map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).collect()).unwrap_or_default();
    old.sort_by_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
    for p in old.iter().skip(2) {
        let _ = std::fs::remove_file(p);
    }
    // 480p is plenty on a handheld and keeps this quick; the first track is the game sound.
    let part = dir.join(format!(".{}.making", out.file_name().unwrap_or_default().to_string_lossy()));
    let done = crate::utils::ffmpeg_cmd()
        .args(["-nostdin", "-loglevel", "error", "-y", "-hwaccel", "auto", "-i"])
        .arg(&input)
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-vf", "scale=-2:480", "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-row-mt", "1", "-b:v", "1500k"])
        .args(["-c:a", "libopus", "-b:a", "96k", "-f", "webm"])
        .arg(&part)
        .stdin(std::process::Stdio::null())
        .output()?;
    if !done.status.success() {
        let _ = std::fs::remove_file(&part);
        return fail(format!("Couldn't make a preview: {}", String::from_utf8_lossy(&done.stderr).lines().last().unwrap_or("ffmpeg failed")));
    }
    std::fs::rename(&part, &out)?;
    ok(out.display())
}

/// The clip, if it is a video straight in the clip folder (the plugin must not touch other files).
fn library_clip(arg: Option<&String>) -> Result<(PathBuf, PathBuf), String> {
    let cfg = Config::load().map_err(|e| e.to_string())?;
    let clip = arg.map(PathBuf::from).ok_or("no clip given")?;
    let folder = cfg.save_path.canonicalize().map_err(|e| e.to_string())?;
    let real = clip.canonicalize().map_err(|_| format!("Clip file does not exist: {}", clip.display()))?;
    if real.parent() != Some(folder.as_path()) || !real.extension().is_some_and(|x| x == "mp4") || !real.is_file() {
        return Err("Only clips in the Lapse clip folder can be changed this way.".into());
    }
    Ok((cfg.save_path, clip))
}

/// `lapse delete <clip>`: moves the clip to the trash (deletes it when there is none).
pub fn delete(args: &[String]) -> anyhow::Result<bool> {
    let (save_path, clip) = match library_clip(args.first()) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    if !(trash::delete(&clip).is_ok() || std::fs::remove_file(&clip).is_ok()) {
        return fail("Couldn't remove the clip.");
    }
    let _ = std::fs::remove_file(crate::clip_index::thumb_path_for(&save_path, &clip));
    ok("Moved to the trash")
}

/// `lapse rename <clip> <new name>`.
pub fn rename(args: &[String]) -> anyhow::Result<bool> {
    let (save_path, clip) = match library_clip(args.first()) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let name = args[1..].join(" ");
    match crate::rename::rename_clip(&save_path, &clip, &name) {
        Ok(new) => ok(new.display()),
        Err(e) => fail(e),
    }
}

/// `lapse favorite <clip>`: stars or unstars the clip.
pub fn favorite(args: &[String]) -> anyhow::Result<bool> {
    let (save_path, clip) = match library_clip(args.first()) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    crate::favorites::toggle(&save_path, &clip);
    ok(if crate::favorites::is_favorite(&save_path, &clip) { "starred" } else { "unstarred" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn edits_are_read_after_the_clip_and_range() {
        let (plain, e) = parse_edits(&s(&["a.mp4", "1", "5", "--crop", "9:16", "--text", " gg ", "--text-pos", "top", "--volume", "mic=0", "--normalize"])).unwrap();
        assert_eq!(plain, s(&["a.mp4", "1", "5"]));
        assert_eq!(e.crop, Some(CropAspect::Vertical9x16));
        assert_eq!(e.text.as_deref(), Some("gg"));
        assert_eq!(e.text_y, 0.12);
        assert_eq!(e.volumes, vec![("mic".to_string(), 0.0)]);
        assert!(e.normalize && e.any());
    }

    #[test]
    fn no_edits_and_bad_options() {
        let (_, e) = parse_edits(&s(&["a.mp4", "--text", "  ", "--crop", "none"])).unwrap();
        assert!(!e.any());
        assert!(parse_edits(&s(&["a.mp4", "--crop", "2:3"])).is_err());
        assert!(parse_edits(&s(&["a.mp4", "--volume", "mic"])).is_err());
        assert!(parse_edits(&s(&["a.mp4", "--text"])).is_err());
        assert!(parse_edits(&s(&["a.mp4", "--wat"])).is_err());
        assert!(parse_edits(&s(&["a.mp4", "--speed", "9"])).is_err());
        assert!(parse_edits(&s(&["a.mp4", "--cut", "5-3"])).is_err());
        let (_, e) = parse_edits(&s(&["a.mp4", "--speed", "2x", "--cut", "3-5.5", "--blur", "light"])).unwrap();
        assert_eq!(e.effects, crate::effects::Effects { cuts: vec![(3.0, 5.5)], speed: 2.0, blur: 1, ..Default::default() });
        assert!(e.any());
    }

    #[test]
    fn muting_a_track_leaves_it_out() {
        let mut audio = AudioMix::default();
        audio.init_tracks(&s(&["game", "mic"]));
        apply_volumes(&mut audio, &[("mic".into(), 0.0), ("game".into(), 1.5), ("nope".into(), 1.0)]);
        assert!(!audio.tracks[1].enabled && !audio.mic);
        assert_eq!(audio.tracks[0].volume, 1.5);
    }
}
