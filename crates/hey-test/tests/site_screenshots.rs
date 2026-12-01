// Copyright (c) Vitaly Golik (mjojo)

//! Generates the screenshots shown on the project site with `Ui::render_png`, without a window.
//! `HEY_UPDATE_GOLDEN=1 cargo test -p hey-test --test site_screenshots` rewrites `site/assets/`;
//! a plain run fails if a committed screenshot no longer matches what the widgets draw.

use std::cell::Cell;
use std::rc::Rc;

use hey_core::{Callback, Color, Insets, Point, Rect, Size};
use hey_draw::{Border, DrawCmd};
use hey_layout::{Direction, Style};
use hey_materials::{GlassPanel, MaterialPreset};
use hey_render_cpu::Framebuffer;
use hey_style::{Theme, Variant};
use hey_test::Harness;
use hey_widgets::{Button, Canvas, Checkbox, Label, Panel, PanelKind, ProgressBar, Radio, Slider, TextInput, Toggle};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../site/assets");

fn scene(theme: Theme) -> Harness<String> {
    let mut h = Harness::<String>::with_theme(theme, 480.0, 300.0);
    let root = h.ui.root();
    let col = h.ui.add_container(root, Style::column().padding(Insets::all(24.0)).gap(14.0));
    Label::add(&mut h.ui, col, "Hey: native UI in Rust");
    let row = h.ui.add_container(col, Style::row().gap(8.0));
    Button::add(&mut h.ui, row, "Primary", Variant::Primary, Callback::new(|_| String::new()));
    Button::add(&mut h.ui, row, "Secondary", Variant::Secondary, Callback::new(|_| String::new()));
    Button::add(&mut h.ui, row, "Danger", Variant::Danger, Callback::new(|_| String::new()));
    TextInput::add(&mut h.ui, col, "Deterministic", 300.0, Callback::new(|s| s));
    Checkbox::add(&mut h.ui, col, "Checkbox", true, Callback::new(|_| String::new()));
    Toggle::add(&mut h.ui, col, "Toggle", true, Callback::new(|_| String::new()));
    Slider::add(&mut h.ui, col, 0.0, 100.0, 40.0, 300.0, Callback::new(|_| String::new()));
    ProgressBar::add(&mut h.ui, col, 0.6, 300.0);
    h.frame();
    h
}

/// The four optical material presets over a colourful backdrop, so refraction and blur show.
fn materials() -> Harness<String> {
    let mut h = Harness::<String>::with_theme(Theme::dark(), 480.0, 300.0);
    let root = h.ui.root();
    let stack = h.ui.add_container(root, Style::stack().size(480.0, 300.0));
    Canvas::new(|_, size, _, out| {
        out.push(DrawCmd::fill(Rect::new(0.0, 0.0, size.w, size.h), Color::hex(0x0B0C10)));
        let blob =
            |x: f32, y: f32, d: f32, c: u32| DrawCmd::Line { a: Point::new(x, y), b: Point::new(x, y), width: d, color: Color::hex(c) };
        out.push(blob(70.0, 70.0, 150.0, 0xF5A623));
        out.push(blob(400.0, 60.0, 130.0, 0x00E5FF));
        out.push(blob(250.0, 160.0, 120.0, 0xE040FB));
        out.push(blob(90.0, 260.0, 140.0, 0x00FF66));
        out.push(blob(420.0, 260.0, 150.0, 0xFF3D57));
        for i in 0..9 {
            let x = -120.0 + i as f32 * 76.0;
            out.push(DrawCmd::Line {
                a: Point::new(x, 300.0),
                b: Point::new(x + 300.0, 0.0),
                width: 6.0,
                color: Color::rgba(255, 255, 255, 60),
            });
        }
    })
    .size(480.0, 300.0)
    .add(&mut h.ui, stack);
    let grid = h.ui.add_container(stack, Style::column().padding(Insets::all(22.0)).gap(14.0).grow(1.0));
    let cards = [
        (MaterialPreset::LiquidGlass, "Liquid Glass", "Refraction and blur"),
        (MaterialPreset::ChamferedCrystal, "Chamfered Crystal", "Prism dispersion"),
        (MaterialPreset::BrushedMetal, "Brushed Metal", "Anisotropic grain"),
        (MaterialPreset::NeonEdge { hdr_boost: 2.4 }, "Neon Edge", "HDR rim light"),
    ];
    for pair in cards.chunks(2) {
        let row = h.ui.add_container(grid, Style::row().gap(14.0).grow(1.0));
        for (preset, title, desc) in pair {
            let material = preset.resolve(&h.ui.env.theme);
            let border = Some(Border { width: 1.0, color: h.ui.env.theme.palette.line.with_alpha(140) });
            let style = Style::column().padding(Insets::all(14.0)).gap(6.0).grow(1.0);
            let card = GlassPanel::add(&mut h.ui, row, style, material, None, border);
            Label::add(&mut h.ui, card, title);
            Label::add(&mut h.ui, card, desc);
        }
    }
    h.frame();
    h
}

/// The same controls laid out right to left in the Zeta Remastered theme.
fn rtl() -> Harness<String> {
    let theme = Theme::builtin("zeta-remastered").expect("built-in theme");
    let mut h = Harness::<String>::with_theme(theme, 480.0, 300.0);
    h.ui.set_direction(Direction::Rtl);
    let root = h.ui.root();
    let outer = h.ui.add_container(root, Style::column().padding(Insets::all(20.0)).grow(1.0));
    let col = Panel::add(&mut h.ui, outer, Style::column().padding(Insets::all(18.0)).gap(12.0).grow(1.0), PanelKind::Window);
    Label::add(&mut h.ui, col, "Right to left: one call mirrors the UI");
    let row = h.ui.add_container(col, Style::row().gap(8.0));
    Button::add(&mut h.ui, row, "Apply", Variant::Primary, Callback::new(|_| String::new()));
    Button::add(&mut h.ui, row, "Cancel", Variant::Secondary, Callback::new(|_| String::new()));
    let group = Rc::new(Cell::new(Some(0)));
    let radios = h.ui.add_container(col, Style::row().gap(16.0));
    Radio::add(&mut h.ui, radios, "Start", 0, group.clone(), Callback::new(|_| String::new()));
    Radio::add(&mut h.ui, radios, "End", 1, group, Callback::new(|_| String::new()));
    Checkbox::add(&mut h.ui, col, "Mirrored checkbox", true, Callback::new(|_| String::new()));
    Toggle::add(&mut h.ui, col, "Mirrored toggle", true, Callback::new(|_| String::new()));
    Slider::add(&mut h.ui, col, 0.0, 100.0, 30.0, 300.0, Callback::new(|_| String::new()));
    ProgressBar::add(&mut h.ui, col, 0.7, 300.0);
    h.frame();
    h
}

fn check(name: &str, bytes: Vec<u8>) {
    let path = std::path::Path::new(ASSETS).join(format!("{name}.png"));
    if std::env::var_os("HEY_UPDATE_GOLDEN").is_some() || !path.exists() {
        std::fs::write(&path, &bytes).unwrap();
        return;
    }
    let want = Framebuffer::decode_png(&std::fs::read(&path).unwrap()).unwrap();
    let got = Framebuffer::decode_png(&bytes).unwrap();
    assert_eq!((want.width, want.height), (got.width, got.height), "{name}: size");
    assert!(want.data == got.data, "{name}: differs from site/assets (HEY_UPDATE_GOLDEN=1 to update)");
}

#[test]
fn site_screenshots_match_the_widgets() {
    check("screenshot-dark", scene(Theme::dark()).ui.render_png(Size::new(480.0, 300.0)));
    check("screenshot-light", scene(Theme::light()).ui.render_png(Size::new(480.0, 300.0)));
    check("screenshot-materials", materials().ui.render_png(Size::new(480.0, 300.0)));
    check("screenshot-rtl", rtl().ui.render_png(Size::new(480.0, 300.0)));
}

#[test]
fn render_png_is_deterministic_and_scales() {
    let mut h = scene(Theme::dark());
    let a = h.ui.render_png(Size::new(480.0, 300.0));
    assert_eq!(&a[..8], b"\x89PNG\r\n\x1a\n");
    assert!(a == h.ui.render_png(Size::new(480.0, 300.0)));
    h.set_scale(2.0);
    let fb = h.ui.render(Size::new(960.0, 600.0));
    assert_eq!((fb.width, fb.height), (960, 600));
    assert!(Framebuffer::decode_png(&a).unwrap().data.len() == 480 * 300 * 4);
}
