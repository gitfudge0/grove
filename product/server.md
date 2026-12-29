# Running Grove as a server

The installed `grove` executable includes the desktop, server and browser assets.
Launching the desktop starts `grove server serve` in a separate process for the
current Grove configuration, or attaches to the existing one. Closing all
windows leaves that process running, including ongoing provider and terminal
work. A second launch reconnects. Select **This computer** in Home for the
local server. Other paired computers continue to use the native encrypted
transport.

## Local administration

Run as the same OS user and with the same `GROVE_CONFIG_DIR` as the GUI.
The default configuration is the user's normal Grove installation. To test
separately, choose a new private directory before starting either process.

```sh
grove server serve
```

The command runs in the foreground. From a separate shell use

```sh
grove server status
grove server add /absolute/path/to/a/git/checkout
grove server list
```

The local socket requires the installation key. Protect the configuration
directory and its backups. The server holds an exclusive configuration lock.
A stale socket can be replaced only after obtaining that lock.

Local desktop windows select their own workspace on authenticated requests.
The saved preference supplies the default for the next launch and for
unscoped commands such as `grove server list`. A desktop can display session
cards for another workspace immediately. Transcripts, checkout data and
action permissions come from the selected workspace. Paired computers and
browser clients remain limited to their grants.

The local session socket can stay idle between requests, including across
sleep. Handshakes, partially received records and requests still have time
limits. If a managed server crashes, an attached desktop can start a local
replacement after confirming that the matching build and generation released
the lock without an orderly shutdown. A busy server, an explicit stop and a
separately managed server are left alone. Recovery leaves sharing and web
access off. Check the conversation before retrying interrupted work.

### Desktop updates

**Update and restart Grove** installs the new application and relaunches the
desktop. If you have unsent input when installation finishes, Grove leaves
the window open and offers Restart Grove in Settings → About. Each launch
checks the local build, including rebuilds with the same package version.

Grove replaces an idle desktop-managed server automatically. If agents,
terminals, other clients or jobs are active, choose **Later** to keep working
or **Restart and update** to interrupt them and finish the update. Later
keeps the update pending. Reopen Grove or use Settings → About to try again.
A confirmation applies only to the server instance that prompted it.
Worktree removal must finish before replacement.

Grove restores the workspace, sharing mode and web listener on the new
build. Open clients automatically retry and reconnect to the same saved conversation
when its identity, workspace and checkout match. Unconfirmed actions are never
resent. A stopped shell or interrupted provider turn cannot be resumed by
reconnecting. Older builds may require a fresh sign-in, prompt even
for unused listeners and require turning off custom web access before
updating. Separately started servers and paired computers remain under
their owners' control. Incompatible session protocols require a matching
server before the workspace can open.

For manual shutdown, `grove server stop` ends ordinary PTYs and
stops provider processes. Restart loads persisted provider conversations with
new runtime IDs. It cannot guarantee continuation of an interrupted turn or
shell. Never repeat an uncertain action without checking the session first.

The host captures its launch environment at startup. On Unix, use
`grove server refresh-environment` or the desktop shell environment refresh
control to reload login shell exports for future launches. Existing processes
keep their original environment. Only the local authenticated administrator
can request a refresh.

**No project** starts Codex or Claude in the host account’s home directory.
It works without registered projects. Changing the Home destination preserves
the draft. The server chooses the directory and keeps these conversations
and their history within the granting workspace. Checkout tools, file
suggestions and terminal launches require a registered project.

With Full access in a browser or on a paired desktop, **Add project** registers
an existing Git checkout on the selected host. Enter its absolute host path
and an optional name. The host shares that repository and its worktrees with
the granted workspace. A repository already registered in any workspace
cannot be added again. Hosts without registration support omit the action.
Local project setup still supports cloning.

With Full access, select **Across worktrees** in the desktop or browser project menu
to include several checkouts in a Codex or Claude session. **Continue**
applies the selection to the draft. The first selected worktree is the
starting directory. The host checks every worktree against the approved
workspace when the prompt is sent. Selecting a single project or **No project**
clears the selection.

The server owns checkout terminals, scripts and multi-root sessions. Close
sessions using a worktree, including sessions using it as a secondary root,
before removing it. Desktop removals run the configured teardown on the host
and recheck the reviewed checkout before removal. Closing the client leaves
the teardown running. Inspect the worktree list on reconnect before retrying.

For a service manager run the foreground command as the project owner with the
expected PATH, provider environment, home and configuration directory. Keep
the same working credentials available after logout. A login session manager
may terminate user processes on logout. No background service is installed
automatically. For a development host without the desktop shared libraries,
`cargo build -p grove-server` builds the optional backend-only target. Its
commands omit the initial `server` argument. Only the normal `grove` binary
is required by desktop users.

## Browser access

Web access starts disabled. On the desktop, choose **Settings → Web access →
Open in browser**. This starts the local listener at `127.0.0.1:47221` if needed
and opens a one-use sign-in link in your default browser. The link expires in
30 seconds and grants full access to the active workspace for up to eight hours.
Use a trusted browser profile. **Copy** copies only the address. Turn access
**Off** to disconnect all browsers or **Revoke** to disconnect one.

For a phone, configure trusted network HTTPS as described below. Select
**Show QR code** and scan it within five minutes. Check the number on both
screens, select a permission level and approve the request within 90 seconds.
Creating a new QR code or manual pairing code replaces the previous invitation.
Pairing from the sign-in page replaces existing grants. Use **Connect workspace**
to retain other approved connections. On a network
listener **Open in browser** opens the address without an automatic grant.

For command-line setup on a running host, use

```sh
grove server web-start --web 127.0.0.1:47221
grove server web-url
grove server web-code
```

Use the exact address printed by the host. Enter the short-lived six-digit
code, run `grove server web-status`, and compare the pending number on both
screens. Approve only the request you initiated. Replace NUMBER with the
matching digits in `grove server web-approve NUMBER view`. The final argument
chooses one workspace grant. View reads permitted conversations and
publications. Agents can direct providers including file edits and command
execution. Full adds direct terminal, file and Git operations as the host
user. These levels use the arguments `view`, `agents` and `full`.

Use `grove server web-deny` to discard a request or
`grove server web-revoke BROWSER_ID` with an ID from web-status to end one
session. Browser grants expire after eight hours. Managed updates between
supporting builds transfer only active grant verifiers through private local
IPC and a child pipe, retaining the original expiry and workspace. Manual
server restarts, crashes and disabling web access require signing in again.
`grove server web-stop` ends browser access independently of native sharing.
Revocation does not undo started work. Browser drafts live in tab-scoped
session storage. The tab retains up to 2 MiB of encoded draft images across
reloads when storage is available. Other local files stay in memory and must
be selected again after reload. The composer flags missing attachments.
Disconnect the browser explicitly on a shared device.

For scripted use, `grove server web-open` prints a single-use full-access
link only for a direct loopback HTTP listener. `grove server web-invite`
prints a pairing link for a network HTTPS listener. Keep both links private.
Use `grove server web-stop` before changing the listener.

For network access supply an existing trusted PEM certificate and matching
private key. The origin must exactly match the URL used by clients.
For example, with a private DNS name and private interface

```sh
grove server web-start --web 192.168.1.25:47221 --origin https://grove.example.org:47221 --cert /path/fullchain.pem --key /path/key.pem
```

No router, DNS or firewall settings are changed. Restrict access to trusted
networks. Native relay routes carry the existing Noise protocol and cannot be
used as browser URLs. A local SSH tunnel can forward the loopback address.
Use a dedicated origin, without unrelated services on the same hostname.

### Switching browser workspaces

Select the workspace name in the sidebar, then **Connect workspace**. On the
host, select the other workspace before generating its pairing code. Confirm
the number and access level separately for each connection. The switcher
searches sessions across approved connections. Enter or Tab previews a workspace. Enter opens a selected session and
Control or Command Enter opens its workspace directly. Each tab remembers its selection and keeps text
drafts separate by connection. Disconnect browser signs out all connections
on this origin. The host can revoke each connection individually.

### Using the right pane

Use the panel button in the header to reopen the last view, such as
**Show Session** or **Show Changes**. On a wide screen, drag the divider
or focus it and use the arrow keys. Double-click the divider or press
Enter to restore its usual width. On a phone the pane fills the screen.
**Back** returns from Files or Side chat to the previous page, then to
the conversation.

- **Session** shows tasks, agents and context with Agents or Full access.
  Select an active or completed task to jump to where it started. Hover over an
  agent above **Context** to see its activity and available child transcript.
  Click, tap or press Enter or Space on the row to keep the read-only preview
  open. Escape closes it.
- **Artifacts** lists publications in this session, including earlier
  versions. Use **Artifacts** in the sidebar to browse other sessions in
  the workspace. A plan approval receipt opens the exact approved revision
  when it is still available. Sending answers or feedback requests a
  revision. Approval is a separate action.
- **Changes** and **Files** require Full access and a selected checkout.
  Inspect staged and unstaged changes in Changes. Use Files for read-only
  previews of text up to 2 MiB and supported image thumbnails. Expanded
  directories refresh while the page is active.
- **Side chat** with Agents or Full access uses a separate conversation for
  supported Codex and Claude sessions. In a session spanning worktrees,
  select a worktree before asking. Switching worktrees keeps each Side chat
  draft separate while the page is open and leaves the main draft intact.

### Answering and replying

With Agents or Full access, questions and approval requests appear above
the composer. For multi-question requests, review your answers together
before sending them. To respond to specific passages, select text and
choose **Reply**. Add a note to each selection or leave it quoted, then
send the passages together with an optional message. Use **Passage details**
to read the full selections later.

### Browsing closed conversations

With Agents or Full access, select **History** to search closed Codex and
Claude conversations in the approved workspace. Selecting a result displays
the saved messages without contacting a provider or replacing the live
draft. **Reopen** returns a supported record to the active sessions list.
Archived project records are read-only. Choose **Session actions → Current
transcript** to page through the active conversation.

## Native remote access

Enable sharing explicitly in Computers or use `grove server share` followed by
`grove server pair`. Check `grove server pending`, then
`grove server approve NUMBER view` or `grove server deny`. Use
`grove server revoke KEY` to revoke a saved peer. `grove server ssh-only`
limits the native listener to loopback. `grove server unshare` stops native
sharing. These choices belong to the server lifetime, independent of the
desktop window. Use `--share` or `--ssh-only` on the foreground command only
when deliberate sharing on startup is desired.

For isolated testing, `grove server serve --ssh-only --ssh-port 0` chooses
an available loopback port. Read `native_port` from `grove server status`
and use the explicit address for a direct client or a manual SSH tunnel.
Built-in SSH routes and discovery use the standard port.

## Verification

Build the unified executable with `cargo build -p grove`. A browser or
desktop QA run uses a disposable project, host configuration and client
profile. Allow the script to stop its own server before removing the
temporary directory.

```sh
cargo test -p grove-server -p grove-runtime
GROVE_QA_EXECUTABLE="$PWD/target/debug/grove" cargo test -p grove-server --bin grove-server unified_native_reconnect -- --ignored
GROVE_QA_EXECUTABLE="$PWD/target/debug/grove" cargo test -p grove-server --bin grove-server local_desktop_survives_idle_and_workspace_changes -- --ignored
node scripts/test-grove-web.mjs
python3 scripts/test-grove-desktop.py target/debug/grove --web
scripts/test-headless-network.sh target/debug/grove
python3 scripts/test-headless-snapshots.py target/debug/grove
```

The Linux snapshot check launches the executable with an isolated home,
a temporary Git project and a scripted Codex protocol fixture. It verifies
local review and description captures after the requesting process exits
and checks that a checkout edit and explicit restart preserve both documents.
It uses no provider account or external publication.

Run the network check as an ordinary Linux user with unprivileged user and
network namespaces, iproute2, OpenSSH client and server, OpenSSL 3, Python,
Node and Chromium available. It runs a private relay and a forwarding-only
SSH fixture. Temporary keys and all permissions are scoped to the disposable
test setup. The direct, SSH and HTTPS tests use the unified executable.
The relay case runs the headless service in the Rust test binary so only
the fixture can override the trusted relay endpoint and CA.

Browser QA needs Chromium and Node 22 or later. The Linux GUI check needs
Xvfb, libXtst, xprop and ImageMagick. The `--web` option connects Chromium
to the same running shell between closing and reopening the desktop.
Omit it for desktop-only checks. Set `GROVE_CAPTURE_DIR` to a private
temporary directory to retain screenshots. Browser testing uses a temporary
home unless explicitly run with `GROVE_LIVE_PROVIDER=Codex` or
`GROVE_LIVE_PROVIDER=Claude`. Live tests use an existing provider account
and send small prompts that can consume quota. Run them only with
account-owner approval. Set `GROVE_TEST_QUESTION=1` for a structured choice
on the first prompt. Set `GROVE_TEST_DENIAL=1` for a command approval on the
second prompt. The script will only decline it and may send a separate follow-up if the denial stops the turn. Both depend on the provider
offering the requested interaction. The default offline browser check pairs
with a disposable host to exercise grants, project registration, checkout
changes and file previews. It intercepts Codex and Claude fixture traffic
locally for desktop and phone layout, questions, approvals, selection
replies, plan receipts, agent activity and Side chat. These fixtures do
not contact either provider.
