# Grove 1.3.2

## On-device dictation

- Dictate messages in the desktop and web composers. Grove asks before downloading the English speech model.
- Manage multilingual speech models and check for updates in dictation settings.

## Sessions and connected computers

- Use the keyboard to switch workspaces and sessions on desktop and web. The desktop switcher can also find and open sessions on paired computers.
- See which computer is running a session alongside its task progress. Reply previews stay in place as responses stream and history refreshes.
- Grove keeps the original Claude conversation when reconnecting after an interruption.

## Home and agent replies

- Preview saved images directly in agent replies on desktop and web.
- The sky above the Home composer follows local time, with swaying trees and an animated campfire.

# Grove 1.3.1

## Worktrees and Git

- Create a worktree from the Home picker without losing your draft. Before removing one, review its Git status and see which sessions use it.
- Stage changes, commit, and sync from the Changes pane in Home. Review individual hunks and keep your place when switching between large diffs.

## Plans and artifact comments

- Follow a plan through different scenarios and compare a revised plan with the answers you submitted.
- Review comments and overall notes together in the top-right sidebar of plans, reviews, change descriptions, and HTML reports. Send them directly to the conversation and keep your edits if delivery fails.

## Sessions and desktop fixes

- See the selected session’s remaining five-hour allowance in the sidebar. New Codex sessions started from Home use the effort level shown in the composer.
- Keep drafts during recovery and use Mark reviewed as sessions are restored. Review summaries stay inside the notice above the composer.
- Keep window controls visible on macOS and artifact input responsive on Linux when background workers are busy.

# Grove 1.3.0

## Connected computers

- Pair Grove desktops with a six-digit code and host approval. Find nearby computers on your local network or Tailscale, and reconnect to saved computers from Grove.
- Start agent sessions and terminals on a connected computer. Browse its worktrees, files, changes, and artifacts from the desktop app.
- Keep agents and terminals running on the Grove host when the desktop window closes. Open the same workspace in a browser after approving access from Grove.

## Workspaces and conversations

- Switch between workspaces horizontally and sessions vertically in the Activity switcher. Select worktrees across projects from the composer.
- Open tasks, changes, files, and session artifacts in the full-height side pane. See the project and worktree beneath the conversation title.
- Reply to multiple transcript selections in one message. Review grouped replies and plan answers, and answer longer questions in a panel that adapts to the available space.
- Keep the conversation visible when rotating a phone or resizing the browser. On macOS, collapsing the sidebar leaves the session title and Back button clear of the window controls.
- Scroll to reach Send in short desktop windows, including new Codex and Claude conversations.

## Artifact feedback

- Comment on selected text or areas of a published HTML artifact, review the comments together, and send feedback to the conversation that published it.
- Open the published revision from the conversation and track whether the provider accepted the feedback.
- Open a newly published review or change description from a connected computer without losing the link as the conversation updates.

# Grove 1.2.3

## Artifacts and plans

- Browse artifacts from conversations and workspaces, preview supported files in Grove, and open local transcript links in the file viewer.
- Publish conversation workflows as offline HTML artifacts and import native plans from the Claude session that created them.

## Questions and transcripts

- Step through pending questions one at a time, enter custom answers alongside preset choices, and edit individual answers before sending. The transcript summarizes what you submitted.
- Use more compact command output and approval controls, reference command output without replacing your draft, and preserve formatting when copying transcript selections.

## Projects and sessions

- Add projects from HTTPS or SSH Git repository URLs and browse sessions across workspaces from the switcher.
- Remember model defaults per Dashboard project and see restored session status in the sidebar before opening a chat.

## Security and maintenance

- Update dependencies to address reported security issues, refresh the native UI framework, and replace the unmaintained date library used for contribution dates and provider reset times.

# Grove 1.2.2

## Dashboard and sessions

- See clearer status groups, session insights, and review actions in Dashboard Activity, and get desktop notifications when sessions need attention.
- Open Dashboard launches in the transcript with modified Enter, see when sessions span worktrees, and fork from completed responses while a turn is active.
- Keep question actions visible above the composer.

## Settings and providers

- Manage projects and worktrees from Settings, with fewer screens for creating projects and sessions.
- Find provider sign-in and recovery options more easily. The model picker reuses loaded catalogs and hides unavailable providers.
- See Claude account usage in the provider panel and use claude.ai Artifact tools in Claude sessions.

## Desktop

- Drag macOS windows from a wider title-bar area and double-click the title bar to fill the window.
- Use more compact Checkout script controls.

# Grove 1.2.1

## Projects and sessions

- Manage projects and worktrees in Settings, with simpler editing, automatic project symbols, and compact icon selection.
- Choose where new sessions open and keep their order stable within activity groups.
- See provider usage in a footer hover panel and sign in to providers and MCP services from Grove.

## Plans, artifacts, and conversations

- Review native plans around visible behavior, with concise overviews, expandable implementation details, and reviewed responses.
- Open durable HTML artifacts with native previews and see their full titles in the conversation.
- Run agent shell snippets inline with output collapsed until needed.
- Use fuzzy matching for skill and command completion, reveal transcript files in the explorer, and keep short reply suggestions until sending.
- Improve question decisions, tool outcomes, pending-message ordering, and automatic queue delivery after manual compaction.

## Desktop and reliability

- Respect Linux desktop scaling and text size preferences, and use platform-specific window-edge controls.
- Install on macOS with a drag-to-Applications disk image.
- Improve startup reuse, Settings recovery, native plan link handling, and review-summary placement.

# Grove 1.2.0

Grove 1.2.0 is a major redesign of the app—from how you start work to how you follow agents, review changes, and move between projects. A new sidebar, live dashboard, and redesigned conversation workspace bring your coding workflow into one place.

## A new workspace

- Navigate projects, sessions, history, and terminals from one sidebar. Group sessions by activity or worktree, search past conversations, and collapse the sidebar when you need more room.
- Start conversations directly from the dashboard and follow active sessions in Activity. See what needs your attention, read completion summaries, and reply without losing your place.
- Browse files, inspect changes, manage branches and pull requests, and use a resizable worktree terminal alongside your conversation.

## A better place to talk to agents

- A redesigned composer brings context, model selection, effort, and conversation controls together, with favorite models and a subtle focus glow in Grove Light and Grove Dark.
- Quote selected text into a reply, rewind a message into the composer to edit it, or fork a conversation to explore another direction.
- Accept a suggested next reply with Tab, keep drafts while navigating, and press Escape twice to stop an active agent with visible confirmation.
- Follow long conversations with compact history and a transcript minimap. Keep side conversations attached to their sessions using your signed-in provider.

## Review and understand your changes

- Run **Describe changes** or **Review changes** on local edits or a pull request. Results live in dedicated conversations, stay available after restart, and show when their captured changes are out of date.
- Read saved descriptions and actionable review findings in native readers. Updating a pull request description remains an explicit action with an editable preview.
- Read plans inline, answer decisions in the existing composer, and approve a finalized revision for implementation.

## More context, less friction

- See provider-aware context usage for Codex and Claude, including Claude's reported context breakdown.
- Check account-wide GitHub contribution activity from Home.
- Use a native file explorer and theme-aware file viewer, open HTML documents in a browser, and expand Mermaid diagrams for a closer look.
- Newly installed skills become available without restarting Grove, and provider or MCP connection failures are easier to find in the conversation.

This release also refines typography, spacing, icons, keyboard focus, motion, and feedback throughout the app, with improvements to long-conversation rendering, recovery, and local build times.

# Grove 1.1.8

## Checkout and history

- Browse the current branch’s commit history, inspect commit details and changed files, and switch between split and unified diffs without leaving the conversation.
- Keep embedded HTML visible beneath project menus and block it while branch history is open.

## Agents and conversations

- Choose speed per conversation for Codex and Claude Code; the saved setting applies on the next turn.
- Check installed and available Codex, Claude Code, and OpenCode versions in Settings, update supported installations, or see instructions for externally managed installations.
- Preserve Claude subagent activity and lifecycle details in previews, and avoid showing restored tool entries as agents.
- Zoom and pan Mermaid diagrams in Codex and Claude conversations, with Fit and keyboard controls.

## Workspace polish

- Clarify sidebar hierarchy and keep worktree removal prompts from shifting the layout.
- Refine workspace switcher highlights, effort slider rendering, and commit history layout and interactions.
- Restore workspace icon alignment in fullscreen while preserving the switcher highlight.

# Grove 1.1.7

## Markdown composer

- Read formatted Markdown in the composer while keeping the original source editable and preserving source text when copying or sending.
- Continue bullets, numbered lists, task checkboxes, quotes and code indentation with Shift+Enter. Empty markers end the current structure, new task items start unchecked, and Enter keeps its send behavior.

## Plans and conversation recovery

- Improve native plan alignment, comment placement, pending-answer counts, and feedback and approval sending states.
- Show size details and recovery actions when HTML previews or native plans exceed their limits.
- Recover missing subagent activity from parent-session history.
- Stop observed Codex subagents and their identified background terminals when interrupting a conversation, and report work that could not be stopped.

## Workspace and scripts

- Simplify workspace header controls and improve spacing, sidebar alignment and background consistency. Find archived projects in Settings.
- Keep session status and conversation content visible in narrow layouts, and avoid blocking when a terminal closes.
- Keep native macOS window controls available at the top edge in fullscreen while removing redundant custom controls and their reserved space.
- Preview shell script runs inline in the workspace.
- Prevent embedded HTML from opening native file chooser dialogs on Windows.

# Grove 1.1.6

## Native plans

- Give Codex and Claude Code complete native plan schema guidance and an importable example to help agents produce valid plans.

# Grove 1.1.5

## Project workflows

- Manage setup and teardown commands alongside reusable shell commands and agent prompts in a simpler inline script editor.
- Run named scripts from the checkout panel, send prompts to the current matching chat, and run completed shell code blocks in checkout-owned terminals.
- Create worktrees with explicit names, branches and base revisions while preserving manual branch edits.
- Inspect pull request merge readiness and send failed CI context to the current conversation.

## Conversations and navigation

- Review native plans from the checkout sidebar with anchored previews, decision navigation and explicit approval to implement.
- Refine session cards, project navigation, subagent previews and shared status indicators.
- Preserve inline HTML when agent previews close and improve rendering performance for very long transcript messages.
- Add code-copy feedback, fix Unicode completion boundaries and support Pele diagrams.

## Access and installation

- Keep session permission choices reversible and apply acknowledged Claude access changes after restoring defaults.
- Reject corrupt macOS executables during installation and clean build artifacts after a successful install.

# Grove 1.1.3

## Checkout tools

- Expand change categories into subcategories and open filtered diffs for a category or subcategory.
- Recognize test fixtures, CI workflows, dependency files, deployment files, scripts, and assets more precisely. Add repository-specific mappings in `.grove/change-categories.json`.
- Create and open GitHub pull requests from the checkout card, with pull request status and actions close to your changes.
- Keep checkout Git operations scoped to the selected worktree.

## Conversations and controls

- Choose the agent model and reasoning effort directly in the composer, with effort controls that follow the supported choices.
- Refine project and session navigation, control styling, and inline message edit confirmation.
- Read native plan response lines separately and use clearer inline HTML report and browser link behavior.
- Reuse prepared transcript content across render frames to reduce repeated work in long conversations.

## Packaging and maintenance

- Improve macOS release image sizing and support recovering bundles from an existing release tag.
- Share consistent Grove workflow guidance with Codex and Claude Code sessions, backed by a canonical UI design contract and conformance checks.

# Grove 1.1.2

## Native plan review

- Review versioned agent plans directly in Codex and Claude Code conversations, with structured claims, supporting exhibits, and decisions.
- Keep plan revisions attached to the original assistant message, restore persisted plans, and send explicit review responses back to the agent.
- Open linked HTML exhibits on demand and keep code examples inert during plan interactions.

## Conversations and desktop controls

- See message timestamps and inline copy controls, with assistant prose grouped under one response footer.
- Use native macOS application menus for common app, session, and terminal actions.
- Fix overlapping buttons in the diff viewer header.

## Packaging and maintenance

- Restore Linux and macOS release packaging with corrected bundle metadata and a pinned packaging tool.
- Build only the intended macOS app and Linux Debian bundle, using the repository's pinned Rust toolchain.
- Include Windows compilation, CI lint, and TLS dependency fixes.

# Grove 1.1.1

## Native conversations

- Read agent reports inside the conversation. HTML reports marked for Grove adopt the app theme, size themselves to their content, and scroll with the conversation on macOS, Linux, and Windows. Codex and Claude Code learn the report format automatically.
- Copy code blocks and finished agent responses with a copy button.
- Start typing in Claude Code sessions while they connect, and queue messages and images without losing history.
- Get durable session titles generated from the conversation.

## Checkout tools

- See changes grouped by area in the checkout card, with added and removed counts aligned across the total and every group.

## Agent guidance

- Agents break long-running work into clearer, outcome-named tasks and keep their status current.

# Grove 1.1.0

Grove 1.1.0 brings native agent conversations, richer previews, editable messages, task tracking, and checkout tools together. This release summary covers all major changes introduced from 1.0.11 through 1.1.0, including 1.0.11 and 1.0.12.

## Native Codex and Claude Code conversations

- Work with Codex and Claude Code in native chat, with conversation history, model controls, attachments, tool activity, approvals, and session status inside Grove.
- Answer structured questions directly in the conversation, including choices, free text, numbers, secrets, and forms. Review confirmed answer receipts without losing your composer draft.
- Follow clearer file changes, searches, tool details, subagent activity, and work summaries. Expand work disclosures, see turn durations, and navigate long conversations with the minimap.
- Read syntax-highlighted code and rendered Mermaid diagrams, open Markdown artifact links, and interact with inline HTML previews on macOS, Linux, and Windows.

## Messages and control

- Queue messages while an agent works, then edit or remove them before they are sent. Enter queues a message; Cmd+Enter on macOS or Ctrl+Enter elsewhere steers the active turn.
- Steer both Codex and Claude Code natively, see steering messages immediately, and use the unified Send/Stop composer controls.
- Edit sent messages inline and resend with checkpoint-backed workspace recovery. Preserve unrelated composer text and images, with recovery state retained for reconnects.
- Keep your place while replies stream, select transcript text reliably, and use smoother composer scrolling, focus, image references, and document controls.

## Native task tracking and session navigation

- Follow Codex and Claude Code task lists above the composer, with progress, the current step, and expandable checklists. Jump from a task to the point where it began.
- Keep checklists across turns, with stable disclosure preferences during browsing, compaction, and composer collapse. Task updates appear as compact transcript entries.
- See task progress and clearer working or needs-you states in sidebar sessions and grid headers, with refined project and session navigation.

## Checkout tools

- Access the active session's checkout card at the upper right of the main content on wide layouts, or through the header disclosure on narrow layouts. Inspect changes, see outgoing commit status, open the checkout in Finder, and add or run project scripts.
- Generate commit messages and commit changes with lightweight background agents, with explicit progress, cancellation, and retry feedback.
- Push changes or publish a branch from the checkout card. Commit, push, and publish actions have distinct icons, with shimmer loading states and tighter card spacing.

## Settings, performance, and maintenance

- Find settings in compact tabs and use simpler composer hints.
- Reduce conversation rendering work and bound runtime caches to keep long sessions responsive.
- Ship smaller release binaries and update rustls dependencies to address security advisories.
- Remove the Grove CLI and agent delegation controls as native session workflows take their place.

# Grove 1.0.12

## Native conversations

- Show work durations in minutes, including a clear subminute label.
- Keep conversation minimap markers compact, vertically centered, and aligned for easier navigation.
- Answer inline question lists and review confirmed answer receipts in the conversation.
- Navigate native conversations more easily, with turn timing and rendered Mermaid diagrams.
- Inspect clearer tool details and work disclosures, with tighter activity spacing and a shimmer limited to the latest work entry.

## Messages and composer

- Press Enter to queue a message while an agent works, or Cmd+Enter to steer the active turn.

# Grove 1.0.11

## Native agent conversations

- Run Codex and Claude Code in native chat sessions, with conversation history, tool activity, approval prompts, model controls, attachments, and session status inside Grove.
- Answer structured questions directly in chat, including choices, free text, numbers, secrets, and forms. Keep your composer draft while answering a question.

## Messages and composer

- Queue messages while an agent works, then edit or remove them in the pending message tray before they are sent.
- Refine chat bubbles, composer scrolling, and keyboard focus. Preserve manual scroll position while responses stream.
- Fix transcript text selection and Markdown artifact links in native conversations.

## Session navigation

- Refresh session and project navigation, including clearer native agent activity and question states.
- Keep the agent icon centered in the compact sidebar, with its working indicator at the lower-right corner.

# Grove 1.0.10

- Refresh stale worktree entries after a removal attempt finds the worktree is no longer listed by Git. Preserve sessions and unrelated folders when removal is rejected.

# Grove 1.0.9

## Terminal selection

- Restore ordinary drag selection in Claude Code and other terminal apps with mouse reporting enabled, while preserving clicks on app controls.
- Scroll terminal history while holding a selection near the top or bottom edge, including past the viewport, and extend the selected text for copying. Stop scrolling when the pointer leaves the edge or the drag ends.

# Grove 1.0.8

Changes since v1.0.2. The text-only launch carousel groups these into three highlights.

## Sessions and navigation

- Compact sidebar project and session navigation, hover project popups, collision-safe project initials, worktree grouping, tooltips, and inline launch controls.
- Clearer expanded project/worktree/session hierarchy, title-first session rows, activity icons, Git change counts, and working status.
- Sidebar collapse shortcut (`cmd+b` / `ctrl+b`); preserve list/grid view when switching workspaces.
- Restore terminal focus after closing a session; closing the last terminal no longer respawns it.
- Fix clipped launch controls and premature truncation in sidebar labels, grid headers, and command palette labels.
- More compact session lists, thin grid dividers, aligned popup separators, centered empty states, Geist UI text, and a lighter frosted macOS sidebar.

## Launching and shell environments

- Launch cross-project sessions with selected worktrees and shared context. Show their worktrees in navigation.
- Launch Terminal, Claude Code, Codex, or OpenCode from expanded worktree rows and compact project popups.
- Refresh shell environments periodically or on demand so new sessions pick up PATH changes.
- Allow spaces in worktree names.

## Updates and packaging

- Check the latest available release again before installing an update.
- Preserve a pending restart across update checks and offer an explicit restart action.
- Reduce release binaries and installer sizes across platforms.
- Refresh local macOS signing identity.

## Release preparation

- Bump Grove to 1.0.8 and enable its once-per-version text-only launch highlights. Retain the original 1.0.2 manifest entry and media for debug previews.
- Refresh release workflows and validation for complete runtime script output.
