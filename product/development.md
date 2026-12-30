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

## English composer dictation

Desktop capture uses CPAL (ALSA development headers on Linux). Browser audio goes through a local AudioWorklet and worker. Both engines use the TinyASR revision pinned in the manifests, restricted to `en`. On microphone activation, check the local cache. Ask before downloading missing or invalid recognition and voice detection assets (about 34 MiB total). Consent covers both files for that attempt only. The web worker sends the `X-Grove-Download: english` header on approved requests. The desktop or paired host verifies their digests and caches them in `speech/` under the Grove configuration directory. The browser verifies and caches the same model material locally. A browser needs HTTPS or localhost and agent access. Neither audio nor provisional words go to the host or provider through dictation.

The browser ships a standalone SIMD WebAssembly module so building Grove does not require the WASM target. After edits to the shared transcript code, engine revision or bindings, use the pinned Rust toolchain with `wasm32-unknown-unknown` installed and run `scripts/build-speech-wasm.sh`. Commit the refreshed `web/speech.wasm` with its sources. Keep the worker digests, model paths, cache version and server asset manifest synchronized. The worker owns one recording and frees its entire memory on termination.

TinyASR and its model files come from [dkaraush/tinyasr at c2e03f2](https://github.com/dkaraush/tinyasr/tree/c2e03f26442ab2e4b9e14c3919a85eede2f86d84) under Apache-2.0. The accompanying [Silero VAD](https://github.com/snakers4/silero-vad) is MIT licensed. See the notices beside the WASM source.
