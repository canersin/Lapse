use std::sync::OnceLock;

/// Returns `true` if global keyboard shortcuts cannot reach an app on this desktop.
///
/// X11 sessions always return `false`. Known Wayland compositors that don't
/// deliver portal global shortcuts return `true` without calling
/// `portal_available`. Known KDE/GNOME-style desktops return `false` without
/// calling it. Otherwise delegates to the `portal_available` closure.
pub fn lacks_global_shortcuts(
    desktop: &str,
    wayland: bool,
    portal_available: impl FnOnce() -> bool,
) -> bool {
    if !wayland {
        return false;
    }

    const NO_PORTAL: &[&str] = &[
        "sway", "hyprland", "niri", "river", "labwc", "wayfire", "qtile", "dwl", "wlroots",
        "cosmic", "gamescope",
    ];
    const HAS_PORTAL: &[&str] = &["kde", "gnome", "ubuntu", "budgie", "pantheon"];

    for item in desktop.split(':') {
        let lower = item.trim().to_lowercase();
        if NO_PORTAL.contains(&lower.as_str()) {
            return true;
        }
        if HAS_PORTAL.contains(&lower.as_str()) {
            return false;
        }
    }

    !portal_available()
}

/// Parses the content of KDE's `kglobalshortcutsrc` and returns `true` when
/// every action in the `[lapse]` section has its active binding set to "none"
/// or empty (i.e. no global shortcuts are approved).
///
/// Returns `false` if the section is missing or contains no action lines.
pub fn kde_shortcuts_unapproved(text: &str) -> bool {
    let mut in_lapse = false;
    let mut action_count = 0u32;
    let mut all_unbound = true;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if let Some(section) = trimmed.strip_prefix('[') {
            if let Some(name) = section.strip_suffix(']') {
                in_lapse = name == "lapse";
                continue;
            }
        }
        if !in_lapse {
            continue;
        }
        if let Some((name, value)) = trimmed.split_once('=') {
            if name.trim() == "_k_friendly_name" {
                continue;
            }
            action_count += 1;
            let active = value.split(',').next().unwrap_or("").trim();
            if active != "none" && !active.is_empty() {
                all_unbound = false;
            }
        }
    }

    action_count > 0 && all_unbound
}

/// Reads the KDE global shortcuts config from disk and checks whether every
/// shortcut is unapproved. Returns `false` if the desktop isn't KDE or any
/// error occurs.
pub fn kde_unapproved() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let is_kde = desktop
        .split(':')
        .any(|item| item.trim().eq_ignore_ascii_case("kde"));
    if !is_kde {
        return false;
    }

    let config_home = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|p| std::path::Path::new(p).is_absolute())
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_default();
            format!("{}/.config", home)
        });

    let path = std::path::Path::new(&config_home)
        .join("kglobalshortcutsrc");

    std::fs::read_to_string(path)
        .map(|text| kde_shortcuts_unapproved(&text))
        .unwrap_or(false)
}

static KEYBOARDS_READABLE: OnceLock<bool> = OnceLock::new();

/// Returns `true` if any `/dev/input/event*` device can be opened, meaning
/// keyboard input is accessible to the current user.
///
/// The result is cached after the first call.
pub fn keyboards_readable() -> bool {
    *KEYBOARDS_READABLE.get_or_init(|| {
        let entries = match std::fs::read_dir("/dev/input") {
            Ok(e) => e,
            Err(_) => return false,
        };
        entries
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("event")
            })
            .any(|e| std::fs::File::open(e.path()).is_ok())
    })
}

/// Convenience wrapper around [`lacks_global_shortcuts`] that reads
/// environment variables and delegates to `crate::hotkeys::portal_available`.
pub fn here_lacks_global_shortcuts() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let wayland = std::env::var("WAYLAND_DISPLAY")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    lacks_global_shortcuts(&desktop, wayland, || crate::hotkeys::portal_available())
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── lacks_global_shortcuts ────────────────────────────────────────

    #[test]
    fn x11_returns_false() {
        let r = lacks_global_shortcuts("GNOME", false, || true);
        assert!(!r);
    }

    #[test]
    fn sway_wlroots_returns_true() {
        let r = lacks_global_shortcuts("sway:wlroots", true, || true);
        assert!(r);
    }

    #[test]
    fn hyprland_case_insensitive() {
        let r = lacks_global_shortcuts("Hyprland", true, || true);
        assert!(r);
    }

    #[test]
    fn kde_returns_false_without_calling_closure() {
        let r = lacks_global_shortcuts("KDE", true, || {
            panic!("closure should not be called for KDE");
        });
        assert!(!r);
    }

    #[test]
    fn unknown_desktop_uses_closure_true() {
        let r = lacks_global_shortcuts("xfce", true, || true);
        assert!(!r, "portal available → shortcuts work");
    }

    #[test]
    fn unknown_desktop_uses_closure_false() {
        let r = lacks_global_shortcuts("xfce", true, || false);
        assert!(r, "portal unavailable → shortcuts don't work");
    }

    // ── kde_shortcuts_unapproved ──────────────────────────────────────

    #[test]
    fn all_none_returns_true() {
        let ini = "\
[lapse]
open=none,Meta+L,Open Lapse
close=none,Ctrl+Q,Close Lapse
_k_friendly_name=Lapse
";
        assert!(kde_shortcuts_unapproved(ini));
    }

    #[test]
    fn one_active_shortcut_returns_false() {
        let ini = "\
[lapse]
open=F10,,Open Lapse
close=none,Ctrl+Q,Close Lapse
";
        assert!(!kde_shortcuts_unapproved(ini));
    }

    #[test]
    fn friendly_name_line_is_ignored() {
        let ini = "\
[lapse]
open=none,,Open Lapse
_k_friendly_name=Lapse
";
        // Only the "open" action counts; it's none → true
        assert!(kde_shortcuts_unapproved(ini));
    }

    #[test]
    fn missing_section_returns_false() {
        let ini = "\
[other]
x=F10,F10,Do Something
";
        assert!(!kde_shortcuts_unapproved(ini));
    }

    #[test]
    fn following_section_doesnt_count() {
        let ini = "\
[lapse]
open=none,,Open

[other]
x=F10,F10,Do
";
        // Only the "open" action in [lapse] counts → all none → true
        assert!(kde_shortcuts_unapproved(ini));
    }

    #[test]
    fn friendly_name_with_commas_counts_as_none() {
        let ini = "\
[lapse]
a=none,Shift+F10,Save, then go
";
        assert!(kde_shortcuts_unapproved(ini));
    }

    #[test]
    fn empty_section_returns_false() {
        let ini = "\
[lapse]
_k_friendly_name=Lapse
";
        assert!(!kde_shortcuts_unapproved(ini));
    }
}
