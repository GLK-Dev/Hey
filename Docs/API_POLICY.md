# API policy: stability, semver and review

## Versioning

Hey follows [Semantic Versioning](https://semver.org/) with the usual pre-1.0 rule:

- `0.y.z`: a breaking change bumps `y`; compatible additions and fixes bump `z`.
- `0.8.0` is the **API freeze candidate** for the Public tier (after the desktop, tablet/touch `0.4.x`, graphics/charts `0.5.0`, desktop-shell `0.6.0` and reliability/DX `0.7.0` tracks settle); from `0.8.0` onward Public-tier items are deprecated rather than removed.
- `0.9.0` is the release candidate (bug fixes, QA closure and documentation only).
- `1.0.0` is declared once the review checklist below passes for all Public-tier crates and two consecutive minor releases (`0.8.0` and `0.9.0`) ship without breaking changes in the Public tier.
- All workspace crates are released together with the same version number.

Breaking means: removing or renaming a public item, changing a signature, adding a required trait method without a default, adding a variant to a public exhaustive enum, or tightening documented behaviour. Every such change needs a `CHANGELOG.md` entry under *Changed* or *Removed*.

## Minimum supported Rust version

The MSRV is pinned explicitly via `rust-version` in the workspace manifest and verified by a dedicated CI job starting no later than `0.8.0` (until then, it tracks the stable toolchain used by CI). Raising the MSRV is a minor-version change and is always noted in `CHANGELOG.md`.

## Stability tiers

| Tier | Crates | Promise |
|---|---|---|
| Public | `hey-core`, `hey-layout`, `hey-style`, `hey-motion`, `hey-i18n`, `hey-widgets`, `hey-shell`, `hey-test` | Strict semver from `0.8.0` freeze onward |
| Backend | `hey-draw`, `hey-text`, `hey-icons`, `hey-materials`, `hey-render-cpu`, `hey-render-gpu` | Semver, but `#[non_exhaustive]` display-list commands, optical material parameters and atlas internals may grow |
| Experimental | `hey-agent` (plus optional pre-1.0 ecosystem crates such as `hey-charts`, `hey-term`, `hey-export` until promoted) | `0.y` semver; may evolve between minor releases until promoted to Public |

Items marked `#[doc(hidden)]` are not part of the API.

## Safety, security and resilience guarantees

Every Public and Backend crate upholds the following compile-time and runtime guarantees before the `0.8.0` freeze:

- **`#![forbid(unsafe_code)]` by default:** enforced in every platform-independent, widget, layout, text, style, agent and renderer crate. `hey-shell` uses `#![deny(unsafe_code)]` plus `#![deny(clippy::undocumented_unsafe_blocks)]`, confining audited FFI calls to its private OS module.
- **No panics on untrusted or degenerate input:** decoders and parsers (PNG, SVG, HVIF, fonts/`COLR`, `themes.json`, `Recording`, MCP JSON-RPC, `UiPatch`) enforce explicit `ResourceLimits` (dimensions, byte size, nesting depth) with checked arithmetic (`checked_mul`) and return typed `Result` errors instead of panicking or exhausting memory.
- **Finite geometry invariant:** `hey-layout` and `hey-draw` sanitize or reject `NaN`, `±Infinity`, negative dimensions and `0×0` / oversized viewports in release builds as well as debug builds.
- **Secret redaction and zeroization:** `TextInput::sensitive()` zeroizes its backing buffer on drop, suppresses character-level screen-reader readback, and redacts plain text from session recordings, time-travel history, `.heybug` dumps and `hey-agent` trees.

## Review checklist (before each release)

- [ ] `cargo doc --workspace --no-deps` has no warnings; every public item has docs (`#![warn(missing_docs)]` in every crate).
- [ ] `#![forbid(unsafe_code)]` is set on every non-FFI crate; any `unsafe` block in `hey-shell` carries a `// SAFETY:` proof comment.
- [ ] Public enums and configuration/stats structs that may grow are `#[non_exhaustive]` (or constructed via builders).
- [ ] External crate types do not leak into public signatures unless intended (`taffy`, `winit`, `wgpu`, `fontdue`, `harfrust`, `resvg`, `accesskit`).
- [ ] Names follow the Rust API guidelines (`as_`/`to_`/`into_`, `new`/`with_`, no `get_` prefix).
- [ ] Builders take `self` and return `Self`; callbacks use `Callback`.
- [ ] Errors are handled consistently per crate; no `unwrap` or unverified `expect` in library code, and untrusted inputs respect `ResourceLimits`.
- [ ] Sensitive inputs (`TextInput::sensitive`) zeroize memory on drop and never leak plain text into session recordings, time-travel snapshots, `.heybug` archives or `hey-agent` trees.
- [ ] Feature flags are strictly additive, and every `[workspace]` library crate is listed in the stability table above.
- [ ] `cargo-deny` and `cargo-audit` pass in CI (advisories, license compatibility with `GUIL 1.0`, banned duplicate dependencies).
- [ ] `cargo-semver-checks` passes in CI against the previous release baseline (mandatory from `0.8.0` onward).
- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass on Linux and Windows (and macOS once added to CI).

## Known review items (to resolve before `0.8.0` freeze)

- `#![warn(missing_docs)]` is enabled across all 15 workspace crates, and CI enforces `-D warnings` on `cargo doc`.
- `App::run`, `App::build` and `hey_shell::run` return `hey_shell::Error`; `I18n::add_ftl` returns `I18nError` (both `#[non_exhaustive]`).
- `UiEvent`, `MouseButton`, `DrawCmd`, `Role` and `GpuError` are `#[non_exhaustive]`; downstream `match` needs a wildcard arm. Before `0.8.0`, audit `Command`, `Dim`, `Kind`, `Style`, `FrameStats`, `RuntimeStats` and the `0.4.0` pointer/gesture types for `#[non_exhaustive]` or builder-only construction so new fields do not break callers.
- `Widget` is a large trait; optional hooks (`a11y`, `IME`, drag-and-drop, touch gestures) should either carry default methods with stable context structs or move to extension traits before `0.8.0`.
- `GpuRenderer::new_for_window` intentionally accepts a `wgpu` surface target in the Backend tier; Public-tier crates remain completely free of `winit`, `wgpu` and `tiny-skia` types.
