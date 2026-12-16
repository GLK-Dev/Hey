# Roadmap

Phases 0-9 are closed and Phase 10 is mostly done (see `DEVELOPMENT_PLAN.md`). Shipped: 0.1.0 (2026-11-27), 0.2.0, 0.2.1, 0.3.0 (2026-12-02), 0.3.4 (2026-12-14), 0.3.5 (2026-12-15) and 0.3.6 (2026-12-16). This document orders the remaining work into releases; see "Release plan after 0.2.1" below. Section titles that name a version predate the releases and say where their items went. Versions follow `API_POLICY.md`: a breaking change bumps `0.y`.

## Measured targets (Windows, release, `examples/counter`)

| Target | Goal | Result |
|---|---|---|
| Input to frame, 1080p, CPU backend | <= 16 ms | 8.6 ms (typical UI) |
| Idle redraws | none | 1 frame in 14 s (event loop is `ControlFlow::Wait`) |
| Idle CPU | ~0% | 0.5-2.5% in `Process.TotalProcessorTime` samples; no redraws, so this is OS-side message and accessibility overhead |
| GPU frame, 2000 rects incl. readback (dev machine, `cargo bench -p hey-render-gpu`) | n/a | 4.1 ms at 1080p, 14.6 ms at 4K |
| Cold start to visible window | < 300 ms | 137-146 ms warm; 363 ms on the first run after a build (cold disk cache) |
| Cold start to first presented frame (`RuntimeStats::first_frame`) | < 300 ms | 38-53 ms by default: the CPU draws the first frames while the GPU starts on a background thread and takes over about 0.45 s later. GPU only (`HEY_RENDERER=gpu`): 495-518 ms, of which about 180 ms is loading Vulkan and DX12 (`wgpu::Instance::new`) and 230-265 ms choosing the adapter |

Linux (WSL2 Ubuntu with WSLg, Ryzen 9 5950X, release, `examples/counter`): first presented frame 48-54 ms on the CPU backend and 168-170 ms on the GPU backend (Mesa software path in WSLg, not representative of real GPUs); idle: 2-3 frames in 16 s (the first frame and the initial configure), then none.

Open measurement gaps: macOS numbers and Linux on real hardware. Measure with the `hey-shell/profiling` feature: the shell logs `first_frame_ms` once.

## Current status (0.3.6, 2026-12-16)

0.2.0 shipped everything in the widgets and input, text and differentiators sections below, plus most platform items: selection animation, `Toast`, theme highlight effects, colour emoji, docking, replay and time travel. 0.2.1 fixed a lint on Rust 1.100. 0.3.0 added Linux high contrast and reduced motion queries, the first-frame marker, CI doc and package gates and the release workflow. 0.3.4 shipped the desktop widget suite (`0.3.1`), 100k-row virtualization and CPU 64 px tile damage tracking (`0.3.2`), roving tab index and live-region status nodes (`0.3.3`), `#![forbid(unsafe_code)]`, geometry sanitization, `PushLayer` / `PushTransform`, full Oklab/layer layout morphing, 3-channel MSDF & spring variable typography, RTL polish, and pointer-draggable dock tabs (`0.3.4`); manual OS and screen-reader QA items remain open. Releases `0.3.5`–`0.3.9` form an additive innovation bridge (fluid optical fusion, mesh gradients, container queries, scroll-driven timelines, vector state-machine icons, procedural audio synth, `View::memo`, `NodeGraph`, streaming `A2UI` and Live DevTools Studio) leading into the `0.4.0` touch and pen input model.

## 0.1.0 release gate (open items moved to 0.7.0 and 0.8.0)

Goal: the first publishable version.

Deferred by the owner (2026-11-26): crates.io work (name check, publishing) and the final API freeze review (`0.8.0`).

- [ ] API review using the checklist in `API_POLICY.md` (final gate in `0.8.0`):
  - [x] `#![warn(missing_docs)]` in every public crate, with every public item documented (all 15 crates).
  - [x] `#[non_exhaustive]` on `UiEvent`, `MouseButton`, `DrawCmd`, `Role` and `GpuError`.
  - [x] Typed errors: `hey_shell::Error`, `hey_i18n::I18nError`.
  - [x] No `unwrap` in library code outside tests (shell runtime failures no longer panic; the remaining `expect` calls document internal invariants).
  - [x] No `taffy` / `winit` / `wgpu` / `fontdue` types in public signatures unless intended (only `GpuRenderer::new_for_window` takes a wgpu surface target, on purpose).
  - [ ] Final pre-freeze audit of Public-tier structs, builders and `Widget` extension hooks (`0.8.0`).
- [x] CI: `cargo package` dry run and `cargo doc` warnings gate (`0.3.0`).
- [ ] CI: add macOS to the build/test matrix (`0.7.0`).
- [ ] Check that the `hey-*` names are free on crates.io; reserve them if not (`0.8.0` or earlier).
- [ ] Publish in dependency order (`API_POLICY.md` tiers): `core`, `draw`, `layout`, `style`, `text`, `i18n`, `icons`, `materials`, `motion`, `render-cpu`, `render-gpu`, `widgets`, `charts`, `term`, `export`, `shell`, `test`, `agent`. Needs owner approval and a crates.io token (`0.8.0`).
- [ ] Manual QA that tests cannot cover: IME, a screen reader, `auto_theme` with a real OS switch, macOS Cmd shortcuts (`Docs/QA.md` in `0.7.0` / `0.9.0`; Ctrl+Shift+F12, minimize/restore and `HEY_VSYNC=0` were scripted on Windows in `0.3.0`).

## Everyday widgets and input (shipped in 0.2.0)

Goal: enough to build a real application.

- [x] Scroll containers (`Style::scroll`): clipping, wheel bubbling, draggable scrollbar thumb, track paging.
- [x] `List::add_keyed`: selection and scroll follow the row key across view rebuilds.
- [x] `TextInput::add_submit`: Enter callback.
- [x] DPI scale factor end to end: layout and events in logical units, `Ui::paint` returns physical pixels (`Ui::set_scale`, `DisplayList::scale_by`).
- [x] Theme loading from disk and hot reload (`Theme::from_file`, `App::watch_theme`).
- [x] Hover/press/focus crossfade for every widget (`Ui::tick`, `Ui::animating`, `DisplayList::blend`); the shell redraws every 16 ms while it runs, and otherwise sleeps until a message, a timer deadline or a cross-thread wake. Off with reduced motion.
- [x] Slice sizes: `themes.json` is the source of truth per theme (8/16/18, zeta-remastered 4/8/14).

## Platform (partly shipped in 0.2.0; open items in 0.3.0)

Goal: native feel on every OS. Needs hardware or CI runners per OS.

- [x] Windows: DWM dark title bar follows the app theme (`ShellApp::titlebar_dark`, applied at window creation and on system theme change). A DPI manifest is not needed: winit enables per-monitor DPI awareness itself.
- [ ] Manual QA: dark title bar on a light OS theme (set a dark app theme, check the caption).
- [ ] macOS: native menu bar.
- [~] Linux: `rfd` (gtk3) backend compiles; clipboard verified on Wayland and X11 (WSLg) with `arboard` `wayland-data-control`. Not verified by hand: native file dialogs and drag and drop (winit delivers `DroppedFile` on both).
- [x] Native queries for high contrast and reduced motion: done on Windows (`SystemParametersInfoW`); macOS and Linux still use the `HEY_HIGH_CONTRAST` / `HEY_REDUCE_MOTION` env flags.
- [~] Multi-window: `hey-shell` routes events per window (`WindowKey`, `take_new_windows`, `window_closed`; example `multi_window`), and the MVU `App` runtime uses it (`window_view`, `Command::open_window`). Covered by a headless test; not checked by hand on a real desktop.

## Text (shipped in 0.2.0)

Goal: correct text in every script.

- [x] Real shaping via `harfrust` inside `hey-text/layout.rs` (kerning, ligatures, Arabic joining; ADR-8). Known limits: no shaping across whitespace, `y_offset` ignored.
- [x] Bidi mirroring of brackets in RTL runs (leading neutrals take the next strong direction).
- [x] Cluster-based caret/selection in ligatures (caret and hit-testing snap to grapheme boundaries inside a ligature glyph).
- [x] Golden tests for RTL and complex scripts (`text_rtl`: Arabic joining, Hebrew, mixed directions, mirrored brackets) on bundled Noto Sans Arabic/Hebrew.

## Quality track (any release)

- [x] `cargo-fuzz` targets for the text editor and arena (`fuzz/`, nightly, run with `cargo +nightly fuzz run text_edit`).
- [x] GPU frame benchmark (`crates/hey-render-gpu/benches/gpu_frame.rs`).
- [x] `tracing` spans (`frame`, `app_draw`, `render`, `ui_paint`, `layout`) behind the optional `hey-shell/profiling` feature; Tracy or puffin attach as a `tracing` layer.
- [x] Optimise the rect rasterizer: interior pixels skip per-pixel coverage (2000 bordered chamfered rects: 70 ms to 32 ms at 1080p, 301 ms to 80 ms at 4K; output unchanged).
- [x] Linux performance baseline (WSL2 Ubuntu, Ryzen 9 5950X, release; see `DEVELOPMENT_PLAN.md`). macOS baseline still needs a Mac.

## Differentiators track (post-0.1)

Hey's unusual base is a pure display list, a byte-deterministic CPU rasterizer and a headless harness. Every item below builds on that; none needs a new renderer.

1. **Session replay (`hey-test`).** Record the timestamped `UiEvent` stream plus the app messages to a small text file. `Harness::replay(file)` reproduces a user's bug headlessly and bit-exactly, and a recording can be promoted to a golden test. Acceptance: record in the shell with a hotkey, replay in CI, identical frame hashes on Windows and Linux. **Status:** harness side done (`Recording`, `Harness::replay`, committed recording in CI). Shell hotkey done (Ctrl+Shift+F11, or `HEY_RECORD=1` from startup). App messages done: `App::record_messages` supplies a text codec, external messages (task results, timers, `MsgSender`) become `msg` lines, and `TestApp::replay` drops live external messages and injects the recorded ones, so a background result replays exactly as the user saw it.
2. **Time-travel debugging.** The MVU `Msg` log is already a replayable history; add a scrubber overlay (dev builds) that rewinds the model and re-renders any frame. Acceptance: step back 100 messages without side effects (commands are replayed from the log, not re-run). **Status:** done (`App::time_travel`, `Seek`, scrubber status bar, Ctrl+Shift+Left/Right/Home/End). It stores model snapshots rather than replaying `update`, so commands never re-run; messages arriving while rewound are dropped.
3. **Display-list inspector.** Serialize `DrawCmd` lists and the layout tree; an overlay shows the widget under the cursor, its rect, style and a11y role, and diffs two frames. Acceptance: toggled by Ctrl+Shift+F10 (Ctrl+Shift+F9 pins a diff baseline), zero cost when off.
4. **Accessibility gates as tests.** Contrast audit of themes (done: `Theme::audit_contrast`), then tree lints in `hey-test` (done: `Harness::audit` for names, 24 px targets, keyboard reachability and focus order vs reading order (sibling-wise, left-to-right); right-to-left reading order via `audit_tree_in` and the UI direction; still open: a keyboard path to every control, i.e. arrow-key navigation inside composite widgets): every interactive node has a name, minimum 24 logical px targets, a keyboard path reaches every control, focus order matches reading order. Acceptance: `Harness::audit()` returns a list; the cookbook example fails CI on a violation.
5. **Text-scale and locale matrix tests.** Run one golden scenario at 100/150/200% text scale and in LTR/RTL, and assert nothing clips or overlaps (layout overlap checker over the tree). Acceptance: the matrix is one helper call. **Status:** done. `Harness::text_scale_matrix` and `Harness::direction_matrix` nest into a 3 x 2 matrix over `audit_layout`, with Latin and Arabic labels in a test. RTL is a real layout pass: `Ui::set_direction(Direction::Rtl)` mirrors rows, padding, margins and cross-axis alignment (`Style::direction` overrides a subtree), aligns text to the right, and mirrors checkbox, radio, toggle, slider, progress bar and the vertical scrollbar. Limits: control mirroring and text alignment follow the UI direction, not subtree overrides; horizontal scroll offsets and glyph mirroring (checkmark, arrows) are not RTL-aware.
6. **Pseudo-localization.** `I18n::pseudo()` expands strings by about 40% with accents and brackets, to find truncation before translators do. Acceptance: toggled by `HEY_PSEUDO_LOCALE=1`. **Status:** done (`I18n::pseudo`, `set_pseudo`, `pseudo_localize`).
7. **Design tokens as a contract.** `themes.json` becomes validated on load (missing tokens, contrast, density ranges) and exported to CSS/Figma variables so design and code cannot drift. Acceptance: `hey-style` CLI check in CI. **Status:** done (`validate_tokens`, `export_css`, `export_figma`, `hey-style check/export`, CI step); density has fixed scales, so there is no density range to validate yet.
8. **Deterministic cross-platform screenshots as an API.** `Ui::render_png` without a window, for docs, bug reports and social cards. Acceptance: the site screenshots are generated by a test. **Status:** done (`Ui::render`, `Ui::render_png`; `site_screenshots` test writes and checks `site/assets/screenshot-*.png`).
9. **MVU multi-window and docking.** Per-window view functions in `App`, then dockable panels built on the multi-window shell. Acceptance: `multi_window` example moves to the MVU API. **Status:** multi-window half done (`App::window_view`, `Command::open_window`/`close_window`, `on_window_closed`; example moved). Docking done (`Dock`, `DockNode`, `dock_view`; example `docking`); pointer drag of tabs is left to the app.
10. **Core polish.** **Status:** `WindowConfig::min_size` and the light-theme accent contrast are done. Hafrun feedback: cross-thread `MsgSender` with loop wakeups, `Command::stream`/`after`, `App::every` and the documented wheel sign (`UiEvent::scroll_delta`) are done, and so is the `Canvas` widget (app-drawn `DisplayList` with local-coordinate input, focus and IME), and so are frame diagnostics (`Ui::stats`, `Runtime::stats`, `DisplayList::counts`), and so is a `TestApp` driver for whole MVU runtimes (`hey_test::TestApp`, `Runtime::advance_clock`), and so are system emoji/symbol/CJK fallback fonts loaded lazily (`Fonts::add_lazy`, `App::system_fonts`; IME, selection and clipboard were already in place), and so are colour emoji (`COLR` v0/v1, `CBDT`, `sbix` via `Fonts::color_glyph`, on the CPU and GPU). Still open: macOS menu bar and text-scale reader (need a Mac), vello backend evaluation.

Order: 4 (mostly done), 1, 3, 5, 6, 7, 8, 2, 9, 10.

## Release plan after 0.2.1

Each release has a goal, a scope and an acceptance check. Items left over move to the next release with a note rather than blocking it. Versions are minor bumps under `API_POLICY.md`; breaking changes stay allowed until 0.8.0.

### 0.3.0: Linux platform and release hygiene

Goal: Linux is a supported platform checked by hand, and a release is one tag push.

- [ ] Ubuntu manual QA (GNOME, Wayland and X11): `rfd` file dialogs, drag and drop of files, clipboard, multi-window, IME with ibus, `auto_theme` with a real OS switch.
- [ ] Windows manual QA: dark title bar on a light OS theme, Ctrl+Shift+F12, minimize/restore, `HEY_VSYNC=0`, IME, a Narrator/NVDA smoke test.
  - 2026-12-02, scripted (PowerShell + UI Automation, no human at the keyboard): the title bar follows the app theme (a light theme on a dark OS gives a light caption, and the reverse); minimize and restore keep the app alive and repaint it; `HEY_VSYNC=0` renders on the GPU and CPU backends; the UIA tree exposes the button, the text field and the labels, and UIA Invoke on a button runs its message. Found and fixed: light themes had a dark window background, and labels had empty UIA names.
  - 2026-12-02, scripted keyboard (guarded: keys go out only while the QA window is in front): Ctrl+Shift+F12 switches GPU to CPU and back; typing, End, Backspace work. Found and fixed: Ctrl+A/C/X/V/Z did nothing on a Russian layout.
  - Still open: IME composition, Narrator/NVDA speech, a real OS light/dark switch.
- [x] Linux native queries: high contrast and reduced motion from the XDG desktop portal (`org.freedesktop.appearance`: `contrast`, `reduced-motion`) with GNOME settings as the fallback (`high-contrast`, `enable-animations`); the `HEY_*` env flags stay as overrides.
- [x] A first-frame marker in `Runtime::stats` (`RuntimeStats::first_frame`, set by `ShellApp::presented`); cold start and idle numbers for Linux in the targets table (WSLg; real hardware still open).
- [x] CI: a `cargo doc --workspace --no-deps` gate with `RUSTDOCFLAGS=-D warnings`, and a `cargo package` dry run. Cargo resolves unpublished path dependencies from the workspace, so every library crate is packaged and built in full.
- [x] A release workflow on `v*` tags that creates the GitHub Release with notes taken from `CHANGELOG.md` (`.github/workflows/release.yml`; the tag must match the workspace version).
- [ ] macOS documented as unsupported until hardware is available (README, site, wiki).

Acceptance: every platform item above is checked or documented as unsupported, and v0.3.0 is published by the release workflow.

v0.3.0 was tagged on 2026-12-02 with the unchecked items above still open; they carry over to the next release.

### 0.3.1: widgets for real applications

Goal: a desktop tool can be built without custom widgets.

- [x] `Table`: header row, sorting, resizable columns, keyed rows, multi-select, full keyboard support.
- [x] `TreeView`: expand/collapse, keyed and lazily loaded children, arrow keys mirrored in RTL.
- [x] `MenuBar` and context menus on top of `Menu`: mnemonics, accelerators, Alt to open.
- [x] Command palette: fuzzy search over registered commands, Ctrl+Shift+P.
- [x] `Splitter`: draggable, keyboard resizable, persisted ratio.
- [x] `NumberInput` (locale formatting through `hey-i18n`) and `DatePicker`.
- [x] Every new widget ships with accessibility roles, RTL, a clean `Harness::audit`, theme highlight effects, a cookbook entry and a gallery screen.

Acceptance: `examples/explorer`, a file browser built only from library widgets, passes `Harness::audit` and the text-scale and direction matrices.

### 0.3.2: performance and large data

Goal: large data stays inside the frame budget.

- [x] Virtualized `Table`: `Table::lazy(columns, count, revision, row_fn)` reads only the visible rows and never hashes the data (painting was already limited to the visible rows).
- [x] Virtualized `List`: `List::add_lazy` reads only the visible rows.
- [x] Virtualized `TreeView`: `TreeView::cached(revision, items_fn)` builds the items only when the revision changes and never hashes them (children were already loaded on demand with `TreeItem::lazy`).
- [x] Tile damage tracking on the CPU (`hey-render-cpu`, 64 px tiles): a tile whose command sequence is unchanged keeps its pixels, the others are redrawn, pixel-identical to a full redraw. Frames with a `Material` are drawn in full (it samples the backdrop). `CpuRenderer::tile_stats()` reports the redrawn tiles.
- [ ] Deferred to `0.5.0`: scissored partial redraw on the GPU renderer (needs a retained render target and parity tests against the CPU; shared with `InkCanvas` in `0.4.3`).
- [x] Incremental line layout in `TextArea`: paragraph-level layout cache; an edit relays out only the changed paragraphs.
- [ ] Deferred to `0.5.0`: `TextArea` first layout of a 1 MB document still shapes every paragraph (O(n), once). Laying out only the paragraphs near the viewport needs estimated line counts and scroll anchoring.
- [x] A performance budget in CI (`perf` job, pull requests only): the base and the PR are benchmarked on the same runner, `.github/scripts/perf_compare.py` warns at +10% and fails at +25%, and the `counter` binary size goes to the job summary (warning above 8 MB). The GPU benchmark is not run in CI (no adapter).

Acceptance (met): a 100k-row table renders at 16 ms per frame or less on the CPU backend at 1080p (`table_100k_cpu_frame_1080p`: about 3.9 ms for paint and raster), and a partial update repaints less than half of the pixels (`only_changed_tiles_are_drawn`; `ui_cpu_partial_update_1080p`: about 1.2 ms).

### 0.3.3: accessibility completion

Goal: every control is usable from the keyboard and a screen reader.

- [x] Roving tab index (`Widget::roving`, `Roving`): a radio group is one Tab stop (the selected radio, else the first) and the arrow keys move and select, mirrored in RTL. `Tabs`, `List`, `Table`, `TreeView` and `Slider` already handled arrows inside one Tab stop. Any new composite widget joins through `Widget::roving`.
- [x] `Harness::audit` checks a keyboard path to every control (`IssueKind::KeyboardUnreachable`, from `Ui::keyboard_reachable`: Tab stops plus roving group members); the explorer test fails CI on a violation, and the cookbook shows the pattern. Skipped while a focus trap (a modal) is active.
- [~] Screen reader QA with NVDA, Narrator and Orca through AccessKit. Done: `Role::Status` nodes (the `Toast`) are exported as polite live regions, covered by a unit test. Open: a manual session with each reader (needs the readers and a person to listen; not automatable here).
- [x] Text scale read from the OS on Windows (`TextScaleFactor` in the registry) and Linux (`QT_FONT_DPI`, GNOME `text-scaling-factor`), applied at start and when the appearance poll sees a change (`hey-shell/src/os.rs`).

Acceptance: an NVDA session completes the main flows of `examples/explorer`.

### 0.3.4: layers, motion, text polish and core safety invariants

Goal: close the open items of Phase 12, compositing layers, the differentiators, and foundational safety/stability guards.

- [x] Enforce `#![forbid(unsafe_code)]` across all 14 non-FFI crates and `#![deny(unsafe_code)]` + `#![deny(clippy::undocumented_unsafe_blocks)]` in `hey-shell` (`os.rs`).
- [x] Release-mode geometry and render sanitization: guard `hey-layout`, `hey-draw` and `hey-render-cpu` against `NaN`, `±Infinity`, `0×0` or extreme dimensions, unbalanced clips, and replace remaining `Framebuffer::encode_png` `.expect()` calls with `Result`.
- [x] Non-blocking Linux OS appearance/scale queries (`gdbus`, `gsettings` in `hey-shell/src/os.rs`) on a background worker with a strict `<= 100 ms` timeout and cached fallback so a hung D-Bus portal never stalls the UI thread.
- [x] Compositing layers (`DrawCmd::PushLayer { opacity, blend }` / `PopLayer`) and 2D affine transforms (`PushTransform`: scale, rotate) in `hey-draw`, with CPU↔GPU golden parity — required so subtree opacity morphing has no internal alpha bleeding.
- [x] Layout morph of size, chamfer, colour and opacity (position is done).
- [x] Multi-channel MSDF glyphs; variable-font axes bound to springs, hover and scroll speed.
- [x] RTL: horizontal scroll offsets, glyph mirroring (checkmarks, arrows), control mirroring and text alignment for subtree direction overrides (Differentiator 5).
- [x] Pointer drag of dock tabs (Differentiator 9; generalized into full widget-to-widget Drag-and-Drop in `0.6.0`).
- [x] Shaping across whitespace and `y_offset` / mark-attachment support in `hey-text` (completing full Hebrew niqqud/cantillation and Arabic harakat placement).

Note: Touch drag and fling velocity into `Scroller` moved to `0.4.0`. The API freeze candidate (formerly numbered `0.3.5`) moved to `0.8.0` so that the tablet/touch (`0.4.x`), graphics/charts (`0.5.0`), desktop-integration (`0.6.0`) and reliability/DX (`0.7.0`) tracks can settle Public-tier APIs first.

Acceptance: every listed item has a golden or behaviour test, and the gallery shows each effect.

## Next-generation optics, choreography, pro-tools and agentic studio track (0.3.5 – 0.3.9)

All releases in `0.3.5`–`0.3.9` are strictly additive (`0.3.x` SemVer-compatible per `API_POLICY.md`) and maintain deterministic CPU↔GPU parity before `0.4.0` introduces the unified touch and pen input model.

### 0.3.5: fluid optical fusion, OKLCH mesh gradients and spatial cursor light field

Goal: elevate `hey-draw` and `hey-materials` beyond isolated glass rectangles into physically merging SDF clusters, procedural 2D OKLCH colour fields, and shared spatial illumination on both CPU and GPU.

- [x] SDF Smooth-Union Liquid-Glass Clusters (`GlassCluster` / `DrawCmd::MaterialGroup` in `hey-draw`, `hey-materials`, `hey-render-cpu` and `hey-render-gpu`): evaluate polynomial smooth-minimum union (`smin(d1, d2, k)`) across grouped chamfered/rounded optical surfaces so approaching pills, floating action buttons, dock badges and split toolbars physically stretch, bridge their Fresnel rims and refraction normals like droplets of liquid glass, and separate under spring physics.
- [x] Perceptual 2D `MeshGradient` (`DrawCmd::MeshGradient`): `N × M` Hermite/bicubic control lattice (`Point` + tangent handles + `Oklch` / `HdrColor`) interpolated in perceptual `Oklab` without grey dead-zones or raster textures, tile-cached on `CpuRenderer` and evaluated analytically in WGSL on `GpuRenderer`, with optional `Env::clock_ms()` organic phase drift (frozen automatically under `prefers-reduced-motion`).
- [x] Shared pointer-proximity spatial light field (`LightRig` in `Env` and `hey-materials`): neighbouring `GlassPanel`, `BrushedMetal` and `ChamferedCrystal` surfaces share a unified virtual cursor light source so specular edge highlights illuminate adjacent borders before pointer entry, disabled automatically in reduced-motion or low-power mode.

Acceptance: CPU↔GPU parity tests pass for `GlassCluster` smooth-union merging and 2D `MeshGradient` interpolation; `examples/gallery` showcases interactive merging glass pills, a live OKLCH mesh backdrop, and shared border illumination.

### 0.3.6: container queries, scroll-driven timelines, anchor positioning and exit choreography

Goal: declarative component-level responsiveness, scroll-linked motion, collision-free floating popovers, and exit/stagger choreography without manual coordinate math in `Model`.

- [x] Component-level Container Queries (`View::container_query` in `hey-layout` and `hey-widgets`): rebuild or switch a component's view structure from the measured logical width/height of its *enclosing parent pane* (such as a resized `Splitter` or `Dock` panel) rather than the root window size.
- [x] Declarative Scroll-Driven Timelines (`ScrollTimeline` and `ViewTimeline`): bind `Transform2D` (scale, parallax), `PushLayer` opacity, `Material` blur/refraction, and `VariableAxis` typography directly to normalized scroll progress `0.0..=1.0` or viewport entry/exit progress, deterministically and without `Msg` round-trips.
- [x] Collision-aware Anchor Positioning (`Anchor` in `Overlays`): tether popovers, hovercards, inline completion menus, and contextual toolbars to any target `Key` or `NodeId` (`BottomStart`, `TopCenter`, `TrailingStart`, etc.) with an automatic `flip -> shift -> arrow-tether` collision solver bounded by viewport and scroll-clip rects.
- [x] Exit morphing and cascade stagger (`View::morph_exit` and `Stagger` in `hey-widgets`): retain departing keyed subtrees in a non-interactive ghost layer until their exit spring (`scale + opacity`) settles, and support index-based spring stagger (`Stagger::ms(dt)`) on mounting or reordering lists and grids.

Acceptance: headless `Harness` tests verify container-query layout switching inside a `Splitter`, scroll-timeline progress determinism, anchor flip/shift at all four viewport edges, and smooth exit/stagger settling (`!ui.animating()`).

### 0.3.7: parametric vector micro-machines, magnetic reticle and procedural UI audio synth

Goal: tactile, zero-asset micro-interactions across icons, pointer reticles, and velocity-coupled sound design.

- [x] Parametric Vector Micro-Machines (`VectorMachine` in `hey-icons` and `hey-widgets`): pure-Rust state-driven vector icon rigs with animated stroke `trim_path` (`start..end` draw-on checkmarks, spinners, progress rings), `WidgetState` and `0.0..=1.0` data-bound node transforms, and spring-driven *Magic Replace* morphing between icon states (`Play <-> Pause`, `Menu <-> Close`, `Copy -> Check`).
- [x] Magnetic morphing pointer reticle (`MagneticReticle`, opt-in on toolbar/icon buttons): spatial cursor aura that smoothly wraps and pulls compact interactive icons (`2–3 px` spring parallax) on hover, bypassed automatically when `prefers-reduced-motion` is active.
- [x] Zero-asset procedural UI audio micro-synthesizer (`SoundSynth`, optional feature with 0 bytes of WAV assets): compact mathematical modal/waveguide DSP generator (glass ticks, soft mechanical detents, liquid-cluster snap tones) whose pitch and gain modulate continuously with real `Motion::velocity()` and slider step rate; silenced automatically under OS mute or `prefers-reduced-motion` (and bridged into `0.6.0`'s `SoundSink`).

Status: released in `0.3.7` (2026-12-16). `VectorPath` / `Outline` / `TrimPath` / `VectorIcon` live in `hey-icons::vector`; `VectorMachine` (toggle, spinner, progress ring, checkmark, `VectorBinding`) and `MagneticReticle` (`View::magnetic`, `Ui::set_magnetic`) in `hey-widgets`. Sound cues are opt-in (`Ui::set_sound`) and drained by the app (`Ui::drain_sound_cues`); `SoundSynth` (feature `sound`) renders them to mono PCM. Automatic cues follow the slider step rate and jump size; there is no audio device output until `0.6.0`'s `SoundSink`, and the app reports OS mute with `Ui::set_os_muted` (`Runtime::set_os_muted` for all windows). `App::on_sound` routes cues to `update`; the gallery's *Micro-Machines* tab shows all three features. Tests: `crates/hey-test/tests/micro_machines_037.rs`.

Acceptance: deterministic unit/golden tests cover `VectorMachine` `trim_path` and icon state transitions, `MagneticReticle` hit-box invariance and reduced-motion bypass, and `SoundSynth` sample determinism and auto-mute rules.

### 0.3.8: subtree view memoization, infinite NodeGraph canvas, timeline scrubber and keychords

Goal: pro-tool spatial widgets and O(1) subtree skip optimization for complex IDEs, AI workflow editors, and telemetry dashboards.

- [x] Subtree View Memoization (`View::memo(key, deps, build)`): skip invoking `build` and allocating child `View` trees altogether when `deps: impl Hash` matches the live node's memoized dependency hash, pairing with `0.3.2` CPU tile damage so localized updates in 10k-widget windows incur zero allocations on unchanged branches.
- [x] Infinite spatial `NodeGraph` and `Minimap` (`hey-widgets`): zoom/pan infinite canvas (`PushTransform` + viewport culling) with typed input/output ports, magnetic wire snapping, dual wire styles (45° chamfered industrial traces and cubic Bézier cables), marquee multi-selection, node dragging, and a live interactive `Minimap`.
- [x] Multi-track `TimelineScrubber` and `DiffView`: zoomable frame/millisecond keyframe & telemetry scrubber (reusable as a visual front-end for `App::time_travel`) plus a virtualized side-by-side and unified `DiffView` for text, code, and structured state diffs.
- [x] Multi-stroke Keychord sequences & contextual `OmniBar`: multi-key chord state machine in `Ui` (`Ctrl+K Ctrl+S`, `g g`, leader-key chord hints after a 400 ms pause) and a parameterized Raycast/Linear-style `OmniBar` with argument slots and live preview.

Status: released in `0.3.8` (2026-12-16). `View::memo(key, style, deps, build)` is on `main` (an explicit `style`, so the memo container never changes layout by surprise); the theme generation is part of the dependency hash. Bench `memo_skip_5000_nodes` (hey-widgets `frame`): ~0.7 µs. Tests: `crates/hey-test/tests/memo_038.rs`.

Keychords are on `main`: `KeyMap` / `Keychord` / `Widget::keychords`, prefix state and the 400 ms hint overlay in `Ui`; plain strokes never start a chord while a text field is focused. Tests: `crates/hey-test/tests/keychord_038.rs`. `OmniBar` / `OmniCommand` / `OmniArg` (text, number, choice, optional slots as chips, live `preview`) is on `main` too. Tests: `crates/hey-test/tests/omnibar_038.rs`. `NodeGraph` (typed ports, magnetic snapping, Bézier/chamfer wires, marquee, minimap, culling) is on `main`. Tests: `crates/hey-test/tests/node_graph_038.rs`. `TimelineScrubber` (keys, telemetry, spans, magnetic snapping, `history` preset) and `DiffView` / `TextDiff` (Myers, intra-line ranges, folds, change navigation, virtualization) are on `main`. Tests: `crates/hey-test/tests/scrubber_038.rs`, `crates/hey-test/tests/diff_038.rs`.

Acceptance: benchmark confirms `View::memo` skips unchanged 5,000-node subtrees in `< 100 µs` with zero child `View` allocations; `Harness` tests cover `NodeGraph` port wiring/panning/zooming, `TimelineScrubber` scrubbing, `DiffView` hunks, and two-stroke keychord dispatch + Escape timeout.

### 0.3.9: streaming A2UI / AG-UI generative protocol and interactive Live DevTools Studio

Goal: turn `hey-agent` and the built-in `Ctrl+Shift+F10` inspector into a streaming agentic UI runtime and live visual design studio.

- [x] Streaming `A2UI` / `AG-UI` generative UI protocol (`hey-agent`): incremental JSONL delta streaming over MCP where AI agents stream native Hey layouts (`Table`, `NodeGraph`, `GlassPanel`, forms, `VariableLabel`) token-by-token with spring mount morphing, two-way typed data-model bindings, and *Human-in-the-Loop Approval Gates* (visual `DiffView` preview overlay before an agent executes gated actions).
- [x] Interactive Live DevTools Studio (`Ctrl+Shift+F10` upgrade, feature-gated for release builds):
  - Click-to-pick widget picker with live flex-constraint & margin/padding box-model overlay, per-widget APCA `Lc` contrast badge, and real-time 64×64 dirty-tile heatmap.
  - Live **OKLCH Theme & Spring Studio**: interactive sliders for accent hue/chroma, chamfer radii, optical material IOR/dispersion, and `Spring` response/damping with 1-click JSON export to `themes.json`.
  - Visual **Time-Travel Filmstrip & Test Codegen**: scrub `App::time_travel()` snapshots on `TimelineScrubber` and export any recorded interaction sequence directly into a runnable `#[test]` using `hey-test`.

Acceptance: an end-to-end `hey-agent` test streams a multi-widget `A2UI` surface incrementally, pauses at a Human-in-the-Loop approval gate, and resumes on user confirmation; DevTools Studio round-trips a live-tuned theme to valid `themes.json` and generates a compiling `hey-test` regression snippet.

Status: released in `0.3.9` (2026-12-16). `hey_agent::A2uiSession` with `JsonlDecoder` and the MCP `a2ui_stream` tool (tests: `crates/hey-agent/tests/a2ui_039.rs`); the Studio lives in `hey-widgets` (`ui/studio.rs`, `devtools.rs`), `hey-style` (`ThemeTuning`) and `hey-shell` (`DEVTOOLS`, `devtools` feature), tests: `crates/hey-test/tests/devtools_039.rs` with a compiled golden of a generated test. The filmstrip is painted by `Ui` itself rather than a `TimelineScrubber` widget, so it works over any app regardless of its `Msg` type.

## Tablet and touch track (0.4.x)

Source of truth: `design/tablet/` (17 boards in three themes, `design-system-tokens.json`, 16 motion clips). Targets: Windows tablets and 2-in-1 devices, Linux touch screens (Wayland), then Android once `hey-shell` has a second backend. HeOS is a separate project with its own repository. The design comes from there, but this repository takes only the part any app needs: touch, pen, adaptive layout, on-screen keyboard, and tablet-sized widgets. HeOS-specific screens (lock, home, quick settings, boot) belong to the HeOS repository, which depends on Hey.

Principles:
- One widget set, three input modes (touch, pen, pointer) chosen at runtime from the last input device, as in the design (the UI switches to desktop density in 200 ms when a mouse appears).
- Gestures are recognised by the framework, not by each widget: arena-based recognisers (tap, double tap, long press, pan, fling, pinch, edge swipe) with the thresholds of the design (edge zone 24 px, swipe 80 px or 0.4 px/ms, long press 450 ms, double tap 300 ms, cancel on a 10 px move, feedback within 50 ms).
- Every touch feature gets a `hey-test` test with a synthetic multi-touch script, and a golden per theme and orientation.

### Input forward-compatibility prerequisite (done before 0.4.0)

- [x] Input enums are `#[non_exhaustive]` so touch and pen can be added without breaking callers: `UiEvent` already was, `MouseButton` is now. (`Key` is a node identifier, not input; `Modifiers` stays a plain struct, touch adds no modifiers.)

### 0.4.0: touch and pen input model

Goal: fingers and pens reach widgets as first-class input.

- [ ] `hey-core`: `PointerKind` (Mouse, Touch, Pen) and `PointerEvent` with id, position, pressure, tilt, hover distance, barrel button and eraser; multi-touch tracking by id. The shell maps `winit` touch events and pen data (Windows pointer messages for pressure and tilt, tablet protocol on Linux).
- [ ] Gesture arena in `Ui`: tap, double tap, long press, pan, fling, pinch, edge swipe, with the design thresholds as `hey-style` tokens. Conflicts resolve like an arena (a vertical pan beats a tap on a list; a splitter handle claims its drag).
- [ ] Touch scrolling: drag and fling velocity fed into `Scroller` (moved here from 0.3.4), overscroll rubber band, `PullToRefresh`.
- [ ] Long press opens the context menu as a bottom action sheet on touch (replaces right click, per the design); hover-only features such as tooltips get a persistent-label fallback.
- [ ] Touch feedback: pressed state within 50 ms.
- [ ] Palm rejection: ignore touches while a pen is in range.
- [ ] `hey-test`: `Harness::touch`, `pinch`, `swipe_from_edge`, `long_press`, driven by a virtual clock so recognisers are tested without wall-clock time.

Acceptance: `Harness` scripts reproduce every gesture of the `12-gestures` board; a list scrolls with a finger and flings; no widget has mouse-only behaviour without a touch equivalent (checked by `Harness::audit`).

### 0.4.1: adaptive layout and touch density

Goal: one UI fits a narrow window, a tablet and a desktop.

- [ ] `hey-layout`: `FlexWrap` (`Wrap`, `WrapReverse`), 2D `Grid` (`Fr`, `Auto`, `Px`, `MinMax`), relative sizing (`Dim::Percent(f32)` and `aspect_ratio`) and per-node measurement caching across frames.
- [ ] `hey-style`: import `design/tablet/design-system-tokens.json`: density profiles (Pointer 24-34 px rows; Touch 48 px targets, 56 px for primary actions, 8 px gaps, 52 px inputs, 64/72 px list rows) and the status bar, dock and sheet metrics. `hey-style check` covers the tablet tokens too.
- [ ] Window size classes (Compact below 600, Medium 600-840, Expanded 840-1200, Large above 1200, the design breakpoints) available to views; a view picks a layout per class and the framework rebuilds on a crossing.
- [ ] Adaptive containers: `NavigationSuite` (bottom bar, rail or sidebar by size class), `TwoPane` (list and detail; one pane with back navigation when compact), `BottomSheet` and `ActionSheet` (drag handle, snap points), `SafeArea` insets (status bar, camera cut-out, on-screen keyboard).
- [ ] Orientation: 1280x800 and 800x1280 reflow without losing state (rotation is a resize), animated with the layout morph from 0.3.4.
- [ ] `Harness::audit` checks touch targets: 48 px minimum and 8 px spacing in Touch mode (it already checks 24 px in Pointer mode).
- [ ] Mode switching: the shell tracks the last input device and flips density with a 200 ms morph; `HEY_INPUT_MODE=touch|pen|pointer` overrides it.

Acceptance: `examples/explorer` runs at 800x1280, 1280x800 and 1920x1080 with `audit` and `audit_layout` clean in each, across the text-scale and direction matrices, with a golden per size class.

### 0.4.2: touch widgets and text input

Goal: the widgets of the touch kit board (`11-touch-kit`) and mobile text editing.

- [ ] Touch variants through density only, not a second widget set: switches, sliders with a larger thumb, segmented control, chips with a close button, stepper, 52 px fields, list rows with swipe actions (`SwipeActions`) and a selection mode with a check column.
- [ ] `TabBar` (bottom navigation with an indicator) and `PageIndicator`.
- [ ] Text selection on touch: draggable handles, a floating edit menu (Copy, Paste, more), double tap selects a word, triple tap a paragraph, a magnifier while dragging a handle (board `08-text-editing`).
- [ ] On-screen keyboard: show and hide on focus through the platform input method (Windows touch keyboard, Wayland `text-input-v3`), insets reported to `SafeArea`, the focused field scrolled into view. A built-in `OnScreenKeyboard` widget with layouts from `hey-i18n` and a terminal row (Esc, Tab, Ctrl, Alt, arrows) for devices without a platform keyboard, kiosks and embedded targets.
- [ ] IME composition on touch (builds on the 0.2 IME work).

Acceptance: a form (text, number, date, list with swipe actions) is completed with touch only in `Harness`, including selection handles and keyboard insets; goldens in three themes.

### 0.4.3: stylus and ink

Goal: the pen boards (`13-stylus-notes`, `14-stylus-settings`).

- [ ] `hey-draw`: analytical/instanced `Polyline` / variable-width stroke primitive on CPU and GPU (shared by `InkCanvas` and `hey-charts` without waiting for `vello`).
- [ ] `InkCanvas`: pressure- and tilt-aware strokes, smoothing, stroke prediction to hide latency, eraser end, lasso with an action menu, undo.
- [ ] Hover ring (line thickness preview before contact) from the pen hover distance.
- [ ] Pen settings model: pressure curve, double-tap action, palm rejection, pen battery.
- [ ] Renderer: incremental stroke drawing. On the CPU it reuses the tile damage from 0.3.2; the GPU path draws strokes into a retained layer, which the deferred scissored redraw of 0.3.2 needs as well, so both are built together.
- [ ] Latency budget: pen to pixel under 25 ms, measured with a synthetic event timestamp in a benchmark.

Acceptance: a drawing of 10 000 strokes pans and zooms at 60 fps on the GPU; the ink latency benchmark runs in CI.

### 0.4.4: window management and the reference shell

Goal: the multitasking boards (`02`-`05`, `09`, `15`, `16`) as a reference app built on the library.

- [ ] Split view (two apps, a draggable divider, 50/50, 70/30 and 30/70 snap points) and Slide Over, built from `Splitter`, docking and multi-window.
- [ ] Edge gestures through the gesture arena (home, back, switcher, quick settings, notifications) for a kiosk or shell window; ordinary apps only get back-swipe.
- [ ] `examples/tablet-demo`: a generic multitasking app (paged grid, dock, bottom and side sheets, split panes) built only from library widgets. It is a regression suite for the framework; the HeOS shell itself lives in the HeOS repository.
- [ ] Hardware keyboard and mouse on a tablet: window frames with resizing, 34 px menu rows, the shortcut sheet on holding Super (`16-shortcuts`).
- [ ] Motion: the 16 clips of `design/tablet/motion/` (app open and close, switcher, bottom sheet, keyboard, long press, ...) as transitions on the existing spring primitives, reduced-motion aware.

Acceptance: every generic board in `design/tablet/` (touch kit, gestures, split view, text editing, stylus, keyboard and mouse) has a golden test in the three themes; `tablet-demo` passes `Harness::audit` in Touch mode.

### 0.4.5: platforms for tablets

Goal: run on real tablets.

- [ ] Windows x86 and ARM tablets: touch, pen and the touch keyboard verified by hand on a real device (needs hardware; until then the `Harness` path is the only coverage).
- [ ] Linux: touch and `text-input-v3` on a Wayland tablet or a touch laptop.
- [ ] Battery: no redraw when idle (already damage-driven), a lower frame rate for static content, and `wgpu::PowerPreference::LowPower` by default (`App::gpu_power` opt-in for `HighPerformance` so hybrid laptops do not wake the discrete GPU for standard 2D apps).

Acceptance: `counter` and `explorer` run on a physical tablet with touch input; a documented support matrix.

Decision (2026-12-06): Android is not part of 1.0. Tablets mean Windows tablets, 2-in-1 devices and Linux touch screens until 1.0; an Android backend (`android-activity`, a `wgpu` Vulkan surface, an IME and insets bridge, an APK build in CI) is listed under After 1.0 and is reconsidered when there is demand. The input model of 0.4.0 is platform-neutral, so adding it later does not change the public API.

## Graphics, desktop integration and stabilization track (0.5.0 – 1.0.0)

### 0.5.0: high-throughput graphics, fault-tolerant GPU, asset safety and data visualization

Goal: zero-allocation steady-state frames, live GPU recovery, bounded untrusted asset decoding, and design-token charts out of the box.

- [ ] Live GPU fault recovery (`hey-render-gpu` + `hey-shell`): hook `device.on_uncaptured_error` and `set_device_lost_callback` (Windows TDR, eGPU unplug, VRAM OOM) to rebuild pipelines/atlases from `Fonts` and `ImageStore` or hot-fall back to `CpuRenderer` mid-session without losing window or `Model` state.
- [ ] Disk-backed `wgpu::PipelineCache` in the user cache directory to cut repeat GPU cold-start shader compilation time, plus granular binary-size feature flags (`dialogs`, `clipboard`, `a11y`, `bundled-fonts` in `Docs/BINARY_SIZE.md`).
- [ ] Zero-allocation hot frame path & CPU SIMD/parallel tiles: reuse `DisplayList`, glyph (`SmallVec`) and GPU instance buffers across frames; vectorize 64×64 tile fill/blending for LLVM AVX2/NEON autovectorization and optional multi-threaded tile rasterization at 4K.
- [ ] Untrusted decoder `ResourceLimits` & checked arithmetic: cap dimensions, decompressed byte budgets and recursion depth across PNG (`Framebuffer::decode_png`), SVG (`hey-icons`), font/`COLR v1` (`hey-text`) and JSON loaders (`checked_mul`, zero OOM panics on decompression bombs).
- [ ] Scissored partial tile redraw on the GPU renderer (`hey-render-gpu`): retained render target with CPU↔GPU parity tests (completing the deferred item from `0.3.2` and sharing infrastructure with `0.4.3`).
- [ ] Atlas and texture memory budgets: multi-page glyph/icon atlases with LRU eviction, plus asynchronous background image decoding and LRU eviction in `ImageStore` and `hey-render-gpu`.
- [ ] Perceptual OKLCH linear, radial and sweep gradients on `DrawCmd::Rect` (CPU reference and WGSL shader).
- [ ] `hey-charts` crate implementing `design/tokens/charts.json` and `design/charts/README.md`: KPI sparkline tiles, line/area charts, bar and stacked-bar charts, heatmaps and threshold gauges across all three themes, audited for colour-vision deficiency (ΔE ≥ 8) and contrast (≥ 3:1).
- [ ] `hey-export` crate: deterministic vector export of `DisplayList` (chamfered shapes, lines, shaped glyph runs, charts) directly to clean SVG and printable PDF.
- [ ] Viewport-anchored lazy paragraph shaping for multi-megabyte documents in `TextArea` (completing the deferred item from `0.3.2`).

Acceptance: a live system-monitor / telemetry view renders `hey-charts` at 60+ fps with under 20% tile redraw and zero steady-state heap allocations on partial updates, survives a simulated GPU device loss by falling back cleanly, rejects malformed oversized PNG/SVG inputs with typed errors, and exports vector-accurate SVG.

### 0.6.0: desktop integration, rich widgets, secure agent bridge and MVU composition

Goal: large multi-screen desktop applications need no OS workarounds, custom text engines or monolithic `Msg` enums, and external control bridges are hardened by default.

- [ ] Hardened `McpTcpBridge` (`hey-agent`): restrict binding to loopback / local IPC pipes by default, require a per-session capability/bearer token, enforce bounded JSON-RPC frame sizes and read timeouts, handle slow clients without head-of-line blocking, and separate `ReadOnly` (inspect/audit) from `Interactive` (click/type/dispatch) permissions.
- [ ] Secret memory hygiene & window capture protection: `TextInput::sensitive()` zeroizes its text and undo buffers on drop, masks character readback in `AccessKit`, redacts plain text from `Recording`, `App::time_travel` and `hey-agent`, and pairs with `WindowConfig::content_protected(true)` (OS screen-capture exclusion where supported).
- [ ] Resilient background tasks (`hey-shell`): isolate panics (`catch_unwind` / channel drop-guards) in `Command::perform` and `Command::stream` so a worker crash reports an error message instead of leaving `TaskState::Loading` stuck forever, plus cooperative `CancellationToken` support on view teardown.
- [ ] Typed widget-to-widget Drag-and-Drop (`DragSource`, `DropTarget`, ghost preview, edge auto-scroll in `List`, `Table` and `TreeView`, and tearing a `Dock` tab out into a separate native OS window).
- [ ] `RichText` and styled spans (`font`, `color`, `background`, `underline`, clickable links) in `Label` and `TextArea`, plus a pluggable syntax-highlighting tokenizer trait for code and Markdown views.
- [ ] Application widgets: `VirtualGrid` (2D virtualized icon/thumbnail grid for `examples/explorer`), `ColorPicker` (OKLCH picker with live APCA contrast badge), `Popover`, `Breadcrumbs`, `Chips` / `TagInput`.
- [ ] Design-asset completion: compact Haiku HVIF vector icon decoder in `hey-icons` (`design/icons/hvif/`, 134 bundled icons without SVG parse overhead) and themed DPI-aware custom cursors (`design/cursors/`) in `hey-shell`.
- [ ] Custom frameless window chrome in `hey-shell`: native `Caption` and resize-border hit-test zones (preserving Windows Snap and keyboard window management) plus the magnetic window-link border highlight (`design/motion/window-link`).
- [ ] Desktop OS shell integration: system tray icon and menu, native OS notifications, rich clipboard (RGBA/PNG images and file URI lists), seamless per-monitor DPI transitions, and window/dock geometry persistence (`WindowState`) safe against unplugged monitors.
- [ ] Optional UI sound (`design/sounds/`) and haptic hooks (`SoundSink`, `HapticSink`), silenced automatically under OS mute or `reduce_motion`.
- [ ] MVU scaling ergonomics: `View::map` and `Command::map` for isolated sub-models, plus an optional `Future` executor bridge (`Command::future`) alongside thread-based commands.

Acceptance: `examples/explorer` gains an icon-grid mode, breadcrumbs, drag-and-drop file move and custom chamfered window chrome; unauthenticated or oversized `McpTcpBridge` frames are rejected; panicking or cancelled background tasks settle deterministically in `TestApp`.

### 0.7.0: reliability, security gates, soak testing, terminal widget and developer tooling

Goal: 24/7 soak stability, supply-chain and fuzzing CI gates, production crash diagnostics, vision accessibility gates, and complete crate documentation.

- [ ] Supply-chain & fuzzing gates: add `cargo-deny` and `cargo-audit` to `.github/workflows/ci.yml` (RustSec advisories, `GUIL 1.0` license compatibility, duplicate bans), and expand `fuzz/` targets to cover `McpServer::handle_line`, `UiPatch`, `Theme::from_json`, `Recording`, HVIF icons and `hey-text` shaping/COLR with corpus smoke runs in CI.
- [ ] 24/7 Soak & Fault-Injection suite in `hey-test`, plus CI tail-latency/allocation gates: 100k-frame headless soak test (window/modal churn, theme switches, resize, virtualized scrolling) asserting `O(1)` arena/state-store/RSS plateau, fault injection for surface loss and extreme viewports, and a custom `GlobalAlloc` test asserting bounded/zero steady-state frame allocations and `p99` frame-time budgets.
- [ ] `.heybug` Flight Recorder: bounded in-memory ring buffer of recent `UiEvent`s, external `Msg`s and environment metadata, dumped automatically via a panic hook or user report action (`sensitive` inputs redacted), replayable bit-exactly in `hey-test` and convertible into a regression `#[test]`.
- [ ] Bounded-memory `App::time_travel`: configurable memory/step cap and periodic keyframe snapshots with deterministic `update` replay between keyframes.
- [ ] Vision accessibility simulator and CI gate: protanopia, deuteranopia, tritanopia and low-acuity filters in the inspector overlay (`Ctrl+Shift+F10`) and `Harness::audit_vision` in `hey-test`.
- [ ] `hey-term` crate (`Terminal` widget): virtualized GPU/CPU monospace cell grid with ANSI/VT parser, text selection, search and OSC-8 hyperlinks, using `Theme`'s built-in 16-colour ANSI palette and bundled `JetBrains Mono`.
- [ ] Dedicated `Docs/QA.md` checklist (manual + scripted Windows, Linux Wayland/X11 and macOS matrix), macOS CI build/test job, and full architectural cross-linking across `hey-core`, `hey-layout`, `hey-draw`, `hey-shell` and `hey-test` (zero critical coverage risks in VOS).

Acceptance: 100k-frame soak test finishes with flat memory and zero leaked arena slots; `cargo-deny`, `cargo-audit` and fuzz corpus smoke tests pass in CI; a simulated panic produces a `.heybug` archive that replays bit-exactly and converts to a passing test; `hey-term` renders 10k scrollback lines at 60 fps.

### 0.8.0: API freeze candidate and crates.io publication

Goal: the Public tier (`API_POLICY.md`) is frozen, semver-checked in CI and published on crates.io.

- [ ] Sign-off of the `API_POLICY.md` review checklist across all Public and Backend tier crates; deprecate instead of removing in the Public tier from `0.8.0` onward.
- [ ] Explicit `rust-version` MSRV policy pinned and tested in CI.
- [ ] `cargo-semver-checks` enabled in CI against the `0.8.0` baseline.
- [ ] Complete documentation sync: rustdoc examples on all main types, `COOKBOOK.md`, `GETTING_STARTED.md`, `wiki` and `site`.
- [ ] crates.io: verify/reserve `hey-*` names and publish workspace crates in dependency order (needs owner approval and a crates.io token).

Acceptance: `cargo-semver-checks` and MSRV gates pass in CI, and every supported library crate is published.

### 0.9.0 and 1.0.0

- **0.9.0** is the release candidate: bug fixes, manual OS and screen-reader QA closure (`Docs/QA.md`), performance polish and documentation only; zero breaking changes in the Public tier.
- **1.0.0** follows when the criteria below hold, after two consecutive minor releases (`0.8.0` and `0.9.0`) without breaking changes in the Public tier.

OPEN QUESTION: Is a GitHub-hosted macOS runner enough to list macOS as supported without local hardware for manual QA?

OPEN QUESTION: Should crates.io publishing happen at 0.8.0 as planned, or earlier to reserve the names?

## 1.0 criteria

- The review checklist in `API_POLICY.md` passes for all Public-tier crates (`hey-core`, `hey-layout`, `hey-style`, `hey-motion`, `hey-i18n`, `hey-widgets`, `hey-shell`, `hey-test`).
- All items of `0.3.0`–`0.8.0` are done or explicitly moved to After 1.0 with a note; platform items are verified via `Docs/QA.md` or documented as unsupported (macOS manual QA until hardware is available).
- Two consecutive minor releases (`0.8.0` and `0.9.0`) ship without breaking changes in the Public tier.

## After 1.0

- Phase 13: `vello` / `vello_hybrid` rich compute-vector path, 2.5D spatial transforms, `DrawCmd::CustomPass` for embedded `wgpu` 3D viewports and zero-copy external video sinks.
- Phase 15: `hey-remote`, networked `DisplayList` delta streaming (WebSocket / WebTransport QUIC) and collaborative multi-cursor overlays.
- Phase 16 developer experience (beyond `0.3.9`'s Live DevTools Studio): reactive signals on top of MVU, ergonomic `ui!{}` macro, live hot-reload of Rust view literals and custom WGSL material shaders, and a 3D exploded layer / GPU overdraw profiler.
- Phase 16 massive-scale spatial & universal targets (beyond `0.3.8`'s `NodeGraph`): GPU-instanced level-of-detail clustering for 50k+ canvas nodes; `wasm32` + WebGPU browser target; mobile backends (Android first, see the `0.4.x` tablet track, then iOS).
- Sandboxed plugin UI extensions: third-party WASI/IPC plugins emitting validated `UiPatch` trees rendered natively by the host at 120 fps.
- macOS native menu bar, text-scale reader and manual QA once local Mac hardware is available.

Docking and the devtools inspector, once planned for after 1.0, are already done (see the Differentiators track above).
