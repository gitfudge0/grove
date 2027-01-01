## Interrupted submissions and stale approvals

Repeat the Linux approval and interrupted-draft fixtures on macOS and Windows.
With live Claude after sign-in and live Codex, interrupt a send before input
acknowledgement, reconnect during an approval, and verify the original draft
and the next explicit decision. Include a paired computer holding a different
draft. The local provider fixtures control acknowledgement ordering. Live
Codex denial and restart checks do not create that timing window.

## Composer dictation

Compare transcription quality with native-speaker recordings across language families and script variants. Check a future publish that changes the shared detector, including a failed install while another pack is active.

Exercise a physical microphone on Linux, Windows and macOS, including unplug during recording, Bluetooth route changes, permission revocation and reactivation. Check the signed macOS bundle's first-use prompt. Repeat on Firefox, Safari and mobile browsers with a trusted HTTPS origin. Confirm the browser stops recording on backgrounding and never reopens the device automatically.

Retest live Claude after signing in. Check both Codex and Claude with a physical microphone on native Home and session composers. Verify edits and Undo before explicit submission, then queue and interrupt during an active turn. Check accuracy and latency for real developer vocabulary and longer prompts on representative hardware.

## Inline reply previews

Repeat the live Codex image reply check with Claude after signing in. Verify that a linked HTML capture from each provider survives source edits and reopening in both clients. Saved sessions exercise rendering independently of provider authentication. Check native source opening on macOS and Windows.

## Native and browser parity checks still open

Compare the following on one full-access checkout with both Codex and Claude.

- Exercise Local changes and Pull request menus with fresh, running and saved
  analyses. Verify that opening progress or a report leaves the draft and
  provider request count unchanged, including after reconnect and restart.
- Compare Grove Light, Grove Dark and Nord across desktop and browser. Inspect
  focused controls, selections and terminal cells with default, indexed and
  explicit RGB colors. Repeat on narrow and touch layouts.

## Remote Checkout context

Native visual and live provider checks remain open for Codex and Claude. At normal and narrow widths, verify that 36,633 of 258,400 tokens used shows 14% used and 221,767 tokens left. Check the amber threshold at 80%, missing capacity, and a separate weekly allowance. Fail a refresh, switch sessions, and retry in the original session. Confirm the warning stays with its session and clears on success without a dispatch receipt.

## Remote computer setup and recovery

Verify typed and pasted code lookup, cancellation, alias persistence, connection checks, nearby repair and removal confirmation in the native Computers screen on macOS, Linux and Windows. Time discovery and pairing separately from host approval. Exercise real LAN, SSH, Tailscale and relay routes across sleep and network changes. Run a 24-hour soak with worker and socket counts. Verify Codex and Claude independently with live sessions and interrupted submissions. Loopback handshake timings and simulated disconnects cover transport behavior only.

## Headless runtime verification

On macOS the isolated desktop test exercises both the workspace menu and
keyboard switcher with saved Codex and Claude conversations. It checks the
session cards before an IPC reply, switches with the server paused, opens
the selected transcript and checks the saved workspace. Run it with
`RUST_MIN_STACK=16777216 GROVE_QA_EXECUTABLE="$PWD/target/debug/grove" cargo test -p grove --bin grove local_workspace_sidebar -- --ignored --nocapture`.
It requires the unified executable and Metal. Set `GROVE_WORKSPACE_QA_MANY=1`
for 40 sessions per workspace or `GROVE_WORKSPACE_QA_COMPACT=1` for the
840-pixel light appearance with the sidebar open. Set
`GROVE_WORKSPACE_QA_NARROW=1` for the 600-pixel light appearance with the
sidebar closed. Both single-pane runs open the Session page and click Back.
The test reports time to sidebar data during selection
and on the first update. Neither measures display latency. The fixtures
use no live provider account. Repeat the desktop interaction and managed
crash recovery checks on Linux and Windows.

For the desktop switcher, check paired computers with live Codex and Claude sessions. Search by computer, open each result and confirm the host and checkout. The Linux native fixture uses simulated computer state and a local request queue.

For the workspace switcher, repeat the saved-session checks with live Codex
and Claude requests and completions. Check that previewing leaves the result
unread and opening the conversation clears only that update. The 600-pixel
Metal run verified that Codex and Claude titles and the single-pane Back
button clear the macOS controls after the switcher closes. Repeat in a
windowed macOS build.

For both Codex and Claude, check a new session and one with a reply at
320×200 and at 400×250 with 125% zoom. Scroll from the introduction to
Send in the empty session. In the conversation, open Side chat and return
through Session. The entire Send button must be visible at the end of the
composer scroll range. Enlarge the window and check the usual insets.
The GPUI checks use local fixtures and require no provider account.

The Linux desktop check launches a terminal through the GUI, sends a timed
command through another client, closes the window and checks that the
command finished while the GUI was absent. It compares the server PID,
runtime generation and session ID after reopening. With `--web`, Chromium
also read a variable exported in that shell before the desktop closed.
Process tests verified that a host environment refresh affects new shells
only, and that a detached multi-root terminal retains its linked directories.
Git fixtures checked stale removal reviews, secondary roots in use and
teardown completion. A blocked PTY reader exercised bounded input handling.

Browser QA covers access approval, workspace navigation, a PTY, reload,
mobile layout, draft retention and revocation. The separate process tests
cover control contention, grant levels, stale clients and explicit restart.

For the updated browser workspace, Chromium checks the header, task rows,
message and composer against the connected desktop fixtures. Compare the
dark Codex session at 100% and the light Claude session at 125%. Exclude
the browser sidebar when comparing the workspace widths. Scripted Codex
and Claude processes exercised question review, answers and command
declines through the installed host in Chromium and macOS WebKit. Repeat
the live question checks in WebKit and the command decline with live Claude.
Verify keyboard occlusion and Back navigation on a physical phone with
a draft and a pinned question.

An encrypted native client reconnected over loopback and lost access on
revocation. Separate Linux network namespaces exercised direct terminal
launch, SSH reattachment and revocation with the unified binary. A private
TLS relay passed the same workflow using the headless Rust test target.
Chromium passed the workflow over HTTPS and WSS across those namespaces
with a pinned test certificate. These tests share one physical host.

Browser fixtures checked the first question and approval, typed forms and
serialized replies for Codex and Claude. Live Codex and live Claude each
accepted a structured choice submitted in Chromium and a follow-up after
browser reload. Both replies reappeared in each session after an explicit
server restart. A separate live Codex request offered **Decline and stop**.
Declining stopped the turn, and the same session accepted a new prompt. The
browser fixtures also check that streaming and complete review metadata
stay out of transcript text.

A scripted Codex process exercised the headless review and description
workflows on a real disposable Git change. Each initiating client exited
before the result was read by another process. Both HTML digests, the shared
snapshot fingerprint and their distinct action tokens survived a checkout
edit and server restart. No result was sent to a remote repository.

Outstanding checks include crash recovery on macOS and Windows, physical
cross-machine connections, live provider snapshot generation and live
permission grants.
See [server QA](server.md#verification) for the commands.

## Connected computer sessions

### Connection recovery

Run `scripts/test-computer-connections.sh` with `lan-recovery` or
`relay-recovery` and the Grove test binary on an isolated X11 display.
Both modes drop inbound packets in the controller network namespace after
the first workspace snapshot. They restore traffic after the UI reports the
outage and check the pinned key, host generation and new connection number.
The client log records detection and time from restoration to fresh state
at 100 ms sampling resolution.

| Linux isolated transport | Detection before | Detection after | Fresh state after restoration |
| --- | ---: | ---: | ---: |
| Direct LAN | 21.2 s | 4.7 s | 0.6 s |
| Local TLS relay | 21.0 s | 4.6 s | 0.8 s |

These are individual observations. The separate ignored `repeated_disconnects`
test rotates through 101 loopback listeners sharing one authenticated identity,
measuring 100 clean disconnects with an immediately available alternate route.
It checks the monitor owner count, fresh state and connection sequence.
The isolated Linux run measured 785 ms median, 799 ms p95 and 807 ms maximum.
This measures a different failure mode from a packet black hole.

On Linux, `code-providers` exercised Codex and Claude in disposable host
configurations. After closing and reopening the controller link, both selected
session IDs and both prompt receipts per session were recovered. The same
exercise passed through OpenSSH with an isolated test forwarding server.
Signed-in completion during an outage, physical suspend, roaming between
real networks, in-flight relay promotion, native Home keyboard interaction
and native macOS and Windows recovery remain unverified.

### Session coverage

Linux isolated native captures exercised Home, the host model picker, the named
computer line, tasks, attachments, interrupted transfers and Side chat. The
local and remote transcript and composer matched at 1080 × 738 with identical
sample messages. The mock is illustrative. Grove keeps its native navigation,
status groups and session header. A further Linux run checked inline artifact
rows, revision selection, a read-only child transcript, Side chat, attachments
and files in the native test app. Paired processes checked seeded
publication anchors against the paged transcript for all three grants, plus
terminal and Git dispatch. Tests with provider fixtures covered grouped
answers, forms, approval changes, private queue edits and history updates.
A separate signed-in Codex run on a disposable local checkout checked
description generation, reopening the exact publication via the keyboard,
staleness, draft preservation and the remote action metadata for each grant.
The full navigation check used a 1680 × 1050 display. The checkout menu was
unavailable in the 1080 × 738 live fixture. Signed-in generation over a paired
connection, live plan responses, PR publishing, concurrent edits and provider
recovery still require separate verification.

Paired Linux processes exercised Codex and Claude with disposable configurations.
Both advertised models, accepted the selected model, showed the first prompt
with a host file and confirmed a follow-up attachment submission. This checks
dispatch or queue acceptance. Signed-in response completion, live Side chat,
interactive approvals and questions, remote image interpretation, SSH and
native macOS and Windows rendering remain unverified.

### Remote artifact coverage

Paired Linux processes exercised direct, relay and SSH reads for Codex and Claude.
Both CLIs accepted launch and follow-up submissions in disposable profiles.
The network fixture then supplied two published HTML revisions and a 2.25 MB
linked file per session. It checked exact bytes, hashes and denial of linked
file reads for View only and Agents, including previously known file IDs.

With a private X11 display, set `GROVE_REMOTE_ARTIFACT_QA=1` for
`remote_composer_native_qa` to exercise disclosure, older revision selection
and a separate viewer window. The Linux test binary substitutes a test HTML
surface. An isolated optimized build separately exercised a remote publication
and JavaScript interaction in WebKitGTK.

Signed-in Codex and Claude artifact generation, native macOS and Windows
viewing, and external application handoffs remain unverified.

## Conversation workflow HTML artifacts

Live Codex and Claude sessions exercised plans, change descriptions, code reviews,
and publication and reopening of general HTML reports. Saved-session fixtures
covered historical report conversion and recovery after conversion failure.
A read-only check against Grove PR #50
generated a Codex description and a Claude review. The check left the PR
unchanged.

On macOS, the isolated QA app opened all four document types. Native
renders of all four document types were compared at wide and narrow widths
against the shared skills references. Linux and Windows native rendering remain
untested. Automated verification covered focused suites only.

## Model picker discovery

On Linux, live Codex and Claude model-only discovery each started one provider
handshake with an empty catalog, zero on a warm reopen in a fresh process, and
one after aging the persisted record to 301 seconds. Codex advertised
`gpt-6.3-astra`. Native X11 picker fixtures exercised typing during a cold
lookup and retaining the query and focus when a matching model arrived.
GPUI tests exercised the open-picker refresh timer and shared requests.
macOS and Windows native picker behavior was not exercised for this change.

## Dashboard project model defaults

Verify project preference separately from checkout model availability. In an
isolated Dashboard, choose Claude in one project and Codex in another. Return
to both projects and restart. Confirm that each restores its own pair without
changing the draft on project and worktree switches. Verify No project, the
starting checkout in Across worktrees, Restore defaults, and the next draft
after Send.

For live checks, use disposable provider homes and a separate Grove config with
`GROVE_PROVIDER_DIAGNOSTICS_DIR`. Warm each catalog, then start two fresh
Dashboard processes with identical provider settings. Delay checkout discovery
and open the picker in only one process. Inspect the native model rows before
the delayed checkout handshake completes, and compare initialize counts to the
no-picker process. Test an unavailable saved ID separately. The keyboard
recovery action should select an advertised replacement and leave the draft
unsent. This method does not verify authenticated turns.

On Linux X11, both providers passed cold catalog discovery and warm native
picker checks with a delayed checkout. Codex showed 11 model rows and Claude
showed five before checkout readiness. Each provider initialized once with or
without the picker. Both recovered an unavailable choice through the keyboard
without clearing or sending the draft, and the new preference was written to
the disposable Grove store. The native Claude → Codex → Claude project
round trip kept the same unsent draft and ignored the late Codex response.
Restart-compatible settings are covered by storage and GPUI regressions.
Authenticated account changes were not exercised.

The Linux Dashboard regression run reproduced four unchanged failures against
base `2ecde63`: two fork unavailable-message assertions and the inset/first-frame
geometry assertions. Strict workspace Clippy reported the same diagnostics on
both snapshots. The focused catalog, store and model-picker suites passed.

## Transcript tool connection warnings

Codex and Claude GPUI transcript fixtures verified the disclosure, responsive
action placement, and keyboard activation with the originating session's
Connections context. Both providers' event fixtures preserved a usable turn
when a server failed. Isolated Linux X11 captures covered collapsed and
expanded states, narrow panes, and a light appearance with enlarged rem.
Live authorization and reconnect were not exercised for either provider.

## Formatted transcript copy

Linux X11 native windows with Codex and Claude transcript fixtures copied a
drag selection from inside a link through a quoted list. A separate clipboard
reader confirmed the selected link destination, list, quote, inline code and
bold text in HTML, the rendered plain-text fallback, and Markdown from the
alternate shortcut. GPUI fixtures also exercised the selection button and
confirmed that using it preserves the highlight. The production clipboard
writer published both HTML and plain text to a separate process on an
isolated Sway Wayland compositor.

Live Codex and Claude provider sessions, Wayland window interaction, and
macOS and Windows clipboard behavior were untested.

## Dashboard Activity heading colors

Linux dark and light desktop captures showed Needs you, Review and Working
using colored heading text at the panel inset with muted counts. Ready was
below the capture viewport. The temporary capture fixture reported leaked GPUI
input handles on teardown after writing the images. The mixed-session fixture
verified all four groups at 1100 and 560 px, including enlarged rem at 560 px,
with Codex and Claude snapshots. Live provider transport was untested.

## Rust module refactoring follow-up

The second pass split the 18 first-party Rust files at or above 2,000 lines on
`275d29d`. The largest first-party source file is now 1,997 lines. The
conversation and Sidebar entry points are 1,169 and 981 lines, respectively.

The Linux nextest CI confirmation reported 2,435 passes, 13 failures and
63 skipped tests. All 13 failures reproduced in the `275d29d` application
binary. A project-removal fixture passed on retry in the first run, then
passed on the confirmation run and in 15 isolated repeats on each build. The
1,415 app test leaf names were preserved. Strict production Clippy, all-target
Clippy with CI test allowances, doctests, formatting and artifact checks passed.

Isolated native Linux Weston captures matched pixel-for-pixel for Codex and
Claude conversation and plan fixtures at 1,000 and 640 pixels. The full Sidebar
and Checkout fixture passed its navigation and draft assertions on both
builds. Its 20 capture pairs matched apart from the project symbols assigned
to different temporary repository paths. The accessibility uniqueness check
had no active accessibility tree. macOS and Windows were untested.

Live Codex verified intermediate checklist state, session activity, completion,
and two explicitly completed action reports on an ordinary request. The
scripted exact activity sequence timed out. Live Claude submission was
blocked by authentication. Linux fixtures exercised both providers'
conversation, plan and Checkout states. The installed Linux executable
matched the local build byte-for-byte.

## Rust module refactoring

The Linux workspace nextest CI profile reported 2,435 passes, 13 failures and
63 skipped tests. All 13 failures also reproduced on the starting revision
`a589eee6e664`. They cover Checkout and Dashboard layout, Dashboard fork error
copy, Side Chat layout, and Sidebar navigation or ordering. The refactor
preserved all 1,415 app test names when counted by leaf name.

Linux GPUI fixtures exercise Codex and Claude snapshots, keyboard routing,
draft handoff, task controls and transcript interaction. The live Codex native
receipt smoke initialized a session and confirmed that the acknowledgement
pointed to the submitted input before its response. The live Claude receipt
smoke initialized, then the CLI rejected the first submission because it was
signed out. End-to-end task-activity smoke remains unverified for both
providers. Codex completed the turn and produced three checklist snapshots,
but the fixture timed out waiting for its exact completion marker. Claude
failed on submission.

Native screenshot comparison remains open. Xvfb produced uniform captures
because Mesa could not present without DRI3. The existing X11 display could
not connect to either isolated fixture. Use an isolated rendering-capable
display to compare the affected native surfaces. macOS and Windows were
untested.

## Dashboard transcript launch shortcut

Linux GPUI fixtures verified keyboard routing and the per-launch transcript
override for Codex and Claude using simulated keystrokes and mocked provider
connections. The fixtures check ordinary Enter, modified Enter, transcript focus,
and exactly one first submission per adopted session. Live Codex and Claude
delivery, a desktop keyboard walkthrough, macOS and Windows remain untested.

The scoped Dashboard, Zen routing and UI conformance rerun passed 111 tests
with five ignored. It excluded two previously documented Dashboard layout
assertions and two fork-event assertions whose expected error text differs
from the runtime error text on the starting revision.

## Missing provider in the Dashboard composer

Linux picker and draft fixtures exercise both providers, including omitted
provider groups and cached favorites, a superseded catalog response, refresh,
switching before launch, and draft retention. Linux native captures exercise
provider grouping and the existing Dashboard preparation slot. The window manager gave the
wide and narrow picker captures the same viewport, so the captures establish
one native viewport.

With an isolated Grove configuration and only one CLI on the search path at a
time, live Codex and Claude catalog discovery succeeded for the available CLI.
Codex also completed a transport submission. Claude initialized, but its
submission was blocked by sign-in. A live end-to-end Dashboard send after
switching providers, macOS, and Windows remain unverified.

## Dormant session checkout validation (November 2026)

Restored native sessions retain Runtime's checkout preflight through hydration
and reconnect. Skill discovery remains gated until that preflight succeeds;
closing a dormant session still archives without validation or a provider launch.

Linux regression evidence: all 20 `entities::codex_session::dashboard_tests`
passed, including activation/reconnect rejection and dormant archival for both
Codex and Claude. The existing
`fresh_launch_validation_rejects_checkout_reassigned_to_another_project` test
also passed. The new rejection check uses real actor threads with an injected
validator and deliberately invalid launch arguments; it does not exercise live
Codex or Claude CLI transport. The initial run exposed the deterministic GPUI
scheduler's restriction on external-thread wakes; enabling its supported real-I/O
mode resolved that harness failure. Live provider transport and native UI
inspection remain untested for this fix; macOS and Windows were not exercised.

## Transcript performance — issue 45 (November 2026)

Completed the transcript cache work begun alongside issue 44: parsed Review
summaries, item indexes and work flags, reusable response/minimap preparation,
lazy response Copy text, bounded minimap labels and a separately sized cached
rail. Unchanged code retains shaping and paints only visible logical lines;
full immutable layout remains the selection/caret oracle. Static shell and
expanded-tool controls retain their original offscreen focus destinations.
Editors, run output and customized directories use eager layout. Caller-owned
code-layout revisions cover metadata-only completion; parsed fence metadata
rejects invalid indented/Unicode-whitespace closers before enabling shell actions.

The optimized `local` baseline is `af97459`; the candidate contains `d11a959`
and this follow-up. Comparisons therefore include intervening issue-44/main
changes and cannot attribute every gain to this follow-up alone. Matching Linux
x86_64 workloads ran in a quiet CPU window, with alternating baseline/candidate
order, three structural or five native warmup frames and nine samples. Native
wheel fixtures dispatched 60 forward/reverse events and checked item retention
and return to the starting offset. These are CPU scene/draw measurements, not
compositor presentation or displayed FPS; the original issue's Mac timings are
not a comparable baseline.

Median structural redraw, milliseconds:

| Workload | Baseline | Candidate |
|---|---:|---:|
| `many-200`, default history | 1.342 | 1.080 |
| `many-2000`, default history | 6.299 | 1.419 |
| `long-400` | 1.084 | 1.126 |
| `code-2000`, viewport renderer | 7.734 | 0.350 |
| `many-2000`, all history/work expanded | 146.724 | 100.924 |

The viewport renderer's native scene medians for 200/2000/10000 code lines were
0.886/0.860/1.020 ms; structural redraw was 0.356/0.359/0.419 ms. A 50-fold line
increase changed steady-state cost by about 15–18% across this tested range,
replacing the earlier proportional growth. This does not establish mathematical
constant cost or bounded first parsing/layout. A 10000-line append still took
151 ms to settle. The code-2000 structural append-settle comparison improved
33.785 → 20.055 ms.

Native code-2000 scene/wheel medians improved 9.945/12.389 → 0.877/1.542 ms for
Codex fixtures and 11.137/12.057 → 1.045/1.680 ms for Claude fixtures. Expanded
2000-item history improved to 85.595/79.295 ms (Codex) and 80.081/74.943 ms
(Claude), but remains costly. Whole-list virtualization is still a longer-term
follow-up; these results do not establish smooth full-history scrolling.

Initial preparation became more expensive when work was moved into caches
(2.250 → 5.160 ms before the final duplicate-extraction removal). Reusing
prepared display text then removed repeated full-message copies while deriving
response groups and minimap entries. The final fresh preparation median was
3.525 ms, a 32% reduction from the first candidate but still 57% above the
original baseline. Final incremental tail refresh measured 0.691 ms versus 3.521 ms for full preparation of the same
2000-item candidate. This is an explicit cold-preparation tradeoff, not a claim
that every phase improved.

Structural Review/Working redraw medians differed by 1.7% for Codex fixtures
and 4.8% for Claude fixtures. Native Review stayed near 6.44–6.49 ms while
Working varied 3.64–5.68 ms; the native within-10% acceptance target is **not
established**. Repeated short native prose scenes also varied: the initial
3.863 ms baseline was not reproduced (a repeat measured 6.515 ms versus 6.495 ms
candidate). Preserve those runs rather than presenting the favorable sample alone.
The cache invalidation tests establish Review parse reuse, not total native parity.

The final process-isolated transcript/conformance run passed 288 cases, with
seven ignored cases left skipped. Fifteen targeted vendor checks passed through
a task-owned copy of the excluded crate, covering code resize/Unicode carets,
distant viewport hit bounds, syntax runs, parser ownership/recovery, fence closure, footer revision and cache release.
The vendored subset lacks the unrelated Aurora theme fixture required to compile
its full test module; only that unselected fixture test was cfg-disabled in the
scratch harness. Rendering and parsing implementations matched the checkout; a
later diagnostic-helper cfg change did not alter production behavior. This is
targeted vendor coverage, not a passing complete upstream suite.
Source-equivalence, multiple dirty response groups, metadata-only shell completion,
minimap freshness/navigation/overflow, offscreen Copy/Run controls, source edits,
directory recovery, resize and selection regressions passed. The production
build, all-target Clippy with repository test allowances, formatting and artifact
policy passed. Strict production Clippy still fails on the unchanged
`src/views/sidebar/project_setup.rs:157` `expect`, also present at `af97459`;
this is not a clean strict-production-lint result or a full workspace test run.

**Codex: verified live on Linux** with real actor → CodexSession → rendered agent
TextView ownership, 39 streaming revisions, final code, Review state and preserved
draft. **Claude: untested live** because its attempt returned an authentication
failure before streaming. Both providers passed synthetic native wheel fixtures;
those do not establish live Claude coverage. The initial live Codex attempt
satisfied its assertions but failed the deterministic test-scheduler oracle;
the opt-in real-I/O test now uses the pinned scheduler's supported per-context
parking mode and its corrected run passed. Later allocation-only preparation and
explicit footer-key changes are covered by source-equivalence/footer regressions;
the live observation is transport/ownership evidence, not native raster evidence.

Inspected Linux native captures of both provider fixtures, syntax colors and Copy
controls, the minimap, and contiguous code lines 7474–7509 at a distant viewport.
Structural fixtures cover narrower panes and rem changes. Native Unicode/bidi
raster parity, screen-reader behavior, presented frame timing, and macOS/Windows
remain unverified. A missing Collapse-to-latest disclosure appeared intermittently
in both baseline and candidate native captures; a repeat reversed which build
showed it. Its cause remains unresolved rather than attributed to this change.
Raw binaries, source hashes, logs and captures are retained in ignored
`.grove-artifacts/issue45/`. No installation, restart, push or release was performed.

## Performance audit — issue 44 (November 2026)

Motion is preserved, including the focused-composer pulse. Decorative animations
have leaf owners and repeated transcript/sidebar preparation is cached. The pinned
GPUI `Window::mark_view_dirty` invalidates every ancestor, so a leaf animation can
still render Shell, Sidebar and CodexView each frame. The user accepted this engine
limitation; strict no-whole-window-render acceptance is **unsupported** by this
application-only change. Broad cached view hosts were removed after freshness/layout
regressions; data caches and offscreen layout projection remain. Issue 45 adds
only a separately sized minimap scene with explicit freshness/geometry checks.

Recovery uses small atomic heads and committed append-only transcript journals,
including child/chat/plan payload patches. Legacy inline sessions migrate on save.
Draft/routine saves coalesce on a worker every two seconds; turn/stop/rewind
boundaries wait for durable completion. Interval commits still sync journal,
head and directory, preserving power-loss semantics rather than adopting the
suggested boundary-only fsync policy. See [provider guidance](providers.md) for
reader, backup and downgrade requirements.

A debug-build synthetic 14 MB/1001-item storage workload measured five-save means
of 455.070 ms for full durable JSON replacement, 0.128 ms for journal draft heads
and 0.105 ms for journal appends; five appends added 445 journal bytes and recovered
identically. A separate 294,912-byte/4096-delta accumulation test measured three
in-place samples at 0.083–0.128 ms versus 14–36 ms for concatenate/replace. These
are isolated CPU/storage measurements, not provider throughput or displayed FPS.

Native text/CPU scene samples used matching 1000×900 popup viewports, two
alternating runs and 36 samples per side at `af97459` and the integrated transcript
candidate. Median samples were:

| Workload | Baseline | Candidate |
|---|---:|---:|
| One 300-line code fence | 9.160 ms | 6.812 ms |
| 200 short transcript items | 36.679 ms | 35.790 ms |
| 200 items with 150 code/file-link answers | 251.485 ms | 225.511 ms |

All 216 scene samples completed their item/history checks, but **all twelve runs
failed GPUI InputState leak assertions at teardown**, including the baseline.
These samples are qualified workload observations, not passing native tests or
proof of smooth scrolling. Normal-window comparison attempts also had an
intermittent teardown assertion and a stalled run that was stopped. The rendering
source was frozen for measurement; subsequent fixes affect diff viewers, startup
safety and worktree operations rather than this transcript workload.

Matched isolated Linux production startup with a three-second shell fixture
mapped its X11 window in 0.153 s versus 3.396 s at `af97459`. This measures window
creation, **not first paint**. One five-second idle sample observed 32 voluntary
main-thread context switches versus 569 at baseline; it does not establish zero
sub-second wakeups or a general CPU/battery reduction. External GSettings scale
changes and a WebKit HTML capture exercised the native GLib readiness bridge.

The foreground capture/update polling loops were replaced with wakeups; idle
classifier/poller work is gated and other polls back off with focus. Skill checks
share one cancellable cadence; activated hidden actors retain their loaded state
and a one-second actor deadline fallback. Startup-restored sessions stay dormant
until used, and hidden terminal scenes are released. This is not full suspension
or unhydration of every previously visited session.

Launch validation checks fresh Git ownership on workers before process creation;
script and multi-root launches remain bound to their selected project. Removal
retains ownership while checking, cancels startup, and waits for provider/PTY
cleanup before teardown, Git deletion and unregistering. Terminal EOF alone is
not an exit acknowledgment. Main sessions, home terminals and hidden worktree
shells share the cleanup barrier and visibility-aware scene-cache release.

The final process-isolated workspace run executed 2,418 nonignored cases:
2,405 passed and 13 failed, with 60 ignored tests excluded. Eleven failures were
reproduced at `af97459` (existing Checkout/Dashboard/sidebar geometry and navigation
fixtures). The other two removal fixtures needed test-clock advancement for the
new cleanup barrier; their repaired focused rerun passed. All 13 final focused
regressions passed, including pending startup retained by a view, a real Linux
child paused before adoption, EOF with a live stoppable child, hidden scene
release in all terminal stores, project removal, and offscreen commit Tab/Enter
and diff horizontal extents. All 1,015 core unit cases passed in the broad run,
including migration, interrupted journal commits and both-provider startup guards.
Tests run one case per process, matching CI isolation rather than a shared-global
parallel libtest run. No new failure remains in the exercised cases; this is not
a claim that the baseline failures or all manual acceptance checks passed.

The production build, workspace test build, all-target Clippy with the repository's test
`unwrap_used`/`expect_used` allowances, formatting and artifact policy passed.
The separate stricter production Clippy command failed on the unchanged
`expect` in `project_setup.rs` (also present at `af97459`); it was not silently
waived or attributed to this patch. Source review found and corrected ownership,
cancellation, teardown EOF and executor-wait defects before the final reruns.

**Codex: verified live on Linux** with the rebuilt independent rewind test:
streamed turn, file retention/restoration, restored prompt, independent draft,
no implicit new turn, reconnect, explicit resend and repeated rewind passed.
Shared native fixtures cover selection, dormant activation, stable command
identity, drafts and offscreen controls. The live core test does not establish
the native UI-to-provider activation boundary or the full visual/input matrix.
**Claude: untested live** because its independent final attempt returned
`authentication_failed` before completing the turn. Its shared actor/persistence
and native fixtures passed; those do not establish signed-in provider parity.

The final isolated native diff capture retained a 20,001-row patch in both states.
Dark and narrow light captures were inspected, with requested rem 16/20 and
1000×700/700×500 component bounds inside the window-manager-sized window. Earlier
blank captures and a light capture whose fixture refreshed its nonexistent
checkout were rejected; captured fixtures now disable live polling. Pointer,
OS-level keyboard and screen-reader interaction for these variants remain
unverified; keyboard reach was exercised through GPUI TestPlatform.

Some foreground boundaries deliberately remain: explicit history reopen still
checks and commits durable recovery ownership synchronously, and TreeSnapshot's
expiring repository-detection cache can still run a Git probe. The former
preserves the existing recovery transaction; neither path has a measured
worst-case UI-latency result. Ordinary launch recovery scans and startup restore
use background work; previously visited provider actors remain loaded/parked.

Verification limits: the complete idle/focused/streaming/diff profiler matrix,
compositor FPS and input-to-present latency remain unverified. Popup CPU harnesses
emitted samples but failed GPUI InputState leak assertions during teardown;
debugger sampling also encountered that teardown failure. Early native timing
runs used mismatched viewports or overlapped other checks and are not valid
before/after performance evidence. OS popup captures were blank. Native normal
window captures and fixture coverage establish only their observed surfaces and
states; they do not certify the complete transcript/composer interaction matrix.
macOS and Windows runtime behavior remain untested, including platform-specific
startup/environment and terminal paths. No application installation, replacement,
restart, push or release was performed.

## Plugin fingerprint feedback loop — issue 43 (November 2026)

An isolated source snapshot containing only the issue 43 changes passed all 19
composer-catalog tests, all eight branch tests, strict `grove-core` library
Clippy, and the application `cargo check`. Regression fixtures cover marker
churn, content edits/renames/removals, enabled plugin/version/project selection,
shared-root expiry and explicit invalidation, automatic cooldown including failed
attempts, and source changes during an in-flight handshake. Branch fixtures use
an injected root inside their owning TempDir and remove empty project parents;
they no longer create worktrees under the real Grove configuration directory.

**Codex:** verified on Linux with the rebuilt `native_catalog_smoke`: real CLI
cold metadata discovery and warm reuse, no conversation created, selected model
and unsent draft preserved in the caller.
**Claude:** verified on Linux with the same live metadata smoke and boundaries.
The metadata smoke uses disposable Grove configuration and diagnostics roots.
The earlier shared-checkout test/lint attempts encountered concurrent unrelated
edits; isolated checks separate those changes from this fix.

The live smoke does not exercise the session watch timer, a multi-session process
storm, or plugin installation changes. Marker stability and cooldown are verified
by fixtures, not by a live provider churn test. macOS CPU impact and Windows/macOS
runtime behavior remain untested. No application installation, restart, release,
or push was performed.

## Add project icon choices (November 2026)

The Project details form places symbol and color options below the full-width
name field, replacing the adjacent symbol preview. Choices remain draft and are
saved in the same checked settings update as registration. The five project setup
GPUI fixtures passed, including selected symbol/color registration and existing
narrow-layout, keyboard, validation and draft-preservation checks.

Native desktop appearance, pointer/keyboard activation of the new choices, theme
and zoom variants remain unverified; no isolated QA app was launched. Live Codex
and Claude provider sessions were not exercised; this is project setup UI and
registration behavior without provider transport changes. No installation or
restart was performed.

## Project picker alignment (November 2026)

The Dashboard project picker omits Project settings; Manage projects retains
Settings → Projects access. All project-menu rows now render their leading glyph
inside the row, avoiding the menu-wide empty icon column beside custom symbols.
Native visual and interaction checks (including themes, narrow widths, zoom,
hover/focus/selection and keyboard dismissal) remain untested: no isolated QA app
was launched for this scoped change. This changes shared navigation, not provider
transport; live Codex and Claude sessions were not exercised.

## Inline response script execution (November 2026)

Seven snippet fixtures, two code-copy/table regressions and all 33 UI conformance
checks passed, along with strict production-bin Clippy, the production build,
focused formatting and repository artifact policy. The shared Codex and Claude
fixtures cover real local-process command/cwd fidelity, observed exit and stop,
duplicate-launch rejection, edited-copy isolation, source-removal cleanup,
collapsed output, pointer and Enter/Space disclosure, and draft-only sharing.
The test harness disables the asynchronous PTY reader: output text is fixture-fed;
real process tests use file effects and child-exit observations.

**Codex:** verified with shared native/transport-channel fixtures and isolated Linux
X11 captures; live provider-boundary sessions remain untested.
**Claude:** verified with the same shared fixtures and native captures; live
provider-boundary sessions remain untested.

The isolated native fixture passed after correcting its repaint and teardown.
Grove Dark/Light, collapsed/expanded output, narrower layout and rem 16/20 captures
were inspected. The keyboard regression found and corrected missing owner-supplied
button activation; those checks use GPUI TestPlatform, not OS-level keyboard input.
The real directory picker, sudo authentication, credential handling, macOS and
Windows remain untested. Native/HTML measured parity certification was not run;
the exploratory mock is not a certified reference. No app installation, restart,
push or release was performed.

### Compact transcript command cards

The shared Codex and Claude Linux GPUI fixtures exercise a list-nested shell
fence, real local process execution, the menu and its focus return, collapsed and
expanded output, and draft-only sharing. The isolated X11 captures cover dark
and light themes, widths of 540 to 980 logical pixels, and rem 16 and 20. The
card border and following prose remained visible with output open and closed.
Live Codex and Claude transports, the native directory picker, macOS, and
Windows were not exercised in this verification.

## Usage popup while Settings is open (November 2026)

Removed the Settings-open exclusion from the usage opener. Seven usage-related
GPUI fixtures passed on Linux, including hover opening without stealing Settings
focus, click-to-pin, and Escape dismissal while Settings stays open. All 33 UI
conformance checks, focused formatting and repository artifact policy passed.
An original-guard countercheck was blocked by concurrent unrelated compilation
changes, so no executed before/after failure claim is made.

Manual desktop visual inspection remains untested. Codex and Claude live provider
checks remain untested; this change exercises shared native UI fixtures without
changing provider transport. macOS and Windows were not run. No installation or
restart was performed. The scoped fix was committed after configuring the repository author from the
authenticated GitHub account.

## Inline artifact details (November 2026)

The published HTML attachment now shows its full wrapping title after
“HTML artifact ·” instead of an Artifact details disclosure. Two GPUI attachment
fixtures passed across presentation modes, narrow/wide widths and rem zoom,
including open/disabled behavior; all 33 UI conformance checks, formatting and
repository artifact policy passed. The isolated Linux native capture fixture
passed; wide dark and narrow light/zoom screenshots were inspected from
`.grove-artifacts/artifact-inline-metadata/` and showed wrapping metadata and
preserved open actions.

**Codex:** live provider-boundary rendering untested; shared native fixtures only.
**Claude:** live provider-boundary rendering untested; shared native fixtures only.
Native keyboard/hover interactions were not manually exercised for this change.
No platform-specific code changed; macOS and Windows were not run. The installed
application was not replaced or restarted.

## Encoded native plan destinations (November 2026)

Core import/retry regressions passed 27 tests, including saved-error recovery for
Codex and Claude fixtures, source identity, serialized reload, decoded traversal,
symlink escape and literal percent asset names. Provider guidance checks passed
five tests. The original remote-access session also recovered on an in-memory
clone through the production importer, retaining both decisions; its saved user
session was not rewritten.

**Codex:** live production-transport finalization passed from a space-containing
checkout. Both revision sources contained `%20`; selected/custom answers, duplicate
suppression, draft preservation and persisted reload passed. Approval readiness
was checked on a clone; no implementation approval was sent.
**Claude:** the live attempt failed before generation with “Not logged in · Please
run /login”. Shared fixtures and guidance checks do not establish live parity.

The native-plan filter passed 11 fixtures before the final recovery-card change;
after that change it passed ten and failed the Claude dynamic-diagram height
assertion. That measured-render test does not exercise link import; its inconsistent
result remains unresolved rather than a clean native gate; its focused recheck
passed. The shared Codex/Claude composer draft-preservation fixture also passed.
The isolated Linux
composer capture produced a black image and then failed teardown with leaked
InputState handles, so it establishes no visual acceptance.

Original-session native Retry activation and keyboard/draft behavior remain
unverified. macOS and Windows path execution remain untested on this Linux host.

## Provider account usage (November 2026)

The footer uses the bundled Lucide pie-chart icon immediately left of Settings,
with the same icon size and Grove outline weight. Hover opens a viewport-bounded
allowance view without stealing focus, supports crossing into the panel and uses
a leave grace period. Click/keyboard activation retains explicit focus access.
Codex uses read-only account/rate-limit discovery; Claude displays matching live
conversation events received after the surface opens. Unknown, API-key, signed-out
and stale data remain explicit.

Linux checks passed four new GPUI usage fixtures in the six-test usage filter,
five core parser/reset fixtures, eighteen connection-service tests, the existing
Codex usage-notice recovery regression and the Claude rate-limit actor fixture.
The native fixtures cover hover/focus/crossing/cancellation, repeated trigger
activation, Escape after focus leaves, Dashboard checkout/configuration ownership,
unknown percentages and narrow/zoom geometry. Thirty-three UI conformance checks,
formatting, production Clippy, all-target Clippy with the repository's test
unwrap/expect allowances, the optimized local build and artifact policy passed.
The final shipping check reran the focused usage tests and all-target Clippy;
prior concurrent inline-HTML fixture warnings no longer blocked the check.

**Codex: verified live.** The production read-only service returned a signed-in
account and a weekly allowance, also observed in the actual QA popover.
**Claude: quota events untested live.** Its production auth check returned signed
out and the QA popover showed that state. Optional utilization, partial/unknown
windows and limit states have parser/actor and native fixture coverage only.
No account credentials were changed and no model prompt was sent for usage checks.

The task-owned binary was launched with an isolated configuration. Actual Linux
X11/XWayland dark and enlarged-text light popovers were captured and inspected.
The final standard icon and click-free hover opening were inspected in native QA.
External pointer/keyboard automation did not reliably establish full live crossing,
dismissal and focus behavior; those paths passed GPUI fixtures. Native warning,
stale and multiple-account states, report-webview overlap, full motion and
macOS/Windows runtime remain untested. Screenshots/logs are retained under
`.grove-artifacts/provider-usage-qa/`. No installed app replacement or release
occurred; delivery is a local commit on the current branch.

### Claude account allowance read (2026-11-20)

The isolated macOS app showed fixture allowances without a conversation,
refreshed Claude's five-hour meter, and displayed a separate Fable meter and
reset time. The signed-out fixture showed no allowance. Focused usage and
connection tests and the UI conformance suite passed. Core Clippy passed.
Strict app Clippy reported three diagnostics in unchanged view code.

Codex returned a live weekly allowance through the production usage service.
Claude Code 2.1.322 accepted the structured request, but the local CLI reported
signed out during final verification. Live Claude and Fable allowance readings
remain unverified. A signed-in CLI that reports plan allowance is needed to
check them. Linux and Windows UI were untested for this change.

## Question decision review (November 2026)

Native questions now show every question in numbered plan-style sections, with
explicit review before send, request-local drafts and review invalidation,
secret-redacted summaries and next-unanswered navigation. Elicitation choices
share the quiet treatment; tool disclosures include observed exit codes.

Linux checks passed six question GPUI fixtures, the custom-answer arrow-navigation
fixture, the async-metadata review/send fixture, 27 tool fixtures (two opt-in
captures ignored), 16 core question-contract tests and 33 source conformance
checks. Mixed-agent controls, approval response/URL separation and the affected
settings fixture also passed. Formatting, all-target Clippy and source-tooling
checks passed after mechanical test-only lint cleanup.
The source conformance run initially exposed an outdated exact-string
assertion already present on the base branch; it now checks the existing stronger
source-index guard. The custom-answer arrow fixture caught incorrect vendor-button
focus wiring introduced by the redesign; switching to its explicit focus-handle
API restored keyboard navigation.

**Codex:** a production-actor smoke received a live two-choice question,
acknowledged the answer and preserved a separately edited conversation draft.
This verifies transport/receipt behavior, not native widgets driving a live actor.
**Claude:** shared typed native fixtures passed; live transport remains untested
because the installed CLI reports signed out. No credentials were changed.

Native Linux appearance remains unverified: the isolated capture attempt produced
four entirely black images at dark/light, narrow and enlarged-rem settings,
then failed with the previously documented InputState teardown-handle leak.
These images establish no visual fidelity. macOS and Windows runtime, browser
completion and elicitation live boundaries remain untested. Evidence is retained
in the original checkout under `.grove-artifacts/question-shipping/`.

Compact question receipts passed native GPUI fixtures for Codex and Claude at
wide and narrow widths and at enlarged rem. The fixtures exercise the collapsed
five-question summary, pointer expansion, keyboard collapse, wrapped details,
acknowledgment, secret redaction and async echo handling. Live provider delivery
was not rerun. The isolated Linux receipt capture produced blank frames for both
provider fixtures and hit the existing InputState handle leak at teardown.
Native visual comparison, including macOS and Windows, remains unverified.


The follow-up for question choice contrast, answer readiness and MCP form
layout was checked with shared Codex and Claude question fixtures. These use
typed requests and do not exercise either live provider. An isolated Linux
question capture again produced black images and failed during teardown with
the existing InputState handle leak. Native visual acceptance for the follow-up
remains open, including light/dark, narrow and enlarged-rem layouts.

# Verification and known gaps

## Pending transcript message ordering (November 2026)

Temporary user bubbles retain their submission position while provider events
stream. Session-local receipts link Claude inputs to their acknowledged UUIDs
and Codex initial inputs to their native turn/user item, without requiring the
rendered text to match. Codex same-turn steering still uses content matching
because the protocol supplies no per-input identity; pending bubbles remain
anchored while an echo is unresolved. Saved transcript order is unchanged.

Linux checks passed two core receipt fixtures, three GPUI pending-bubble
regressions and two existing steering regressions. These cover acknowledgement
order, normalized content, identical prompts, work boundaries, removed anchors,
and saved-message Edit/Fork identity after projection shifts display indices.
Codex passed a live production-transport `codex_native_smoke --receipt-only`
check in a disposable configuration and cwd. Claude's corresponding live check
stopped at `Not logged in`; its receipt behavior is verified through fixtures
only. The screenshot's precise stale-bubble cause remains unconfirmed. Manual
native appearance inspection and macOS/Windows execution were not performed;
no platform-specific behavior changed. No app installation or restart occurred.

## Native plan overview (November 2026)

Optional presentation content renders a native outcome, wrapping flow, scope,
visible risks and success criteria, authored revision changes, and explicit
Markdown detail disclosures. Plain Markdown and legacy plans retain their reader.
Linux checks passed 25 core plan tests, 19 native plan tests (two opt-in desktop
captures ignored), 33 UI conformance checks and strict all-target Clippy. Native
fixtures exercised Codex and Claude decisions, actual Space/Enter disclosure
input, full copy, custom-answer draft preservation, read-only peeks and offscreen
controls. Flow child bounds were checked at 320px width and rem32. An initial
parallel Claude dynamic-diagram Tab-reveal failure passed in isolation and in the
final serial plan suite; the first failure is not claimed as a pass.

**Codex:** live production actor generated/imported the presentation, incorporated
selected and custom answers in the same session, suppressed duplicate update
sends, preserved the draft and reloaded finalized revision readiness. Approval
readiness was checked on a cloned store; no implementation approval was sent.
**Claude:** native fixture coverage passed; live generation was attempted but
failed before import because the installed CLI reported signed out. No account
credentials were changed.

Native Linux visual inspection remains unfinished: isolated captures returned
entirely black images while the monitor reported DPMS off. The opt-in capture
fixture also encountered its InputState teardown-handle leak; an unsuccessful
cleanup workaround was removed rather than claiming success. The task did not
change display power or install tooling. Actual dark/light/narrow/zoom visual
appearance and macOS/Windows runtime remain untested. Evidence is retained in the
original checkout under `.grove-artifacts/native-plan-shipping/`. No local app
installation, restart or release occurred.


## Compact provider settings (November 2026)

Providers combines account sign-in and version maintenance for Codex and Claude,
with an optional version-only OpenCode row when installed or needing attention.
MCP, checkout and reconnect controls are absent from Providers; conversation
Connections recovery retains its existing provider and checkout scope.

Linux GPUI checks passed 22 Settings tests, including keyboard activation,
provider ownership, collapse focus and action bounds at 900/500/320px with
16/24px rem; 33 conformance checks and 32 core account/updater tests also passed.
An isolated native QA app captured collapsed, Codex, Claude, sign-in waiting,
sign-out confirmation and external-credential states in dark/light at 900px and
dark at 500px with enlarged text. Inspection confirmed aligned actions and
wrapping without clipping in the inspected states. These are synthetic provider
snapshots, not live authentication or credential-mutation evidence.

**Codex:** live read-only CLI status reported signed in (exit 0).
**Claude:** live read-only CLI JSON status reported signed out (exit 1).
These probes verify installed CLI responses, not native-button-to-provider
behavior. Real browser callbacks, login/logout, provider installation/update
mutation, and macOS/Windows native rendering remain untested.

## Provider details cards and maintenance recovery

The Linux XWayland QA fixture compared the prior and revised Providers
screens at 900px with default text in light and dark themes and at 500px
with enlarged text in dark. The revised native layout was inspected against
the approved exploratory mock for aligned account and installation rows,
row-end chevrons, action wrapping, sign-out confirmation, browser handoff,
provider-code entry and external credentials. This was a visual comparison
across native and browser rendering, with no pixel-equivalence claim.

Twenty-five Settings, four updater entity, 33 UI conformance, 18 core
updater and 19 core connections tests passed. Codex and Claude Code account
and maintenance states were exercised with fixtures. Live browser callbacks,
credential changes, installer mutations, and macOS and Windows rendering
remain untested.

## Ten user/agent transcript turns (November 2026)

The default history window and reveal batch are ten turns, counting each user
message and the following agent response separately. Commentary and tool activity
stay together within the agent response. Linux checks passed 40 history-filtered
tests, the full-history measured-slot geometry/focus fixture, 33 UI conformance
checks, formatting and repository artifact policy. The shared history fixture
exercised Codex and Claude rendering, pointer/keyboard reveal and collapse,
minimap navigation, browse preservation, narrow widths and changed rem size.
Full-history layout fixtures explicitly expand after session initialization.

**Codex and Claude:** verified through synthetic GPUI fixtures only; live provider
transports and manual native appearance inspection remain untested. No
platform-specific behavior changed; macOS and Windows were not exercised.

## Composer startup work reuse (November 2026)

The Dashboard retains worktree rows, reuses matching results for ten seconds and
joins an existing refresh. Retry and worktree creation force discovery. Draft
commands wake the UI after enqueue instead of polling every 40ms. Provider input
scans are shared per scope for five seconds, fingerprint only the selected
provider's skills and carry their model key through discovery. Model lists expire
after 24 hours; warm remembered rows stay visible during refresh. Claude shares
its permission-help probe across matching executable/environment identities.

Linux checks passed 27 focused core cache/probe/wake tests, 66 Dashboard fixtures,
seven model-picker fixtures and 33 UI conformance tests. Dashboard fixtures cover
both Codex and Claude draft wake/coalescing, handoff, draft preservation, worktree
reuse/retry and returning after a workspace-discarded Git result. The new actual
Git regression initially assumed a parked scheduler meant subprocess completion;
it now awaits bounded completion notifications and follows real project navigation.
Two previously documented header-inset tests remain excluded; five Dashboard and
one picker opt-in fixtures were ignored in the ordinary filtered runs.

**Codex and Claude:** live metadata-only discovery passed cold/warm lookup,
model-only reuse in a fresh process and explicit refresh, using disposable Grove
configuration and empty checkouts. Diagnostic handshake counts were one for each
cold/warm process, zero for restarted model-only lookup and one for forced refresh.
These checks sent no model prompt and created no conversation state. Probe
coalescing, expiry and clock rollback were exercised with local automated tests;
24-hour expiry was not observed by waiting a day against a live provider.

Four fresh isolated Linux X11 captures were inspected: Codex and Claude Ready,
Codex expanded preparation (activated with native Space without altering the
draft), and Claude narrow Light error at changed rem zoom. The rendering owners
were unchanged by subsequent time-unit/lint and request-completion test repairs.
This is component inspection with synthetic sessions, not a live end-to-end
composer/send test. macOS/Windows runtime, OS IME/screen-reader interaction and
comparative CPU/latency benchmarks remain untested. No local installation,
user-app restart or release was performed.

Filesystem notifications, a single subscription-driven watcher service and full
composer-metadata persistence remain deferred. Per-session five-second watcher
timers remain, but matching scopes share their expensive input scans. On a cold
restart, expired disk model rows are not published before discovery completes.

## Main page composer preparation

The Dashboard composer shares worktree discovery, provider options, image and
attachment preparation, and first-message handoff progress in one status slot.
Codex and Claude both passed GPUI fixtures for overlap disclosure, stable idle/
loading geometry, draft and image ownership, worktree retry routing, blocked
keyboard submission, native-command Send access during catalog loading/errors,
and focus restoration when status controls disappear. The real Dashboard
replacement/adoption path is covered with synthetic session actors; observation
uses weak references and does not own provider lifetime.

The scoped Dashboard run passed 63 tests with five opt-in fixtures ignored and
two explicit baseline exclusions. Those two header-inset fixtures
(`dashboard_position_uses_its_own_inset_viewport` and
`dashboard_adoption_keeps_composer_anchored_on_first_frame`) also failed on a
fresh build of the captured base: they expect a viewport without the existing
48px header. The startup Ready-layout fixture now settles worktree preparation
before checking its anchor. A parallel catalog-generation failure was traced to
first-time test-config initialization changing the environment fingerprint;
that fixture now initializes the shared config before taking either fingerprint,
and the complete scoped rerun passed.

Linux X11 QA used a separate app identity and configuration with synthetic Codex
and Claude sessions. Ten fresh-process cases passed and were visually inspected:
Ready, overlapping preparation, expanded disclosure, long provider-option error,
and connection handoff for each provider. Native synthetic Space activated the
disclosure without changing the draft. Dark/Light appearance and a constrained
360px composer at 20px rem were exercised; narrow model summaries retain their
full text by wrapping within the Dashboard toolbar. Both narrow error captures
were rerun after that correction. Desktop tiling limited the ordinary capture
viewport to 701px logical width rather than the requested 900px.

The 33 UI conformance checks, eight reply-suggestion regressions, strict Clippy,
formatting, reference comparator and repository/tooling checks passed. Early
shared-cache zero-test results were discarded. Initial native capture attempts
had stale compositor frames and a fixture input-handle teardown leak; fresh
processes and explicit empty-root teardown corrected the harness and reruns
passed. These are component captures, not full Home-screen or live transport
checks. Live Codex and Claude prompt delivery, macOS/Windows rendering, native
pointer/retry interaction and animated spinner appearance remain untested;
reduced-motion marks were captured. No app installation, restart or release was
performed.


## Provider catalog reuse

Linux metadata-only checks used Codex CLI 0.167.2 and Claude Code 2.1.323 with
separate disposable Grove configuration, checkout and diagnostic directories.
Both providers passed cold discovery, warm lookup, model-only reuse in a fresh
process, reuse from another empty checkout, and explicit refresh. Diagnostic
subprocess-file counts were respectively 1, 0, 0 and 1 for cold, restarted,
other-checkout and forced-refresh runs. Codex advertised eight models and Claude
five. These were metadata handshakes, not model turns or conversation/resume tests;
no end-to-end prompt-delivery claim follows from them.

The core suite passed 923 tests with ten opt-in checks ignored and one existing
tmux test excluded. The excluded immediate server-recreation test failed during
the unfiltered run and reproduced on unchanged main on its third focused attempt.
Six picker fixtures and 13 deferred-session fixtures passed, including provider
scope, retained rows, stale replies, keyboard selection and draft preservation.
The cache-split provider-switch fixture seeds memory only and has a rejecting
launcher fallback, so a cache regression fails without launching installed CLIs.

Native Linux Dark captures showed seeded Ready, Refreshing and retained-model
failure states for both providers. A native Space keystroke activated Refresh
without touching the other provider. The cleanup leak in the initial QA fixture
was corrected and the rerun passed. Requested wide/narrow window bounds were
replaced by desktop sizing (2880×1800 and 1402×1708 physical captures), so the
intended 360px narrow window remains unverified. Native Light and macOS/Windows
rendering and provider/keychain behavior remain untested. The 33 UI conformance
checks and all-target strict Clippy passed. No application installation or restart
was performed.


## Platform-specific window controls

Windows/Linux controls occupy the far right of the whole window; the content
canvas starts below the full-width header so pane actions do not overlap.
macOS retains leading traffic lights and fullscreen behavior. Policy coverage
checks all three OS cases, Linux decoration ownership and advertised controls.
The 44 shell tests passed, including window-edge bounds at 1280/500/320px,
1x/1.5x zoom, fullscreen transitions, sidebar collapse and keyboard traversal.
The 33 conformance checks, seven icon tests and two XWayland decoration tests
passed. Removing XWayland support in an isolated mutation made its regression
fail. Formatting, repository-artifact policy and the optimized Linux build passed.

An isolated production Linux X11/XWayland app on Omarchy was visually inspected
in Grove Dark/Light, normal/narrow windows, long workspace names and 1.5x app
zoom. Controls remained at the window edge above the content toolbar. Rendered
resting glyph/background contrast was 7.78:1 dark and 5.32:1 light. A real X11
fullscreen request round-tripped. A synthetic state-only X11 maximize property
change switched the square to the restore glyph without resizing. Omarchy
ignored the EWMH maximize request; this is not a maximize-action pass. Portal
callback startup no longer reproduced the RefCell panic observed before the
borrow-release correction.

Native pointer injection did not reliably activate the controls. Native
click/hover/press, keyboard activation, minimize, close cleanup and drag/double-
click separation therefore remain unverified; GPUI keyboard fixtures and policy
tests do not replace that evidence. macOS and Windows native behavior is untested
on the Linux host. Direct Wayland is unsupported by Grove's X11-only Linux
bootstrap; traditional X11 server decorations were covered by policy tests only.
Codex and Claude shared session-header GPUI fixtures both passed. Live provider
boundaries are untested for both; provider transport behavior did not change.

The baseline Clippy style warnings in these paths and their window-control
fixtures were corrected mechanically during provider catalog delivery. No lint
rule was weakened.

## OS display scaling

Linux X11 startup selects an explicit `GPUI_X11_SCALE_FACTOR` first (including
`randr` mode), then valid `GDK_SCALE`, `Xft.dpi / 96`, physical RandR DPI, or 1x.
Eight selection regressions cover precedence, malformed automatic inputs,
fractional Xft DPI, explicit override errors and fallback. An isolated mutation
removing GDK selection made the original mismatch test fail at 2.5 versus 2.
The existing three X11 file-drop regressions and 33 UI conformance checks passed.

A disposable Linux GPUI probe used a separate app ID, the production native HTML
bridge, and no provider services or user configuration. On this desktop it logged
`GDK_SCALE: 2`; X11 image pixels measured matching native and HTML 100-logical-pixel
markers at 200 physical pixels, then 240 pixels with 1.2 app/rem and HTML zoom.
Additional environment-controlled runs measured 100/120 pixels at 1x and 125/150
pixels with an explicit 1.25 override. These exercise the renderer/bridge at
fractional scale, not a fractional desktop/compositor configuration. Host window
physical dimensions also matched the reported logical viewport times its scale.
No HTML bridge change was needed.

macOS keeps AppKit logical points, native backing-scale notifications and WKWebView
hosting. Windows keeps GPUI's default PerMonitorV2 manifest, effective monitor/window
DPI, `WM_DPICHANGED`, and WebView2 logical bounds with physical clipping. Those
pinned-source boundaries were inspected; neither platform's runtime or cross-monitor
behavior was tested on the Linux host. The X11 fix does not enter those backends.

Full-shell terminal/composer/menu inspection, pointer targeting, scrolling and
narrow-window clipping remain unverified for this patch. Codex and Claude transcript
surfaces and live transports were not exercised. The existing native HTML integration
script requires unavailable Xvfb tooling; the probe above does not replace that full
interaction suite. XSettings-only desktops, live Linux scale changes, mixed-DPI
monitor moves and compositor-side double-scaling configurations remain outside
this startup fix. Do not infer those outcomes from parser tests or marker pixels.

## Fuzzy composer completion

File, skill and slash-command completion share the existing launcher fuzzy matcher.
Codex and Claude catalog fixtures cover case-insensitive subsequences, ranking,
disabled skill exclusion, host-command deduplication and the skill result limit.
Live Codex and Claude catalogs and native popup/keyboard interaction for fuzzy
queries remain untested; source fixtures do not establish provider transport or
rendered behavior. No app installation or restart is part of this change.

## Ambient composer focus glow

Spread transitions now use the shared slow interval (220 ms) and easing in both
directions, retargeting from the current value on interruption. Two focused
state tests passed for intermediate values, reversal continuity, unchanged-target
redraws, exact settled endpoints and reduced-motion interruption. The Linux
Codex/Claude synthetic-transport native capture exercised focus/blur and inspected
settled endpoints; frame-by-frame native transition appearance, live provider
transport and macOS/Windows motion remain untested. Composer layout, compact
reply draft/keyboard behavior and all 33 conformance checks passed.


Follow-up: tightened the shadow footprint and added a ten-second opacity pulse
while focused. Blur retains a tighter, steady low-intensity glow; disabled and
collapsed inputs hide it. The effect is restricted to the exact Grove Dark and Grove Light themes (including exclusion
of custom copies). Theme-catalog restriction, composer edge alignment, compact
reply keyboard/draft/acknowledgment and 33 conformance checks passed. Linux native
fixtures exercised Codex and Claude with synthetic transports: reduced-motion
steady focus/toolbar blur in both Grove themes, Tokyo Night without glow, and
16/20px rem; a Dashboard composer fixture also captured a complete pulse with
focus and draft preservation. This Dashboard fixture includes the destination
tray, not the complete Home layout. Desktop tiling constrained captures to about
570px wide. Live Codex/Claude transport, native compact-reply pulse, full Home
placement, wide native rendering and macOS/Windows visuals remain untested.
No installation or restart was performed for this follow-up.

Previous implementation evidence (before the pulse follow-up):

Option B uses a shared, theme-owned blue ambient shadow behind the writing
surface. Linux native fixture captures exercised both Codex and Claude focus
and toolbar-focus blur, dark/light themes, and 16/20px rem with reduced motion.
The desktop constrained the QA viewport to about 570px despite resize requests;
native wide-window appearance remains untested. The existing GPUI edge-alignment
fixture passed both providers at 1200/600/400px and 16/20px rem. Input submission,
compact-reply keyboard/draft/acknowledgment, and 33 UI conformance tests passed.

Live Codex and Claude provider boundaries, native compact-reply appearance,
Dashboard placement, hover/disabled/loading combinations, nondefault themes,
and macOS/Windows rendering remain untested. This change does not modify
provider transport or install/restart the user app.

CI repair follow-up: all 33 formerly failing application cases passed in
separate Linux fixture processes, and all 43 Shell fixtures passed on the
base-integrated binary. These cover moved Grid/Settings focus and blocking,
responsive close-confirmation retention, Dashboard draft focus and narrow live
activity alignment. Native composer captures also exercised compacting status
for Codex and Claude after integrating the newer input renderer. Native manual
sidebar/confirmation interaction remains untested. The glow was visually checked
against the exploratory option-B direction; no measured-reference certification
is claimed.

## Responsive sidebar fitting and transcript insets

Navigation and Checkout now yield space using rem-aware width budgets; explicit
reopening remains available, and automatic fitting preserves saved preferences.
Transcript/composer insets use the allocated transcript pane. This is an initial
responsive pass, not verification of every transcript item at every width.

The Linux compile check and local build/install passed. The initial GPUI test
build exhausted disk space; clearing Grove build caches allowed the navigation
fitting regression to pass. Final checks passed: navigation fitting/manual reopening,
Checkout automatic fitting/manual controls, transcript/composer edge alignment
for both Codex and Claude fixtures at 1200/600/400px and 16/20px rem, and all
33 UI conformance tests. The installed Linux binary matched the local build
by SHA-256. Native interactive inspection (hover/focus, repeated
resize, themes and zoom) remains untested because native computer controls were
unavailable in this session. Live Codex and Claude provider checks are untested;
layout fixtures do not establish provider-boundary behavior. macOS and Windows
remain untested.

## Session context panel

Model-selection label correction: Codex identity now follows the composer
override/configured model rather than the model saved with occupancy. The
focused regression covers Terra-to-Sol selection, configured-model reset,
saved-measurement fallback, unchanged occupancy/metadata, and preservation of
Claude's measured model identity. Four panel tests and all 33 UI conformance
checks passed on Linux. The isolated native capture test passed; Codex Dark
and Claude Light with increased zoom were visually inspected using saved-session
fixtures. Those captures establish card rendering, not a live model switch.
Live Codex and Claude provider switching and native picker interaction remain
untested for this correction; macOS and Windows were not exercised. No local
installation was performed, following the explicitly invoked shipping skill.

The simplified variant-C card shows occupancy for Codex and up to five used
category bars for Claude: Messages, System prompt, Tools & MCP instructions,
Memory files, and Skills & agents. Category percentages, nested details,
request accounting and tool-activity diagnostics are omitted. Unknown/missing
categories are not fabricated; zero remains distinct from missing data.

Passed: three focused panel tests (including category aggregation, child-count
exclusion, provider/session ownership, streamed occupancy, idle-only automatic
measurement, equal-count new generations and pending-query coalescing), 27 core
context tests (including stale replies, optional-query timeout/error, model and
compaction behavior), and 33 UI conformance checks. The shared GPUI fixture uses
normalized snapshot events to exercise Codex/Claude selection and query routing;
it does not establish actual Claude wire behavior.

Linux isolated native captures inspected both Codex and Claude at constrained
380px card width in Dark and 300px card width in Light with increased rem zoom.
These constrain the real card inside the compositor window; they do not establish
full narrow-window navigation behavior. The five bars and fixed numeric column
remained contained. The exploratory HTML is not a certified measured native
reference; certification is unsupported on this Linux capture backend.

Live production Rust adapters with disposable cwd/config: Codex 0.167.0 passed
two turns, with occupancy changing 26154 → 32769 and measurement revision 3 → 4.
Claude Code 2.1.220 returned an initial full measurement (6727 used tokens), then
the first model turn failed because its OAuth session expired and could not be
refreshed. Claude’s post-turn full-measurement freshness remains **unverified**
until sign-in is restored. Other Claude category combinations and MCP attribution
have fixture coverage rather than live coverage. Native-button-to-provider
end-to-end behavior, pointer scrolling and macOS/Windows remain untested.

Formatting, artifact policy and whitespace checks passed. The optimized local
build/install passed and the installed binary matched the build byte for byte.

## Sidebar activity group headings

The expanded sidebar uses colored text for activity group headings and status icons on session rows.
macOS Metal and Chromium fixtures exercise Codex and Claude sessions in light
and dark themes. Check live activity transitions with both providers and
confirm native Windows and Linux rendering at normal and increased zoom.

## Home account contributions

Compact-header/local-time follow-up: the card now has an icon-only refresh at
heading right and the username immediately below the title. The calendar window
uses local today and sends each day's local midnight offset to GitHub (resolved
per date for DST), retaining GitHub contribution rules. An initial UTC-normalized
version failed the live sum check; preserving explicit local offsets passed the
124-day authenticated fetch. Five core regressions passed, including positive
and negative offsets; two UI tests (including long-account header geometry and
stable refresh bounds) and all 33 conformance checks passed. A six-run alternating
request-pattern comparison on the same 124 UTC dates/account measured serial
9.711/10.443/9.946s versus concurrent single-summary 2.838/3.230/3.564s; medians
9.946s and 3.230s. These are network-dependent loader measurements, not UI startup
benchmarks. Native visual inspection and manual refresh/tooltip/keyboard checks
remain unobserved because native computer-control APIs are unavailable in this
session; macOS/Windows and DST-transition runtime checks remain untested. Codex
and Claude live delivery were not exercised; this account card is provider independent.

Four-month follow-up: the inclusive UTC window now starts four calendar months
before today; 9px cells keep the grid within the compact card. A direct query
hit GitHub resource limits, so daily fields are now loaded in 40-day batches.
Each batch repeats the full-window totals and account identity; inconsistent
or errored batches are rejected. Four core tests, an authenticated 124-day live
fetch, three focused UI/theme tests and all 33 conformance checks passed. Native
Linux Dark/Light rest captures at 0.6 zoom showed the complete four-month grid
and summaries fitting the card. Formatting, artifact policy and the optimized
build passed. Native default-zoom/narrow-width interactions, manual refresh and
macOS/Windows remain untested for this follow-up.

Refresh-motion follow-up: the header uses shared Working and drawn-check marks
with account/action-scoped receipt tokens, the shared confirmation hold and
expiry, and a fixed action width. The contribution GPUI fixture now checks
unchanged action bounds across loading, success and restored rest plus the
reduced-motion static Working marker. Three focused tests, four shared receipt
tests and all 33 conformance checks passed. Native Linux timed captures observed
rotating work marks, success and restored rest in Dark, and static Working and
success marks with Reduce motion in Light, using real account loading at 0.6
zoom. Pointer-triggered manual refresh, the precise check-draw progression and
macOS/Windows remain untested.

Shorter-card follow-up: metrics are now two inline rows, Refresh is in the
heading, and the coverage note moved to the account-scope tooltip. Native Linux
rest captures in Grove Dark/Light at 0.6 zoom were inspected; the card was about
40% shorter in the matching captures. Three focused tests (including all theme
ramps), all 33 conformance checks, formatting, artifact policy and the optimized
build passed. Scope-tooltip hover and moved Refresh keyboard/pointer interactions
remain untested, as do macOS/Windows.

The Home-only account card uses live GitHub.com contribution totals through the
signed-in GitHub CLI account. Three core tests cover calendar-month boundaries,
summary/streak calculations, commit-only daily aggregation and rejected partial
responses; a separate authenticated live fetch passed. The final focused UI
suite passed three tests, including a density-level check, all 21 catalog theme
ramps (distinct levels and at least 3:1 occupied/empty contrast), and a Home-only
sign-in-state layout fixture at 1280px and 760px. All 33 conformance checks and
the optimized local build passed. An initial UI test build ran out of disk;
disposable compiler caches were cleared before the successful rerun.

Linux native rest captures use the final compact 10px cells, 2px gaps and live
account data at 0.6 UI zoom. All 21 catalog themes were
inspected together in a native panel contact sheet, with individual full-window
captures retained in the task's ignored artifacts. Grove Dark, Grove Light and
Tokyo Night Day were also inspected individually with the whole card visible. The installed local binary
matches the final tested build. Native default-zoom/narrow-width interaction,
day-tooltip hover, Refresh keyboard/pointer behavior and macOS/Windows remain
untested. The compositor rejected attempted QA window resizing; those attempts
are not native width coverage. Codex and Claude live sessions were not exercised;
this feature uses GitHub account data independently of either provider.

## Two-layer composer QA

The two-layer native composer retains the existing model/effort/speed card and
Access picker. Add context routes files/images into the attachment pipeline and
file, skill, and command prefixes into existing completion, preserving drafts.
The trailing model popup now anchors to the trigger's right edge so effort label
width changes do not move the slider during asynchronous updates.

Linux X11 QA used the optimized local binary with a disposable GROVE_CONFIG_DIR.
The Dashboard writing surface, joined destination strip, Add menu, reference
insertion, and existing model card were inspected in Grove Dark, including the
wrapping layout with Checkout open and a wider layout with it closed. The final focused composer rerun passed 40 tests with one ignored native fixture.
The model popup regression, context-meter strip check, model-label zoom fixture, Access
fixtures, and 33 conformance checks passed. Codex and Claude are verified by local
GPUI fixtures; live prompt delivery remains untested. Native light appearance,
full native zoom/keyboard-state coverage, and macOS/Windows remain untested.

Composer refinements passed five Access fixtures (including Codex and Claude
pointer selection), the destination sizing and project-picker draft-preservation
fixtures, the popup keyboard/anchor fixture, and 33 conformance checks. Linux
native inspection confirmed title-centered access icons, compact 16px text line
boxes with no extra gap, muted descriptions, square writing-box corners,
foreground-only toolbar/destination hover and open feedback, and project dropdown
initial badges with Home/Add icons for No project/New project. The Claude restore
fixture now clicks the rendered row bounds after scrolling rather than relying
on an obsolete fixed offset. These checks do not establish live provider delivery.

The task-jump regression `task_strip_docks_above_composer_toggles_and_jumps_to_task_start`
fails at the same transcript-alignment assertion on task-start f00b80f6 and the
updated build. It is excluded from the final focused composer rerun rather than
reported as passing. An initial parallel run overflowed a test thread stack; the
serial rerun uses RUST_MIN_STACK=16777216. A disk-full rebuild was retried after
removing task-created temporary build output. The ordinary installed app was not
replaced; delivery is the running isolated QA app.

Commands run from the repository root unless noted. Historical records below
are context for investigation, never fresh test results or product requirements.

## Mixed-content transcript rendering

Plan snapshots and Markdown sections are cached by accepted document/review
content; unrelated session updates no longer notify every retained plan. Generated
review-message summaries are cached within the owning snapshot. Static tables
reuse measured body/block geometry, including tables beside live code controls;
fixed-size user attachment thumbnails no longer force their entire row eager.
Native HTML, diagrams and interactive controls retain their existing safeguards.

Linux debug GPUI CPU replay (NoopTextSystem, seven warm samples per operation,
fixed saved inputs, 1000×900 test viewport) compared the task-start binary with
the final changes. These are CPU render/layout/paint timings, not displayed FPS,
GPU/compositor measurements, or live provider-boundary measurements:

| Workload | Baseline scroll p95 | Updated scroll p95 |
| --- | ---: | ---: |
| Saved conversation, 736 items | 304.85 ms | 221.94 ms |
| Twelve active plans | 830.52 ms | 706.44 ms |
| Mixed Markdown without plan controls | 423.27 ms | 305.34 ms |
| Plain prose, 200 items | 67.19 ms | 68.18 ms |

The saved-conversation reduction is 27.2%, below the proposed 30% p95 target.
The small plain-prose difference is inconclusive with this sample size. First
mount for the saved conversation fell from 2786 to 2451 ms (one sample each).
Further native frame-time attribution is still needed before declaring scrolling
smooth at the display refresh budget; full interactive-row virtualization has
not been introduced merely to reach the relative target.

Passed: 24 core plan tests; focused plan/approval/composer/preview checks; plan
snapshot reuse and selective-notification checks; mixed table/attachment cached
versus eager geometry and selection at narrow/default widths and changed zoom;
tables beside code controls with offscreen keyboard copy; streaming/manual
scrolling, static replacement, attachment sizing, transcript cache and HTML-return
checks; all 33 UI conformance checks. Codex and Claude are verified through local
native/transport fixtures only, not live provider sessions.

Linux native plan captures were inspected in dark/light themes with a table and
custom-answer composer. The requested narrow/zoom captures retained the same
pixel dimensions, and the zoom capture matched the normal image, so native
narrow/zoom appearance remains unverified despite the passing simulated checks.
The broader offscreen Tab-order test fails at the same assertion on the task-start
binary and the updated build; the new dedicated keyboard-copy check passed.
Live Codex and Claude scrolling/frame delivery, presented FPS, macOS and Windows
remain untested. Direct dependency-crate tests could not run from the excluded
workspace package; the changed table paths were exercised by Grove's integration
fixtures instead. The optimized local build, Linux bundle and installation
completed successfully; the user's running app was not restarted.

## Readable plan request summaries

Journaled plan-update and change-decisions requests render question/answer
summaries instead of protocol JSON, without changing stored or provider text.
Core checks cover exact-payload matching, custom-answer escaping, reloads, and
reopened decisions. Codex and Claude native fixtures verify readable transcript
text and unchanged source payloads. Linux light/dark captures were inspected;
live provider delivery, native narrow/zoom geometry, and macOS/Windows rendering
remain unverified for this presentation change.

## Plan discussion association

Section discussion actions now follow their grouped content and decisions and
name the target section. Eight plan fixtures (including Codex and Claude
composer/reference checks), 33 conformance checks, and the Linux native capture
test passed. Dark and light Linux captures were inspected for action placement.
Live Codex and Claude delivery, native narrow/zoom geometry, long-heading layout,
and macOS/Windows rendering remain unverified for this change.

## Long plan decision prompts

Decision prompts use their full content width above the Discuss action; the
compact action yields to the pane width while retaining its complete accessible
name and discussion target. Nine native plan tests passed (one screenshot test
ignored in the ordinary run), together with 33 UI conformance checks, formatting
and repository artifact checks. Codex and Claude native fixtures exercise long
QA prompt geometry and existing composer behavior; they do not establish live
provider delivery.

The macOS `views::native_plan::tests::long_decision_native_snapshots` fixture was
also run explicitly and passed. Inspected light/dark captures at 1000px and
400px with 16px rem showed readable prompts and bounded Discuss actions for the
provider fixtures. Captures are under `.grove-artifacts/long-plan-decision/`.
All 24px rem captures were blank theme backgrounds, so zoom visual coverage
failed and remains unverified despite the capture test passing. Live Codex and
Claude delivery and Linux/Windows native layout remain untested for this fix.

## Claude slash-command payloads

Claude submissions beginning with `/` preserve the command and its arguments
without appended Grove review-summary context, including host `/compact`.
Transport regression fixtures check the full outgoing payload; ordinary-message
queue fixtures retain review context. Live Claude command recognition and native
composer interaction remain untested for this fix. Codex transport is unchanged;
its unit coverage does not establish live provider behavior. No platform-specific
code changed; macOS and Windows execution remain untested.

## Description action hover

Describe changes and View description use the shared checkout row padding and
full-card-width hover target. A GPUI regression checks the action edges against
its controls container and preserves the leading icon inset. Six description
interaction tests and all 33 UI conformance checks passed. Linux native controls
captures were inspected with a standard checkout row alongside the dark hovered
generation action and the light hovered saved-description action. The capture
fixture now drives frames and removes its window on exit; initial blank captures
were not used as visual evidence. Codex and Claude are verified through the
existing description interaction fixtures; live generation and macOS/Windows
hover rendering remain untested.

## Fixed Checkout group order

The grouped Checkout uses directory tools, Changes, Git, Pull request, Scripts,
then Session (Plan before Agents), omitting absent groups without urgency-based
reordering. Offline GPUI coverage passed 18 checkout tests, six description
interaction tests and two plan-preview tests; all 33 UI source conformance
checks passed. Codex and Claude are each **verified through fixtures** for the
changed layout and existing description/agent interactions, not live provider
calls. The Linux native full-Sidebar capture also passed after correcting its
frame scheduling and window teardown; light/clean and dark/working captures were
inspected for stable group order and saved-description placement.

Remaining gaps: the desktop window manager overrode requested narrow window
sizes to 1424 × 1698 logical pixels. Narrow-width and changed-rem assertions are
GPUI TestPlatform evidence, not verified narrow/zoom desktop captures. Live
Codex and Claude calls, real PR writes, exhaustive combinations of the mock's
states, and macOS/Windows rendering remain untested for this grouping change.
The capture fixture starts no provider, shell script or GitHub mutation.

## Provider size-recovery smoke check

The opt-in `grove-core` example exercises production plan import and retry through
an authenticated Codex or Claude CLI. Build it with
`cargo build --locked -p grove-core --example oversized_artifact_smoke`.
For each provider, create fresh disposable configuration and empty working
directories, then run:

```sh
GROVE_CONFIG_DIR=<disposable-config> cargo run --locked -p grove-core \
  --example oversized_artifact_smoke -- codex <empty-disposable-cwd>
```

Repeat with `claude` and new directories. It writes oversized fixtures, requests
literal links from the provider, and checks size rejection and retry after shrink.
It never submits approval responses. This is a live provider operation, not an
ordinary offline test; HTML rendering and native interactions are outside its
scope. Historical logs remain in `.grove/qa/`; the method and limits are recorded below.

## Provider contract and lifecycle verification

The provider-neutral contract extraction preserves serialized state, legacy
imports and recovery locations. Linux core verification passed 802 tests with
9 ignored, excluding two environment tests that also failed on untouched
`e0f999b`: `finder_path_resolves_standard_user_install_and_preserves_path_priority`
and `gh_uses_recovered_gui_environment`. An initial full run also failed the
activity listener shutdown-timing assertion; isolated baseline and the final run
passed it. The original intermittent failure is not resolved by this work.

New Claude regression fixtures failed before the fixes: pending tool rows were
settled before authoritative idle, and `terminal_reason: api_error` could report
Done with `is_error: false`. Fixtures now cover late failed tool output and
terminal failure. Fixtures do not establish live SDK behavior.

Codex live production-actor smoke on Linux verified command streaming, duplicate
native-thread refusal, persisted resume with remembered context, interruption,
and process/recovery cleanup. Claude live initialization and duplicate native-thread
refusal succeeded, but its first model turn failed with expired OAuth that could
not refresh; Claude command, resume and interrupt live checks remain untested.
Cross-process OS lock refusal and reacquisition passed for both provider namespaces.
The native steering eligibility fixture passed for both providers, and all 33
source conformance checks passed. This is fixture/source coverage, not a
native-widget-to-live-provider end-to-end check.

Both live transports emitted metadata-only diagnostic files; records were checked
for the exact fixed metadata keys, per-file size limit and Unix `0600` permissions.
Actual provider payloads are intentionally absent. Native screenshot/interaction
inspection is untested (native computer control is unavailable); macOS and
Windows are untested. The shared steering eligibility expression is preserved.

## Outstanding verification follow-ups

Skill and slash-command completion icons: the shared renderer omits the leading
icon and slot for both lists. Native appearance, hover/focus and selection checks
remain untested (native computer control is unavailable). Codex and Claude live
completion checks are untested; this change was checked at source/build level.


Persistent right-panel toolbar spacing: the toolbar moved down by `SPACE_3XL`
to sit closer above the card. Native visual checks at normal/narrow widths,
light/dark themes and changed zoom remain untested; native computer-use is
unavailable in this session. Codex and Claude live checks are untested for this
provider-independent geometry change. macOS and Windows remain untested.

Transcript minimap tick restoration: live Codex and Claude provider checks and
native visual/interaction inspection are untested for this glyph-only rollback.
The shared renderer restores the prior tick geometry; no installation was requested.

Session-header title/status spacing: Codex and Claude GPUI fixtures verified the
4px title-to-status gap, status-before-edit ordering, and existing title-edit
interactions on Linux. Live Codex and Claude provider boundaries are untested
for this layout change. Native screenshot review at narrow widths, light/dark
themes and changed zoom remains untested, as do macOS and Windows.

Sidebar icon spacing: destination and workspace-selector gaps now use `SPACE_LG`.
The 33 source conformance checks passed, but
`single_sidebar_destinations_grouping_and_collapsed_geometry` failed its
destination-right-edge assertion (152px versus 204px). Native visual inspection
at normal/narrow widths, zoom, and light/dark themes remains unverified.


The retired September sidebar restoration tracker recorded the following gaps.
These are historical verification debt, not current behavior requirements or
fresh pass/fail findings. Reconcile each with current code and `product/design.md` before
checking it; several sidebar recipes and terminal lifecycle rules have since
changed. The old macOS inspection attempts were blocked by a locked desktop or
computer-use timeouts. This cleanup does not resolve those checks.

- Navigation: grouping/collapse, selected-session identity, Sessions priority and
  ordering, sidebar drag/persistence/reset, narrow layouts and mode switches.
- Project removal: successful opt-in worktree deletion while preserving the main
  checkout was not exercised by the old editor test; cancellation, partial errors
  and file preservation require the relevant current workflow.
- Worktrees: guarded deletion/progress, backend availability and launch failures,
  repeated run-script sessions, collapsed activity and lifecycle/focus retention.
- Launcher: recents/search, keyboard/focus, narrow layout, multi-root launch context
  and actual launched-session identity.
- Session rows: title truncation, activity age, stale context-root fallback and
  live Git counters; native diff file/patch layout, refresh and return focus.
- Standalone terminals: live shell title, OSC7 cwd versus launch-directory fallback,
  exit status and final/nonfinal close behavior. Use the current explicit-open
  lifecycle, not the old tracker's replacement-shell expectation.
- Keyboard: scoped launch, next/previous/direct session selection and numbered
  badges, waiting-session jump, tree/list/grid switching, terminal creation/close,
  PTY Tab/Ctrl+C and modal focus routing.
- Settings: reachability, scrolling, nested navigation, persistence, disabled/error
  states, keyboard focus return and archived-project handoff.
- Cross-cutting: normal/narrow geometry, zoom, type, grid borders and terminal
  padding. Inspect real native views and report Codex and Claude separately;
  historical unit/fixture checks do not establish live provider behavior.


## Historical size-recovery evidence

Before connecting, the harness writes two harmless fixtures into its temporary cwd: valid schema-v1 plan JSON padded with whitespace to 1,048,726 bytes, and HTML padded with an inert comment above 2 MiB. The provider prompt requests only literal Markdown links without tools/file access. The completed actual provider response is processed by the production actor. Assertions require structured plan size metadata (exact bytes, 1,048,576-byte limit, canonical path) and HTML link in actual assistant items. The harness then shrinks the plan itself and sends production RetryPlanImport for the same message/reference. Assertions require error removal and successful import.

Historical results retained from the original run: Codex verified; Claude verified. Both processes exited 0. See the raw provider logs linked below. Relocation/build checks do not constitute a fresh live provider run.

Scope limit: this checks live provider-to-production-plan-import behavior plus actual HTML response link presence. It does not exercise the HTML renderer, automatic file watcher/UI refresh, native recovery-card appearance, browser opening, or Reveal file interaction. Those require separate native checks.

Raw logs: [Codex](../.grove/qa/oversized-live-codex.log) and [Claude](../.grove/qa/oversized-live-claude.log).

## Historical Activity reply follow-ups

The implementation note for commit `325a778` reported Linux native inspection,
GPUI fixtures for Codex and Claude, and live Codex actor delivery. It explicitly
left live Claude delivery untested because OAuth refresh failed, and left macOS
and Windows untested. Fixtures did not establish native-widget-to-live-provider
end-to-end behavior. Per-element backdrop blur was unsupported; no measured
reference certification was claimed. Reverify these boundaries when touched.

The broad composer run reported 42 passes and a baseline-reproduced failure in
`task_strip_docks_above_composer_toggles_and_jumps_to_task_start`. Strict Clippy and
formatting also had recorded baseline failures. These are historical reports,
not fresh results or authorization to change unrelated code.

## Historical checkout-terminal follow-ups

The implementation note for `be4a2bd01feba7362c8333cb88be4ce157de9cf5`
(starting revision `82ce9b689a900ecf6cc4ef35d3bdbe48b7102232`) reported
1,105 passes, 11 failures independently reproduced on its starting revision,
and 7 ignored tests. Focused Checkout/Home/pane checks and a real linked-worktree
shell integration passed in that run. Linux/XWayland native inspection observed
`pwd` in the checkout-owned PTY; light expanded-pane and raster motion states
remained unverified. Home Activity/composer overlap was also reported on its
starting revision. Both providers had draft-preservation fixtures, but live
Codex and Claude boundaries were untested; macOS and Windows were untested.

These summaries preserve useful limitations from retired scratch notes. Their
screenshots and baseline logs are not current acceptance evidence. Run the
relevant checks against the actual checkout before claiming any gap resolved.

## Composer code font follow-up

The composer code-font repair applies JetBrains Mono to inline and fenced code
and measures wrapping with those font spans; code decorations no longer draw
fragmented outlines around each source line. Native visual inspection at normal
and narrow widths, light/dark themes and rem zoom remains outstanding on Linux,
macOS and Windows. Codex and Claude share this composer path; fixture checks
do not establish live provider delivery or native visual appearance.

## Review summary chevron alignment (November 2026)

The disclosure chevron now centers within the first body-text line box rather
than the top of the multiline block. Focused review-summary tests passed,
including expand/collapse and narrow-width/zoom fixture interactions. Codex and
Claude completion selection and link parsing were verified with fixtures only;
live provider paths remain untested. Native screenshot inspection of alignment
in light/dark themes and at changed zoom remains untested on Linux, macOS and
Windows.

## Activity category review settling

The Review category retains pending reviewed rows while the pointer remains
inside it, including sibling rows and gaps; leaving starts a fresh 400 ms delay.
Linux GPUI timer-state checks cover category entry/return cancellation, the
400 ms endpoint, keyboard focus gating, and new work bypassing the hold.
These invoke the shared state handlers, not real pointer events or providers.
Codex: live provider path untested. Claude: live provider path untested.
Native category pointer crossing and visual inspection remain untested;
macOS and Windows remain untested. The environment has no enabled native
computer-use surface for this interaction check.

## Sidebar activity-group settling and motion

Activity-group placement now waits for a stable 500 ms destination, with immediate
Needs you entry and live status marks. Linux pure state checks cover burst
coalescing, cancellation and the exact settling boundary. Linux GPUI motion
fixtures exercise Codex and Claude session metadata, passive departing rows,
destination entrances, lifecycle closure and reduced-motion endpoints. These
are fixture checks, not live provider-boundary verification: Codex live is
untested; Claude live is untested. Native visual inspection, real pointer and
keyboard focus across moves, light/dark themes, narrow widths and zoom remain
untested; macOS and Windows remain untested. No enabled native computer-use
surface is available for those visual checks in this session.

## Checkout push motion

The option B rising-arrow push indicator has a Linux native capture fixture (`push_animation_linux_capture`). The initial X11 capture produced blank images, so native appearance, motion continuity, narrow layout, light/dark contrast and reduced-motion rendering remain unverified. Real remote push success/failure was not exercised. macOS and Windows remain untested.

Push completion confirmation: option C uses a 440 ms check draw followed by a three-second receipt. Timing, stale expiry and checkout ownership have focused offline tests. Native draw appearance/continuity and reduced-motion rendering remain unverified after the earlier blank X11 captures; real remote success/failure, macOS and Windows are untested. This change was explicitly delivered without installation.

## Side-panel action feedback acceptance

The side panel now shares rotating working marks and 440 ms drawn completion checks followed by a three-second hold. The lifecycle is owned by checkout/action identities and script run IDs; failures do not create completion receipts. New Git work supersedes previous Git receipts. Create PR is a browser-form handoff, unlike the current-chat prompt and CI queues. Script stopping requests termination and waits for observed PTY exit before its receipt/removal.

Linux offline evidence: four shared receipt tests cover owner isolation, stale completion/expiry, reading deadlines and retained-row collapse. Thirteen terminal tests, including a real PTY stop/observed-exit check, 18 checkout tests, 10 local Git regressions, the script-cwd regression and all 33 source conformance checks passed. Native GPUI test fixtures cover fixed icon/label slots, narrow/default widths and inert completed controls. Codex and Claude are verified only through transport-channel fixtures for named prompt queueing/draft preservation and fresh resolution drafts; neither is a live provider-boundary check. Current Linux X11 captures of the shared native action rows were inspected in Grove Dark and Grove Light at rem 16 and in reduced-motion Grove Dark at rem 20. Early/later native frames show ring rotation and check-stroke reveal; reduced-motion frames are identical. The native fixture uses a long branch label, and GPUI layout/input fixtures cover 280/180 logical-pixel widths and disabled activation. Sampled working/success foreground-to-card contrast is dark working: 7.60:1; dark success: 9.92:1; light working: 6.16:1; light success: 6.14:1. Full end-to-end native flows for every action, live Codex and Claude CI/prompt handoffs, real GitHub PR operations, macOS and Windows remain untested. The requested delivery endpoint is commit only, with no installation.

## Browser link restoration (Linux, commit-only)

Browser-labeled local links again launch the default browser; the file viewer
also provides a centered browser action for HTML, PDF, SVG and common raster
images. Focused browser/file-viewer checks passed 14 tests, including native
GPUI layout bounds at 240/500 logical pixels and rem 16/20. All 33 source
conformance checks passed. Codex and Claude ordinary local-file viewer behavior
passed through the shared GPUI transport fixture; live provider-boundary behavior
is untested for both. Actual browser process launch, native screenshot/state QA,
macOS and Windows remain untested. No installation was performed.

The combined working tree's core run passed 801 tests with 9 ignored and failed
three: `rejects_browser_duplicate_and_oversized_requests`,
`finder_path_resolves_standard_user_install_and_preserves_path_priority`, and
`gh_uses_recovered_gui_environment`. The latter two were already documented
above; this run does not establish the cause of the activity test failure.

## Describe changes

The panel-controls follow-up passed ten focused native reader/lifecycle fixtures,
including source-menu pointer/keyboard selection, Enter reopening, Escape/focus
restoration, single-source visibility, loading rejection and PR-only fallback.
Saved-page navigation fixtures cover both Codex and Claude; live provider calls
were not repeated for this UI change. Linux production-control captures were
inspected for local generation, source selection, saved navigation and staleness
in dark and light themes. The changed-rem capture did not produce usable content,
so zoom appearance remains unverified; this does not close the full-shell light
rendering gap recorded below. The 33 UI conformance checks also passed.

The current workflow creates a retained provider conversation and stores one
canonical result per PR or local checkout. Focused engine tests cover immutable
capture, cancellation, malformed/unknown/duplicate results, bounded conversation
imports, omission coverage, PR pagination and head/base/body guards. The eight-word
summary target is editorial; nine-word bullets remain valid, while the existing
one-to-four bullet, character, type, path and diagram limits remain enforced.
PR freshness can be checked from another checkout; publishing still requires the
capture checkout or regeneration there.

The delivery run passed 29 combined engine/storage tests, five command-parser
tests, the independent-conversation preference test, nine native reader/lifecycle
tests, the conversation-presentation test and the shared Codex/Claude composer
fixture. Opt-in native captures and live-provider acceptance are ignored by
ordinary test runs and were exercised separately below.

Storage checks exercise restart reload, stable source paths, PR normalization,
local-root isolation, private files, corruption preservation, pending capture
recovery, unique generation attempts, old-request rejection, terminal retirement,
and canonical-result publication guards. Imports compare their own generation
token under a cross-process source lock. A superseded or canceled request cannot
replace the canonical result, delete a newer job or be revived after retirement.

Codex and Claude native fixtures exercise the real linked Describe changes panel
action even without local edits or an attached PR, Conversation/Escape return,
focus and draft/image preservation, stale publishing rejection and session
isolation. Request-matching fixtures cover repeated generations, restart,
incomplete output and a completed captured turn followed by an active or failed
unrelated turn. Fresh-session checks preserve provider/model preferences while
clearing conversation ownership and retaining the originating draft.

A live normal Codex conversation generated and persisted a local description in
an isolated configuration; reopening the store returned the same canonical result,
and fixture HEAD, index and working state stayed unchanged. The initial default
model was unavailable to this account; an isolated supported-model override passed
without changing global configuration. A normal PR #17 conversation returned a
20-file result but exposed the former eight-word hard rejection. After the bounded
validator fix, the exact retained response was imported against its original
pending snapshot and persisted/reloaded successfully, without another model call.
The supported smoke is `describe_session_smoke`, with an empty temporary
`GROVE_CONFIG_DIR` and optional `GROVE_DESCRIPTION_SMOKE_MODEL` override. Claude's
auth check reported signed out; no live Claude generation ran. No PR body was
published by these checks.

A live native Linux acceptance also passed from `Sidebar.invoke_description_skill`:
it created a distinct Codex session/key, preserved the source draft, captured the
local fixture, completed the normal provider turn, imported and saved the result,
reloaded the same canonical result/link, cleared its pending job, returned to the
new conversation and reopened the same reader with native right-panel Enter.
Changing the isolated fixture produced staleness while preserving the saved data.
The owned provider's shutdown acknowledgment was required for success. This starts
at the native skill handler; the composer Submit boundary is fixture-tested
separately. An initial acceptance attempt reached successful generation/import but
looked in the wrong test configuration: SettingsState's test isolation replaced
GROVE_CONFIG_DIR. The maintained harness now requires matching empty
GROVE_CONFIG_DIR and GROVE_TEST_CONFIG_DIR and checks the resolved path before
starting. The corrected run passed without writes to user configuration.

Linux native full-shell QA uses an isolated configuration and mocked session
connection. It observes the actual Sidebar, Checkout card, conversation, linked
button and native reader. This is distinct from the live core-provider smoke;
the live acceptance below separately exercises the normal provider. Actual
Codex mock shell captures at 569.6 by 679.2 and 1424 by 1698 logical pixels passed
native Enter/Escape navigation, retained drafts, reader/panel coexistence and stale
state. Capture found and corrected a narrow header/toolbar overlap and a linked
action below the card's visible scroll area; the action now leads the card and
the header reserves the toolbar's shared width. Narrow and wide dark recaptures
were inspected after the fixes. The requested light candidate still captured a
dark frame despite Light metadata, so light appearance remains unverified.
Native captures require a 16 MiB test stack in this environment; the default-stack
attempt overflowed. The initial window measured about 570 by 679 logical pixels
due to X11 scale; capture metadata records actual dimensions rather than treating
requested window size as evidence. macOS, Windows and optional Mermaid appearance
remain unverified for this revision.

The full workspace and strict Clippy suites were not rerun for this correction.
Earlier broad checks had unresolved approvals, measured-message/task-strip and
GUI-environment failures; those are not established as fixed by focused feature
checks. Formatting, compilation and repository-artifact policy remain delivery
checks; focused suites do not imply a green full workspace.

Transcript file-link explorer visibility: the shared sidebar now opens the owning
explorer with a file viewer and returns to the side panel when the viewer closes.
Regression fixtures cover Codex and Claude browser-to-transcript event routing,
initially hidden/shown explorer states, and nested-file ancestor expansion without
broadening the root for outside-checkout links. Live Codex and Claude provider
checks and native pointer/keyboard/screenshot QA remain untested for this change;
fixture assertions do not establish those outcomes.

## Built-in prompt customization and richer descriptions

Settings → Prompts provides saved writing overrides for commit messages, PR text,
Describe changes and session titles. Offline evidence includes prompt storage and
fallback tests, legacy description loading, Markdown/export validation, repeated
PR section replacement, the Settings save/restore/draft-preservation fixture, and
all 33 UI conformance checks. The Settings fixture also checks a large rendered
editor height. Linux native Settings captures were inspected in Grove Light and
Grove Dark, including changed rem sizing. The desktop window manager overrides
requested window sizes; these captures do not establish narrow-window behavior.

Live Codex checks passed saved custom commit and PR structured writing, plus a
normal retained Describe changes conversation requesting an exact heading and
table. The description was validated, saved and reloaded with the captured source
still current; fixture HEAD, index and working state remained unchanged. The
structured-writing smoke does not commit or exercise the real GitHub compare/form
handoff. Live session-title customization and real GitHub publication remain
untested. Claude's normal-session check failed because its OAuth session expired
and could not refresh; its isolated structured-writing check also failed. Live
Claude customization is therefore unverified, despite shared offline coverage.

The broad core run passed 842 tests, failed three and ignored nine. Sequential
reruns still failed the executable-resolution and recovered-GitHub-environment
fixtures because installed Codex/GitHub executables were selected instead of their
fixture executables. The tmux startup-environment check passed in isolation. These
failures were retained rather than changing unrelated executable discovery.
macOS and Windows execution and exhaustive native hover/focus/error states remain
untested. Long title instructions are transported on stdin to avoid oversized
Windows command-line arguments; command-shaping tests do not establish Windows
runtime behavior.

The native description fixture passed after synchronizing captures with actual
platform frames. Inspected custom dark/wide and light/500-pixel-reader/rem-20
captures show the requested table and highlighted code, with file walkthrough
and coverage retained. This establishes the constrained native reader fixture,
not a full narrow desktop-window interaction. The title argument regression
suite passed 18 tests (four live tests ignored); the final enlarged-editor test
and conformance rerun also passed. The real PR comparison flow may safely refuse
comparisons beyond GitHub's default 250-commit page; no real GitHub PR form or
publication was exercised in this run.

## Prompt Settings compact picker (2026-11-06)

The selected variant A replaced the four-editor stack with a two-by-two picker,
one full-width native editor, independent draft status, byte count and a collapsed
read-only requirements disclosure. Save and Restore stay in the shared action
row. The automatic-save notice is excluded from this explicit-save category.
The existing generation, storage and provider contracts were not changed by this
presentation pass.

All 19 Settings tests and 33 UI conformance checks passed. GPUI input/layout
fixtures exercised independent draft preservation across prompt/category switches,
Space typing, Tab/Enter selection, a focused Space disclosure action, reduced-motion
expanded/collapsed geometry, empty-save rejection, Save/Restore persistence, and
480px layout at rem 16/24. These are synthetic input fixtures, not OS-level pointer
or screen-reader testing. Native Linux X11 captures were inspected for Grove Dark
and Light, default/unsaved state, the long session-title prompt, expanded contracts,
and a constrained 480px content area at rem 16/24. The desktop window remained
larger than the constrained content area. Eight final isolated capture invocations
passed; an initial requirements launch stalled and passed on retry. Earlier
cross-theme capture lag and input-handler teardown failures were resolved by
capturing one state per app and flushing input ownership before shutdown.
Evidence: `.grove-artifacts/prompt-settings-design-v1/` (Settings/conformance logs,
`native-v6/900`, `native-v6/480`, and the requirements retry log). Supporting-text
contrast from the native palette is 8.18:1 dark / 5.70:1 light; editor text is
16.09:1 dark / 16.00:1 light. This does not establish full accessibility conformance.

The exploratory HTML remains a layout direction, not a measured native reference:
the reference author command reports native capture unsupported on Linux, and the
current typed vocabulary does not cover this wrapping editable form. Certified
reference parity, macOS/Windows runtime, OS-level hover/press/release inspection,
and animated interruption/exit inspection remain untested. Codex and Claude live
provider-boundary behavior was not re-run for this Settings-only presentation
change; both remain untested in this pass, with prior generation evidence and
Claude authentication limitations recorded above. Formatting, whitespace and
repository artifact checks passed before installation.

The final `./install.sh` completed successfully; the installed `~/.local/bin/grove`
matched `target/local/grove` byte-for-byte. Delivery stayed on `feat/new-sidebar`
without a commit, push, PR or release.


## Retained Review parity

Review uses the shared retained analysis controller and a private typed store.
Eleven core Review tests passed: existing finding grounding/coverage, strict
conversation import, canonical restart reload, and derived-cache reconstruction.
Only authoritative fields are persisted; legacy derived file text is ignored and
rebuilt through the validator. Five command parser/completion checks passed after
making a skill-text assertion independent of Markdown line wrapping.

Seven focused feature tests passed, covering native source-picker keyboard and
disabled behavior, captured diff/Escape, stale results, narrow back bounds, a
both-provider channel fixture for retained result recovery/permanent View and
same Conversation, factory model/draft preservation, and linked external PR
routing without a registered checkout. The recovery fixture uses a fresh
controller, explicit Idle/result-none wait, observed Sidebar updates and a
refreshed frame. It does not treat an old in-memory cached result as a restart.
Missing initial results expose explicit generation without automatic resubmission.
Dashboard/normal-composer routing was also exercised before catalog readiness.
Nine prompt/settings checks, four shared controller checks and 33 source
conformance checks passed. Production compilation and formatting passed. Strict
core/UI Clippy remains red on inherited diagnostics; the final logs contain no
Review, review-skill or newly shared-controller/matcher diagnostic references.

A normal Codex conversation in an isolated disposable Grove configuration passed
with a persisted custom Review prompt. It returned a requested Markdown heading
and table plus a grounded P1 authorization-regression finding, saved/reloaded the
canonical result, retired its pending request, remained current and preserved
HEAD, index and working state. Its owned provider process acknowledged shutdown.
This was normal transport, not the old isolated one-shot helper. That first run
used the backend default model without recording its resolved identity; future
smoke output records model and resolved_model. Claude authentication was checked
again and reported signed out, so live Claude remains unverified. No real GitHub
review or PR write was performed.

Linux production-widget captures cover Local/both sources, selected source,
saved/stale controls and light/zoom variants; inspected controls were readable
without overlap. The menu raster did not display choices and does not establish
popup visual correctness; keyboard selection has separate native test evidence.
Reader captures use frozen validated-shape fixture content rather than a complete
main-composer/provider handoff. Native full-shell flows, animated lifecycle,
live main-composer end-to-end, macOS and Windows remain untested. A constrained
320-logical-pixel reader is distinct from the wider outer native window, as
recorded in capture metadata.
review or PR write was performed. Full application shell flows, macOS and Windows
remain untested until separately observed.

## Section-scoped Describe and Review menus

The checkout's Local changes and Pull request headers now own persistent overflow
menus. Ask command routing, prompt settings, reader, core generation, smoke examples
and bundled guidance were removed. A repository identifier sweep found no remaining
Ask feature references; general provider questions and Side chat are separate
features and remain supported.

Linux fixture checks cover source-specific menu entries, Enter/Escape and focus
restoration, native Tab-stop traversal, saved/stale/working states, retained results
on clean/detached sources, and a retained explicit PR alongside a different attached
PR. Codex and Claude fixture cases preserve draft/session ownership and verify
composer/Dashboard routing without submitting the originating draft. The focused
sidebar, retained-controller, routing, Settings and all 33 UI conformance checks
passed. Changed Rust formatting and repository artifact checks passed.

Native X11 fixtures exercise actual Grove headers, menus and retained readers.
Full-shell captures show the new placement and keyboard reader round trips for
Codex and Claude fixtures. Isolated header captures cover dark/light and an actual 180-pixel-wide component.
The requested native zoom capture did not establish a changed rendered scale.
Window-manager tiling prevented the requested full-shell resize;
full-shell captures labelled light still rendered dark, so those labels do not
establish full-shell narrow/light verification. These captures are exploratory
native QA, not a certified macOS measured-reference parity result. macOS and
Windows were not exercised.

Live Codex Describe and Review retained-conversation smokes passed canonical
reload, pending cleanup, current snapshots and unchanged fixture HEAD/index/work
state. They bypass the new menus and have no originating composer: live menu
invocation and draft preservation are not established by them. Claude reached the
normal provider boundary but both attempts failed with expired OAuth credentials;
Claude live generation remains unverified. No account configuration was changed.

A broader core run passed 872 tests with 9 ignored and 3 failures. The agent-path
and recovered-GitHub-CLI tests also fail individually because installed executables
are selected instead of their fixture executables; their owning source files are
unchanged by this work. The tmux environment test passed individually after failing
in the parallel run. The broad suite is therefore not a clean pass. Logs and native
evidence for this run live under ignored `.grove-artifacts/change-tools-exploration/`
and the section-menus/section-menu native capture directories.

The review-specific isolated menu capture retained an earlier frame; it is not
independent visual evidence for Review. The inspected shared menu capture shows
both Describe and Review entries, while Review reader/session behavior is covered
by fixtures. Final `./install.sh` succeeded on Linux using the local profile;
`~/.local/bin/grove` matched `target/local/grove` by SHA-256 after installation.

## Main-conversation MCP connection warnings

Codex and Claude are **verified live on Linux** with the production Rust
transports and installed Codex 0.167.0 / Claude Code 2.1.220 CLIs. The
`mcp_connections_smoke` example configures a deliberately failing stdio server:
both transports emitted a visible transcript warning naming the server with its
connection error while retaining Idle conversation state and no fatal error.
The smoke makes no model requests and uses no Jira credentials. Build with
`cargo build -p grove-core --example mcp_connections_smoke`, then run each provider
with a separate disposable `GROVE_CONFIG_DIR` and cwd.

Regression fixtures cover Codex thread isolation, duplicate suppression and
reauthentication guidance; Claude initialization inventory, health polling,
unsupported/unanswered queries, recovery and configuration acknowledgment while a
health request is pending. Both primary regressions failed before implementation.
The core suite passed 878 tests with 9 ignored, excluding two environment lookup
tests that also failed on unchanged `353397b`. Strict Clippy emitted the same 31
diagnostics on that baseline and this change. All 33 UI source conformance checks,
formatting and the artifact policy check passed. The existing GPUI provider-warning
layout fixture passed at normal/narrow widths for both Codex and Claude; this is
fixture evidence, not desktop visual inspection.

Remaining gaps: authenticated Jira on the user's other machine, model-turn Claude
verification (local provider OAuth is expired), macOS/Windows runtime behavior,
older CLI versions, and desktop visual inspection are untested. The fix exposes
provider-reported failures; it does not establish or repair the remote Jira
failure's underlying authentication/network cause. The default local installation
completed successfully after the final code changes.

## Prompts Settings removal (2026-11-06)

The Prompts category, editor, draft state and dedicated fixtures were removed.
Built-in generation and saved override compatibility remain. Linux verification:
18 Settings-related tests and 33 UI conformance checks passed, along with
formatting and repository artifact checks. The existing isolated native Settings
capture fixture showed General, Agents, Terminal, Privacy and About in light and
dark at rem 16. Its rem 24 capture was blank, so enlarged-zoom native visual
inspection remains unverified; GPUI geometry tests passed. Evidence is in
`.grove-artifacts/remove-prompts/` and the fixture's external temporary captures.
macOS and Windows native rendering were untested. Codex and Claude live provider
behavior was untested; this removal changes only Settings UI, and no live
generation was exercised.

Checkout menu alignment follow-up (2026-11-06): the Linux GPUI Checkout layout fixture passed, including equal trailing bounds for Local changes, Git and Scripts overflow controls, and absence of the duplicate Add script row. The script register/editor interaction fixture and all 33 source conformance checks passed; repository artifact policy passed. The layout fixture's stale expectation for a standalone Describe changes row was updated to the existing section-menu behavior. Actual native screenshot/hover/focus inspection, light/dark and zoom appearance, and macOS/Windows rendering remain untested because native computer control is unavailable. Codex and Claude were exercised only as session fixtures within the layout test; live provider behavior is untested for both and no provider transport behavior changed.

## Grouped transcript provider failures

Adjacent provider diagnostics now share a collapsed disclosure, with literal
saved notices preserved. Linux GPUI fixtures verified Codex and Claude grouping,
separation at intervening messages, click/Space/Enter expansion and shared text
coalescing; existing rail checks passed at 1000/560 widths for both providers.
The focused provider suite passed 23 tests and all 33 UI conformance checks passed.
Live production-transport MCP startup failure probes passed for **Codex** and
**Claude**, each retaining an Idle conversation with a provider notice; these
probes do not exercise native UI input or authentication recovery.
An isolated Linux X11 fixture was inspected collapsed/expanded in Grove Dark and
expanded in Grove Light. The capture requested rem 20 for the light frame but
rendered geometry stayed unchanged, so changed-zoom native appearance remains
unverified. Native narrow-window, hover/focus contrast, screen-reader interaction,
macOS and Windows remain untested. Artifacts and logs are under
`.grove-artifacts/error-disclosure/`. Expand/collapse is immediate input feedback,
matching existing transcript work/tool disclosures.

HTML browser action: Linux `cargo check` and repository artifact policy passed.
The persistent inline/expanded action and fenced-document export still need native
visual and keyboard checks (normal/narrow widths, themes and zoom), browser-launch
interaction checks, and live Codex and Claude transcript checks. Neither provider
was exercised live for this change; macOS and Windows remain untested.

## Contextual plan decisions and finalization (2026-11-06)

The plan reader now places decisions beside Markdown sections, routes custom
answers and discussion through the existing composer, and removes the duplicate
plan-ready/review form. Exact submitted answers must be incorporated into a new
immutable finalized revision before approval. Changing finalized decisions
revokes readiness and requests a new decision draft. Unsaved custom answers and
the ordinary text/image/reference draft are retained independently.

Linux verification: 37 core plan tests passed. Native GPUI fixtures exercised
Codex and Claude custom-answer events, save/cancel and delayed acknowledgment,
stale unrelated errors, draft restoration, exact-revision discussion, read-only
peek, keyboard/source focus, narrow/wide footer geometry and approval gating.
All 33 UI conformance checks and repository artifact policy passed.

Live **Codex** production transport generated a two-decision plan, accepted mixed
selected/custom answers through one update despite duplicate submission, imported
a finalized revision and restored readiness after persisted-session reload.
Approval readiness was checked on a clone; no live implementation approval was
sent. Live **Claude** was attempted but blocked before generation by expired
OAuth; its provider boundary remains unverified. Native fixtures do not establish
live widget-to-provider end-to-end behavior for either provider.

Isolated Linux native captures and logs are under
`.grove-artifacts/plan-implementation/`. macOS/Windows, screen-reader behavior,
measured focus contrast, and cognitive-load benefits remain unverified. No
reference-parity certificate is claimed for the exploratory mock.

The ignored Linux capture fixture passed after releasing the focused platform
input handler before window shutdown; earlier runs captured the UI but failed
cleanup. Dark/light plan and custom-answer screenshots were inspected. Requested
narrow/rem-20 captures retained the compositor's original geometry, so native
narrow/zoom visual coverage remains unverified despite fixture geometry checks.
The final focused application run passed 8 tests (2 desktop capture tests ignored);
the dedicated Linux capture passed separately. Five native-plan unit/fixture
checks also passed. Immediate answer/focus/disabled transitions retain existing
input-feedback behavior; earlier revision disclosure is immediate.
The final `./install.sh` local-profile build and bundle succeeded, installing the
Linux executable and desktop launcher under the user's local application paths.

## Long transcript performance (2026-11-09, in progress)

The current optimization work retains prepared plan content, measured offscreen
plan/tool geometry and real keyboard actions, caches rich-message/work indexes,
and retains mounted diagram previews independently of the shared raster cache.
An ordered-insertion fast path in the existing vendored sum_tree reduces focus
registration costs; its 11 tests passed, including retained-snapshot and mixed
insertion/replacement/removal parity with BTreeMap.

Linux native CPU scene-build measurements expose the **entire** history and use
normal view invalidation rather than a full-window refresh. At the compositor's
actual 569.6 × 679.2 logical viewport, 21-sample medians for 1/12/48 rich plans
were 6.92/14.16/45.55 ms, versus 9.27/76.18/311.78 ms with offscreen-plan reuse
disabled in the same optimized test binary. These are scene-construction times,
not GPU/compositor FPS; long histories still materially exceed short histories.
Earlier 48-plan measurements that exposed only the latest 20 turns are not full
history evidence. Offscreen-diagram reuse subsequently reduced the same-binary 48-plan median
from 44.41 to 30.57 ms (p95 53.19 to 36.91 ms).

Four offscreen-plan fixtures passed for **Codex and Claude**, covering real
control order/actions and dynamic diagrams. The new diagram geometry/keyboard
fixture and all 18 Mermaid tests passed. Earlier transcript selection, footer,
minimap, tool, index and conformance checks passed; the current targeted pass covered 78 application tests, including both-provider
message/tool behavior, plans, diagrams, selection, streaming, minimap and all
33 conformance checks. This was not a full application test run. Native wheel-event checks on 1/48-plan histories
preserved all items and returned exactly to the initial scroll position. A
before/after native screenshot for the sum_tree change had zero differing pixels;
this is one viewport, not comprehensive visual or interaction certification.

Live **Codex** plan-finalization transport passed generation, selected/custom
answers, duplicate suppression, persisted reload and stale approval gating;
readiness was checked without sending implementation approval. Live **Claude**
was attempted but blocked by expired OAuth. Neither result establishes live
widget-to-provider coverage for all transcript components. Linux native mixed-content benchmarks completed, but compositor smoothness,
remaining native interaction states, changed-width/theme/zoom appearance, and
macOS/Windows remain unverified. The final local-profile production build and
`./install.sh` succeeded; the installed executable matched the built executable
by SHA-256. The running user app was not restarted.
Temporary logs and workloads are in `.grove-artifacts/performance-followup/`.


Offscreen message/footer/work-header keyboard aliases now avoid pointer and
hover registration. The 2,000-message median fell from 152.19 to 106.13 ms in
successive optimized matrices; 200 messages fell from 15.90 to 9.31 ms. These
were separate runs with ambient system load, not compositor FPS measurements.
The saved 736-item session measured 14.71 ms collapsed and 40.23 ms with all work
groups expanded. A 1,000-tool history measured 16.46 ms; 2,000-paragraph and
2,000-line-code bodies measured 14.29 and 20.41 ms. Short/long parity is **not
achieved**. Full-history layout/dispatch traversal remains a material cost even
when only a few message bodies are materialized per frame.

The latest native wheel runs processed 120 events/frames in each 1/48-plan
history, moved to -1440 logical pixels and returned exactly to zero without item
loss. Median CPU draw time was 8.08/28.98 ms (p95 9.68/34.02). Matched native
captures for the message-alias change and for a ready diagram scrolled offscreen
and back had zero differing pixels. Additional plan viewport captures also
matched. This covers Linux dark-theme captures at the actual compositor viewport,
not all themes, widths, focus/hover states or physical display presentation.

A fixed-height layout experiment preserved scroll extents and passed the
both-provider message regression, but its small 3–5% CPU change was inconclusive
against run-to-run variation; it was reverted. Earlier kernel sampling lost too
many events to support percentages; retained findings use native timing,
opt-in phase measurements and debugger stacks instead. Upstream GPUI view-cache
and variable-height-list implementations informed the investigation; no new GPUI
version or blind upstream patch was adopted. The next unresolved work is bounding
full-history framework traversal and verifying actual presentation smoothness.

Composer follow-up: equal checkout-strip vertical padding passed the native destination bounds test, including vertical center alignment. Removed tooltips from composer toolbar, context meter, attachment/reference actions, model picker, and destination selectors while retaining accessible labels. The three model-picker tests and 33 conformance checks passed. Rebuilt the isolated Linux QA app and inspected wide/narrow Dark layouts and project hover with no tooltip. Live Codex/Claude delivery and other platforms were not exercised by this visual-only change.

Project/worktree menu polish: reduced the project badge from 28px to 20px and its initials to the micro type role, with matching Home/Add leading slots. Added catalog branch icons to worktree options and Add to New worktree, retaining trailing selection checks. Final local build and artifact checks passed; both menus were inspected in the refreshed isolated Linux Dark QA app. No provider or other-platform checks were run for this visual-only follow-up.

Composer order follow-up: moved model/effort/speed beside Add and Access beside Send/Stop, with popup anchors following the stable outer edges of their new groups. The final local build, asynchronous effort-reset regression, popup keyboard/anchor regression, and Codex/Claude access pointer-dispatch fixture passed. Inspected wide/narrow native Linux Dark layouts and the model card in the refreshed isolated QA app. Live provider delivery and other platforms were not tested.

Latest composer grouping: model/effort/speed and Access are left aligned; Add and Send/Stop are grouped on the right, with Add anchored to its trailing edge. Project monogram lettering is 9px inside the existing 20px badge. The final local build, popup keyboard/anchor regression, Codex/Claude Add draft-preservation fixture, Codex/Claude access-dispatch fixture, and 33 conformance checks passed. Inspected native Linux Dark wide/narrow layouts and the smaller project monogram in the refreshed isolated QA app. Earlier detached QA launch attempts exited; the final app was launched in a retained process session and its window was inspected. Live provider behavior and other platforms remain untested.

Full-height composer menus: removed internal scrolling and height caps from Add/Access, project/worktree destinations and the model catalog, including obsolete model scroll offsets. Four model-picker tests passed, including an eight-model catalog exceeding the old cap with the last row visible and stationary under wheel input. Claude Restore defaults was clicked without scrolling, popup routing passed, and 33 conformance checks passed. Rebuilt and launched isolated Linux QA and inspected the full worktree menu through New worktree. Very large menus exceeding a short viewport and other platforms remain unverified; full-height menus intentionally have no internal overflow fallback. Live Codex/Claude delivery was not exercised.

Composer geometry follow-up: replaced Add plus with the catalog paperclip, restored all four writing-surface corners to the shared panel radius, and centered Dashboard/session context strips at 90% width. Built and inspected native isolated Linux Dark wide/narrow layouts and opened the paperclip context menu. The real-composer 90% width/centering regression, destination geometry fixture, Codex/Claude Add draft-preservation fixture, and 33 conformance checks passed. The first center assertion used a root-only strip fixture; the regression now measures the actual composer parent. Live Codex/Claude delivery, other appearances and platforms were not exercised.

Popup motion and Dashboard polish: access icons now use ICON_MD with SPACE_LG gaps; the Dashboard composer starts at 28% and the heading is “Let's get it done.” Built a self-contained three-treatment motion exploration from native-export colors/font data and catalog SVGs, tested browser replay/dismissal/reopen/interruption/reduced-motion and narrow overflow, and opened it in the existing browser. The selected B short rise is implemented for composer context/access, model catalog/effort/speed and project/worktree popup surfaces: 140ms entrance, 80ms retained dismissal, source-scope/generation guards, and immediate reduced-motion endpoints. The context strip is centered at 95% width. Native PopupMenu exit instances omit input/focus listeners; effort exit rendering no longer recreates drag state. Full-height speed-card geometry and Side chat alignment fixtures now measure the approved no-scroll/two-layer layout.

Final checks: 52 composer tests passed, one native-capture test was ignored, and the unrelated native-launch fixture and previously documented task-jump baseline failure were excluded from this focused run. Two popup lifecycle tests, four model-picker tests and 33 conformance checks passed; build, formatting and artifact checks passed. Refreshed the isolated Linux QA process with the final functional build. Codex and Claude fixture behavior is verified; live provider delivery and non-Linux coverage are untested. Native visual animation inspection remains unfinished: native computer-control APIs are unavailable in this session. Browser observation of the local mock in the user's browser was separately blocked by the file URL policy; the browser mock checks above ran before that restriction was observed, and no bypass was attempted.

Dashboard copy/placement follow-up: changed the heading to “Ship fast. Break faster.” and moved the headline/composer/following content together by raising the viewport fraction from 28% to 31%. The local application build, formatting, diff and artifact checks passed; relaunched and verified the isolated QA process. The targeted placement test could not run because test-binary linking failed with the filesystem full; removed the failed temporary linker output. Native visual inspection remains unavailable. Live Codex and Claude behavior and other platforms were not exercised by this static copy/placement change.

Sidebar layout revision: native rendering, narrow widths, themes, zoom, window controls and workspace/settings/grid interactions remain untested. Codex and Claude live session navigation are untested; this change was checked by compilation only.

Composer spacing and queue count placement: compilation and artifact checks cover the source change; native rendering at narrow widths, themes and zoom remains untested. Live Codex and Claude composer/queue interactions remain untested; provider behavior was not changed.

Thin catalog icons: native raster inspection at small sizes, light/dark themes and changed rem zoom remains untested. Codex and Claude live transcript/composer rendering is untested; the further reduction to a 1.0 stroke and outline Grid/Settings/Play/Initialize passed all seven icon catalog tests and the repository artifact check. The source audit covered app SVG/icon call sites and the shared asset loader; this does not establish screen-by-screen native visual compliance.

Standalone session-view icons and side-panel clearance: the Checkout native GPUI layout fixture passed with the card below the toolbar controls; compilation and artifact checks passed. Native visual inspection of hover/focus, wide/narrow layouts, themes and zoom remains untested, as do Side chat visual states and live Codex/Claude provider interactions.

Sidebar worktree-group headings use the branch icon; activity-group status icons reuse the shared status renderer for Codex and Claude sessions. Native visual inspection, reduced-motion rendering, narrow widths, themes and zoom remain untested; live Codex and Claude status transitions were not exercised.

## Main New session entry

New session actions now open the Dashboard directly while preserving its draft.
The alternate empty Codex/Claude conversation introduction and starter cards were removed.
Live Codex and Claude provider checks and native interactive visual inspection are
untested for this change; source and GPUI fixtures do not establish those boundaries.
macOS and Windows are untested.

Linux compilation, formatting, artifact policy and 33 UI conformance checks passed.
The Codex/Claude empty-view fixture and both main-screen navigation fixtures passed.
The broader new-session run exposed an obsolete switcher expectation (updated) and
a sidebar fixture missing `global-nav-new-session`, consistent with the existing
sidebar verification gap above. The Linux local installation succeeded.
The corrected switcher navigation fixture passed on rerun. Installed and built
Linux binaries matched by SHA-256.

Main New Session layout restoration: restored the earlier Dashboard composition
(composer at 31% of its viewport, destination tray attached, Activity below) and
downward Activity entrance, while retaining the updated empty transcript session.
Linux: 15 of 16 Dashboard fixtures passed, including Codex and Claude draft,
worktree round-trip, sequential adoption, reduced motion, and placement checks.
The unchanged standalone destination-control fixture failed its pointer-exit
assertion (`[false, true]` rather than `[false, false]`); hover exit is unverified.
The empty-session fixture passed for both Codex and Claude, and all 33 UI
conformance checks passed. Native screenshot capture failed because this build
has no HeadlessRenderer configured; visual inspection, themes/zoom and native
interactive checks remain unverified. Live Codex and Claude provider boundaries
and macOS/Windows remain untested. Formatting and artifact policy passed.
The default Linux local build/install succeeded; installed and built binaries
matched by SHA-256.

## Double-Escape session interruption

The active Codex/Claude conversation now arms a three-second confirmation on
unmodified Esc, then sends the existing Interrupt action on a second distinct
press. Linux GPUI fixtures passed for both providers: one interrupt only, draft
preservation, held-key rejection, typing/timeout/focus/turn cancellation, menu
precedence and IME dismissal. The narrow/light/increased-rem fixture measured
the hint within the composer column, with Reduce motion. These are simulated
GPUI input/layout checks, not desktop visual or live widget-to-provider evidence.
Fourteen focused regressions and 35 additional checks passed, including all
33 UI conformance checks, existing Stop behavior and composer popup routing.
Formatting, whitespace and repository artifact checks passed.

Live **Codex** production-adapter smoke passed a streamed turn, persisted resume,
real interruption and recovery cleanup in disposable configuration/cwd. Live
**Claude** initialized a session but its first model request failed because its
OAuth session expired and could not be refreshed; interruption is **unverified**.
Neither smoke drives Esc through the installed UI. Native visual inspection is
unfinished because native control APIs are disabled and no native app surface
is exposed. macOS/Windows and native theme/zoom/interaction appearance remain
untested; Linux layout fixtures do not certify visual parity with the exploratory
HTML mock. Existing unrelated checkout edits were preserved.

The final `./install.sh` local build/install succeeded on Linux. The installed
`~/.local/bin/grove` and `target/local/grove` matched by SHA-256. The running
user application was not restarted. No release was created.

## Installed skill discovery refresh

The skill catalog now watches global and ancestor project skill sources in the
background, including symlinks and plugin installations, and updates open Codex
and Claude composers without reconnecting their conversations. After rebasing onto `feat/new-sidebar`, 11 catalog tests, two actor tests and
live Codex/Claude global/project install-removal metadata checks passed. The
GPUI queued-snapshot regression passed for both providers, preserving draft and
thread identity. Linux build/install passed. Native UI interaction verification
remains pending;
core Clippy reports 33 findings in existing feature-branch code. Live catalog probes exercise the provider
metadata adapters, not the installed composer or an active model turn.

## Checkout Git failure ownership

The action-owned Git failure change was checked on Linux against parent
`07143a0b8b9710d09295d6dd43c62b5b434b32bc`. Core Git tests passed 11/11,
including an actual rejected push and divergent fast-forward-only pull against a
local remote. Checkout tests passed 18/20; the Agents disclosure test and the
later narrow-layout portion of the Checkout/PR test fail at the same assertions
with the parent Checkout source restored (16/18 baseline tests pass). The added
PR-confirmation ownership assertion executes before that existing narrow-layout
failure. Conformance passed 33/33. These results do not establish a green full suite.

The actual Sidebar Linux capture ran with frozen Codex and Claude sessions.
Inspected screenshots show one failure and distinct recovery guidance beneath
Pull for Codex in dark mode and Claude in light mode, including retained Pull
context with zero remote commits. Requested window widths and zoom did not
reliably reach the rendered frame: every capture remained 1424 by 1698 pixels.
Narrow-width and zoom coverage remain unverified. The native accessibility tree
was unavailable without an active accessibility client, so accessibility-based
uniqueness assertions were not exercised. Full hover/focus/press, failure/retry,
and confirmation interaction combinations remain unobserved in a native window.
Codex and Claude live provider boundaries were untested; these are provider
fixtures around provider-independent Git presentation. macOS and Windows remain
untested. Raw Git stderr is intentionally withheld; no diagnostic disclosure is
shown without distinct safe diagnostic content.


## Sidebar header ordering follow-up (2026-11-09)

The workspace selector now follows the window controls, left-aligns its name
and chevron, and yields trailing space to the sidebar expand/collapse control.
This delivery did not exercise native screenshot, hover/focus, theme, narrow
width or zoom appearance checks; native computer control is unavailable.
Codex and Claude live provider checks are untested for this layout-only change;
provider transport behavior is unchanged. macOS and Windows remain untested.

Delivery checks: formatting, diff whitespace, repository artifact policy and all
33 UI source conformance checks passed. The shell suite completed with 25 passed
and 18 failed (header/settings selectors, rail geometry, collapse, shortcuts,
Zen/grid and worktree input expectations); no baseline comparison established
whether these failures predate this layout change. This is not a green suite.
The final Linux local build/install succeeded; installed and built binaries
matched by SHA-256. The running application was not restarted.

## Response-based suggestion carousel

The revised shared Codex/Claude composer stores a variable set of short
response-part follow-ups, hides it for any nonempty draft, and restores its
selection when the draft is cleared. Candidate generation now returns a bounded
array; native controls and empty-composer left/right navigation select a reply.

Linux verification passed five core candidate/schema tests, seven generation
transport tests, eight native composer fixtures, three adjacent file/skill/slash
Tab-completion fixtures, and all 33 UI source-conformance checks. Codex and Claude
are **verified through shared native transport fixtures** for typing/clearing,
Tab/Undo restoration, chevron and arrow wraparound, successful-send retirement,
empty Enter, stale replies, generation while typing, modifier/menu/marked-text
priority, single-result disabled controls and shell-owned Shift+Tab traversal.
An initial bare-fixture Shift+Tab failure was traced to its missing production
shell traversal handler; the corrected host preserves strict empty-draft/focus
assertions and passed. This was a test-host correction, not a production fix.

Five fresh isolated Linux X11 captures were inspected in Grove Dark and Light,
including selected/restored suggestions, 300px conversation width and rem 20.
They show short ghost replies and category-free pagination, with wrapped hints
at narrower widths. The compositor retained its window size, so constrained
conversation content is verified rather than full-window resize behavior. The
production build, formatting, whitespace, repository artifact policy, 85 strict
reference-verifier tests and 25 artifact/install/CI tooling tests passed.

**Codex:** live isolated production structured-array generation passed with two
suggestions (36 and 38 characters). **Claude:** live generation was attempted but
failed; `claude auth status` reported signed out (`loggedIn: false`). Successful
live Claude generation remains **untested**. Provider generation and native
composer fixtures were exercised separately, not as an end-to-end live session.
Actual OS IME input, screen-reader use, desktop pager hover/focus appearance and
macOS/Windows runtime behavior remain untested. No local installation or user-app
restart was performed. Prior single-candidate evidence below describes the old
behavior, not verification of the carousel.

## Suggested next replies

Linux verification passed 12 focused core/generation-transport tests and 51
native reply, completion, focus-traversal and design-conformance fixtures. These
cover Codex and Claude fixtures, exact-prefix persistence, divergence/Escape,
whole-reply Tab acceptance, caret placement, Undo, stale acceptance and coalesced
submission/completion handling. The production binary build passed. The adjacent
worktree-input test's obsolete Projects selector failed on the untouched base;
its selector was corrected and the test then passed.

Fresh isolated Linux capture processes inspected empty, matching-prefix,
constrained-width and multiline states for Codex and Claude, in Grove Dark and
Light, including rem 20. The compositor retained its window geometry, so these
captures constrain the actual conversation pane rather than claiming full-window
resize coverage. Ghost text sampled from native frames measured 5.32:1 contrast
in Light and 7.78:1 in Dark. Earlier multi-state capture attempts reused stale
compositor frames; the supported fixture selects one state per process with
`GROVE_NEXT_REPLY_CAPTURE_CASE`. Focus is released before teardown.

**Codex:** isolated production generation with CLI 0.167.0 and `gpt-6-luna`
returned a valid structured suggestion. **Claude:** CLI 2.1.220 attempted the
`haiku` request but its OAuth session expired and could not refresh; successful
live Haiku generation remains unverified. Native provider fixtures and live
backend requests were exercised separately, not as an end-to-end live composer
session. Actual screen-reader and IME interaction, long-preview scrolling, and
macOS/Windows runtime behavior remain untested. Windows process-tree termination
follows the existing title-generation cleanup pattern but lacks runtime evidence.

Strict workspace Clippy failed with 32 diagnostics in unchanged core files. Every
one reproduced at the same file, line, column and message on the untouched base;
this change does not establish a clean whole-workspace lint result. Formatting,
repository artifact policy, reference-verifier tests and artifact-tool tests passed.
CI spelling and supply-chain jobs also fail on unchanged baseline inputs; a
locked dependency has been yanked. No local installation or user-app restart was
performed.

## Drag-to-Applications macOS disk image (2026-11-11)

The selected installer uses the supplied canopy artwork, composited at 720×440
with a green curved arrow. The picture lives inside the staged app's Resources,
so the volume root contains only Grove.app, the Applications symlink and Finder's
reserved .DS_Store. Packaging copies the input app, adds the picture, then ad-hoc
signs and strictly verifies that copy; the original input app remains untouched.
This preserves the existing release pipeline's ad-hoc signing semantics, not
Developer ID signing or notarization. Non-ad-hoc signed input apps are rejected:
a future Developer ID pipeline must inject the picture before its signing step.

Local canopy packaging, focused HFS+ auto-open metadata tests, shell syntax,
artifact policy and whitespace checks passed. Finder close/reopen checks assert
manual arrangement and both icon positions before image conversion. No app
installation or release was performed; GitHub-hosted runner packaging remains
untested. Independent packaging and native Finder inspection of the compressed
canopy image verified the selected art at the correct scale, the green curved
arrow, and only two visible items with aligned icons and labels: Grove on the
left and Applications on the right. No clipping, scrollbars or helper files were
visible. The mounted app and the original installed input both passed strict
signature verification; the input contains no added installer background. Root
contents were limited to .DS_Store, Grove.app and the /Applications symlink.
Ordinary Finder opening previously mounted the image but required manual volume
navigation; automatic window opening remains unverified despite its metadata hint.


## Review brief panel-only presentation (November 2026)

Dedicated review-brief blocks are filtered from assistant transcript prose,
response Copy and minimap previews while raw responses remain persisted for panel
extraction. Codex and Claude share this presentation path. Automated fixtures
cover both provider identities, retained raw text and brief data, streaming
prefixes, and the attached panel's wide/narrow/zoom layout and review action.
Live Codex and Claude provider-boundary checks remain untested. Native screenshot
inspection in light/dark themes and changed zoom remains untested on macOS,
Linux and Windows; automated layout fixtures do not establish pixel appearance.

A macOS `review_` filtered run built successfully and printed 31 passing tests,
including the new panel-only regression and attached-panel fixture. The existing
`review_hold_waits_400ms_and_cancels_on_return` timer test then remained stalled
for more than two minutes; the coordinator terminated the test process. No
baseline run established whether this stall predates the change. A rerun excluding
that timer test passed all 31 remaining review tests. All five core brief tests,
33 source-conformance checks, formatting and repository-artifact checks passed;
application and test compilation succeeded.


## Linux OS text preferences

The Linux bridge supports `org.gnome.desktop.interface/text-scaling-factor`.
A private D-Bus/dconf regression test exercises the production GSettings
subscription at startup, increase/decrease, reset, and absent-schema fallback
without modifying desktop preferences (`scripts/test-linux-text-preferences.py`).
Rust checks cover fractional text factors independent of app zoom, consistent
native rem/component-theme and integrated-report CSS sizes, and removal of the
GNOME text factor from the Xft display-DPI fallback. Explicit GPUI/GDK display
scales are unchanged. Manually configured Xft DPI alongside unrelated GNOME
settings is ambiguous; use an explicit GPUI/GDK display-scale override there.

Linux isolated X11 Dashboard captures at text factors 1.0 → 1.5 → 0.8182
showed text, containing controls and responsive layout grow and shrink in the
same 1402×1708 physical window with GDK_SCALE=2. The display was asleep; a
nondestructive Expose event to the QA window was needed to obtain fresh frames,
so this does not prove unattended compositor redraw while DPMS is off.
The QA used a private D-Bus/dconf/config and sent no provider messages.

Actual WebKit DOM sizing after a text preference change, terminal selection
and pointer alignment, mixed-DPI moves, KDE/XSettings-only preferences and
Windows/macOS OS text settings require additional verification/support.
Codex and Claude transport behavior is untested by these platform sizing checks;
the native/report size fixture does not establish live provider-boundary behavior.

Strict local Clippy was blocked by two existing warnings also reproduced on
base 1852a77: `semicolon_if_nothing_returned` in codex_view.rs and
`assigning_clones` in file_browser.rs. No unrelated lint changes were included.


## HTML transcript browser actions

Local HTML transcript links retain their viewer link and expose an independent
Open in browser action, including when rendered from saved Markdown without an
automatic preview. Explicit browser labels keep one direct action. Missing targets
and browser-launch errors are shown beside the owning message/link. Standalone
custom links use native paragraph layout so long labels wrap to the parent width.

Linux evidence: 29 HTML-related tests, the shared Codex/Claude local-file viewer
fixture, and 33 conformance tests passed. GPUI renderer/input fixtures cover
arbitrary/formatted labels, HTML/HTM and case variants, line/fragment references,
spaces, independent actions for multiple files, fresh-session rendering, mouse
viewer selection, browser Enter/Space retries, missing targets, and visible launch
failures using the test backend. The long-label bounds regression failed before
the standalone-link layout correction and passed after it. Existing fenced HTML
and integrated-report tests passed.

Inspected isolated native Linux X11 captures of the actual link component in
Grove Dark at 700 logical-pixel content width and Grove Light at 280. The window
manager ignored requested window dimensions, so the fixture constrains content
width directly. Captures confirmed wrapping, leading browser icons, left alignment
and a single explicit browser action. Sampled full-color link pixels against the
native background measured 8.33:1 in Dark and 7.08:1 in Light.

Live Codex and Claude provider delivery remain untested: the provider checks above
use synthetic snapshots, not live transport. Actual OS browser handoff, native
hover/focus, scrolling/restoration in a live session, and macOS/Windows native
interactions remain untested; desktop interaction control is unavailable here.

The paragraph layout was verified in isolated Linux X11 link fixtures in dark
at 700 logical pixels and light at 280. Supplementary browser actions sat below
the whole paragraph and named each target when there were multiple files. GPUI
checks covered repeated target grouping, saved Markdown, click activation and
keyboard retries after a launch error. The synthetic Codex and Claude transcript
fixture verified file viewing with line references and returning with Escape.
Live transport, successful OS browser launch, screen reader behavior and native
macOS/Windows rendering remain untested.
The original screenshot’s apparently plain label was not reproduced in the
running application. Its saved response contained a valid HTML link and its file
existed; the native component fixture renders that label as a functioning link.

## Settings simplification and recovery

The approved Settings direction removes the landing/default-agent controls without
migrating their stored values, moves Archived projects last, and uses text-only
preference choices. Focused Linux checks passed: 18 Settings tests (including
click-to-Space diagnostics, retained launch preferences, archive ordering, nested
navigation and 320px/rem24 refresh bounds), 22 upgrade tests, three environment
refresh tests, 33 source conformance checks, five shared-component checks, five
project-panel tests, five project-setup tests, four action-feedback tests and five
telemetry tests. Strict all-target and production Clippy, formatting, the optimized
production build, 85 reference-comparator checks and repository/tooling checks
passed. Initial disclosure-focus and selector failures were repaired; geometry
source guards were updated to inspect the extracted shared recipe owner.

An isolated Linux X11 Settings fixture uses a separate application identity and
configuration, with synthetic release/provider/error data. Native captures cover
all ten page types, dark/light themes and enlarged-text layouts; the floating
capture matrix measured 900px, 500px and 320px logical widths at display scale 2.
Representative captures of every page type and recovery feedback were visually
inspected. The initial tiled-window run did not honor requested widths and is not
narrow-layout evidence. This is exploratory native inspection, not a certified
measured HTML/GPUI reference. Refresh receipt expiry and stale-work protection are
executor tests; the native captures use reduced motion and do not verify the
animated transition frame by frame.

Codex provider-row bounds and Claude provider-row bounds/diagnostics activation
are verified through GPUI fixtures only. Live Codex and live Claude transport,
permission/launch handoffs, real provider installation, real app-update network
recovery, desktop pointer/keyboard traversal, measured contrast and macOS/Windows
rendering remain untested for this change. Shared project preference-group coverage
is regression-fixture coverage, not an OS-level form walkthrough. No installation
or replacement of the user's application was performed.

## Provider and MCP connection management

Connections introduces account status/sign-in/sign-out, explicit scoped MCP checks and authorization, transient provider interactions, and idle-session reconnect. Source/fixture evidence does not establish production account OAuth or cross-platform callback behavior.

The production-service smoke is `cargo run -p grove-core --example provider_connections_smoke -- PROVIDER EMPTY_CWD status` (or `servers`). Use task-owned provider configuration for MCP probes. Mutation modes `fixture-login SERVER`, `fixture-cancel SERVER` and `fixture-clear SERVER` additionally require `GROVE_CONNECTIONS_ISOLATED_FIXTURE` and isolated provider homes with a controlled localhost OAuth/MCP fixture. They never print URLs/codes/raw output and reject non-loopback authorization URLs. Never use logout probes against the user’s real accounts merely to verify a build.

The ignored Linux native fixture `connections_review_linux_capture` renders the production Settings/Connections surface with test-only backend state. It requires a fresh `GROVE_CONFIG_DIR` and task-owned `GROVE_CONNECTIONS_QA_OUTPUT`; it uses a distinct `dev.grove.connections-review-qa` popup window so tiling does not replace requested narrow dimensions. The optional `GROVE_QA_EXPOSE_HELPER` receives only the exact QA title; after returning, the fixture yields to repaint before capturing. It covers connected, signed-out, external, waiting/input, server failure, sign-out confirmation and context-picker states in light/dark and narrow enlarged-rem layouts, plus scrolled action areas. Verify actual captured state and dimensions: a successful capture command alone does not rule out stale frames on an asleep Linux compositor.

Remaining coverage must be reported separately for Codex and Claude: real user-account browser success/sign-out/expired-session recovery, authentic third-party MCP consent and read-only tool invocation, live native click-to-provider dispatch, and macOS/Windows callbacks, credential storage and cancellation. Localhost OAuth fixtures establish real installed provider/service boundary behavior only for that controlled server; native fixture captures establish the rendered states actually observed, not live account behavior or universal accessibility conformance. No local installation or restart is part of this shipping task.

Linux verification passed 949 core tests (10 manual/live tests ignored), 19 Settings tests and all 33 UI source-conformance checks. The Settings focus regression covers completion from the redirect input, Send and Copy-link actions without stealing unrelated focus. Both production connection adapters completed MCP OAuth, credential clearing, cancellation and fresh status checks against a controlled localhost server. One Claude clearing run encountered the CLI's credential-store error; a separate explicit retry succeeded. Real account status was checked read-only; user credentials were not changed.

The existing side-chat composer-layout assertion failed identically on clean base `1664662` and the feature checkout; no unrelated layout repair was included. Native Linux captures established provider branding, compact actions, connected/signed-out layouts and narrow enlarged-rem wrapping. Waiting/light and sign-out-confirmation/narrow captures still contained prior frames after bounded repaint attempts, so those two visual states remain unverified. GPUI focus/render assertions do not replace that missing screenshot evidence.


## Explicit HTML visual publication (2026-11-14)

The r2 implementation adds private visual MCP tools, immutable publication bundles,
legacy/explicit conversation policy, tool-event rendering and native screenshot
capture. The 16 focused core regressions passed, covering snapshot retry/integrity,
source and asset deletion, revision/fork lineage, recovery, conservative cleanup,
file-root and opened-descriptor checks, cancellation at atomic persistence, and
exact provider event provenance. Review findings in Unix path verification, fork
revision lookup and commit cancellation were repaired and independently re-reviewed.

Codex: live tool discovery, publication and saved-reference reload were verified
with `visuals_smoke`; a separate live call through the isolated native app returned
a PNG and metadata successfully. Claude: fixture/provider-binding checks passed,
but live verification remains untested because the CLI reported “Not logged in”.
Fixtures do not establish Claude’s live provider boundary.

Linux: the real WebKitGTK capture probe passed at 728/360 widths, with focus
preservation, blocked network diagnostics and cancellation teardown. The isolated
native preview pipeline passed dark/light and rem-size checks, PNG/digest/diagnostic
assertions, actual themed pixels and content-height measurement. Production native
inspection confirmed source-attached rendering, theme application and preserved
input through expansion and the Back control. The dedicated GPUI Escape
regression passed, but the native X11 Escape probe left the expanded view open;
Escape/return-focus remains unresolved pending interactive QA.
macOS WebKit and Windows WebView2 capture implementations are source-only coverage
here: neither native runtime nor cross-platform compilation was available locally.
Windows native provider conversations remain unsupported by the existing runtime.
Browser launch, overlay combinations and keyboard routing from a focused native
HTML field were not fully exercised in this run.

The final HTML fixture selection passed 33 tests (two native fixtures ignored by default),
the publication/column fixture passed for Codex and Claude, and 33 UI conformance
checks passed. Full core runs had 960 passes, ten ignored and the previously
recorded tmux startup-environment failure; that test passed individually. Source
checks and artifact policy passed before the final delivery review; final PR/CI
results are recorded in the PR. These observations do not establish platform parity.

### Presentation-aware visual previews

Published references now retain inline/dashboard/canvas/document presentation,
independent layout dimensions and an optional initial frame. Existing published
references without these fields get bounded dashboard previews; legacy automatic
fences and links retain their earlier policy. Eighteen focused core tests, 34 HTML
fixtures (two ignored), all 33 conformance checks, both Clippy passes, formatting
and artifact validation passed. The ignored real Linux native preview pipeline
also passed after the activation/readiness change.

Four examples were published through real Codex tools using the isolated
visuals_gallery driver; each returned one saved reference with the requested
presentation. A first synthetic seeding attempt was replaced because native
provider startup treated those entries as fresh conversations. Claude has not
been retested live for these parameters; its previous authentication blocker
remains. macOS/Windows changes to capture readiness are source-only coverage.
Merge and installation remain deferred at the user's request.

Native Linux inspection of the presentation update confirmed bounded dashboard
and canvas thumbnails, the selected canvas frame, opening the dashboard live
and returning with Back. Canvas zoom changed from 59% to 70% in the live view and remained 70%
after Back and reopening the same visual.
The earlier Escape issue remains unresolved; browser handoff of the new initial
frame, full pan/keyboard behavior, and light/narrow/zoom combinations in the
production app remain unverified. The native pipeline fixture separately covers
light/dark capture and changed rem sizes.


### HTML artifact attachments

The later QA direction supersedes automatic transcript thumbnails and live inline
publication modes: every published HTML reference now renders a compact attachment
with Open and Open in browser. Live webviews are created only on demand in the
dedicated viewer; agent-requested preview_html capture remains available. Saved
legacy conversations keep their earlier parsing/rendering policy.

The updated HTML suite passed 28 tests (two native/manual cases ignored), including
all four presentation modes at narrow/wide widths with a long title and no native
transcript body. All 33 source conformance checks and workspace all-target Clippy
passed. These fixtures do not establish live provider or native interaction parity.
Codex's existing four real publications are reused for QA; no new live publication
call was made for this UI change. Claude remains untested live because login was
unavailable; macOS/Windows native behavior remains untested. The previously observed
native Escape issue remains unresolved. Merge and installation remain deferred.

The final local-profile Linux build passed and was relaunched with the existing
isolated QA configuration. Native inspection confirmed the compact attachment in
an actual saved Codex conversation, opened its published dropdown picker, selected
Apple, observed Back returning to the same source attachment, then reopened and
confirmed Apple remained selected. Evidence is in the ignored visual-ui-app
attachment captures. The four gallery conversations and subsequent user-authored
QA content were preserved. Light/narrow/zoom combinations and browser handoff were
not exercised for this attachment change; neither was new live tool publication.


### Single-line artifact rows

Published HTML uses the Artifact name. Its transcript row now keeps a truncating
title, muted Artifact label and two fixed icon-only Open artifact/Open in browser
controls on one line. Accessible names, tooltips, focus handles and loading/error
recovery remain intact. The HTML suite passed 28 tests (two ignored), including
long-title/narrow-width action alignment; all 33 conformance tests and workspace
all-target Clippy passed. This UI-only follow-up did not invoke new live Codex or
Claude tools; Codex saved artifacts are reused for native QA, while Claude live
coverage remains login-blocked. macOS/Windows and the existing Escape gap remain
unverified/unresolved. Merge and installation remain deferred.

The final local build passed and isolated Linux QA was relaunched. Native Dark
inspection at the actual 1402-pixel-wide QA window confirmed the title, Artifact
label and two icon-only controls on one line; clicking Open entered the live saved
canvas viewer. Browser handoff, tooltip hover, light theme and changed zoom were
not exercised in this follow-up. The existing saved QA conversations were retained.


### Final artifact delivery review

Fresh independent core and native source reviews passed after correcting the
shared Codex/Claude publication fixture's obsolete selector and deferring Windows
capture's initial-frame activation until its requested CSS viewport is installed.
The old selector failure was reproduced; the corrected shared fixture passed.
Windows viewport ordering was verified by source tracing only, not runtime.
The final source also describes tool success as a saved artifact that the reader
opens, rather than claiming a live inline document has loaded.

Final local checks passed 966 core tests with ten manual cases ignored and the
previously recorded tmux environment test excluded; that test passed separately
in isolation. Both final Clippy passes succeeded. Eighteen focused visual tests and 34 HTML tests passed
(two native/manual cases ignored in the HTML selection), and the real Linux native
screenshot pipeline passed again after the capture-order change. Formatting,
reference-comparator mutation tests, repository/tooling tests and artifact policy
passed. PR CI is source-only by repository policy; main-branch Rust/platform jobs
run after merge. Existing Claude login, macOS/Windows runtime, native Escape and
broader keyboard/overlay verification gaps remain explicit. Remote merge is now
authorized by the user; this shipping request does not authorize app installation.


## Session launch destination

The saved General preference defaults to Stay on Dashboard and optionally opens
the adopted native conversation. Linux GPUI fixture checks exercised Codex and
Claude separately for immediate session selection/composer focus, fresh Dashboard
defaults on return, and exactly one submission after readiness. Mounted native
input tests covered protected pending text/images/references, terminal failure
unlock, and rejection of late automatic submission for both providers. The
setting's pointer, Tab/Shift-Tab, Enter and Space paths passed, and storage
compatibility/roundtrip checks passed. These use mocked transports, not live
Codex or Claude provider connections.

Isolated Linux native Settings captures were inspected with both choices, Grove
Light/Dark and enlarged rem text. The compositor retained its own window bounds
instead of the requested narrow widths, so exact 320/500-width rendering remains
unverified. Captures used the setting's final rendering/interaction code before
its test-selector addition; that addition and the later disabled image-control
Tab correction do not alter the captured Settings surface. Native hover/focus
appearance, macOS/Windows rendering and live provider delivery remain untested.
No installed application was replaced or restarted.

The broader Dashboard run passed 69 tests, failed two unchanged geometry
assertions and ignored five native captures; conformance passed 32 checks and
failed one stale subagent edit-guard assertion. All three failures reproduced
identically on clean main `1f4adc8`: adoption height 752 vs 800, inset position
148 vs 100, and the conformance guard missing the existing source-index
condition. They were not repaired as part of this setting change.

## Compact published HTML attachments (November 2026)

The selected variant-six direction is implemented in the shared published-artifact
attachment: file icon, bounded two-line title, HTML artifact metadata, labeled Open
action, independently named browser action, and a full-title disclosure. Narrow
panes wrap the action group below the identity; the disclosure is left-aligned.
The source-owned viewer, retained document and immutable-bundle failure handling
are preserved. No thumbnail or inline live HTML was added.

Linux verification passed 29 inline-HTML tests, including all four presentation
modes at 280/900 px and rem 16/20, full-title disclosure, disabled opening, pointer
opening, Escape focus restoration and Enter down/up reopening. Six isolated X11
native fixture captures were inspected: wide dark, constrained narrow light with
enlarged text, details, loading, immutable failure, and the expanded viewer shell.
An initial capture did not enforce pane width; the corrected fixture constrains
its actual content width. The native test backend reports HTML preview unavailable,
so the viewer capture establishes its shell/error treatment, not live web content.
The fixture captures use illustrative saved-reference metadata, not a real provider
publication. The first input-test attempt omitted key-up; the complete key sequence
passed. Formatting, production and test-target Clippy (with the repository test
unwrap/expect allowances), diff whitespace and repository artifact policy passed.
Full UI conformance passed 32 checks but its icon check failed on
the concurrently edited chart-pie SVG's trailing newline (outside this change).

**Codex: untested live. Claude: untested live.** The production shared attachment
and GPUI TestPlatform input/layout fixtures were exercised; neither provider was
asked to publish and reopen a live artifact. Real browser handoff and live webview
input retention were not exercised. macOS/Windows runtime and measured-reference
certification remain untested/unsupported on this Linux host; the reference author
command explicitly rejected Linux capture. Evidence is under
`.grove-artifacts/html-transcript-exploration/`. Delivery is a scoped local commit
without installation, installed-app restart, push or release.

## Automatic project symbol identity (November 2026)

Projects receive one of sixteen catalog symbols and six theme-aware identity
colors automatically, favoring unused symbols and then unused pairs within the
workspace. Stored root-owned assignments survive rename, restart, reordering,
workspace moves and worktree creation. Manage offers draft-only Randomize,
manual symbol/color choices and restoration of the saved automatic assignment.
Randomize changes both parts; the outer Save applies appearance together with
project details, and failed persistence restores the saved state.

Linux verification passed 56 storage tests, including randomization, legacy
assignment, exhaustion, serialization and invalid-data recovery; the catalog
artwork test and two new GPUI fixtures cover draft-only randomization, manual
choices, keyboard activation, reset, narrow/enlarged text and atomic save failure.
Thirty-three UI conformance checks, twenty-one launcher fixtures, the Projects
worktree-disclosure fixture and nineteen Dashboard fixtures passed. Two Dashboard
layout fixtures (`dashboard_position_uses_its_own_inset_viewport` and
`dashboard_adoption_keeps_composer_anchored_on_first_frame`) fail on both the
untouched starting revision and this change: they expect the canvas to omit the
existing 48px appbar. They were excluded from the passing nineteen-test rerun;
this change does not repair those layout expectations.

**Codex: verified with local native fixtures. Claude: verified with local native
fixtures.** Their shared session header/grid controls and Dashboard project
selection/draft ownership passed without a live provider connection. Live Codex
and Claude transport behavior is untested; no provider contracts were changed.
macOS and Windows runtime and accessibility conformance remain untested.

The task-isolated Linux QA app uses the real Manage editor with fixture projects,
a separate app identity and configuration. Dark and light renders are inspected separately from the narrow/enlarged-text
input fixtures. Native pointer input changed the preview's symbol and color while the saved
project display retained its prior identity; the same draft boundary passed the
GPUI fixture. Evidence is under `.grove-artifacts/project-identity-qa/` and
`.grove-artifacts/mosaic-shipping/` (the latter also retains superseded mosaic
experiments). No installed app replacement, release or live provider launch occurs
as part of this verification.

## Session card provider placement (2026-11-15)

Session-list cards now reserve the top-right header slot for the provider mark,
including passive exit snapshots. Linux GPUI layout fixtures passed for Codex and
Claude in both cross-project and narrow-rail list views, asserting the provider
slot follows the worktree and aligns with the title's right edge. All 33 UI
conformance checks, formatting and repository artifact policy passed. These are
fixture layout checks, not native screenshot or live provider-boundary evidence.
Native appearance across themes/zoom and exit-animation rendering remain untested;
the existing session-list screenshot fixture requires macOS Metal. Live Codex and
Claude checks were not run because provider transport is unchanged. No app was
installed, restarted or released.


## Behavior-first native plans and response review

The native reader now renders numbered claim disclosures, contextual exhibits and
decisions, nested detail, and a separate review-before-send state in the same
reader. Markdown plans remain compatible. Linux evidence for this change is in
`.grove-artifacts/plan-ui-mocks/` and `.grove-artifacts/plan-native-qa/`.

Targeted checks passed: 29 core plan tests, two shared workflow-guidance tests,
13 native plan fixtures, all 33 UI conformance tests, strict production-bin and
core-library Clippy, formatting, artifact policy and a development build. The
shared Codex and Claude fixtures exercise actual disclosure pointer/keyboard
input, nested Next unanswered focus, narrow/enlarged-rem bounds, expanded footer
containment, unchanged conversation drafts, review without dispatch, review
invalidation and stale/duplicate send rejection. They use transport channels,
not live provider sessions. Two dynamic-diagram cache fixtures failed in one
parallel run; the complete final plan suite passed serially, including those
fixtures. No baseline equivalence or universal parallel stability is claimed.

Isolated native Linux X11 captures of the actual expanded reader were inspected
for Codex Dark, Claude Light, Claude narrow (640 logical pixels), and Claude
response review. The selected answers, consequences and complete action footers
were visible. Initial black/clipped captures and an inline-Markdown capture were
rejected; the capture shell now mounts the expanded owner and the task-only X11
helper exposes/moves only its exact QA popup. The final response-review capture
shows the complete heading and plan header. The attempted native enlarged-rem
capture matched the default-size frame and does not establish native zoom;
GPUI geometry fixtures are the enlarged-rem evidence.

Codex: verified by local shared input/transport fixtures and native dark capture;
live plan authoring, decision-update delivery and approval remain untested.
Claude: verified by local shared input/transport fixtures and light/narrow/review
captures; live plan authoring, decision-update delivery and approval remain
untested. macOS and Windows remain untested. Full measured HTML/native reference
certification is unsupported on this Linux host (the author command rejected
the platform); no selected-mock raster parity or certificate is claimed. No app
installation, user-app restart, push or release is part of this delivery.

## Queued messages after manual compaction (November 2026)

Codex actor fixtures reproduce and cover an old empty-queue pause, the compact
acknowledgment/turn-start gap, both acknowledgment orderings, FIFO delivery,
duplicate and unrelated completions, failed/interrupted compaction, stop,
startup revocation, uncertain delivery, held older input and queue-head editing.
The full core suite passed: 989 unit tests, 15 integration tests; 18 existing
opt-in tests were ignored. Five focused native compaction/input fixtures, the
busy queue/steer shortcut fixture, 33 UI conformance checks, formatting, core
production/all-target Clippy and repository artifact policy passed.

**Codex:** verified live on Linux through the production Rust adapter in disposable
configuration and working directories. Clean and interrupted histories each
queued during observed manual compaction, then produced exactly one input echo
and a matching response automatically after completion.
**Claude:** compact protocol/queue fixture and shared native Enter-key fixture
verified. Live verification remains blocked: the installed CLI rejected the seed
prompt with “Not logged in · Please run /login”. Its production adapter is unchanged.

Native X11 screenshots of queued, completed and dispatched snapshots were
captured with each provider selected; queued and dispatched states were inspected.
The first changing-state capture sampled stale frames; final captures initialize
each phase in a separate fixture process. These are rendered snapshot checks,
not live-provider UI interaction evidence. A live end-to-end native UI run remains
untested, as do Wayland, macOS and Windows execution; no platform-specific code
changed. Rerun `compaction_queue_smoke claude EMPTY_CWD` with disposable
`GROVE_CONFIG_DIR` after CLI authentication to close the live Claude gap.
## Work-first project administration (2026-11-15)

Projects has moved out of primary navigation into Settings → Projects, with
contextual composer-picker links and a focused Checkouts utility. Linux checks
passed 147 tests across Shell (44), Settings (24), navigation (8), Dashboard (19),
project lifecycle (5), content (14), and UI conformance (33). Five opt-in Settings
capture fixtures were ignored. The two already-documented Dashboard appbar layout
expectation failures were excluded; this change does not repair those expectations.
The optimized local build, formatting, diff and artifact-policy checks passed.

Codex and Claude are verified by local native fixtures for retained composer
entity, draft, provider preferences, Settings/Checkouts return, and real Git
worktree creation/cancel. Store-observer coverage additionally checks repository
reindexing and selected-project archival without retargeting or clearing the draft.
Live Codex and Claude transport is untested; no provider messages were sent.

An isolated production Linux X11 app was launched with a distinct QA app identity,
private Grove/Codex/Claude configuration, private D-Bus session and disposable Git
repositories. Native pointer actions and captured Dark renders exercised the
project picker, Settings category, editor return and Checkouts utility. The actual
window was constrained to 1402 × 1698 device pixels at host scale 2; this is not a
wide-layout or measured-reference parity claim. Initial blank/stale captures
required explicit Expose events; only subsequent rendered frames were inspected.
Evidence and the task-local runnable binary are under the ignored
`.grove-artifacts/projects-native-qa/` directory. The QA app remains running for
review; the installed app was not replaced.

Unfinished coverage: native Light appearance, enlarged-rem/keyboard/pointer state
matrix, all destructive confirmation interactions, participant usability, and
macOS/Windows runtime. Existing service/GPUI lifecycle fixtures cover archive,
restore, move and guarded removal, rather than a complete production-app click
walkthrough of every operation.

## Project editor and Settings simplification (2026-11-16)

The editor omits its folder readout, exposes all sixteen choices under Project
icon with the current selection marked, and omits automatic/custom identity
status labels. Shuffle and Reset icon retain draft-only behavior. Scripts groups
setup, teardown and reusable entries without the redundant save explanation.
Settings Projects now discloses cached worktrees inline, with Use/New worktree
entry points and no project search. Archived registrations remain in Projects;
the General shortcut was removed and Sessions moved to Agents.

The local production build and 127 focused checks passed: Settings (24), project
editor/identity (7), UI conformance (33), Dashboard (19), and Shell (44). The
identity fixtures cover all choices visible by default, draft-only edits,
keyboard activation, narrow/enlarged-rem geometry and persistence failure. The
Settings fixture covers workspace scope, expand/collapse, stable disclosure focus
and editor/Escape return. One parallel preference run overlapped the theme test's
deliberate disk failure; the preference test now takes the existing shared config
lock, and the full Settings rerun passed. Six opt-in native captures were ignored;
the two previously documented Dashboard layout failures remain excluded.

The task-owned QA binary was refreshed with its existing isolated configuration
and disposable repositories. Actual Dark Linux X11 captures inspected General,
Agents, collapsed/expanded Projects and the editor. Pointer actions expanded real
worktrees and changed/restored After starting a session; persisted QA configuration
confirmed both values. The initial selected icon and all choices were visible;
standalone symbol-pointer attempts did not establish a changed rendered pick,
so icon activation evidence remains the passing GPUI pointer/keyboard fixture.
The host required Expose events for fresh captures. Evidence remains under
`.grove-artifacts/projects-native-qa/`; the QA app is retained for review.

Codex and Claude retained-draft/checkout behavior passed local native fixtures;
neither provider's live transport was exercised. Native Light appearance, the
complete pointer/focus matrix, measured visual parity, and macOS/Windows runtime
remain unverified. This endpoint refreshes only the isolated QA app.

### Compact project icon rows (2026-11-16)

Implemented selected exploratory variant A in the native project editor: Symbol
and Color rows, six swatches with the selected color name, and Shuffle/Reset in
the header. Removed the standalone preview and borders on unselected symbols.
Existing draft, atomic Save and Reset-to-original behavior remain in place.

- Built with `CARGO_TARGET_DIR=/home/gitfudge/Projects/grove/target cargo build
  --profile local -q -p grove`. Formatting, diff whitespace and repository
  artifact-policy checks passed. No app installation, replacement or release.
- The final test binary passed 64 focused checks: 7 project editor/appearance,
  24 Settings and 33 UI conformance checks. Six opt-in capture tests were ignored.
  The existing appearance test now checks all symbol bounds, the selected-color
  label, pointer selection, and long-name preservation at widths 768/360 and rem
  16/24 in Grove Dark and Light. Persistence/save-failure tests passed.
- Native Linux/X11 gallery fixtures used separate configuration, process and app
  identity. Inspected both theme layouts. Observed Leaf/Rose pointer selection;
  in the final Light fixture, pointer selection followed by Tab/Enter selected
  Olive, and Reset restored the original Flower/Teal assignment. Native inspection
  exposed missing color Tab stops; the focused regression initially failed and
  passed after explicit Tab stops and pointer-focus ownership were added.
- Final Dark layout was inspected; its OS keyboard attempt did not produce a
  confirmed changed capture. Both-theme layout/pointer checks and additional
  keyboard checks used GPUI TestPlatform, not live provider sessions. Codex and
  Claude live transports
  remain untested; this picker does not alter their boundaries.
- Native fixtures were stopped after inspection. Captures and logs remain in
  ignored task artifacts. Measured HTML/native parity certification is unsupported
  on Linux (the tool requires macOS Metal); the exploratory mock is not a measured
  reference. Windows/macOS runtime and participant usability remain unverified.

## Projects settings integration and retired sidebar canvas (November 2026)

Merged `feat/projects-reworked` into main, preserving the Projects settings,
inline worktrees and compact appearance editor. Removed the retired Projects
management canvas, its search/disclosure state, obsolete third destination
shortcut and advertised Projects landing option. Legacy saved Projects landing
preferences still open New session; contextual Checkouts remains available.

On the combined source, 130 focused tests passed: 44 Shell, 24 Settings (five
opt-in captures ignored), eight navigation, 19 keymap, 33 conformance, one
contextual-checkout fixture and one core landing-preference regression. The first
core test invocation terminated with exit 143 without a diagnostic; its repeat
passed. The final changes after these fixtures only resolve nine strict Clippy
style diagnostics in imported code (semicolons and equivalent `map_or` usage).
The final development build, strict production Clippy, formatting, diff and
repository-artifact checks passed.

Native Linux visual acceptance remains unverified: a freshly built isolated QA
app produced a fully black X11 capture, retained under
`.grove-artifacts/remove-projects/qa/`, and was stopped. No visual-compliance or
live-provider claim is made. Codex and Claude were exercised only through shared
native fixtures for navigation/draft ownership; both live provider boundaries
remain untested. macOS and Windows runtime were not exercised. No installed app
was replaced or restarted, and no release or push was performed.


## Stable sidebar activity order (November 2026)

Activity-grouped navigation now retains arrival order within each group. Status
and activity updates and session selection preserve slots; new sessions and
settled transfers append. The existing 500 ms settle, immediate Needs you entry,
row motion and visible keyboard order remain in place. Workspace switches reset
placement from registry order; the Dashboard keeps its separate recency behavior.

On Linux, 53 focused checks passed against an isolated source snapshot of
`eb6887e` plus this scoped change: four placement tests, six session-list tests,
eight navigation fixtures, two row-motion fixtures and 33 UI conformance checks.
The new shared Codex/Claude ordering fixture failed against the original sorter
and passed with stable ordering. Formatting and repository artifact checks passed.
The combined working-tree rerun failed with borrow errors in concurrently edited
`codex_view/snippets.rs` and its `codex_view.rs` fixture; those changes were not
included in this commit. This does not establish a clean combined-tree build.

**Codex:** verified shared GPUI metadata/state and selection fixture; live provider
updates untested. **Claude:** verified the same shared fixture; live provider
updates untested. No provider transport was started. Manual native screenshots,
pointer/keyboard walkthroughs and macOS/Windows execution remain untested.
No installation, restart, push or release was performed.

## Release candidate preparation and promotion

Release tooling now prepares four platform candidates on main and promotes an
exact successful run without compilation; see [release tooling](releasing.md).
Hosted validation remains untested: warm-cache timing, scheduled tool warming,
macOS/Linux/Windows artifact production, GitHub artifact restoration, and draft
promotion must be exercised on the next authorized preparation/release. No remote
workflow, app installation or release publication was started for this change.
Local manifest fixtures establish rejection behavior, not GitHub service behavior
or measured build-time savings. Existing unrelated Clippy, spelling and standalone
Windows-probe failures were observed in the earlier cancelled-release investigation.


## Dashboard cross-worktree scope

Across worktrees in the project dropdown opens a grouped native selection modal. Linux Grove Dark QA exercised entry, branch selection, keyboard navigation, cancellation, working-directory selection and applied scope. The final rebuilt app was inspected with names-only worktree rows and three selected roots: the composer retained only its worktree-count control, with no right-hand starting-directory control. The installed app was not replaced. A subsequent refinement removed the working-directory chooser and persistent selected-row fill. The starting checkout is retained implicitly while selected, otherwise falling back to the first remaining selection. Its rebuilt isolated Linux Dark modal was inspected with a checked row and no chooser or selected-row fill; 28 scoped Dashboard checks (one ignored GPU fixture) and all 33 conformance checks passed again. The missing-selection fixture covers implicit fallback.

Codex and Claude are verified with deferred/channel fixtures for draft, attachment and provider-option retention, explicit cwd independent of selection order, per-worktree saved roots (including two worktrees in one project), additional-directory arguments, missing-root rejection and fresh-draft adoption. No live provider send or resume was performed for this change. Light appearance, native narrow-window captures and other platforms remain unverified; normal/narrow native geometry checks cover right-hand control visibility.

The final scoped Dashboard run passed 28 tests with one GPU capture fixture ignored. The two excluded layout assertions were reproduced from exact unchanged revision aa4d236: dashboard_position_uses_its_own_inset_viewport reports 148px versus 100px; dashboard_adoption_keeps_composer_anchored_on_first_frame reports 752px versus 800px. All 33 UI conformance checks and six core multi-root checks passed. The application build, all-target check, formatting, diff and repository-artifact checks passed; the final presentation refinement was rebuilt and covered by the scoped tests.

## Forking from an active session

The shared history fixture checks Codex and Claude fork boundaries, including
earlier responses during Working and Needs you, and rejects in-progress
responses and user-message forks during provider work. The GPUI transcript
fixture exercises the emitted fork event for the eligible response and confirms
that ineligible anchors emit nothing. Manual native pointer and keyboard checks
remain untested.

Codex was verified at the live app-server boundary. A separate app server forked
through the first completed turn and returned only that turn, while a read from
the source server confirmed the second turn was still in progress. A live
end-to-end Grove walkthrough remains untested. Live Claude remains untested
because its CLI reported that it was signed out.

## Activity insights and direct actions

The follow-up Dashboard section styling and review disclosure passed focused
Linux GPUI fixtures at normal and narrow widths, including rem zoom. Codex
and Claude were exercised through fixture snapshots. A matched native visual
comparison remains unverified because the Dashboard snapshot harness has no
Linux headless renderer. Live Codex and Claude flows were not rerun.

The Linux GPUI fixture exercised a request, two reviews, a working session,
and a Ready session at 1100px and 560px with increased rem and reduced motion.
It verified the visible verification caveat and current action, the direct
deliverable, request navigation into an unvisited session, return focus, and
keyboard acknowledgment advancing after the review receipt was observed. Request
and summary fixtures cover stale or reused identities, link eligibility, and
legacy brief handling. All 33 UI source-conformance checks passed.

The existing baseline geometry fixture passed. A matched native screenshot
comparison remains unverified because the Linux headless capture reported that
no renderer was configured. The wider Dashboard run excluded two previously
recorded layout failures and found two fork-event tests expecting the old
error wording. That wording mismatch already exists on the parent commit.

Live Codex transport checks observed a question and its acknowledged response,
an accepted explicit activity report, and a persisted review brief with a
verification line. Native request focus was exercised in GPUI fixtures.
Live Claude remains unverified because its CLI is signed out. The shared
request and review fixtures include Claude snapshot coverage. Participant
testing and native macOS and Windows validation remain unverified.

## Desktop session notifications

Linux Grove tests covered visible-request suppression, separate request
identities, stale clicks, recovery alerts and opening a session in another
workspace. Shared Codex and Claude fixtures covered request and review state.
The review receipt check covered a live completion and a restored result.

The Linux adapter exercised delivery, click routing, markup escaping, daemon
replacement and dismissal against an isolated freedesktop D-Bus service.
The Windows adapter passed MSVC-target compilation and Clippy in isolation,
and the WiX shortcut identity matches the toast sender. Native banners and
window activation still need end-to-end checks on Linux, Windows and macOS.
The macOS Rust bridge compiled to metadata on Linux. Its Objective-C bridge
still needs an Apple SDK build and a bundled notification-permission check.

The live Codex permission smoke observed and declined an actual approval and
confirmed that the request cleared. This exercised the provider transport.
Claude's CLI was signed out, so live Claude notification triggers remain
unverified.

## Cross-worktree session scope line (November 2026)

Multi-checkout sidebar cards show a scope line (repository set, then the shared
worktree, shared branch, worktree pair or count) and exception lines for
unavailable checkouts and branch outliers. Worktree grouping lists reference rows
under secondary checkouts. Unit tests cover the scope derivation rules, and the
worktree grouping fixture covers reference groups, reference-only groups and
unchanged keyboard order. The HTML design mock was reviewed in headless Chrome.
Native appearance remains unverified: no isolated QA app with multi-checkout
sessions was launched, because seeding them requires live provider or tmux
sessions. Narrow-width truncation, reference-row hover and focus, and live Codex
and Claude multi-root sessions remain untested.

## Settings navigation and project removal (November 2026)

Isolated macOS Metal captures exercised the Settings category rail at 992 × 820
in Grove Dark and the compact picker at 450 × 820 in Grove Light at 125% app zoom.
The fixture populated the Projects list and covered the worktree removal
confirmation using temporary Git repositories. The separate GPUI fixtures cover
keyboard navigation and source focus. Windows and Linux native rendering and live
Codex and Claude authentication and update operations were not exercised.

## Checkout Scripts preview and folding

Linux GPUI fixtures exercise opening the script-name preview with Enter,
keeping the Run control stationary, paging through long contents, restoring
focus with Escape, folding the list around a rejected prompt, and reaching Add
and Manage. Isolated Linux desktop captures showed the floating preview and
larger Play and Send glyphs in dark and light themes. A dark desktop run showed
active and failed shell entries retained while folded, and successful runs
reported exit 0. Narrow-width coverage used a 240 px GPUI fixture. The Codex
and Claude named-prompt fixtures verify checkout
rejection, queue receipts, and draft preservation through mocked connections.
Two existing Checkout assertions still report a 48 px header offset where they
expect zero on Linux.

Live Linux transport smoke runs were attempted separately for Codex and Claude.
Codex settled both turns with two user messages and two assistant messages, but
the smoke did not observe the exact expected transcript. Claude failed after
one reply with the second prompt still queued. Full live provider acceptance
remains unverified for both. macOS and Windows were not exercised.

## Unified Projects management

Linux GPUI fixtures exercise the Home worktree menu opening the Projects page,
path-scoped expansion and focus, stale and unavailable projects, protected main
checkouts, and returning from both creation forms. Dashboard fixtures cover
draft, model, and provider identity for Codex and Claude without starting their
providers. The project service fixtures use local Git repositories to exercise
reviewed deletion and its guards.

Four broader Dashboard checks failed with matching assertions on the parent
revision and on the implementation: two Fork message expectations and two
composer geometry expectations. Native pixel comparison against the approved
workflow board remains open because the X11 display was unavailable. Live
Codex and Claude transport, macOS, and Windows were outside this local run.

## Plan approval receipts

Linux GPUI fixtures for Codex and Claude cover local and remote receipts, the
sent-message menu and opening the local approved revision. Remote history tests
check journal matching and artifact identity. The live Codex plan smoke covered
approval and persistence. Live Claude approval remains unverified because the
CLI was signed out. Opening the receipt across two connected desktops still
needs a live check.

## Summary-first shell approvals

Linux GPUI fixtures exercised the collapsed and expanded command request,
long-command bounds at enlarged text, continuing decline, stop as the sole
rejection choice, and request ownership. Isolated Linux X11 captures showed
the default and expanded tray for Codex and Claude. The live Codex transport
smoke cancelled an actual approval and confirmed the command did not run.
Live Claude remains untested because the installed CLI is signed out. A live
UI-to-provider round trip and native macOS and Windows renders remain untested.

## Referencing inline command output

Codex and Claude Linux fixtures exercised the output reference action, unchanged
draft text, no implicit submission, and removal and reattachment. Isolated
native X11 captures showed the output excerpt above the unchanged draft in
both appearances. Live provider submission of an output reference was not
exercised.

## Conversation and workspace artifacts

Live Codex and Claude sessions each published an HTML artifact. Isolated macOS
Metal captures replayed each saved provider snapshot through the native Sidebar.
Both showed an empty Checkout before publication, then the artifact between
Open Terminal and Local changes, and the same title in workspace Artifacts.
A GPUI input regression clicked a delivered PDF row, captured the canonical
file URL sent to the platform launcher, and verified that switching to an empty
conversation removed the section and its divider. Direct observation of the
external viewer window and native Linux and Windows UI checks remain open.

## Recovering an MCP action after access is restored

Run `cargo run -p grove-core --example mcp_recovery_smoke -- PROVIDER EMPTY_CWD`
with a disposable `GROVE_CONFIG_DIR`, an authenticated provider CLI, and Python 3.
A loopback HTTP MCP fixture rejects the first tool call with HTTP 401. After
the failed turn, the harness restores access at the fixture, requests an
explicit retry on the same provider thread, and counts successful actions
in the fixture's independent log. It never changes account credentials.

Linux Codex 0.174.0 completed both turns with exactly one recorded action.
Claude 2.1.339 completed the same check with the real CLI and HTTP MCP transport
using a scripted loopback model service. Its hosted run stopped at sign-in.
Both successful runs retained their original thread and recorded one side effect.
Interactive OAuth login and native Connections UI were untested.

## Remote machines

The Linux desktop check used two isolated Grove processes on the same computer with a private XWayland display, distinct Grove configurations and a disposable Git repository. It exercised pairing, a separate window, controller revocation, opening a saved machine, a real terminal with a size change and direct keystrokes, script output, Git status and worktree creation. The transport tests used a local SSH server with a disposable key and a loopback direct route. The lost-reply test uses a protocol fixture to check that a second route receives a receipt lookup instead of the original terminal input.

A further Linux check used two isolated Grove processes to discover the host, compare matching six-digit numbers, grant full access, switch computers without losing draft text and create sessions from Home. Both native Codex and Claude launched through the remote UI and received a prompt in disposable provider homes. Codex returned HTTP 401 and Claude reported that it was signed out. Authenticated replies, pending approval and question completion, live interruption, and provider recovery across machines remain unverified. Do not treat local protocol tests as evidence of authenticated provider turns.

A Linux retest used separate Grove homes on two XWayland desktops in a shared, isolated network namespace. After an empty search, the private pairing link led to matching numbers and host approval. The controller returned to Home with the host selected. The host’s external Git worktree appeared in the picker and session list. Checked ordinary Send, Ctrl+Enter, Checkout branch status, a terminal working directory, retained follow-up drafts, reopening a saved connection and blocked submission after revocation. Both Codex and Claude received prompts. Codex could not reach its service in the isolated network and Claude was signed out. The independent SSH and direct identity test passed with a disposable SSH server.

Remaining coverage includes physically distinct hosts, external network and firewall behavior, concurrent local and remote edits, long-lived sessions under latency, macOS and Windows. Verify full access with a disposable account before granting control over sensitive projects. Linux's Checkout toolbar spacing assertion also fails on the original checkout independently of remote machines.

### Browser and native workspace comparison

Run `node scripts/test-grove-web.mjs` against a current debug build with
`GROVE_CAPTURE_DIR` pointing to an existing scratch directory. Compare the
1440 × 738 dark session with the isolated Linux `remote_composer_native_qa`
session using `GROVE_REMOTE_HOME_QA=1` and a 1× display. Check the same prompt,
work duration, response, sidebar and composer. The browser fixture uses a
disposable checkout and a simulated conversation. Connection controls, host
permissions and checkout contents can differ. Check both themes and the drawer
at narrow widths separately. Geometry checks alone cannot establish pixel parity.

The isolated Chromium suite paired two workspaces with different grants,
returned to the original draft and checked revocation. Touch input exercised
pairing, Home, nested pickers, Files, the switcher, transcript and terminal at
320 × 568, 667 × 320, 390 × 340 and 768 × 1024. The short viewport simulates
reduced space. Physical keyboards, virtual keyboard animation and safe area
insets on real devices need separate checks.

Chromium also checked the 819 and 820 px sidebar transition, the 1080 px
checkout layout and both color schemes. With an isolated host, saved Codex
and Claude fixtures verified workspace filtering, searchable excerpts,
read-only previews and explicit Reopen of a projectless Claude conversation.
The checkout test opened a categorized working diff and immediately switched
to Files. The pull request view still needs a linked live branch.

The native Linux Home capture and 320 px Chromium check both selected
**No project** and retained the draft without checkout controls. The offline
Codex fixture in `scripts/test-headless-snapshots.py` launched with an empty
workspace, registered a project, restarted the host and reopened the closed
projectless conversation. Both providers have workspace isolation unit tests.

For managed agent previews, run the isolated X11
`remote_composer_native_qa` fixture with `GROVE_REMOTE_AGENT_QA=1`.
Run again with `GROVE_COMPACT_CHECKOUT_QA=1` for Claude at 110% zoom.
Both Linux fixtures opened the child transcript by moving the pointer over
the measured row. Browser checks use injected Codex and Claude histories
with actual mouse, keyboard and emulated touch input. Live child activity
and live multi-worktree provider execution remain unverified. The offline
Codex protocol fixture exercised a scoped start and host restart.

The Linux browser check exercised live Codex prompts, reload, follow-up and
recovery after restarting the isolated host. A disposable Codex conversation
also exercised forking from a user message and rewinding with Keep files.
With `GROVE_LIVE_PROVIDER=Codex` and `GROVE_TEST_SESSION_REVIEW=1`, the
browser test marked its disposable follow-up reviewed and observed Ready.
Both providers' structured questions, approvals, form responses and live
checklist changes were exercised with browser fixtures. Claude was signed
out. Authenticated Claude replies and live decision flows remain unverified.

WebKitGTK 2.54 on Linux paired with an isolated host and displayed Home,
project and composer menus, a terminal and a simulated transcript. Test
rotation with the latest reply visible, then open Tasks. The scroll distance
from the bottom stayed at zero across seven sizes from 320 to 1440 px wide.
Repeat after scrolling up to a paragraph that has content above and below.
Its top stayed aligned with the reading area through portrait, landscape and
desktop resizing. Chromium checks both cases with Codex and Claude fixtures.
Physical iOS Safari, mobile keyboards and device safe areas still need checks.

### Two-process computer connection checks

Build the Linux test executable with `cargo test --bin grove --no-run` in a checkout without a compiled relay endpoint. Pass the executable path printed by Cargo as the second argument to `scripts/test-computer-connections.sh`. Keep the original `nearby`, `lan` and `relay` checks alongside the code scenarios below. Use an X11 display, unprivileged user and network namespaces, iproute2 and util-linux. Relay mode also needs OpenSSL and Node. Set `GROVE_NETWORK_CAPTURE=1` with ImageMagick available to capture the native manager. Results go under `.grove-artifacts/`.

For pairing changes use the following modes. All network changes run in fresh namespaces. Packet filtering requires nftables. Use a private X11 display and a checkout with no configured relay for reproducible results.

| Modes | Evidence |
|---|---|
| `code`, `code-direct`, `code-relay` | Code entry, encrypted direct pairing, preference for LAN when a relay exists, and a relay between disjoint networks. |
| `code-udp`, `code-tcp`, `code-both` | Drop discovery, direct transport or both. Check packet counters and require live workspace state over a local TLS relay. |
| `lan-udp`, `code-blocked`, `code-offline` | Direct invitation without discovery, no grant without a route, and recovery guidance for an unreachable relay. |
| `code-wrong`, `code-decline`, `code-cancel` | No saved grant after a mismatched code, rejection or withdrawn request. |
| `code-work` | Reconnect using the saved identity, write a file in a disposable repository via the remote terminal, observe Git status and revoke access. |
| `code-providers` | Use installed Codex and Claude executables with empty provider homes. Check that the first prompt is visible in each remote session. This cannot establish authenticated model replies. |

Two Linux GPUI processes with distinct keys and configurations exchanged live workspace state. Nearby discovered the host at 10.52.1.1 from 10.52.1.2 and compared the six digits before granting view access. LAN used a single invitation. Relay put the host at 10.52.2.2 with no direct route to the controller and connected both outbound to the test TLS service. Both invitation runs checked that changing access blocks copying the previous invitation and that redemption consumes the code. The harness transfers the link privately without using the system clipboard.

These checks use virtual networks on one machine. Still verify physical Wi-Fi, independent internet connections through a deployed [Grove relay](relay.md), active route switching, real clipboard handoff, expiration and revocation across networks, and live Codex and Claude operations. Native captures cover the Hub, Share and Connect pages at narrow light and standard dark sizes. Keyboard and pointer states, other platforms and the container image need separate verification.

### Transcript screenshots and image galleries

Linux native X11 captures and the served Chromium client exercised single,
paired, gallery, chart and related image layouts at desktop and narrow widths.
The native gallery fixture and the browser suite accept GROVE_GALLERY_DIR
with clean.png, dirty.png, branch.png, more.png and chart.png. Use a disposable
directory for capture output. The native attachment fixture accepts
GROVE_ARTIFACT_CAPTURE_HTML for a saved offline document. Use separate
GROVE_CONFIG_DIR and GROVE_TEST_CONFIG_DIR settings pointing at the same
isolated QA root. Preview rendering uses native WebKit when available and
a sandboxed system browser on a headless host.

Codex passed live publication without a manual preview. Claude passed the
native and served browser fixtures. Repeat visuals_smoke for Claude with an
authenticated CLI, as the live run returned a sign-in error. Read-only
transfer, invalidation and thumbnail inspection were checked locally. A
physical second machine and native macOS and Windows captures remain untested.
