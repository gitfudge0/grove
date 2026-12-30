# Rust and GPUI development guidance

For Rust module changes, follow [Organize code by responsibility](#organize-code-by-responsibility).

For GPUI bootstrap, entities, actions, focus, async work, custom elements,
text rendering or platform behavior, verify the pinned source. For Grove UI semantics
and native acceptance use the [design contract](design.md) and
[Grove UI skill](../.agents/skills/grove-ui/SKILL.md).

## Verify the pinned source

Read the exact Zed revision in [Cargo.toml](../Cargo.toml) and its resolved
[lockfile](../Cargo.lock). Inspect the matching local Cargo Git checkout, not
remembered APIs or examples from another revision. The local vendored
[gpui-component provenance](../vendor/gpui-component/README.md) records its pin
and Grove patches; keep compatible revisions together when deliberately updating.

Search the pinned checkout for the relevant owner:

- `gpui_platform` and `gpui/examples/hello_world.rs` for platform/bootstrap setup.
- `gpui/src/_ownership_and_data_flow.rs` for entities, updates and events.
- `gpui/docs/key_dispatch.md` for action contexts and focus-path dispatch.
- `terminal_view` for custom Element and shaped-text patterns.
- The actual Input implementation for editing/focus behavior.

Upstream examples can drift too: compile any borrowed pattern against this
checkout. Old copied snippets and claims marked “EXACT” without a pinned revision
are not a verified API reference. Inspect signatures before writing code.

## Organize code by responsibility

Use a private child module when a workflow has a distinct responsibility or
needs its own tests. Keep the parent as the feature entry point and put the
boundary around the work and its invariants. Dashboard activity projection can
be exercised separately from the timeline's GPUI focus and rendering. Provider
subprocess modules own framing and shutdown, while the actors coordinate
ordered state changes. Preserve existing public paths through targeted
re-exports when moving their definitions.

Keep fixtures beside the behavior they exercise. Before moving tests, check
full-name filters, relative fixture paths and embedded script literals. Compare
test discovery after the move. Use file length to find mixed responsibilities
and use Cargo timings to assess build performance.

## Implementation checks

- Keep subscription/task handles alive for the required lifetime; detaching or
  storing them is a deliberate ownership choice. Notify after state changes that
  need rendering. Avoid reentrant entity updates; defer or route events through
  the owning entity where necessary.
- Keep focus ownership explicit when mounting/dismissing views. Give interactive
  elements stable identities and verify actual keyboard routing; action binding
  presence alone is not input evidence.
- Use GPUI executors for UI/entity work. Keep blocking work off the foreground
  executor; do not introduce a separate runtime without an explicit bridge.
- Preserve native terminal cell metrics. Use the shared rem-scaled Grove recipes
  for application chrome, not copied pixels or a parallel widget implementation.
- Follow the existing custom-element or virtualized-list owners for large feeds;
  inspect their layout/paint contracts before changing them.

## Validation

Unoptimized GPUI render trees need more than libtest's default 2 MiB test-thread
stack. Run full workspace tests with `RUST_MIN_STACK=16777216`, matching CI and
isolated native QA. This changes the test harness stack only; test assertions,
timeouts and flaky-result failures remain enforced.

Run relevant formatting, focused tests and the affected build. Native fixture
checks and live provider-boundary checks prove different things: report the
method, platform and provider actually exercised. Follow
[verification guidance](verification.md), [AGENTS.md](../AGENTS.md), and the
[Grove UI skill](../.agents/skills/grove-ui/SKILL.md) for affected interaction checks.

## Composer dictation

Desktop capture uses CPAL (ALSA development headers on Linux). A browser requires HTTPS or localhost and agent access. A local AudioWorklet sends samples to a worker. Both engines pass the selected language code to TinyASR when creating a session. Neither audio nor provisional words go to the host or provider through dictation.

The embedded catalog in `src/speech_assets/catalog.json` maps TinyASR language codes to packs and pins the original file sizes, SHA-256 digests and Git object IDs. Keep it aligned with the language map in the pinned upstream web demo. Only allow listed filenames. Compare against the [official repository listing](https://api.github.com/repos/dkaraush/tinyasr/contents/models) on request or when an opted-in daily check is due. A changed blob is fetched by immutable Git object ID and checked against the HTTPS listing. Unknown packs require a catalog change. A failed check must leave the installed model usable.

Settings persists desktop selections and verified pack pairs in `speech/desktop.json` under the Grove configuration directory. The browser uses origin-local storage and Cache Storage. Same-origin agent-authorized POST routes provide the built-in catalog, a live check and downloads with the selected blob ID in `X-Grove-Download`. A browser install does not add a desktop pack. Installs validate model and detector bytes, then load a session before replacing the active pair. Preserve older verified English caches and keep the detector while any installed pair references it.

The browser ships a standalone SIMD WebAssembly module so building Grove does not require the WASM target. After edits to the shared transcript code, engine revision or bindings, use the pinned Rust toolchain with `wasm32-unknown-unknown` installed and run `scripts/build-speech-wasm.sh`. Commit the refreshed `web/speech.wasm` with its sources. Keep the worker digests, model paths, cache version and server asset manifest synchronized. The worker owns one recording and frees its entire memory on termination.

The initial TinyASR engine and model pins come from [dkaraush/tinyasr at c2e03f2](https://github.com/dkaraush/tinyasr/tree/c2e03f26442ab2e4b9e14c3919a85eede2f86d84) under Apache-2.0. The accompanying [Silero VAD](https://github.com/snakers4/silero-vad) is MIT licensed. See the notices beside the WASM source.
