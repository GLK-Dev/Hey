<p align="center">
  <img src="site/assets/banner.png" alt="Hey: declarative desktop UI for Rust" width="100%">
</p>

<p align="center">
  <a href="https://github.com/GLK-Dev/Hey/actions/workflows/ci.yml"><img src="https://github.com/GLK-Dev/Hey/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://glk-dev.github.io/Hey/"><img src="https://img.shields.io/badge/site-glk--dev.github.io%2FHey-F5A623" alt="Website"></a>
  <a href="https://glk-dev.github.io/Hey/wiki/"><img src="https://img.shields.io/badge/docs-wiki-00E5FF" alt="Wiki"></a>
  <a href="LICENSE.md"><img src="https://img.shields.io/badge/license-GUIL--1.0-blue" alt="License"></a>
  <img src="https://img.shields.io/badge/version-0.3.9-F5A623" alt="Version 0.3.9">
  <img src="https://img.shields.io/badge/rust-stable-orange" alt="Rust stable">
</p>

# Hey

**Hey** is a declarative desktop UI framework for Rust. You describe the interface as a function of your state; Hey handles layout, text, theming, rendering, animation, accessibility and input, and gives you the tools to test, debug and automate the result.

[Website](https://glk-dev.github.io/Hey/) · [Wiki](https://glk-dev.github.io/Hey/wiki/) · [Getting started](Docs/GETTING_STARTED.md) · [Cookbook](Docs/COOKBOOK.md) · [What's new](Docs/WHATS_NEW.md) · [Roadmap](Docs/ROADMAP.md) · [Changelog](CHANGELOG.md)

> **Status:** 0.3.9, pre-1.0. The API may change between minor versions (see the [API policy](Docs/API_POLICY.md)). The crates are not published to crates.io yet; use a path or git dependency.

<p align="center">
  <img src="site/assets/screenshot-dark.png" alt="Gallery, dark theme" width="32%">
  <img src="site/assets/screenshot-materials.png" alt="Optical materials" width="32%">
  <img src="site/assets/screenshot-rtl.png" alt="Right-to-left layout" width="32%">
</p>

## Features

### Core

- **Model-View-Update.** One state, one `update`, one `view`. The UI tree is reconciled by key, so widget state survives re-renders. Commands run background work (`Command::perform`, `Command::stream`, `Command::after`), `App::every` adds timers, and `MsgSender` delivers messages from any thread.
- **Multiple windows.** Each window has its own `view` over the shared model (`App::window_view`, `Command::open_window` / `close_window`, `App::on_window_closed`). `Dock` and `dock_view` split a window into resizable, tabbed panels.
- **Two interchangeable renderers.** A pixel-exact CPU renderer (the reference) and a GPU renderer (`wgpu`, SDF shapes, SDF text at 48 px and above, an optional `Rgba16Float` HDR target with `HEY_HDR=1`). Hey falls back to the CPU when no adapter is available; force one with `HEY_RENDERER=cpu|gpu`. A CPU-only build (`default-features = false`) is 2.0 MB instead of 5.2 MB.
- **Flexbox layout.** Own layout engine: rows, columns, wrapping, gaps, padding, scroll containers with clipping and scrollbars, and right-to-left layout (`Ui::set_direction`, `Style::direction`) that mirrors rows, alignment and widgets.
- **Real text.** Shaping with `harfrust` (kerning, ligatures, Arabic joining), bidi, ellipsis, wrapping, IME and undo/redo editing. Colour emoji (COLR v0/v1, CBDT, sbix), variable-font instances, and OS fallback fonts for emoji, symbols and CJK that load lazily on first use.
- **HiDPI.** Layout in logical pixels, painting in physical pixels.

### Look and motion

- **Design tokens and themes.** Light, dark and high-contrast themes follow the OS, can be loaded from files and hot-reloaded. Colours in Oklch, contrast checked with WCAG and APCA.
- **Theme-defined effects.** Each theme chooses how hover, focus, selection, busy states and notifications look and move (`Theme::highlight`), so the same widgets slide, step or blink depending on the theme. Reduced motion is honoured everywhere.
- **Motion.** Springs and decay (`hey-motion`), smooth scrolling, layout morphing between views (`View::morph`), selection animation in `List` and `Tabs`, indeterminate progress.
- **Optical materials.** `DrawCmd::Material` and `hey-materials` presets: Liquid Glass, Chamfered Crystal, Brushed Metal, Neon Edge, and a `GlassPanel` widget.

### Tooling

- **Developer tools built in.** Time-travel debugging (`App::time_travel()`, Ctrl+Shift+Left/Right), an inspector and DevTools Studio (Ctrl+Shift+F10: widget picker with box model and APCA badges, dirty-tile heatmap, live OKLCH theme knobs with `themes.json` export, `#[test]` generation from recorded input), session recording (Ctrl+Shift+F11) with bit-exact headless replay, frame statistics, and headless screenshots with `Ui::render_png`.
- **Testable.** `hey-test` simulates clicks, typing and keys and compares golden screenshots byte for byte; `TestApp` drives a whole MVU app headlessly, background tasks and timers included, without sleeping.
- **Quality gates.** Accessibility lints (`Harness::audit`: names, target sizes, keyboard reachability, focus order), layout lints (`audit_layout`: clipping, overlaps), checks rerun at 100/150/200 % text scale and in both directions, design-token validation with CSS and Figma export, and pseudo-localization (`HEY_PSEUDO_LOCALE=1`).
- **Accessibility.** An AccessKit tree is built from the widgets.
- **Internationalization.** Fluent messages, number and date formatting.
- **AI agents.** `hey-agent` exposes a semantic tree with `key:`, `label:`, `role:` and `a11y:` selectors, drives an app by meaning rather than coordinates, serves it over MCP (JSON-RPC over stdio or TCP), validates generated UI patches, and replays recorded sessions with self-healing selectors.

**Widgets:** Button, Label, TextInput, TextArea, List, Tabs, Checkbox, Radio, Toggle, Slider, ProgressBar, Panel, Icon, Canvas, Dock, GlassPanel; overlays: Dropdown, Menu, Modal, Tooltip, Toast.

## Quick start

```rust
use hey_core::{Callback, Insets};
use hey_layout::Style;
use hey_shell::{App, Command};
use hey_style::{Theme, Variant};
use hey_widgets::{Button, Label, View};

#[derive(Clone, Copy, Debug)]
enum Msg {
    Inc,
}

#[derive(Default)]
struct Model {
    n: i64,
}

fn update(m: &mut Model, msg: Msg) -> Command<Msg> {
    match msg {
        Msg::Inc => m.n += 1,
    }
    Command::none()
}

fn view(m: &Model) -> Vec<View<Msg>> {
    let n = m.n;
    vec![View::container(
        "root",
        Style::column().padding(Insets::all(24.0)).gap(16.0),
        vec![
            View::leaf("value", n, move |ui, p| Label::add(ui, p, &format!("Value: {n}"))),
            View::leaf("inc", (), |ui, p| Button::add(ui, p, "+", Variant::Primary, Callback::new(|_| Msg::Inc))),
        ],
    )]
}

fn main() {
    App::new(Model::default()).update(update).view(view).theme(Theme::dark()).title("Counter").run().unwrap();
}
```

No font is required: the bundled Onest font is used unless you add your own with `App::font`.

Run the bundled examples from a clone:

```sh
cargo run -p counter
cargo run -p todo
cargo run -p gallery
cargo run -p hey-shell --example multi_window
cargo run -p hey-shell --example docking
```

The full walkthrough is in [Getting started](Docs/GETTING_STARTED.md), and recipes are in the [Cookbook](Docs/COOKBOOK.md).

## Architecture

```text
OS event -> widget -> Msg -> update(&mut Model, Msg) -> view(&Model) -> reconcile -> layout -> paint
```

| Crate | Role |
|---|---|
| `hey-core` | Geometry, colours (Oklch, APCA, HDR), ids, arena tree, callbacks |
| `hey-layout` | Flexbox layout, LTR and RTL |
| `hey-style` | Design tokens, themes, highlight effects, system appearance; `hey-style` CLI for token checks and export |
| `hey-text` | Fonts, shaping, bidi, emoji, wrapping, text editing |
| `hey-draw` | Display list (`DrawCmd`) |
| `hey-render-cpu` | Reference CPU rasterizer |
| `hey-render-gpu` | `wgpu` renderer (optional) |
| `hey-motion` | Springs, decay, scrolling physics |
| `hey-materials` | Optical material presets and `GlassPanel` |
| `hey-widgets` | Widgets, overlays, `Ui`, inspector |
| `hey-shell` | Windows, event loop, `App`, time travel, session recording (winit; softbuffer for the CPU path) |
| `hey-icons`, `hey-i18n` | Icon set; Fluent, formatting, pseudo-locale |
| `hey-test` | Test harness, `TestApp`, golden screenshots, accessibility and layout audits |
| `hey-agent` | Semantic tree, selectors, MCP server, generative UI |

Design decisions are recorded as [ADRs](Docs/ADR/README.md); see also [Architecture](Docs/ARCHITECTURE.md) and [Binary size](Docs/BINARY_SIZE.md).

## Performance

Measured on Windows, release build, `examples/counter` (details in the [Roadmap](Docs/ROADMAP.md)):

| Target | Result |
|---|---|
| Input to frame, 1080p, CPU backend | 8.6 ms (typical UI) |
| Cold start to visible window | 137-146 ms warm |
| Cold start to first frame | about 40 ms (the CPU draws first; the GPU takes over when it has started, about 0.5 s later) |
| Idle redraws | none; the event loop waits for input |
| GPU frame, 2000 rects incl. readback | 4.1 ms at 1080p, 14.6 ms at 4K |

On Linux (WSLg) the first frame takes about 50 ms on the CPU backend, and an idle window does not redraw. macOS is not measured.

## Platforms

Windows is the primary target and the only platform with manual QA so far. Linux runs in CI (build and the full test suite, headless replay included); manual QA of its native integration (file dialogs, drag and drop, clipboard, IME) is still open. macOS is untested: it is not in CI and gets no manual QA until hardware is available.

## What's next

0.3.4 shipped the desktop foundation track (`Table`, `TreeView`, menus, command palette, `Splitter`, 100k-row virtualization, CPU tile damage tracking, roving tab index, compositing layers & 2D transforms, full Oklab/layer layout morphing, 3-channel MSDF & spring variable typography, RTL polish, and pointer-draggable dock tabs). 0.3.5–0.3.6 added fluid SDF `GlassCluster` smooth-union droplets, 2D perceptual OKLCH `MeshGradient` backdrops, shared spatial `LightRig` border illumination, component-level `View::container_query`, declarative `ScrollTimeline` / `ViewTimeline`, collision-aware `Anchor` positioning, and `View::morph_exit` + `Stagger` choreography. 0.3.7 added parametric `VectorMachine` icons with spring *Magic Replace* morphing and trim paths, the `MagneticReticle` pointer pull, and zero-asset procedural UI sound cues (`SoundSynth`, `App::on_sound`). 0.3.8 added `View::memo` subtree skipping, multi-stroke keychords, the parameterized `OmniBar`, an infinite `NodeGraph` canvas with minimap, a multi-track `TimelineScrubber` and a virtualized `DiffView`. 0.3.9 added streaming `A2UI` agentic surfaces with Human-in-the-Loop approval gates over MCP and the Live DevTools Studio (widget picker, dirty-tile heatmap, live OKLCH theme knobs, `#[test]` generation). Next: `0.4.x` brings touch, pen and adaptive tablet input; `0.5.0`–`0.8.0` cover charts, desktop OS integration, reliability gates and the API freeze before `1.0`. See the [roadmap](Docs/ROADMAP.md).

## Contributing

Issues and pull requests are welcome. Run the checks before submitting:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Golden screenshots are exact byte matches. If a rendering change is intended, regenerate them with `HEY_UPDATE_GOLDEN=1 cargo test` and review the image diffs. Contributor and AI-assistant rules live in [AGENTS.md](AGENTS.md).

## License

Hey is released under the GLK-Dev Universal Innovation License 1.0 (GUIL-1.0). See [LICENSE.md](LICENSE.md).

Created and architected by (mjojo) Vitaly G. ([GLK-Dev](https://github.com/GLK-Dev)).
