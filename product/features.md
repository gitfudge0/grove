# Feature behavior

## Desktop notifications

Grove sends a desktop alert when a live background session gets an actionable
approval, question, input request, plan artifact, confirmed terminal prompt, or
blocking failure with a recovery path. New results awaiting review can also
notify. An alert observed in the focused conversation stays quiet. Routine
working, retrying and idle states, terminal bells alone, and results restored
from disk do not trigger desktop alerts.

Each alert belongs to its live request or result. Grove retires it when that
state resolves or the session closes. Where the desktop supports notification
actions, clicking a current alert opens its session in the owning workspace.
Answers, approvals and retries stay in the conversation. Alerts use a short
status, provider and project name. Request text, paths, commands and answers
stay in Grove.

Bundled macOS builds use Notification Center permission, the Windows MSI
registers Grove's toast identity, and Linux uses the desktop's freedesktop
notification service when available. System notification settings control
delivery. In-app attention indicators remain available on all three systems.

Read the relevant section when changing file categories, plans or HTML reports.

## Change categories

Grove groups changed files under Code, Tests, Docs, and Config. Unrecognized file types appear under Uncategorized. Classification uses paths and filenames, never an AI guess about the intent of a change. A file belongs to exactly one parent and optionally one subcategory. Parents include files without a subcategory; there is no Other row.

Populated parents appear in the checkout card, even when only one parent is present. The arrow expands populated subcategories. Clicking a parent or child opens its filtered diff. Expansion is local to the selected checkout. New file and mapping changes are picked up by the existing status refresh.

Built-in subcategories recognize Tests → Unit, Integration, End-to-end, Fixtures & snapshots; Config → Dependencies & lockfiles, Build & tooling, CI/CD, Deployment & infrastructure, Environment & app settings; Code → Scripts & automation, Assets. Generic test filenames remain under Tests without guessing unit versus integration. Unit and integration directory names require test context. Bare JSON/YAML/TOML and arbitrary dotfiles do not imply Config. Test and docs context takes priority over extensions.

### Optional repository mappings

Create `.grove/change-categories.json` in each checkout. No mapping is required. For example:

```json
{
  "rules": [
    { "path": "src/views/special.rs", "category": "code", "subcategory": "Special UI" },
    { "path": "src/views/", "category": "code", "subcategory": "UI" },
    { "path": "resources/settings.json", "category": "config" }
  ]
}
```

Rules run in array order, before built-in conventions; the first match wins. Paths are case-sensitive, relative to the checkout, and use `/`. A trailing slash matches that directory's descendants; otherwise the match is exact. `src/views/` does not match `src/views-old/`. Globs and absolute or parent-relative paths are unsupported. Put specific rules before broader directory rules. Valid categories are `code`, `tests`, `docs`, `config`, and `uncategorized`. Omit `subcategory` to keep files directly in the parent. Custom subcategory labels must be nonempty, contain no control characters, and be at most 64 bytes.

Files are limited to 64 KiB and 256 rules. A missing mapping uses built-ins. An unreadable or invalid mapping logs a warning and falls back to built-ins as a whole; it never removes changed files from the summary or diff. Overrides are read as data and execute no commands. Commit the mapping to share it with teammates and future worktrees.


## Artifact versions

Workspace Artifacts and the current conversation’s Artifacts tab collect revisions of the same visual or plan under a single title. Grove uses the saved visual or plan identifier within that conversation. Separate publications with the same title stay separate. Opening the title shows the latest version. Expand the history to open an earlier version, or search Workspace Artifacts for a phrase from that revision. Each original transcript link still opens its own saved version.

## Plan artifacts

A Codex or Claude conversation can publish a versioned implementation plan as an offline HTML artifact. Grove consumes a single `grove-plan` fenced JSON object in the completed assistant response, validates its structure and registered-root asset paths, then renders it with the bundled shared document runtime. Short prose plans can remain in the conversation. Each published revision has a transcript Artifact row and an immutable saved document. Its Checkout history entry and any approval receipt open that same document.

Use a stable `plan_id`, a distinct `revision_id` and a title. Implementation plans pair `presentation` with `implementation`. **Review plan** opens the saved revision. The attachment shows its review state. New revisions show the author's `revision_changes` and previously submitted answers. Reopening a question removes that answer from the settled list. Unsent drafts stay with the revision.

For branching workflows, supply up to eight `implementation.scenarios`. Give each a distinct `label`, an `example`, an `outcome` and one to twelve `steps`. Each step links an `action` to a `chapter` ID. Add a `condition` to explain when the step applies and an optional `otherwise` to describe the alternative. Readers can switch examples and explore their chapters without making a decision. With no scenarios, the opening shows the plan flow or the first chapter exhibit, such as a before-and-after comparison, schema or call sequence.

Open decisions, scope, risks and success criteria precede the expandable chapters. Each chapter carries examples, exhibits, code and checks. Slices group chapter IDs by PR and name earlier PR dependencies. Delivery lists ordered commits, release order and production steps. The optional appendix accepts Markdown. See the [four-change example](../crates/grove-core/src/rich_plan/chapters.json).

For exploration, use a tree of observable behavior claims. Markdown bodies and presentation-only plans remain supported. Presentation fields carry the outcome, risks, verification criteria, scope and revision changes. Exhibits may include code, diagrams, tables, local images and saved HTML attachments. Referenced assets use file paths relative to the checkout root. Decisions can carry suggested options and accept custom answers. The author cannot preselect a reader's answer.

Readers answer decisions in the plan and use the shared Comment sidebar for feedback. Grove saves unsent answers and contextual comments with the exact revision and restores them when the reader reopens it. **Send response** submits answers. **Send to Session** delivers comments independently and cannot approve implementation. The ordinary composer keeps its draft. Forked conversations can read inherited plan artifacts and their saved feedback. A decision-bearing revision requires the reader's answers and a new revision that incorporates them. Its `finalized_from` record must identify the prior revision and exact submitted answers. A finalized revision, or a plan that never required decisions, supports explicit **Approve & implement**. Grove validates owner, immutable revision, current revision and journaled delivery state before dispatch. **Change decisions** asks for a fresh decision revision and revokes approval eligibility on the current one. A revision can remain readable after a later revision replaces it.

A restored conversation with historical `.grove-plan.json` input uses the existing saved document and saved assets to create its publication. Original message links retain their message-specific source binding. A failed conversion keeps the original snapshot available and displays its error. File-backed historical imports keep their existing traversal checks, size limits and diagnostics.

## Explicit HTML visual publication

A published HTML artifact has one transcript card with a title, format and Open artifact button. The adjacent Open in browser icon opens the same snapshot when file access is available. When a linked HTML deliverable matches the prepared publication, Grove omits the redundant file card and standalone delivery link. Other files and links in sentences remain available. Every presentation mode opens live HTML in the
dedicated document viewer; the transcript contains no live HTML or automatic
thumbnail capture. Back restores the conversation and the viewer retains input
and camera state when reopened. The `presentation` hint (`inline`, `dashboard`,
`canvas`, `document`) and width/height remain authoring and agent-preview metadata.
Optional `preview_region` supplies a scroll origin or a cooperating canvas frame
through the one-time `grove:initial-view` event. Agent-requested native screenshot
previews remain available without publishing an artifact.

New Codex and Claude conversations publish HTML artifacts through the private
`grove_visuals.render_html` tool. Fenced HTML stays code and ordinary local HTML
links open the file viewer; Open in browser links remain external. Historical report fences and links in older saved conversations open their converted report artifacts.

`render_html` accepts exactly one of complete inline `html` or an absolute local
`path`, a title and a stable `request_id`. An optional `visual_id` creates a new
immutable revision; it never edits an earlier reply. Each call must match one
observed root tool event in the active owning turn. Calls without reliable root
ownership, including inherited child-agent calls, fail with an explicit error.
Read-only side conversations receive no visual tools. User MCP sources are
preserved when Grove registers its separate authenticated session-local endpoint.

Publication commits the offline document and reference atomically before returning
success. The tool event anchors the visual; normal tool receipts remain available,
and visuals remain visible when work details are collapsed. Saved references load
private bundles after restart, fork and source deletion. Recovery reconciles a
commit whose acknowledgement was interrupted, provided its source event remains.
Rewinds hide removed anchors. Conservative cleanup scans saved records, archives
and journals, retaining active-session retry records and recent orphan commits;
unknown/unreadable roots prevent sweeping. Private bundles are not repository artifacts.

Source documents are limited to 2 MiB and prepared bundles to 10 MiB. Authorized
local PNG, JPEG and WebP images are embedded after root, regular-file, identity,
size and decoding checks (at most 64 assets). Inline CSS, JavaScript, fonts and SVG;
external dependencies and network/file loading are unsupported. Direct host reads
require positively acknowledged effective bypass permissions; otherwise pass
inline HTML with data assets. An MCP registration never broadens provider access.

Codex and Claude can publish any artifact directly, including delegated artifacts.
Native preview is optional for every presentation unless the user requests it.
When available, `preview_html` accepts the same inputs and returns a PNG image, source digest,
viewport/content dimensions, actual raster dimensions and bounded available
console diagnostics. It publishes nothing. Capture uses isolated nonactivating
native webviews with the same offline preparation, fonts, theme and motion policy
as inline rendering. Widths 240–1600 and heights 80–2000 are supported; use 360 and
728 for narrow/desktop checks. Capture concurrency, readiness and timeouts are
bounded. Cancellation/teardown discards the temporary document; unavailable native
capture does not disable publication. No browser download is required.

macOS capture uses WebKit snapshots, Linux uses WebKitGTK snapshots, and Windows
uses WebView2 screenshot capture. Platform source coverage is not runtime parity;
see `verification.md` for observed and unavailable checks. A headless core actor has
no native capture loop and returns an unavailable error rather than a fake image.

## Images in agent replies

Codex and Claude can place a local PNG, JPEG or WebP on its own Markdown line
with `![Sunrise forecast](forecast.png)`. To link a capture to an original,
use `[![Slide 4, weekly growth](growth.png)](launch.pptx)`. Save the screenshot
in the checkout. Use adjacent lines for related captures. Choose a relevant
page, chart or viewport for long documents. Grove does not run an office suite
or open arbitrary files to make thumbnails.

Where HTML capture is available, `preview_html` accepts `reply_image: true`
and returns a session-specific image name on successful retention. Use that
name in the linked image syntax with the original local HTML file. An ordinary
HTML publication still has its own artifact row.

Grove keeps the first successful snapshot per reply in private visual storage.
The image opens that snapshot, while the filename targets the current file.
Use distinct filenames for revisions. If capture failed or a historical reply
has no snapshot, the first successful load uses the file available then.
Image reads are limited to 16 MiB each and retained previews to 2048 pixels
on the long edge and 8 MiB encoded. Up to 24 previews are recognized per reply.

## Report artifacts

Authored HTML artifacts default to the shared document UI in both preview and publication. Codex and Claude use another presentation only when the user or an applicable skill specifies one. Grove supplies the offline document runtime for headings, the contents rail, reading progress and section feedback. An ordinary HTML body with a title and headings is sufficient. Dashboard and canvas artifacts retain their own layout. Both the preview and the saved artifact use the same prepared bytes.

For every writable HTML publication, including plans, reviews and change descriptions, select text in Preview or enter Comment mode to pick a component, choose its parent or mark a rectangular area. Press C to switch modes and Escape to leave a selection. Each numbered pin can hold multiple editable comments. Use Add beside Overall note to comment on the whole artifact. The sidebar groups comments by pin and shows the original selection map for each area. Target details reveals selectors and positions. Send to Session sends the listed comments directly to the owning conversation and preserves its composer draft. The sidebar follows the artifact’s light or dark mode. Confirmed delivery closes the sending viewer. Reopening shows the comments under Previously sent. Rejected submissions remain open and editable for retry. Plans retain their separate decision and approval controls.

Connected viewers require agent access and a supporting host. Grove keeps draft comments, sent notes and unfinished edits in private local storage on the reviewing computer, separately for each session and publication revision. Reopening the same revision restores its pins. New feedback includes only unsent notes. Previously sent shows earlier comments and overall notes. A successful Done archives the session and clears its local comment files. This does not remove feedback already in the conversation. The Send to session button shows progress while the desktop host waits for the matching provider queue receipt. It briefly confirms acceptance before closing the viewer. The conversation groups sent comments by target and keeps technical details collapsed. Area thumbnails use the recorded selection bounds and include local layout hints while cached. The receipt confirms queue admission, not completion of the turn. Marked regions describe the original viewport, bounds and nearby component without uploading page images. Read-only publications, linked files, exports and structured workflows keep their existing controls.

When Grove accepts feedback, plan approval, a request to change decisions or regeneration, the artifact closes and the conversation appears. Saving a comment or reviewing a response keeps the artifact open. A rejected request leaves the viewer available for correction.

The app generates plan, description and review HTML from validated workflow content. These documents use the same bundled design as reports. Their native viewer accepts bounded responses only for the opened immutable publication. The workflow owner validates the action, session, revision and current state. Browser exports retain local reading and copying. Host actions require the owning conversation.

Historical complete HTML fences and local files marked as integrated reports are converted during session restoration. The conversion keeps the original message and uses its owning session, message and source position or link as the publication identity. The report remains available after a linked source moves or changes. A conversion failure leaves the original available and displays the error. Converted reports identify unavailable historical provenance.

The shared runtime and its source pin live in [vendor/workflow-document](../vendor/workflow-document/README.md). Native WebKit, WebKitGTK and WebView2 readers preserve the existing offline CSP and network and filesystem restrictions.

## Describe changes

Checkout offers **Describe changes** in the always-visible overflow menu beside
the **Local changes** and **Pull request** section headings. Placement establishes
scope: local changes include staged, unstaged and nonignored untracked files
against HEAD; the PR uses GitHub's base-to-head diff. No source dropdown or
separate tool action rows are shown. The scopes are never combined. A command or Checkout action creates a dedicated,
retained conversation with the selected provider and checkout, preserving the
originating composer draft. A repeated invocation while that source is generating
opens the active session. The immutable diff is captured and saved before the
session's normal provider turn receives it. The validated final result opens in
the conversation’s HTML artifact viewer. Close it to return to the retained conversation.

Grove keeps one canonical private JSON result per PR identity or local checkout
under its configuration directory's `change-descriptions/sources/`. Stable hashed
paths are independent of session, model and snapshot revision. Session links and
captured jobs are separate recovery metadata. Regeneration atomically replaces the
same result, with a locked source claim and unique request identity preventing an
older generation from overwriting a newer one, even after restart. Acknowledged
cancellation/failure retires only its own request and preserves the previous result.

A saved result exposes **Open description** in its source section's overflow
menu, including after local edits disappear or a PR is detached. It reopens the
saved document with source context and freshness status. Regeneration is an explicit action in the artifact. Both links and
results survive restart.
Reopening reads the canonical result, and freshness checks show stale or unavailable
source state. Interrupted jobs may import their exact completed conversation result;
Grove never resubmits an uncertain request automatically.

The offline artifact shows the behavior summary, a file walkthrough grouped by purpose, optional offline flow diagram, coverage, and the captured read-only patches.
Binary, oversized, missing and model-omitted patches remain visible as coverage
limits. No test execution is implied. Background freshness checks mark changed or
unverifiable snapshots; stale results remain readable/copyable but cannot publish.
Cancellation interrupts the owning provider turn and preserves the previous
saved description. Saving a completed result is a short finalization phase with
Cancel disabled.

**Copy Markdown** copies the generated result. **Update PR description** opens an
editable native preview, preserves existing human context and the PR title, and
publishes only after explicit confirmation. Publication rechecks checkout, PR
head/base and the body captured for the preview. A competing write after that
preflight cannot be atomically excluded by GitHub's body-update API. Successful
updates retain their acknowledged body for later freshness checks. GitHub.com is
supported; enterprise hosts report an unsupported URL rather than guessing.

### Shared Codex and Claude skill

Grove bundles `describe-changes/SKILL.md`. In either provider's Grove composer,
`/describe-changes` or `$describe-changes` opens the same native workflow. Optional
`local`, `pr`, or a GitHub.com pull request URL selects a scope. Explicit URLs
describe that PR without switching or attaching the checkout. Dashboard commands
are intercepted before catalog discovery or activation of the originating draft;
the new session uses the Dashboard composer's selected provider and checkout. Without an argument, use
local changes. Section menus provide their source explicitly; command source
arguments remain available for precise selection.
Completions reserve this name, and Grove intercepts the whole command before
submitting it to the originating provider. The new session receives a captured-diff
generation prompt with a unique durable request identity. The command draft stays
intact; attachments and quoted
references are rejected with an explanation and preserved. Invalid arguments show
usage. This is a user-invoked Grove skill, not an autonomous model tool; provider
global skill directories remain unchanged, and read-only side conversations do
not receive it. Codex and Claude use authenticated retained conversations.
Claude launches snapshot generation
with an empty built-in tool list and no MCP servers, then resumes the same thread
with the normal configuration for follow-up. Codex samples a fresh private
thread using its non-executing text sampling API, then records
the exchange in the retained conversation. A tool attempt or an unsupported CLI
ends generation without submitting an ordinary tool-enabled turn.


## Built-in prompts

Built-in writing prompts support Grove actions for Codex and Claude. Settings does
not expose a Prompts category or prompt editor. Existing saved overrides remain
compatible with future generations and Grove-managed workflow requirements.
Create PR generates title and Markdown body from the published branch comparison,
then opens the existing editable GitHub form; generation does not submit a PR.

Describe changes accepts optional extended Markdown content for headings,
paragraphs, lists, tables, blockquotes, code and file links, rendered by Grove's
native Markdown components. The existing Mermaid field provides diagrams.
Snapshot context, file walkthrough and honest coverage remain visible independently.
Copy Markdown and PR update previews include extended content. Older saved results
without extended content remain readable. Prompt changes never rewrite saved results.


## Review changes

Checkout's source-specific **Review changes** menu action, `/review [local|pr|PR-URL]` and
`$review [local|pr|PR-URL]` work from Dashboard and either Codex or Claude composer
before catalog discovery or source draft activation. Local scope captures staged,
unstaged and nonignored untracked changes against HEAD. PR scope captures the
attached or explicitly supplied GitHub PR against its base. These scopes never
combine. An omitted command scope uses the captured source in a retained review
session, otherwise local changes. Invalid arguments and attached images/references are rejected with the
source draft preserved.

Each request creates a dedicated retained conversation using the selected
provider, model and normal session preferences, or reopens its already-active
request for the same source. The originating conversation is never submitted.
Grove captures a bounded immutable diff before initial generation. Claude runs the
initial generation with built-in tools and MCP servers disabled and restores
the normal configuration for follow-up. Codex uses the isolated text sampling path described above.

The HTML artifact presents introduced, actionable P0–P3 findings with concrete triggers,
consequences, rationale, next steps and exact captured old/new-side line ranges.
Paths and ranges must match complete supplied patches and overlap changed lines.
Coverage names omitted, partial and model-unreviewed files. No findings means no
issues were identified in the reviewed patches, not merge approval or a guarantee
of correctness. Findings, captured diffs and Copy Markdown retain their snapshot.
Saved custom Review writing instructions can change the prose;
Grove-owned schema, evidence and coverage validation remain mandatory.

One private atomic canonical result per source replaces its predecessor only
after validation. An **Open review** entry remains in the corresponding source section's overflow
menu, even if local changes or the attached PR no longer exist. Links and results survive restart. The published document reopens inside the owning conversation. Captured request transport and reserved `grove-review`
blocks stay in model and recovery data. The visible response has an Artifact row.
Ordinary later answers are never imported as a new original review. Stale results
show **Out of date** and remain readable. Regeneration preserves the previous
result on failure/cancellation; Saving review rejects cancellation until its
atomic save finishes. Review does not automatically publish GitHub comments or
apply fixes.
