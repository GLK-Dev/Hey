// Copyright (c) Vitaly Golik (mjojo)

//! Font registry: loading, fallback chain, cache of glyph metrics and rasters.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crate::color::{self, GlyphImage};
use crate::outline::{self, Flatten, GlyphMsdf, GlyphSdf, Lines};

/// Font identifier in the registry (matches `GlyphRun::font`).
pub type FontId = u32;

/// Reserved bit flagging dynamic variable-font instances created via [`Fonts::varied`].
const VARIED_BASE: FontId = 0x8000_0000;

/// Maximum cached glyph bitmaps before eviction (bounds memory during continuous axis springs).
const MAX_BITMAP_CACHE: usize = 16_384;

/// Maximum cached distance fields before eviction.
const MAX_FIELD_CACHE: usize = 4_096;

/// Glyph raster: coverage 0..255, `w*h` bytes, row by row from top to bottom.
#[derive(Debug)]
pub struct GlyphBitmap {
    /// Offset of the left edge from the pen along X.
    pub xmin: i32,
    /// Offset of the bottom edge from the baseline upwards (as in fontdue).
    pub ymin: i32,
    /// Width in pixels.
    pub w: u32,
    /// Height in pixels.
    pub h: u32,
    /// Coverage bytes.
    pub data: Vec<u8>,
}

/// Vertical metrics of a font at a size, in px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineMetrics {
    /// Height above the baseline.
    pub ascent: f32,
    /// Negative value (downwards from the baseline).
    pub descent: f32,
    /// Extra space between lines.
    pub line_gap: f32,
}

impl LineMetrics {
    /// Distance between consecutive baselines.
    pub fn height(&self) -> f32 {
        self.ascent - self.descent + self.line_gap
    }
}

/// Error loading a font.
#[derive(Debug)]
pub enum FontError {
    /// The font file could not be read.
    Io(std::io::Error),
    /// The font data is invalid.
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
    /// Glyph index in the font.
    pub id: u16,
    /// Byte offset (as passed by the caller) of the first character of the cluster.
    pub cluster: usize,
    /// Horizontal advance in pixels.
    pub advance: f32,
    /// Horizontal offset from the pen in pixels.
    pub x_offset: f32,
    /// Vertical offset upwards from the baseline in pixels (`GPOS` mark attachment).
    pub y_offset: f32,
}

/// One variation-axis setting of a variable font, such as weight 700 (`*b"wght"`, 700.0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontVariation {
    /// OpenType axis tag: `wght`, `wdth`, `opsz`, `slnt`, `ital` or a custom axis.
    pub tag: [u8; 4],
    /// Axis value in user units (weight 100..900, width in percent, slant in degrees).
    pub value: f32,
}

impl FontVariation {
    /// A setting of the axis `tag` to `value`.
    pub const fn new(tag: [u8; 4], value: f32) -> Self {
        Self { tag, value }
    }
}

/// A variation axis declared by a variable font (`fvar` table).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontAxis {
    /// OpenType axis tag.
    pub tag: [u8; 4],
    /// Smallest allowed value.
    pub min: f32,
    /// Value of the default instance.
    pub default: f32,
    /// Largest allowed value.
    pub max: f32,
}

/// Size in pixels of one em in a distance-field glyph from [`Fonts::sdf`] or [`Fonts::msdf`].
pub const SDF_EM_PX: f32 = 64.0;
/// Distance in SDF pixels that maps to the full 0..255 range of [`Fonts::sdf`] / [`Fonts::msdf`] samples.
pub const SDF_SPREAD: f32 = 8.0;

/// A parsed font: rasterizer, raw bytes for outlines and an optional shaper. Instance faces carry
/// variation settings; their outlines come from `ttf-parser` instead of fontdue, which ignores
/// variations.
struct Face {
    font: fontdue::Font,
    bytes: Arc<[u8]>,
    shaping: Option<harfrust::ShaperData>,
    variations: Vec<FontVariation>,
    instance: Option<harfrust::ShaperInstance>,
    base_font: Option<FontId>,
}

impl Face {
    fn parse(data: &[u8]) -> Result<Self, FontError> {
        let font = fontdue::Font::from_bytes(data, fontdue::FontSettings::default()).map_err(FontError::Parse)?;
        Ok(Self::with_font(font, Arc::from(data), Vec::new(), None))
    }

    fn with_font(font: fontdue::Font, bytes: Arc<[u8]>, variations: Vec<FontVariation>, base_font: Option<FontId>) -> Self {
        let r = harfrust::FontRef::new(&bytes).ok();
        let shaping = r.as_ref().map(harfrust::ShaperData::new);
        let instance = match (&r, variations.is_empty()) {
            (Some(r), false) => {
                Some(harfrust::ShaperInstance::from_variations(r, variations.iter().map(|v| (harfrust::Tag::new(&v.tag), v.value))))
            }
            _ => None,
        };
        Face { font, bytes, shaping, variations, instance, base_font }
    }

    /// The font parsed by `ttf-parser` with this face's variations applied.
    fn ttf(&self) -> Option<ttf_parser::Face<'_>> {
        let mut f = ttf_parser::Face::parse(&self.bytes, 0).ok()?;
        for v in &self.variations {
            f.set_variation(ttf_parser::Tag::from_bytes(&v.tag), v.value);
        }
        Some(f)
    }

    /// Outline of `glyph` at `size_px`, flattened to lines within `tol` pixels.
    fn outline(&self, glyph: u16, size_px: f32, tol: f32) -> Option<Lines> {
        let f = self.ttf()?;
        let mut b = Flatten::new(size_px / f.units_per_em() as f32, tol);
        f.outline_glyph(ttf_parser::GlyphId(glyph), &mut b);
        Some(b.finish())
    }
}
/// A registry entry. Eager fonts are parsed when added, lazy ones on first use. A lazy file that
/// fails to load behaves as a font without glyphs, so a chain moves on to the next font.
struct Slot {
    face: OnceLock<Option<Arc<Face>>>,
    path: Option<PathBuf>,
}

/// A cached colour raster; `None` records a glyph without colour data.
type ColorEntry = Option<Arc<GlyphImage>>;

/// Quantized variation key `(base_font, sorted [(tag, value_half_steps)])`.
type VariedKey = (FontId, Vec<([u8; 4], i32)>);

/// Font collection: loading, fallback, shaping and cached glyph rasters.
#[derive(Default)]
pub struct Fonts {
    slots: Vec<Slot>,
    varied_slots: Mutex<Vec<Arc<Face>>>,
    varied_index: Mutex<HashMap<VariedKey, FontId>>,
    cache: Mutex<HashMap<(FontId, u16, u32), Arc<GlyphBitmap>>>,
    sdf_cache: Mutex<HashMap<(FontId, u16), Arc<GlyphSdf>>>,
    msdf_cache: Mutex<HashMap<(FontId, u16), Arc<GlyphMsdf>>>,
    color_cache: Mutex<HashMap<(FontId, u16, u32), ColorEntry>>,
}

impl Fonts {
    /// Empty collection.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a font from memory and returns its id.
    pub fn add_bytes(&mut self, data: &[u8]) -> Result<FontId, FontError> {
        let face = Arc::new(Face::parse(data)?);
        self.slots.push(Slot { face: OnceLock::from(Some(face)), path: None });
        Ok((self.slots.len() - 1) as FontId)
    }

    /// Adds a font from a file and returns its id.
    pub fn add_file(&mut self, path: impl AsRef<Path>) -> Result<FontId, FontError> {
        let data = std::fs::read(path).map_err(FontError::Io)?;
        self.add_bytes(&data)
    }

    /// Registers a named instance of the variable font `base`, for example a weight of 650 or
    /// a condensed width, and returns its id. The instance shares the font data, shapes with
    /// the variations applied (advances and kerning follow the axes) and rasterizes from the
    /// varied outlines. Axes the font lacks are ignored; values are clamped to the axis range.
    /// Use [`axes`](Self::axes) to list what the font supports.
    pub fn add_instance(&mut self, base: FontId, variations: &[FontVariation]) -> Result<FontId, FontError> {
        let face = self.face(base).ok_or(FontError::Parse("no such font"))?;
        let root = face.base_font.unwrap_or(base);
        let next = Arc::new(Face::with_font(face.font.clone(), face.bytes.clone(), variations.to_vec(), Some(root)));
        self.slots.push(Slot { face: OnceLock::from(Some(next)), path: None });
        Ok((self.slots.len() - 1) as FontId)
    }

    /// Resolves or creates a cached dynamic variable-font instance of `base` through `&self`.
    ///
    /// Axis values are clamped to `base`'s declared `fvar` range and quantized to `0.5` user units
    /// so spring-driven typography animations (hover weight, scroll-velocity width/slant) can
    /// query smooth intermediate [`FontId`]s every frame without mutable access to [`Fonts`].
    /// Returns `base` unchanged when `variations` is empty or `base` has no variation axes.
    pub fn varied(&self, base: FontId, variations: &[FontVariation]) -> FontId {
        if variations.is_empty() {
            return base;
        }
        let Some(face) = self.face(base) else { return base };
        let root = face.base_font.unwrap_or(base);
        let axes = self.axes(root);
        if axes.is_empty() {
            return base;
        }
        let mut key_axes: Vec<([u8; 4], i32)> = Vec::with_capacity(variations.len());
        let mut resolved: Vec<FontVariation> = Vec::with_capacity(variations.len());
        let mut all_default = face.variations.is_empty();
        for v in variations {
            if !v.value.is_finite() {
                continue;
            }
            let Some(ax) = axes.iter().find(|a| a.tag == v.tag) else { continue };
            let clamped = v.value.clamp(ax.min, ax.max);
            let q = (clamped * 2.0).round() as i32;
            let q_val = q as f32 * 0.5;
            if (q_val - ax.default).abs() > 0.25 {
                all_default = false;
            }
            if let Some(pos) = key_axes.iter().position(|(t, _)| *t == v.tag) {
                key_axes[pos].1 = q;
                resolved[pos].value = q_val;
            } else {
                key_axes.push((v.tag, q));
                resolved.push(FontVariation::new(v.tag, q_val));
            }
        }
        if key_axes.is_empty() || all_default {
            return root;
        }
        key_axes.sort_by_key(|(tag, _)| *tag);
        let key = (root, key_axes);
        let mut idx_map = self.varied_index.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&id) = idx_map.get(&key) {
            return id;
        }
        let mut slots = self.varied_slots.lock().unwrap_or_else(|e| e.into_inner());
        let id = VARIED_BASE.saturating_add(slots.len() as FontId);
        let inst = Arc::new(Face::with_font(face.font.clone(), face.bytes.clone(), resolved, Some(root)));
        slots.push(inst);
        idx_map.insert(key, id);
        id
    }

    /// Variation axes of `font`; empty for a static font.
    pub fn axes(&self, font: FontId) -> Vec<FontAxis> {
        let Some(face) = self.face(font) else { return Vec::new() };
        let Some(f) = face.ttf() else { return Vec::new() };
        f.variation_axes()
            .into_iter()
            .map(|a| FontAxis { tag: a.tag.to_bytes(), min: a.min_value, default: a.def_value, max: a.max_value })
            .collect()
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

    /// Number of registered base fonts.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// `true` when no font is loaded.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Whether the font is parsed: always true for eager and varied fonts, true for lazy ones
    /// after a lookup reached them and the file loaded.
    pub fn is_loaded(&self, font: FontId) -> bool {
        if font >= VARIED_BASE {
            let slots = self.varied_slots.lock().unwrap_or_else(|e| e.into_inner());
            return ((font - VARIED_BASE) as usize) < slots.len();
        }
        self.slots.get(font as usize).is_some_and(|s| matches!(s.face.get(), Some(Some(_))))
    }

    fn face(&self, font: FontId) -> Option<Arc<Face>> {
        if font >= VARIED_BASE {
            let slots = self.varied_slots.lock().unwrap_or_else(|e| e.into_inner());
            return slots.get((font - VARIED_BASE) as usize).cloned();
        }
        let slot = self.slots.get(font as usize)?;
        slot.face
            .get_or_init(|| {
                let path = slot.path.as_ref()?;
                std::fs::read(path).ok().and_then(|d| Face::parse(&d).ok().map(Arc::new))
            })
            .clone()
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

    /// Shapes `chars` (byte offset, char) with one font: kerning, ligatures, contextual forms
    /// and `GPOS` mark positioning (`x_offset`, `y_offset`).
    /// Glyphs come back in logical order. `None` if the font cannot be shaped.
    pub fn shape(&self, font: FontId, chars: &[(usize, char)], rtl: bool, size_px: f32) -> Option<Vec<ShapedGlyph>> {
        let face = self.face(font)?;
        let data = face.shaping.as_ref()?;
        let font_ref = harfrust::FontRef::new(&face.bytes).ok()?;
        let shaper = data.shaper(&font_ref).instance(face.instance.as_ref()).build();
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
                y_offset: p.y_offset as f32 * scale,
            })
            .collect();
        // RTL output is visual; a stable sort by cluster restores logical order and keeps glyphs of one cluster as they are.
        glyphs.sort_by_key(|g| g.cluster);
        Some(glyphs)
    }

    /// Horizontal advance of `glyph` at `size_px`, in px.
    pub fn advance(&self, font: FontId, glyph: u16, size_px: f32) -> f32 {
        let Some(face) = self.face(font) else { return 0.0 };
        if face.variations.is_empty() {
            return face.font.metrics_indexed(glyph, size_px).advance_width;
        }
        // Instance advances come from the varied `hmtx`/`HVAR`, which fontdue does not read.
        face.ttf()
            .and_then(|f| Some(f.glyph_hor_advance(ttf_parser::GlyphId(glyph))? as f32 * size_px / f.units_per_em() as f32))
            .unwrap_or(0.0)
    }

    /// Vertical metrics of `font` at `size_px` (a fallback estimate when the font is missing).
    pub fn line_metrics(&self, font: FontId, size_px: f32) -> LineMetrics {
        match self.face(font).and_then(|f| f.font.horizontal_line_metrics(size_px)) {
            Some(m) => LineMetrics { ascent: m.ascent, descent: m.descent, line_gap: m.line_gap },
            None => LineMetrics { ascent: size_px * 0.8, descent: -size_px * 0.2, line_gap: 0.0 },
        }
    }

    /// Glyph raster cached by (font, glyph, size).
    pub fn bitmap(&self, font: FontId, glyph: u16, size_px: f32) -> Arc<GlyphBitmap> {
        let key = (font, glyph, size_px.to_bits());
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = cache.get(&key) {
            return hit.clone();
        }
        if cache.len() >= MAX_BITMAP_CACHE {
            cache.clear();
        }
        let bmp = match self.face(font) {
            None => Arc::new(GlyphBitmap { xmin: 0, ymin: 0, w: 0, h: 0, data: Vec::new() }),
            Some(face) if !face.variations.is_empty() => {
                Arc::new(outline::rasterize(&face.outline(glyph, size_px, 0.1).unwrap_or_default()))
            }
            Some(face) => {
                let (m, data) = face.font.rasterize_indexed(glyph, size_px);
                Arc::new(GlyphBitmap { xmin: m.xmin, ymin: m.ymin, w: m.width as u32, h: m.height as u32, data })
            }
        };
        cache.insert(key, bmp.clone());
        bmp
    }

    /// Single-channel signed distance field of a glyph, independent of the draw size: one em is
    /// [`SDF_EM_PX`] pixels and a sample covers [`SDF_SPREAD`] pixels each side of the edge.
    pub fn sdf(&self, font: FontId, glyph: u16) -> Arc<GlyphSdf> {
        let mut cache = self.sdf_cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = cache.get(&(font, glyph)) {
            return hit.clone();
        }
        if cache.len() >= MAX_FIELD_CACHE {
            cache.clear();
        }
        let lines = self.face(font).and_then(|f| f.outline(glyph, SDF_EM_PX, 0.05)).unwrap_or_default();
        let field = Arc::new(outline::sdf(&lines, SDF_EM_PX, SDF_SPREAD));
        cache.insert((font, glyph), field.clone());
        field
    }

    /// Multi-channel (3-channel RGB) signed distance field of a glyph (Chlumský MSDF), independent
    /// of draw size: one em is [`SDF_EM_PX`] pixels and [`SDF_SPREAD`] texels cover the edge ramp.
    ///
    /// Reconstructing coverage via `median(r, g, b)` preserves crisp sharp corners at display
    /// headlines and under arbitrary `PushTransform` magnification without corner rounding.
    pub fn msdf(&self, font: FontId, glyph: u16) -> Arc<GlyphMsdf> {
        let mut cache = self.msdf_cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = cache.get(&(font, glyph)) {
            return hit.clone();
        }
        if cache.len() >= MAX_FIELD_CACHE {
            cache.clear();
        }
        let lines = self.face(font).and_then(|f| f.outline(glyph, SDF_EM_PX, 0.05)).unwrap_or_default();
        let field = Arc::new(outline::msdf(&lines, SDF_EM_PX, SDF_SPREAD));
        cache.insert((font, glyph), field.clone());
        field
    }

    /// Colour raster of `glyph` at `size_px`, cached like [`bitmap`](Self::bitmap); `None` when the
    /// glyph has no colour data, in which case renderers draw the outline in the text colour.
    /// Covers `COLR` v0 layers, `COLR` v1 paints (gradients, transforms, clips, composite modes)
    /// and PNG or BGRA bitmaps (`CBDT`, `sbix`), which are scaled from the nearest strike.
    pub fn color_glyph(&self, font: FontId, glyph: u16, size_px: f32) -> Option<Arc<GlyphImage>> {
        let key = (font, glyph, size_px.to_bits());
        let mut cache = self.color_cache.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .entry(key)
            .or_insert_with(|| {
                let face = self.face(font)?;
                let f = face.ttf()?;
                color::render(&f, glyph, size_px).map(Arc::new)
            })
            .clone()
    }
}

/// Fallback fonts installed with the OS for emoji, symbols and CJK, in chain order; only files
/// that exist are returned. Emoji come first and render in colour through
/// [`Fonts::color_glyph`]: Segoe UI Emoji (`COLR`) on Windows, Apple Color Emoji (`sbix`) on
/// macOS, Noto Color Emoji (`CBDT`) on Linux with the outline-only Noto Emoji after it.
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
                "/System/Library/Fonts/Apple Color Emoji.ttc",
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
                "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
                "/usr/share/fonts/noto/NotoColorEmoji.ttf",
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
