//! Fallback fonts: for the characters the terminal's font doesn't have. First
//! Kel's built-in icons (Nerd Font's, which nvim plugins use: any font gets
//! them), then fonts that come with the system (emoji, Chinese, Japanese,
//! Korean): each system has its own, see `FAMILIES`.
//!
//! They're big (Segoe UI Emoji 12 MB, Microsoft YaHei 19 MB), so nothing is
//! loaded at start, and each font only when a character first needs it. Which
//! font has the character: its character map, read with ttf-parser without
//! loading the rest (fast).

use crate::font::{self, Font};
use fontdb::{Database, Family, ID, Query};

/// The emoji font: in their colors (see `Font::rasterize_color`). Windows'
/// has layers of outlines; macOS' and Linux's are pictures, no outlines.
#[cfg(windows)]
const EMOJI: &str = "Segoe UI Emoji";
#[cfg(target_os = "macos")]
const EMOJI: &str = "Apple Color Emoji";
#[cfg(not(any(windows, target_os = "macos")))]
const EMOJI: &str = "Noto Color Emoji";

/// Tried in this order: emoji, symbols, Chinese (also Japanese kana), Korean.
/// Those that aren't installed are skipped.
#[cfg(windows)]
const FAMILIES: &[&str] = &[EMOJI, "Segoe UI Symbol", "Microsoft YaHei", "Malgun Gothic"];
#[cfg(target_os = "macos")]
const FAMILIES: &[&str] = &[
    EMOJI,
    "Apple Symbols",
    "PingFang SC",
    "Hiragino Sans GB",
    "Apple SD Gothic Neo",
];
/// Linux: what most distributions install (Noto's CJK has Korean too).
#[cfg(not(any(windows, target_os = "macos")))]
const FAMILIES: &[&str] = &[
    EMOJI,
    "DejaVu Sans",
    "Noto Sans CJK SC",
    "WenQuanYi Zen Hei",
];

/// Each `None` until the first character needs it.
#[derive(Default)]
pub struct Fallbacks {
    /// The built-in icons.
    symbols: Option<Font>,
    installed: Option<Installed>,
}

/// The installed fonts' names, and ours among them, in `FAMILIES` order.
struct Installed {
    db: Database,
    fonts: Vec<Fallback>,
}

struct Fallback {
    id: ID,
    /// The emoji font (`EMOJI`): see `font_for`.
    emoji: bool,
    /// Loaded the first time a character needs it.
    font: Option<Font>,
}

impl Fallbacks {
    /// The first fallback font that has `c`, loaded now if it wasn't yet.
    /// Whether `c` is one of the built-in icons.
    pub fn is_icon(&mut self, c: char) -> bool {
        self.symbols.get_or_insert_with(font::symbols).has_glyph(c)
    }

    pub fn font_for(&mut self, c: char) -> Option<&Font> {
        if self.is_icon(c) {
            return self.symbols.as_ref();
        }
        let Installed { db, fonts } = self.installed.get_or_insert_with(Installed::find);
        // A symbol older than emoji (`✳ ❤ ☀`, below U+1F000) is text first: the
        // emoji font has it too, but drawn for color, and without the color it's
        // e.g. a star in a box. Another font's plain one, if there is one.
        let text = (c as u32) < 0x1F000;
        let i = fonts
            .iter()
            .position(|f| !(text && f.emoji) && has(db, f.id, c))
            .or_else(|| fonts.iter().position(|f| has(db, f.id, c)))?;
        let fallback = &mut fonts[i];
        if fallback.font.is_none() {
            fallback.font = db.with_face_data(fallback.id, load).flatten();
        }
        fallback.font.as_ref()
    }
}

impl Fallbacks {
    /// The emoji font, if it has `c`, loaded now if it wasn't yet: for `c` in
    /// its colors (see `Font::rasterize_color`), whatever font has it too.
    pub fn emoji(&mut self, c: char) -> Option<&Font> {
        let Installed { db, fonts } = self.installed.get_or_insert_with(Installed::find);
        let fallback = fonts.iter_mut().find(|f| f.emoji)?;
        if !has(db, fallback.id, c) {
            return None;
        }
        if fallback.font.is_none() {
            fallback.font = db.with_face_data(fallback.id, load).flatten();
        }
        fallback.font.as_ref()
    }
}

impl Installed {
    /// Looks up which of `FAMILIES` are installed (~20 ms: reads the fonts' names).
    fn find() -> Installed {
        let mut db = Database::new();
        db.load_system_fonts();
        let fonts = FAMILIES
            .iter()
            .filter_map(|family| {
                let query = Query {
                    families: &[Family::Name(family)],
                    ..Default::default()
                };
                db.query(&query).map(|id| Fallback {
                    id,
                    emoji: *family == EMOJI,
                    font: None,
                })
            })
            .collect();
        Installed { db, fonts }
    }
}

/// Whether the font `id` has a glyph for `c`, from its character map alone.
fn has(db: &Database, id: ID, c: char) -> bool {
    db.with_face_data(id, |data, index| {
        ttf_parser::Face::parse(data, index).is_ok_and(|face| face.glyph_index(c).is_some())
    })
    .unwrap_or(false)
}

fn load(data: &[u8], index: u32) -> Option<Font> {
    Font::from_bytes(data.to_vec(), index).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::Pixels;

    /// The system's own emoji font, in colors: Windows' layers (Segoe UI
    /// Emoji), macOS' pictures (Apple Color Emoji, sbix), Linux's (Noto Color
    /// Emoji, CBDT; CI installs it). Each on its own machine in CI.
    #[test]
    fn the_systems_emoji_in_colors() {
        let mut fallbacks = Fallbacks::default();
        let font = fallbacks.emoji('😀').expect("the emoji font, installed");
        let glyph = font.rasterize_color('😀', 32.0).expect("😀 in colors");
        let Pixels::Color(argb) = &glyph.pixels else {
            panic!("no colors");
        };
        let m = glyph.metrics;
        assert_eq!(argb.len(), m.width * m.height);
        // About an em, a little more: 32 pixels at this size.
        assert!(
            (24..=48).contains(&m.width) && (24..=48).contains(&m.height),
            "{m:?}"
        );
        // On the baseline, or a little below it.
        assert!(m.ymin <= 0 && m.ymin > -16, "{m:?}");
        // Its middle: the face, warm and all covered.
        let middle = argb[m.height / 2 * m.width + m.width / 2];
        let (a, r, g, b) = (
            middle >> 24,
            middle >> 16 & 0xff,
            middle >> 8 & 0xff,
            middle & 0xff,
        );
        assert!(a > 240 && r > 200 && r >= g && g > b, "{middle:08x}");
        // Not the text's font: a letter isn't an emoji.
        assert!(
            fallbacks
                .emoji('a')
                .is_none_or(|font| font.rasterize_color('a', 32.0).is_none())
        );
    }
}
