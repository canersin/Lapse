//! The user's card: a name and/or logo shown for a moment before or after a clip.
//! Kept in card.json in the config folder, so every clip uses the same one.

use std::path::PathBuf;

pub const CARD_SECONDS: f64 = 2.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub text: String,
    pub logo: Option<PathBuf>,
}

impl Card {
    fn file() -> Option<PathBuf> {
        crate::config::Config::get_config_dir().ok().map(|d| d.join("card.json"))
    }

    pub fn load() -> Self {
        let Some(v) = Self::file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        else {
            return Self::default();
        };
        Self {
            text: v.get("text").and_then(|t| t.as_str()).unwrap_or_default().to_string(),
            logo: v.get("logo").and_then(|t| t.as_str()).filter(|s| !s.is_empty()).map(PathBuf::from),
        }
    }

    pub fn save(&self) {
        if let Some(f) = Self::file() {
            let v = serde_json::json!({
                "text": self.text,
                "logo": self.logo.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            });
            let _ = std::fs::write(f, serde_json::to_string_pretty(&v).unwrap_or_default());
        }
    }
}
