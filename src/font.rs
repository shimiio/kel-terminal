//! Fonts: finding one among the installed fonts, and turning its letters into
//! coverage maps (how much of each pixel a letter covers, 0 to 255), or an
//! emoji into its colors (see `Font::rasterize_color`).
//!
//! A font is kept as its file's bytes (ab_glyph), and a letter is read from the
//! file only when it's drawn the first time; the renderer's glyph cache keeps the
//! result. Kel used fontdue before, which reads every letter of the file up front:
//! JetBrainsMono Nerd Font has ~12 600 (most of them icons), 4 styles, and Kel
//! took 213 MB (measured, release build; 453 MB once an emoji and a Chinese
//! letter loaded their fallback fonts). The files themselves are 4 × 2.6 MB.
//!
//! Sizes are as fontdue had them, so `font_size` means the same: `size` pixels
//! is the font's em, the square its letters are designed in.
//!
//! Built into the exe (`assets/fonts`, ~3.5 MB): JetBrains Mono in 4 styles, Kel's
//! own font (its UI always, the terminal's unless the config names another), and
//! the Nerd Font icons alone (Symbols Nerd Font Mono), which any font gets.

use ab_glyph::{Font as _, FontVec, GlyphId, PxScale};
use anyhow::Context;
use fontdb::{Family, Query, Style, Weight};

/// One font family in 4 styles. Index = bold + 2 * italic:
/// 0 = regular, 1 = bold, 2 = italic, 3 = bold italic.
pub type Fonts = [Font; 4];

/// One font file (or one font of a `.ttc` file, which holds several), and
/// which one of the file it is.
pub struct Font(FontVec, u32);

/// The built-in font's name: `font` in the config by this name (any case) is
/// it, installed or not.
pub const BUILT_IN: &str = "JetBrains Mono";

/// Its files, in the order of `Fonts`: regular, bold, italic, bold italic.
const BUILT_IN_FILES: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Italic.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-BoldItalic.ttf"),
];

/// The Nerd Font icons ("Mono": each a square of 1 em, ~1.7 of JetBrains Mono's
/// cells; the renderer lets them reach into the next cell, see `glyph`).
const SYMBOLS_FILE: &[u8] = include_bytes!("../assets/fonts/SymbolsNerdFontMono-Regular.ttf");

/// The built-in font, its 4 styles.
pub fn built_in() -> Fonts {
    BUILT_IN_FILES.map(|data| Font::from_bytes(data.to_vec(), 0).expect("the built-in font"))
}

/// The built-in icons.
pub fn symbols() -> Font {
    Font::from_bytes(SYMBOLS_FILE.to_vec(), 0).expect("the built-in icons")
}

/// Where a rasterized letter goes, relative to where it's drawn: the pen on the
/// baseline, the line letters sit on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    /// From the pen to the coverage map's left edge, in pixels.
    pub xmin: i32,
    /// From the baseline up to the map's bottom edge: negative for 'g', 'p'...
    pub ymin: i32,
    /// The coverage map's size.
    pub width: usize,
    pub height: usize,
    /// How far the pen moves after the letter.
    pub advance_width: f32,
}

/// A letter turned into pixels, and where they go.
pub struct Glyph {
    pub metrics: Metrics,
    pub pixels: Pixels,
}

pub enum Pixels {
    /// How much of each pixel the letter covers, 0 to 255, row after row: drawn
    /// in the text's color.
    Coverage(Vec<u8>),
    /// An emoji in its own colors: each pixel `0xAARRGGBB`, `AA` how much of it
    /// the emoji covers (0: none).
    Color(Vec<u32>),
}

impl Glyph {
    /// Nothing to draw: a space.
    fn empty(metrics: Metrics) -> Glyph {
        Glyph {
            metrics,
            pixels: Pixels::Coverage(Vec::new()),
        }
    }
}

/// A line of text at one size, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineMetrics {
    /// From the baseline up to the top of the tallest letters.
    pub ascent: f32,
    /// From the baseline down to the bottom of 'g' (negative).
    pub descent: f32,
    /// Extra space the font asks for between lines.
    pub line_gap: f32,
    /// One line to the next: ascent - descent + line_gap.
    pub new_line_size: f32,
}

impl Font {
    /// `index`: which font of a `.ttc` file (0 for a plain `.ttf`).
    pub fn from_bytes(data: Vec<u8>, index: u32) -> anyhow::Result<Font> {
        let font = FontVec::try_from_vec_and_index(data, index)?;
        Ok(Font(font, index))
    }

    /// Whether the font has a letter for `c` (from its character map alone).
    pub fn has_glyph(&self, c: char) -> bool {
        self.0.glyph_id(c) != GlyphId(0)
    }

    /// How far the pen moves after `c`, at `size`.
    pub fn advance(&self, c: char, size: f32) -> f32 {
        self.0.h_advance_unscaled(self.0.glyph_id(c)) * self.per_unit(size)
    }

    pub fn line_metrics(&self, size: f32) -> LineMetrics {
        let k = self.per_unit(size);
        let ascent = self.0.ascent_unscaled() * k;
        let descent = self.0.descent_unscaled() * k;
        let line_gap = self.0.line_gap_unscaled() * k;
        LineMetrics {
            ascent,
            descent,
            line_gap,
            new_line_size: ascent - descent + line_gap,
        }
    }

    /// `c` at `size` as a coverage map, row after row, and where it goes. A letter
    /// the font lacks: its "missing" box (letter 0). A space: an empty map.
    pub fn rasterize(&self, c: char, size: f32) -> Glyph {
        let id = self.0.glyph_id(c);
        let mut metrics = Metrics {
            advance_width: self.advance(c, size),
            ..Metrics::default()
        };
        let glyph = id.with_scale(self.scale(size));
        let Some(outline) = self.0.outline_glyph(glyph) else {
            return Glyph::empty(metrics); // nothing to draw: a space
        };
        // The map's corners in whole pixels, y going down from the baseline:
        // e.g. 'g' at 18: min.y = -10 (above the baseline), max.y = 4 (below it).
        let bounds = outline.px_bounds();
        metrics.xmin = bounds.min.x as i32;
        metrics.ymin = -(bounds.max.y as i32);
        metrics.width = bounds.width() as usize;
        metrics.height = bounds.height() as usize;
        let mut coverage = vec![0; metrics.width * metrics.height];
        outline.draw(|x, y, cover| {
            // Overlapping outlines can add up past 1.0: still a full pixel.
            coverage[y as usize * metrics.width + x as usize] = (cover.min(1.0) * 255.0) as u8;
        });
        Glyph {
            metrics,
            pixels: Pixels::Coverage(coverage),
        }
    }

    /// `c` at `size` in its own colors, if the font has them: an emoji. `None`
    /// for a letter without: `rasterize` draws it. Two ways a font has them:
    /// - Segoe UI Emoji (Windows): layers of outlines, see `layered`;
    /// - Apple Color Emoji (macOS), Noto Color Emoji (Linux): a picture of
    ///   each, see `picture`.
    pub fn rasterize_color(&self, c: char, size: f32) -> Option<Glyph> {
        let face = ttf_parser::Face::parse(self.0.as_slice(), self.1).ok()?;
        let id = face.glyph_index(c)?;
        match color_layers(&face, id.0) {
            Some(layers) => self.layered(c, size, layers),
            None => self.picture(&face, id, c, size),
        }
    }

    /// `c` from its layers, in the font's COLR table, version 0: an emoji is a
    /// stack of the font's outlines (😀: the face, then the eyes, then the
    /// mouth), each in one color of the CPAL table's palette. Each is drawn as
    /// a letter, and laid over those below in its color. Segoe UI Emoji also has
    /// version 1 (the same, with gradients): not read, the flat colors do at a
    /// letter's size.
    fn layered(&self, c: char, size: f32, layers: Vec<(u16, [f32; 4])>) -> Option<Glyph> {
        let scale = self.scale(size);
        let layers: Vec<_> = layers
            .into_iter()
            .filter_map(|(id, color)| {
                let outline = self.0.outline_glyph(GlyphId(id).with_scale(scale))?;
                Some((outline, color))
            })
            .collect();
        // All the layers' pixels: each layer's own bounds, in whole pixels
        // from the same pen.
        let bounds = layers
            .iter()
            .map(|(outline, _)| outline.px_bounds())
            .reduce(|a, b| ab_glyph::Rect {
                min: ab_glyph::point(a.min.x.min(b.min.x), a.min.y.min(b.min.y)),
                max: ab_glyph::point(a.max.x.max(b.max.x), a.max.y.max(b.max.y)),
            })?;
        let (width, height) = (bounds.width() as usize, bounds.height() as usize);
        // Red, green, blue (each already times how much is covered) and how
        // much is covered, 0 to 1: a layer over another is then a sum.
        let mut canvas = vec![[0.0f32; 4]; width * height];
        for (outline, [r, g, b, a]) in &layers {
            let at = outline.px_bounds().min - bounds.min;
            let (dx, dy) = (at.x as usize, at.y as usize);
            outline.draw(|x, y, cover| {
                let Some(pixel) = canvas.get_mut((y as usize + dy) * width + x as usize + dx)
                else {
                    return;
                };
                let a = cover.min(1.0) * a;
                for (channel, value) in pixel.iter_mut().zip([r, g, b, &1.0]) {
                    *channel = value * a + *channel * (1.0 - a);
                }
            });
        }
        let pixels = canvas
            .iter()
            .map(|&[r, g, b, a]| argb(r, g, b, a))
            .collect();
        let metrics = Metrics {
            xmin: bounds.min.x as i32,
            ymin: -(bounds.max.y as i32),
            width,
            height,
            advance_width: self.advance(c, size),
        };
        Some(Glyph {
            metrics,
            pixels: Pixels::Color(pixels),
        })
    }

    /// `c` from the font's picture of it, made `size`'s: a PNG, in a few sizes
    /// (strikes): Apple Color Emoji's sbix table (up to 160 pixels to the em),
    /// Noto Color Emoji's CBDT (109). The one closest above `size` is taken
    /// and made smaller, each pixel the mean of those it covers.
    fn picture(
        &self,
        face: &ttf_parser::Face,
        id: ttf_parser::GlyphId,
        c: char,
        size: f32,
    ) -> Option<Glyph> {
        let image = face.glyph_raster_image(id, size.ceil() as u16)?;
        if !matches!(image.format, ttf_parser::RasterImageFormat::PNG) {
            return None;
        }
        let (w, h, rgba) = decode_png(image.data)?;
        // The picture's pixels to the screen's.
        let k = size / image.pixels_per_em.max(1) as f32;
        let width = ((w as f32 * k).round() as usize).max(1);
        let height = ((h as f32 * k).round() as usize).max(1);
        // Where it goes: its bottom left corner from the pen on the baseline,
        // in the picture's pixels, y going up.
        let metrics = Metrics {
            xmin: (image.x as f32 * k).round() as i32,
            ymin: (image.y as f32 * k).round() as i32,
            width,
            height,
            advance_width: self.advance(c, size),
        };
        Some(Glyph {
            metrics,
            pixels: Pixels::Color(shrink(&rgba, (w, h), (width, height))),
        })
    }

    /// The font's units (its letters are drawn in, e.g. 2048 per em) to pixels.
    fn per_unit(&self, size: f32) -> f32 {
        size / self.0.units_per_em().unwrap_or(1000.0)
    }

    /// ab_glyph's scale for `size`. Its scale is the height from ascent to
    /// descent, not the em: e.g. Consolas' line is 1.17 em, so 18 → 21.08.
    fn scale(&self, size: f32) -> PxScale {
        PxScale::from(self.0.height_unscaled() * self.per_unit(size))
    }
}

/// The color layers of glyph `id`, bottom first: each one's glyph, and its
/// color (red, green, blue, alpha, 0 to 1) from the font's first palette. `None`
/// if it has none (no COLR table, or not this glyph), or a layer is in the
/// text's color (palette entry 0xFFFF, which Segoe UI Emoji doesn't use):
/// `rasterize` draws it in the text's color then.
///
/// The tables, as the OpenType spec has them (numbers big-endian):
/// - COLR: at 2, how many base glyphs; at 4, where their records are; at 8,
///   where the layers' are. A base glyph's record: its id, its first layer,
///   how many (2 bytes each), sorted by id. A layer's: its glyph, its color.
/// - CPAL: at 8, where the colors are; at 12, the first palette's first color.
///   A color: blue, green, red, alpha (a byte each).
fn color_layers(face: &ttf_parser::Face, id: u16) -> Option<Vec<(u16, [f32; 4])>> {
    let table = |tag| face.raw_face().table(ttf_parser::Tag::from_bytes(tag));
    let (colr, cpal) = (table(b"COLR")?, table(b"CPAL")?);
    let (bases, records, layers) = (be16(colr, 2)?, be32(colr, 4)?, be32(colr, 8)?);
    let (colors, first) = (be32(cpal, 8)?, be16(cpal, 12)?);
    // The base glyph, by halves.
    let (mut low, mut high) = (0, bases);
    let record = loop {
        if low >= high {
            return None;
        }
        let middle = (low + high) / 2;
        let at = records + middle * 6;
        match be16(colr, at)?.cmp(&(id as usize)) {
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
            std::cmp::Ordering::Equal => break at,
        }
    };
    let (start, count) = (be16(colr, record + 2)?, be16(colr, record + 4)?);
    (start..start + count)
        .map(|layer| {
            let at = layers + layer * 4;
            let (glyph, entry) = (be16(colr, at)?, be16(colr, at + 2)?);
            if entry == 0xFFFF {
                return None;
            }
            let at = colors + (first + entry) * 4;
            let [b, g, r, a] = cpal.get(at..at + 4)? else {
                return None;
            };
            let color = [*r, *g, *b, *a].map(|v| v as f32 / 255.0);
            Some((glyph as u16, color))
        })
        .collect()
}

/// The 2-byte number at `at` in a font's table.
fn be16(table: &[u8], at: usize) -> Option<usize> {
    let bytes = table.get(at..at + 2)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]) as usize)
}

/// The 4-byte number at `at` in a font's table.
fn be32(table: &[u8], at: usize) -> Option<usize> {
    let bytes = table.get(at..at + 4)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
}

/// A PNG's width, height, and pixels: red, green, blue, alpha, a byte each.
fn decode_png(data: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    // 8 bits a sample, and a palette's colors with their alpha.
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let samples = info.color_type.samples();
    let pixels = buffer.chunks_exact(samples).take(w * h);
    let rgba = match info.color_type {
        png::ColorType::Rgba => buffer[..w * h * 4].to_vec(),
        png::ColorType::Rgb => pixels.flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => pixels.flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => pixels.flat_map(|p| [p[0], p[0], p[0], 255]).collect(),
        png::ColorType::Indexed => return None, // `ALPHA` made it RGBA
    };
    Some((w, h, rgba))
}

/// A picture `from` (width, height; `rgba`, as `decode_png` gives it) made
/// `to`'s size, smaller: each pixel the mean of those of the picture it
/// covers, their colors weighted by their alpha (a clear pixel's color
/// doesn't count). As `rasterize_color`'s pixels, `0xAARRGGBB`.
fn shrink(rgba: &[u8], from: (usize, usize), to: (usize, usize)) -> Vec<u32> {
    let ((w, h), (width, height)) = (from, to);
    // The picture's pixels `i` of `n` on screen covers, on one axis.
    let span = |i: usize, n: usize, of: usize| {
        let start = i * of / n;
        start..((i + 1) * of / n).max(start + 1).min(of)
    };
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0.0f32; 4];
            let mut count = 0.0f32;
            for sy in span(y, height, h) {
                for sx in span(x, width, w) {
                    let p = &rgba[(sy * w + sx) * 4..][..4];
                    let a = p[3] as f32 / 255.0;
                    for (total, value) in sum.iter_mut().zip([p[0], p[1], p[2]]) {
                        *total += value as f32 / 255.0 * a;
                    }
                    sum[3] += a;
                    count += 1.0;
                }
            }
            let [r, g, b, a] = sum.map(|v| v / count.max(1.0));
            pixels.push(argb(r, g, b, a));
        }
    }
    pixels
}

/// A pixel of `rasterize_color`, `0xAARRGGBB`, from its colors times `a` (how
/// much is covered, 0 to 1).
fn argb(r: f32, g: f32, b: f32, a: f32) -> u32 {
    if a <= 0.0 {
        return 0;
    }
    let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u32;
    (byte(a) << 24) | (byte(r / a) << 16) | (byte(g / a) << 8) | byte(b / a)
}

/// Finds the font family `family` (e.g. "Consolas") among the installed fonts and
/// loads its 4 styles. A family without, say, an italic file gets the closest style.
pub fn load_family(family: &str) -> anyhow::Result<Fonts> {
    if family.eq_ignore_ascii_case(BUILT_IN) {
        return Ok(built_in());
    }
    let mut db = fontdb::Database::new();
    // Reads the names of all installed fonts, in C:\Windows\Fonts and the user's
    // own fonts folder. About 20 ms (the first time after a reboot, ~1 s: from disk).
    db.load_system_fonts();

    let load = |weight: Weight, style: Style| -> anyhow::Result<Font> {
        let query = Query {
            families: &[Family::Name(family)],
            weight,
            style,
            ..Default::default()
        };
        let id = db
            .query(&query)
            .with_context(|| format!("font \"{family}\" is not installed"))?;
        // A .ttc file holds several fonts; `index` says which one is ours.
        db.with_face_data(id, |data, index| Font::from_bytes(data.to_vec(), index))
            .with_context(|| format!("can't read font \"{family}\""))?
    };

    // Same order as the index: bold + 2 * italic.
    Ok([
        load(Weight::NORMAL, Style::Normal)?,
        load(Weight::BOLD, Style::Normal)?,
        load(Weight::NORMAL, Style::Italic)?,
        load(Weight::BOLD, Style::Italic)?,
    ])
}

/// The installed fonts a terminal can use, by family name: each letter as wide
/// as the others (the font says so of itself: monospaced) and letters in it at
/// all (Symbols Nerd Font is icons only). Sorted, the built-in one first.
///
/// fontdb finds them where each system keeps them: Windows' Fonts folder and the
/// user's own; macOS' Library/Fonts folders; on Linux the folders fontconfig
/// names (`/usr/share/fonts`, `~/.local/share/fonts`). ~20 ms; after a reboot
/// ~1 s, from the disk.
pub fn monospace_families() -> Vec<String> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut names: Vec<String> = Vec::new();
    for face in db.faces() {
        // One face of each family is enough: its upright one.
        if !face.monospaced || face.style != Style::Normal {
            continue;
        }
        let Some((name, _)) = face.families.first() else {
            continue;
        };
        if names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            continue;
        }
        let has_letters = db.with_face_data(face.id, |data, index| {
            ttf_parser::Face::parse(data, index)
                .is_ok_and(|f| f.glyph_index('a').is_some() && f.glyph_index('M').is_some())
        });
        if has_letters == Some(true) {
            names.push(name.clone());
        }
    }
    names.retain(|name| !name.eq_ignore_ascii_case(BUILT_IN));
    names.sort_by_key(|name| name.to_lowercase());
    names.insert(0, BUILT_IN.to_string());
    names
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Consolas comes with every Windows.
    fn consolas() -> Font {
        let [regular, ..] = load_family("Consolas").unwrap();
        regular
    }

    /// A letter's coverage map.
    fn coverage(glyph: Glyph) -> (Metrics, Vec<u8>) {
        match glyph.pixels {
            Pixels::Coverage(map) => (glyph.metrics, map),
            Pixels::Color(_) => panic!("a letter in colors"),
        }
    }

    /// Segoe UI Emoji comes with every Windows since 7.
    fn segoe_emoji() -> Font {
        let data = std::fs::read(r"C:\Windows\Fonts\seguiemj.ttf").unwrap();
        Font::from_bytes(data, 0).unwrap()
    }

    #[test]
    fn an_emoji_in_its_colors() {
        let font = segoe_emoji();
        let glyph = font.rasterize_color('😀', 32.0).unwrap();
        let Pixels::Color(argb) = &glyph.pixels else {
            panic!("no colors");
        };
        let m = glyph.metrics;
        assert_eq!(argb.len(), m.width * m.height);
        // About an em square, sitting on the baseline (a little below it).
        assert!(
            (28..=36).contains(&m.width) && (28..=36).contains(&m.height),
            "{m:?}"
        );
        assert!(m.ymin <= 0 && m.ymin > -10, "{m:?}");
        // Its middle: the face, warm (#f1a979), all covered. Its corner: nothing.
        let middle = argb[m.height / 2 * m.width + m.width / 2];
        let (a, r, g, b) = (
            middle >> 24,
            middle >> 16 & 0xff,
            middle >> 8 & 0xff,
            middle & 0xff,
        );
        assert!(a == 255 && r > 200 && r > g && g > b, "{middle:08x}");
        assert_eq!(argb[0] >> 24, 0);
        // More than one color: the eyes and the mouth are darker.
        assert!(
            argb.iter()
                .any(|p| p >> 24 == 255 && p & 0xff_ffff < 0x80_8080)
        );
    }

    #[test]
    fn no_colors_for_a_letter() {
        assert!(consolas().rasterize_color('A', 18.0).is_none());
        assert!(segoe_emoji().rasterize_color(' ', 18.0).is_none());
        // The emoji font's plain letters have no colors either: `rasterize` draws them.
        let font = segoe_emoji();
        assert!(font.has_glyph('#') && font.rasterize_color('#', 18.0).is_none());
    }

    #[test]
    fn colors_from_how_much_is_covered() {
        assert_eq!(argb(0.0, 0.0, 0.0, 0.0), 0);
        assert_eq!(argb(1.0, 0.5, 0.0, 1.0), 0xff_ff_80_00);
        // Half covered by pure red: red, half there.
        assert_eq!(argb(0.5, 0.0, 0.0, 0.5), 0x80_ff_00_00);
    }

    /// The numbers fontdue gave (in `renderer::measure_cell`'s comment), so a
    /// config's `font_size` makes the same cells as before.
    #[test]
    fn sizes_as_before() {
        let font = consolas();
        let line = font.line_metrics(18.0);
        let close = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(
            close(font.advance('M', 18.0), 9.90),
            "{}",
            font.advance('M', 18.0)
        );
        assert!(close(line.new_line_size, 21.08), "{line:?}");
        assert!(close(line.ascent, 13.37), "{line:?}");
        assert!(close(line.line_gap / 2.0, 1.54), "{line:?}");
    }

    #[test]
    fn letters_sit_on_the_baseline() {
        let font = consolas();
        let (x, x_map) = coverage(font.rasterize('x', 18.0));
        assert_eq!(x.ymin, 0, "{x:?}"); // from the baseline up
        assert_eq!(x_map.len(), x.width * x.height);
        assert!(x_map.contains(&255));
        let (g, _) = coverage(font.rasterize('g', 18.0));
        assert!(g.ymin < 0, "{g:?}"); // below it
        assert!(g.height > x.height);
    }

    #[test]
    fn the_built_in_font() {
        // By its name, in any case: the files in the exe, not Windows' fonts.
        let [regular, bold, ..] = load_family("jetbrains mono").unwrap();
        assert!(regular.has_glyph('A') && regular.has_glyph('ж'));
        assert!(bold.has_glyph('A'));
        // Icons aren't in it (only powerline's arrows, U+E0A0...); the built-in
        // icons have them, each a square of 1 em: wider than a letter.
        let folder = '\u{F07B}'; // Nerd Font's (Font Awesome's) folder
        assert!(!regular.has_glyph(folder));
        let icons = symbols();
        assert!(icons.has_glyph(folder) && icons.has_glyph('\u{F418}')); // and a git branch
        assert!((icons.advance(folder, 18.0) - 18.0).abs() < 0.5);
        assert!(regular.advance('M', 18.0) < 12.0);
    }

    #[test]
    fn a_space_and_a_missing_letter() {
        let font = consolas();
        let (space, map) = coverage(font.rasterize(' ', 18.0));
        assert!(map.is_empty());
        assert!(space.advance_width > 9.0);
        assert!(font.has_glyph('A'));
        assert!(!font.has_glyph('中'));
        // Missing: the "missing" box, not nothing.
        let (_, missing) = coverage(font.rasterize('中', 18.0));
        assert!(!missing.is_empty());
    }

    #[test]
    fn the_monospace_fonts() {
        // Every Windows has Consolas and Courier New; Arial isn't monospace,
        // Segoe MDL2 Assets is icons only.
        let started = std::time::Instant::now();
        let names = monospace_families();
        eprintln!(
            "{} fonts in {:?}: {names:?}",
            names.len(),
            started.elapsed()
        );
        assert_eq!(names[0], BUILT_IN);
        assert!(names.iter().any(|n| n == "Consolas"));
        assert!(names.iter().any(|n| n == "Courier New"));
        assert!(!names.iter().any(|n| n == "Arial"));
        assert!(!names.iter().any(|n| n.starts_with("Segoe MDL2")));
        let mut sorted = names[1..].to_vec();
        sorted.sort_by_key(|n| n.to_lowercase());
        assert_eq!(sorted, names[1..]);
    }
}

#[cfg(test)]
mod picture_tests {
    use super::*;

    /// A PNG of `w` x `h` pixels, `rgba` a byte each.
    fn png(w: u32, h: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, w, h);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(data)
            .unwrap();
        file
    }

    #[test]
    fn a_picture_read() {
        let rgba = [255, 0, 0, 255, 0, 0, 255, 128];
        let (w, h, pixels) = decode_png(&png(2, 1, png::ColorType::Rgba, &rgba)).unwrap();
        assert_eq!((w, h, pixels.as_slice()), (2, 1, &rgba[..]));
        // Without alpha: all covered.
        let (_, _, pixels) = decode_png(&png(1, 1, png::ColorType::Rgb, &[1, 2, 3])).unwrap();
        assert_eq!(pixels, [1, 2, 3, 255]);
        assert!(decode_png(b"not a picture").is_none());
    }

    #[test]
    fn a_picture_made_smaller() {
        // 4 x 2 to 2 x 1: each pixel the mean of a 2 x 2 square.
        let red = [255, 0, 0, 255];
        let clear = [0, 0, 0, 0];
        let blue = [0, 0, 255, 255];
        let rgba: Vec<u8> = [red, red, blue, clear, red, red, blue, clear].concat();
        let pixels = shrink(&rgba, (4, 2), (2, 1));
        assert_eq!(pixels[0], 0xff_ff_00_00);
        // Half clear: half covered, and still blue (the clear one's black doesn't count).
        assert_eq!(pixels[1], 0x80_00_00_ff);
    }
}
