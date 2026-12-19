//! The two colors the theme can follow: the desktop's accent color and the main color of
//! the wallpaper. Both are looked up in a background thread every few seconds, so a new
//! wallpaper or accent recolors Lapse without a restart.

use eframe::egui::Color32;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

#[derive(Default, Clone, Copy, PartialEq)]
struct Found {
    accent: Option<Color32>,
    wallpaper: Option<Color32>,
}

static FOUND: OnceLock<Mutex<Found>> = OnceLock::new();
/// A picture the user picked; it wins over the desktop's wallpaper.
static PICKED: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Sets (or with "" clears) the picked picture.
pub fn set_picked(path: &str) {
    let path = (!path.is_empty()).then(|| PathBuf::from(path));
    if let Ok(mut p) = PICKED.lock() {
        if *p != path {
            *p = path;
            // Read it now rather than at the next check.
            if let Ok(mut f) = found().lock() {
                f.wallpaper = p.as_deref().and_then(image_file).and_then(|img| main_color(&img)).or(f.wallpaper);
            }
        }
    }
}

fn found() -> &'static Mutex<Found> {
    FOUND.get_or_init(|| {
        std::thread::Builder::new()
            .name("system-color".into())
            .spawn(watch)
            .ok();
        Mutex::new(Found::default())
    })
}

/// The desktop's accent color, once found (None while looking or where there is none).
pub fn accent() -> Option<Color32> {
    found().lock().ok()?.accent
}

/// The main color of the wallpaper, once found.
pub fn wallpaper() -> Option<Color32> {
    found().lock().ok()?.wallpaper
}

fn watch() {
    // The wallpaper is only decoded again when its file changes.
    let mut seen: Option<(PathBuf, Option<SystemTime>)> = None;
    let mut wall_color = None;
    loop {
        let accent = system_accent();
        let picked = PICKED.lock().ok().and_then(|p| p.clone()).filter(|p| p.is_file());
        if let Some(path) = picked.or_else(wallpaper_path) {
            let stamp = (path.clone(), std::fs::metadata(&path).and_then(|m| m.modified()).ok());
            if seen.as_ref() != Some(&stamp) {
                wall_color = image_file(&path).and_then(|img| main_color(&img));
                seen = Some(stamp);
            }
        } else {
            wall_color = None;
            seen = None;
        }
        if let Ok(mut f) = found().lock() {
            *f = Found { accent, wallpaper: wall_color };
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

// ---------------------------------------------------------------- accent color

#[cfg(target_os = "linux")]
fn system_accent() -> Option<Color32> {
    portal_accent()
        .or_else(kde_accent)
        .or_else(qtct_accent)
        .or_else(gtk_css_accent)
        .or_else(gnome_accent)
}

/// The desktop portal's `accent-color` (KDE, GNOME 47+, and others that implement it).
#[cfg(target_os = "linux")]
fn portal_accent() -> Option<Color32> {
    use zbus::zvariant::{OwnedValue, Value};
    let conn = zbus::blocking::Connection::session().ok()?;
    let reply = conn
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Settings"),
            "ReadOne",
            &("org.freedesktop.appearance", "accent-color"),
        )
        .ok()?;
    let value: OwnedValue = reply.body().deserialize().ok()?;
    // Some portals wrap the (ddd) in one more variant.
    let mut v: Value = value.into();
    while let Value::Value(inner) = v {
        v = *inner;
    }
    let (r, g, b): (f64, f64, f64) = v.try_into().ok()?;
    // Out of range means "no accent set".
    if [r, g, b].iter().any(|c| !(0.0..=1.0).contains(c)) {
        return None;
    }
    Some(Color32::from_rgb((r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8))
}

#[cfg(target_os = "linux")]
fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

/// KDE's own setting, also read by Qt apps there.
#[cfg(target_os = "linux")]
fn kde_accent() -> Option<Color32> {
    let text = std::fs::read_to_string(config_dir()?.join("kdeglobals")).ok()?;
    ini_value(&text, "General", "AccentColor")
        .or_else(|| ini_value(&text, "Colors:Selection", "BackgroundNormal"))
        .and_then(|v| rgb_list(&v))
}

/// qt6ct / qt5ct: the highlight color of the chosen color scheme file.
#[cfg(target_os = "linux")]
fn qtct_accent() -> Option<Color32> {
    ["qt6ct/qt6ct.conf", "qt5ct/qt5ct.conf"].iter().find_map(|conf| {
        let text = std::fs::read_to_string(config_dir()?.join(conf)).ok()?;
        if ini_value(&text, "Appearance", "custom_palette").as_deref() != Some("true") {
            return None;
        }
        let scheme = std::fs::read_to_string(ini_value(&text, "Appearance", "color_scheme_path")?).ok()?;
        // active_colors lists the QPalette roles in order; Highlight is the 13th.
        let colors = ini_value(&scheme, "ColorScheme", "active_colors")?;
        colors.split(',').nth(12).and_then(|c| hex(c.trim()))
    })
}

/// A GTK theme or a ricer's gtk.css: `@define-color accent_bg_color #rrggbb;`.
#[cfg(target_os = "linux")]
fn gtk_css_accent() -> Option<Color32> {
    ["gtk-4.0/gtk.css", "gtk-3.0/gtk.css"].iter().find_map(|f| {
        let text = std::fs::read_to_string(config_dir()?.join(f)).ok()?;
        ["accent_bg_color", "accent_color", "theme_selected_bg_color"].iter().find_map(|name| {
            text.lines().find_map(|line| {
                let rest = line.trim().strip_prefix("@define-color")?.trim();
                let value = rest.strip_prefix(name)?.trim().trim_end_matches(';').trim();
                hex(value)
            })
        })
    })
}

/// GNOME's named accent colors (Settings > Appearance), for portals that don't share it.
#[cfg(target_os = "linux")]
fn gnome_accent() -> Option<Color32> {
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "accent-color"])
        .output()
        .ok()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_string();
    let hex_code = match name.as_str() {
        "blue" => "#3584e4",
        "teal" => "#2190a4",
        "green" => "#3a944a",
        "yellow" => "#c88800",
        "orange" => "#ed5b00",
        "red" => "#e62d42",
        "pink" => "#d56199",
        "purple" => "#9141ac",
        "slate" => "#6f8396",
        _ => return None,
    };
    hex(hex_code)
}

/// Windows: Settings > Personalization > Colors > Accent color.
#[cfg(windows)]
fn system_accent() -> Option<Color32> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let key: Vec<u16> = "Software\\Microsoft\\Windows\\DWM\0".encode_utf16().collect();
    let name: Vec<u16> = "AccentColor\0".encode_utf16().collect();
    let mut value: u32 = 0;
    let mut size = 4u32;
    let ok = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut value as *mut u32 as *mut _, &mut size)
    } == 0;
    // Stored as 0xAABBGGRR.
    ok.then(|| Color32::from_rgb(value as u8, (value >> 8) as u8, (value >> 16) as u8))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn system_accent() -> Option<Color32> {
    None
}

// ---------------------------------------------------------------- wallpaper

#[cfg(target_os = "linux")]
fn wallpaper_path() -> Option<PathBuf> {
    type Source = fn() -> Option<PathBuf>;
    // The running desktop's own setting first: files of a desktop used earlier stay behind.
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_lowercase();
    let own: &[Source] = match () {
        _ if desktop.contains("kde") => &[kde_wallpaper],
        _ if desktop.contains("cinnamon") => &[cinnamon_wallpaper],
        _ if desktop.contains("mate") => &[mate_wallpaper],
        _ if desktop.contains("xfce") => &[xfce_wallpaper],
        _ if desktop.contains("lxqt") => &[lxqt_wallpaper],
        _ if desktop.contains("lxde") => &[lxde_wallpaper],
        _ if desktop.contains("cosmic") => &[cosmic_wallpaper],
        _ if desktop.contains("gnome") || desktop.contains("unity") || desktop.contains("budgie") || desktop.contains("pantheon") => &[gnome_wallpaper],
        _ => &[],
    };
    // Then rice tools: the ones that are running, then saved files.
    let rest: &[Source] = &[
        pywal_wallpaper,
        swww_wallpaper,
        swaybg_wallpaper,
        hyprpaper_wallpaper,
        wpaperd_wallpaper,
        nitrogen_wallpaper,
        feh_wallpaper,
        kde_wallpaper,
        cosmic_wallpaper,
        xfce_wallpaper,
        lxqt_wallpaper,
        cinnamon_wallpaper,
        mate_wallpaper,
        gnome_wallpaper,
    ];
    own.iter().chain(rest).find_map(|source| source().and_then(|p| picture_in(&p)))
}

/// pywal / wallust write the wallpaper they colored the desktop from.
#[cfg(target_os = "linux")]
fn pywal_wallpaper() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(home.join(".cache/wal/colors.json")).ok()?).ok()?;
    Some(PathBuf::from(json.get("wallpaper")?.as_str()?))
}

#[cfg(target_os = "linux")]
fn kde_wallpaper() -> Option<PathBuf> {
    let dir = config_dir()?;
    let text = std::fs::read_to_string(dir.join("plasma-org.kde.plasma.desktop-appletsrc")).ok()?;
    let activities = std::fs::read_to_string(dir.join("kactivitymanagerdrc")).unwrap_or_default();
    let activity = ini_value(&activities, "main", "currentActivity").or_else(|| {
        // One activity and no "current" written: that one.
        let mut in_list = false;
        activities.lines().find_map(|l| {
            let l = l.trim();
            if l.starts_with('[') {
                in_list = l == "[activities]";
                return None;
            }
            in_list.then(|| l.split_once('=').map(|(k, _)| k.to_string())).flatten()
        })
    });
    kde_desktop_image(&text, activity.as_deref()).map(|p| file_url(&p)).filter(|p| p.exists())
}

/// The picture of the main screen's desktop. The file also keeps wallpapers of desktops
/// that are gone (a `[Containments][N][Wallpaper]...` group without `[Containments][N]`)
/// and of other screens and activities, so those are skipped.
#[cfg(target_os = "linux")]
fn kde_desktop_image(text: &str, activity: Option<&str>) -> Option<String> {
    #[derive(Default)]
    struct Desk {
        exists: bool,
        activity: String,
        screen: Option<i32>,
        image: Option<String>,
    }
    let mut desks: std::collections::BTreeMap<String, Desk> = Default::default();
    let mut current: Option<(String, bool)> = None; // (id, in the image's General group)
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("[Containments][") {
            let (id, tail) = rest.split_once(']').unwrap_or((rest, ""));
            let desk = desks.entry(id.to_string()).or_default();
            if tail.is_empty() {
                desk.exists = true;
            }
            current = Some((id.to_string(), tail == "[Wallpaper][org.kde.image][General]"));
            continue;
        }
        if line.starts_with('[') {
            current = None;
            continue;
        }
        let (Some((id, in_image)), Some((k, v))) = (&current, line.split_once('=')) else { continue };
        let desk = desks.entry(id.clone()).or_default();
        match (k.trim(), *in_image) {
            ("Image", true) => desk.image = Some(v.trim().to_string()),
            ("activityId", false) => desk.activity = v.trim().to_string(),
            ("lastScreen", false) => desk.screen = v.trim().parse().ok(),
            _ => {}
        }
    }
    desks
        .into_values()
        .filter(|d| d.exists && d.image.is_some() && d.screen.is_some_and(|s| s >= 0))
        // Panels have no activity; the current activity's desktops first, then the main screen.
        .filter(|d| !d.activity.is_empty())
        .min_by_key(|d| (activity.is_some_and(|a| a != d.activity), d.screen))
        .and_then(|d| d.image)
}

/// swww (renamed awww): `swww query` prints `... image: /path` for each screen.
#[cfg(target_os = "linux")]
fn swww_wallpaper() -> Option<PathBuf> {
    ["awww", "swww"].iter().find_map(|cmd| {
        let out = std::process::Command::new(cmd).arg("query").output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        text.lines().find_map(|l| l.split("image: ").nth(1)).map(|p| PathBuf::from(p.trim()))
    })
}

#[cfg(target_os = "linux")]
fn hyprpaper_wallpaper() -> Option<PathBuf> {
    hyprpaper_image(&std::fs::read_to_string(config_dir()?.join("hypr/hyprpaper.conf")).ok()?).map(|p| expand_home(&p))
}

/// `wallpaper = monitor,/path`, the newer `wallpaper { path = /path }` blocks, or else
/// the first `preload = /path`.
#[cfg(target_os = "linux")]
fn hyprpaper_image(text: &str) -> Option<String> {
    let pairs = || text.lines().filter_map(|l| l.split('#').next()?.split_once('=')).map(|(k, v)| (k.trim(), v.trim()));
    pairs()
        .find_map(|(k, v)| match k {
            "wallpaper" => Some(v.rsplit(',').next().unwrap_or(v).trim()),
            "path" => Some(v),
            _ => None,
        })
        .or_else(|| pairs().find_map(|(k, v)| (k == "preload").then_some(v)))
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

/// wpaperd: `[default]` or a screen's table with `path = "..."` (a file or a folder).
#[cfg(target_os = "linux")]
fn wpaperd_wallpaper() -> Option<PathBuf> {
    ["wpaperd/config.toml", "wpaperd/wallpaper.toml"].iter().find_map(|f| {
        let table: toml::Table = std::fs::read_to_string(config_dir()?.join(f)).ok()?.parse().ok()?;
        let path = |t: &toml::Value| t.get("path")?.as_str().map(expand_home);
        table.get("default").and_then(path).or_else(|| table.values().find_map(path))
    })
}

/// nitrogen (X11 window managers): `file=/path` in the saved settings.
#[cfg(target_os = "linux")]
fn nitrogen_wallpaper() -> Option<PathBuf> {
    let text = std::fs::read_to_string(config_dir()?.join("nitrogen/bg-saved.cfg")).ok()?;
    text.lines().find_map(|l| l.trim().strip_prefix("file=")).map(expand_home)
}

/// feh (i3, bspwm, dwm, Openbox, ...): the last picture in the `~/.fehbg` command.
#[cfg(target_os = "linux")]
fn feh_wallpaper() -> Option<PathBuf> {
    let text = std::fs::read_to_string(PathBuf::from(std::env::var_os("HOME")?).join(".fehbg")).ok()?;
    feh_image(&text).map(|p| expand_home(&p))
}

#[cfg(target_os = "linux")]
fn feh_image(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.trim_start().starts_with("feh ") || l.contains("/feh "))?;
    // feh quotes each file: 'a.png' (a quote inside is written '\'').
    let quoted: Vec<&str> = line.split('\'').collect();
    let last = quoted.iter().enumerate().filter(|(i, _)| i % 2 == 1).map(|(_, s)| *s).last();
    last.map(str::to_string).or_else(|| line.split_whitespace().last().map(str::to_string))
}

#[cfg(target_os = "linux")]
fn gsetting(schema: &str, key: &str) -> Option<String> {
    let out = std::process::Command::new("gsettings").args(["get", schema, key]).output().ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_string();
    (out.status.success() && !v.is_empty()).then_some(v)
}

#[cfg(target_os = "linux")]
fn cinnamon_wallpaper() -> Option<PathBuf> {
    gsetting("org.cinnamon.desktop.background", "picture-uri").map(|v| file_url(&v))
}

#[cfg(target_os = "linux")]
fn mate_wallpaper() -> Option<PathBuf> {
    gsetting("org.mate.background", "picture-filename").map(|v| file_url(&v))
}

#[cfg(target_os = "linux")]
fn lxqt_wallpaper() -> Option<PathBuf> {
    let text = std::fs::read_to_string(config_dir()?.join("pcmanfm-qt/lxqt/settings.conf")).ok()?;
    ini_value(&text, "Desktop", "Wallpaper").map(|v| expand_home(&v))
}

#[cfg(target_os = "linux")]
fn lxde_wallpaper() -> Option<PathBuf> {
    let text = std::fs::read_to_string(config_dir()?.join("pcmanfm/LXDE/desktop-items-0.conf")).ok()?;
    ini_value(&text, "*", "wallpaper").map(|v| expand_home(&v))
}

/// COSMIC: `source: Path("/path")` in the background settings for all screens.
#[cfg(target_os = "linux")]
fn cosmic_wallpaper() -> Option<PathBuf> {
    let text = std::fs::read_to_string(config_dir()?.join("cosmic/com.system76.CosmicBackground/v1/all")).ok()?;
    cosmic_image(&text).map(PathBuf::from)
}

#[cfg(target_os = "linux")]
fn cosmic_image(text: &str) -> Option<String> {
    let rest = text.split("Path(\"").nth(1)?;
    Some(rest.split('"').next()?.to_string())
}

/// swaybg (Sway and other wlroots desktops) is started with `-i <file>`.
#[cfg(target_os = "linux")]
fn swaybg_wallpaper() -> Option<PathBuf> {
    std::fs::read_dir("/proc").ok()?.flatten().find_map(|entry| {
        let cmd = std::fs::read(entry.path().join("cmdline")).ok()?;
        let args: Vec<&[u8]> = cmd.split(|b| *b == 0).collect();
        if !args.first()?.ends_with(b"swaybg") {
            return None;
        }
        let i = args.iter().position(|a| *a == b"-i" || *a == b"--image")?;
        Some(PathBuf::from(String::from_utf8_lossy(args.get(i + 1)?).into_owned()))
    })
}

#[cfg(target_os = "linux")]
fn xfce_wallpaper() -> Option<PathBuf> {
    let list = std::process::Command::new("xfconf-query").args(["-c", "xfce4-desktop", "-l"]).output().ok()?;
    let prop = String::from_utf8_lossy(&list.stdout).lines().find(|l| l.ends_with("/last-image"))?.to_string();
    let out = std::process::Command::new("xfconf-query").args(["-c", "xfce4-desktop", "-p", &prop]).output().ok()?;
    Some(PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
}

#[cfg(target_os = "linux")]
fn gnome_wallpaper() -> Option<PathBuf> {
    let get = |key: &str| gsetting("org.gnome.desktop.background", key).map(|v| file_url(&v)).filter(|p| p.exists());
    let dark = gsetting("org.gnome.desktop.interface", "color-scheme").is_some_and(|v| v.contains("dark"));
    if dark { get("picture-uri-dark").or_else(|| get("picture-uri")) } else { get("picture-uri") }
}

#[cfg(windows)]
fn wallpaper_path() -> Option<PathBuf> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER};
    let mut buf = [0u16; 1024];
    let ok = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, buf.as_mut_ptr() as *mut _, 0) } != 0;
    let len = buf.iter().position(|c| *c == 0).unwrap_or(0);
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    if ok && path.is_file() {
        return Some(path);
    }
    // Slideshows and Spotlight leave the setting empty; Windows keeps a copy here.
    let copy = PathBuf::from(std::env::var_os("APPDATA")?).join("Microsoft\\Windows\\Themes\\TranscodedWallpaper");
    copy.is_file().then_some(copy)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn wallpaper_path() -> Option<PathBuf> {
    None
}

/// `file:///a%20b.png` -> `/a b.png`.
#[cfg(target_os = "linux")]
fn file_url(s: &str) -> PathBuf {
    let s = s.trim().strip_prefix("file://").unwrap_or(s.trim());
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    expand_home(&String::from_utf8_lossy(&out))
}

#[cfg(target_os = "linux")]
fn expand_home(s: &str) -> PathBuf {
    match (s.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(s),
    }
}

/// A wallpaper "package" (KDE) is a folder; use its biggest picture.
#[cfg(target_os = "linux")]
fn picture_in(path: &Path) -> Option<PathBuf> {
    let is_picture = |p: &Path| p.extension().is_some_and(|e| ["png", "jpg", "jpeg", "webp", "bmp"].iter().any(|x| e.eq_ignore_ascii_case(x)));
    if path.is_file() {
        // A GNOME slideshow is an .xml list; its pictures change, so it isn't followed.
        return is_picture(path).then(|| path.to_path_buf());
    }
    let dir = if path.join("contents/images").is_dir() { path.join("contents/images") } else { path.to_path_buf() };
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_picture(p))
        .max_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
}

fn image_file(path: &Path) -> Option<image::RgbImage> {
    let bytes = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    Some(img.thumbnail(96, 96).to_rgb8())
}

/// The color the eye picks out: the hue that covers the most colorful area, averaged.
/// A grey picture gives its average grey (the theme then comes out neutral).
fn main_color(img: &image::RgbImage) -> Option<Color32> {
    use super::custom_color::to_oklch;
    const BINS: usize = 36;
    let mut weight = [0f32; BINS];
    let mut sum = [[0f32; 3]; BINS];
    let mut all = [0f32; 3];
    let mut n = 0f32;
    for p in img.pixels() {
        let [r, g, b] = p.0;
        let (l, c, h) = to_oklch(Color32::from_rgb(r, g, b));
        all.iter_mut().zip([r, g, b]).for_each(|(s, v)| *s += v as f32);
        n += 1.0;
        // Near-black and near-white pixels say little about the picture's color.
        if !(0.2..=0.95).contains(&l) || c < 0.03 {
            continue;
        }
        let bin = ((h / 360.0 * BINS as f32) as usize).min(BINS - 1);
        weight[bin] += c;
        sum[bin].iter_mut().zip([r, g, b]).for_each(|(s, v)| *s += v as f32 * c);
    }
    if n == 0.0 {
        return None;
    }
    // Neighbouring hues count together, so a gradient isn't split in two.
    let best = (0..BINS)
        .max_by(|&a, &b| {
            let w = |i: usize| weight[(i + BINS - 1) % BINS] * 0.5 + weight[i] + weight[(i + 1) % BINS] * 0.5;
            w(a).total_cmp(&w(b))
        })
        .filter(|&i| weight[i] > n * 0.002);
    let [r, g, b] = match best {
        Some(i) => sum[i].map(|s| s / weight[i]),
        None => all.map(|s| s / n),
    };
    Some(Color32::from_rgb(r.round() as u8, g.round() as u8, b.round() as u8))
}

/// `[Group]` `key=value` from an INI-style file.
#[cfg(target_os = "linux")]
fn ini_value(text: &str, group: &str, key: &str) -> Option<String> {
    let mut in_group = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_group = line == format!("[{group}]");
        } else if in_group {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

/// `61,174,233` -> color.
#[cfg(target_os = "linux")]
fn rgb_list(v: &str) -> Option<Color32> {
    let mut it = v.split(',').map(|p| p.trim().parse::<u8>());
    let (r, g, b) = (it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?);
    Some(Color32::from_rgb(r, g, b))
}

/// `#rgb`, `#rrggbb` or Qt's `#aarrggbb`.
#[cfg(target_os = "linux")]
fn hex(v: &str) -> Option<Color32> {
    let h = v.trim().strip_prefix('#')?;
    let h = match h.len() {
        8 => &h[2..],
        6 => h,
        3 => return hex(&format!("#{}", h.chars().flat_map(|c| [c, c]).collect::<String>())),
        _ => return None,
    };
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colorful_part_of_a_picture_wins_over_grey() {
        // Mostly grey with an orange stripe: the theme should be orange.
        let img = image::RgbImage::from_fn(60, 60, |x, _| if x < 12 { image::Rgb([240, 120, 30]) } else { image::Rgb([90, 90, 95]) });
        let c = main_color(&img).unwrap();
        assert!(c.r() > 200 && c.g() > 90 && c.g() < 150 && c.b() < 60, "{c:?}");
    }

    #[test]
    fn a_grey_picture_gives_grey() {
        let img = image::RgbImage::from_pixel(20, 20, image::Rgb([100, 100, 100]));
        assert_eq!(main_color(&img), Some(Color32::from_rgb(100, 100, 100)));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_desktop_color_formats() {
        let kde = "[General]\nColorScheme=Breeze\n[Colors:Selection]\nBackgroundNormal=61,174,233\n";
        assert_eq!(ini_value(kde, "Colors:Selection", "BackgroundNormal").and_then(|v| rgb_list(&v)), Some(Color32::from_rgb(61, 174, 233)));
        assert_eq!(ini_value(kde, "General", "AccentColor"), None);
        assert_eq!(hex("#ff3daee9"), Some(Color32::from_rgb(0x3d, 0xae, 0xe9)));
        assert_eq!(hex("#abc"), Some(Color32::from_rgb(0xaa, 0xbb, 0xcc)));
        assert_eq!(file_url("file:///home/a/My%20Pics/w.png"), PathBuf::from("/home/a/My Pics/w.png"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn kde_takes_the_main_screen_of_the_current_activity() {
        let appletsrc = "[Containments][4][Wallpaper][org.kde.image][General]\nImage=/old.png\n\n\
[Containments][43]\nactivityId=A\nlastScreen=1\n\n[Containments][43][Wallpaper][org.kde.image][General]\nImage=file:///second.png\n\n\
[Containments][44]\nactivityId=A\nlastScreen=0\n\n[Containments][44][Wallpaper][org.kde.image][General]\nImage=file:///main.png\n\n\
[Containments][50]\nactivityId=B\nlastScreen=0\n\n[Containments][50][Wallpaper][org.kde.image][General]\nImage=/other-activity.png\n";
        assert_eq!(kde_desktop_image(appletsrc, Some("A")).as_deref(), Some("file:///main.png"));
        assert_eq!(kde_desktop_image(appletsrc, Some("B")).as_deref(), Some("/other-activity.png"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_wallpaper_settings_of_other_desktops() {
        // hyprpaper, old and new syntax.
        assert_eq!(hyprpaper_image("preload = ~/a.png\nwallpaper = DP-1,~/b.png\n").as_deref(), Some("~/b.png"));
        assert_eq!(hyprpaper_image("wallpaper {\n    monitor =\n    path = ~/c.jpg # mine\n}\n").as_deref(), Some("~/c.jpg"));
        assert_eq!(hyprpaper_image("preload = /d.png\n").as_deref(), Some("/d.png"));
        // feh's ~/.fehbg.
        assert_eq!(feh_image("#!/bin/sh\nfeh --no-fehbg --bg-fill '/home/a/w p.jpg' \n").as_deref(), Some("/home/a/w p.jpg"));
        assert_eq!(feh_image("feh --bg-scale '/a.png' '/b.png'\n").as_deref(), Some("/b.png"));
        // COSMIC.
        assert_eq!(cosmic_image("(\n    output: \"all\",\n    source: Path(\"/usr/share/backgrounds/x.jpg\"),\n)").as_deref(), Some("/usr/share/backgrounds/x.jpg"));
        // LXDE's [*] group and LXQt's [Desktop].
        assert_eq!(ini_value("[*]\nwallpaper_mode=crop\nwallpaper=/w.png\n", "*", "wallpaper").as_deref(), Some("/w.png"));
        assert_eq!(ini_value("[Desktop]\nWallpaper=/q.png\n", "Desktop", "Wallpaper").as_deref(), Some("/q.png"));
    }

    #[test]
    fn a_picked_picture_sets_the_color_at_once() {
        let dir = std::env::temp_dir().join(format!("lapse-wall-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("red.png");
        image::RgbImage::from_pixel(8, 8, image::Rgb([220, 30, 40])).save(&file).unwrap();
        set_picked(file.to_str().unwrap());
        let c = wallpaper().unwrap();
        assert!(c.r() > 200 && c.g() < 60, "{c:?}");
        set_picked("");
        std::fs::remove_dir_all(dir).ok();
    }

    /// Prints what this desktop gives: `cargo test system_color_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn system_color_live() {
        println!("accent: {:?}", system_accent());
        let path = wallpaper_path();
        println!("wallpaper: {path:?}");
        println!("main color: {:?}", path.and_then(|p| image_file(&p)).and_then(|i| main_color(&i)));
    }
}
