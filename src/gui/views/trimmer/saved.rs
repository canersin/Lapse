use crate::effects::{ColorAdjust, Effects, Insert, SlowPart};
use crate::export::{CropAspect, CropRect};
use crate::gui::views::trimmer::overlays::{Overlay, OverlayKind};
use eframe::egui::Color32;
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

// ── data type ────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct SavedEdits {
    pub trim_start: f64,
    pub trim_end: f64,
    pub effects: Effects,
    pub overlays: Vec<Overlay>,
    pub crop: Option<CropRect>,
    pub crop_aspect: CropAspect,
    /// Seconds of the clip chosen as its cover picture.
    pub cover: Option<f64>,
}

// ── serialization ────────────────────────────────────────────────────────────

fn color_to_json(c: &Color32) -> Value {
    let [r, g, b, a] = c.to_array();
    json!([r, g, b, a])
}

fn color_from_json(v: &Value) -> Color32 {
    if let Some(arr) = v.as_array() {
        if arr.len() == 4 {
            let r = arr[0].as_u64().unwrap_or(255) as u8;
            let g = arr[1].as_u64().unwrap_or(255) as u8;
            let b = arr[2].as_u64().unwrap_or(255) as u8;
            let a = arr[3].as_u64().unwrap_or(255) as u8;
            return Color32::from_rgba_premultiplied(r, g, b, a);
        }
    }
    Color32::WHITE
}

fn aspect_to_str(a: &CropAspect) -> &'static str {
    match a {
        CropAspect::Free => "free",
        CropAspect::Vertical9x16 => "vertical",
        CropAspect::Square => "square",
        CropAspect::Wide16x9 => "wide",
    }
}

fn aspect_from_str(s: &str) -> CropAspect {
    match s {
        "free" => CropAspect::Free,
        "vertical" => CropAspect::Vertical9x16,
        "square" => CropAspect::Square,
        "wide" => CropAspect::Wide16x9,
        _ => CropAspect::Free,
    }
}

fn insert_to_json(ins: &Insert) -> Value {
    json!({
        "at": ins.at,
        "path": ins.path.to_string_lossy(),
        "from": ins.from,
        "to": ins.to,
        "has_audio": ins.has_audio,
        "clip_sound": ins.clip_sound,
        "volume": ins.volume,
    })
}

fn insert_from_json(v: &Value) -> Option<Insert> {
    let path_str = v.get("path")?.as_str()?;
    let path = PathBuf::from(path_str);
    let get_f64 = |k: &str, d: f64| {
        v.get(k)
            .and_then(|x| x.as_f64())
            .unwrap_or(d)
    };
    let get_f32 = |k: &str, d: f32| {
        v.get(k)
            .and_then(|x| x.as_f64())
            .map(|x| x as f32)
            .unwrap_or(d)
    };
    let get_bool = |k: &str, d: bool| {
        v.get(k)
            .and_then(|x| x.as_bool())
            .unwrap_or(d)
    };
    Some(Insert {
        at: get_f64("at", 0.0),
        path,
        from: get_f64("from", 0.0),
        to: get_f64("to", 0.0),
        has_audio: get_bool("has_audio", false),
        clip_sound: get_bool("clip_sound", false),
        volume: get_f32("volume", 1.0),
    })
}

fn overlay_to_json(ov: &Overlay) -> Value {
    let base = || {
        json!({
            "x": ov.x,
            "y": ov.y,
            "start": ov.start,
            "end": ov.end,
        })
    };
    let mut obj = base();
    match &ov.kind {
        OverlayKind::Text {
            text,
            size,
            color,
            outline,
        } => {
            obj["type"] = json!("text");
            obj["text"] = json!(text);
            obj["size"] = json!(size);
            obj["color"] = color_to_json(color);
            obj["outline"] = json!(outline);
        }
        OverlayKind::Image {
            path,
            scale,
            opacity,
        } => {
            obj["type"] = json!("image");
            obj["path"] = json!(path.to_string_lossy());
            obj["scale"] = json!(scale);
            obj["opacity"] = json!(opacity);
        }
        OverlayKind::Video {
            path,
            scale,
            opacity,
            sound,
            volume,
        } => {
            obj["type"] = json!("video");
            obj["path"] = json!(path.to_string_lossy());
            obj["scale"] = json!(scale);
            obj["opacity"] = json!(opacity);
            obj["sound"] = json!(sound);
            obj["volume"] = json!(volume);
        }
        OverlayKind::Audio { path, volume, duck } => {
            obj["type"] = json!("audio");
            obj["path"] = json!(path.to_string_lossy());
            obj["volume"] = json!(volume);
            obj["duck"] = json!(duck);
        }
        OverlayKind::Blur { w, h } => {
            obj["type"] = json!("blur");
            obj["w"] = json!(w);
            obj["h"] = json!(h);
        }
    }
    obj
}

fn overlay_from_json(v: &Value) -> Option<Overlay> {
    let typ = v.get("type")?.as_str()?;

    let x = v.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let y = v.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let start = v.get("start").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let end = v.get("end").and_then(|v| v.as_f64()).unwrap_or(0.0);

    let kind = match typ {
        "text" => {
            let text = v.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let size = v.get("size").and_then(|v| v.as_f64()).unwrap_or(0.06) as f32;
            let color = v
                .get("color")
                .map(color_from_json)
                .unwrap_or(Color32::WHITE);
            let outline = v.get("outline").and_then(|v| v.as_bool()).unwrap_or(true);
            OverlayKind::Text {
                text,
                size,
                color,
                outline,
            }
        }
        "image" | "video" | "audio" => {
            let path_str = v.get("path")?.as_str()?;
            let path = PathBuf::from(path_str);
            let scale = v.get("scale").and_then(|v| v.as_f64()).unwrap_or(0.25) as f32;
            let opacity = v.get("opacity").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
            let volume = v.get("volume").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
            match typ {
                "image" => OverlayKind::Image { path, scale, opacity },
                "video" => {
                    let sound = v.get("sound").and_then(|v| v.as_bool()).unwrap_or(false);
                    OverlayKind::Video {
                        path,
                        scale,
                        opacity,
                        sound,
                        volume,
                    }
                }
                _ => {
                    let duck = v.get("duck").and_then(|v| v.as_bool()).unwrap_or(true);
                    OverlayKind::Audio { path, volume, duck }
                }
            }
        }
        "blur" => {
            let w = v.get("w").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let h = v.get("h").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            OverlayKind::Blur { w, h }
        }
        _ => return None,
    };

    Some(Overlay {
        kind,
        x,
        y,
        start,
        end,
    })
}

fn effects_to_json(eff: &Effects) -> Value {
    let cuts: Vec<Value> = eff.cuts.iter().map(|(a, b)| json!([a, b])).collect();
    let slow: Vec<Value> = eff
        .slow
        .iter()
        .map(|s| {
            json!({
                "from": s.from,
                "to": s.to,
                "factor": s.factor,
            })
        })
        .collect();
    let inserts: Vec<Value> = eff.inserts.iter().map(insert_to_json).collect();
    json!({
        "cuts": cuts,
        "speed": eff.speed,
        "blur": eff.blur,
        "slow": slow,
        "fade_in": eff.fade_in,
        "fade_out": eff.fade_out,
        "color": {
            "brightness": eff.color.brightness,
            "contrast": eff.color.contrast,
            "saturation": eff.color.saturation,
        },
        "inserts": inserts,
        "smooth": eff.smooth,
        "freezes": eff.freezes.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
        "rewinds": eff.rewinds.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
        "ease_slow": eff.ease_slow,
        "vertical_fill": eff.vertical_fill,
        "intro": eff.intro,
        "outro": eff.outro,
    })
}

fn effects_from_json(v: &Value) -> Effects {
    let default = Effects::default();

    let cuts = v
        .get("cuts")
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|pair| {
                    let pair = pair.as_array()?;
                    let a = pair.first()?.as_f64()?;
                    let b = pair.get(1)?.as_f64()?;
                    Some((a, b))
                })
                .collect()
        })
        .unwrap_or_default();

    let speed = v
        .get("speed")
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .unwrap_or(default.speed);

    let blur = v
        .get("blur")
        .and_then(|v| v.as_u64())
        .map(|v| v as u8)
        .unwrap_or(default.blur);

    let slow = v
        .get("slow")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    let from = s.get("from")?.as_f64()?;
                    let to = s.get("to")?.as_f64()?;
                    let factor = s.get("factor")?.as_f64()? as f32;
                    Some(SlowPart { from, to, factor })
                })
                .collect()
        })
        .unwrap_or_default();

    let fade_in = v
        .get("fade_in")
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .unwrap_or(default.fade_in);

    let fade_out = v
        .get("fade_out")
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .unwrap_or(default.fade_out);

    let color_obj = v.get("color");
    let color = ColorAdjust {
        brightness: color_obj
            .and_then(|c| c.get("brightness"))
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
            .unwrap_or(ColorAdjust::default().brightness),
        contrast: color_obj
            .and_then(|c| c.get("contrast"))
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
            .unwrap_or(ColorAdjust::default().contrast),
        saturation: color_obj
            .and_then(|c| c.get("saturation"))
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
            .unwrap_or(ColorAdjust::default().saturation),
    };

    let inserts = v
        .get("inserts")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(insert_from_json).collect())
        .unwrap_or_default();

    let smooth = v
        .get("smooth")
        .and_then(|v| v.as_bool())
        .unwrap_or(default.smooth);

    let pairs = |key: &str| -> Vec<(f64, f64)> {
        v.get(key)
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|p| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?))).collect())
            .unwrap_or_default()
    };
    let flag = |key: &str| v.get(key).and_then(|v| v.as_bool()).unwrap_or(false);

    Effects {
        cuts,
        speed,
        blur,
        slow,
        fade_in,
        fade_out,
        color,
        inserts,
        smooth,
        freezes: pairs("freezes"),
        rewinds: pairs("rewinds"),
        ease_slow: flag("ease_slow"),
        vertical_fill: flag("vertical_fill"),
        intro: flag("intro"),
        outro: flag("outro"),
    }
}

// ── public API ───────────────────────────────────────────────────────────────

pub fn to_json(e: &SavedEdits) -> Value {
    let overlays: Vec<Value> = e.overlays.iter().map(overlay_to_json).collect();

    let crop = e.crop.map(|c| {
        json!({
            "x": c.x,
            "y": c.y,
            "w": c.w,
            "h": c.h,
        })
    });

    let cover = e.cover.map(|c| json!(c));

    json!({
        "version": 1,
        "trim_start": e.trim_start,
        "trim_end": e.trim_end,
        "effects": effects_to_json(&e.effects),
        "overlays": overlays,
        "crop": crop,
        "crop_aspect": aspect_to_str(&e.crop_aspect),
        "cover": cover,
    })
}

pub fn from_json(v: &Value) -> Option<SavedEdits> {
    let obj = v.as_object()?;

    let trim_start = obj.get("trim_start")?.as_f64()?;
    let trim_end = obj.get("trim_end")?.as_f64()?;

    let effects = obj
        .get("effects")
        .map(effects_from_json)
        .unwrap_or_default();

    let overlays = obj
        .get("overlays")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(overlay_from_json).collect())
        .unwrap_or_default();

    let crop = obj.get("crop").and_then(|c| {
        Some(CropRect {
            x: c.get("x")?.as_f64()? as f32,
            y: c.get("y")?.as_f64()? as f32,
            w: c.get("w")?.as_f64()? as f32,
            h: c.get("h")?.as_f64()? as f32,
        })
    });

    let crop_aspect = obj
        .get("crop_aspect")
        .and_then(|v| v.as_str())
        .map(aspect_from_str)
        .unwrap_or(CropAspect::Free);

    let cover = obj
        .get("cover")
        .and_then(|v| v.as_f64());

    Some(SavedEdits {
        trim_start,
        trim_end,
        effects,
        overlays,
        crop,
        crop_aspect,
        cover,
    })
}

/// Where a clip's edits are kept: `<config_dir>/edits/<file name>.<16-hex hash>.json`
pub fn path_for(config_dir: &Path, clip: &Path) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    clip.to_string_lossy().hash(&mut hasher);
    let hash = hasher.finish();

    let file_name = clip
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "unknown".to_string());

    config_dir
        .join("edits")
        .join(format!("{}.{:016x}.json", file_name, hash))
}

// ── tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_full() {
        let original = SavedEdits {
            trim_start: 1.5,
            trim_end: 42.0,
            effects: Effects {
                cuts: vec![(2.0, 5.0), (10.0, 15.0)],
                speed: 1.5,
                blur: 3,
                slow: vec![SlowPart {
                    from: 5.0,
                    to: 8.0,
                    factor: 0.5,
                }],
                fade_in: 1.0,
                fade_out: 2.0,
                color: ColorAdjust {
                    brightness: 0.1,
                    contrast: -0.2,
                    saturation: 0.3,
                },
                inserts: vec![Insert {
                    at: 20.0,
                    path: PathBuf::from("/media/insert.mp4"),
                    from: 0.0,
                    to: 3.0,
                    has_audio: true,
                    clip_sound: false,
                    volume: 0.8,
                }],
                smooth: true,
                freezes: vec![(3.0, 1.5)],
                rewinds: vec![(6.0, 8.0)],
                ease_slow: true,
                vertical_fill: true,
                intro: true,
                outro: false,
            },
            overlays: vec![
                Overlay {
                    kind: OverlayKind::Text {
                        text: "Hello".to_string(),
                        size: 0.08,
                        color: Color32::from_rgba_premultiplied(255, 0, 0, 255),
                        outline: true,
                    },
                    x: 0.5,
                    y: 0.3,
                    start: 1.0,
                    end: 5.0,
                },
                Overlay {
                    kind: OverlayKind::Image {
                        path: PathBuf::from("/assets/logo.png"),
                        scale: 0.3,
                        opacity: 0.9,
                    },
                    x: 0.1,
                    y: 0.1,
                    start: 2.0,
                    end: 10.0,
                },
                Overlay {
                    kind: OverlayKind::Video {
                        path: PathBuf::from("/assets/clip.mp4"),
                        scale: 0.5,
                        opacity: 1.0,
                        sound: true,
                        volume: 0.7,
                    },
                    x: 0.0,
                    y: 0.0,
                    start: 0.0,
                    end: 4.0,
                },
                Overlay {
                    kind: OverlayKind::Audio {
                        path: PathBuf::from("/assets/sfx.wav"),
                        volume: 0.6,
                        duck: true,
                    },
                    x: 0.0,
                    y: 0.0,
                    start: 3.0,
                    end: 8.0,
                },
                Overlay {
                    kind: OverlayKind::Blur { w: 0.2, h: 0.3 },
                    x: 0.4,
                    y: 0.4,
                    start: 1.0,
                    end: 6.0,
                },
            ],
            crop: Some(CropRect {
                x: 0.1,
                y: 0.05,
                w: 0.8,
                h: 0.9,
            }),
            crop_aspect: CropAspect::Vertical9x16,
            cover: Some(3.5),
        };

        let json = to_json(&original);
        let restored = from_json(&json).expect("round-trip should succeed");
        assert_eq!(original, restored);
    }

    #[test]
    fn minimal_json_gives_defaults() {
        let v = json!({
            "trim_start": 1.0,
            "trim_end": 5.0,
        });
        let edits = from_json(&v).expect("should parse");
        assert_eq!(edits.trim_start, 1.0);
        assert_eq!(edits.trim_end, 5.0);
        assert_eq!(edits.effects, Effects::default());
        assert!(edits.overlays.is_empty());
        assert_eq!(edits.crop, None);
        assert_eq!(edits.crop_aspect, CropAspect::Free);
        assert_eq!(edits.cover, None);
    }

    #[test]
    fn invalid_inputs_return_none() {
        assert!(from_json(&json!("nope")).is_none());
        assert!(from_json(&json!({})).is_none());
    }

    #[test]
    fn unknown_overlay_type_is_dropped() {
        let v = json!({
            "trim_start": 0.0,
            "trim_end": 10.0,
            "overlays": [
                { "type": "weird", "x": 0.0, "y": 0.0, "start": 0.0, "end": 1.0 },
                { "type": "blur", "w": 0.1, "h": 0.2, "x": 0.0, "y": 0.0, "start": 0.0, "end": 1.0 }
            ]
        });
        let edits = from_json(&v).unwrap();
        assert_eq!(edits.overlays.len(), 1);
        assert!(matches!(edits.overlays[0].kind, OverlayKind::Blur { .. }));
    }

    #[test]
    fn path_for_unique_and_suffixed() {
        let dir = Path::new("/config");

        let p1 = path_for(dir, Path::new("/videos/movie.mp4"));
        assert!(p1.to_string_lossy().ends_with(".json"));
        assert!(p1.to_string_lossy().contains("movie.mp4"));
        assert!(p1.to_string_lossy().contains("/config/edits/"));

        let p2 = path_for(dir, Path::new("/other/movie.mp4"));
        assert_ne!(p1, p2, "same file name in different folders should differ");
    }
}
