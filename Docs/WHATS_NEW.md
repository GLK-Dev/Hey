# What's new

## Unreleased (0.3.1)

- **Widgets for real applications.** `Table` (sorting, resizable columns, keyed multi-select), `TreeView` (lazy children), `MenuBar` and `ContextMenu` with mnemonics and accelerators, `CommandPalette` (Ctrl+Shift+P, fuzzy search), `Splitter`, `NumberInput` (locale-aware) and `DatePicker`. Each one has an accessibility role, mirrors in right-to-left layouts, passes `Harness::audit` and has a gallery screen and a [cookbook](COOKBOOK.md) recipe.
- **`examples/explorer`.** A file browser built only from library widgets. Its tests check the accessibility and layout audits at 100–200 % text scale in both directions.
- **Bigger check boxes.** `Checkbox`, `Radio` and `Toggle` rows are at least 24 px high, the minimum pointer target.

## 0.3.0 (2026-12-02)

- **Linux appearance.** High contrast and reduced motion come from the XDG desktop portal, with GNOME settings as the fallback.
- **Window background follows the theme.** A light theme no longer shows a dark window background; `App::window` with an explicit `clear` still wins.
- **Screen readers read labels.** Static text now has a name in Windows UI Automation and Linux AT-SPI.
- **Cold start marker.** `RuntimeStats::first_frame` records the time to the first presented frame.
- **Release hygiene.** CI checks rustdoc warnings and packages every library crate; a `v*` tag publishes the GitHub Release from `CHANGELOG.md`.

Details and the one breaking change (a new `RuntimeStats` field) are in [`CHANGELOG.md`](https://github.com/GLK-Dev/Hey/blob/main/CHANGELOG.md) under *0.3.0*.

## 0.2.0

Everything below shipped in 0.2.0 (2026-12-02), the first release after 0.1.0; 0.2.1 (same day) only fixes a lint on newer Rust. The full list, with API names and breaking changes, is in [`CHANGELOG.md`](https://github.com/GLK-Dev/Hey/blob/main/CHANGELOG.md) under *0.2.0*.

### Text

- **Colour emoji.** `Fonts::color_glyph` rasterizes `COLR` v0 layers, `COLR` v1 paint graphs (solid, linear, radial and sweep gradients, transforms, clips, composites) and `CBDT`/`sbix` bitmap strikes. The CPU and GPU renderers draw them in their own colours; the run colour only fades them.
- **System fallback fonts.** `Fonts::add_lazy` and `App::system_fonts` register the OS emoji, symbol and CJK fonts and load each one only when a glyph first needs it. ZWJ sequences and variation selectors stay in their base character's run, so they no longer show tofu.
- **Variable fonts.** `Fonts::axes` lists design axes and `Fonts::add_instance` registers a `wght`/`wdth`/`opsz`/`slnt` instance as its own font id.
- **SDF text on the GPU.** Runs at 48 px and larger come from an atlas of glyph distance fields (`Fonts::sdf`), so one field serves every size. Smaller text keeps the bitmap path, which matches the CPU renderer pixel for pixel.

### Layout and motion

- **Right-to-left layout.** `Ui::set_direction(Direction::Rtl)` mirrors rows, padding, margins and cross-axis alignment, aligns text to the right and mirrors checkboxes, radios, toggles, sliders, progress bars and the scrollbar. `Style::direction` overrides a subtree.
- **`hey-motion`.** Analytic damped springs (`Spring`, `Motion<T>`), exponential `Decay`, rubber-band overscroll and a `Scroller` with fling. Motion snaps to its target at rest, so settled frames stay deterministic.
- **Smooth scrolling.** `Ui::set_smooth_scroll(true)` makes wheel and track scrolling glide on a spring with momentum.
- **Layout morphing.** `View::morph()` makes a keyed node glide to its new position when the layout moves it, even into another parent. Reduced motion turns it off.
- **Theme highlight styles.** Each theme now animates hover, focus, selection, waiting and notifications its own way, read from the `highlight` key of `themes.json` (`Theme::highlight`). Industrial Dark sweeps a 45° gloss band on hover, contracts the focus ring, slides the selection and runs an amber segment; Night Ops glows, blinks the ring twice, steps the selection with a flash and runs a fading trail; ZETA Remastered adds a top gloss, a double ring, a single blink and drifting stripes. Reduced motion keeps only the colour change, and settled frames match it.
- **Indeterminate progress.** `ProgressBar::indeterminate` (and `set_indeterminate`; `set` switches back) loops in the theme's wait style and mirrors in RTL. Loops keep `Ui::animating` true but are not transitions (`Ui::looping`), so tests can still settle.
- **Animated selection.** `List` and `Tabs` move their highlight in the theme's select style. The first paint never animates, and a move survives a view rebuild. Tabs now mirror in RTL: the first tab sits on the right and ArrowLeft moves forward.
- **Toast.** `Toast::show(ui, text)` opens a short notice in the bottom trailing corner (bottom left in RTL) with the theme's entrance: a 16 px slide and fade, a top-down scan or an instant appearance with a blinking accent strip. It reports `Role::Status` to accessibility and agents.
- **`steps(n)` easing.** `Easing::Steps(n)` and `steps(n)` in design tokens for stepped motion.

### Rendering and colour

- **Optical materials.** `DrawCmd::Material` draws SDF shapes with refraction and a Fresnel rim on the CPU (fast and exact quality) and the GPU. `hey-materials` adds the Liquid Glass, Chamfered Crystal, Brushed Metal and Neon Edge presets, plus a pointer-reactive `GlassPanel`. Materials adapt to accessibility and power-saving settings.
- **Perceptual colour.** Oklab/Oklch conversions, APCA contrast and `HdrColor` in `hey-core`; `Theme::audit_apca` and `Theme::from_accent_oklch`. The GPU renderer can target an `Rgba16Float` surface.
- **CPU-only builds.** With `default-features = false`, `hey-shell` leaves wgpu out of the binary: 2.0 MB instead of 5.2 MB for the counter. See [Binary size](BINARY_SIZE.md).

### Application model

- **Multiple windows from MVU.** `App::window_view` is the view function for every extra window. `Command::open_window` and `Command::close_window` open and close windows from `update`, and `App::on_window_closed` turns a window the user closes into a message.
- **Dockable panels.** `Dock` is a split tree of tabbed groups plus floating windows, and `dock_view` renders it (example `docking`).
- **`Canvas` widget.** It draws an app-made `DisplayList` in local coordinates and receives local pointer, keyboard, text and IME events.
- **Cross-thread messages and timers.** `MsgSender` sends messages from any thread and wakes the event loop. `Command::stream`, `Command::after` and `App::every` cover producers and timers, and the loop sleeps until the next deadline.
- **Minimum window size.** `WindowConfig::min_size` and `App::min_size`.

### Developer tools

- **Time-travel debugging.** `App::time_travel()` snapshots the model after every message. Ctrl+Shift+Left/Right/Home/End rewinds and re-renders any frame without re-running `update` or commands.
- **Display-list inspector.** Ctrl+Shift+F10 shows the widget under the pointer (role, rect, state, style) and the command count; Ctrl+Shift+F9 pins a baseline for a frame diff. It costs nothing when off.
- **Session recording.** Ctrl+Shift+F11 records a window's input and external app messages to a `.hey-session` file. `Harness::replay_file` reproduces it headlessly and bit-exactly, on Windows and Linux.
- **Frame diagnostics.** `Ui::stats`, `Runtime::stats` and `DisplayList::counts` report layout, paint and MVU time, plus command and widget counts.
- **Headless screenshots.** `Ui::render_png` draws the UI without a window, byte-identical on every platform. The screenshots on the site are produced by a test.

### Testing and quality gates

- **`TestApp`.** Drives a whole MVU runtime headlessly: click by label, type, press keys, `settle()` background tasks and `advance(d)` timers without sleeping.
- **Accessibility lints.** `Harness::audit` reports unnamed controls, targets smaller than 24 px, controls the keyboard cannot reach, and focus order that does not follow reading order (left-to-right or right-to-left).
- **Layout lints and matrices.** `Harness::audit_layout` finds clipped and overlapping widgets. `text_scale_matrix` and `direction_matrix` rerun a check at 100/150/200 % text scale in both LTR and RTL.
- **Contrast audits.** `Theme::audit_contrast` (WCAG AA) and `Theme::audit_apca`. All built-in themes pass.
- **Design tokens as a contract.** `validate_tokens` checks `themes.json` (tokens, ranges, contrast). `export_css` and `export_figma` emit CSS variables and DTCG JSON, and `hey-style check` runs in CI.
- **Pseudo-localization.** `I18n::pseudo()` or `HEY_PSEUDO_LOCALE=1` stretches every string by about 40 % with accents, so truncation shows up before translation.
- **Documented API.** Every public item in all 15 crates has rustdoc, and `missing_docs` is enforced in CI.

### AI agents

- **`hey-agent`.** A semantic tree over the widgets with `key:`, `label:`, `role:` and `a11y:` selectors; `RuntimeAgent` drives an MVU app by meaning rather than coordinates. It includes an MCP JSON-RPC server over stdio and TCP (feature `mcp`), validated generative UI (`UiPatch`, `GenerativeDeck`) and self-healing replay of recorded sessions.
