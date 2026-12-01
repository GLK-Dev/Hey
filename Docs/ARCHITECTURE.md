# Hey architecture

Hey is a Rust UI framework: a declarative MVU layer on top of a widget arena, a single list of draw commands (`DisplayList`) and swappable render backends. See `DEVELOPMENT_PLAN.md` for the detailed plan and `ADR/` for the rationale behind decisions.

## Crates and dependencies

The workspace has 15 crates. Arrows point from a crate to what it depends on (only `hey-*` edges are shown):

```
foundation   hey-core      hey-i18n (standalone)
             hey-draw   → core
             hey-layout → core      hey-style → core      hey-motion → core
             hey-text   → core, draw
             hey-icons  → core, draw
renderers    hey-render-cpu → core, draw, text
             hey-render-gpu → core, draw, text, render-cpu (parity reference)
widgets      hey-widgets   → core, draw, icons, layout, motion, render-cpu, style, text
             hey-materials → core, draw, layout, style, widgets
platform     hey-shell → widgets, render-cpu, render-gpu (feature `gpu`), …
tooling      hey-test  → shell, widgets, render-cpu, …
             hey-agent → shell, test, widgets, …
```

| Crate | Purpose |
|-------|---------|
| `hey-core` | `Tree<T>` arena with `NodeId { index, generation }`, geometry, `Color`, `UiEvent`, `Callback`/`MsgSink`, `CursorIcon` |
| `hey-layout` | Flex layout (`Style::row/column/stack`, padding, gap, grow) in physical pixels |
| `hey-style` | `Theme` and tokens, `WidgetState`, `Variant`, transitions (`transition`) |
| `hey-motion` | Analytic springs (`Spring`, `Motion<T>`), `Decay`, rubber-band overscroll, `Scroller` with fling |
| `hey-text` | Font registry (fontdue rasterization, harfrust shaping, bidi), colour glyphs (`COLR` v0/v1, `CBDT`, `sbix`), variable-font instances, glyph SDFs, lazy system fallback fonts, line layout, `TextEditState` (caret, selection, undo) |
| `hey-i18n` | Fluent localization with a fallback locale, pseudo-localization |
| `hey-icons` | SVG icon rasterization (resvg) for the `ImageStore` |
| `hey-draw` | `DrawCmd`, `DisplayList` (with clip stack and validation), `trait UiRenderer` |
| `hey-widgets` | `Ui<Msg>`, widgets, `View` + reconcile, focus, overlays (Menu/Modal/Tooltip/Dropdown), clipboard |
| `hey-materials` | Declarative SDF optical materials (`LiquidGlass`, `ChamferedCrystal`, `BrushedMetal`, `NeonEdge`) and cursor-reactive `GlassPanel` |
| `hey-render-cpu` | `CpuRenderer`: rasterizes a `DisplayList` into a `Framebuffer`, the reference for golden tests |
| `hey-render-gpu` | `GpuRenderer` on wgpu: batched quads, glyph and SDF-text atlases, colour glyphs, optical materials, optional `Rgba16Float` HDR target; parity tests compare it with the CPU renderer |
| `hey-shell` | winit window with a wgpu or softbuffer surface, input normalization, AccessKit, `App`/`Command`/`TaskState`, multiple windows, docking, time travel, inspector, session capture, dialogs (rfd), system clipboard |
| `hey-test` | Headless `Harness` and `TestApp`, golden screenshots, session replay, accessibility and layout lints, text-scale and direction matrices |
| `hey-agent` | Semantic UI tree, embedded JSON-RPC 2.0 MCP server, declarative Generative UI (`UiPatch`/`GenerativeDeck`), self-healing session tests |

Rule: `core`, `layout`, `draw` and `widgets` do not depend on `winit` or `wgpu`. The platform is attached only in `hey-shell`; `default-features = false` drops wgpu and leaves a CPU-only binary (see [Binary size](BINARY_SIZE.md)).

## Frame pipeline

```
winit WindowEvent → InputState::translate → UiEvent
  → Ui::event (hit-test, focus, overlays) → Msg into MsgSink
  → update(&mut Model, Msg) -> Command
  → view(&Model) -> Vec<View<Msg>> → Ui::reconcile (diff by Key, widget state carried over)
  → layout (a Rect for every node) → paint (Theme × WidgetState) → DisplayList
  → UiRenderer::render → wgpu surface (GpuRenderer) or softbuffer (CpuRenderer)
```

A redraw is requested only after a handled event, a background task result, a running animation or a resize; when idle, the loop sleeps until the next timer deadline (`ControlFlow::Wait` / `WaitUntil`). `Ui::stats` and `Runtime::stats` report how long each stage took.

## MVU

- The application defines `Model`, `Msg: Send + 'static`, `update` and `view`.
- `App::new(model).update(f).view(f).theme(t).font(path).run()`.
- `Command::{none, msg, perform, batch, stream, after, open_window, close_window}`: `perform` runs blocking work on a thread and returns the result as a message, `stream` forwards many messages from a producer, `after` is a one-shot timer; `TaskState` describes idle/loading/success/error.
- `App::every` adds a repeating timer, and `MsgSender` delivers messages from any thread.
- `App::window_view` renders extra windows from the same model; `App::on_window_closed` reports windows the user closes.
- `App::time_travel()` keeps a snapshot of the model after every message so any past frame can be shown again.
- Widgets report events through `Callback<Msg, A>`, which put a `Msg` into `MsgSink`; the framework does not know the `Msg` type.

## Rendering model

- All coordinates are physical pixels (ADR-3); scale is set via `Theme.density`.
- Text is laid out once in `hey-text`; renderers receive ready-made glyphs (ADR-5).
- The CPU renderer is the reference; the GPU backend is checked against it with parity tests (ADR-6). Text at 48 px and larger can use SDF glyphs on the GPU.
- Optical materials (`DrawCmd::Material`) are SDF shapes with refraction and a Fresnel rim, drawn by both backends.
- `Ui::render_png` renders without a window; the output is byte-identical on every platform.

## Tests

- Unit tests live in the crates; integration tests are in `crates/*/tests` (widgets, overlays, focus, reconcile, platform).
- Golden snapshots of the CPU renderer: `crates/hey-render-cpu/tests/golden.rs`; CPU/GPU parity tests in `crates/hey-render-gpu/tests` (skipped when there is no adapter).
- `hey-test` drives whole apps headlessly (`TestApp`), replays recorded sessions bit-exactly and runs accessibility, focus-order, layout and contrast audits.
- CI: `fmt --check`, `clippy -D warnings`, `cargo test --workspace` (Linux + Windows), rustdoc with `missing_docs`, and `hey-style check` for the design tokens.

## Examples

`examples/counter`, `todo` and `gallery` use the public API; `prototype_monolith` is a historical monolith kept for comparison and is not developed further. `crates/hey-shell/examples` has `window`, `multi_window` and `docking`.

## Language policy

All development is in English: identifiers, comments, docs, commit messages and UI strings. Localization may be added later, with English as the primary language.
