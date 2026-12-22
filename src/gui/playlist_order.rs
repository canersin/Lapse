//! The order of the game playlists, as the user dragged them in the sidebar. Kept in
//! `playlist_order.json` in the config folder; games not in it keep their usual order
//! after the ones that are.

use std::sync::{Mutex, OnceLock};

fn stored() -> &'static Mutex<Vec<String>> {
    static ORDER: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    ORDER.get_or_init(|| {
        let list = path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
            .unwrap_or_default();
        Mutex::new(list)
    })
}

fn path() -> Option<std::path::PathBuf> {
    crate::config::Config::get_config_dir().ok().map(|d| d.join("playlist_order.json"))
}

/// Puts `games` in the user's order. `name` gives each item's game.
pub fn apply<T>(games: &mut [T], name: impl Fn(&T) -> &str) {
    let order = stored().lock().map(|o| o.clone()).unwrap_or_default();
    sort_by_order(games, &order, name);
}

fn sort_by_order<T>(games: &mut [T], order: &[String], name: impl Fn(&T) -> &str) {
    // A stable sort keeps games that were never dragged in their usual order.
    games.sort_by_key(|g| order.iter().position(|o| o == name(g)).unwrap_or(usize::MAX));
}

/// Remembers a new order (every game in the sidebar, top to bottom).
pub fn set(order: Vec<String>) {
    if let (Some(p), Ok(text)) = (path(), serde_json::to_string_pretty(&order)) {
        let _ = std::fs::create_dir_all(p.parent().unwrap_or(&p));
        let _ = std::fs::write(p, text);
    }
    if let Ok(mut o) = stored().lock() {
        *o = order;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragged_games_come_first_others_keep_their_order() {
        let mut games = vec!["A", "B", "C", "D"];
        sort_by_order(&mut games, &["C".to_string(), "A".to_string()], |g| g);
        assert_eq!(games, vec!["C", "A", "B", "D"]);
    }
}
