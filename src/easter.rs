/// One extra line for a clip's "Replay Saved" notification, or None.
/// 1337 is "leet" (elite): a clip saved at 13:37 or exactly 1:37 long gets one.
pub fn clip_note(label: Option<&str>, hour: u32, minute: u32, duration_secs: f64) -> Option<&'static str> {
    // Auto clips name an ace "Ace" or "<map>_Ace"; a map name may itself contain "ace".
    if label.is_some_and(|l| l == "Ace" || l.ends_with("_Ace")) {
        return Some("ACE! Everyone needs to see this 🔥");
    }
    if hour == 13 && minute == 37 {
        return Some("Saved at 13:37. Elite clip 😎");
    }
    length_note(duration_secs)
}

/// The 1:37 part of `clip_note`, also shown for clips exported from the trimmer.
pub fn length_note(duration_secs: f64) -> Option<&'static str> {
    (duration_secs.round() == 97.0).then_some("Exactly 1:37 long. Elite clip 😎")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ace_label_note() {
        assert_eq!(clip_note(Some("dust2_Ace"), 10, 15, 30.0), Some("ACE! Everyone needs to see this 🔥"));
        assert_eq!(clip_note(Some("Ace"), 20, 0, 30.0), Some("ACE! Everyone needs to see this 🔥"));
        assert_eq!(clip_note(Some("de_palace_3K"), 12, 0, 30.0), None);
    }

    #[test]
    fn leet_time_note() {
        assert_eq!(clip_note(None, 13, 37, 30.0), Some("Saved at 13:37. Elite clip 😎"));
        assert_eq!(clip_note(Some("dust2_3K"), 13, 37, 30.0), Some("Saved at 13:37. Elite clip 😎"));
    }

    #[test]
    fn ace_wins_over_1337() {
        assert_eq!(clip_note(Some("inferno_Ace"), 13, 37, 97.0), Some("ACE! Everyone needs to see this 🔥"));
    }

    #[test]
    fn regular_clip_has_no_note() {
        assert_eq!(clip_note(None, 13, 36, 30.0), None);
        assert_eq!(clip_note(Some("dust2_3K"), 14, 37, 96.4), None);
    }

    #[test]
    fn leet_length_note() {
        assert_eq!(clip_note(None, 9, 0, 97.2), Some("Exactly 1:37 long. Elite clip 😎"));
        assert_eq!(clip_note(None, 13, 37, 97.0), Some("Saved at 13:37. Elite clip 😎"));
    }
}
