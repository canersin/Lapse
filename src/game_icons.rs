//! Small square icons for the games in the library (sidebar, home, game filter).
//!
//! Most games have one in Discord's public game list (the same list Discord uses to
//! show "Playing ..."); games without one there (Minecraft, Fortnite, Roblox) are
//! looked up in Lutris's database. Icons are downloaded once in the background and kept
//! in `~/.cache/lapse/game-icons`; a game with none is asked about again after a week.
//! Until an icon is there, callers draw their own placeholder.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const RETRY_AFTER: Duration = Duration::from_secs(7 * 24 * 3600);
static FETCHING: AtomicUsize = AtomicUsize::new(0);

/// Whether icons are being downloaded, so the window draws again when they arrive.
pub fn fetching() -> bool {
    FETCHING.load(Ordering::Relaxed) > 0
}

fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))?;
    Some(base.join("lapse").join("game-icons"))
}

/// "Counter-Strike 2" -> "counter-strike-2": the icon's file name.
fn file_stem(game: &str) -> String {
    let mut out = String::new();
    for c in game.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// The game's icon file, when it has been downloaded. The first call for a game starts
/// the download in the background; ask again on a later frame.
pub fn icon_for(game: &str) -> Option<PathBuf> {
    let stem = file_stem(game);
    // "Gameplay": clips that belong to no game.
    if stem.is_empty() || stem == "gameplay" {
        return None;
    }
    let dir = cache_dir()?;
    let icon = dir.join(format!("{stem}.png"));
    if icon.is_file() {
        return Some(icon);
    }
    static ASKED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let asked = ASKED.get_or_init(Default::default);
    if !asked.lock().ok()?.insert(stem.clone()) {
        return None;
    }
    // Looked up lately and nothing found: wait a week before asking again.
    let none = dir.join(format!("{stem}.none"));
    let recent = std::fs::metadata(&none).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() < RETRY_AFTER);
    if recent || cfg!(test) {
        return None;
    }
    let game = game.to_string();
    FETCHING.fetch_add(1, Ordering::Relaxed);
    std::thread::spawn(move || {
        fetch(&game, &dir, &icon, &none);
        FETCHING.fetch_sub(1, Ordering::Relaxed);
    });
    None
}

fn fetch(game: &str, dir: &std::path::Path, icon: &std::path::Path, none: &std::path::Path) {
    let _ = std::fs::create_dir_all(dir);
    let url = crate::discord_rpc::discord_icon(game).or_else(|| crate::discord_rpc::lutris_icon(game));
    let bytes = url.and_then(|u| download(&u));
    match bytes {
        Some(data) => {
            // Written under another name first, so a half-written file is never shown.
            let part = icon.with_extension("part");
            if std::fs::write(&part, &data).is_ok() {
                let _ = std::fs::rename(&part, icon);
            }
            let _ = std::fs::remove_file(none);
        }
        None => {
            let _ = std::fs::write(none, b"");
        }
    }
}

/// A PNG of at most 2 MB, or nothing.
fn download(url: &str) -> Option<Vec<u8>> {
    let data = crate::http::get_bytes(url, 2 * 1024 * 1024, 10).ok()?;
    data.starts_with(b"\x89PNG").then_some(data)
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_file_names() {
        assert_eq!(super::file_stem("Counter-Strike 2"), "counter-strike-2");
        assert_eq!(super::file_stem("  Tom Clancy's Rainbow Six® Siege "), "tom-clancy-s-rainbow-six-siege");
        assert_eq!(super::file_stem("!!"), "");
    }
}
