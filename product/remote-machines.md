# Remote machines decision log

The approved scope covers two ways to reach a running Grove desktop and full development control. This log distinguishes design choices from verified behavior. See [verification](verification.md) for outstanding checks.

| Decision | Choice and consequence |
|---|---|
| D001 | SSH forwarding and direct encrypted pairing share one application protocol. A hosted relay would require an account service. |
| D002 | Enter through Home, Settings or the workspace picker. Group sessions by computer and keep the active destination visible. A separate window remains optional. |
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
| D015 | Choose the computer first in Home. Remember project, worktree, agent and model per device key. Recheck availability before launching. Never fall back to local execution or send local attachments. |
| D016 | Nearby discovery uses an IPv4 broadcast query on UDP 47220 for five minutes. Only a name and public key are advertised. Compare the six digits on both screens before granting access. The comparison binds fresh nonces and the encrypted handshake. |
| D017 | Open one monitoring connection per saved host at startup. Read-only polls do not hold the control lease. Sidebar groups and Home activity refer to live sessions by computer, host generation and session ID. |
| D018 | Launch creates a native session on the host. Clear the unchanged Home draft only after seeing the corresponding first user message. A receipt for creating a session alone does not confirm the prompt ran. |
| D019 | Keep hosting opt-in while Grove runs. Away from home, use an existing private network or SSH. Nearby discovery cannot bridge networks, wake a sleeping laptop or configure a router. |
| D020 | Use the normal Home composer after pairing. Keep computer, project and worktree below the prompt. Choose the provider and model inside it. Follow the same session-opening preference and per-launch shortcut for local and connected computers. |
| D021 | A pairing link contains a private IPv4 endpoint and a public key. It skips discovery, never approval. It works while nearby sharing is visible, including a later visibility window if the address and key still match. No firewall rules change. |
| D022 | Resolve linked Git worktrees against the host inventory before filtering by shared workspace. A separately registered project root wins. Reject ambiguous inventory matches. |
| D023 | Keep the workspace sidebar during remote sessions, while excluding local session command handlers. Preserve follow-up text by device, host generation, session and checkout. Remote output remains a bounded host snapshot. |

## Connect two desktops

1. On the computer that will do the work, select the workspace to share. Open **Settings → Computers → Share this computer**. Choose **Turn on nearby sharing** on a trusted network.
2. On the other computer, open **This computer** below the Home composer and choose **Connect or manage computers → Connect to a computer**. Select the computer you recognize. If the search comes up empty, choose **Copy pairing link** on the sharing computer. Paste the link into **Pairing link** here and select **Request access**. This bypasses Wi-Fi discovery when the computers can still reach one another directly. If visibility has expired, select **Make visible for five minutes** first. The pairing link uses the private IPv4 address for the default route. If a VPN chooses the wrong adapter, use the advanced invitation below.
3. Read the six digits on both screens. If they differ, decline. If they match, choose access on the sharing computer. **View only** allows reading shared session content. **Allow agents** permits sessions and commands that can change files. **Full access** adds terminals, scripts and Git. Only grant control to a trusted device. A workspace does not sandbox an agent or a shell.
4. The main window returns to Home with the paired computer selected. Check the **computer**, **project** and **worktree** under the prompt. Pick the agent and model inside the composer. Send a plain text prompt. Grove follows **After starting a session**. If you stay on Home, choose **Open session** or use the sidebar. Ctrl+Enter on Linux and Windows or Cmd+Enter on macOS opens the conversation for this launch.
5. With full access, open **Checkout** for Git actions or **Terminal** to start a terminal in this checkout. Select the original session in the sidebar to return to your follow-up. Use **Type in terminal** for direct keyboard input and Shift+Escape to release it. **Send line** adds a carriage return. Review checkout **Status** before making changes. After a lost connection, inspect the session before repeating a command.

## Reach a home computer from work

Keep the host awake with Grove open and sharing enabled. Check that a private network or SSH connection is available from work. Test it before leaving. Use **SSH only** for an existing SSH setup. SSH needs a trusted host and working key authentication in batch mode.

For initial pairing, copy a private, single-use invitation from the host's sharing page. Choose the appropriate access level. The invitation expires in five minutes and replaces any previous one. On the controller choose **Use an invitation or SSH**, enter a private address such as `studio.local:47219` or `ssh:dev@studio`, paste the invitation and connect. Keep the invitation private. For an already paired computer, use **Add a connection**, enter the additional address and save it for the existing computer. The new route must authenticate the same key.

**Disconnect** leaves the separate control view. Saved computers continue refreshing in Home. **Forget** removes a local destination. **Revoke** on the host removes access. **Stop sharing** disables all incoming connections until explicitly enabled again.

Device keys, grants, saved routes and the bounded activity log belong to Grove's private configuration directory. Keep it private and do not copy the machine key to another installation. On a shared or compromised system, revoke the device on each host.
