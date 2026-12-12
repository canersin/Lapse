//! Shrinks old clips in place: clips older than N days that are not starred are
//! re-encoded at a lower bitrate with the best encoder the machine has (AV1 or HEVC on
//! the GPU when possible), so they look almost the same and take far less space.
//! Nothing is deleted: a clip is only replaced when the smaller copy checks out.
//! Never runs while a game is open; a game starting mid-way stops it.

use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{Duration, SystemTime};

use crate::config::Config;

/// Picture and length of a clip, enough to pick a bitrate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub seconds: f64,
}

fn probe(path: &Path) -> Option<VideoInfo> {
    let out = crate::utils::ffprobe_cmd()
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height,avg_frame_rate", "-of", "csv=p=0"])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let f: Vec<&str> = text.trim().split(',').collect();
    let fps = match f.get(2)?.split_once('/') {
        Some((n, d)) => n.parse::<f64>().ok()? / d.parse::<f64>().ok()?.max(1.0),
        None => f.get(2)?.parse().ok()?,
    };
    Some(VideoInfo {
        width: f.first()?.parse().ok()?,
        height: f.get(1)?.parse().ok()?,
        fps: if fps.is_finite() && fps > 0.0 { fps } else { 60.0 },
        seconds: crate::clip_index::probe_duration(path),
    })
}

/// Encoders tried in order: the first that works on this machine is used.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Encoder {
    Av1Vaapi,
    HevcVaapi,
    Av1Nvenc,
    HevcNvenc,
    /// Lapse's usual H.264 encoder (x264, VAAPI or Media Foundation).
    H264,
}

impl Encoder {
    /// Video bitrate that keeps 1080p60 looking close to the original.
    fn base_kbps(self) -> f64 {
        match self {
            Encoder::Av1Vaapi | Encoder::Av1Nvenc => 5000.0,
            Encoder::HevcVaapi | Encoder::HevcNvenc => 6500.0,
            Encoder::H264 => 9000.0,
        }
    }

    fn vaapi(self) -> bool {
        matches!(self, Encoder::Av1Vaapi | Encoder::HevcVaapi)
    }

    fn name(self) -> &'static str {
        match self {
            Encoder::Av1Vaapi => "av1_vaapi",
            Encoder::HevcVaapi => "hevc_vaapi",
            Encoder::Av1Nvenc => "av1_nvenc",
            Encoder::HevcNvenc => "hevc_nvenc",
            Encoder::H264 => "h264",
        }
    }
}

const VAAPI_DEVICE: &str = "/dev/dri/renderD128";

/// Encodes a fraction of a second of test picture to see whether `enc` really works
/// (an encoder can be listed and still fail on this GPU).
fn works(enc: Encoder) -> bool {
    let mut cmd = crate::utils::ffmpeg_cmd();
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    if enc.vaapi() {
        if !Path::new(VAAPI_DEVICE).exists() {
            return false;
        }
        cmd.args(["-vaapi_device", VAAPI_DEVICE]);
    }
    cmd.args(["-f", "lavfi", "-i", "testsrc=s=640x360:d=0.2"]);
    if enc.vaapi() {
        cmd.args(["-vf", "format=nv12,hwupload"]);
    }
    cmd.args(["-c:v", enc.name(), "-f", "null", "-"]);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

pub fn encoder() -> Encoder {
    static ENC: std::sync::OnceLock<Encoder> = std::sync::OnceLock::new();
    *ENC.get_or_init(|| {
        [Encoder::Av1Vaapi, Encoder::HevcVaapi, Encoder::Av1Nvenc, Encoder::HevcNvenc]
            .into_iter()
            .find(|e| works(*e))
            .unwrap_or(Encoder::H264)
    })
}

/// Target video bitrate for a clip of this size and frame rate.
pub fn target_kbps(enc: Encoder, info: &VideoInfo) -> u32 {
    let ratio = (info.width as f64 * info.height as f64 * info.fps.clamp(1.0, 240.0)) / (1920.0 * 1080.0 * 60.0);
    (enc.base_kbps() * ratio.max(0.01).powf(0.75)).clamp(1500.0, 40000.0) as u32
}

/// Worth shrinking: the clip's bitrate is well above what the shrunk copy would use.
/// Shrunk clips stay under this line, so they are never shrunk twice.
pub fn worth_it(bytes: u64, info: &VideoInfo, target: u32) -> bool {
    if info.seconds < 1.0 || bytes < 20 * 1024 * 1024 {
        return false;
    }
    let kbps = bytes as f64 * 8.0 / info.seconds / 1000.0;
    kbps > target as f64 * 1.6
}

/// Old, unstarred clips that would get noticeably smaller, oldest first.
pub fn plan(save_path: &Path, days: u32, enc: Encoder) -> Vec<(PathBuf, u64, u32)> {
    let mut files = Vec::new();
    crate::cleanup::collect(save_path, 0, &mut files);
    files.sort_by_key(|f| f.2);
    let favorites = crate::favorites::load(save_path);
    let age = Duration::from_secs(days as u64 * 86400);
    let now = SystemTime::now();
    files
        .into_iter()
        .filter(|(_, _, mtime)| now.duration_since(*mtime).map(|d| d >= age).unwrap_or(false))
        .filter(|(path, _, _)| !crate::favorites::contains(&favorites, save_path, path))
        .filter(|(path, _, _)| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")))
        .filter_map(|(path, size, _)| {
            let info = probe(&path)?;
            let target = target_kbps(enc, &info);
            worth_it(size, &info, target).then_some((path, size, target))
        })
        .collect()
}

fn args(enc: Encoder, input: &Path, output: &Path, kbps: u32) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-nostdin", "-y", "-loglevel", "error"].map(String::from).to_vec();
    let mut filters = Vec::new();
    let mut encode = Vec::new();
    if enc.vaapi() {
        a.extend(["-vaapi_device".into(), VAAPI_DEVICE.into()]);
        filters.extend(["format=nv12".to_string(), "hwupload".to_string()]);
        encode.extend(["-c:v".into(), enc.name().into()]);
    } else if enc == Encoder::H264 {
        crate::export::video_encode_args(&mut encode, &mut filters, None, Some(kbps));
    } else {
        encode.extend(["-c:v".into(), enc.name().into(), "-preset".into(), "p5".into()]);
    }
    if enc != Encoder::H264 {
        encode.extend([
            "-b:v".into(), format!("{}k", kbps),
            "-maxrate".into(), format!("{}k", kbps * 3 / 2),
            "-bufsize".into(), format!("{}k", kbps * 2),
        ]);
    }
    a.push("-i".into());
    a.push(input.to_string_lossy().to_string());
    // Every audio track is kept as it is; only the picture is re-encoded.
    a.extend(["-map", "0:v:0", "-map", "0:a?", "-map_metadata", "0"].map(String::from));
    if !filters.is_empty() {
        a.extend(["-vf".into(), filters.join(",")]);
    }
    a.extend(encode);
    a.extend(["-c:a", "copy", "-movflags", "+faststart", "-f", "mp4"].map(String::from));
    a.push(output.to_string_lossy().to_string());
    a
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Bytes saved.
    Shrunk(u64),
    /// The copy wasn't right or wasn't smaller; the clip is untouched.
    Kept(String),
    /// A game started; the clip is untouched.
    Stopped,
}

fn spawn_low_priority(args: &[String]) -> std::io::Result<Child> {
    let mut cmd = crate::utils::ffmpeg_cmd();
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            libc::setpriority(libc::PRIO_PROCESS, 0, 19);
            Ok(())
        });
    }
    cmd.spawn()
}

/// Shrinks one clip. `stop` is asked every second; when it says so the work is dropped.
pub fn shrink_one(path: &Path, kbps: u32, enc: Encoder, stop: &dyn Fn() -> bool) -> Outcome {
    let Ok(meta) = std::fs::metadata(path) else { return Outcome::Kept("the clip is gone".into()) };
    let before = meta.len();
    let mtime = meta.modified().ok();
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
    let tmp = path.with_file_name(format!(".{}.shrinking", name));
    let mut child = match spawn_low_priority(&args(enc, path, &tmp, kbps)) {
        Ok(c) => c,
        Err(e) => return Outcome::Kept(format!("ffmpeg could not start: {}", e)),
    };
    let status = loop {
        if stop() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&tmp);
            return Outcome::Stopped;
        }
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => std::thread::sleep(Duration::from_secs(1)),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Outcome::Kept(e.to_string());
            }
        }
    };
    let keep = |why: String| {
        let _ = std::fs::remove_file(&tmp);
        Outcome::Kept(why)
    };
    if !status.success() {
        let mut err = String::new();
        if let Some(mut e) = child.stderr.take() {
            use std::io::Read;
            let _ = e.read_to_string(&mut err);
        }
        return keep(err.lines().last().unwrap_or("ffmpeg failed").to_string());
    }
    // The copy must be as long as the clip, carry the same audio tracks, and be clearly smaller.
    let after = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    let (old_len, new_len) = (crate::clip_index::probe_duration(path), crate::clip_index::probe_duration(&tmp));
    if (old_len - new_len).abs() > 1.0 || new_len <= 0.0 {
        return keep(format!("length changed ({:.1} s to {:.1} s)", old_len, new_len));
    }
    if crate::export::audio_stream_count(path) != crate::export::audio_stream_count(&tmp) {
        return keep("audio tracks went missing".into());
    }
    if after == 0 || after as f64 > before as f64 * 0.85 {
        return keep("the copy wasn't much smaller".into());
    }
    // The clip may have been deleted, renamed over or edited meanwhile: then leave it be.
    let unchanged = std::fs::metadata(path).map(|m| m.len() == before && m.modified().ok() == mtime).unwrap_or(false);
    if !unchanged {
        return keep("the clip changed while it was being shrunk".into());
    }
    // Keep the date, so the library order and age rules stay the same.
    if let (Some(t), Ok(f)) = (mtime, std::fs::File::options().write(true).open(&tmp)) {
        let _ = f.set_modified(t);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        return keep(e.to_string());
    }
    Outcome::Shrunk(before - after)
}

pub struct Report {
    pub shrunk: usize,
    pub saved_bytes: u64,
}

/// Shrinks what `plan` finds, one clip at a time, until done or `stop` says so.
pub fn run(cfg: &Config, stop: &dyn Fn() -> bool, mut on_each: impl FnMut(&Path, &Outcome)) -> Report {
    let enc = encoder();
    let mut report = Report { shrunk: 0, saved_bytes: 0 };
    for (path, _, kbps) in plan(&cfg.save_path, cfg.shrink_old_days, enc) {
        if stop() {
            break;
        }
        let outcome = shrink_one(&path, kbps, enc, stop);
        on_each(&path, &outcome);
        match outcome {
            Outcome::Shrunk(saved) => {
                report.shrunk += 1;
                report.saved_bytes += saved;
            }
            Outcome::Stopped => break,
            Outcome::Kept(_) => {}
        }
    }
    if report.shrunk > 0 {
        crate::clip_index::index().refresh();
    }
    report
}

/// Leftovers of a shrink cut short by a crash or power loss.
pub fn remove_leftovers(save_path: &Path) {
    fn walk(dir: &Path, depth: usize) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() && depth < 3 && !name.starts_with('.') {
                walk(&p, depth + 1);
            } else if name.starts_with('.') && name.ends_with(".shrinking") {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    walk(save_path, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    const FHD60: VideoInfo = VideoInfo { width: 1920, height: 1080, fps: 60.0, seconds: 60.0 };

    #[test]
    fn bitrate_follows_picture_size() {
        assert_eq!(target_kbps(Encoder::Av1Vaapi, &FHD60), 5000);
        let uhd30 = VideoInfo { width: 3840, height: 2160, fps: 30.0, ..FHD60 };
        let k = target_kbps(Encoder::Av1Vaapi, &uhd30);
        assert!((8000..9000).contains(&k), "{}", k);
        let small = VideoInfo { width: 640, height: 360, fps: 30.0, ..FHD60 };
        assert_eq!(target_kbps(Encoder::H264, &small), 1500);
    }

    #[test]
    fn only_big_clips_are_worth_it_and_never_twice() {
        // 25 Mbps for a minute: worth it.
        assert!(worth_it(25_000 * 1000 / 8 * 60, &FHD60, 5000));
        // Already near the target (what a shrunk clip looks like): no.
        assert!(!worth_it(6_000 * 1000 / 8 * 60, &FHD60, 5000));
        // Tiny or broken clips: no.
        assert!(!worth_it(10 * 1024 * 1024, &FHD60, 5000));
        assert!(!worth_it(500_000_000, &VideoInfo { seconds: 0.0, ..FHD60 }, 5000));
    }

    /// Shrinks a real (generated) clip, and leaves one alone that is deleted mid-way;
    /// `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn shrinks_a_real_clip_and_never_resurrects_a_deleted_one() {
        let dir = std::env::temp_dir().join(format!("lapse-shrink-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str| {
            let p = dir.join(name);
            let ok = crate::utils::ffmpeg_cmd()
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=6", "-f", "lavfi", "-i", "sine=d=6", "-f", "lavfi", "-i", "sine=f=880:d=6"])
                .args(["-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-b:v", "40M", "-c:a", "aac"])
                .arg(&p)
                .status()
                .unwrap()
                .success();
            assert!(ok);
            p
        };
        let enc = encoder();
        let a = make("a.mp4");
        let before = std::fs::metadata(&a).unwrap();
        let info = probe(&a).unwrap();
        match shrink_one(&a, target_kbps(enc, &info), enc, &|| false) {
            Outcome::Shrunk(saved) => assert!(saved > 0),
            other => panic!("{:?}", other),
        }
        let after = std::fs::metadata(&a).unwrap();
        assert!(after.len() < before.len());
        assert_eq!(after.modified().unwrap(), before.modified().unwrap());
        assert_eq!(crate::export::audio_stream_count(&a), 2);

        let b = make("b.mp4");
        let gone = b.clone();
        let stop = || {
            // Delete the clip while it is being shrunk.
            let _ = std::fs::remove_file(&gone);
            false
        };
        assert!(matches!(shrink_one(&b, 3000, enc, &stop), Outcome::Kept(_)));
        assert!(!b.exists());
        assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".shrinking")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn audio_is_copied_and_every_track_kept() {
        let a = args(Encoder::HevcVaapi, Path::new("/c/a.mp4"), Path::new("/c/.a.mp4.shrinking"), 6000);
        let s = a.join(" ");
        assert!(s.contains("-map 0:v:0 -map 0:a?"));
        assert!(s.contains("-c:a copy"));
        assert!(s.contains("-c:v hevc_vaapi"));
        assert!(s.contains("-b:v 6000k"));
        assert!(s.ends_with("-f mp4 /c/.a.mp4.shrinking"));
    }
}
