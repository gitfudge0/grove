# Vendored `gpui-component`

This directory is a **plain copy** of a subset of
[`longbridge/gpui-component`](https://github.com/longbridge/gpui-component).
It is not a fork and it is not a submodule. Nothing here is "upstream" — treat
it as frozen third-party source.

| | |
|---|---|
| Upstream | `https://github.com/longbridge/gpui-component` |
| Rev (GPUI_COMPONENT_REV) | `88f102d13654fe25aa2fede076274b6b751a3704` |
| Upstream version | `gpui-component` 0.5.2, `gpui-component-macros` 0.5.1, `gpui-component-assets` 0.5.1 |
| License | Apache-2.0 — see `LICENSE-APACHE` beside this file |
| Consumed as | path dependency, workspace-**excluded** (root `Cargo.toml` `[workspace] exclude`) |

## How the copy was made

```bash
cd /path/to/grove
SRC=~/.cargo/git/checkouts/gpui-component-95ce574d8a0da8b8/88f102d
mkdir -p vendor/gpui-component
cp -r "$SRC/crates/ui"      vendor/gpui-component/ui
cp -r "$SRC/crates/macros"  vendor/gpui-component/macros
cp -r "$SRC/crates/assets"  vendor/gpui-component/assets
cp    "$SRC/LICENSE-APACHE" vendor/gpui-component/LICENSE-APACHE
find vendor/gpui-component \( -name '*.rs.orig' -o \( -name target -type d \) \) -print0 | xargs -0 -r rm -rf
```

If that checkout is gone, re-fetch it by adding the git dependency at
GPUI_COMPONENT_REV once, building, then copying. **Never** copy from a
different rev.

## Why only three crates

Upstream's workspace has six crates. Only three are reachable from
`gpui_component` input and Markdown rendering:

- **`ui`** — the monolith holding `Input`/`InputState`/the editor. It cannot be
  trimmed further: the input lives in the same crate as every other component
  and has no feature gate. Its `[features]` set has **no `default` key**, so
  grammar features require explicit opt-in. Grove enables `tree-sitter-languages`
  in its workspace dependency so fenced Markdown uses the bundled language
  grammars in release builds as well as tests. Decimal and inspector stay off.
- **`macros`** (`gpui-component-macros`) — a `[dependencies]` entry of `ui`.
- **`assets`** (`gpui-component-assets`) — a `[dependencies]` entry of `ui`;
  its `assets/` folder of icon SVGs is embedded via `rust-embed` in `build.rs`,
  and it publishes the icons path to `ui`'s proc macro through cargo's
  `links = "gpui-component-default-icons"` / `DEP_*` bridge.

`story`, `story-web`, `webview` and every `examples/*` are **not** copied: they
pull `reqwest`, `wasm-bindgen` and a WebView stack Grove must never link.

## Why vendoring, not `[patch]` and not a fork

Upstream pins `gpui` with **no rev**, so it floats onto zed's default branch.
Grove pins ZED_REV exactly. A `[patch."https://github.com/zed-industries/zed"]`
entry **cannot** redirect a same-source git dependency to a different rev of
that same source (spike findings §S2 "Build note", amendment 2) — the spike only
worked by patching to a local path under `~/.cargo/git/checkouts`, which is
garbage-collectable and therefore not durable. A fork is outward-facing (a
second repo to own) and unavailable to an offline build. Vendoring is the only
option that is durable, offline and reviewable.

## Recorded changes to the upstream copy

The copy starts from the rev above. Manifest edits and local source amendments
are recorded below. **Any future edit to the vendored source must be appended
to this list or it is invisible.**

Applied to all three manifests:

1. `edition.workspace = true` → `edition = "2024"` (upstream's
   `[workspace.package] edition`). rustc 1.95 supports it; Grove's own crates
   stay on 2021.
2. Every `<dep>.workspace = true` resolved to the concrete spec from upstream's
   root `[workspace.dependencies]` (`anyhow = "1"`, `notify = "7.0.0"`,
   `ropey = "=2.0.0-beta.1"` + its two features, `rust-i18n = "4.2.0"`,
   `schemars = "1"`, `serde = "1.0.219"` + derive, `serde_json = "1"`,
   `serde_repr = "0.1"`, `smallvec = "1"`, `sum-tree = "0.2.0"`
   (package `zed-sum-tree`), `tracing = "0.1.41"`, `log = "0.4"`,
   `lsp-types = "0.97.0"` + `proposed`, `smol = "2"`,
   `raw-window-handle = "0.6.2"`, `windows = "0.58.0"` with upstream's
   workspace features `Wdk`/`Wdk_System`/`Wdk_System_SystemServices` merged
   into the per-crate feature list).
3. **`gpui` and `gpui_macros` re-pointed at Grove's pinned ZED_REV**
   (`git = "https://github.com/zed-industries/zed", rev = "7961eb5d2d5b0ad69295872b97cd293e66fd59b3"`).
   This is the entire point of the exercise: exactly one `gpui` in the graph.
4. `gpui-component-macros` / `gpui-component-assets` re-pointed at the sibling
   vendored paths (`../macros`, `../assets`).
5. Dropped `publish = true`, `[lints] workspace = true` and
   `[package.metadata.cargo-machete]` — there is no enclosing workspace here,
   and vendored code must not inherit Grove's lints.

Applied to `ui/Cargo.toml` only:

6. `readme = "../../README.md"` commented out — the path is outside the
   vendored subset.

Applied to `assets/Cargo.toml` only:

7. The `[target.'cfg(target_family = "wasm")'.dependencies]` section (`reqwest`
   = zed's `reqwest` fork, `wasm-bindgen`, `wasm-bindgen-futures`) was
   **removed**. Cargo resolves target-gated deps for *every* target, so keeping
   it would drag the zed `reqwest` git fork into `Cargo.lock`. Grove never
   builds for wasm.

Applied to `ui/src` (source, not manifests):

8. **`Root` is optional.** Grove uses its own `Workspace` as the window root
   view — mounting `ui::Root` would bind `ctrl-c` to `Root`'s `Copy` action in
   the `"Root"` context and shadow the PTY's Ctrl+C for every terminal
   (`src/app.rs`). `Input` nevertheless reached `Root::read`/`Root::update`,
   both of which `.expect(...)` a mounted `Root`, so opening any modal with a
   text field panicked. Added `Root::try_read` / `Root::try_update`
   (`ui/src/root.rs`) — the same lookup via `window.root::<Root>()`, returning
   `None` instead of panicking — and switched the three `Input`-reachable call
   sites to them: the focused-input set and its `on_next_frame` reset
   (`ui/src/input/element.rs`) and the blur path (`ui/src/input/state.rs`).
   The panicking `Root::read`/`Root::update` are unchanged, as are the
   `Root`-only paths (dialogs, sheets, notifications, the window text-selection
   controller) that can only run once a `Root` is actually mounted.
9. **`grove-test-support`, an opt-in no-op for the native content-type sync.**
   Rendering an `Input` calls `sync_native_content_type`
   (`ui/src/input/content_type.rs`), which on macOS reaches
   `native::set_text_content_type` → `native::macos::ns_view`
   (`ui/src/input/native.rs`). `ns_view` is already defensive — it does
   `HasWindowHandle::window_handle(window).ok()?` — but gpui's test platform
   window answers that call with `unimplemented!("Test Windows are not backed
   by a real platform window")` (`gpui/src/platform/test/window.rs:47`), so it
   panics instead of yielding the `Err` the `.ok()?` exists to absorb. Every
   `#[gpui::test]` that renders a modal with a text field therefore aborted,
   and gpui exposes no public "am I on the test platform?" predicate to branch
   on at runtime. Added a pure marker feature `grove-test-support` to
   `ui/Cargo.toml` (it enables no dependencies) and gated the body of
   `sync_native_content_type` on it: with the feature on, the macOS branch is
   `cfg`-ed out and the existing `let _ = (window, content_type);` idiom
   absorbs the arguments so neither `cfg` combination warns. The `disabled`
   early return and the macOS/non-macOS split are otherwise untouched. Grove
   turns the feature on only through a `[dev-dependencies]` entry in the root
   `Cargo.toml`; edition 2021 selects feature resolver v2, which does not
   unify dev-dependency features into a normal `cargo build`, so the release
   binary still compiles and runs the real AppKit path.

10. **Native Codex conversations mount `Root` for text selection.** Root no
    longer installs window-wide Copy or Tab key bindings: focused TextView and
    Input own Copy, and Grove's Shell owns unconsumed Tab traversal, preserving
    PTY Ctrl+C and Tab. TextView copy preserves selected whitespace and Escape
    clears its selection. Incremental Markdown updates compare authoritative
    queued text, seed the async parser after synchronous replacements, and keep
    selections through append-only height changes. Width changes still clear
    selection. `grove-test-support` also skips the Root macOS accessibility
    shim because TestWindow has no AppKit window handle.
11. **Opt-in clipboard image paste for the native composer.** InputState's
    `accept_image_paste(true)` emits encoded `InputEvent::PasteImages` entries;
    default inputs retain text-only behavior. Text in a mixed clipboard item is
    still inserted at the current selection, and image-only paste does not
    replace selected text. Grove validates/normalizes image bytes off-thread.

12. **App-owned HTML link controls and native surface coordination.**
    `MarkdownExtensions::link_renderer` optionally replaces a resolved link with
    app-owned inline controls. `InlineFlow` measures and paints these elements
    in the existing text/image flow. A standalone custom link stays a native
    paragraph child so labels/actions wrap to the parent width; ordinary paragraphs
    and unhandled links retain their original renderer. Grove uses this for separate inline-preview
    and explicit-browser targets, without changing other Markdown links.
    `Button::with_focus_handle` permits Return to restore the exact invoking
    control. `Button::icon_only` retains the label as the accessible name while
    rendering only the app's shared icon, preserving button focus and activation.
    `Root::has_visible_overlay` includes sheets, dialogs, managed
    tooltips and fallback menus. `Root::native_surface_blocked` separates sheets,
    dialogs and fallback menus from managed tooltips; `native_surface_exclusion`
    exposes measured tooltip bounds so native HTML can yield only covered pixels.
    These additions grant no JavaScript/native bridge and add no webview crate.

13. **Expanded accessibility state for compact disclosures.**
    `Button::aria_expanded` forwards the disclosure state to the existing base
    element without changing the shared button's geometry or activation.

14. **Complete HTML source during incremental updates.**
    HTML append updates reparse the full prior source plus the appended suffix.
    HTML nodes have no Markdown source spans, so the Markdown last-block splice
    could discard the existing HTML document and display only the suffix.
    Dynamic selectable readonly values now retain their complete literal text;
    Markdown incremental parsing remains unchanged.

15. **Linear selectable-text geometry per paint.** `Inline` registered its
    per-row selection bounds (and resolved drag selections) by calling
    `TextLayout::position_for_index` for every char; each call rescans all
    earlier lines and glyphs, so a pasted 52K-char log line cost seconds per
    frame. A forward-only `PositionCursor` in `text/inline.rs` returns the same
    positions in amortized O(1); bounds and selections are unchanged.

16. **Observe genuine button content for deterministic references.**
    `Button::on_content_prepainted` exposes `ButtonContentMetrics`: actual
    icon/label bounds, the label's `TextLayout`, resolved rounding/background
    and icon asset identity. The observer reads the real vendor label, icon and
    loading path; it does not replace them with reference-only children.
    `ButtonIcon::source_path` supplies asset provenance, and `Icon::path_ref`
    is available on every target for that read-only lookup. Existing disabled
    and loading opacity values are named by `CUSTOM_DISABLED_OPACITY` and
    `LOADING_OPACITY` so the native recipe and reference export use the same
    factors. Without an observer, layout, paint, focus and activation retain
    their existing behavior. Grove uses these hooks to inspect actual shaped
    text and visible ellipsis, rather than predicting vendor internals; see
    [the reference workflow](../../ui-references/README.md). Grove's shared
    `DENSE_ACTION_RECIPE.loading_icon` owns the existing Working ring
    (`status-working`) used by dense actions, including loading references.
    This avoids the unavailable vendor Loader asset without a generated
    factory override; the shared native recipe supplies the icon.

17. **Keep wrapping Markdown table columns reachable.**
    The default wrapping renderer uses content-length flex weights and rem-based
    column minimums. Its track scrolls horizontally when those minimums exceed
    the pane width, using the existing horizontal scroll mask so vertical wheel
    input still reaches the transcript. Narrow tables retain ordinary wrapping.

18. **Use Grove's modifier icons in component shortcuts.**
    `Kbd::set_content_renderer` lets the application render shortcut content in
    its own icon family, including input context menus. Text formatting and
    keybindings remain unchanged, and applications without the hook retain the
    original renderer. Grove registers its shared shortcut hint at startup.

19. **Reuse measured offscreen text-only Markdown tables.**
    Static table cells participate in measured-body and individual-block projection,
    including tables beside diagrams or code controls in a dynamic document,
    retaining selection ownership and keyed horizontal scroll state. Cells with
    images or extension-owned links remain eager, as do custom blocks, focused
    content and active selection. Width, typography and zoom changes invalidate
    measurements. Grove's mixed table/attachment transcript fixture compares
    cached and eager geometry, selection, narrow widths and zoom for both providers.

20. **Expose local selection state to retained native projections.**
    `TextViewState::has_view_selection` is public so Grove's measured plan
    element can keep the full tree while a selectable owner holds a local
    selection. This is an O(1) state check; it does not extract or copy text.
    Window-level selection, focus, accessibility and inspector fallbacks remain
    separate guards. Static text projections preserve their original owners;
    dynamic Markdown sections keep their live subtree and controls.

21. **Consume Escape when ending IME composition.**
    Input Escape unmarks active IME text and consumes that press, matching its
    existing completion/menu dismissal behavior. A containing view’s Escape
    shortcut only receives a later unhandled press.

- **Whole-reply preview:** `ui/src/input/state.rs` and `element.rs` expose a
  display-only full-reply proposal, paint its suffix from the actual shaped caret,
  wrap remaining rows using native text metrics and reserve auto-grow/scroll space.
  The proposal does not enter the editable buffer, selection, clipboard or undo
  history. Explicit acceptance uses a separated undo group via `history.rs`.

22. **Attach native execution beneath Markdown code.**
    `TextView::code_block_footer` provides an opt-in source-attached footer.
    When present, code actions occupy a normal-flow row before code instead of
    overlaying it. Footer-bearing code stays eager by default. Grove explicitly
    opts static footers into layout projection while registering their original
    Copy/Edit/Run/Directory focus handles offscreen. Editors, errors, reviews,
    retained runs and customized directories keep eager body layout. Other
    consumers retain overlay actions.

23. **Retain unchanged code layout and shared syntax styles.**
    Code blocks share immutable highlight slices and a cached content digest.
    Foreground code inlines retain shaped text and measured extents across
    frames; width, text style, rem, source and highlight changes invalidate the
    cache. Code painting and hit geometry seek only visible logical lines,
    while the complete immutable layout remains the selection/caret oracle.
    Visible lines retain their original syntax runs. Width corrections restore
    runs and propagate wrapped-height changes through the existing measured-body
    correction path. Replacing or
    dropping a document releases its foreground code-layout entries. Static
    code projection is an explicit caller opt-in requiring offscreen control
    aliases; accessibility, inspector and active-selection fallbacks stay eager.
    `code_block_layout_revision` invalidates closure-owned geometry independently
    of Markdown identity, including completion that reveals shell controls.

24. **Own incremental parser buffers.**
    The parser takes its current content before parsing and keeps a reusable
    append buffer instead of formatting the entire source each time. Published
    documents remain immutable. Failed parses preserve the attempted source for
    later recovery. An open fenced block remains readable as plain code; syntax
    highlighting runs after a matching closing fence, with prefix edits reused
    by the language highlighter.

25. **Use Jiff in the date widgets.**
    The calendar and date picker now accept Jiff civil dates instead of
    unmaintained Chrono dates. The picker still uses system-local today and
    the calendar retains its Sunday-first grid, range selection and disabled
    date matching. Neither widget is mounted by Grove.

26. **Adapt custom elements to the newer GPUI pin.**
    Use GPUI's blanket element conversion, non-generic paths, window-local
    inspector renderer factories and the current paint, input and wrap APIs.
    Preserve the existing scrollbar clipping and continuation indent behavior.
    Load secondary Enter bindings through the active platform rather than the
    static constructor, which requires explicit modifiers.

27. **Keep Markdown selection inside the intended table cells.**
    Wrapping and horizontally scrolling rows capture cell bounds at prepaint.
    A drag follows document order across columns and ordinary line selection
    inside a cell. Plain text separates contributing cells with tabs and rows
    with newlines. A single cell copies as inline Markdown, while multi-cell
    selections keep the selected columns and their original alignment.

28. **Expose horizontal selection actions to input hosts.**
    Re-export SelectLeft and SelectRight alongside MoveLeft and MoveRight so the
    switcher can intercept Shift+Arrow only while its search field is empty.
    The input's bindings and default text selection behavior are unchanged.

29. **Isolate a selection replacement in Undo.**
    `InputState::replace_as_edit` breaks history grouping before and after
    replacing the selected range. Accepting dictation preserves decorations on
    unrelated file references and remains independently undoable.
