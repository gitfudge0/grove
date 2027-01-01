# Native provider contracts

`grove-core::provider` owns shared session state, commands, questions, subagents,
submission receipts, recovery and persistence. `codex` and `claude` own their
native transports. Existing `codex` imports remain compatible through reexports;
the `codex-sessions` recovery directory retains its location. Inline serialized
sessions remain compatible; filesystem recovery uses the journal format below.

Capabilities describe support represented by the current snapshot: Codex editing
follows observed history mode, Claude editing uses native forks, and steering
combines Codex transport support with Claude live readiness. Remembered support
does not authorize an action while disconnected; active-turn availability also
checks turn identity, status, compaction and recovery. There is no second
persisted capability cache.

## Send-time checkpoints

Codex and Claude keep conversation rewind anchors even when file restore is
unavailable. A main checkout in any root rules out restoring the whole workspace,
so ordinary sends skip the file snapshot for that scope. Linked worktrees still
capture files immediately before dispatch with the existing 500 ms budget.
Explicit recovery snapshots are independent of this optimization.

## Model discovery

The Dashboard discovers only its selected provider. Model browsing discovers the
visible provider, or providers with saved favorites in the available scope.
Browsing never changes the launch provider or creates a conversation.

The registered project's optional Dashboard provider/model pair is a user
preference, not a catalog or readiness signal. Worktrees share the preference
but validate independently. The Dashboard and its picker derive discovery from
the same checkout, provider, context roots and launch options. A model-only
request with a fresh matching fingerprint can show rows without waiting for
checkout discovery. On a miss it joins a compatible metadata handshake rather
than starting a duplicate one. A generation or fingerprint change must not
publish stale rows, errors or readiness in the current destination.

Last successful model lists are stored separately from workspace skills and
configured defaults under `provider-models` in Grove's configuration directory.
Only model metadata, its fetch timestamp and a versioned fingerprint are persisted, using private
atomic writes; credentials, config contents, drafts and transcripts are excluded.
The fingerprint separates provider/account environment, launch configuration,
context roots, local provider overrides and executable identity. Ordinary empty
checkouts can share a catalog; custom configuration keeps conservative isolation.
Disk loading and fingerprinting run on background/provider threads.

Model lists require rediscovery after five minutes (or a backward clock change), while
remembered rows remain available for display. Picker refreshes and their outcomes
are shared within the matching scope across opens. Reopening joins pending work.
An open picker rechecks freshness and retries failed discovery with backoff. Source changes invalidate workspace
metadata through shared, provider-specific background scans at five-second
intervals; explicit retry bypasses the scan memo. Matching sessions share a scan
and pass its input fingerprint through discovery rather than scanning twice.
Source-root fingerprints are also shared across checkout scopes for five seconds,
so global installations are not walked once per open checkout. Fingerprints hash
relevant content paths and bytes, ignoring empty directories and runtime
`.in_use` trees. Claude plugin sources come from enabled registry installations
and their `skills`, `commands`, and `.claude-plugin` folders; stale cache versions
are not scanned. Project and local settings override user plugin enablement.
Automatic session watchers attempt at most one metadata handshake per scope per
minute, retaining ready metadata during cooldown and retrying deferred changes.
Explicit refresh/retry bypasses the source memo and cooldown.
Account/configuration changes also invalidate the model identity.
Codex initialization reuses a fresh known model list
while still reading skills and configured defaults. Claude's required initialize
response includes models, so a necessary workspace/session handshake still
receives them. Model-only browsing can reuse either provider without a handshake,
including after an app restart.

Claude permission-mode discovery shares one `--help` probe per executable and
environment identity, including concurrent requests from different checkouts.
Successful probes expire after 24 hours; failed probes retry after 30 seconds.
Draft command delivery wakes on queued actions rather than polling an idle timer.
New Session retains its draft and worktree rows, reuses matching worktree discovery
for ten seconds and joins an existing refresh. Expired rows stay visible during
background refresh; Retry and successful worktree creation force rediscovery.

**Refresh models** reloads the visible provider scope. Existing rows remain usable
while refreshing. Failure retains usable rows. Discovery failures with no rows expose Retry. Refreshed capabilities
reach the owning session and transport without reconfiguring its model, access or
conversation. Successful refresh replaces the shared model catalog. The last
successful disk record survives a failed refresh; it does not turn that refresh
into a success. Only matching rows can be kept across a failed refresh.
Model-only cache hydration never authorizes a dashboard launch. Launch requires
checkout readiness and validation of any explicit model against the advertised
list. An unavailable choice is replaced only by an explicit action.

For a Dashboard draft, Grove checks executable availability separately from model
freshness. Installed Codex and Claude executables qualify from first use. Pickers
share a short-lived availability check on a background thread.
Grove rechecks the executable before launching a draft. Confirmed missing
executables remove provider groups and cached rows from the picker and gate
launch while retaining the successful disk catalog. An inconclusive
lookup still allows the Unix login-shell fallback. Retry resolves the
executable again, so installation into an existing search directory can
recover without restarting Grove. A live conversation can continue to use
models from its running transport.

`native_catalog_smoke PROVIDER EMPTY_CWD` checks full metadata discovery and warm
reuse. Its optional `models` mode checks model-only reuse in another process;
`refresh-models` forces a fresh lookup. Use disposable `GROVE_CONFIG_DIR` and
`GROVE_PROVIDER_DIAGNOSTICS_DIR` directories to count actual subprocess handshakes.

## Snapshot generation

Review and description generation require a separate snapshot submission. Claude
resumes the session in a process with an empty built-in tool list, strict empty
MCP configuration and hooks disabled. Grove checks the reported inventory and
restores the original launch options for the next ordinary turn.

Codex creates a private temporary working directory and a dedicated native
thread with the selected inference provider. Native sampling requires a finished
turn, so Grove runs the fixed host command `exit 0` there before submitting the
snapshot through `thread/sample`. Model tool attempts produce no text and cannot
execute. Grove deletes the helper thread, injects the successful exchange into
the retained thread for follow-up, and journals its display rows because Codex
omits injected items from native turn history. An interrupted generation or an
unsupported sampling RPC never falls back to an ordinary turn.
`snapshot_permission_smoke codex|claude` checks restricted file access and
restored access in a disposable checkout with an empty `GROVE_CONFIG_DIR`.

## Completion and recovery

Desktop and browser controllers own their composer drafts. Send, Queue and
Steer must preserve the provider host’s independent input, even for identical
text or references. The authenticated local desktop can continue alongside a
legacy host draft. Other controllers still use the host draft protection check.
The pending foreground dispatch uses an opaque identity derived from the
saved session key, authenticated peer and operation. A restart with an
unresolved dispatch leaves an unknown-outcome notice. Never replay it.

Codex accepts late tool events for settled turns. Claude waits for authoritative
session idle when the installed CLI reports session-state notifications; a root
result alone does not settle unfinished tool rows. Late tool results retain their
own status and output. Older CLIs without session-state notifications settle at
the result boundary. An `api_error` terminal reason is a failure even when the
result's `is_error` flag is false. Reply completion leaves an unconfirmed
tool outcome unknown. A matching late result supplies its actual status, even
if the next Codex turn has started.

Native thread ownership is held by an OS file lock for the owning provider
process's lifetime. Grove configurations sharing a user data directory and native
provider store coordinate ownership. A second connection to the
same provider/thread refuses before resuming it; new thread IDs are claimed when
reported. Fork targets have independent ownership. Lock files remain on disk so
unlinking cannot split ownership; closing or crashing the process releases the
OS lock. A configuration-local lock also coordinates with older Grove versions
using the same configuration. Other native CLI clients rely on the provider's own refusal.
Native resume errors preserve identity
and never silently start a replacement conversation.

## Recovery storage and durability

Native recovery and archive files use a small atomic JSON head plus a private
append-only transcript journal. The head's `grove_transcript_journal` reference
commits a format version, a sibling filename and an exact byte boundary. Text
appends record their suffix; unchanged item identities skip serialization. A
versioned metadata prefix holds child transcripts, side conversations and rich
plans, so those payloads also use journal patches rather than inflating the head.
Recovery replays only committed bytes. An incomplete trailing append is ignored
and removed before the next write; missing or truncated committed data produces
a warning and preserves the damaged files. Compaction writes a new journal
before replacing the head, and removes the old journal only after that commit.
Truncating a transcript also compacts it. Files use private tempfile permissions.

Readers of session files must use `provider::load_saved_session`,
`load_history_session` or the bulk recovery loaders. Direct `SavedSession` JSON
serialization remains the inline interchange representation; deserializing a
filesystem head alone does not hydrate its transcript. Existing inline recovery
files load and migrate on their next successful save. Older Grove versions do
not understand journal heads; downgrade requires exporting an inline session
through a journal-aware reader first. Copying or backing up a recovery directory
must include its referenced journals.

Before dispatching a root model turn, Grove durably records a private operation
ID. Startup or transport loss with an outstanding ID produces an “Action outcome
unknown” transcript notice, including when the provider acted before sending a
tool-start event. Inspect external state before an explicit retry. An immutable
Grove publication bundle with the same session and tool item proves publication
completed and restores the tool outcome. An ordinary provider-owned action with
no authoritative result remains uncertain.

Routine provider saves coalesce on a disk worker at a two-second interval, and
metadata-only updates do not rewrite the transcript. Title/status notifications
with unchanged persisted inputs do not enqueue another save. Explicit checkpoint,
rewind, plan-delivery, turn-completion and stop paths wait for durable completion;
archival drains pending writes before removing the active record. Journal data
is synced before committing its head; the replacement head and containing
directory retain their existing durability syncs. Errors return to the actor and
remain visible, and failed background saves become eligible for retry. Archive
lists read heads, then hydrate a selected session or background search on demand.

## Opt-in protocol diagnostics

Set `GROVE_PROVIDER_DIAGNOSTICS_DIR` to an absolute directory before launching
Grove to record one randomly named NDJSON file per Codex or Claude subprocess.
The feature is off by default. Each file stops at 1 MiB; existing files are never
overwritten. Unix captures are created with mode `0600`. Directory ownership and
retention remain with the user; remove captures when no longer needed.

Records include capture-local aliases for RPC and control requests, Codex items,
and Claude tool blocks. A final capture_truncated record marks the size limit.
Other fields include sequence, timestamp, direction, a fixed protocol-event label,
and an error flag. Unknown event names become `other`. No request IDs, native
thread IDs, prompts, model text, tool arguments/results, stderr, configuration,
or credentials are recorded. Capture failure never interrupts a conversation.
These traces reveal ordering/timing, not full provider payloads.

## Focused live verification

Build the `codex_native_smoke` and `claude_native_smoke` examples. Run each with a
fresh `GROVE_CONFIG_DIR` and a separate empty disposable cwd. They exercise the
production Rust transport, command execution, duplicate-thread refusal, persisted
resume/context retention, and interruption. Enable the diagnostics variable with
a separate disposable capture directory to check actual metadata emission.
Fixtures and unit tests do not establish live provider behavior; record Codex and
Claude results separately, including platform and unavailable checks.

## MCP connection failures

MCP server health is separate from conversation health. In main conversations,
Codex startup-status notifications and Claude's initialization inventory/status
queries produce literal transcript warnings naming the unavailable server,
including the provider-reported error and CLI authentication/reconnect guidance.
Healthy tools and the model turn remain usable. Repeated unchanged failures are
suppressed within a connection; recovery permits a later failure to be reported.
Grove does not retry or change external MCP credentials automatically.

Claude health queries run after initialization, at most once every five seconds.
Unsupported or unanswered queries disable polling for that connection without
failing or blocking the conversation. Configuration and message editing do not
wait for these optional requests. Configurations, headers, and credentials are
not copied from status inventories into notices. Codex CLIs without startup-status
notifications do not provide this warning coverage.

## Context measurements

`SavedSession.context` retains used/window occupancy. Optional `context_details`
preserves provider attribution, model, receipt time and measurement source.
Fresh occupancy replaces old attribution so totals and breakdowns cannot silently
refer to different requests. Claude’s optional `get_context_usage` query retains
supported categories and child counts; reserved/free/deferred rows are not added
to used context. Known legacy category names are supported without guessing the
meaning of new categories. `RefreshContext` is a coalesced, bounded optional query;
unsupported responses and timeouts leave the conversation usable. Its reply is
accepted only for the current context generation/model. Codex uses its latest
thread usage notification and does not invent content attribution.

`context_usage_smoke` exercises the production adapter with disposable cwd and
`GROVE_CONFIG_DIR`, separately for `claude` and `codex`. It reports numeric
measurement coverage without printing prompts, tool payloads or credentials.

Codex context details also retain optional `accounting` from `tokenUsage.last`
and `tokenUsage.total`. Each counter remains optional so older payloads and
reported zero values stay distinct. Input cache subcounts and reasoning output
are preserved without recomputing the provider total. Model changes and
compaction invalidate obsolete latest-request accounting. The Context card does not render request accounting or tool activity.

The selected connected Claude panel requests one full measurement per new
context generation after the provider becomes idle, also recovering restored or
invalidated measurements. Busy sessions continue to receive occupancy events
without repeated category queries. Idle time and redraws alone do not poll full
counting. Errors/timeouts stay nonfatal; manual Refresh can retry. Category
aggregation is presentation-only: original provider categories and child counts
remain retained without fabricated attribution.

## Suggested next replies

Selected native conversation views can request one transient next-user-reply
candidate after a newly observed successful completed response. These isolated,
structured requests use `gpt-6-luna` for Codex and `haiku` for Claude regardless of
the main session model, through existing CLI authentication. They consume provider
usage but never enter the main conversation or perform repository actions.

Input context is bounded to the latest user request and final assistant response;
commentary, tools and reasoning are excluded. Codex jobs ignore user config and
rules, disable hooks and integrations, and use a private cwd and read-only sandbox.
Claude jobs disable tools, hooks, slash commands and session persistence. Model
requests time out after 15 seconds; unavailable models/authentication, malformed
output and cancellation leave normal typing usable without a user-facing error.
Stale results are discarded and process cancellation follows the owning view.
Candidates are not persisted, and typing only matches the fixed candidate locally.

## Provider connection management

`connections` owns context-bound account status, explicit MCP discovery and transient authentication jobs. Settings captures the selected provider, checkout and saved configuration arguments. Executable/environment resolution and configuration fingerprinting run on background threads. Credential-store reservations are shared across checkouts and executable versions; provider use by side chat and independent commit/title/suggestion requests shares atomic admission with credential changes. Native launches, prompt admission, queued dispatch and rich-plan journaling also reject or wait for an owned credential mutation. Native actors hold the same lease from actual wire admission through pending/active model work until authoritative idle or owned-process cleanup, so a stale UI snapshot cannot admit credential mutation during a newly dispatched turn.

Codex account status uses `login status`; signed-out status may arrive on stderr with a nonzero exit. Claude uses `auth status --json`, where `loggedIn: false` is a recognized result even with exit 1. Nonempty externally supplied credentials and reported API-key methods are managed externally. Disabled cloud toggle flags do not suppress browser sign-in.

Codex configuration inventory uses `mcp list --json`; explicit live checks use a dedicated initialized app-server and `mcpServerStatus/list`. OAuth authorization and a successful server handshake are separate fields; a null runtime status does not imply failure when server info and tools discovery confirm a connection. Claude discovery uses its CLI inventory, preserving its unapproved-project-server gate. Only a known status suffix is interpreted; commands/URLs containing status words cannot invent success. Unknown output is unavailable, not an empty inventory. Configuration bodies, headers and raw discovery errors are excluded from displayed rows.

Login/logout execute provider-owned commands with literal argument vectors in a dedicated PTY. Output and input exist only in bounded, nonserialized memory. ANSI/OSC sequences are removed from display and URL discovery. HTTP(S) URL validation rejects active/local-file schemes and embedded user-info. Jobs have an owned ten-minute deadline, cancellation and process reap; state/result generations reject late output. A zero exit never establishes authentication success or credential clearing: the service rechecks account/server status. Uncertain/canceled results clear the affected prior verified status and refresh safely. A provider credential-store failure remains actionable and requires a fresh explicit retry; mutations are not retried automatically.

MCP sign-out requires authoritative signed-out/needs-auth status. Claude CLI connected status does not independently report its auth method; a successful, verified OAuth attempt can retain capability for the exact current context in memory, without reading credential stores. Restart or changed configuration discards that proof. Configurations that cannot be safely fingerprinted cannot grant mutation authority.

`provider_connections_smoke PROVIDER CWD status|servers` exercises production discovery without changing credentials. Its `fixture-login`, `fixture-cancel` and `fixture-clear SERVER` modes require `GROVE_CONNECTIONS_ISOLATED_FIXTURE`, isolated provider homes/configurations and a localhost OAuth fixture; they refuse non-loopback authorization URLs and never print auth URLs, codes or raw interaction output. These modes are verification tooling, not account-login automation.

## HTML publication tools

Codex and Claude register a separate authenticated process-local `grove_visuals`
MCP endpoint alongside metadata-only `grove_activity`. Visual calls bind to a
uniquely matching observed root tool event, stable request ID and active turn;
the parent can publish a delegated document with a `handoff` containing the observed child ID (or unique Codex task path), task, and SHA-256 of the original HTML bytes. The parent supplies the document inline or through its own authorized path and vouches for the child's attribution. The service checks the ID and digest; identical handoffs in the session resolve to the original publication. Direct unattributed child calls are unsupported. Existing user MCP registrations survive.
The endpoint checks effective host-read permission itself; tool approval does not
grant path access. With effective host reads, a conversation may also reuse its own
unchanged browser exports during this process. Grove remembers the most recent
256 exports by canonical path and digest. It never registers the temporary directory.
Preview requests queue for up to 40 seconds before a separate 20-second capture budget.
Backend failures return `status: "preview unavailable"` without an image. Invalid
input and cancellation still fail the call. Turn changes cancel pending captures, shutdown cancels endpoint
work, and atomic commit precedes tool success. Saved publication references live
in shared session state and reconcile against private durable bundles on reload.

Automatic transcript captures run separately after publication. A bounded worker
uses the foreground capture service or a sandboxed system Chromium browser.
On Linux the headless worker requires unshare with user and network namespaces.
A missing backend leaves the document available with a screenshot retry action.
Opening older transcripts requests missing images from the verified bundle.
The private .shot file binds both image sizes to the immutable reference.
A remote reader must have access to that session and document.

`cargo run -p grove-core --example visuals_smoke -- codex|claude EMPTY_CWD`
requires disposable `GROVE_CONFIG_DIR` and authenticated provider CLIs. It exercises
real publication without an explicit preview request. It waits for an automatic
screenshot before reading and decoding both image sizes. It answers
no approval requests. Run native capture/UI checks separately.

## Account allowance

`account_usage` normalizes provider-reported quota windows separately from context
occupancy. Codex reads `account/read` and `account/rateLimits/read` through the
bounded connection-discovery transport without creating a thread. Per-limit maps
supersede the compatibility snapshot. Claude checks sign-in with `auth status` and
requests structured plan limits from the CLI using `get_usage` with
`skip_behaviors`. The check sends no model prompt and does not scan local
transcripts for usage statistics. When the CLI supplies no measurement, eligible
`rate_limit_event` notifications from a matching live conversation can supply
allowance. Missing utilization remains unknown.

Reads hold the credential-use lease and reject configuration changes during the
query. Native usage state is transient and per-source: no quota disk cache,
credential-file reads, inferred prompt counts, automatic retries or provider
switches. A percentage never becomes a rejection without provider status.
`provider_connections_smoke PROVIDER EMPTY_CWD usage` exercises the production
read-only service and prints sanitized account state and reported quota windows.

## Messages queued during manual compaction

An explicit message queued during Codex manual compaction is eligible to run after
that same turn completes successfully, including when an earlier interruption left
an empty queue paused. Authorization belongs to the live compaction request and
its observed turn; it is never restored from disk. The compact request-pending
interval also blocks queue dispatch, even before the turn-start notification.
Item completion alone does not release inputs, and a pending compact acknowledgment
continues to block the existing dispatcher.

Older held inputs, uncertain delivery, queue-head editing, and in-flight inputs
retain their existing recovery and FIFO rules. Stop, failure, rejection, reconnect,
and conversation reset revoke compaction authorization. A stale or duplicate turn
completion cannot resume another operation. Claude uses its native compact command
and authoritative idle boundary; its compact protocol fixture checks queued delivery
without changing its production adapter.

`compaction_queue_smoke codex|claude EMPTY_CWD` requires an absolute disposable
`GROVE_CONFIG_DIR` and an empty disposable working directory. It uses the installed
CLI authentication and performs clean-history and interrupted-history checks. Each
check queues during observed compaction and requires one input echo plus a matching
response after automatic dispatch. It does not answer provider interactions or edit
repository files. Fixture, native UI, and live provider evidence remain separate.
