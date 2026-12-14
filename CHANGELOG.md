# Changelog

All notable changes are documented here. The format is based on [Keep a Changelog](https://keepachangelog.com/), and the project follows [Semantic Versioning](https://semver.org/) (see `Docs/API_POLICY.md`).

## [Unreleased]

## [0.3.4] - 2026-12-14

### Fixed
- The CPU renderer panicked (`min > max` in `clamp`) when a command with a solid interior lay entirely outside its clip rectangle, for example a filled rectangle to the right of a narrow clip. Such a command now draws nothing.
- `Checkbox`, `Radio` and `Toggle` rows were about 17 px high, below the 24 px pointer target that `Harness::audit` requires. They now measure at least 24×24 logical px.
- Edit shortcuts (Ctrl+A, C, X, V, Z, Y) did nothing on non-Latin keyboard layouts such as Russian: the shell named keys by their layout character (Ctrl+ф). With Ctrl or Logo held, a key whose character is not ASCII is now named by its physical letter or digit; Latin layouts such as AZERTY keep their logical keys.

### Changed
- `MouseButton` is `#[non_exhaustive]`, so extra buttons (back, forward, pen barrel) can be added without a breaking change. Code outside `hey-core` that matches on it needs a wildcard arm.
- CI: a `perf` job on pull requests benchmarks the base and the PR back to back (`hey-layout`, `hey-widgets`), warns when a benchmark is more than 10% slower, fails above 25%, and reports the size of the `counter` binary.
- `TextArea` lays out text paragraph by paragraph and keeps the layouts: an edit lays out only the paragraphs that changed, and painting, hit-testing and selection touch only the lines on screen. Editing a large document no longer relays out all of it on every keystroke, click or frame.
- `List` ignores keys pressed with Alt, as the new `Table`, `TreeView` and `Splitter` do. Alt combinations reach menu and app shortcuts even while the list has focus.
- Faster cold start with the default renderer choice: a window opens on the CPU renderer and the GPU renderer is built on a background thread, then takes over (first frame about 40 ms instead of about 500 ms on Windows). If the background renderer cannot present to the window, the shell creates a window renderer as before. `HEY_RENDERER=gpu` and `HEY_HDR=1` keep creating the GPU renderer up front.

### Added
- Offscreen compositing layers (DrawCmd::PushLayer { opacity, blend } / PopLayer, BlendMode) and 2D affine transforms (DrawCmd::PushTransform / PopTransform, Transform2D) with CPU↔GPU parity, #![forbid(unsafe_code)] across all 14 non-FFI crates, release-mode NaN/±Inf/extreme-dimension sanitization (Framebuffer::try_encode_png), and non-blocking <= 100 ms Linux gdbus/gsettings OS probes.
- Multi-channel 3-colour Chlumský MSDF glyphs (`GlyphMsdf`, `Fonts::msdf`) on CPU and GPU (`Rgba8Unorm` atlas with `median(r, g, b)` reconstruction), dynamic variable-font instances (`Fonts::varied`), and spring-driven variable typography (`VariableLabel`, `VariableAxis`, `Env::scroll_speed`) bound to hover, press, and scroll speed.
- Cross-whitespace paragraph shaping and vertical `GPOS` mark positioning (`PlacedGlyph::y_offset`) in `hey-text`, completing Hebrew niqqud/cantillation and Arabic harakat placement.
- Full layout morphing (`View::morph`, `View::morph_opacity`, `View::morph_from_opacity`) of size, chamfer, perceptual `Oklab` surface colour (`Animatable for hey_core::Oklab`), and isolated group opacity (`DrawCmd::PushLayer` / `PopLayer`).
- Complete RTL polish: horizontal scrollbar thumb anchoring/dragging/paging and wheel offsets in RTL, mirrored checkmarks (`Checkbox`, `Menu`), `Dropdown` chevrons, directional icons (`Icon::add_directional`), and subtree `Style::direction` overrides (`Env::effective_direction`).
- Interactive pointer drag-and-drop of dock tabs (`dock_view_interactive`, `DockEvent`, `Dock::apply`) with live drop-zone previews (`Center`, `Left`, `Right`, `Top`, `Bottom`) and a floating ghost tab pill.- A `Toast` and any other status node reach screen readers as a polite live region, so the message is announced without moving focus.
- `Harness::audit` also reports `IssueKind::KeyboardUnreachable`: a focusable control that neither Tab nor the arrow keys of a roving group reach. `Ui::keyboard_reachable` and `Ui::focus_trapped` support it; `audit_keyboard` is the lint on its own.
- Roving tab index: a `Radio` group is a single Tab stop, and the arrow keys move the choice (Left and Right swap in right-to-left layouts). New `Widget::roving` and `Roving` let other composite widgets do the same.
- `TreeView::cached(revision, items_fn)`: a tree whose items are built only when the revision changes, so a large tree is not hashed on every rebuild.
- Benchmarks `table_100k_cpu_frame_1080p` and `ui_cpu_partial_update_1080p`.
- `CpuRenderer` tile damage tracking: a frame redraws only the 64 px tiles whose drawing commands changed since the previous frame, with pixels identical to a full redraw. `CpuRenderer::tile_stats()` reports how many tiles were drawn, `tile_damage = false` turns it off and `invalidate()` forgets the last frame. Frames with a `Material` are always drawn in full.
- `List::add_lazy(ui, parent, count, row_fn, width, rows, on_select)`: a list whose rows are produced on demand; only the rows on screen are read. Rows are identified by index.
- `Table::lazy(columns, count, revision, row_fn)`: a table whose rows are produced on demand. Only the rows on screen are read, and the view is rebuilt only when `count` or `revision` changes, so a million rows cost no memory and no hashing.
- `Table`: a virtualised grid with a header row, click and keyboard sorting (`TableEvent::Sort`, with the app doing the sorting), resizable columns (drag, or Ctrl+Left/Right), numeric columns, keyed rows that keep the selection across rebuilds, multi-select (Ctrl, Shift, Ctrl+A), type-ahead and `TableEvent::Activate`. It is mirrored in right-to-left layouts.
- `TreeView` and `TreeItem`: keyed items, expand and collapse, children loaded on demand (`TreeItem::lazy` and `TreeEvent::Expand`), type-ahead, and arrow keys that swap in right-to-left layouts. Expand state and selection survive rebuilds. When `TreeView::selected` changes, the selection moves and the item's ancestors expand.
- `MenuBar`, `ContextMenu` and `MenuItem`: Alt mnemonics (`&File`), Alt or F10 to enter the bar, accelerators (`Shortcut::parse("Ctrl+Shift+C")`) that fire from anywhere in the window, check marks, disabled items and separators. Context menus open on right click, Shift+F10 or the Menu key.
- `CommandPalette`: opens on Ctrl+Shift+P or F1 and fuzzy-matches the same `MenuItem`s (`fuzzy_score`), showing their shortcuts.
- `Splitter`: two panes with a handle you can drag or move with the keyboard. It reports the ratio to the app and has `limits`.
- `NumberInput`: formats and parses in the UI locale, clamps to a range, rounds to a set number of decimals, has stepper buttons and arrow, Shift+arrow and Page keys, and reverts invalid text. Accessibility role `SpinButton`.
- `DatePicker` and `Date`: a date field with a calendar popup (F4, Alt+Down or click), the locale's first weekday and month names, a min/max range, keyboard navigation by day, week, month and year, and RTL mirroring. `Date` provides calendar arithmetic for years 1 to 9999.
- `hey-i18n`: `parse_number` (the inverse of `format_number`), `first_weekday`, `month_names` and `weekday_names`.
- `examples/explorer`: a file browser built only from library widgets (menu bar, command palette, number and date filters, a lazy folder tree and a sortable file table in a splitter, a context menu). Its tests run it on an in-memory disk and check `Harness::audit` and `audit_layout` at 100, 150 and 200 % text scale in both directions.
- Gallery: Data (tree and table in a splitter), Commands (menu bar, context menu, palette) and Values (number and date) tabs.
- `GpuRenderer::new_detached` (a renderer without a window in `Bgra8Unorm`, the format window surfaces offer most widely) and `GpuRenderer::attach_window` (moves it onto a window, keeping its device and pipelines). `read_pixels` returns RGBA for both formats.

## [0.3.0] - 2026-12-02

### Fixed
- An `App` with a light theme showed a dark window background: the shell cleared every frame to `WindowConfig::clear` (dark by default) whatever the theme. The window now clears to the theme's `palette.desktop` and follows theme switches (`auto_theme`); an explicit `clear` passed to `App::window` still wins. New `ShellApp::clear_color` hook, with a default.
- Screen readers read `Label` text as an empty name: AccessKit names static text from its value, not its label. The shell now passes label text as the value of `Role::Label` nodes (Windows UIA and Linux AT-SPI).

### Changed
- `RuntimeStats` has a new public field, `first_frame`; code that builds it with a struct literal needs the field.

### Added
- `RuntimeStats::first_frame`: time from `App::new` until the shell presented the first frame (cold start), logged once as `first_frame_ms` under the `profiling` feature. Set through the new `ShellApp::presented` hook, which has a default and is called after every successful present.
- CI: a rustdoc warnings gate and a `cargo package` dry run of every library crate. A release workflow creates the GitHub Release for a `v*` tag from the matching `CHANGELOG.md` section.
- Linux: high contrast and reduced motion are read from the OS. `hey-shell` asks the XDG desktop portal (`org.freedesktop.appearance` `contrast` and `reduced-motion`) and falls back to GNOME settings (`org.gnome.desktop.a11y.interface high-contrast`, `org.gnome.desktop.interface enable-animations`). The queries run through `gdbus` and `gsettings`, so no D-Bus dependency is added; `HEY_HIGH_CONTRAST` / `HEY_REDUCE_MOTION` still force the flags on.

## [0.2.1] - 2026-12-02

### Fixed
- Builds cleanly with `clippy -D warnings` on Rust 1.100: `List` paint iterates its visible rows instead of indexing them (`needless_range_loop`). No behaviour change.

## [0.2.0] - 2026-12-02

### Fixed
- Default-ignorable characters (ZWJ, ZWSP, word joiner, variation selectors such as VS16, tags) no longer split a run or fall back to `.notdef`: `hey-text` keeps them in the run of their base character, so `a` + ZWJ + `b` or an emoji with VS16 no longer shows tofu.
- Text scale applied after the first build (system `TextScaleFactor` at window creation, or a live change) left widgets sized for 100%: `Ui::reconcile` kept leaves whose props were unchanged. A size-affecting `set_theme` (font size or scale) now rebuilds leaves, with state and focus carried over; a dark/light switch still keeps them.

### Changed
- `Command` has two new variants (`Stream`, `After`); exhaustive matches on it need new arms. `ShellApp::pending` no longer keeps the loop polling for `watch_theme` or for background tasks when a waker is installed: the shell now sleeps until a message, a timer deadline (`ShellApp::next_wake`) or an animation. `App::watch_theme` checks the file on a 250 ms deadline instead of on every tick.
- Every public item in all crates has rustdoc, and each crate enables `#![warn(missing_docs)]`, so CI (`clippy -D warnings`) rejects undocumented public API.
- The light theme accent is darker (`#C47400`), so it passes the 3:1 contrast audit on the panel and keeps 4.5:1 for text on accent. `builtin_themes_pass_contrast_audit` now requires an empty result for the light theme; the site screenshots were regenerated.

### Added
- Theme highlight tokens in `hey-style`: `Theme::highlight` (`Highlight`, loaded from the `highlight` key of `themes.json`) with `HoverStyle` (`Fill`, `Sweep`, `Glow`, `Gloss`), `FocusStyle` (`Ring`, `Contract`, `Blink`, `Double`), `SelectStyle` (`Instant`, `Slide`, `Step`, `Blink`), `WaitStyle` (`Segment`, `Trail`, `Stripes`) and `NotifyStyle` (`Fade`, `Slide`, `Scan`, `Instant`) plus their durations. `Theme::reduced_motion` zeroes them. `Easing::Steps(n)` and `steps(n)` in tokens.
- Per-theme hover and focus effects in `Ui`: a 45° sweep (RTL-aware), a blurred glow or a top gloss on the hovered control; a contracting, blinking or double focus ring. `Fill` and `Ring` keep the previous look.
- `ProgressBar::indeterminate` and `ProgressBar::set_indeterminate`: a looping bar in the theme's wait style (a sweeping segment, a stepped fading trail or drifting stripes clipped to the track), mirrored in RTL and still under reduced motion. `ProgressBar::set` switches back. `Ui::looping` reports loops, which keep `animating` true but are not transitions.
- Selection animation in `List` and `Tabs` (slide, step with a flash, or one blink), driven by `Env::clock_ms`. The first paint never animates and a move survives a view rebuild. `Tabs` now mirror in RTL, including arrow keys and hit testing.
- `Toast::show(ui, text) -> OverlayId`: a notice in the bottom trailing corner with the theme's entrance (slide and fade, scan, or instant with a blinking strip). `Role::Status` is new and maps to `AkRole::Status` and the agent tree (`"status"`, alias `"toast"`).
- Colour emoji: `Fonts::color_glyph(font, glyph, size_px)` returns a cached straight-RGBA `GlyphImage` for glyphs with colour data: `COLR` v0 layers, `COLR` v1 paint graphs (solid, linear, radial and sweep gradients, transforms, clips, Porter-Duff composites, multiply and screen) and `CBDT`/`sbix` PNG or BGRA strikes, scaled from the nearest strike. The CPU and GPU renderers draw such glyphs in their own colours from `DrawCmd::Text` (the run colour only contributes its alpha), whole-pixel placed, also above the GPU SDF threshold; the GPU keeps them in an RGBA atlas with a parity test against the CPU. The system fallback list now puts Apple Color Emoji first on macOS and Noto Color Emoji before the outline-only Noto Emoji on Linux.
- Right-to-left layout: `hey_layout::Direction` with `LayoutTree::set_direction`, `direction` and `direction_of`, and `Style::direction` to override a subtree. RTL lays out as LTR and mirrors each child inside its parent, so rows start at the right edge, start padding and margins become right insets, and cross-axis `Start` means right. `Ui::set_direction` / `Ui::direction` switch the whole UI (`Env::rtl`, `Env::flip` for custom widgets): text aligns right, labels sit left of checkbox, radio and toggle boxes, sliders and progress bars run from the right (arrow keys follow the visual direction), and vertical scrollbars move to the left edge. Map `Localizer::direction()` to it in the app.
- `Harness::direction_matrix` runs a check in LTR and RTL (nests inside `text_scale_matrix`); `audit_tree_in` and `Harness::audit` check focus order against right-to-left reading order when the UI is RTL.
- `hey-motion` crate (Phase 12): analytic damped springs (`Spring`, `Spring::from_response`), `Motion<T>` for `f32`, `Point`, `Size` and `Rect` that keeps its velocity when the target changes mid-flight, exponential `Decay`, `rubber_band` and `Scroller` (drag with rubber-banded overscroll, fling with friction, spring back to the bounds). Motion snaps to the target at rest, so settled frames are byte-identical.
- `Ui::set_smooth_scroll(true)`: wheel and track scrolling in `Style::scroll` containers glide with a spring and keep momentum across wheel ticks; off (the default) or with reduced motion the offset jumps as before.
- Layout morphing by key: `View::morph()` makes a keyed node glide from its old to its new position when the layout moves it, including to another parent (shared-element transition). Only position is animated (not size, chamfer, colour or opacity); off with reduced motion. `DisplayList::translate_from(start, dx, dy)` moves the commands from an index onward.
- Variable-font instances: `Fonts::axes` lists a face's design axes (`FontAxis`), `Fonts::add_instance(font, &[FontVariation])` registers a named-axis instance (`wght`, `wdth`, `opsz`, `slnt`, ...) as its own font id. Instances shape through harfrust with the variation coordinates and rasterize from varied outlines (deterministic coverage rasterizer); default faces still go through fontdue, so existing goldens are unchanged.
- Glyph distance fields: `Fonts::sdf(font, glyph)` builds and caches a `GlyphSdf` (one field per glyph at `SDF_EM_PX` with an `SDF_SPREAD` pixel spread, 128 = outline), for default faces and instances alike.
- GPU SDF text: runs at 48 px and larger are drawn from a second R8 atlas of glyph distance fields with fractional placement, so one field serves every size. `GpuRenderer::set_sdf_text(Some(min_px))` changes the threshold; `None` keeps the bitmap path, which matches the CPU renderer pixel for pixel. Multi-channel MSDF is not done yet.
- Session replay records app messages: `App::record_messages(encode, decode)` gives the runtime a text codec, and messages from outside the UI (task results, timers, `MsgSender` sends, window-close) are written as `msg` lines (`Entry::Msg`, `Recording::push_msg`). Messages from UI events and `Command::Msg` are not recorded: replay re-derives them. `TestApp::start_recording`/`stop_recording`/`checkpoint`/`replay`/`replay_file` record and replay whole MVU apps; during replay the runtime drops live external messages and injects the recorded ones (`Runtime::set_replaying`, `Runtime::inject_msg`). The shell hotkey (Ctrl+Shift+F11) and `HEY_RECORD=1` capture messages too.
- `hey-agent` crate (Phase 14): `SemanticTree` and `TargetSelector` (`key:`, `label:`, `role:` and `a11y:` selectors) over the widget tree, `AgentHost`/`RuntimeAgent` to drive an MVU runtime by semantics, an MCP JSON-RPC server over stdio and TCP (`McpServer`, `McpTcpBridge`, feature `mcp`), validated generative UI (`UiPatch`, `GenerativeCard`, `GenerativeDeck`, `TrustMeta`) and self-healing replay (`SemanticRecording`, `SelfHealingRunner`).
- Perceptual colour: `hey_core` Oklab/Oklch conversions, APCA contrast and `HdrColor`; `Theme::audit_apca` and `Theme::from_accent_oklch`.
- Optical materials: `DrawCmd::Material` with `OpticalMaterial` (SDF shapes, refraction, Fresnel rim), rendered by the CPU renderer (Fast/Exact quality) and a GPU shader with parity tests; the `hey-materials` crate adds presets (Liquid Glass, Chamfered Crystal, Brushed Metal, Neon Edge), accessibility/eco adaptation and the pointer-reactive `GlassPanel`. The GPU renderer can target `Rgba16Float` (`HEY_HDR=1`, `GpuRenderer::read_pixels_hdr_f32`). The gallery example has an Optics tab.
- Focus-order lint in `Harness::audit` / `audit_tree` (`IssueKind::FocusOrder`): within each container, sibling groups with Tab stops must be reached top to bottom, then left to right. Two-column forms filled column by column pass; overlapping and zero-sized siblings are skipped; reading order is left-to-right only.
- System fallback fonts for emoji, symbols and CJK: `Fonts::add_lazy` registers a font file that is read and parsed on the first lookup that reaches it (a missing file acts as a font without glyphs), `Fonts::is_loaded` reports it, `hey_text::system_fallback_paths` lists the installed OS fonts (Segoe UI Emoji/Symbol, Microsoft YaHei, Yu Gothic, Malgun Gothic and SimSun on Windows; Apple Symbols, PingFang, Hiragino and Apple SD Gothic Neo on macOS; Noto Emoji, DejaVu Sans, Noto Sans CJK, WenQuanYi and Droid Sans Fallback on Linux) and `Fonts::add_system_fallbacks` appends them. `App::system_fonts(bool)` (default on) adds them after the app fonts; turn it off for byte-identical output across machines.
- `hey_test::TestApp`: drives a whole MVU `Runtime` headlessly with a fixed viewport. `send`/`click_at`/`click_label`/`type_text`/`key` dispatch events and run `update`; `settle()` waits for background tasks (`Command::perform`/`stream`), applies their messages and finishes animations, with a timeout; `advance(d)` fires `Command::after` and `App::every` timers without sleeping; `find(label)` looks widgets up in the accessibility tree; `render`, `frame_hash`, `screenshot` and `stats` snapshot the result. `Runtime::advance_clock` shifts the timer clock and `Runtime::tasks_in_flight` counts running background tasks.
- Frame diagnostics: `DisplayList::counts()` returns `CmdCounts` (rects, lines, texts, glyphs, images, clips); `Ui::stats()` returns `FrameStats` for the last paint (layout and paint time, command counts, widget count, frame number); `Runtime::stats()` returns `RuntimeStats` with the MVU work since the previous frame (messages, `update`, `view` + reconcile and `tick` time) plus the frame's `FrameStats`. The inspector overlay shows the command breakdown and layout/paint times.
- `Canvas` widget in `hey-widgets`: a leaf whose content is an app-drawn `DisplayList` (painter closure or `Canvas::from_list`), drawn in local coordinates, moved to its layout rect and clipped to it. Input arrives as `CanvasEvent` (`Hover`, `Press`, `Drag`, `Click`, `Wheel`, `Key`, `Text`, `Preedit`) with local positions; `on_event` maps it to an optional message (`None` leaves the event unhandled, so the wheel still scrolls the parent). `focusable()` gives it Tab/click focus, keys and IME text; `ime_area` places the candidate window. `Canvas::view` makes it a declarative node.
- `DisplayList::translate(dx, dy)` and `DisplayList::append(&other)`; `Ui::sink()` returns the UI's message sink. Pointer hover now reaches a widget's `pointer_move` when no button is held.
- Cross-thread messages and timers in `hey-shell`: `MsgSender<Msg>` (`Send + Sync`, from `Runtime::sender` or `Command::stream`) queues messages from any thread and wakes the event loop; `send` returns `false` once the app is gone, `request_redraw` repaints without a message. `Command::stream(|tx| ...)` runs a producer thread that may send many messages; `Command::after(delay, msg)` and `App::every(period, || msg)` are UI-thread timers that wake the loop at their deadline instead of polling. `ShellApp::set_waker`/`next_wake` and `Waker` let custom hosts do the same. `Runtime` is now exported.
- `UiEvent::scroll_delta`: wheel deltas as a scroll-offset change (positive = down/right). `UiEvent::Wheel` keeps the winit sign (wheel down gives `dy < 0`), now documented.
- `WindowConfig::min_size` and `App::min_size(w, h)`: the smallest logical size the user can resize a window to.
- Dockable panels in `hey-widgets`: `Dock` (split tree of tabbed groups plus floating roots keyed by window number) with `select`, `close`, `move_panel(panel, target, DropZone)`, `float`, `dock_back` and `set_ratio`; `dock_view` renders a root as `View`s with the app's titles and content. Pure data, so it works with `window_view` and `Command::open_window` (example `docking`). Dragging is left to the app.
- MVU multi-window in `hey-shell`: `App::window_view(|key, &model| ...)` is the view function for every extra window, `Command::open_window(key, cfg)` / `Command::close_window(key)` open and close them from `update`, and `App::on_window_closed` turns a user-closed window into a message. `ShellApp::take_closed_windows` lets a runtime close windows. The `multi_window` example now uses this API.
- Time-travel debugging in `hey-shell`: `App::time_travel()` (needs `Model: Clone`, `Msg: Debug`) keeps a snapshot of the model after every message (capped at 1000, oldest dropped). `Runtime::seek(Seek::Back|Forward|Start|Live)`, `history_len`, `history_cursor` and `time_travel_seek` rewind and re-render any frame; `update` and commands are never re-run, because a snapshot is swapped in. While rewound, a status bar (`Ui::set_note`) shows the position, and incoming messages (including background task results) are dropped until `Seek::Live`. Hotkeys: Ctrl+Shift+Left/Right/Home/End.
- Headless screenshots: `Ui::render` / `Ui::render_png` draw the UI with the CPU renderer without a window (physical pixels, theme desktop colour, byte-identical on every platform). `hey-widgets` now depends on `hey-render-cpu`. The site screenshots (`site/assets/screenshot-*.png`) are generated and checked by `hey-test/tests/site_screenshots.rs` (`HEY_UPDATE_GOLDEN=1` rewrites them).
- Design tokens as a contract in `hey-style`: `validate_tokens` checks a `themes.json` (all colour tokens present and valid, chamfer/focus/motion ranges, `fastMs <= baseMs <= windowMs`, terminal palette, WCAG contrast) and returns `TokenIssue`s; `export_css` and `export_figma` write CSS custom properties (`--hey-color-text-muted`) and Design Tokens (DTCG) JSON; `Theme::to_css`/`to_design_tokens`. The `hey-style` binary (`check [file] [--against other.json]`, `export css|figma [file]`) runs in CI and fails if `design/tokens/themes.json` drifts from the built-in copy.
- Pseudo-localization in `hey-i18n`: `I18n::pseudo()`, `set_pseudo`, `is_pseudo` and `pseudo_localize` turn every translated message into accented text, about 40% longer, in brackets (`Save` becomes `[Šàʋé ~~]`) to find truncation early. `HEY_PSEUDO_LOCALE=1` enables it for every `I18n::new`. Letters are limited to glyphs the bundled Onest font has.
- Layout lints and a text-scale matrix in `hey-test`: `Harness::audit_layout` / `audit_layout` report children clipped by their parent and overlapping siblings (`LayoutIssue`, `LayoutIssueKind`); `Harness::text_scale_matrix(&[100, 150, 200], |h| ...)` reruns a check per text scale.
- Display-list inspector: `Ui::set_inspector` draws an overlay with the widget under the pointer (role, rect, state, style) and the command count; `inspector_snapshot`/`inspector_diff` compare frames, `dump_tree` and `DisplayList::dump`/`diff` give text output. The shell toggles it with Ctrl+Shift+F10 and pins a baseline with Ctrl+Shift+F9. Off by default, one `Option` check per frame.
- Live session capture in `hey-shell`: Ctrl+Shift+F11 starts and stops recording a window's input; the `.hey-session` file goes to `$HEY_SESSION_FILE` or `hey-<time>.hey-session` and replays with `Harness::replay_file`. The format (`Recording`, `Entry`, `ParseError`, `fnv1a`) moved to `hey_core::session`; `hey-test` re-exports it.
- Session replay in `hey-test`: `Harness::start_recording`/`stop_recording`/`advance`/`checkpoint`, `Recording` (line-based text format, `save`/`load`) and `Harness::replay`/`replay_file`. Checkpoints store an FNV-1a hash of the CPU frame, so a recorded bug replays headlessly and bit-exactly; `tests/sessions/typing.hey-session` runs on Windows and Linux CI.
- `Harness::audit` and `audit_tree` in `hey-test`: accessibility lints for unnamed, smaller than 24 px or keyboard-unreachable controls (`Issue`, `IssueKind`).
- `hey-shell` feature `gpu` (default on): build with `default-features = false` for a CPU-only binary without wgpu (counter: 5.2 MB to 2.0 MB with the release profile in `Cargo.toml`).
- `Theme::audit_contrast`, `contrast_ratio` and `relative_luminance` in `hey-style`: WCAG AA check of the colour pairs widgets draw. Known finding: the light theme accent on the panel is about 1.8:1.

## [0.1.0] - 2026-11-27

### Added
- System text scale: `Appearance::text_scale` (percent) and `Theme::with_text_scale`/`scale`/`font_px`. The shell reads it from Windows (`TextScaleFactor`), Linux (`QT_FONT_DPI`, GNOME `text-scaling-factor`) or `HEY_TEXT_SCALE`, re-reads it on window focus, and applies it even when `auto_theme` is off. The Onest font is unchanged; only the size factor changes. Spacing, `Icon`, `Slider`, `ProgressBar`, `TextInput` widths and the select chevron scale with it. At 100% rendering is byte-identical.
- Multi-window in `hey-shell`: `ShellApp::focus_window`, `take_new_windows`, `window_closed`, `WindowKey`/`MAIN_WINDOW`; each window has its own renderer, input and accessibility adapter. Example `multi_window`.
- Linux: clipboard works on pure Wayland sessions (`arboard` `wayland-data-control`); ignored `system_clipboard_roundtrip` test for desktop sessions.
- Optional `tracing` spans (`frame`, `app_draw`, `render`, `ui_paint`, `layout`); enable timings on stderr with `--features hey-shell/profiling` and `RUST_LOG`.
- GPU frame benchmark (`cargo bench -p hey-render-gpu`).
- `cargo-fuzz` targets `text_edit` and `arena` in `fuzz/` (separate workspace, nightly).
- RTL golden test `text_rtl` and bundled Noto Sans Arabic and Noto Sans Hebrew (OFL) in `design/fonts`; layout tests no longer depend on system Arial.
- Caret and selection hit-testing work inside ligatures: `PlacedGlyph` carries the cluster end, `caret_x` interpolates across the glyph and `byte_at_x` snaps to grapheme boundaries.
- Project site (`site/`, dark industrial landing page, logo, banner) and an mdBook wiki built from `Docs/`, deployed via GitHub Pages workflow.
- Workspace of 12 crates: core, layout (flexbox), style (design tokens, themes), text (shaping, bidi), draw (display list), CPU and GPU renderers, widgets, shell (winit), icons, i18n and the test harness.
- MVU application shell (`App`, `Command`, `View` reconciliation).
- Widgets: Button, Label, TextInput, TextArea, List, Tabs, Checkbox, Radio, Toggle, Slider, ProgressBar, Panel, Icon; overlays (Dropdown, Menu, Modal, Tooltip).
- Accessibility tree (AccessKit), IME support, Fluent i18n, RTL text.
- System appearance: light/dark, high contrast, reduced motion.
- Platform-aware shortcuts (Cmd on macOS) and Shift+Z redo.
- `hey-test`: input simulation and golden screenshots.
- Property tests (`proptest`) and `criterion` benchmarks.
- Documentation: getting started, cookbook, API policy.
- `Docs/ROADMAP.md`: release plan 0.1 to 1.0 and measured performance targets.
- `LICENSE.md` (GLK-Dev Universal Innovation License, GUIL 1.0) and crates.io package metadata; `hey_text::DEFAULT_FONT` (bundled Onest).
- Scroll containers: `Style::scroll` containers clip children, take wheel events from any descendant, and draw a draggable scrollbar (thumb drag, track paging). `LayoutTree::parent`.
- `List::add_keyed`: stable row keys; selection (previously lost on rebuild) and scroll follow the key.
- `TextInput::add_submit`: `on_submit` callback fired by Enter.
- DPI scaling: `Ui::set_scale` / `Ui::scale`, `DisplayList::scale_by`. Layout and widget events are logical; pointer positions come in physical pixels and `paint` returns physical ones. The shell applies the window scale factor, including the IME and accessibility rectangles.
- `Theme::from_file` and `App::watch_theme`: load a theme from a `themes.json`-format file and hot-reload it on change (polled every 250 ms).
- State crossfade: hover, press and focus changes fade over `fast_ms` with the theme easing. `Ui::tick` / `Ui::animating`, `DisplayList::blend`; the shell drives them. Disabled by reduced motion.
- Windows: high contrast and reduced motion are read from the OS (`SystemParametersInfoW`); the env flags still force them on. New dependency: `windows-sys` (Windows only).
- CPU rasterizer: rectangle interiors take a fast path (about 2x faster at 1080p, 3.7x at 4K, pixel-identical).
- Golden test at 2x DPI (`scaled_2x`) and a cookbook section on scrolling and DPI.
- Windows: the title bar matches the app theme through `DwmSetWindowAttribute` (`ShellApp::titlebar_dark`, implemented by `App`). New `windows-sys` feature: `Win32_Graphics_Dwm`.
- `Harness::set_scale` in `hey-test`, with a 2x golden screenshot of a focused text input.

### Changed
- Brackets and other mirrored characters are mirrored in RTL runs, including at the start of a paragraph.
- Text is shaped with `harfrust` (kerning, ligatures, contextual alternates, Arabic joined forms); glyphs are still rasterized by `fontdue` by glyph id. Wrapping, bidi, fallback, ellipsis and hit-testing are unchanged. The text golden was regenerated because of kerning.
- **License:** MIT is replaced by GUIL 1.0 (`LICENSE.md`: non-commercial use, source must stay available). `Cargo.toml` uses `license-file` because GUIL is not an SPDX id. Releases already received under MIT stay MIT.
- `UiEvent`, `DrawCmd`, `Role` and `GpuError` are `#[non_exhaustive]`.
- `App::build`, `App::run` and `hey_shell::run` return `hey_shell::Error`; `I18n::add_ftl` returns `I18nError` (no more `String` errors, no winit type in the public API).
- `GpuRenderer::set_vsync` no longer returns a `wgpu` type. The shell skips a frame on surface errors and exits cleanly if the window cannot be created, instead of panicking.
- `ThemeError` is `#[non_exhaustive]` and gained an `Io` variant.
- Wheel deltas given to `Ui::event` are physical pixels, like pointer positions, and are divided by the scale. The shell scales wheel line steps by the window scale (`InputState::scale`).
- `missing_docs` enforced in hey-i18n, hey-icons, hey-render-cpu and hey-render-gpu.
