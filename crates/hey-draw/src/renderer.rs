// Copyright (c) Vitaly Golik (mjojo)

//! The renderer interface every backend implements, and the viewport it draws into.

use crate::list::DisplayList;

/// Output area in physical pixels and scale (informational; commands are already in physical px).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// DPI scale factor (physical pixels per logical pixel).
    pub scale: f64,
}

/// Common backend contract (`CpuRenderer` is the reference, `GpuRenderer` is the fast path).
pub trait UiRenderer {
    /// Resizes the output to `width` by `height` physical pixels.
    fn resize(&mut self, width: u32, height: u32);
    /// Draws `list` into the output.
    fn render(&mut self, list: &DisplayList, viewport: Viewport);
}
