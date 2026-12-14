// Copyright (c) Vitaly Golik (mjojo)

#![forbid(unsafe_code)]

//! hey-text: fonts, text layout and editing (independent of the UI).

#![warn(missing_docs)]

/// Bundled default font: Onest variable font (SIL OFL 1.1, see `assets/OFL.txt`).
pub const DEFAULT_FONT: &[u8] = include_bytes!("../assets/Onest-VF.ttf");

mod color;
mod edit;
mod fonts;
mod layout;
mod outline;

pub use color::GlyphImage;
pub use edit::{Clipboard, MemoryClipboard, TextEditState};
pub use fonts::{
    system_fallback_paths, FontAxis, FontError, FontId, FontVariation, Fonts, GlyphBitmap, LineMetrics, SDF_EM_PX, SDF_SPREAD,
};
pub use layout::{layout, measure, Align, Layout, Line, PlacedGlyph, TextStyle};
pub use outline::{GlyphMsdf, GlyphSdf};

#[cfg(test)]
mod tests {
    #[test]
    fn bundled_font_matches_design_original() {
        let orig = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../design/fonts/onest/Onest[wght].ttf");
        if let Ok(bytes) = std::fs::read(orig) {
            assert!(bytes == super::DEFAULT_FONT, "crates/hey-text/assets/Onest-VF.ttf is out of sync with design/");
        }
    }
}
