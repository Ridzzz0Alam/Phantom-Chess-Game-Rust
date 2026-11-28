//! Save and load games as FEN files (same `saves/<name>.fen` format as the TUI).

use chess_core::{AnyGame, FenError};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Default directory for save files, relative to the working directory.
pub const SAVE_DIR: &str = "saves";

/// Why saving or loading failed.
#[derive(Debug)]
pub enum SaveError {
    /// Empty, too long, or containing characters other than `A-Z a-z 0-9 - _`.
    BadName(String),
    /// The file could not be read or written.
    Io(io::Error),
    /// The file does not contain a valid FEN.
    Fen(FenError),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::BadName(name) => {
                write!(f, "bad save name {name:?} (use letters, digits, - or _)")
            }
            SaveError::Io(e) => write!(f, "file error: {e}"),
            SaveError::Fen(e) => write!(f, "invalid save file: {e}"),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<io::Error> for SaveError {
    fn from(e: io::Error) -> SaveError {
        SaveError::Io(e)
    }
}

impl From<FenError> for SaveError {
    fn from(e: FenError) -> SaveError {
        SaveError::Fen(e)
    }
}

/// `<dir>/<name>.fen`, rejecting names that could escape `dir`.
fn path_for(dir: &Path, name: &str) -> Result<PathBuf, SaveError> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok {
        Ok(dir.join(format!("{name}.fen")))
    } else {
        Err(SaveError::BadName(name.to_string()))
    }
}

/// Writes the game's current position to `<dir>/<name>.fen`, creating `dir` if needed.
pub fn save_to(dir: &Path, name: &str, game: &AnyGame) -> Result<PathBuf, SaveError> {
    let path = path_for(dir, name)?;
    fs::create_dir_all(dir)?;
    fs::write(&path, format!("{}\n", game.to_fen()))?;
    Ok(path)
}

/// Reads `<dir>/<name>.fen` and starts a game from it.
pub fn load_from(dir: &Path, name: &str) -> Result<AnyGame, SaveError> {
    let text = fs::read_to_string(path_for(dir, name)?)?;
    Ok(AnyGame::from_fen(text.trim())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("phantom-gui-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn save_then_load_restores_position() {
        let dir = temp_dir("roundtrip");
        let game = AnyGame::new()
            .play("e2e4".try_into().unwrap())
            .unwrap_or_else(|(_, e)| panic!("{e}"));
        save_to(&dir, "g1", &game).unwrap();
        assert_eq!(load_from(&dir, "g1").unwrap().to_fen(), game.to_fen());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn path_escaping_names_are_rejected() {
        let dir = temp_dir("names");
        for name in ["", "../x", "a/b", "a.b", "spaced name"] {
            assert!(matches!(
                save_to(&dir, name, &AnyGame::new()),
                Err(SaveError::BadName(_))
            ));
        }
    }

    #[test]
    fn loading_garbage_is_a_fen_error() {
        let dir = temp_dir("garbage");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("bad.fen"), "not a fen").unwrap();
        assert!(matches!(load_from(&dir, "bad"), Err(SaveError::Fen(_))));
        assert!(matches!(load_from(&dir, "missing"), Err(SaveError::Io(_))));
        let _ = fs::remove_dir_all(&dir);
    }
}
