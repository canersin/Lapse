//! Recorder state and a handful of settings for scripts and the Steam Gaming Mode (Decky)
//! plugin, which has no other way to reach Lapse's settings.

use crate::config::Config;
use crate::gui::views::capture_settings_view::{apply_preset, current_preset};
use crate::ipc;

/// The settings the plugin shows, as (key, value) pairs.
fn settings_json(cfg: &Config) -> serde_json::Value {
    serde_json::json!({
        "replay_seconds": cfg.replay_seconds,
        "short_save_seconds": cfg.short_save_seconds,
        "preset": current_preset(cfg),
        "mic": cfg.audio_input != "None" && !cfg.audio_input.is_empty(),
        "desktop_audio": cfg.audio_output != "None" && !cfg.audio_output.is_empty(),
        "save_sound": cfg.save_sound,
        "save_notification": cfg.save_notification,
        "capture_mode": cfg.capture_mode,
        "replay_storage": cfg.replay_storage,
        "cleanup_enabled": cfg.cleanup_enabled,
        "cleanup_max_gb": cfg.cleanup_max_gb,
    })
}

/// `lapse state`: whether the daemon runs, what it records, and the settings above, as JSON.
pub fn state() -> anyhow::Result<bool> {
    let cfg = Config::load()?;
    let running = ipc::daemon_alive();
    let status = if running {
        match ipc::send(ipc::Command::GetStatus) {
            Some(ipc::Response::Status(s)) => Some(s),
            _ => None,
        }
    } else {
        None
    };
    let s = status.unwrap_or_default();
    println!(
        "{}",
        serde_json::json!({
            "running": running,
            "recording": s.recording,
            "mode": s.mode,
            "game": s.game,
            "waiting_for_game": s.waiting_for_game,
            "last_error": s.last_error,
            "settings": settings_json(&cfg),
        })
    );
    Ok(true)
}

fn bool_of(v: &str) -> Result<bool, String> {
    match v {
        "on" | "true" | "1" | "yes" => Ok(true),
        "off" | "false" | "0" | "no" => Ok(false),
        _ => Err(format!("use on or off, not {}", v)),
    }
}

fn number(v: &str, min: u32, max: u32) -> Result<u32, String> {
    let n: u32 = v.parse().map_err(|_| format!("{} is not a number", v))?;
    if !(min..=max).contains(&n) {
        return Err(format!("pick a value from {} to {}", min, max));
    }
    Ok(n)
}

/// Changes one setting in `cfg`. Device choices are kept: "on" for the microphone means
/// the system's default microphone.
fn apply(cfg: &mut Config, key: &str, value: &str) -> Result<(), String> {
    match key {
        "replay_seconds" => cfg.replay_seconds = number(value, 5, 3600)?,
        "short_save_seconds" => cfg.short_save_seconds = number(value, 5, 600)?,
        "preset" => match value {
            "light" | "balanced" | "high" | "ultra" => apply_preset(cfg, value),
            _ => return Err("use light, balanced, high or ultra".into()),
        },
        "mic" => cfg.audio_input = if bool_of(value)? { "default_input".into() } else { "None".into() },
        "desktop_audio" => cfg.audio_output = if bool_of(value)? { "default_output".into() } else { "None".into() },
        "save_sound" => cfg.save_sound = bool_of(value)?,
        "save_notification" => cfg.save_notification = bool_of(value)?,
        "capture_mode" => match value {
            "desktop" | "game" => cfg.capture_mode = value.into(),
            _ => return Err("use desktop or game".into()),
        },
        "replay_storage" => match value {
            "ram" | "disk" => cfg.replay_storage = value.into(),
            _ => return Err("use ram or disk".into()),
        },
        "cleanup_enabled" => cfg.cleanup_enabled = bool_of(value)?,
        "cleanup_max_gb" => cfg.cleanup_max_gb = number(value, 1, 10000)?,
        _ => return Err(format!("unknown setting {}", key)),
    }
    Ok(())
}

/// `lapse set <setting> <value>`: saves it and tells the running recorder.
pub fn set(args: &[String]) -> anyhow::Result<bool> {
    let (Some(key), Some(value)) = (args.first(), args.get(1)) else {
        eprintln!("Usage: lapse set <setting> <value>  (see lapse state for the settings)");
        return Ok(true);
    };
    let mut cfg = Config::load()?;
    let before = settings_json(&cfg);
    // A choice that leaves the microphone unchanged (already on) must keep its device.
    if key == "mic" && bool_of(value) == Ok(true) && before["mic"] == true {
        println!("\x1b[1;32m[OK]\x1b[0m {} = {}", key, value);
        return Ok(true);
    }
    if key == "desktop_audio" && bool_of(value) == Ok(true) && before["desktop_audio"] == true {
        println!("\x1b[1;32m[OK]\x1b[0m {} = {}", key, value);
        return Ok(true);
    }
    if let Err(e) = apply(&mut cfg, key, value) {
        eprintln!("\x1b[1;31m[ERROR]\x1b[0m {}", e);
        return Ok(true);
    }
    cfg.save()?;
    if ipc::daemon_alive() {
        if let Some(ipc::Response::Error(e)) = ipc::send(ipc::Command::ReloadConfig) {
            eprintln!("\x1b[1;31m[ERROR]\x1b[0m Saved, but the recorder couldn't use it: {}", e);
            return Ok(true);
        }
    }
    println!("\x1b[1;32m[OK]\x1b[0m {} = {}", key, value);
    Ok(true)
}

// ---- Keyboard and mouse shortcuts (gamepad buttons are handled by the plugin itself) ----

use crate::config::MouseHotkey;
use crate::hotkeys::HotkeyEvent;
use global_hotkey::hotkey::Code;

const ACTIONS: [(&str, HotkeyEvent); 5] = [
    ("save", HotkeyEvent::SaveReplay),
    ("record", HotkeyEvent::ToggleRecord),
    ("short", HotkeyEvent::SaveShort),
    ("screenshot", HotkeyEvent::Screenshot),
    ("marker", HotkeyEvent::Marker),
];
/// Modifier names, in the bit order the hotkey code uses (Alt = bit 0 ... Super = bit 3).
const MODS: [&str; 4] = ["Alt", "Ctrl", "Shift", "Super"];
/// Mouse buttons a shortcut can use: names as browsers number them, Linux input codes.
const MOUSE: [(&str, u16); 3] = [("Mouse3", 274), ("Mouse4", 275), ("Mouse5", 276)];

#[derive(Debug, PartialEq)]
enum Binding {
    None,
    Key(Code, u32),
    Mouse(u16, u32),
}

/// Reads "Ctrl+Shift+F9", "Alt+KeyR", "Double+Pause" (press twice), "Mouse4" or "none". Key names are the browser's
/// KeyboardEvent.code names, which is what Lapse stores.
fn parse_binding(spec: &str) -> Result<Binding, String> {
    if spec.eq_ignore_ascii_case("none") {
        return Ok(Binding::None);
    }
    let parts: Vec<&str> = spec.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
    let (last, mods) = parts.split_last().ok_or("empty shortcut")?;
    let mut bits = 0;
    for m in mods {
        if m.eq_ignore_ascii_case("double") {
            bits |= crate::config::DOUBLE_TAP;
            continue;
        }
        let m = if m.eq_ignore_ascii_case("meta") || m.eq_ignore_ascii_case("win") { "Super" } else { m };
        let i = MODS.iter().position(|n| n.eq_ignore_ascii_case(m)).ok_or_else(|| format!("unknown modifier {}", m))?;
        bits |= 1 << i;
    }
    if let Some((_, button)) = MOUSE.iter().find(|(n, _)| n.eq_ignore_ascii_case(last)) {
        if bits & crate::config::DOUBLE_TAP != 0 {
            return Err("double press works with keys, not mouse buttons".into());
        }
        return Ok(Binding::Mouse(*button, bits));
    }
    let code: Code = last.parse().map_err(|_| format!("unknown key {}", last))?;
    if matches!(code, Code::Unidentified | Code::ControlLeft | Code::ControlRight | Code::AltLeft | Code::AltRight
        | Code::ShiftLeft | Code::ShiftRight | Code::MetaLeft | Code::MetaRight)
    {
        return Err("pick a key besides Ctrl, Alt, Shift and Super".into());
    }
    // A bare letter, digit or Escape would fire while typing or playing.
    let plain = format!("{:?}", code);
    if bits & !crate::config::DOUBLE_TAP == 0 && (plain.starts_with("Key") || plain.starts_with("Digit") || code == Code::Escape || code == Code::Space || code == Code::Enter) {
        return Err("hold Ctrl, Alt, Shift or Super with that key".into());
    }
    Ok(Binding::Key(code, bits))
}

fn mods_label(bits: u32) -> String {
    MODS.iter().enumerate().filter(|(i, _)| bits & (1 << i) != 0).map(|(_, n)| format!("{} + ", n)).collect()
}

fn mouse_label(button: u16) -> &'static str {
    match button {
        274 => "Middle mouse button",
        275 => "Mouse back button",
        276 => "Mouse forward button",
        _ => "Mouse button",
    }
}

fn hotkeys_json(cfg: &Config) -> serde_json::Value {
    let list: Vec<serde_json::Value> = ACTIONS
        .iter()
        .map(|(id, event)| {
            let (code, mods) = match event {
                HotkeyEvent::SaveReplay => (cfg.hotkey_replay, cfg.hotkey_replay_mod),
                HotkeyEvent::ToggleRecord => (cfg.hotkey_record, cfg.hotkey_record_mod),
                HotkeyEvent::SaveShort => (cfg.hotkey_short, cfg.hotkey_short_mod),
                HotkeyEvent::Screenshot => (cfg.hotkey_screenshot, cfg.hotkey_screenshot_mod),
                HotkeyEvent::Marker => (cfg.hotkey_marker, cfg.hotkey_marker_mod),
            };
            let key = (code != Code::Unidentified).then(|| format!("{}{}", mods_label(mods), crate::gui::views::hotkey_view::format_hotkey(code, mods & crate::config::DOUBLE_TAP)));
            let mouse = cfg.mouse_hotkeys.iter().find(|m| m.action == *event).map(|m| format!("{}{}", mods_label(m.mods), mouse_label(m.button)));
            serde_json::json!({ "action": id, "key": key, "mouse": mouse })
        })
        .collect();
    serde_json::json!({ "shortcuts": list, "keyboard_reading": cfg.keyboard_hotkeys })
}

/// `lapse hotkeys`: keyboard and mouse shortcuts as JSON.
pub fn hotkeys() -> anyhow::Result<bool> {
    println!("{}", hotkeys_json(&Config::load()?));
    Ok(true)
}

/// Binds `spec` to `event`. A key replaces the action's key, a mouse button its mouse
/// button; whatever else used the same input loses it. "none" clears both.
fn bind(cfg: &mut Config, event: HotkeyEvent, binding: Binding) {
    match binding {
        Binding::None => {
            let (code, mods) = cfg.hotkey_mut(event);
            *code = Code::Unidentified;
            *mods = 0;
            cfg.mouse_hotkeys.retain(|m| m.action != event);
        }
        Binding::Key(code, mods) => {
            crate::gui::views::hotkey_view::bind_hotkey(cfg, event, code, mods);
        }
        Binding::Mouse(button, mods) => {
            cfg.mouse_hotkeys.retain(|m| m.action != event && !(m.button == button && m.mods == mods));
            cfg.mouse_hotkeys.push(MouseHotkey { action: event, button, mods });
        }
    }
    if !matches!(event, HotkeyEvent::SaveReplay | HotkeyEvent::ToggleRecord) {
        cfg.extra_hotkeys = true;
    }
}

/// `lapse bind <save|record|short|screenshot|marker> <Ctrl+F9|Mouse4|none>`.
pub fn bind_cmd(args: &[String]) -> anyhow::Result<bool> {
    let (Some(action), Some(spec)) = (args.first(), args.get(1)) else {
        eprintln!("Usage: lapse bind <save|record|short|screenshot|marker> <Ctrl+Shift+F9|Mouse4|none>");
        return Ok(true);
    };
    let Some((_, event)) = ACTIONS.iter().find(|(id, _)| id == action) else {
        eprintln!("\x1b[1;31m[ERROR]\x1b[0m unknown action {}", action);
        return Ok(true);
    };
    let binding = match parse_binding(spec) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("\x1b[1;31m[ERROR]\x1b[0m {}", e);
            return Ok(true);
        }
    };
    let mut cfg = Config::load()?;
    // In Gaming Mode nothing else sees keys while a game runs: read the keyboards.
    #[cfg(target_os = "linux")]
    if matches!(binding, Binding::Key(..)) && crate::recorder::in_gamescope_session() {
        cfg.keyboard_hotkeys = true;
    }
    bind(&mut cfg, *event, binding);
    cfg.save()?;
    if ipc::daemon_alive() {
        if let Some(ipc::Response::Error(e)) = ipc::send(ipc::Command::ReloadConfig) {
            eprintln!("\x1b[1;31m[ERROR]\x1b[0m Saved, but the recorder couldn't use it: {}", e);
            return Ok(true);
        }
    }
    println!("\x1b[1;32m[OK]\x1b[0m {} = {}", action, spec);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_change_and_bad_values_are_refused() {
        let mut cfg = Config::default();
        apply(&mut cfg, "replay_seconds", "120").unwrap();
        apply(&mut cfg, "preset", "light").unwrap();
        apply(&mut cfg, "mic", "off").unwrap();
        apply(&mut cfg, "capture_mode", "game").unwrap();
        let s = settings_json(&cfg);
        assert_eq!(s["replay_seconds"], 120);
        assert_eq!(s["preset"], "light");
        assert_eq!(s["mic"], false);
        assert_eq!(cfg.audio_input, "None");
        apply(&mut cfg, "mic", "on").unwrap();
        assert_eq!(cfg.audio_input, "default_input");
        assert!(apply(&mut cfg, "replay_seconds", "2").is_err());
        assert!(apply(&mut cfg, "preset", "max").is_err());
        assert!(apply(&mut cfg, "save_sound", "maybe").is_err());
        assert!(apply(&mut cfg, "save_path", "/").is_err());
    }

    #[test]
    fn shortcuts_parse_like_the_browser_names_them() {
        assert_eq!(parse_binding("Ctrl+Shift+F9"), Ok(Binding::Key(Code::F9, 0b110)));
        assert_eq!(parse_binding("Meta+KeyR"), Ok(Binding::Key(Code::KeyR, 0b1000)));
        assert_eq!(parse_binding("F10"), Ok(Binding::Key(Code::F10, 0)));
        assert_eq!(parse_binding("Double+Pause"), Ok(Binding::Key(Code::Pause, crate::config::DOUBLE_TAP)));
        assert!(parse_binding("Double+KeyR").is_err());
        assert!(parse_binding("Double+Mouse4").is_err());
        assert_eq!(parse_binding("Mouse4"), Ok(Binding::Mouse(275, 0)));
        assert_eq!(parse_binding("alt+mouse5"), Ok(Binding::Mouse(276, 1)));
        assert_eq!(parse_binding("none"), Ok(Binding::None));
        assert!(parse_binding("KeyA").is_err());
        assert!(parse_binding("Ctrl+ShiftLeft").is_err());
        assert!(parse_binding("Hyper+F9").is_err());
        assert!(parse_binding("Ctrl+Nope").is_err());
        assert!(parse_binding("").is_err());
    }

    #[test]
    fn binding_takes_the_input_from_other_actions() {
        let mut cfg = Config::default();
        bind(&mut cfg, HotkeyEvent::Marker, Binding::Mouse(275, 0));
        bind(&mut cfg, HotkeyEvent::SaveReplay, Binding::Mouse(275, 0));
        assert_eq!(cfg.mouse_hotkeys, vec![MouseHotkey { action: HotkeyEvent::SaveReplay, button: 275, mods: 0 }]);
        bind(&mut cfg, HotkeyEvent::Screenshot, Binding::Key(Code::F9, 2));
        bind(&mut cfg, HotkeyEvent::Marker, Binding::Key(Code::F9, 2));
        assert_eq!(cfg.hotkey_screenshot, Code::Unidentified);
        assert_eq!((cfg.hotkey_marker, cfg.hotkey_marker_mod), (Code::F9, 2));
        bind(&mut cfg, HotkeyEvent::SaveReplay, Binding::None);
        assert!(cfg.mouse_hotkeys.is_empty());
        assert_eq!(cfg.hotkey_replay, Code::Unidentified);
        let json = hotkeys_json(&cfg);
        assert_eq!(json["shortcuts"][4]["key"], "Ctrl + F9");
    }
}
