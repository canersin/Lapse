use std::path::Path;

/// What to do to the picked part of a clip before the normal export.
#[derive(Clone, Debug, PartialEq)]
pub struct Effects {
    /// Parts to leave out, in seconds of the clip (absolute, not relative to the
    /// selection), any order, may overlap or reach outside the selection.
    pub cuts: Vec<(f64, f64)>,
    /// Playback speed, 1.0 = normal. Allowed 0.5..=4.0.
    pub speed: f32,
    /// Motion blur: 0 off, 1 light, 2 strong.
    pub blur: u8,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            cuts: Vec::new(),
            speed: 1.0,
            blur: 0,
        }
    }
}

impl Effects {
    pub fn is_plain(&self) -> bool {
        self.cuts.is_empty() && (self.speed - 1.0).abs() < 0.001 && self.blur == 0
    }
}

/// Returns the parts of [start, end] that remain after removing every cut,
/// relative to start, sorted, merged, with sub-0.05 s pieces dropped.
pub fn kept_segments(start: f64, end: f64, cuts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    // Convert absolute cuts to clip-relative and keep only valid, overlapping ones.
    let mut rel: Vec<(f64, f64)> = cuts
        .iter()
        .filter_map(|&(a, b)| {
            let ra = a - start;
            let rb = b - start;
            if rb <= ra {
                return None;
            }
            // Clamp to [0, end-start]; drop if empty after clamping.
            let lo = ra.max(0.0);
            let hi = rb.min(end - start);
            if hi <= lo {
                None
            } else {
                Some((lo, hi))
            }
        })
        .collect();

    if rel.is_empty() {
        // No cuts at all (or none overlapping) – return the whole segment.
        if end - start >= 0.05 {
            return vec![(0.0, end - start)];
        }
        return Vec::new();
    }

    // Sort by start so we can merge overlapping cuts.
    rel.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(rel.len());
    for &(lo, hi) in &rel {
        if let Some(last) = merged.last_mut() {
            if lo <= last.1 {
                if hi > last.1 {
                    last.1 = hi;
                }
                continue;
            }
        }
        merged.push((lo, hi));
    }

    // Collect the kept pieces between merged cut regions.
    let span = end - start;
    let mut kept: Vec<(f64, f64)> = Vec::new();
    let mut pos: f64 = 0.0;
    for &(lo, hi) in &merged {
        if lo > pos {
            kept.push((pos, lo));
        }
        pos = hi.max(pos);
        if pos >= span {
            break;
        }
    }
    if pos < span {
        kept.push((pos, span));
    }

    // Drop tiny pieces.
    kept.retain(|&(a, b)| b - a >= 0.05);
    kept
}

/// Sum of kept segment lengths divided by speed (clamped 0.5..=4.0).
/// True when the effects change anything inside [start, end].
pub fn changes(start: f64, end: f64, fx: &Effects) -> bool {
    (fx.speed - 1.0).abs() >= 0.001 || fx.blur > 0 || kept_segments(start, end, &fx.cuts) != vec![(0.0, end - start)]
}

/// Where clip time `t` (seconds in the clip) lands in the output, so overlays and
/// markers follow the picture; a time inside a cut lands where the cut was.
pub fn output_time(start: f64, end: f64, fx: &Effects, t: f64) -> f64 {
    let rel = t - start;
    let mut out = 0.0;
    for (a, b) in kept_segments(start, end, &fx.cuts) {
        if rel <= a {
            break;
        }
        out += rel.min(b) - a;
    }
    out / fx.speed.clamp(0.5, 4.0) as f64
}

pub fn output_duration(start: f64, end: f64, fx: &Effects) -> f64 {
    let segs = kept_segments(start, end, &fx.cuts);
    let total: f64 = segs.iter().map(|&(a, b)| b - a).sum();
    let speed = fx.speed.clamp(0.5, 4.0) as f64;
    total / speed
}

/// Format a number without trailing zeros where possible.
fn fmt_number(v: f64) -> String {
    let s = format!("{:.6}", v);
    let s = s.trim_end_matches('0');
    let s = if s.ends_with('.') {
        &s[..s.len() - 1]
    } else {
        s
    };
    s.to_string()
}

/// ffmpeg audio filter text changing tempo by `speed`.
/// Each atempo factor is within [0.5, 2.0]. 1.0 -> "anull".
pub fn atempo_chain(speed: f32) -> String {
    let s = speed.clamp(0.5, 4.0);
    if (s - 1.0).abs() < 0.001 {
        return "anull".to_string();
    }
    let mut s = s as f64;
    let mut parts: Vec<String> = Vec::new();
    // Decompose: repeatedly take a factor within [0.5, 2.0].
    while s > 2.001 || s < 0.499 {
        // Choose the factor that brings us closest to 1.0 from the current value.
        let factor = if s > 2.0 {
            if s > 2.0 * 2.0 {
                // We can take 2.0 and still have room.
                2.0
            } else {
                // Take s/2.0 so the next step is closer to 1.0, but only if >= 0.5.
                let f = s / 2.0;
                if f >= 0.5 {
                    f
                } else {
                    0.5
                }
            }
        } else {
            // s < 0.5
            if s < 0.25 {
                0.5
            } else {
                let f = s / 2.0;
                if f <= 2.0 {
                    f
                } else {
                    2.0
                }
            }
        };
        parts.push(format!("atempo={}", fmt_number(factor)));
        s /= factor;
    }
    parts.push(format!("atempo={}", fmt_number(s)));
    parts.join(",")
}

/// "between(t,0.000,4.500)+between(t,9.000,12.000)" with 3 decimals.
pub fn select_expr(segments: &[(f64, f64)]) -> String {
    segments
        .iter()
        .map(|&(a, b)| format!("between(t,{:.3},{:.3})", a, b))
        .collect::<Vec<_>>()
        .join("+")
}

/// Build ffmpeg arguments for the effects pass.
pub fn effects_pass_args(
    input: &Path,
    start: f64,
    end: f64,
    fx: &Effects,
    audio_tracks: usize,
    video_codec: &[String],
    hw_upload: bool,
    output: &Path,
) -> Vec<String> {
    let duration = end - start;
    let segs = kept_segments(start, end, &fx.cuts);
    let has_cuts = !(segs.len() == 1
        && (segs[0].0 - 0.0).abs() < 1e-9
        && (segs[0].1 - duration).abs() < 1e-9);

    let speed_clamped = fx.speed.clamp(0.5, 4.0);
    let speed_effective = (speed_clamped - 1.0).abs() >= 0.001;

    let expr = select_expr(&segs);

    // ---- video chain ----
    let mut vchain = String::from("[0:v:0]");
    if has_cuts {
        vchain.push_str(&format!("select='{}',setpts=N/FRAME_RATE/TB,", expr));
    }
    match fx.blur {
        1 => vchain.push_str("tmix=frames=2,"),
        2 => vchain.push_str("tmix=frames=4,"),
        _ => {}
    }
    if speed_effective {
        vchain.push_str(&format!("setpts=PTS/{},", fmt_number(speed_clamped as f64)));
    }
    if hw_upload {
        vchain.push_str("format=nv12,hwupload,");
    }
    vchain.push_str("null[v]");

    // ---- audio chains ----
    let atempo = atempo_chain(fx.speed);
    let mut audio_chains: Vec<String> = Vec::with_capacity(audio_tracks);
    for i in 0..audio_tracks {
        let mut achain = String::from(&format!("[0:a:{}]", i));
        if has_cuts {
            achain.push_str(&format!("aselect='{}',asetpts=N/SR/TB,", expr));
        }
        if speed_effective && atempo != "anull" {
            achain.push_str(&format!("{},", atempo));
        }
        achain.push_str(&format!("anull[a{}]", i));
        audio_chains.push(achain);
    }

    // ---- filter_complex ----
    let mut filter_parts = vec![vchain];
    filter_parts.extend(audio_chains);
    let filter_complex = filter_parts.join(";");

    // ---- assemble args ----
    let mut args: Vec<String> = Vec::new();
    args.push("-y".into());
    args.push("-hide_banner".into());
    args.push("-nostdin".into());
    args.push("-progress".into());
    args.push("pipe:1".into());
    args.push("-ss".into());
    args.push(format!("{:.3}", start));
    args.push("-t".into());
    args.push(format!("{:.3}", duration));
    args.push("-i".into());
    args.push(input.display().to_string());
    args.push("-filter_complex".into());
    args.push(filter_complex);
    args.push("-map".into());
    args.push("[v]".into());
    for i in 0..audio_tracks {
        args.push("-map".into());
        args.push(format!("[a{}]", i));
    }
    for a in video_codec {
        args.push(a.clone());
    }
    args.push("-c:a".into());
    args.push("pcm_s16le".into());
    args.push("-f".into());
    args.push("matroska".into());
    args.push(output.display().to_string());

    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    // ---- kept_segments ----

    #[test]
    fn kept_segments_no_cuts() {
        let segs = kept_segments(0.0, 10.0, &[]);
        assert_eq!(segs, vec![(0.0, 10.0)]);
    }

    #[test]
    fn kept_segments_single_cut() {
        // Cut [3,5] from [0,10] → [(0,3), (5,10)]
        let segs = kept_segments(0.0, 10.0, &[(3.0, 5.0)]);
        assert_eq!(segs, vec![(0.0, 3.0), (5.0, 10.0)]);
    }

    #[test]
    fn kept_segments_overlapping_cuts_merge() {
        // Cut [2,5] and [4,7] → merged [2,7] → [(0,2), (7,10)]
        let segs = kept_segments(0.0, 10.0, &[(2.0, 5.0), (4.0, 7.0)]);
        assert_eq!(segs, vec![(0.0, 2.0), (7.0, 10.0)]);
    }

    #[test]
    fn kept_segments_cuts_outside_selection() {
        // Selection [2,8]: [0,3] takes its first second, [9,12] is outside
        let segs = kept_segments(2.0, 8.0, &[(0.0, 3.0), (9.0, 12.0)]);
        assert_eq!(segs, vec![(1.0, 6.0)]);
    }

    #[test]
    fn kept_segments_invalid_cut_ignored() {
        // Cut [5,3] has b <= a → ignored → full segment.
        let segs = kept_segments(0.0, 10.0, &[(5.0, 3.0)]);
        assert_eq!(segs, vec![(0.0, 10.0)]);
    }

    #[test]
    fn kept_segments_tiny_piece_dropped() {
        // Cut [0,9.96] from [0,10] → remaining (9.96,10] is 0.04 s < 0.05 → dropped.
        let segs = kept_segments(0.0, 10.0, &[(0.0, 9.96)]);
        assert!(segs.is_empty());
    }

    #[test]
    fn kept_segments_everything_cut() {
        let segs = kept_segments(0.0, 5.0, &[(0.0, 5.0)]);
        assert!(segs.is_empty());
    }

    // ---- output_duration ----

    #[test]
    fn output_duration_speed_2() {
        let fx = Effects {
            cuts: vec![],
            speed: 2.0,
            blur: 0,
        };
        // 10 s at speed 2 → 5 s
        let dur = output_duration(0.0, 10.0, &fx);
        assert!((dur - 5.0).abs() < 1e-6);
    }

    #[test]
    fn output_duration_with_cuts_and_speed() {
        // Selection [0,10], cut [3,5] → kept = 8 s → speed 2 → 4 s
        let fx = Effects {
            cuts: vec![(3.0, 5.0)],
            speed: 2.0,
            blur: 0,
        };
        let dur = output_duration(0.0, 10.0, &fx);
        assert!((dur - 4.0).abs() < 1e-6);
    }

    // ---- atempo_chain ----

    #[test]
    fn atempo_1_is_anull() {
        assert_eq!(atempo_chain(1.0), "anull");
    }

    #[test]
    fn atempo_1_5() {
        assert_eq!(atempo_chain(1.5), "atempo=1.5");
    }

    #[test]
    fn atempo_3() {
        // 3.0 = 2.0 * 1.5
        assert_eq!(atempo_chain(3.0), "atempo=1.5,atempo=2");
    }

    #[test]
    fn atempo_4() {
        // 4.0 = 2.0 * 2.0
        assert_eq!(atempo_chain(4.0), "atempo=2,atempo=2");
    }

    #[test]
    fn atempo_0_5() {
        assert_eq!(atempo_chain(0.5), "atempo=0.5");
    }

    // ---- effects_pass_args ----

    #[test]
    fn plain_effects_minimal_video_chain() {
        let fx = Effects::default();
        let args = effects_pass_args(
            Path::new("in.mkv"),
            0.0,
            10.0,
            &fx,
            0,
            &["-c:v".into(), "libx264".into()],
            false,
            Path::new("out.mkv"),
        );
        let fc_idx = args.iter().position(|a| a == "-filter_complex").unwrap();
        let graph = &args[fc_idx + 1];
        assert_eq!(graph, "[0:v:0]null[v]");
    }

    #[test]
    fn effects_with_cuts_has_select() {
        let fx = Effects {
            cuts: vec![(2.0, 4.0)],
            speed: 1.0,
            blur: 0,
        };
        let args = effects_pass_args(
            Path::new("in.mkv"),
            0.0,
            10.0,
            &fx,
            0,
            &["-c:v".into(), "libx264".into()],
            false,
            Path::new("out.mkv"),
        );
        let fc_idx = args.iter().position(|a| a == "-filter_complex").unwrap();
        let graph = &args[fc_idx + 1];
        // Should contain select with between expressions
        assert!(graph.contains("select="));
        assert!(graph.contains("between(t,0.000,2.000)"));
        assert!(graph.contains("between(t,4.000,10.000)"));
        assert!(graph.contains("setpts=N/FRAME_RATE/TB"));
    }

    #[test]
    fn effects_with_blur_has_tmix() {
        let fx = Effects {
            cuts: vec![],
            speed: 1.0,
            blur: 2,
        };
        let args = effects_pass_args(
            Path::new("in.mkv"),
            0.0,
            10.0,
            &fx,
            0,
            &["-c:v".into(), "libx264".into()],
            false,
            Path::new("out.mkv"),
        );
        let fc_idx = args.iter().position(|a| a == "-filter_complex").unwrap();
        let graph = &args[fc_idx + 1];
        assert!(graph.contains("tmix=frames=4"));
    }

    #[test]
    fn effects_with_speed_has_setpts_and_atempo() {
        let fx = Effects {
            cuts: vec![],
            speed: 2.0,
            blur: 0,
        };
        let args = effects_pass_args(
            Path::new("in.mkv"),
            0.0,
            10.0,
            &fx,
            1,
            &["-c:v".into(), "libx264".into()],
            false,
            Path::new("out.mkv"),
        );
        let fc_idx = args.iter().position(|a| a == "-filter_complex").unwrap();
        let graph = &args[fc_idx + 1];
        assert!(graph.contains("setpts=PTS/2"));
        assert!(graph.contains("atempo=2"));
    }

    #[test]
    fn effects_maps_one_per_audio_track() {
        let fx = Effects::default();
        let args = effects_pass_args(
            Path::new("in.mkv"),
            0.0,
            10.0,
            &fx,
            3,
            &["-c:v".into(), "libx264".into()],
            false,
            Path::new("out.mkv"),
        );
        // Should have [a0], [a1], [a2] maps
        let map_vals: Vec<&String> = args
            .iter()
            .zip(args.windows(2))
            .filter(|(a, _)| a.as_str() == "-map")
            .map(|(_, w)| &w[1])
            .collect();
        // First map is [v], then [a0], [a1], [a2]
        assert!(map_vals.contains(&&"[v]".to_string()));
        assert!(map_vals.contains(&&"[a0]".to_string()));
        assert!(map_vals.contains(&&"[a1]".to_string()));
        assert!(map_vals.contains(&&"[a2]".to_string()));
    }

    #[test]
    fn effects_args_contain_correct_flags() {
        let fx = Effects::default();
        let out = PathBuf::from("out.mkv");
        let args = effects_pass_args(
            Path::new("in.mkv"),
            0.0,
            10.0,
            &fx,
            0,
            &["-c:v".into(), "libx264".into()],
            false,
            &out,
        );
        assert!(args.contains(&"-y".to_string()));
        assert!(args.contains(&"-hide_banner".to_string()));
        assert!(args.contains(&"-nostdin".to_string()));
        assert!(args.contains(&"matroska".to_string()));
        assert!(args.contains(&"pcm_s16le".to_string()));
        assert!(args.contains(&"out.mkv".to_string()));
    }

    #[test]
    fn output_time_follows_cuts_and_speed() {
        let fx = Effects { cuts: vec![(4.0, 6.0)], speed: 2.0, blur: 0 };
        // Selection 2..10: kept 0..2 and 4..8 (relative).
        assert!((super::output_time(2.0, 10.0, &fx, 3.0) - 0.5).abs() < 1e-9);
        assert!((super::output_time(2.0, 10.0, &fx, 5.0) - 1.0).abs() < 1e-9);
        assert!((super::output_time(2.0, 10.0, &fx, 8.0) - 2.0).abs() < 1e-9);
        assert!(super::changes(2.0, 10.0, &fx));
        assert!(!super::changes(2.0, 10.0, &Effects { cuts: vec![(11.0, 12.0)], ..Effects::default() }));
    }
}
