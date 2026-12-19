//! Global hotkeys. Two backends can run side by side:
//! - `portal`: xdg-desktop-portal GlobalShortcuts, works everywhere on Wayland;
//! - `x11`: classic key grabs, for X11 sessions and as a fallback.
//! Events from both are merged and de-duplicated. A gamepad button combination can
//! save a replay too (`gamepad`).

pub mod reach;
#[cfg(target_os = "linux")]
mod gamepad;
#[cfg(target_os = "linux")]
mod keyboard;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(windows)]
mod windows;
#[cfg(not(windows))]
pub mod windows;
#[cfg(target_os = "linux")]
mod x11;

pub use windows::last_hotkey_error;

#[cfg(target_os = "linux")]
pub use gamepad::connected_names as connected_gamepads;
#[cfg(not(target_os = "linux"))]
pub fn connected_gamepads() -> Vec<String> {
    Vec::new()
}

use crate::config::Config;
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{self, Sender};
#[cfg(target_os = "linux")]
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HotkeyEvent {
    SaveReplay,
    ToggleRecord,
    SaveShort,
    Screenshot,
    Marker,
}

impl HotkeyEvent {
    pub const ALL: [HotkeyEvent; 5] = [
        HotkeyEvent::SaveReplay,
        HotkeyEvent::ToggleRecord,
        HotkeyEvent::SaveShort,
        HotkeyEvent::Screenshot,
        HotkeyEvent::Marker,
    ];

    /// Stable id (portal shortcut id) and the description the desktop shows.
    pub fn portal_info(self) -> (&'static str, &'static str) {
        match self {
            HotkeyEvent::SaveReplay => ("save-replay", "Save instant replay"),
            HotkeyEvent::ToggleRecord => ("toggle-recording", "Start / stop recording"),
            HotkeyEvent::SaveShort => ("save-short", "Save the last seconds"),
            HotkeyEvent::Screenshot => ("screenshot", "Take a screenshot"),
            HotkeyEvent::Marker => ("marker", "Mark this moment"),
        }
    }
}

/// A key with a double-press shortcut: it arrives from the backends as `press`; two
/// presses in a row fire `double`, one press fires `press` itself when `single`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TapRule {
    pub press: HotkeyEvent,
    pub double: HotkeyEvent,
    pub single: bool,
}

/// How long the second press of a double press may take.
pub const DOUBLE_TAP_WINDOW: Duration = Duration::from_millis(350);

/// Where a press came from. The same press from two backends counts once; presses from
/// one backend always count (a double press is two of them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(windows, allow(dead_code))]
enum Source {
    X11,
    Portal,
    Keyboard,
    Window,
    #[cfg_attr(not(windows), allow(dead_code))]
    Windows,
    /// Gamepads and mouse buttons: never part of a double press.
    Button,
}

/// A sender for one backend that tags what it sends with `source`.
fn tagged(merged: &Sender<(HotkeyEvent, Source)>, source: Source) -> Sender<HotkeyEvent> {
    let (tx, rx) = mpsc::channel::<HotkeyEvent>();
    let merged = merged.clone();
    std::thread::spawn(move || {
        while let Ok(ev) = rx.recv() {
            if merged.send((ev, source)).is_err() {
                break;
            }
        }
    });
    tx
}

/// Turns presses into actions: drops the copy a second backend reports of the same
/// press, and tells one press from two on keys with a double-press shortcut.
struct Taps {
    last: Option<(HotkeyEvent, Source, Instant)>,
    /// A first press waiting to see if a second one follows.
    pending: Option<(TapRule, Instant)>,
}

impl Taps {
    /// The actions for a press at `now` (none while it waits for a second one).
    fn press(&mut self, ev: HotkeyEvent, source: Source, now: Instant, rules: &[TapRule]) -> Vec<HotkeyEvent> {
        let copy = self.last.is_some_and(|(e, s, t)| e == ev && s != source && now.duration_since(t) < Duration::from_millis(250));
        if copy {
            return Vec::new();
        }
        let repeat = self.last.is_some_and(|(e, _, t)| e == ev && now.duration_since(t) < Duration::from_millis(400));
        self.last = Some((ev, source, now));
        let rule = (source != Source::Button).then(|| rules.iter().find(|r| r.press == ev)).flatten();
        let mut out = self.flush_other(rule);
        match (rule, self.pending) {
            (Some(rule), Some((p, at))) if p == *rule && now.duration_since(at) <= DOUBLE_TAP_WINDOW => {
                self.pending = None;
                out.push(rule.double);
            }
            (Some(rule), _) => self.pending = Some((*rule, now)),
            // Without a double press a quick repeat is one press seen twice (old rule).
            (None, _) if repeat && source != Source::Button => {}
            (None, _) => out.push(ev),
        }
        out
    }

    /// A waiting press for another key is decided now.
    fn flush_other(&mut self, rule: Option<&TapRule>) -> Vec<HotkeyEvent> {
        match self.pending {
            Some((p, _)) if Some(&p) != rule => {
                self.pending = None;
                if p.single { vec![p.press] } else { Vec::new() }
            }
            _ => Vec::new(),
        }
    }

    /// The single press, once the double-press time has passed without a second one.
    fn tick(&mut self, now: Instant) -> Vec<HotkeyEvent> {
        match self.pending {
            Some((p, at)) if now.duration_since(at) > DOUBLE_TAP_WINDOW => {
                self.pending = None;
                if p.single { vec![p.press] } else { Vec::new() }
            }
            _ => Vec::new(),
        }
    }

    fn wait(&self, now: Instant) -> Option<Duration> {
        self.pending.map(|(_, at)| (at + DOUBLE_TAP_WINDOW + Duration::from_millis(5)).saturating_duration_since(now))
    }
}

pub struct HotkeyManager {
    #[cfg(target_os = "linux")]
    x11: Option<x11::X11Hotkeys>,
    #[cfg(windows)]
    win: windows::WindowsHotkeys,
    #[cfg(target_os = "linux")]
    gamepads: gamepad::Gamepads,
    #[cfg(target_os = "linux")]
    keyboards: keyboard::KeyboardHotkeys,
    /// Shortcuts the Lapse window catches itself.
    window_tx: Sender<HotkeyEvent>,
    #[allow(dead_code)]
    portal_tx: Sender<HotkeyEvent>,
    rules: std::sync::Arc<std::sync::Mutex<Vec<TapRule>>>,
    /// The last portal trigger set, so we only rebind (and re-prompt) when it changes.
    #[cfg(target_os = "linux")]
    portal_triggers: Mutex<Option<Vec<String>>>,
}

impl HotkeyManager {
    pub fn new(tx_hotkey: Sender<HotkeyEvent>) -> Self {
        let (merged_tx, merged_rx) = mpsc::channel::<(HotkeyEvent, Source)>();
        let rules: std::sync::Arc<std::sync::Mutex<Vec<TapRule>>> = Default::default();
        let shared_rules = std::sync::Arc::clone(&rules);

        std::thread::spawn(move || {
            let mut taps = Taps { last: None, pending: None };
            loop {
                let got = match taps.wait(Instant::now()) {
                    Some(wait) => match merged_rx.recv_timeout(wait) {
                        Ok(v) => Some(v),
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    },
                    None => match merged_rx.recv() {
                        Ok(v) => Some(v),
                        Err(_) => break,
                    },
                };
                let now = Instant::now();
                let mut out = taps.tick(now);
                if let Some((ev, source)) = got {
                    let rules = shared_rules.lock().map(|r| r.clone()).unwrap_or_default();
                    out.extend(taps.press(ev, source, now, &rules));
                }
                for ev in out {
                    let _ = tx_hotkey.send(ev);
                }
            }
        });

        Self {
            #[cfg(target_os = "linux")]
            x11: x11::X11Hotkeys::new(tagged(&merged_tx, Source::X11)),
            #[cfg(windows)]
            win: windows::WindowsHotkeys::new(tagged(&merged_tx, Source::Windows)),
            #[cfg(target_os = "linux")]
            gamepads: gamepad::Gamepads::new(tagged(&merged_tx, Source::Button)),
            #[cfg(target_os = "linux")]
            keyboards: keyboard::KeyboardHotkeys::new(tagged(&merged_tx, Source::Keyboard), tagged(&merged_tx, Source::Button)),
            window_tx: tagged(&merged_tx, Source::Window),
            portal_tx: tagged(&merged_tx, Source::Portal),
            rules,
            #[cfg(target_os = "linux")]
            portal_triggers: Mutex::new(None),
        }
    }

    /// A shortcut that came in another way (from the GUI window); a copy of the same
    /// press from a global backend within 400 ms is dropped.
    pub fn inject(&self, event: HotkeyEvent) {
        let _ = self.window_tx.send(event);
    }

    pub fn register_from_config(&self, cfg: &Config) {
        if let Ok(mut rules) = self.rules.lock() {
            *rules = cfg.double_taps();
        }
        #[cfg(target_os = "linux")]
        {
            self.gamepads
                .configure(cfg.gamepad_hotkey, &cfg.gamepad_buttons);
            self.keyboards.configure(cfg);
            let backend = cfg.hotkey_backend.as_str();
            let use_portal = backend != "x11" && std::env::var_os("WAYLAND_DISPLAY").is_some();
            let use_x11 = backend != "portal" || !use_portal;

            match &self.x11 {
                Some(x) if use_x11 => x.register_from_config(cfg),
                Some(x) => x.unregister(),
                None => {}
            }

            if use_portal {
                let shortcuts: Vec<portal::PortalShortcut> = cfg
                    .press_bindings()
                    .into_iter()
                    .map(|(event, code, mods)| {
                        let (id, description) = event.portal_info();
                        portal::PortalShortcut {
                            id,
                            description,
                            trigger: portal::trigger_string(code, mods),
                            event,
                        }
                    })
                    .collect();
                let changed = {
                    let mut last = self
                        .portal_triggers
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    let new = Some(
                        shortcuts
                            .iter()
                            .map(|s| format!("{}={}", s.id, s.trigger))
                            .collect(),
                    );
                    let changed = *last != new;
                    *last = new;
                    changed
                };
                if changed {
                    portal::bind(
                        shortcuts,
                        self.portal_tx.clone(),
                        Arc::new(|err| eprintln!("Lapse: shortcut portal unavailable: {}", err)),
                    );
                }
            }
        }
        #[cfg(windows)]
        {
            self.win.register_from_config(cfg);
        }
    }
}

pub fn portal_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        portal::is_available()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(test)]
mod tap_tests {
    use super::*;
    use HotkeyEvent::*;

    fn ms(base: Instant, n: u64) -> Instant {
        base + Duration::from_millis(n)
    }

    #[test]
    fn one_press_waits_then_fires_two_presses_fire_the_double() {
        // Pause: one press saves the last seconds, two save the whole replay.
        let rules = [TapRule { press: SaveShort, double: SaveReplay, single: true }];
        let t0 = Instant::now();
        let mut taps = Taps { last: None, pending: None };
        assert!(taps.press(SaveShort, Source::Portal, t0, &rules).is_empty());
        assert!(taps.tick(ms(t0, 200)).is_empty());
        assert_eq!(taps.tick(ms(t0, 400)), vec![SaveShort]);

        let t1 = ms(t0, 2000);
        assert!(taps.press(SaveShort, Source::Portal, t1, &rules).is_empty());
        assert_eq!(taps.press(SaveShort, Source::Portal, ms(t1, 180), &rules), vec![SaveReplay]);
        assert!(taps.tick(ms(t1, 800)).is_empty());
    }

    #[test]
    fn a_second_backend_reporting_the_same_presses_changes_nothing() {
        let rules = [TapRule { press: SaveShort, double: SaveReplay, single: true }];
        let t0 = Instant::now();
        let mut taps = Taps { last: None, pending: None };
        assert!(taps.press(SaveShort, Source::Portal, t0, &rules).is_empty());
        assert!(taps.press(SaveShort, Source::Keyboard, ms(t0, 20), &rules).is_empty());
        assert_eq!(taps.press(SaveShort, Source::Portal, ms(t0, 200), &rules), vec![SaveReplay]);
        assert!(taps.press(SaveShort, Source::Keyboard, ms(t0, 215), &rules).is_empty());
        assert!(taps.tick(ms(t0, 900)).is_empty());
    }

    #[test]
    fn double_only_keys_ignore_one_press_and_other_keys_are_instant() {
        let rules = [TapRule { press: SaveReplay, double: SaveReplay, single: false }];
        let t0 = Instant::now();
        let mut taps = Taps { last: None, pending: None };
        assert!(taps.press(SaveReplay, Source::Keyboard, t0, &rules).is_empty());
        assert!(taps.tick(ms(t0, 500)).is_empty());
        // Another shortcut fires at once, and a gamepad save is never held back.
        assert_eq!(taps.press(Screenshot, Source::Keyboard, ms(t0, 600), &rules), vec![Screenshot]);
        assert_eq!(taps.press(SaveReplay, Source::Button, ms(t0, 1600), &rules), vec![SaveReplay]);
    }

    #[test]
    fn config_turns_double_bindings_into_plain_keys_and_rules() {
        use crate::config::{Config, DOUBLE_TAP};
        use global_hotkey::hotkey::Code;
        let mut cfg = Config { extra_hotkeys: true, ..Config::default() };
        cfg.hotkey_short = Code::Pause;
        cfg.hotkey_short_mod = 0;
        cfg.hotkey_replay = Code::Pause;
        cfg.hotkey_replay_mod = DOUBLE_TAP;
        cfg.hotkey_marker = Code::ScrollLock;
        cfg.hotkey_marker_mod = DOUBLE_TAP;
        let press = cfg.press_bindings();
        assert!(press.iter().all(|(_, _, m)| m & DOUBLE_TAP == 0));
        assert_eq!(press.iter().filter(|(_, c, _)| *c == Code::Pause).count(), 1);
        assert!(press.contains(&(SaveShort, Code::Pause, 0)));
        assert!(press.contains(&(Marker, Code::ScrollLock, 0)));
        let rules = cfg.double_taps();
        assert!(rules.contains(&TapRule { press: SaveShort, double: SaveReplay, single: true }));
        assert!(rules.contains(&TapRule { press: Marker, double: Marker, single: false }));
    }
}
