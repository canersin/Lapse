//! The effects pass: the picked part of a clip cut into pieces (cut-outs removed,
//! slowed-down parts, other videos put in between), joined, then motion blur, color,
//! fades. It writes a near-lossless file that the normal export then works on.

use std::path::Path;

// ── Data Types ──────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct SlowPart {
    pub from: f64,
    pub to: f64,
    pub factor: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColorAdjust {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
}

impl Default for ColorAdjust {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
        }
    }
}

impl ColorAdjust {
    pub fn is_neutral(&self) -> bool {
        let d = ColorAdjust::default();
        (self.brightness - d.brightness).abs() < 0.001
            && (self.contrast - d.contrast).abs() < 0.001
            && (self.saturation - d.saturation).abs() < 0.001
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Insert {
    pub at: f64,
    pub path: std::path::PathBuf,
    pub from: f64,
    pub to: f64,
    pub has_audio: bool,
    /// While it plays, the sound is the clip's own (from `at` on, like a cutaway in an
    /// edit) instead of the video's.
    pub clip_sound: bool,
    /// Loudness of the video's own sound, 0..=2.
    pub volume: f32,
}

impl Insert {
    pub fn new(at: f64, path: std::path::PathBuf, from: f64, to: f64, has_audio: bool) -> Insert {
        Insert { at, path, from, to, has_audio, clip_sound: false, volume: 1.0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Effects {
    pub cuts: Vec<(f64, f64)>,
    pub speed: f32,
    pub blur: u8,
    pub slow: Vec<SlowPart>,
    pub fade_in: f32,
    pub fade_out: f32,
    pub color: ColorAdjust,
    pub inserts: Vec<Insert>,
    /// A short dip to black (and sound) where parts meet: at cuts and around videos put in.
    pub smooth: bool,
    /// Still frames: (at, seconds). The picture stops at `at` for that long, the sound is silent.
    pub freezes: Vec<(f64, f64)>,
    /// Rewinds: (from, to). On reaching `to`, that stretch plays backwards fast, then the clip goes on.
    pub rewinds: Vec<(f64, f64)>,
    /// Slow motion slows down and speeds up again gradually instead of at once.
    pub ease_slow: bool,
    /// For the TikTok & Shorts format: the whole picture in the middle, the space above
    /// and below filled with a blurred copy instead of cropping. Applied by the export.
    pub vertical_fill: bool,
    /// The card from card.json in the config folder before / after the clip. Applied by the export.
    pub intro: bool,
    pub outro: bool,
}

/// How fast a rewind plays backwards.
pub const REWIND_SPEED: f64 = 2.0;

impl Default for Effects {
    fn default() -> Self {
        Self {
            cuts: Vec::new(),
            speed: 1.0,
            blur: 0,
            slow: Vec::new(),
            fade_in: 0.0,
            fade_out: 0.0,
            color: ColorAdjust::default(),
            inserts: Vec::new(),
            smooth: false,
            freezes: Vec::new(),
            rewinds: Vec::new(),
            ease_slow: false,
            vertical_fill: false,
            intro: false,
            outro: false,
        }
    }
}

impl Effects {
    pub fn is_plain(&self) -> bool {
        self.cuts.is_empty()
            && (self.speed - 1.0).abs() < 0.001
            && self.blur == 0
            && self.slow.is_empty()
            && (self.fade_in).abs() < 0.001
            && (self.fade_out).abs() < 0.001
            && self.color.is_neutral()
            && self.inserts.is_empty()
            && self.freezes.is_empty()
            && self.rewinds.is_empty()
    }
}

// ── Piece Types ─────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Main,
    Insert(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub source: Source,
    pub from: f64,
    pub to: f64,
    pub speed: f64,
    /// Seconds the last frame stays on screen after the piece.
    pub hold: f64,
    /// Played backwards (a rewind).
    pub reverse: bool,
}

impl Piece {
    pub fn out_len(&self) -> f64 {
        (self.to - self.from) / self.speed + self.hold
    }
}

/// Slow parts as they play: with `ease_slow` each one gets a few steps down to its
/// speed at the start and back up at the end.
pub fn slow_parts(fx: &Effects) -> Vec<SlowPart> {
    if !fx.ease_slow {
        return fx.slow.clone();
    }
    let mut out = Vec::new();
    for sp in &fx.slow {
        let (a, b) = (sp.from.min(sp.to), sp.from.max(sp.to));
        let f = sp.factor.clamp(0.25, 1.0);
        let ramp = ((b - a) / 3.0).min(0.6);
        if ramp < 0.09 || f >= 0.999 {
            out.push(sp.clone());
            continue;
        }
        let step = ramp / 3.0;
        for i in 0..3 {
            let g = 1.0 - (1.0 - f) * (i as f32 + 1.0) / 4.0;
            out.push(SlowPart { from: a + step * i as f64, to: a + step * (i + 1) as f64, factor: g });
        }
        out.push(SlowPart { from: a + ramp, to: b - ramp, factor: f });
        for i in 0..3 {
            let g = 1.0 - (1.0 - f) * (3 - i) as f32 / 4.0;
            out.push(SlowPart { from: b - ramp + step * i as f64, to: b - ramp + step * (i + 1) as f64, factor: g });
        }
    }
    out
}

// ── Helpers ─────────────────────────────────────────────────────────────────

fn merge_intervals(mut ivs: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    if ivs.is_empty() {
        return ivs;
    }
    ivs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<(f64, f64)> = vec![ivs[0]];
    for &(a, b) in &ivs[1..] {
        let last = out.last_mut().unwrap();
        if a <= last.1 {
            if b > last.1 {
                last.1 = b;
            }
        } else {
            out.push((a, b));
        }
    }
    out
}

fn format_num(v: f64) -> String {
    let s = format!("{:.6}", v);
    let s = s.trim_end_matches('0');
    let s = s.trim_end_matches('.');
    if s.is_empty() {
        "0".to_string()
    } else {
        s.to_string()
    }
}

fn format_f32(v: f32) -> String {
    format_num(v as f64)
}

// ── Function 1: kept_segments ───────────────────────────────────────────────

pub fn kept_segments(start: f64, end: f64, cuts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let total = end - start;
    if total < 0.05 {
        return Vec::new();
    }

    let valid_cuts: Vec<(f64, f64)> = cuts
        .iter()
        .filter(|&&(a, b)| b > a)
        .map(|&(a, b)| ((a - start).max(0.0), (b - start).min(total)))
        .filter(|&(a, b)| b > a)
        .collect();

    if valid_cuts.is_empty() {
        return vec![(0.0, total)];
    }

    let merged = merge_intervals(valid_cuts);
    let mut result = Vec::new();
    let mut pos = 0.0;

    for &(a, b) in &merged {
        if a > pos {
            let len = a - pos;
            if len >= 0.05 {
                result.push((pos, a));
            }
        }
        pos = b;
    }

    if pos < total {
        let len = total - pos;
        if len >= 0.05 {
            result.push((pos, total));
        }
    }

    result
}

/// Cuts that keep only the moments around `moments` (each from `before` s ahead to
/// `after` s past it, overlapping ones joined) inside [start, end].
pub fn cuts_keeping(start: f64, end: f64, moments: &[f64], before: f64, after: f64) -> Vec<(f64, f64)> {
    let mut keep: Vec<(f64, f64)> = moments
        .iter()
        .filter(|m| **m >= start - after && **m <= end + before)
        .map(|m| ((m - before).max(start), (m + after).min(end)))
        .filter(|(a, b)| b > a)
        .collect();
    keep.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (a, b) in keep {
        match merged.last_mut() {
            Some(last) if a <= last.1 + 0.5 => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    let mut cuts = Vec::new();
    let mut pos = start;
    for (a, b) in &merged {
        if a - pos >= 0.1 {
            cuts.push((pos, *a));
        }
        pos = *b;
    }
    if !merged.is_empty() && end - pos >= 0.1 {
        cuts.push((pos, end));
    }
    cuts
}

// ── Function 2: pieces ──────────────────────────────────────────────────────

pub fn pieces(start: f64, end: f64, fx: &Effects) -> Vec<Piece> {
    let base_speed = (fx.speed as f64).clamp(0.5, 4.0);
    let raw_segs = kept_segments(start, end, &fx.cuts);
    let abs_segs: Vec<(f64, f64)> = raw_segs
        .iter()
        .map(|&(a, b)| (start + a, start + b))
        .collect();

    let slow = slow_parts(fx);
    // Collect all split points strictly inside each segment
    let mut all_splits: Vec<f64> = Vec::new();
    for &(s, e) in &abs_segs {
        for &(at, _) in &fx.freezes {
            if at > s && at < e {
                all_splits.push(at);
            }
        }
        for &(_, to) in &fx.rewinds {
            if to > s && to < e {
                all_splits.push(to);
            }
        }
        for sp in &slow {
            if sp.from > s && sp.from < e {
                all_splits.push(sp.from);
            }
            if sp.to > s && sp.to < e {
                all_splits.push(sp.to);
            }
        }
        for ins in &fx.inserts {
            if ins.at > s && ins.at < e {
                all_splits.push(ins.at);
            }
        }
    }
    all_splits.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    all_splits.dedup_by(|a, b| (*a - *b).abs() < 1e-9);

    // Build subdivided main pieces
    let mut main_pieces: Vec<(f64, f64)> = Vec::new();
    for &(s, e) in &abs_segs {
        let mut bounds: Vec<f64> = vec![s];
        for &sp in &all_splits {
            if sp > s && sp < e {
                bounds.push(sp);
            }
        }
        bounds.push(e);
        for i in 0..bounds.len() - 1 {
            main_pieces.push((bounds[i], bounds[i + 1]));
        }
    }

    // Compute speed for each main piece
    let main_speeds: Vec<f64> = main_pieces
        .iter()
        .map(|&(from, to)| {
            let mut best = base_speed;
            for sp in &slow {
                if sp.from <= from + 1e-9 && sp.to >= to - 1e-9 {
                    let f = (sp.factor as f64).clamp(0.25, 1.0);
                    let spd = base_speed * f;
                    if spd < best {
                        best = spd;
                    }
                }
            }
            best
        })
        .collect();

    // Build main Piece vec
    let main_vec: Vec<Piece> = main_pieces
        .iter()
        .zip(main_speeds.iter())
        .filter(|(&(f, t), _)| t - f >= 0.01)
        .map(|(&(from, to), &spd)| Piece {
            source: Source::Main,
            from,
            to,
            speed: spd,
            hold: fx
                .freezes
                .iter()
                .filter(|(at, len)| (at - to).abs() < 1e-6 && *len > 0.0)
                .map(|(_, len)| len.min(10.0))
                .sum(),
            reverse: false,
        })
        .collect();

    // Build insert pieces and merge into main_vec
    let mut valid_inserts: Vec<usize> = (0..fx.inserts.len())
        .filter(|&i| {
            let ins = &fx.inserts[i];
            (ins.to - ins.from) >= 0.05 && ins.at >= start && ins.at <= end
        })
        .collect();
    valid_inserts.sort_by(|&a, &b| {
        fx.inserts[a]
            .at
            .partial_cmp(&fx.inserts[b].at)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Videos put in and rewinds, each placed where the clip reaches its point.
    let mut extras: Vec<(f64, Piece)> = valid_inserts
        .iter()
        .map(|&ii| {
            let ins = &fx.inserts[ii];
            (ins.at, Piece { source: Source::Insert(ii), from: ins.from, to: ins.to, speed: 1.0, hold: 0.0, reverse: false })
        })
        .collect();
    for &(from, to) in &fx.rewinds {
        let (a, b) = (from.min(to).max(start), from.max(to));
        // Only where the clip actually plays up to `to`.
        let shown = main_vec.iter().any(|p| (p.to - b).abs() < 1e-6);
        if b - a >= 0.1 && shown {
            extras.push((b, Piece { source: Source::Main, from: a, to: b, speed: REWIND_SPEED, hold: 0.0, reverse: true }));
        }
    }
    extras.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut result: Vec<Piece> = Vec::new();
    let mut mi = 0;

    for (at, piece) in extras {
        while mi < main_vec.len() && main_vec[mi].from < at - 1e-9 {
            result.push(main_vec[mi].clone());
            mi += 1;
        }
        result.push(piece);
    }
    while mi < main_vec.len() {
        result.push(main_vec[mi].clone());
        mi += 1;
    }

    result
}

// ── Function 3: output_duration ─────────────────────────────────────────────

pub fn output_duration(start: f64, end: f64, fx: &Effects) -> f64 {
    pieces(start, end, fx).iter().map(|p| p.out_len()).sum()
}

// ── Function 4: output_time ─────────────────────────────────────────────────

pub fn output_time(start: f64, end: f64, fx: &Effects, t: f64) -> f64 {
    let ps = pieces(start, end, fx);
    let mut acc = 0.0;

    for p in &ps {
        match p.source {
            // A rewind comes right after the clip reaches its end point.
            Source::Main if p.reverse => {
                if p.to <= t {
                    acc += p.out_len();
                }
            }
            Source::Main => {
                if t >= p.to {
                    acc += p.out_len();
                } else if t > p.from {
                    acc += ((t - p.from) / p.speed).min(p.out_len());
                    break;
                } else {
                    break;
                }
            }
            Source::Insert(ii) => {
                if fx.inserts[ii].at <= t {
                    acc += p.out_len();
                }
            }
        }
    }
    acc
}

// ── Function 5: changes ─────────────────────────────────────────────────────

pub fn changes(start: f64, end: f64, fx: &Effects) -> bool {
    if fx.is_plain() {
        let ps = pieces(start, end, fx);
        if ps.len() == 1
            && ps[0].source == Source::Main
            && (ps[0].from - start).abs() < 1e-6
            && (ps[0].to - end).abs() < 1e-6
            && (ps[0].speed - 1.0).abs() < 1e-6
            && ps[0].hold == 0.0
        {
            return false;
        }
    }
    true
}

// ── Function 6: atempo_chain ────────────────────────────────────────────────

pub fn atempo_chain(speed: f64) -> String {
    let speed = speed.clamp(0.25, 4.0);
    if (speed - 1.0).abs() < 0.001 {
        return "anull".to_string();
    }

    let mut factors: Vec<f64> = Vec::new();
    let mut remaining = speed;

    while remaining > 2.0 + 0.001 {
        factors.push(2.0);
        remaining /= 2.0;
    }
    while remaining < 0.5 - 0.001 {
        factors.push(0.5);
        remaining /= 0.5;
    }
    factors.push(remaining);

    let parts: Vec<String> = factors.iter().map(|&f| format!("atempo={}", format_num(f))).collect();
    parts.join(",")
}

// ── Function 7: effects_pass_args ───────────────────────────────────────────

pub fn effects_pass_args(
    input: &Path,
    start: f64,
    end: f64,
    fx: &Effects,
    audio_tracks: usize,
    width: u32,
    height: u32,
    fps: f64,
    video_codec: &[String],
    hw_upload: bool,
    output: &Path,
) -> Vec<String> {
    let w = (width as i64).max(2);
    let w = if w % 2 == 0 { w } else { w - 1 };
    let h = (height as i64).max(2);
    let h = if h % 2 == 0 { h } else { h - 1 };
    let w = w as u32;
    let h = h as u32;

    let fps_val = if fps > 0.0 { fps } else { 60.0 };
    let fps_str = format_num(fps_val);

    let ps = pieces(start, end, fx);
    let n = ps.len();
    let t = audio_tracks;
    let d = ps.iter().map(|p| p.out_len()).sum::<f64>();

    let mut chains: Vec<String> = Vec::new();

    // Smooth joins: each piece fades out at its end and in at its start where it meets
    // another one, so the parts dip through black instead of jumping.
    let joins = |k: usize, len: f64| -> (Option<f64>, Option<f64>) {
        if !fx.smooth || n < 2 {
            return (None, None);
        }
        let d = (len / 3.0).min(0.25);
        ((k > 0).then_some(d), (k + 1 < n).then_some(d))
    };
    let video_joins = |k: usize, len: f64| -> String {
        let (fin, fout) = joins(k, len);
        let mut out = String::new();
        if let Some(d) = fin {
            out.push_str(&format!(",fade=t=in:st=0:d={:.3}", d));
        }
        if let Some(d) = fout {
            out.push_str(&format!(",fade=t=out:st={:.3}:d={:.3}", len - d, d));
        }
        out
    };
    let audio_joins = |k: usize, len: f64| -> String {
        let (fin, fout) = joins(k, len);
        let mut out = String::new();
        if let Some(d) = fin {
            out.push_str(&format!(",afade=t=in:st=0:d={:.3}", d));
        }
        if let Some(d) = fout {
            out.push_str(&format!(",afade=t=out:st={:.3}:d={:.3}", len - d, d));
        }
        out
    };

    // Per-piece chains
    for (k, p) in ps.iter().enumerate() {
        let (src_idx, a, b, spd_str) = match p.source {
            Source::Main => (0u32, p.from - start, p.to - start, format_num(p.speed)),
            Source::Insert(i) => (
                1 + i as u32,
                p.from,
                p.to,
                format_num(p.speed),
            ),
        };

        // Video
        chains.push(format!(
            "[{n}:v:0]trim=start={a:.3}:end={b:.3},setpts=PTS-STARTPTS,{rev}setpts=(PTS-STARTPTS)/{spd},scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps},format=yuv420p{hold}{joins}[v{k}]",
            rev = if p.reverse { "reverse," } else { "" },
            hold = if p.hold > 0.0 { format!(",tpad=stop_mode=clone:stop_duration={:.3}", p.hold) } else { String::new() },
            joins = video_joins(k, p.out_len()),
            n = src_idx,
            a = a,
            b = b,
            spd = spd_str,
            w = w,
            h = h,
            fps = fps_str,
            k = k,
        ));

        // Audio per track
        for j in 0..t {
            let label = format!("a{}_{}", k, j);
            let chain = match p.source {
                Source::Main => {
                    format!(
                        "[0:a:{j}]atrim=start={a:.3}:end={b:.3},asetpts=PTS-STARTPTS,{rev}{atempo},aresample=48000,aformat=channel_layouts=stereo{hold}[{label}]",
                        rev = if p.reverse { "areverse," } else { "" },
                        hold = if p.hold > 0.0 { format!(",apad=pad_dur={:.3}", p.hold) } else { String::new() },
                        j = j,
                        a = a,
                        b = b,
                        atempo = atempo_chain(p.speed),
                        label = label,
                    )
                }
                Source::Insert(i) => {
                    let ins = &fx.inserts[i];
                    // Padded to the piece's length, so a short sound can't shift the rest.
                    let len = p.out_len();
                    if ins.clip_sound {
                        // The clip's own sound under the video, from where it was put in.
                        let from = (ins.at - start).max(0.0);
                        format!(
                            "[0:a:{j}]atrim=start={from:.3}:end={to:.3},asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo,apad=whole_dur={len:.3},atrim=duration={len:.3}[{label}]",
                            to = from + len,
                        )
                    } else if ins.has_audio && j == 0 {
                        format!(
                            "[{n}:a:0]atrim=start={a:.3}:end={b:.3},asetpts=PTS-STARTPTS,volume={vol},aresample=48000,aformat=channel_layouts=stereo,apad=whole_dur={len:.3},atrim=duration={len:.3}[{label}]",
                            n = 1 + i,
                            vol = format_num(ins.volume.clamp(0.0, 2.0) as f64),
                        )
                    } else {
                        let ol = p.out_len();
                        format!(
                            "anullsrc=r=48000:cl=stereo,atrim=duration={ol:.3}[{label}]",
                            ol = ol,
                            label = label,
                        )
                    }
                }
            };
            // The piece's join fades go just before its label.
            let chain = match chain.rfind('[') {
                Some(at) if fx.smooth => format!("{}{}{}", &chain[..at], audio_joins(k, p.out_len()), &chain[at..]),
                _ => chain,
            };
            chains.push(chain);
        }
    }

    // Concat
    let mut concat_inputs = String::new();
    for k in 0..n {
        concat_inputs.push_str(&format!("[v{}]", k));
        for j in 0..t {
            concat_inputs.push_str(&format!("[a{}_{}]", k, j));
        }
    }

    let concat_chain = if t == 0 {
        format!("{}concat=n={}:v=1:a=0[vc]", concat_inputs, n)
    } else {
        let ac_labels: Vec<String> = (0..t).map(|j| format!("[ac{}]", j)).collect();
        format!(
            "{}concat=n={}:v=1:a={}[vc]{}",
            concat_inputs,
            n,
            t,
            ac_labels.join("")
        )
    };
    chains.push(concat_chain);

    // Post-concat video chain
    let mut vf_parts: Vec<String> = Vec::new();
    if fx.blur == 1 {
        vf_parts.push("tmix=frames=2".to_string());
    } else if fx.blur == 2 {
        vf_parts.push("tmix=frames=4".to_string());
    }
    if !fx.color.is_neutral() {
        vf_parts.push(format!(
            "eq=brightness={}:contrast={}:saturation={}",
            format_f32(fx.color.brightness),
            format_f32(fx.color.contrast),
            format_f32(fx.color.saturation),
        ));
    }
    if fx.fade_in > 0.0 {
        vf_parts.push(format!("fade=t=in:st=0:d={}", format_f32(fx.fade_in)));
    }
    if fx.fade_out > 0.0 {
        let st = (d - fx.fade_out as f64).max(0.0);
        vf_parts.push(format!(
            "fade=t=out:st={st:.3}:d={}",
            format_f32(fx.fade_out)
        ));
    }
    if hw_upload {
        vf_parts.push("format=nv12,hwupload".to_string());
    }

    let vf_str = if vf_parts.is_empty() {
        "null".to_string()
    } else {
        vf_parts.join(",")
    };
    chains.push(format!("[vc]{v_str}[v]", v_str = vf_str));

    // Post-concat audio per track
    for j in 0..t {
        let mut af_parts: Vec<String> = Vec::new();
        if fx.fade_in > 0.0 {
            af_parts.push(format!("afade=t=in:st=0:d={}", format_f32(fx.fade_in)));
        }
        if fx.fade_out > 0.0 {
            let st = d - fx.fade_out as f64;
            af_parts.push(format!(
                "afade=t=out:st={st:.3}:d={}",
                format_f32(fx.fade_out)
            ));
        }
        af_parts.push("anull".to_string());
        chains.push(format!("[ac{}]{}[a{}]", j, af_parts.join(","), j));
    }

    let filter_complex = chains.join(";");

    // Build args
    let mut args: Vec<String> = Vec::new();
    args.push("-y".into());
    args.push("-hide_banner".into());
    args.push("-nostdin".into());
    args.push("-progress".into());
    args.push("pipe:1".into());
    args.push("-ss".into());
    args.push(format!("{:.3}", start));
    args.push("-t".into());
    args.push(format!("{:.3}", end - start));
    args.push("-i".into());
    args.push(input.display().to_string());

    for ins in &fx.inserts {
        args.push("-i".into());
        args.push(ins.path.display().to_string());
    }

    args.push("-filter_complex".into());
    args.push(filter_complex);
    args.push("-map".into());
    args.push("[v]".into());

    for j in 0..t {
        args.push("-map".into());
        args.push(format!("[a{}]", j));
    }

    for codec in video_codec {
        args.push(codec.clone());
    }

    args.push("-c:a".into());
    args.push("pcm_s16le".into());
    args.push("-f".into());
    args.push("matroska".into());
    args.push(output.display().to_string());

    args
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_kept_segments_no_cuts() {
        let r = kept_segments(0.0, 10.0, &[]);
        assert_eq!(r, vec![(0.0, 10.0)]);
    }

    #[test]
    fn test_kept_segments_one_cut() {
        let r = kept_segments(0.0, 10.0, &[(3.0, 5.0)]);
        assert_eq!(r, vec![(0.0, 3.0), (5.0, 10.0)]);
    }

    #[test]
    fn test_kept_segments_merge() {
        let r = kept_segments(0.0, 10.0, &[(2.0, 5.0), (4.0, 7.0)]);
        assert_eq!(r, vec![(0.0, 2.0), (7.0, 10.0)]);
    }

    #[test]
    fn test_kept_segments_cut_outside() {
        // start 2, end 8, cuts [(0,3),(9,12)]
        // total=6. (0,3)->clip to (0,3) removes [0,3] leaving (3,6)->abs(5,8)
        // (9,12)->clip to (6,6) empty, ignored
        let r = kept_segments(2.0, 8.0, &[(0.0, 3.0), (9.0, 12.0)]);
        assert_eq!(r, vec![(1.0, 6.0)]);
    }

    #[test]
    fn test_kept_segments_empty_if_too_short() {
        let r = kept_segments(0.0, 0.03, &[]);
        assert!(r.is_empty());
    }

    #[test]
    fn test_pieces_with_slow_part() {
        let mut fx = Effects::default();
        fx.slow.push(SlowPart {
            from: 2.0,
            to: 4.0,
            factor: 0.5,
        });
        let ps = pieces(0.0, 10.0, &fx);
        assert_eq!(ps.len(), 3);

        assert_eq!(ps[0].source, Source::Main);
        assert!((ps[0].from - 0.0).abs() < 1e-9);
        assert!((ps[0].to - 2.0).abs() < 1e-9);
        assert!((ps[0].speed - 1.0).abs() < 1e-9);

        assert_eq!(ps[1].source, Source::Main);
        assert!((ps[1].from - 2.0).abs() < 1e-9);
        assert!((ps[1].to - 4.0).abs() < 1e-9);
        assert!((ps[1].speed - 0.5).abs() < 1e-9);

        assert_eq!(ps[2].source, Source::Main);
        assert!((ps[2].from - 4.0).abs() < 1e-9);
        assert!((ps[2].to - 10.0).abs() < 1e-9);
        assert!((ps[2].speed - 1.0).abs() < 1e-9);

        // output_duration: 2 + 2/0.5 + 6 = 2 + 4 + 6 = 12
        let dur = output_duration(0.0, 10.0, &fx);
        assert!((dur - 12.0).abs() < 1e-9);
    }

    #[test]
    fn test_pieces_with_insert() {
        let mut fx = Effects::default();
        fx.inserts.push(Insert::new(5.0, std::path::PathBuf::from("insert.mp4"), 0.0, 3.0, false));
        let ps = pieces(0.0, 10.0, &fx);
        assert_eq!(ps.len(), 3);

        assert_eq!(ps[0].source, Source::Main);
        assert!((ps[0].from - 0.0).abs() < 1e-9);
        assert!((ps[0].to - 5.0).abs() < 1e-9);

        assert_eq!(ps[1].source, Source::Insert(0));
        assert!((ps[1].from - 0.0).abs() < 1e-9);
        assert!((ps[1].to - 3.0).abs() < 1e-9);

        assert_eq!(ps[2].source, Source::Main);
        assert!((ps[2].from - 5.0).abs() < 1e-9);
        assert!((ps[2].to - 10.0).abs() < 1e-9);

        // duration: 5 + 3 + 5 = 13
        let dur = output_duration(0.0, 10.0, &fx);
        assert!((dur - 13.0).abs() < 1e-9);
    }

    #[test]
    fn test_output_time_with_insert() {
        let mut fx = Effects::default();
        fx.inserts.push(Insert::new(5.0, std::path::PathBuf::from("insert.mp4"), 0.0, 3.0, false));

        // Pieces: Main(0,5,1.0), Insert(0)(0,3,1.0), Main(5,10,1.0)
        // t=4: piece0 main, 4 > 0 and 4 < 5 => acc += (4-0)/1.0 = 4
        let t4 = output_time(0.0, 10.0, &fx, 4.0);
        assert!((t4 - 4.0).abs() < 1e-9);

        // t=6: piece0 main, 6 >= 5 => acc += 5; piece1 insert at=5<=6 => acc += 3;
        //       piece2 main, 6 > 5 and 6 < 10 => acc += (6-5)/1.0 = 1; total = 9
        let t6 = output_time(0.0, 10.0, &fx, 6.0);
        assert!((t6 - 9.0).abs() < 1e-9);
    }

    #[test]
    fn test_cuts_global_speed() {
        let mut fx = Effects::default();
        fx.cuts = vec![(2.0, 4.0)];
        fx.speed = 2.0;
        // kept_segments(0,10,[(2,4)]) = [(0,2),(4,10)]
        // pieces: Main(0,2,2.0), Main(4,10,2.0)
        // duration: 2/2 + 6/2 = 1 + 3 = 4
        let dur = output_duration(0.0, 10.0, &fx);
        assert!((dur - 4.0).abs() < 1e-9);
    }

    #[test]
    fn freezes_rewinds_and_eased_slow_motion() {
        // 10 s clip; 1.5 s still at 3 s; at 8 s the 6..8 stretch plays back at 2x (1 s).
        let fx = Effects { freezes: vec![(3.0, 1.5)], rewinds: vec![(6.0, 8.0)], ..Default::default() };
        let ps = pieces(0.0, 10.0, &fx);
        assert_eq!(ps.len(), 4, "{:?}", ps);
        assert!((ps[0].to - 3.0).abs() < 1e-9 && (ps[0].hold - 1.5).abs() < 1e-9);
        assert!(ps[2].reverse && (ps[2].out_len() - 1.0).abs() < 1e-9);
        assert!((output_duration(0.0, 10.0, &fx) - 12.5).abs() < 1e-9);
        // Something at 9 s lands after the still and the rewind.
        assert!((output_time(0.0, 10.0, &fx, 9.0) - 11.5).abs() < 1e-9);
        assert!((output_time(0.0, 10.0, &fx, 2.0) - 2.0).abs() < 1e-9);
        assert!(changes(0.0, 10.0, &Effects { freezes: vec![(3.0, 1.0)], ..Default::default() }));
        let args = effects_pass_args(Path::new("in.mp4"), 0.0, 10.0, &fx, 1, 1280, 720, 60.0, &[], false, Path::new("out.mkv"));
        let graph = &args[args.iter().position(|a| a == "-filter_complex").unwrap() + 1];
        assert!(graph.contains("tpad=stop_mode=clone:stop_duration=1.500[v0]"), "{}", graph);
        assert!(graph.contains("apad=pad_dur=1.500[a0_0]"), "{}", graph);
        assert!(graph.contains("setpts=PTS-STARTPTS,reverse,setpts=(PTS-STARTPTS)/2"), "{}", graph);
        assert!(graph.contains("areverse,atempo=2"), "{}", graph);
        // A rewind of a stretch that was cut away never plays.
        let gone = Effects { cuts: vec![(7.0, 9.0)], rewinds: vec![(6.0, 8.0)], ..Default::default() };
        assert!(pieces(0.0, 10.0, &gone).iter().all(|p| !p.reverse));

        // Eased slow motion: same start and end, steps in between, a bit shorter than abrupt.
        let slow = vec![SlowPart { from: 2.0, to: 6.0, factor: 0.5 }];
        let eased = Effects { slow: slow.clone(), ease_slow: true, ..Default::default() };
        let parts = slow_parts(&eased);
        assert_eq!(parts.len(), 7);
        assert!((parts[0].from - 2.0).abs() < 1e-9 && (parts[6].to - 6.0).abs() < 1e-9);
        let abrupt = output_duration(0.0, 10.0, &Effects { slow, ..Default::default() });
        let smooth = output_duration(0.0, 10.0, &eased);
        assert!(smooth < abrupt && smooth > 10.0, "{} {}", smooth, abrupt);
    }

    #[test]
    fn highlight_keeps_a_window_around_each_moment() {
        // Kills at 10, 12 (joined) and 40 in 0..60, 4 s before and 2 s after.
        let cuts = cuts_keeping(0.0, 60.0, &[10.0, 12.0, 40.0], 4.0, 2.0);
        assert_eq!(cuts, vec![(0.0, 6.0), (14.0, 36.0), (42.0, 60.0)]);
        assert!((output_duration(0.0, 60.0, &Effects { cuts, ..Default::default() }) - 14.0).abs() < 1e-9);
        // Nothing to keep: no cuts at all (rather than cutting everything).
        assert!(cuts_keeping(0.0, 60.0, &[], 4.0, 2.0).is_empty());
        assert!(cuts_keeping(0.0, 60.0, &[100.0], 4.0, 2.0).is_empty());
    }

    #[test]
    fn smooth_joins_fade_only_where_parts_meet() {
        let fx = Effects { cuts: vec![(4.0, 6.0)], smooth: true, ..Default::default() };
        let args = effects_pass_args(Path::new("in.mp4"), 0.0, 10.0, &fx, 1, 1280, 720, 60.0, &[], false, Path::new("out.mkv"));
        let graph = &args[args.iter().position(|a| a == "-filter_complex").unwrap() + 1];
        // First piece (4 s): only a fade out at its end; second (4 s): only a fade in.
        assert!(graph.contains("format=yuv420p,fade=t=out:st=3.750:d=0.250[v0]"), "{}", graph);
        assert!(graph.contains("format=yuv420p,fade=t=in:st=0:d=0.250[v1]"), "{}", graph);
        assert!(graph.contains("afade=t=out:st=3.750:d=0.250[a0_0]"), "{}", graph);
        assert!(graph.contains("afade=t=in:st=0:d=0.250[a1_0]"), "{}", graph);
        let plain = Effects { cuts: vec![(4.0, 6.0)], ..Default::default() };
        let args = effects_pass_args(Path::new("in.mp4"), 0.0, 10.0, &plain, 1, 1280, 720, 60.0, &[], false, Path::new("out.mkv"));
        assert!(!args.iter().any(|a| a.contains("fade=")));
    }

    #[test]
    fn test_atempo_chain() {
        assert_eq!(atempo_chain(0.25), "atempo=0.5,atempo=0.5");
        assert_eq!(atempo_chain(1.0), "anull");
        assert_eq!(atempo_chain(2.0), "atempo=2");
        assert_eq!(atempo_chain(3.0), "atempo=2,atempo=1.5");
        assert_eq!(atempo_chain(0.75), "atempo=0.75");
        assert_eq!(atempo_chain(4.0), "atempo=2,atempo=2");
    }

    #[test]
    fn test_changes_false_for_default() {
        let fx = Effects::default();
        assert!(!changes(0.0, 10.0, &fx));
    }

    #[test]
    fn test_changes_true_for_fade_in() {
        let mut fx = Effects::default();
        fx.fade_in = 1.0;
        assert!(changes(0.0, 10.0, &fx));
    }

    #[test]
    fn test_effects_pass_args_with_insert() {
        let mut fx = Effects::default();
        fx.inserts.push(Insert::new(5.0, std::path::PathBuf::from("insert.mp4"), 0.0, 3.0, false));

        let input = Path::new("input.mp4");
        let output = Path::new("output.mkv");
        let codec = vec!["libx264".to_string()];

        let args = effects_pass_args(
            input,
            0.0,
            10.0,
            &fx,
            2,
            1920,
            1080,
            30.0,
            &codec,
            false,
            output,
        );

        let joined = args.join(" ");
        assert!(joined.contains("concat=n=3:v=1:a=2"), "should contain concat=n=3:v=1:a=2");
        assert!(
            joined.contains("-i insert.mp4") || joined.contains("-i"),
            "should contain -i for insert"
        );
        // Count -i occurrences: first for main input, second for insert
        let i_count = args.iter().filter(|a| *a == "-i").count();
        assert_eq!(i_count, 2, "should have -i twice");
        // Insert without audio should produce anullsrc
        assert!(joined.contains("anullsrc"), "insert without audio should use anullsrc");
    }

    #[test]
    fn test_effects_pass_args_fades() {
        let mut fx = Effects::default();
        fx.fade_in = 1.0;
        fx.fade_out = 1.0;

        let input = Path::new("input.mp4");
        let output = Path::new("output.mkv");
        let codec = vec!["libx264".to_string()];

        let args = effects_pass_args(
            input,
            0.0,
            10.0,
            &fx,
            1,
            1920,
            1080,
            30.0,
            &codec,
            false,
            output,
        );

        let joined = args.join(" ");
        assert!(
            joined.contains("fade=t=out:st=9.000:d=1"),
            "should contain fade out at st=9.000"
        );
    }
}
