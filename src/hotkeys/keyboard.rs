//! Raw keyboard shortcuts for Wayland, where X11 grabs and the portal are unreliable,
//! and mouse button shortcuts (middle and side buttons) everywhere.

use super::HotkeyEvent;
use crate::config::Config;
use global_hotkey::hotkey::Code;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const EV_KEY: u16 = 1;
const EVENT_SIZE: usize = 24;

const KEY_ESC: u16 = 1;
const KEY_1: u16 = 2;
const KEY_2: u16 = 3;
const KEY_3: u16 = 4;
const KEY_4: u16 = 5;
const KEY_5: u16 = 6;
const KEY_6: u16 = 7;
const KEY_7: u16 = 8;
const KEY_8: u16 = 9;
const KEY_9: u16 = 10;
const KEY_0: u16 = 11;
const KEY_MINUS: u16 = 12;
const KEY_EQUAL: u16 = 13;
const KEY_BACKSPACE: u16 = 14;
const KEY_TAB: u16 = 15;
const KEY_Q: u16 = 16;
const KEY_W: u16 = 17;
const KEY_E: u16 = 18;
const KEY_R: u16 = 19;
const KEY_T: u16 = 20;
const KEY_Y: u16 = 21;
const KEY_U: u16 = 22;
const KEY_I: u16 = 23;
const KEY_O: u16 = 24;
const KEY_P: u16 = 25;
const KEY_LEFTBRACE: u16 = 26;
const KEY_RIGHTBRACE: u16 = 27;
const KEY_ENTER: u16 = 28;
const KEY_LEFTCTRL: u16 = 29;
const KEY_A: u16 = 30;
const KEY_S: u16 = 31;
const KEY_D: u16 = 32;
const KEY_F: u16 = 33;
const KEY_G: u16 = 34;
const KEY_H: u16 = 35;
const KEY_J: u16 = 36;
const KEY_K: u16 = 37;
const KEY_L: u16 = 38;
const KEY_SEMICOLON: u16 = 39;
const KEY_APOSTROPHE: u16 = 40;
const KEY_GRAVE: u16 = 41;
const KEY_LEFTSHIFT: u16 = 42;
const KEY_BACKSLASH: u16 = 43;
const KEY_Z: u16 = 44;
const KEY_X: u16 = 45;
const KEY_C: u16 = 46;
const KEY_V: u16 = 47;
const KEY_B: u16 = 48;
const KEY_N: u16 = 49;
const KEY_M: u16 = 50;
const KEY_COMMA: u16 = 51;
const KEY_DOT: u16 = 52;
const KEY_SLASH: u16 = 53;
const KEY_RIGHTSHIFT: u16 = 54;
const KEY_LEFTALT: u16 = 56;
const KEY_SPACE: u16 = 57;
const KEY_F1: u16 = 59;
const KEY_F2: u16 = 60;
const KEY_F3: u16 = 61;
const KEY_F4: u16 = 62;
const KEY_F5: u16 = 63;
const KEY_F6: u16 = 64;
const KEY_F7: u16 = 65;
const KEY_F8: u16 = 66;
const KEY_F9: u16 = 67;
const KEY_F10: u16 = 68;
const KEY_F11: u16 = 87;
const KEY_F12: u16 = 88;
const KEY_RIGHTCTRL: u16 = 97;
const KEY_PRINT: u16 = 99;
const KEY_HOME: u16 = 102;
const KEY_UP: u16 = 103;
const KEY_PAGEUP: u16 = 104;
const KEY_LEFT: u16 = 105;
const KEY_RIGHT: u16 = 106;
const KEY_END: u16 = 107;
const KEY_DOWN: u16 = 108;
const KEY_PAGEDOWN: u16 = 109;
const KEY_INSERT: u16 = 110;
const KEY_DELETE: u16 = 111;
const KEY_PAUSE: u16 = 119;
const KEY_LEFTMETA: u16 = 125;
const KEY_RIGHTMETA: u16 = 126;
const KEY_RIGHTALT: u16 = 100;
const KEY_F13: u16 = 183;
const KEY_F14: u16 = 184;
const KEY_F15: u16 = 185;
const KEY_F16: u16 = 186;
const KEY_F17: u16 = 187;
const KEY_F18: u16 = 188;
const KEY_F19: u16 = 189;
const KEY_F20: u16 = 190;
const KEY_SCROLLLOCK: u16 = 70;

const BTN_LEFT: u16 = 272;
/// Middle, side ("back"), extra ("forward"), forward, back: the buttons a shortcut can use.
const MOUSE_BUTTONS: std::ops::RangeInclusive<u16> = 274..=278;

const MOD_ALT: usize = 0;
const MOD_CTRL: usize = 1;
const MOD_SHIFT: usize = 2;
const MOD_META: usize = 3;

#[derive(Default)]
struct Settings {
    /// Read keyboards (key shortcuts).
    enabled: bool,
    bindings: Vec<(HotkeyEvent, Code, u32)>,
    /// (action, mouse button, modifier bits); mice are read when this isn't empty.
    mouse: Vec<(HotkeyEvent, u16, u32)>,
}

impl Settings {
    fn reads_anything(&self) -> bool {
        self.enabled || !self.mouse.is_empty()
    }
}

/// Modifier keys held on each device, so Ctrl on the keyboard counts for a mouse button.
type HeldMods = Arc<Mutex<HashMap<PathBuf, u32>>>;

#[derive(Default)]
struct Held {
    counts: [u8; 4],
}

impl Held {
    fn update(&mut self, code: u16, pressed: bool) -> bool {
        let Some(slot) = modifier_slot(code) else {
            return false;
        };
        if pressed {
            self.counts[slot] = self.counts[slot].saturating_add(1);
        } else {
            self.counts[slot] = self.counts[slot].saturating_sub(1);
        }
        true
    }

    fn bits(&self) -> u32 {
        let mut bits = 0;
        for (slot, count) in self.counts.iter().enumerate() {
            if *count > 0 {
                bits |= 1 << slot;
            }
        }
        bits
    }
}

fn modifier_slot(code: u16) -> Option<usize> {
    match code {
        KEY_LEFTALT | KEY_RIGHTALT => Some(MOD_ALT),
        KEY_LEFTCTRL | KEY_RIGHTCTRL => Some(MOD_CTRL),
        KEY_LEFTSHIFT | KEY_RIGHTSHIFT => Some(MOD_SHIFT),
        KEY_LEFTMETA | KEY_RIGHTMETA => Some(MOD_META),
        _ => None,
    }
}

fn key_code(code: u16) -> Option<Code> {
    Some(match code {
        KEY_ESC => Code::Escape,
        KEY_1 => Code::Digit1,
        KEY_2 => Code::Digit2,
        KEY_3 => Code::Digit3,
        KEY_4 => Code::Digit4,
        KEY_5 => Code::Digit5,
        KEY_6 => Code::Digit6,
        KEY_7 => Code::Digit7,
        KEY_8 => Code::Digit8,
        KEY_9 => Code::Digit9,
        KEY_0 => Code::Digit0,
        KEY_MINUS => Code::Minus,
        KEY_EQUAL => Code::Equal,
        KEY_BACKSPACE => Code::Backspace,
        KEY_TAB => Code::Tab,
        KEY_Q => Code::KeyQ,
        KEY_W => Code::KeyW,
        KEY_E => Code::KeyE,
        KEY_R => Code::KeyR,
        KEY_T => Code::KeyT,
        KEY_Y => Code::KeyY,
        KEY_U => Code::KeyU,
        KEY_I => Code::KeyI,
        KEY_O => Code::KeyO,
        KEY_P => Code::KeyP,
        KEY_LEFTBRACE => Code::BracketLeft,
        KEY_RIGHTBRACE => Code::BracketRight,
        KEY_ENTER => Code::Enter,
        KEY_A => Code::KeyA,
        KEY_S => Code::KeyS,
        KEY_D => Code::KeyD,
        KEY_F => Code::KeyF,
        KEY_G => Code::KeyG,
        KEY_H => Code::KeyH,
        KEY_J => Code::KeyJ,
        KEY_K => Code::KeyK,
        KEY_L => Code::KeyL,
        KEY_SEMICOLON => Code::Semicolon,
        KEY_APOSTROPHE => Code::Quote,
        KEY_GRAVE => Code::Backquote,
        KEY_BACKSLASH => Code::Backslash,
        KEY_Z => Code::KeyZ,
        KEY_X => Code::KeyX,
        KEY_C => Code::KeyC,
        KEY_V => Code::KeyV,
        KEY_B => Code::KeyB,
        KEY_N => Code::KeyN,
        KEY_M => Code::KeyM,
        KEY_COMMA => Code::Comma,
        KEY_DOT => Code::Period,
        KEY_SLASH => Code::Slash,
        KEY_SPACE => Code::Space,
        KEY_F1 => Code::F1,
        KEY_F2 => Code::F2,
        KEY_F3 => Code::F3,
        KEY_F4 => Code::F4,
        KEY_F5 => Code::F5,
        KEY_F6 => Code::F6,
        KEY_F7 => Code::F7,
        KEY_F8 => Code::F8,
        KEY_F9 => Code::F9,
        KEY_F10 => Code::F10,
        KEY_F11 => Code::F11,
        KEY_F12 => Code::F12,
        KEY_F13 => Code::F13,
        KEY_F14 => Code::F14,
        KEY_F15 => Code::F15,
        KEY_F16 => Code::F16,
        KEY_F17 => Code::F17,
        KEY_F18 => Code::F18,
        KEY_F19 => Code::F19,
        KEY_F20 => Code::F20,
        KEY_PRINT => Code::PrintScreen,
        KEY_SCROLLLOCK => Code::ScrollLock,
        KEY_PAUSE => Code::Pause,
        KEY_HOME => Code::Home,
        KEY_UP => Code::ArrowUp,
        KEY_PAGEUP => Code::PageUp,
        KEY_LEFT => Code::ArrowLeft,
        KEY_RIGHT => Code::ArrowRight,
        KEY_END => Code::End,
        KEY_DOWN => Code::ArrowDown,
        KEY_PAGEDOWN => Code::PageDown,
        KEY_INSERT => Code::Insert,
        KEY_DELETE => Code::Delete,
        _ => return None,
    })
}

fn has_bit(words: &str, bit: usize) -> bool {
    let words: Vec<&str> = words.split_whitespace().collect();
    let (index, offset) = (bit / 64, bit % 64);
    words
        .len()
        .checked_sub(index + 1)
        .and_then(|i| u64::from_str_radix(words[i], 16).ok())
        .map(|w| w >> offset & 1 == 1)
        .unwrap_or(false)
}

/// Keyboards, and mice when `mice` is set.
fn find_devices(devices: &str, mice: bool) -> Vec<PathBuf> {
    devices
        .split("\n\n")
        .filter(|block| {
            let bits = block.lines().find_map(|l| l.strip_prefix("B: KEY=")).unwrap_or("");
            has_bit(bits, KEY_A as usize) || (mice && has_bit(bits, BTN_LEFT as usize))
        })
        .filter_map(|block| {
            let handlers = block.lines().find_map(|l| l.strip_prefix("H: Handlers="))?;
            let event = handlers
                .split_whitespace()
                .find(|h| h.starts_with("event"))?;
            Some(PathBuf::from("/dev/input").join(event))
        })
        .collect()
}

/// The action bound to a press of `code` (a key or a mouse button) with `mods` held.
fn action_for(settings: &Settings, code: u16, mods: u32) -> Option<HotkeyEvent> {
    if MOUSE_BUTTONS.contains(&code) {
        return settings.mouse.iter().find(|(_, b, m)| *b == code && *m == mods).map(|(e, _, _)| *e);
    }
    if !settings.enabled {
        return None;
    }
    let key = key_code(code)?;
    settings.bindings.iter().find(|(_, bound, m)| *bound == key && *m == mods).map(|(e, _, _)| *e)
}

fn watch(
    path: PathBuf,
    settings: Arc<Mutex<Settings>>,
    tx: Sender<HotkeyEvent>,
    mouse_tx: Sender<HotkeyEvent>,
    watching: Arc<Mutex<HashSet<PathBuf>>>,
    held_mods: HeldMods,
) {
    std::thread::spawn(move || {
        if let Ok(mut file) = File::open(&path) {
            let mut held = Held::default();
            let mut buf = [0u8; EVENT_SIZE];
            while file.read_exact(&mut buf).is_ok() {
                let kind = u16::from_ne_bytes([buf[16], buf[17]]);
                let code = u16::from_ne_bytes([buf[18], buf[19]]);
                let value = i32::from_ne_bytes([buf[20], buf[21], buf[22], buf[23]]);
                if kind != EV_KEY || value == 2 {
                    continue;
                }
                if held.update(code, value == 1) {
                    held_mods.lock().unwrap_or_else(|e| e.into_inner()).insert(path.clone(), held.bits());
                    continue;
                }
                if value != 1 {
                    continue;
                }
                let mods = held_mods.lock().unwrap_or_else(|e| e.into_inner()).values().fold(0, |a, b| a | b);
                let event = action_for(&settings.lock().unwrap_or_else(|e| e.into_inner()), code, mods);
                if let Some(event) = event {
                    let _ = if MOUSE_BUTTONS.contains(&code) { mouse_tx.send(event) } else { tx.send(event) };
                }
            }
        }
        held_mods.lock().unwrap_or_else(|e| e.into_inner()).remove(&path);
        watching
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&path);
    });
}

pub struct KeyboardHotkeys {
    settings: Arc<Mutex<Settings>>,
}

impl KeyboardHotkeys {
    pub fn new(tx: Sender<HotkeyEvent>, mouse_tx: Sender<HotkeyEvent>) -> Self {
        let settings = Arc::new(Mutex::new(Settings::default()));
        let shared = Arc::clone(&settings);
        std::thread::spawn(move || {
            let watching: Arc<Mutex<HashSet<PathBuf>>> = Arc::default();
            let held_mods: HeldMods = Arc::default();
            loop {
                let (enabled, mice) = shared.lock().map(|s| (s.reads_anything(), !s.mouse.is_empty())).unwrap_or((false, false));
                if enabled {
                    let devices =
                        std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
                    for path in find_devices(&devices, mice) {
                        if watching
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(path.clone())
                        {
                            watch(path, Arc::clone(&shared), tx.clone(), mouse_tx.clone(), Arc::clone(&watching), Arc::clone(&held_mods));
                        }
                    }
                }
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        Self { settings }
    }

    pub fn configure(&self, cfg: &Config) {
        // Reading every keyboard is opt-in: the portal covers most desktops.
        let enabled = cfg.keyboard_hotkeys && std::env::var_os("WAYLAND_DISPLAY").is_some() && cfg.hotkey_backend != "x11";
        let mut settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        settings.enabled = enabled;
        settings.bindings = if enabled {
            cfg.press_bindings()
        } else {
            Vec::new()
        };
        settings.mouse = cfg
            .mouse_hotkeys
            .iter()
            .filter(|m| cfg.extra_hotkeys || matches!(m.action, HotkeyEvent::SaveReplay | HotkeyEvent::ToggleRecord))
            .map(|m| (m.action, m.button, m.mods))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICES: &str = "I: Bus=0011 Vendor=0001 Product=0001 Version=ab41\nN: Name=\"AT Translated Set 2 keyboard\"\nH: Handlers=sysrq kbd leds event3 \nB: EV=120013\nB: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe\n\nI: Bus=0003 Vendor=046d Product=c52b Version=0111\nN: Name=\"Logitech USB Receiver Mouse\"\nH: Handlers=mouse0 event4 \nB: EV=17\nB: KEY=ffff0000 0 0 0 0\n";

    #[test]
    fn finds_keyboards_and_mice_only_when_asked() {
        assert_eq!(find_devices(DEVICES, false), vec![PathBuf::from("/dev/input/event3")]);
        assert_eq!(
            find_devices(DEVICES, true),
            vec![PathBuf::from("/dev/input/event3"), PathBuf::from("/dev/input/event4")]
        );
    }

    #[test]
    fn mouse_buttons_need_their_modifiers_and_work_without_key_shortcuts() {
        let settings = Settings {
            enabled: false,
            bindings: vec![(HotkeyEvent::Marker, Code::F9, 0)],
            mouse: vec![(HotkeyEvent::SaveReplay, 275, 0), (HotkeyEvent::Screenshot, 276, 1 << 1)],
        };
        assert_eq!(action_for(&settings, 275, 0), Some(HotkeyEvent::SaveReplay));
        assert_eq!(action_for(&settings, 275, 1 << 2), None);
        assert_eq!(action_for(&settings, 276, 1 << 1), Some(HotkeyEvent::Screenshot));
        assert_eq!(action_for(&settings, BTN_LEFT, 0), None);
        // Keyboards are off, so the F9 binding is ignored.
        assert_eq!(action_for(&settings, KEY_F9, 0), None);
        assert!(settings.reads_anything());
    }

    #[test]
    fn maps_keys_and_modifiers() {
        assert_eq!(key_code(KEY_A), Some(Code::KeyA));
        assert_eq!(key_code(KEY_F10), Some(Code::F10));
        assert_eq!(key_code(KEY_LEFTMETA), None);

        let mut held = Held::default();
        assert!(held.update(KEY_LEFTMETA, true));
        assert!(held.update(KEY_F10, true) == false);
        assert_eq!(held.bits(), 1 << 3);
        held.update(KEY_F10, false);
        assert_eq!(held.bits(), 1 << 3);
        held.update(KEY_LEFTMETA, false);
        assert_eq!(held.bits(), 0);
    }
}
