//! The window opens as it closed: maximized, or with its size, where it was.
//!
//! Kept in `%APPDATA%\kel\window.toml` (Linux, macOS: `~/.config/kel`),
//! written as Kel closes:
//!
//! ```toml
//! maximized = true
//! x = 312         # the window not maximized (what the button brings back):
//! y = 140         # its place on the screen, from the top left,
//! width = 1280    # and its size, in the screen's pixels
//! height = 820
//! ```
//!
//! - Maximized, it opens maximized on the screen it was on; the button brings
//!   back the size it had before.
//! - A place on no screen now (the second monitor is gone) isn't used: the
//!   system places it. The size still is.
//! - No file (the first start), or one that can't be read: 80 x 24 cells, as
//!   before. Nothing here is an error to show.

use crate::config;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Place {
    pub maximized: bool,
    pub x: i32,
    pub y: i32,
    /// 0 x 0: not known yet (it opened maximized, with no file).
    pub width: u32,
    pub height: u32,
}

impl Place {
    /// The size, if it's known.
    pub fn size(&self) -> Option<(u32, u32)> {
        (self.width > 0 && self.height > 0).then_some((self.width, self.height))
    }

    /// The window's top left is on one of `screens` (x, y, width, height), with
    /// room to grab it there: its title bar's first 100 x 20 pixels.
    pub fn on_screen(&self, screens: &[(i32, i32, u32, u32)]) -> bool {
        let (x, y) = (self.x as i64, self.y as i64);
        screens.iter().any(|&(sx, sy, w, h)| {
            let (sx, sy) = (sx as i64, sy as i64);
            x >= sx && y >= sy && x + 100 <= sx + w as i64 && y + 20 <= sy + h as i64
        })
    }
}

/// The place the window closed in, if one was kept.
pub fn load() -> Option<Place> {
    load_from(&file()?)
}

/// Keeps `place` for the next start.
pub fn save(place: &Place) {
    if let Some(file) = file() {
        save_to(&file, place);
    }
}

fn file() -> Option<PathBuf> {
    Some(config::dir().ok()?.join("window.toml"))
}

fn load_from(file: &Path) -> Option<Place> {
    toml::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

fn save_to(file: &Path, place: &Place) {
    let Ok(text) = toml::to_string(place) else {
        return;
    };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_and_found_again() {
        let dir = std::env::temp_dir().join(format!("kel-window-{}", std::process::id()));
        let file = dir.join("window.toml");
        let place = Place {
            maximized: true,
            x: -1200,
            y: 40,
            width: 1280,
            height: 820,
        };
        save_to(&file, &place);
        assert_eq!(load_from(&file), Some(place));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn none_without_a_file_or_with_a_broken_one() {
        let dir = std::env::temp_dir().join(format!("kel-window-broken-{}", std::process::id()));
        let file = dir.join("window.toml");
        assert_eq!(load_from(&file), None);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, "maximized = [").unwrap();
        assert_eq!(load_from(&file), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_line_is_its_default() {
        let place: Place = toml::from_str("maximized = true").unwrap();
        assert!(place.maximized);
        assert_eq!(place.size(), None);
    }

    #[test]
    fn on_screen_only_where_a_screen_is() {
        let screens = [(0, 0, 1920, 1080), (-1280, 0, 1280, 1024)];
        let at = |x, y| Place {
            x,
            y,
            ..Place::default()
        };
        assert!(at(100, 50).on_screen(&screens));
        assert!(at(-1200, 10).on_screen(&screens)); // the left monitor
        assert!(!at(-3000, 10).on_screen(&screens)); // a monitor gone
        assert!(!at(1900, 10).on_screen(&screens)); // no room to grab it
        assert!(!at(100, -500).on_screen(&screens));
    }
}
