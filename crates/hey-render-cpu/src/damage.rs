// Copyright (c) Vitaly Golik (mjojo)

//! Tile damage tracking for the CPU renderer.
//!
//! The frame is cut into square tiles. For every tile we remember which drawing commands touch it, in
//! order. On the next frame a tile whose command sequence is identical keeps its pixels; only the other
//! tiles are cleared and drawn again, each with the commands that touch it, clipped to the tile. Pixels of
//! a tile depend on nothing but its own command sequence, so the result is identical to a full redraw.
//!
//! A `Material` samples the backdrop beyond its own rectangle, so frames that contain one are always drawn
//! in full.

use hey_core::{Color, Rect};
use hey_draw::{DisplayList, DrawCmd, MaterialQuality};

/// Side of a tile in pixels.
pub(crate) const TILE: u32 = 64;

/// What the last frame looked like.
pub(crate) struct Cache {
    width: u32,
    height: u32,
    clear: Color,
    quality: MaterialQuality,
    /// Identity of the font registry (it only grows, so a different one means different glyphs).
    fonts: usize,
    /// Image registry and how many images it held: a command may have been skipped for a missing image.
    images: (usize, usize),
    cmds: Vec<(DrawCmd, Option<Rect>)>,
    tiles: Vec<Vec<u32>>,
}

/// How much of a frame was drawn again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TileStats {
    /// Tiles drawn again.
    pub dirty: usize,
    /// Tiles in the frame.
    pub total: usize,
}

/// Everything besides the commands that decides whether last frame's pixels are still valid.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Context {
    pub width: u32,
    pub height: u32,
    pub clear: Color,
    pub quality: MaterialQuality,
    pub fonts: usize,
    pub images: (usize, usize),
}

/// The drawable commands of `list` with their effective clip.
pub(crate) fn items(list: &DisplayList) -> Vec<(DrawCmd, Option<Rect>)> {
    list.iter_clipped().map(|(c, clip)| (c.clone(), clip)).collect()
}

pub(crate) fn has_material(items: &[(DrawCmd, Option<Rect>)]) -> bool {
    items.iter().any(|(c, _)| {
        matches!(
            c,
            DrawCmd::Material { .. }
                | DrawCmd::MaterialGroup { .. }
                | DrawCmd::PushLayer { .. }
                | DrawCmd::PopLayer
                | DrawCmd::PushTransform(_)
                | DrawCmd::PopTransform
        )
    })
}

fn grid(width: u32, height: u32) -> (usize, usize) {
    (width.div_ceil(TILE) as usize, height.div_ceil(TILE) as usize)
}

/// Pixels a command can change, with a margin. `None` when the command cannot be bounded (not finite).
fn bounds(cmd: &DrawCmd) -> Option<Rect> {
    let r = match cmd {
        DrawCmd::Rect { rect, border, shadow, .. } => {
            let b = border.map_or(0.0, |b| b.width.max(0.0));
            let mut r = inflate(rect, b + 2.0);
            if let Some(s) = shadow {
                let reach = s.blur.max(0.0) * 1.5 + 2.0;
                r = r.union(&inflate(&rect.translate(s.offset.x, s.offset.y), reach));
            }
            r
        }
        DrawCmd::Line { a, b, width, .. } => {
            let h = width.max(0.0) / 2.0 + 2.0;
            let (x0, y0) = (a.x.min(b.x) - h, a.y.min(b.y) - h);
            Rect::new(x0, y0, a.x.max(b.x) + h - x0, a.y.max(b.y) + h - y0)
        }
        DrawCmd::Text(run) => {
            // A glyph's ink lies around its baseline origin within a couple of em; be generous.
            let s = run.size_px.max(1.0);
            let mut it = run.glyphs.iter();
            let g = it.next()?;
            let (mut x0, mut y0, mut x1, mut y1) = (g.x, g.y, g.x, g.y);
            for g in it {
                x0 = x0.min(g.x);
                x1 = x1.max(g.x);
                y0 = y0.min(g.y);
                y1 = y1.max(g.y);
            }
            Rect::new(x0 - 2.0 * s, y0 - 2.0 * s, x1 - x0 + 4.0 * s, y1 - y0 + 3.0 * s)
        }
        DrawCmd::MeshGradient { rect, border, .. } => {
            let b = border.map_or(0.0, |b| b.width.max(0.0));
            inflate(rect, b + 2.0)
        }
        DrawCmd::Image { rect, .. } => inflate(rect, 2.0),
        // Materials are handled before bounds are needed; clips are not drawn.
        _ => return None,
    };
    (r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite()).then_some(r)
}

fn inflate(r: &Rect, d: f32) -> Rect {
    Rect::new(r.x - d, r.y - d, (r.w + 2.0 * d).max(0.0), (r.h + 2.0 * d).max(0.0))
}

/// Command indices per tile, in drawing order. `None` if some command cannot be bounded.
fn assign(items: &[(DrawCmd, Option<Rect>)], width: u32, height: u32) -> Option<Vec<Vec<u32>>> {
    let (cols, rows) = grid(width, height);
    let mut tiles = vec![Vec::new(); cols * rows];
    for (i, (cmd, clip)) in items.iter().enumerate() {
        let mut r = bounds(cmd)?;
        if let Some(c) = clip {
            // Clips are rounded to whole pixels when drawing; one pixel of margin covers that.
            r = match r.intersect(&inflate(c, 1.0)) {
                Some(r) => r,
                None => continue,
            };
        }
        let t = TILE as f32;
        let x0 = (r.x / t).floor().max(0.0) as usize;
        let y0 = (r.y / t).floor().max(0.0) as usize;
        let x1 = ((r.right() / t).ceil().max(0.0) as usize).min(cols);
        let y1 = ((r.bottom() / t).ceil().max(0.0) as usize).min(rows);
        for ty in y0..y1 {
            for tx in x0..x1 {
                tiles[ty * cols + tx].push(i as u32);
            }
        }
    }
    Some(tiles)
}

/// The pixel rectangle of tile `index`.
fn tile_rect(index: usize, width: u32, height: u32) -> (u32, u32, u32, u32) {
    let (cols, _) = grid(width, height);
    let (tx, ty) = ((index % cols) as u32, (index / cols) as u32);
    let (x, y) = (tx * TILE, ty * TILE);
    (x, y, TILE.min(width - x), TILE.min(height - y))
}

/// A tile to draw again: its pixel rectangle `(x, y, w, h)` and the indices of the commands that touch it.
pub(crate) type DirtyTile = ((u32, u32, u32, u32), Vec<u32>);

/// What to draw this frame.
pub(crate) enum Plan {
    /// Nothing changed.
    Keep,
    /// Redraw the whole frame.
    Full,
    /// Redraw these tiles.
    Tiles(Vec<DirtyTile>),
}

impl Cache {
    /// Decides what to draw for `items` given the previous frame, and remembers `items` for the next one.
    pub(crate) fn plan(cache: &mut Option<Cache>, ctx: Context, items: Vec<(DrawCmd, Option<Rect>)>) -> (Plan, TileStats) {
        let total = {
            let (c, r) = grid(ctx.width, ctx.height);
            c * r
        };
        let full = |cache: &mut Option<Cache>, items: Vec<(DrawCmd, Option<Rect>)>| {
            *cache = if has_material(&items) || ctx.width == 0 || ctx.height == 0 {
                None
            } else {
                assign(&items, ctx.width, ctx.height).map(|tiles| Cache {
                    width: ctx.width,
                    height: ctx.height,
                    clear: ctx.clear,
                    quality: ctx.quality,
                    fonts: ctx.fonts,
                    images: ctx.images,
                    cmds: items,
                    tiles,
                })
            };
            (Plan::Full, TileStats { dirty: total, total })
        };

        let usable = matches!(cache, Some(c) if (c.width, c.height, c.clear, c.quality, c.fonts, c.images)
            == (ctx.width, ctx.height, ctx.clear, ctx.quality, ctx.fonts, ctx.images));
        if !usable || has_material(&items) {
            return full(cache, items);
        }
        let Some(prev) = cache.as_mut() else {
            return full(cache, items);
        };
        if prev.cmds == items {
            return (Plan::Keep, TileStats { dirty: 0, total });
        }
        let Some(now) = assign(&items, ctx.width, ctx.height) else { return full(cache, items) };
        let mut dirty = Vec::new();
        for (t, new) in now.iter().enumerate() {
            let old = &prev.tiles[t];
            let same = old.len() == new.len() && old.iter().zip(new).all(|(&a, &b)| prev.cmds[a as usize] == items[b as usize]);
            if !same {
                dirty.push((tile_rect(t, ctx.width, ctx.height), new.clone()));
            }
        }
        let stats = TileStats { dirty: dirty.len(), total };
        prev.cmds = items;
        prev.tiles = now;
        (Plan::Tiles(dirty), stats)
    }

    pub(crate) fn command(&self, i: u32) -> &(DrawCmd, Option<Rect>) {
        &self.cmds[i as usize]
    }
}
