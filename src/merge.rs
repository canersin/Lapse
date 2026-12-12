//! Joins several clips into one video (a quick montage).
//!
//! Clips recorded with the same settings are joined losslessly and instantly with the
//! concat demuxer. Mixed resolutions/codecs are re-encoded to the first clip's size.
//! A montage adds transitions between the clips and/or a music track under them,
//! which always re-encodes.

use std::path::{Path, PathBuf};

use crate::export::{h264_encoder, quality_to_bitrate_kbps, run_job, video_encode_args_for, ExportJob, H264Encoder};

/// `Merged_2026-11-15_23-10-04.mp4` in the folder of the first clip.
pub fn default_output(first: &Path) -> PathBuf {
    let time = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
    first.parent().unwrap_or_else(|| Path::new(".")).join(format!("Merged_{}.mp4", time))
}

/// How one clip turns into the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Transition {
    #[default]
    Cut,
    Fade,
    FadeBlack,
    Slide,
    Zoom,
}

impl Transition {
    pub const ALL: [Transition; 5] = [Self::Cut, Self::Fade, Self::FadeBlack, Self::Slide, Self::Zoom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cut => "No transition",
            Self::Fade => "Crossfade",
            Self::FadeBlack => "Fade through black",
            Self::Slide => "Slide",
            Self::Zoom => "Zoom",
        }
    }

    /// ffmpeg's xfade name.
    fn xfade(self) -> Option<&'static str> {
        match self {
            Self::Cut => None,
            Self::Fade => Some("fade"),
            Self::FadeBlack => Some("fadeblack"),
            Self::Slide => Some("slideleft"),
            Self::Zoom => Some("zoomin"),
        }
    }
}

/// Transitions and music for a merge; the default is a plain join.
#[derive(Clone, Debug, PartialEq)]
pub struct Montage {
    pub transition: Transition,
    pub music: Option<PathBuf>,
    /// 0.0..=1.0; the clips' own sound stays as it is.
    pub music_volume: f32,
}

impl Default for Montage {
    fn default() -> Self {
        Self { transition: Transition::Cut, music: None, music_volume: 0.6 }
    }
}

impl Montage {
    pub fn is_plain(&self) -> bool {
        self.transition == Transition::Cut && self.music.is_none()
    }
}

/// Length of each transition in seconds: short, and never more than a third of a clip.
fn transition_secs(durations: &[f64]) -> f64 {
    let shortest = durations.iter().cloned().fold(f64::INFINITY, f64::min);
    (shortest / 3.0).clamp(0.1, 0.8)
}

/// Length of the finished video.
pub fn total_secs(durations: &[f64], transition: Transition) -> f64 {
    let sum: f64 = durations.iter().map(|d| d.max(0.1)).sum();
    if transition == Transition::Cut || durations.len() < 2 {
        sum
    } else {
        sum - transition_secs(durations) * (durations.len() - 1) as f64
    }
}

/// `Montage_2026-11-15_23-10-04.mp4` next to the first clip.
pub fn montage_output(first: &Path) -> PathBuf {
    let time = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
    first.parent().unwrap_or_else(|| Path::new(".")).join(format!("Montage_{}.mp4", time))
}

/// Everything that has to match for a lossless join.
#[derive(Debug, Clone, PartialEq, Default)]
struct StreamInfo {
    video: String,
    width: u32,
    height: u32,
    fps: String,
    audio: Vec<String>,
}

fn probe(path: &Path) -> StreamInfo {
    let out = crate::utils::ffprobe_cmd()
        .args(["-v", "error", "-show_entries", "stream=codec_type,codec_name,width,height,r_frame_rate", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let mut info = StreamInfo::default();
    for line in out.lines() {
        // Field order follows the stream: codec_name,codec_type,width,height,r_frame_rate
        let f: Vec<&str> = line.split(',').collect();
        match f.get(1).copied() {
            Some("video") if info.video.is_empty() => {
                info.video = f[0].to_string();
                info.width = f.get(2).and_then(|v| v.parse().ok()).unwrap_or(0);
                info.height = f.get(3).and_then(|v| v.parse().ok()).unwrap_or(0);
                info.fps = f.get(4).unwrap_or(&"").to_string();
            }
            Some("audio") => info.audio.push(f[0].to_string()),
            _ => {}
        }
    }
    info
}

fn fps_value(rate: &str) -> f64 {
    match rate.split_once('/') {
        Some((n, d)) => n.parse::<f64>().unwrap_or(60.0) / d.parse::<f64>().unwrap_or(1.0).max(1.0),
        None => rate.parse().unwrap_or(60.0),
    }
}

const PROGRESS: [&str; 8] = ["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-progress", "pipe:1", "-nostats"];

/// Lossless join; needs a list file for ffmpeg's concat demuxer.
fn copy_args(inputs: &[PathBuf], output: &Path) -> Vec<String> {
    let list = std::env::temp_dir().join(format!("lapse-merge-{}.txt", std::process::id()));
    let body: String = inputs
        .iter()
        .map(|p| format!("file '{}'\n", p.to_string_lossy().replace('\'', "'\\''")))
        .collect();
    let _ = std::fs::write(&list, body);
    let mut args: Vec<String> = PROGRESS.map(String::from).to_vec();
    args.extend(["-f", "concat", "-safe", "0", "-i"].map(String::from));
    args.push(list.to_string_lossy().to_string());
    args.extend(["-map", "0", "-c", "copy", "-movflags", "+faststart"].map(String::from));
    args.push(output.to_string_lossy().to_string());
    args
}

/// Re-encoding join: every clip is scaled/padded to the first one's size and frame rate,
/// and its audio tracks are mixed to one stereo track (silence for clips without audio).
fn reencode_args(inputs: &[(PathBuf, f64)], infos: &[StreamInfo], output: &Path, montage: &Montage) -> Vec<String> {
    reencode_args_for(h264_encoder(), inputs, infos, output, montage)
}

fn reencode_args_for(encoder: H264Encoder, inputs: &[(PathBuf, f64)], infos: &[StreamInfo], output: &Path, montage: &Montage) -> Vec<String> {
    let (w, h) = (infos[0].width.max(2) / 2 * 2, infos[0].height.max(2) / 2 * 2);
    let fps = fps_value(&infos[0].fps).round().clamp(1.0, 240.0);
    let mut args: Vec<String> = PROGRESS.map(String::from).to_vec();
    let vaapi = !cfg!(windows) && encoder == H264Encoder::Vaapi && std::path::Path::new("/dev/dri/renderD128").exists();
    if vaapi {
        args.extend(["-vaapi_device".into(), "/dev/dri/renderD128".into()]);
    }
    for (path, _) in inputs {
        args.push("-i".into());
        args.push(path.to_string_lossy().to_string());
    }
    if let Some(music) = &montage.music {
        // Looped, so a short song still covers the whole video.
        args.extend(["-stream_loop".into(), "-1".into(), "-i".into(), music.to_string_lossy().to_string()]);
    }
    let durations: Vec<f64> = inputs.iter().map(|(_, d)| d.max(0.1)).collect();

    let mut graph = Vec::new();
    let mut pairs = String::new();
    for (i, ((_, secs), info)) in inputs.iter().zip(infos).enumerate() {
        // Every clip is cut (or padded) to exactly its listed length, so the
        // transitions land where they are computed to.
        graph.push(format!(
            "[{i}:v:0]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps},format=yuv420p,tpad=stop_mode=clone:stop_duration=2,trim=duration={d:.3},setpts=PTS-STARTPTS,settb=AVTB[v{i}]",
            d = secs.max(0.1)
        ));
        let audio = match info.audio.len() {
            0 => format!("anullsrc=r=48000:cl=stereo,atrim=0:{:.3}", secs.max(0.1)),
            1 => format!("[{i}:a:0]anull"),
            n => format!("{}amix=inputs={n}:normalize=0", (0..n).map(|t| format!("[{i}:a:{t}]")).collect::<String>()),
        };
        graph.push(format!(
            "{audio},aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,apad,atrim=duration={d:.3},asetpts=PTS-STARTPTS[a{i}]",
            d = secs.max(0.1)
        ));
        pairs.push_str(&format!("[v{i}][a{i}]"));
    }
    let mut filters = Vec::new();
    let mut encode = Vec::new();
    let bitrate = if encoder == H264Encoder::MediaFoundation {
        Some(quality_to_bitrate_kbps(20, w, h, fps))
    } else {
        None
    };
    video_encode_args_for(encoder, &mut encode, &mut filters, Some(20), bitrate);
    let tail = if filters.is_empty() { "null".to_string() } else { filters.join(",") };
    let joined_audio = if montage.music.is_some() { "acat" } else { "aout" };
    match montage.transition.xfade().filter(|_| inputs.len() > 1) {
        None => graph.push(format!("{pairs}concat=n={}:v=1:a=1[vcat][{joined_audio}]", inputs.len())),
        Some(name) => {
            let t = transition_secs(&durations);
            let mut offset = 0.0;
            for k in 1..inputs.len() {
                offset += durations[k - 1] - t;
                let (vin, ain) = if k == 1 { ("v0".to_string(), "a0".to_string()) } else { (format!("x{}", k - 1), format!("y{}", k - 1)) };
                let last = k + 1 == inputs.len();
                let (vout, aout) = if last { ("vcat".to_string(), joined_audio.to_string()) } else { (format!("x{k}"), format!("y{k}")) };
                graph.push(format!("[{vin}][v{k}]xfade=transition={name}:duration={t:.3}:offset={offset:.3}[{vout}]"));
                graph.push(format!("[{ain}][a{k}]acrossfade=d={t:.3}[{aout}]"));
            }
        }
    }
    if montage.music.is_some() {
        let total = total_secs(&durations, montage.transition);
        let fade = total.min(2.0);
        graph.push(format!(
            "[{n}:a:0]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,volume={v:.2},atrim=0:{total:.3},afade=t=out:st={st:.3}:d={fade:.3}[mus]",
            n = inputs.len(),
            v = montage.music_volume.clamp(0.0, 1.0),
            st = (total - fade).max(0.0),
        ));
        graph.push("[acat][mus]amix=inputs=2:duration=first:normalize=0[aout]".into());
    }
    graph.push(format!("[vcat]{tail}[vout]"));

    args.extend(["-filter_complex".into(), graph.join(";"), "-map".into(), "[vout]".into(), "-map".into(), "[aout]".into()]);
    args.extend(encode);
    args.extend(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"].map(String::from));
    args.push(output.to_string_lossy().to_string());
    args
}

/// Joins `inputs` (path, duration in seconds) in order into `output`.
#[allow(dead_code)]
pub fn start(inputs: Vec<(PathBuf, f64)>, output: PathBuf) -> ExportJob {
    start_montage(inputs, output, Montage::default())
}

/// Joins `inputs` (path, duration in seconds) in order into `output`, with the
/// montage's transitions and music.
pub fn start_montage(inputs: Vec<(PathBuf, f64)>, output: PathBuf, montage: Montage) -> ExportJob {
    let durations: Vec<f64> = inputs.iter().map(|(_, d)| *d).collect();
    let total = total_secs(&durations, montage.transition);
    run_job(total.max(0.1), output, move |tmp| {
        let infos: Vec<StreamInfo> = inputs.iter().map(|(p, _)| probe(p)).collect();
        let paths: Vec<PathBuf> = inputs.iter().map(|(p, _)| p.clone()).collect();
        if montage.is_plain() && infos.windows(2).all(|w| w[0] == w[1]) && !infos[0].video.is_empty() {
            // If the copy join still fails, the second attempt re-encodes.
            vec![copy_args(&paths, tmp), reencode_args(&inputs, &infos, tmp, &montage)]
        } else {
            vec![reencode_args(&inputs, &infos, tmp, &montage)]
        }
    }, |_| true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::video_encode_args;

    #[test]
    fn fps_parsing() {
        assert_eq!(fps_value("60/1"), 60.0);
        assert!((fps_value("30000/1001") - 29.97).abs() < 0.01);
    }

    #[test]
    fn merge_reencode_args_media_foundation() {
        let inputs = vec![(PathBuf::from("/v/1.mp4"), 5.0), (PathBuf::from("/v/2.mp4"), 5.0)];
        let infos = vec![
            StreamInfo { video: "h264".into(), width: 1920, height: 1080, fps: "60/1".into(), audio: vec!["aac".into()] },
            StreamInfo { video: "h264".into(), width: 1280, height: 720, fps: "30/1".into(), audio: vec!["aac".into()] },
        ];
        let args = reencode_args_for(H264Encoder::MediaFoundation, &inputs, &infos, Path::new("/v/out.mp4"), &Montage::default());
        let joined = args.join(" ");
        assert!(joined.contains("h264_mf"), "{}", joined);
        assert!(joined.contains("nv12"), "{}", joined);
        assert!(joined.contains("-b:v "), "{}", joined);
        assert!(!joined.contains("libx264"), "{}", joined);
        assert!(!joined.contains("crf"), "{}", joined);
    }

    #[test]
    fn transitions_overlap_the_clips_and_music_goes_under() {
        let inputs = vec![(PathBuf::from("/v/1.mp4"), 6.0), (PathBuf::from("/v/2.mp4"), 3.0), (PathBuf::from("/v/3.mp4"), 9.0)];
        let info = StreamInfo { video: "h264".into(), width: 1920, height: 1080, fps: "60/1".into(), audio: vec!["aac".into()] };
        let infos = vec![info.clone(), info.clone(), info];
        let montage = Montage { transition: Transition::Fade, music: Some(PathBuf::from("/m/song.mp3")), music_volume: 0.5 };
        let joined = reencode_args_for(H264Encoder::X264, &inputs, &infos, Path::new("/v/out.mp4"), &montage).join(" ");
        // 0.8 s fades: the second clip starts at 6 - 0.8, the third at 5.2 + 3 - 0.8.
        assert!(joined.contains("[v0][v1]xfade=transition=fade:duration=0.800:offset=5.200[x1]"), "{}", joined);
        assert!(joined.contains("[x1][v2]xfade=transition=fade:duration=0.800:offset=7.400[vcat]"), "{}", joined);
        assert!(joined.contains("[y1][a2]acrossfade=d=0.800[acat]"), "{}", joined);
        assert!(joined.contains("-stream_loop -1 -i /m/song.mp3"), "{}", joined);
        assert!(joined.contains("volume=0.50,atrim=0:16.400"), "{}", joined);
        assert!(joined.contains("[acat][mus]amix"), "{}", joined);
        assert!((total_secs(&[6.0, 3.0, 9.0], Transition::Fade) - 16.4).abs() < 1e-9);
        assert_eq!(total_secs(&[6.0, 3.0], Transition::Cut), 9.0);
        // Short clips get short transitions.
        assert!((transition_secs(&[0.6, 5.0]) - 0.2).abs() < 1e-9);
    }

    /// A real montage: three clips (one without sound, one another size), crossfades and
    /// music; `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn makes_a_real_montage() {
        let dir = std::env::temp_dir().join(format!("lapse-montage-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let make = |name: &str, args: &[&str]| {
            let path = dir.join(name);
            let ok = crate::utils::ffmpeg_cmd().args(["-v", "error", "-y"]).args(args).arg(&path).status().unwrap().success();
            assert!(ok, "{}", name);
            path
        };
        let a = make("a.mp4", &["-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=4", "-f", "lavfi", "-i", "sine=f=440:d=4", "-f", "lavfi", "-i", "sine=f=660:d=4", "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-c:a", "aac"]);
        let b = make("b.mp4", &["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=60:duration=3", "-c:v", "libx264"]);
        let c = make("c.mp4", &["-f", "lavfi", "-i", "smptebars=size=640x360:rate=30:duration=5", "-f", "lavfi", "-i", "sine=f=330:d=5", "-c:v", "libx264", "-c:a", "aac"]);
        let song = make("song.ogg", &["-f", "lavfi", "-i", "sine=f=220:d=2", "-c:a", "libvorbis"]);
        for transition in [Transition::Fade, Transition::Slide, Transition::Cut] {
            let out = dir.join(format!("{:?}.mp4", transition));
            let montage = Montage { transition, music: Some(song.clone()), music_volume: 0.5 };
            let job = start_montage(vec![(a.clone(), 4.0), (b.clone(), 3.0), (c.clone(), 5.0)], out.clone(), montage);
            let state = loop {
                let s = job.state();
                if !matches!(s, crate::export::ExportState::Running { .. }) {
                    break s;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            };
            assert!(matches!(state, crate::export::ExportState::Done { .. }), "{:?}: {:?}", transition, state);
            let want = total_secs(&[4.0, 3.0, 5.0], transition);
            let got = crate::clip_index::probe_duration(&out);
            assert!((got - want).abs() < 0.3, "{:?}: {} s, wanted {}", transition, got, want);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Joins real clips (same settings, then mixed sizes); `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn merges_real_clips() {
        let dir = std::env::temp_dir().join(format!("lapse-merge-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let make = |name: &str, size: &str, tracks: usize| {
            let path = dir.join(name);
            let mut cmd = crate::utils::ffmpeg_cmd();
            cmd.args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=size={}:rate=30:duration=3", size)]);
            for t in 0..tracks {
                cmd.args(["-f", "lavfi", "-i", &format!("sine=f={}:d=3", 440 + t * 220)]);
            }
            cmd.args(["-map", "0"]);
            for t in 0..tracks {
                cmd.args(["-map", &(t + 1).to_string()]);
            }
            let mut enc_args = Vec::new();
            let mut enc_filters = Vec::new();
            video_encode_args(&mut enc_args, &mut enc_filters, Some(23), None);
            if !enc_filters.is_empty() {
                cmd.args(["-vf", &enc_filters.join(",")]);
            }
            cmd.args(&enc_args);
            cmd.args(["-c:a", "aac"]).arg(&path);
            assert!(cmd.status().unwrap().success());
            (path, 3.0)
        };
        let a = make("a.mp4", "640x360", 2);
        let b = make("b.mp4", "640x360", 2);
        let c = make("c.mp4", "1280x720", 0);
        for (name, inputs) in [("same.mp4", vec![a.clone(), b.clone()]), ("mixed.mp4", vec![a, b, c])] {
            let out = dir.join(name);
            let job = start(inputs.clone(), out.clone());
            let state = loop {
                let s = job.state();
                if !matches!(s, crate::export::ExportState::Running { .. }) {
                    break s;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            };
            assert!(matches!(state, crate::export::ExportState::Done { .. }), "{}: {:?}", name, state);
            let d = crate::clip_index::probe_duration(&out);
            assert!((d - 3.0 * inputs.len() as f64).abs() < 0.6, "{} duration {}", name, d);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
