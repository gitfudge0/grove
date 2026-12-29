# UI acceptance

Read this guide when implementing or reviewing Grove UI, and before reporting
completion. Select checks for the actual target established by the
[UI skill](../.agents/skills/grove-ui/SKILL.md); a pass on a similarly named
component is not evidence for the requested surface.

## Native and web parity

1. Before editing, trace the same user action from its entry point to its result
   in the native view (`src/views/`) and served browser client (`web/index.html`,
   its JS and CSS). Follow shared state and access filtering through `src/remote/`
   where relevant. Record both owners and the expected result in task state.
   A missing counterpart is a finding. Check the [design contract](design.md)
   and [server access rules](server.md) before classifying it.
2. Compare equivalent destinations, checkout, session, provider, access level,
   data and connection state. Check labels, glyphs, order, visibility, enabled
   actions, keyboard and pointer paths, focus return, draft retention and final
   state. Include pending, failure, retry and reconnect when affected. Distinguish
   existing gaps from regressions. Name the reason for each intentional difference,
   such as a touch drawer or a host-only permission. Never widen access to match
   a local control.
3. Implement authorized shared changes in both clients together. If one already
   conforms, demonstrate that with the same case. Add or update regression checks
   on both sides for changed behavior, using identical inputs and expected outcomes.
   Keep unrelated drift separate. Respect explicit single-client scope and identify
   the remaining gap.
4. Exercise the native app and actual browser client early and after the last
   change. Use the relevant native checks below and the [server checks](server.md)
   including `node scripts/test-grove-web.mjs` with a current unified binary.
   For visual work compare paired captures at matching logical content widths,
   zoom and theme, then test narrow and touch layouts separately. Measure spacing,
   type, wrapping, contrast and interaction states against the same native owners.
   Check both sides of changed breakpoints. Record unavailable theme combinations.
5. Report each affected outcome with native evidence, web evidence and any
   difference. For example, reopen a saved review from Checkout in both clients
   and verify the menu label and destination without starting another generation.
   For shared provider flows distinguish Codex and Claude and live versus fixture
   evidence per client. A missing check leaves parity unverified. Resolve in-scope
   regressions before declaring success and record outstanding checks in
   [verification](verification.md).

For palette changes, regenerate the headless browser asset with
`GROVE_UPDATE_WEB_THEMES=1 cargo test -p grove --bin grove browser_catalog_matches_native_palettes`.
Rerun without the variable to check it against the native resolver, then rebuild
the host before testing the browser.

## Match evidence to the outcome

For each affected acceptance outcome, identify an observation capable of detecting
its failure. Record the actual result and method in existing task state; no
separate report or approval is required. Source checks establish source properties,
native captures establish appearance for their captured state, native input tests
establish the interactions actually exercised, and live transport checks establish
provider-boundary behavior. One method does not substitute for another.

Inspect the exact build and target view delivered, including the surrounding
labels that distinguish it from similar controls. Preserve previous valid evidence
for unchanged behavior, but do not attribute it to a newer build without checking
that the relevant inputs are unchanged. When inspection is unavailable, complete
independent authorized work and leave that acceptance outcome explicitly unverified.

For performance changes, define representative short and long sessions with the
mixed built-in components and interactions implicated by the request. Compare
matching workloads and builds. Keep CPU replay timings separate from presented
frame times, scrolling and input latency; do not claim smoothness or short/long
parity from CPU improvements alone. Record the original experience target as
unfinished when only an intermediate metric improves.

## Verify an approved design in the app

Start from the [approved design handoff](ui-mocks.md#approved-design-handoff).
As soon as one representative screen renders through its native route, compare
it with the pinned reference. Make this comparison before extending the shared
layout or component to other screens so a mistaken interpretation stays local.
Repeat the comparison on the exact delivery build for the affected states.

Match viewport, theme, zoom, fixture content, and interaction state. Include the
surrounding pane and edges that establish the approved placement. For example,
show the workspace edge when checking the Settings rail and show the removal
details when checking where their buttons land. Record the build, conditions,
paired captures, and results in task state.

Where existing native geometry tests can cover a stable layout relationship,
derive the assertion from the approved expectation. A Settings rail anchored to
the workspace edge should share the content pane's left edge. Correct any drift
and rerun the affected comparison. If a capture is unavailable, leave visual
verification open and record the blocker separately from functional checks.

## Choose the relevant checks

Inspect the actual native rendering against the selected reference at normal and narrower widths, with long names where applicable. Check spacing, type, contrast, glyphs, clipping, and stable columns. Audit action and navigation buttons for a visible catalog icon, including custom controls, app-owned HTML actions and disabled/loading states. Text-labelled grouped preference choices use labels and neutral selection without decorative icons; icon-only grouped controls retain catalog glyphs and accessible names. Distinguish native radio/checkbox/switch controls and text links by their actual semantics; text-only action and navigation buttons are violations. For text-and-icon buttons, including directional and custom actions: the icon must precede the label with the shared `SPACE_SM` gap. Measure rendered glyph/label bounds at default and changed rem zoom; disabled and loading states retain their leading slot. Distinguish buttons from non-button field indicators and metadata before moving trailing glyphs. Exercise the states changed by the task rather than every screen on every edit:

| Change | Native acceptance checks |
|---|---|
| Controls/forms/menus | Rest, hover, keyboard focus, selected/open, invalid, disabled, loading, and release; stable input/dropdown borders, component-owned keyboard focus, and reserved action slots; selectable readonly values; accessible names. |
| Navigation/checkout/diff | Long titles yield to fixed actions/counts; tree/list/compact treatments remain distinct; narrow session pages support Back and Escape, arrow keys switch rail destinations, resizing bounds the reading column, and temporary tools restore the prior page and scroll position; loading stays in its row; destination and checkout identity remain correct. |
| New session and conversation headers | Verify Home has no session header, opens Changes and can switch to Files. Check Files appears only in the rail when available. Verify the Terminal, Finder and Worktrees shortcuts occupy three aligned rows before Scripts on Home. Check the local totals, PR link and overflow menus use separate hit targets. Verify refresh is beside the branch. Check the destination tray and draft after navigation. Hide the pane and use the corner control to restore it. Open a fresh session and verify the Session view leads with tasks, agents and context. Check the bare provider mark, location after activity on the second line at regular widths and above activity at narrow widths, and header alignment with the pane heading. Exercise projectless, project-only, main, single, paired, shared and counted worktrees. Verify location labels do not react to clicks or take focus. Match each pane title icon to its rail button. Check that Changes headings align with the icons and text below them. Verify narrow Back, keyboard navigation, pointer resize, hide and restore. Verify title edit, cancel and save on standalone and server-backed sessions. Check that the rail and editor respect the current grant. |
| Commit activity | In Codex and Claude sessions, check that Commit activity stays flush with the bottom of Changes while checkout rows scroll. Check the short-window chart, account errors, refresh feedback, page changes, narrow Back and hidden pane. Cover standalone and connected sessions. |
| Tasks/composer/transcript | Session task disclosure, browsing and compaction preserve preferences and composer position. Check task jumps, the header count, long titles, earlier completed work and attached requests with the pane hidden; minimap stays pane-anchored; session switches retain ownership; response Copy includes collapsed prose; hover/focus controls do not shift layout; rewind returns the selected message to the composer without sending, saved-draft swaps preserve text/images/references, and pending attachment work cannot cross a draft handoff. |
| HTML artifact comments | With Codex and Claude, compare saved and new plans, reviews, change descriptions, documents, inline publications, dashboards and canvases. Check the same top-right Comment control, sidebar and sent history. Check that no hover plus or bottom response bar appears and read-only viewers cannot comment. Verify that sending comments cannot submit decisions, approve or publish. |
| Report artifacts | Generate a document from unmarked HTML with Codex and Claude. Reopen at desktop and narrow widths, check Contents and the absence of a bottom comment bar, add a selection and an overall note, and send both directly from the sidebar to the owning conversation. Check retry, keyboard editing, read-only history and protection against scripted sends. Restore a historical fence and marked file after its source changes. Verify original conversation content and duplicate-free artifact references. |
| Artifact handoffs | With Codex and Claude, open from the transcript, Session and Artifacts. Check that accepted approval, changed decisions, feedback and regeneration close only the sending viewer and show the receiving conversation at narrow and wide widths. Verify draft preservation, response review, cancellation, host rejection and a delayed reply after Back and reopen. Cover the in-session viewer, a connected window and the browser where supported. |
| Source-attached confirmation | Actual trigger anchor, pane bounds, blocked background/HTML/scroll, contained Tab, Escape/Cancel focus restoration, incoming-update stability, message/thread identity. |
| Settings | Scroll and category reset, reachable navigation, nested Back/Escape source focus, contained Tab, correct switch meaning. |
| Plan artifacts | For Codex and Claude, verify one **Review plan** row per revision, draft and submitted status, settled answers across revisions and Checkout and historical links to the same saved HTML. Switch cases, follow a step and return by keyboard without answering. Check the fallback exhibit, empty decisions, release checks and expandable chapters. Verify explicit or custom answers, section comments, unchanged composer draft, owner binding, stale approval denial and finalized revision approval. Inspect narrow and wide layouts, zoom, long exhibits and restart/reopen. |
| Motion/keyboard routing | Native reduced-motion static endpoints without scheduled animation frames; HTML CSS/Web Animation suppression and cooperating scripts; type spaces into affected inputs; relevant shortcuts route to the owner. |

For transcript code-layout caching, compare warmed and fresh code geometry after
narrowing and widening the pane, including Unicode carets, syntax styling and rem
changes. Exercise offscreen Copy, Run, and the command directory control, including
keyboard activation, as well as expanded tool Copy. Open an editor or run output and change the execution directory to check
that mutable footers reflow. Include a shell fence nested in a Markdown list
followed by prose. Check that source replacement and document removal release
cached layout. Keep these native/structural checks separate from live
provider streaming and compositor presentation measurements.

For shared questions, approvals, tasks, subagents, or transcript behavior, name **Codex and Claude** in acceptance checks. Report each as verified, unsupported, or untested with the method or reason. Fixtures do not establish live provider-boundary behavior. Cover affected macOS/Linux/Windows paths when platform behavior changes; do not infer unobserved parity.

## Activity design rubric

Use this rubric before selecting a Dashboard Activity design and again when
reviewing the native implementation. Start with a short set of real or
sanitized session examples. For each, write down what changed, what still
needs attention, and which action the session state actually permits. Try the
copy on its own before choosing a layout. Apply the
[design contract](design.md#dashboard-session-launch) for visual and interaction
rules.

| Check | Pass when | Look for |
|---|---|---|
| **Insight at a glance** | With zero clicks, a reader can identify the session and explain the latest outcome, current work, or decision it needs. Any verification gap that affects the next decision is visible. Quiet sessions can stay brief. | Status words repeated as summaries, old task completion presented as progress on the latest request, vague success claims, and the key caveat clipped at narrow widths. |
| **Direct, clear action** | The relevant next action is discoverable where the insight appears. A straightforward action starts in one activation where the current state permits it. A consequential action opens the exact request and its context in one activation, with its existing confirmation separate. Keyboard users can find and activate the same controls. | Generic links with indistinguishable destinations, extra navigation to reach routine actions, controls that overstate what they do, and lost focus or place on return. |
| **Triage across sessions** | A reader can find the session that needs them, distinguish pending verification from work in progress, and reach the relevant output among several sessions. Opening detail or acknowledging a result leaves the next item easy to find. | One long session dominating the feed, competing action emphasis, accidental selection, and scroll or focus jumps while switching items. |
| **Faithful to Grove** | The design uses the existing type, spacing, status marks, catalog icons, and control behavior. Visible emphasis follows what needs attention. Session identity and action ownership stay clear at normal and narrow widths. | Decorative panels or badges that add reading work, provider status inferred from appearance, and controls changing meaning or position without clear feedback. |

Compare the candidate with current Grove using the same session examples.
Include an active request, a review with an unverified item, a working and a
quiet session, and a long conversation whose checklist predates its latest
result. Ask the reviewer to find what needs a decision, say what remains
unverified, and open the relevant output. Record the first choice, activations
to the intended action, and any hesitation or wrong turns. Walk the relevant
paths at normal and narrow widths with pointer and keyboard.

Mark each check **Pass**, **Needs revision**, or **Unverified** and cite the
observation, build or mock, and input method. An expert walkthrough records the
reviewer's observations. Claims about reduced cognitive load require evidence
from people doing the task. For changes touching shared provider behavior,
report Codex and Claude separately under the evidence rules above.

## Verify and maintain

Run relevant code checks and the conformance suite as required by [AGENTS.md](../AGENTS.md). A passing source check or worker claim cannot establish native UI correctness. Record the exact build/worktree observed, screenshot/interaction evidence, and passed, failed, or unobserved checks. Correct observed drift; if native inspection is blocked, state the blocker and unobserved checks without claiming verification. An isolated QA app may be used before the final installation; documentation/skill-only changes require neither build nor installation.

Update `product/design.md` when an approved change adds or changes an invariant, and update the UI skill or owning procedure guide when its procedure or checks need to change. Restoring an already documented rule needs no redundant guidance edit. Keep rules semantic.
