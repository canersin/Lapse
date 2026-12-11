//! The "clip saved" sound (the built-in one, or a file the user picked) and the
//! logo easter egg's tape rewind.

use std::path::Path;
use std::time::Duration;

const SAVE_SOUND: &[u8] = include_bytes!("../assets/save.ogg");
const REWIND: &[u8] = include_bytes!("../assets/rewind.ogg");
/// A picked file plays at most this long, so a whole song can't run over the game.
const MAX_LENGTH: Duration = Duration::from_secs(4);

/// Audio files the picker offers (formats rodio can decode).
pub const EXTENSIONS: &[&str] = &["ogg", "wav", "mp3", "flac"];

/// Checks that a file can be played; returns the reason when it can't.
pub fn check(path: &Path) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    rodio::Decoder::try_from(file).map(|_| ()).map_err(|e| e.to_string())
}

/// Plays the save sound in the background: `custom` if set and playable, else the built-in one.
pub fn play_save_sound(custom: &str) {
    let custom = custom.trim().to_string();
    std::thread::spawn(move || {
        let Ok(mut handle) = rodio::DeviceSinkBuilder::open_default_sink() else { return };
        handle.log_on_drop(false);
        let player = rodio::Player::connect_new(&handle.mixer());
        let picked = (!custom.is_empty())
            .then(|| std::fs::File::open(&custom).ok())
            .flatten()
            .and_then(|f| rodio::Decoder::try_from(f).ok());
        match picked {
            Some(decoder) => {
                use rodio::Source;
                player.append(decoder.take_duration(MAX_LENGTH));
            }
            None => match rodio::Decoder::new(std::io::Cursor::new(SAVE_SOUND)) {
                Ok(decoder) => player.append(decoder),
                Err(_) => return,
            },
        }
        player.sleep_until_end();
    });
}

/// Plays the tape rewind of the logo easter egg in the background.
pub fn play_rewind() {
    std::thread::spawn(|| {
        let Ok(mut handle) = rodio::DeviceSinkBuilder::open_default_sink() else { return };
        handle.log_on_drop(false);
        let player = rodio::Player::connect_new(&handle.mixer());
        let Ok(decoder) = rodio::Decoder::new(std::io::Cursor::new(REWIND)) else { return };
        player.append(decoder);
        player.sleep_until_end();
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn built_in_sounds_decode_and_junk_does_not() {
        assert!(super::check(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/save.ogg"))).is_ok());
        assert!(super::check(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/rewind.ogg"))).is_ok());
        assert!(super::check(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))).is_err());
    }
}
