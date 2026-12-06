# Roadmap

Phases 0-9 are closed and Phase 10 is mostly done (see `DEVELOPMENT_PLAN.md`). Shipped: 0.1.0 (2026-11-27), 0.2.0, 0.2.1 and 0.3.0 (2026-12-02). This document orders the remaining work into releases; see "Release plan after 0.2.1" below. Section titles that name a version predate the releases and say where their items went. Versions follow `API_POLICY.md`: a breaking change bumps `0.y`.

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

## Current status (0.3.0, 2026-12-02)

0.2.0 shipped everything in the widgets and input, text and differentiators sections below, plus most platform items: selection animation, `Toast`, theme highlight effects, colour emoji, docking, replay and time travel. 0.2.1 fixed a lint on Rust 1.100. 0.3.0 added Linux high contrast and reduced motion queries, the first-frame marker, CI doc and package gates and the release workflow; its manual QA items are still open (see below). Open items from the sections below are carried into the release plan.

## 0.1.0 release gate (open items moved to 0.3.0 and 0.8.0)

Goal: the first publishable version.

Deferred by the owner (2026-11-26): crates.io work (name check, `cargo package` CI gate, publishing). Development continues with 0.2; these items stay open.

- [ ] API review using the checklist in `API_POLICY.md`:
  - [x] `#![warn(missing_docs)]` in every public crate, with every public item documented (all 15 crates).
  - [x] `#[non_exhaustive]` on `UiEvent`, `DrawCmd`, `Role` and `GpuError`.
  - [x] Typed errors: `hey_shell::Error`, `hey_i18n::I18nError`.
  - [x] No `unwrap` in library code outside tests (shell runtime failures no longer panic; the remaining `expect` calls document internal invariants).
  - [x] No `taffy` / `winit` / `wgpu` / `fontdue` types in public signatures unless intended (only `GpuRenderer::new_for_window` takes a wgpu surface target, on purpose).
- [ ] Check that the `hey-*` names are free on crates.io; reserve them if not.
- [ ] CI: add macOS to the matrix; add a `cargo package` check and a `cargo doc` warnings gate.
- [ ] Publish in dependency order: core, draw, layout, style, text, i18n, icons, render-cpu, render-gpu, widgets, shell, test. Needs owner approval and a crates.io token.
- [ ] Manual QA that tests cannot cover: Ctrl+Shift+F12, minimize/restore, `HEY_VSYNC=0`, IME, a screen reader, `auto_theme` with a real OS switch, macOS Cmd shortcuts.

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
- [ ] Deferred to a later milestone: scissored partial redraw on the GPU renderer. It needs a retained render target and parity tests against the CPU on a real adapter, which CI does not have.
- [x] Incremental line layout in `TextArea`: paragraph-level layout cache; an edit relays out only the changed paragraphs.
- [ ] Deferred to a later milestone: `TextArea` first layout of a 1 MB document still shapes every paragraph (O(n), once). Laying out only the paragraphs near the viewport needs estimated line counts and scroll anchoring.
- [x] A performance budget in CI (`perf` job, pull requests only): the base and the PR are benchmarked on the same runner, `.github/scripts/perf_compare.py` warns at +10% and fails at +25%, and the `counter` binary size goes to the job summary (warning above 8 MB). The GPU benchmark is not run in CI (no adapter).

Acceptance (met): a 100k-row table renders at 16 ms per frame or less on the CPU backend at 1080p (`table_100k_cpu_frame_1080p`: about 3.9 ms for paint and raster), and a partial update repaints less than half of the pixels (`only_changed_tiles_are_drawn`; `ui_cpu_partial_update_1080p`: about 1.2 ms).

### 0.3.3: accessibility completion

Goal: every control is usable from the keyboard and a screen reader.

- [x] Roving tab index (`Widget::roving`, `Roving`): a radio group is one Tab stop (the selected radio, else the first) and the arrow keys move and select, mirrored in RTL. `Tabs`, `List`, `Table`, `TreeView` and `Slider` already handled arrows inside one Tab stop. Any new composite widget joins through `Widget::roving`.
- [x] `Harness::audit` checks a keyboard path to every control (`IssueKind::KeyboardUnreachable`, from `Ui::keyboard_reachable`: Tab stops plus roving group members); the explorer test fails CI on a violation, and the cookbook shows the pattern. Skipped while a focus trap (a modal) is active.
- [~] Screen reader QA with NVDA, Narrator and Orca through AccessKit. Done: `Role::Status` nodes (the `Toast`) are exported as polite live regions, covered by a unit test. Open: a manual session with each reader (needs the readers and a person to listen; not automatable here).
- [x] Text scale read from the OS on Windows (`TextScaleFactor` in the registry) and Linux (`QT_FONT_DPI`, GNOME `text-scaling-factor`), applied at start and when the appearance poll sees a change (`hey-shell/src/os.rs`).

Acceptance: an NVDA session completes the main flows of `examples/explorer`.

### 0.3.4: motion and text polish

Goal: close the open items of Phase 12 and the differentiators.

- [ ] Layout morph of size, chamfer, colour and opacity (position is done).
- [ ] Touch drag and fling velocity fed into `Scroller` (moved to 0.4.0).
- [ ] Multi-channel MSDF glyphs; variable-font axes bound to springs, hover and scroll speed.
- [ ] RTL: horizontal scroll offsets, glyph mirroring (checkmarks, arrows), control mirroring and text alignment for subtree direction overrides (Differentiator 5).
- [ ] Pointer drag of dock tabs (Differentiator 9).
- [ ] Shaping across whitespace and `y_offset` support.

Acceptance: every listed item has a golden or behaviour test, and the gallery shows each effect.

### 0.3.5: API freeze candidate

Goal: the Public tier is ready to be frozen.

- [ ] Sign-off of the `API_POLICY.md` checklist for `hey-core`, `hey-style`, `hey-layout`, `hey-widgets` and `hey-shell`; deprecate instead of removing from here on.
- [ ] `cargo-semver-checks` in CI.
- [ ] Complete docs: rustdoc examples on the main types, cookbook, wiki and site in sync.
- [ ] A tested MSRV policy in CI.
- [ ] crates.io: name check and publishing in dependency order (needs owner approval and a token).

Acceptance: semver checks pass in CI and every public crate is published.

## Tablet and touch track (0.4.x)

Source of truth: `design/tablet/` (17 boards in three themes, `design-system-tokens.json`, 16 motion clips). Targets: Windows tablets and 2-in-1 devices, Linux touch screens (Wayland), then Android once `hey-shell` has a second backend. HeOS is a separate project with its own repository. The design comes from there, but this repository takes only the part any app needs: touch, pen, adaptive layout, on-screen keyboard, and tablet-sized widgets. HeOS-specific screens (lock, home, quick settings, boot) belong to the HeOS repository, which depends on Hey.

Principles:
- One widget set, three input modes (touch, pen, pointer) chosen at runtime from the last input device, as in the design (the UI switches to desktop density in 200 ms when a mouse appears).
- Gestures are recognised by the framework, not by each widget: arena-based recognisers (tap, double tap, long press, pan, fling, pinch, edge swipe) with the thresholds of the design (edge zone 24 px, swipe 80 px or 0.4 px/ms, long press 450 ms, double tap 300 ms, cancel on a 10 px move, feedback within 50 ms).
- Every touch feature gets a `hey-test` test with a synthetic multi-touch script, and a golden per theme and orientation.

### 0.3.5 prerequisite (before the API freeze)

- [x] Input enums are `#[non_exhaustive]` so touch and pen can be added after the freeze: `UiEvent` already was, `MouseButton` is now. (`Key` is a node identifier, not input; `Modifiers` stays a plain struct, touch adds no modifiers.)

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
- [ ] Battery: no redraw when idle (already damage-driven), a lower frame rate for static content, GPU power preference.

Acceptance: `counter` and `explorer` run on a physical tablet with touch input; a documented support matrix.

Decision (2026-12-06): Android is not part of 1.0. Tablets mean Windows tablets, 2-in-1 devices and Linux touch screens until 1.0; an Android backend (`android-activity`, a `wgpu` Vulkan surface, an IME and insets bridge, an APK build in CI) is listed under After 1.0 and is reconsidered when there is demand. The input model of 0.4.0 is platform-neutral, so adding it later does not change the public API.

and 0.3.5 after that release

more releases will follow to fix bugs and improve the framework
more innovative ideas and features will be added in future releases
more os platform support will be added in future releases
more examples will be added in future releases
more tutorials will be added in future releases
more documentation will be added in future releases
more tests will be added in future releases
more performance improvements will be added in future releases
more accessibility improvements will be added in future releases
more documentation will be added in future releases
more language support will be added in future releases
more font support will be added in future releases
full hebrew support will be added in future releases
full arabic support will be added in future releases



### 0.9.0 and 1.0.0

- 0.9.0 is the release candidate: fixes and docs only.
- 1.0.0 follows when the criteria below hold, after two consecutive minor releases without breaking changes in the Public tier.

OPEN QUESTION: Is a GitHub-hosted macOS runner enough to list macOS as supported without local hardware for manual QA?

OPEN QUESTION: Should crates.io publishing happen at 0.8.0 as planned, or earlier to reserve the names?

## 1.0 criteria

- The review checklist passes for `hey-core`, `hey-style`, `hey-layout`, `hey-widgets`, `hey-shell`.
- All items of 0.3.0-0.8.0 done or moved to After 1.0 with a note; platform items done or documented as unsupported (macOS until hardware is available).
- Two consecutive minor releases without breaking changes in the Public tier.

## After 1.0

- Phase 13: `vello` rich vector path, 2.5D transforms, `DrawCmd::CustomPass` for embedded `wgpu` viewports.
- Phase 16 developer experience: reactive signals, a `ui!{}` macro, live reload of views and shaders, a DevTools studio.
- Phase 16: `InfiniteCanvas` with 50k+ nodes; wasm with WebGPU, then mobile (Android backend first, see the tablet track).
- Phase 15: `hey-remote`, a networked `DisplayList`.
- macOS menu bar, text-scale reader and manual QA once a Mac is available.

Docking and the devtools inspector, once planned for after 1.0, are already done (see the Differentiators track above).
