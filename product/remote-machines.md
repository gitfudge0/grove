# Remote machines decision log

The approved scope covers two ways to reach a running Grove server and full development control. This log distinguishes design choices from verified behavior. See [verification](verification.md) for outstanding checks.

| Decision | Choice and consequence |
|---|---|
| D001 | Direct, SSH and managed relay connections share one Noise application protocol. Relay registration authenticates a device-derived signing key. No account is required. |
| D002 | Enter through Home, Settings or the workspace picker. Identify the computer directly on each remote session and keep the active destination visible. A separate window remains optional. |
| D003 | Grant viewing, agent control and development access explicitly. An interactive shell is effectively access as the host OS user, including resources outside a checkout. Only pair devices you trust with that authority. |
| D004 | Pin a public key per installation. Addresses are routes and can change. Matching names or addresses cannot establish identity. |
| D005 | Keep providers, PTYs and repositories on the host. Retrying an unacknowledged mutation risks repeating a side effect. Refresh state before making a new choice. |
| D006 | Attach to the live runtime. Launching a second process to own the same sessions could interrupt work. Closing the GUI detaches a client. Explicit server shutdown ends hosting. |
| D007 | Noise IK authenticates both static device keys with the host public key pinned from the invitation. The host issues a bearer invitation for the selected workspace and access level. Only transfer it privately. One invitation can be outstanding, expires after five minutes and is consumed on first successful registration. |
| D008 | Sharing is opt-in each time the Grove server starts. SSH mode listens on loopback, so a paired local client can also reach it. Direct mode binds IPv4 port 47219 on all interfaces. Use a trusted private network. No automatic router or firewall changes. |
| D009 | One remote connection holds control after an action. The lease expires five seconds after the last control action. Other viewers continue observing. The host retains local control and can revoke a peer. No already-started process is undone by revocation. |
| D010 | Exchange ordered, bounded encrypted frames. Poll every 750 ms when idle. Upgrade from a 160-item preview to incremental history in 512 KiB pages with a 128 MiB limit per update. Terminal frames carry cells, colors and cursor state. Scrollback loads separately. |
| D011 | Keep up to 512 operation receipts without command bodies. A lost reply triggers a receipt lookup on reconnect. Dispatch means Grove handed work to its owner. Provider acceptance, process exit and Git outcomes are separate. The log is best-effort and cannot guarantee exactly-once execution after a crash. |
| D012 | Keep unsent conversation and Side chat drafts on the controller under separate opaque device and session identities. Restore text and supported inline images. Reselect local files after a restart. A host restart invalidates ephemeral session IDs. |
| D013 | Git uses the host's registered checkout inventory and the selected checkout's status and diff fingerprint. Pull only fast-forwards. Removal refuses main, active, dirty and ignored-content worktrees and never uses force. Terminal users still have the full authority of their host account. |
| D014 | Use the host provider action channel. Require all roots to be shared. Send transcript text, inline images, tasks, work periods, subagent status and review state. Filter private reasoning and restrict detailed tool output to Full access. Agents can answer grouped nonsecret questions. Edited and persistent approvals and supported forms require Full access. Secret questions and URL challenges stay on the host. |
| D015 | Choose the computer first in Home. Remember project, worktree, agent and model per device key. Recheck availability before launching. Never fall back to local execution. Transfer only explicit attachments for that destination over the authenticated connection. Stage files privately on the host for provider access. |
| D016 | Nearby discovery uses IPv4 UDP 47220 and link-local DNS-SD over mDNS for five minutes. Only the name, public key and connection details are advertised. Code discovery also exposes the public first digit. Compare the six digits on both screens before granting access. The comparison binds fresh nonces and the encrypted handshake. |
| D017 | Open one monitoring connection per saved host at startup. Read-only polls do not hold the control lease. Use the standard session rows and status groups. Resolve remote sessions by computer, host generation and session ID. Lead the session header with the laptop and computer name before project and worktree. |
| D018 | Launch creates a native session on the host. Clear an unchanged draft only after host confirmation of the matching submission or queue entry. For older hosts, match the first user message for text launches. A receipt for creating a session alone does not confirm the prompt ran. |
| D019 | Keep hosting opt-in while the server runs. Away from home, use a managed relay invitation, an existing private network or SSH. Nearby discovery cannot bridge networks, wake a sleeping laptop or configure a router. |
| D020 | Use the normal Home composer after pairing. Keep computer, project and worktree below the prompt. Use the shared provider and model picker with the selected host’s catalog and supported settings. Follow the same session-opening preference and per-launch shortcut for local and connected computers. |
| D021 | A pairing link contains a private IPv4 endpoint and a public key. It skips discovery, never approval. It works while nearby sharing is visible, including a later visibility window if the address and key still match. No firewall rules change. |
| D022 | Resolve linked Git worktrees against the host inventory before filtering by shared workspace. A separately registered project root wins. Reject ambiguous inventory matches. |
| D023 | Keep the workspace sidebar and native conversation controls. Route /context, /rename [title], /reconnect, /compact, /clear and /queue to the selected host. An empty /rename regenerates the title. With Full access, /review and /describe-changes use dedicated host sessions. Side chat history is private to the connecting peer and loads in pages. |
| D024 | A version 1 invitation includes the host key, one-time token, up to twelve private IPv4 endpoints and an optional relay registration key. Only the build chooses the relay service. A saved connection starts with direct routes, remembers the last stable route during monitoring and probes direct routes while idle on a relay. |
| D025 | Sharing on a relay-enabled build registers an outbound TLS socket. No router changes are needed. The [managed relay](relay.md) can observe connection metadata and forwards end-to-end encrypted data. SSH-only sharing skips registration. |
| D026 | A pairing code lasts five minutes and accepts at most five proof attempts. The first digit is a public discovery hint. Peers prove the code with SPAKE2 and directional confirmation bound to the Noise session. The first verified request consumes the code. Only explicit approval on the host saves a grant. The relay indexes temporary identities for code lookup and learns no saved pairing keys from that lookup. |
| D027 | Home and Computers wake the same per-computer monitor. A transport change fences commands by generation. Only the request actually transmitted can require receipt reconciliation. Report unsent queued work locally. An authenticated denial ends monitoring until the user pairs again. |
| D028 | Give idle state exchanges a four-second total budget across partial reads and writes. Allow 30 seconds per ordinary exchange, with separate pairing and transfer handling. After five seconds of healthy snapshots, reset the randomized exponential retry delay. Interface changes and prolonged timer gaps interrupt backoff. |
| D029 | Stagger up to two saved route attempts per monitor with a shared limit of twelve dial workers. Start the relay as the second candidate when available. Cancel losing sockets and retain the pinned device identity. Single-use invitations stay sequential. |
| D030 | During saved connection attempts, fresh address hints, manual retries and network changes interrupt silent handshakes. Prefer fresh hints, then healthy saved addresses. Lower the priority of failed addresses for 30 seconds within the monitor. Keep invitation redemption sequential. |

## Connect two desktops

1. On the sharing computer, open **Settings → Computers → Share this computer**. Check the workspace and network scope, then choose **Show pairing code**. Keep the Grove server running.
2. On the other computer, choose **Connect to a computer**, then type or paste the six digits. Lookup starts automatically. Use **Find computer** to retry. Local discovery runs first. For Tailscale, run an updated Grove with the Tailscale CLI available on both computers. Code and nearby discovery also contact up to 64 online devices owned by your Tailscale account over IPv4 (UDP 47220 for discovery, TCP 47219 for Grove). Copied links still use LAN or configured relay routes. Internet fallback requires a configured relay on both computers.
3. On the sharing computer, approve only the request you initiated. **Full access** is selected initially and permits file changes, commands, scripts, terminals and Git as your OS user. Choose **Agents** for agent control including edits and commands, or **View only** to read shared sessions. Decline unexpected requests. Request a new code after expiration or cancellation.
4. The main window returns to Home with the paired computer selected. Check the **computer**, **project** and **worktree** under the prompt. Pick the agent and model inside the composer. Use the paperclip to add images, files or folders to a launch or follow-up. Check the destination before sending. Grove follows **After starting a session**. If you stay on Home, choose the session in the sidebar. Ctrl+Enter on Linux and Windows or Cmd+Enter on macOS opens the conversation for this launch.
5. With full access, select the **Files** folder icon on Home or in a connected agent session to explore the selected worktree. Expand folders and select a file to read its source or preview an image. Back or Escape returns to your draft. Older hosts without paged reads retain the session path controls. Open **Checkout** for Git actions or **Terminal** to start a terminal in this checkout. Select the original session in the sidebar to return to your follow-up. Use **Type in terminal** for direct keyboard input and Shift+Escape to release it. **Send line** adds a carriage return. Review checkout **Status** before making changes. After a lost connection, inspect the session before repeating a command.

### Maintaining a saved computer

Open the computer menu in **Computers**. **Rename computer** sets a local name for this identity. Clear it to restore the name sent by the host. **Test connection** waits for a new authenticated status response on the current connection. **Reconnect now** wakes its existing monitor. **Search nearby** opens discovery so a computer advertising a new address can be found without forgetting it. A recovered connection still has to match its saved key. If access was removed, use **Pair again** and request approval on the host. Removing a saved computer and revoking a controller on the host each require confirmation.

### Finding a computer

Grove sends IPv4 discovery queries on active private interfaces and to up to 64 saved private IPv4 endpoints. It also browses mDNS (UDP 5353) on private IPv4 and link-local IPv6 interfaces. The host advertises only while Show nearby or a pairing code is active. Code discovery reveals the first digit as a public hint, never the remaining digits. Nearby searches repeat about every five seconds until you leave or connect. Search again keeps recent results. An address expires after 15 seconds without a reply.

Wi-Fi and Ethernet work without any VPN. On private networks such as WireGuard and ZeroTier, discovery depends on multicast, broadcast or a known reachable private address. Grove does not enumerate subnets. Tailscale is optional. Its peer list refreshes in the background while discovery is active. When network isolation prevents discovery, try an invitation, SSH or a configured relay.

A discovery reply is an address hint. Grove checks the computer's key when connecting and still requires pairing approval. Saved computers keep their existing routes. After the pinned host authenticates, Grove can remember a new private IPv4 address on port 47219 if the saved entry is unchanged and has fewer than 16 routes. Existing routes are preserved.

### Remote artifacts

Select an artifact at its original position in the transcript, or use the right panel to find the latest version and earlier revisions. Both computers need a compatible Grove build. Choose **Status** explicitly to inspect Git.

All three access levels can read published artifacts in shared sessions, including publications made before pairing. Published documents use the offline viewer. Agents and Full access can send plan responses and approve eligible current revisions. Full access can copy Markdown, give feedback and regenerate current reviews and descriptions. Updating a PR description requires a separate confirmation in an editable preview. Reopen the latest result if it changes.

Full access also includes supported linked deliverables. Text and images open in Grove. Linked HTML opens in the browser and documents such as PDFs use the associated application. Grove retrieves only the selected file over the authenticated connection, verifies its contents and keeps the private temporary copy until normal app exit. Save edits elsewhere to keep them. Individual transfers are limited to 64 MiB. Closing the panel cancels an unfinished open. If the connection drops, reconnect and select the item again.

### Remote attachments

Each message can carry up to 20 MiB of attachments and 256 file or folder entries. Folder traversal skips hidden children and symbolic links. Images go to the host provider. Files and folders are copied to a private directory under `received-files` in the host configuration and referenced by their host paths. Accepted files remain there for follow-ups. Remove them on the host when they are no longer needed.

Changing computers or checkouts requires removing and reattaching the files. If the connection drops, check the conversation before retrying an unconfirmed send. Edit, remove, steer or resume eligible messages queued by this peer. The host rechecks queue identity and contents before applying changes.

### Other ways to share

Choose **Other ways to share** and **Use an invitation** on the respective computers. A private invitation grants the selected access to its first recipient without another prompt. It expires in five minutes. Replacing it invalidates the previous invitation. A direct invitation skips UDP discovery but still needs a working route.

For legacy nearby pairing choose **Show nearby** before showing a code, then select a nearby computer. Compare the numbers on both screens before allowing access. A copied pairing link skips discovery and still requires this comparison.

## Reach a home computer from work

Keep the host awake with the Grove server running and sharing enabled. Pair with an invitation before leaving so the controller saves the relay route. Nearby-only pairing saves a local address. Use a fresh invitation to add internet access to a previously paired device.

For an existing SSH setup, select **SSH only** before enabling sharing. Use a trusted alias with working batch key authentication. Choose **Advanced** on the connecting computer and enter an address such as `ssh:dev@studio` and the invitation code. Existing address-plus-code invitations remain supported. An additional saved route must authenticate the same device key.

**Disconnect** leaves the separate control view. Saved computers continue refreshing in Home. **Forget** removes a local destination. **Revoke** on the host removes access. **Stop sharing** disables incoming native connections until explicitly enabled again.

Device keys, grants, saved routes and the bounded activity log belong to Grove's private configuration directory. Keep it private and do not copy the machine key to another installation. On a shared or compromised system, revoke the device on each host.
