// Copyright (c) Vitaly Golik (mjojo)

//! Font registry: loading, fallback chain, cache of glyph metrics and rasters.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Font identifier in the registry (matches `GlyphRun::font`).
pub type FontId = u32;

/// Glyph raster: coverage 0..255, `w*h` bytes, row by row from top to bottom.
#[derive(Debug)]
pub struct GlyphBitmap {
    /// Offset of the left edge from the pen along X.
    pub xmin: i32,
    /// Offset of the bottom edge from the baseline upwards (as in fontdue).
    pub ymin: i32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineMetrics {
    pub ascent: f32,
    /// Negative value (downwards from the baseline).
    pub descent: f32,
    pub line_gap: f32,
}

impl LineMetrics {
    pub fn height(&self) -> f32 {
        self.ascent - self.descent + self.line_gap
    }
}

#[derive(Debug)]
pub enum FontError {
    Io(std::io::Error),
    Parse(&'static str),
}

impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FontError::Io(e) => write!(f, "failed to read font: {e}"),
            FontError::Parse(e) => write!(f, "invalid font: {e}"),
        }
    }
}
impl std::error::Error for FontError {}

/// One shaped glyph in logical order, scaled to pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapedGlyph {
    pub id: u16,
    /// Byte offset (as passed by the caller) of the first character of the cluster.
    pub cluster: usize,
    pub advance: f32,
    pub x_offset: f32,
}

/// Raw font bytes plus the cached shaper tables.
struct ShapeFont {
    bytes: Arc<[u8]>,
    data: harfrust::ShaperData,
}

/// A parsed font: rasterizer plus optional shaper.
struct Face {
    font: fontdue::Font,
    shaping: Option<ShapeFont>,
}

impl Face {
    fn parse(data: &[u8]) -> Result<Self, FontError> {
        let font = fontdue::Font::from_bytes(data, fontdue::FontSettings::default()).map_err(FontError::Parse)?;
        let bytes: Arc<[u8]> = Arc::from(data);
        let shaping = harfrust::FontRef::new(&bytes).ok().map(|r| ShapeFont { data: harfrust::ShaperData::new(&r), bytes: bytes.clone() });
        Ok(Face { font, shaping })
    }
}

/// A registry entry. Eager fonts are parsed when added, lazy ones on first use. A lazy file that
/// fails to load behaves as a font without glyphs, so a chain moves on to the next font.
struct Slot {
    face: OnceLock<Option<Face>>,
    path: Option<PathBuf>,
}

#[derive(Default)]
pub struct Fonts {
    slots: Vec<Slot>,
    cache: Mutex<HashMap<(FontId, u16, u32), Arc<GlyphBitmap>>>,
}

impl Fonts {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_bytes(&mut self, data: &[u8]) -> Result<FontId, FontError> {
        let face = Face::parse(data)?;
        self.slots.push(Slot { face: OnceLock::from(Some(face)), path: None });
        Ok((self.slots.len() - 1) as FontId)
    }

    pub fn add_file(&mut self, path: impl AsRef<Path>) -> Result<FontId, FontError> {
        let data = std::fs::read(path).map_err(FontError::Io)?;
        self.add_bytes(&data)
    }

    /// Registers a font file that is read and parsed only when a lookup first reaches it, that is
    /// when a character is missing from every earlier font of a chain. Meant for large fallback
    /// fonts (CJK files are 10-20 MB) that most frames never touch; the first lookup that needs
    /// one pays the load (tens of milliseconds). A missing or invalid file acts as a font
    /// without glyphs. For a font collection (`.ttc`) the first face is used.
    pub fn add_lazy(&mut self, path: impl Into<PathBuf>) -> FontId {
        self.slots.push(Slot { face: OnceLock::new(), path: Some(path.into()) });
        (self.slots.len() - 1) as FontId
    }

    /// Registers every [`system_fallback_paths`] entry with [`add_lazy`](Self::add_lazy) and
    /// returns the ids in order, ready to append to a chain.
    pub fn add_system_fallbacks(&mut self) -> Vec<FontId> {
        system_fallback_paths().into_iter().map(|p| self.add_lazy(p)).collect()
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Whether the font is parsed: always true for eager fonts, true for lazy ones after a
    /// lookup reached them and the file loaded.
    pub fn is_loaded(&self, font: FontId) -> bool {
        self.slots.get(font as usize).is_some_and(|s| matches!(s.face.get(), Some(Some(_))))
    }

    fn face(&self, font: FontId) -> Option<&Face> {
        let slot = self.slots.get(font as usize)?;
        slot.face
            .get_or_init(|| {
                let path = slot.path.as_ref()?;
                std::fs::read(path).ok().and_then(|d| Face::parse(&d).ok())
            })
            .as_ref()
    }

    /// Glyph index for `ch`; `None` if the font does not contain it.
    pub fn glyph_index(&self, font: FontId, ch: char) -> Option<u16> {
        let i = self.face(font)?.font.lookup_glyph_index(ch);
        (i != 0).then_some(i)
    }

    /// First font in the chain that contains `ch`; otherwise the first font (its .notdef).
    pub fn pick(&self, chain: &[FontId], ch: char) -> Option<(FontId, u16)> {
        chain.iter().find_map(|&f| self.glyph_index(f, ch).map(|g| (f, g))).or_else(|| chain.first().map(|&f| (f, 0)))
    }

    /// Shapes `chars` (byte offset, char) with one font: kerning, ligatures, contextual forms.
    /// Glyphs come back in logical order. `None` if the font cannot be shaped.
    pub fn shape(&self, font: FontId, chars: &[(usize, char)], rtl: bool, size_px: f32) -> Option<Vec<ShapedGlyph>> {
        let sf = self.face(font)?.shaping.as_ref()?;
        let font_ref = harfrust::FontRef::new(&sf.bytes).ok()?;
        let shaper = sf.data.shaper(&font_ref).build();
        let mut buf = harfrust::UnicodeBuffer::new();
        for &(byte, ch) in chars {
            buf.add(ch, byte as u32);
        }
        buf.set_direction(if rtl { harfrust::Direction::RightToLeft } else { harfrust::Direction::LeftToRight });
        buf.guess_segment_properties();
        let out = shaper.shape(buf, &[]);
        let scale = size_px / shaper.units_per_em() as f32;
        let mut glyphs: Vec<ShapedGlyph> = out
            .glyph_infos()
            .iter()
            .zip(out.glyph_positions())
            .map(|(i, p)| ShapedGlyph {
                id: i.glyph_id as u16,
                cluster: i.cluster as usize,
                advance: p.x_advance as f32 * scale,
                x_offset: p.x_offset as f32 * scale,
            })
            .collect();
        // RTL output is visual; a stable sort by cluster restores logical order and keeps glyphs of one cluster as they are.
        glyphs.sort_by_key(|g| g.cluster);
        Some(glyphs)
    }

    pub fn advance(&self, font: FontId, glyph: u16, size_px: f32) -> f32 {
        self.face(font).map_or(0.0, |f| f.font.metrics_indexed(glyph, size_px).advance_width)
    }

    pub fn line_metrics(&self, font: FontId, size_px: f32) -> LineMetrics {
        match self.face(font).and_then(|f| f.font.horizontal_line_metrics(size_px)) {
            Some(m) => LineMetrics { ascent: m.ascent, descent: m.descent, line_gap: m.line_gap },
            None => LineMetrics { ascent: size_px * 0.8, descent: -size_px * 0.2, line_gap: 0.0 },
        }
    }

    /// Glyph raster cached by (font, glyph, size).
    pub fn bitmap(&self, font: FontId, glyph: u16, size_px: f32) -> Arc<GlyphBitmap> {
        let key = (font, glyph, size_px.to_bits());
        let mut cache = self.cache.lock().unwrap();
        cache
            .entry(key)
            .or_insert_with(|| {
                let Some(face) = self.face(font) else {
                    return Arc::new(GlyphBitmap { xmin: 0, ymin: 0, w: 0, h: 0, data: Vec::new() });
                };
                let (m, data) = face.font.rasterize_indexed(glyph, size_px);
                Arc::new(GlyphBitmap { xmin: m.xmin, ymin: m.ymin, w: m.width as u32, h: m.height as u32, data })
            })
            .clone()
    }
}

/// Fallback fonts installed with the OS for emoji, symbols and CJK, in chain order; only files
/// that exist are returned. Colour-only emoji fonts (bitmap `CBDT`/`sbix` tables, such as Noto
/// Color Emoji and Apple Color Emoji) are skipped because the rasterizer draws outlines only.
/// Segoe UI Emoji on Windows has outlines, so emoji render in a single colour.
///
/// A Han character takes the first CJK font that has it (Simplified Chinese forms on Windows and
/// Linux). An app showing Japanese or Korean text can put its own font earlier in the chain.
pub fn system_fallback_paths() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
        v.extend(["seguiemj.ttf", "seguisym.ttf", "msyh.ttc", "YuGothM.ttc", "malgun.ttf", "simsun.ttc"].map(|f| dir.join(f)));
    } else if cfg!(target_os = "macos") {
        v.extend(
            [
                "/System/Library/Fonts/Apple Symbols.ttf",
                "/System/Library/Fonts/PingFang.ttc",
                "/System/Library/Fonts/Hiragino Sans GB.ttc",
                "/System/Library/Fonts/AppleSDGothicNeo.ttc",
                "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            ]
            .map(PathBuf::from),
        );
    } else {
        v.extend(
            [
                "/usr/share/fonts/truetype/noto/NotoEmoji-Regular.ttf",
                "/usr/share/fonts/noto/NotoEmoji-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/TTF/DejaVuSans.ttf",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
                "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
                "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
            ]
            .map(PathBuf::from),
        );
    }
    v.retain(|p| p.is_file());
    v
}
