# Remote machines decision log

The approved scope covers two ways to reach a running Grove desktop and full development control. This log distinguishes design choices from verified behavior. See [verification](verification.md) for outstanding checks.

| Decision | Choice and consequence |
|---|---|
| D001 | Direct, SSH and managed relay connections share one Noise application protocol. Relay registration authenticates a device-derived signing key. No account is required. |
| D002 | Enter through Home, Settings or the workspace picker. Identify the computer directly on each remote session and keep the active destination visible. A separate window remains optional. |
| D003 | Grant viewing, agent control and development access explicitly. An interactive shell is effectively access as the host OS user, including resources outside a checkout. Only pair devices you trust with that authority. |
| D004 | Pin a public key per installation. Addresses are routes and can change. Matching names or addresses cannot establish identity. |
| D005 | Keep providers, PTYs and repositories on the host. Retrying an unacknowledged mutation risks repeating a side effect. Refresh state before making a new choice. |
| D006 | Attach to the live runtime. Launching a second process to own the same sessions could interrupt work. Closing Grove ends hosting. |
| D007 | Noise IK authenticates both static device keys with the host public key pinned from the invitation. The host issues a bearer invitation for the selected workspace and access level. Only transfer it privately. One invitation can be outstanding, expires after five minutes and is consumed on first successful registration. |
| D008 | Sharing is opt-in each time Grove starts. SSH mode listens on loopback, so a paired local client can also reach it. Direct mode binds IPv4 port 47219 on all interfaces. Use a trusted private network. No automatic router or firewall changes. |
| D009 | One remote connection holds control after an action. The lease expires five seconds after the last control action. Other viewers continue observing. The host retains local control and can revoke a peer. No already-started process is undone by revocation. |
| D010 | Use ordered request and response records with bounded encrypted frames. Poll recent state every 750 ms when idle. This simplifies recovery but adds latency and bandwidth relative to incremental subscriptions. Terminal output is a text screen snapshot, so graphical terminal applications have reduced fidelity. |
| D011 | Keep up to 512 operation receipts without command bodies. A lost reply triggers a receipt lookup on reconnect. Dispatch means Grove handed work to its owner. Provider acceptance, process exit and Git outcomes are separate. The log is best-effort and cannot guarantee exactly-once execution after a crash. |
| D012 | Keep controller drafts and positions in memory per window and machine generation. A host restart invalidates ephemeral session IDs. There is no automatic session migration or draft upload. |
| D013 | Git uses the host's registered checkout inventory and the selected checkout's status and diff fingerprint. Pull only fast-forwards. Removal refuses main, active, dirty and ignored-content worktrees and never uses force. Terminal users still have the full authority of their host account. |
| D014 | Reuse the host's native provider action channel. Show a bounded recent conversation, task summaries and single nonsecret questions. Complex or secret requests stay on the host. Keep multi-root sessions outside the shared view until each root can be independently authorized. |
| D015 | Choose the computer first in Home. Remember project, worktree, agent and model per device key. Recheck availability before launching. Never fall back to local execution. Transfer only explicit attachments for that destination over the authenticated connection. Stage files privately on the host for provider access. |
| D016 | Nearby discovery uses an IPv4 broadcast query on UDP 47220 for five minutes. Only a name and public key are advertised. Compare the six digits on both screens before granting access. The comparison binds fresh nonces and the encrypted handshake. |
| D017 | Open one monitoring connection per saved host at startup. Read-only polls do not hold the control lease. Use the standard session rows and status groups. Resolve remote sessions by computer, host generation and session ID. Show the laptop and computer name directly below status. |
| D018 | Launch creates a native session on the host. Clear an unchanged draft only after host confirmation of the matching submission or queue entry. For older hosts, match the first user message for text launches. A receipt for creating a session alone does not confirm the prompt ran. |
| D019 | Keep hosting opt-in while Grove runs. Away from home, use a managed relay invitation, an existing private network or SSH. Nearby discovery cannot bridge networks, wake a sleeping laptop or configure a router. |
| D020 | Use the normal Home composer after pairing. Keep computer, project and worktree below the prompt. Use the shared provider and model picker with the selected host’s catalog and supported settings. Follow the same session-opening preference and per-launch shortcut for local and connected computers. |
| D021 | A pairing link contains a private IPv4 endpoint and a public key. It skips discovery, never approval. It works while nearby sharing is visible, including a later visibility window if the address and key still match. No firewall rules change. |
| D022 | Resolve linked Git worktrees against the host inventory before filtering by shared workspace. A separately registered project root wins. Reject ambiguous inventory matches. |
| D023 | Keep the workspace sidebar during remote sessions, while excluding local session command handlers. Preserve follow-up text by device, host generation, session and checkout. Render the bounded host snapshot in the native conversation view. Keep controller drafts and side chats separate from the host’s own composer. |
| D024 | A version 1 invitation includes the host key, one-time token, up to twelve private IPv4 endpoints and an optional relay registration key. Only the build chooses the relay service. A saved connection prefers direct routes and checks them again while idle on a relay. |
| D025 | Sharing on a relay-enabled build registers an outbound TLS socket. No router changes are needed. The [managed relay](relay.md) can observe connection metadata and forwards end-to-end encrypted data. SSH-only sharing skips registration. |
| D026 | A pairing code lasts five minutes and accepts at most five proof attempts. The first digit is a public discovery hint. Peers prove the code with SPAKE2 and directional confirmation bound to the Noise session. The first verified request consumes the code. Only explicit approval on the host saves a grant. The relay indexes temporary identities for code lookup and learns no saved pairing keys from that lookup. |

## Connect two desktops

1. On the sharing computer, open **Settings → Computers → Share this computer**. Check the workspace and network scope, then choose **Show pairing code**. Keep Grove open.
2. On the other computer, choose **Connect to a computer**, enter the six digits and choose **Find computer**. Local discovery runs first. Internet fallback requires a configured relay on both computers.
3. On the sharing computer, approve only the request you initiated. **Full access** is selected initially and permits file changes, commands, scripts, terminals and Git as your OS user. Choose **Agents** for agent control including edits and commands, or **View only** to read shared sessions. Decline unexpected requests. Request a new code after expiration or cancellation.
4. The main window returns to Home with the paired computer selected. Check the **computer**, **project** and **worktree** under the prompt. Pick the agent and model inside the composer. Use the paperclip to add images, files or folders to a launch or follow-up. Check the destination before sending. Grove follows **After starting a session**. If you stay on Home, choose the session in the sidebar. Ctrl+Enter on Linux and Windows or Cmd+Enter on macOS opens the conversation for this launch.
5. With full access, open **Checkout** for Git actions or **Terminal** to start a terminal in this checkout. Select the original session in the sidebar to return to your follow-up. Use **Type in terminal** for direct keyboard input and Shift+Escape to release it. **Send line** adds a carriage return. Review checkout **Status** before making changes. After a lost connection, inspect the session before repeating a command.

### Remote artifacts

Open a shared Codex or Claude session and choose **Show right panel**. Under **Artifacts**, select a title to open the latest version on this computer, or expand the version count to choose an earlier revision. Both computers need a version of Grove that supports remote artifacts. Choose **Status** explicitly to inspect Git when the panel includes checkout tools.

View only, Agents and Full access can read published artifacts in shared sessions, including publications made before pairing. This also applies to existing grants. Published documents open in Grove’s offline viewer without browser export, plan submissions or review actions. Sharing a session can reveal content beyond the recent conversation.

Full access also includes supported linked deliverables. Text and images open in Grove. Linked HTML opens in the browser and documents such as PDFs use the associated application. Grove retrieves only the selected file over the authenticated connection, verifies its contents and keeps the private temporary copy until normal app exit. Save edits elsewhere to keep them. Individual transfers are limited to 64 MiB. Closing the panel cancels an unfinished open. If the connection drops, reconnect and select the item again.

### Remote attachments

Each message can carry up to 20 MiB of attachments and 256 file or folder entries. Folder traversal skips hidden children and symbolic links. Images go to the host provider. Files and folders are copied to a private directory under `received-files` in the host configuration and referenced by their host paths. Accepted files remain there for follow-ups. Remove them on the host when they are no longer needed.

Changing computers or checkouts requires removing and reattaching the files. If the connection drops, check the conversation before retrying an unconfirmed send. A queued message can be managed on the host.

### Other ways to share

Choose **Other ways to share** and **Use an invitation** on the respective computers. A private invitation grants the selected access to its first recipient without another prompt. It expires in five minutes. Replacing it invalidates the previous invitation. A direct invitation skips UDP discovery but still needs a working route.

For legacy nearby pairing choose **Show nearby** before showing a code, then select a nearby computer. Compare the numbers on both screens before allowing access. A copied pairing link skips discovery and still requires this comparison.

## Reach a home computer from work

Keep the host awake with Grove open and sharing enabled. Pair with an invitation before leaving so the controller saves the relay route. Nearby-only pairing saves a local address. Use a fresh invitation to add internet access to a previously paired device.

For an existing SSH setup, select **SSH only** before enabling sharing. Use a trusted alias with working batch key authentication. Choose **Advanced** on the connecting computer and enter an address such as `ssh:dev@studio` and the invitation code. Existing address-plus-code invitations remain supported. An additional saved route must authenticate the same device key.

**Disconnect** leaves the separate control view. Saved computers continue refreshing in Home. **Forget** removes a local destination. **Revoke** on the host removes access. **Stop sharing** disables all incoming connections until explicitly enabled again.

Device keys, grants, saved routes and the bounded activity log belong to Grove's private configuration directory. Keep it private and do not copy the machine key to another installation. On a shared or compromised system, revoke the device on each host.
