# Remote machines decision log

The approved scope covers two ways to reach a running Grove desktop and full development control. This log distinguishes design choices from verified behavior. See [verification](verification.md) for outstanding checks.

| Decision | Choice and consequence |
|---|---|
| D001 | SSH forwarding and direct encrypted pairing share one application protocol. A hosted relay would require an account service. |
| D002 | Enter through the workspace picker, with an optional separate window. A combined session list could obscure which machine receives an action. |
| D003 | Grant viewing, agent control and development access explicitly. An interactive shell is effectively access as the host OS user, including resources outside a checkout. Only pair devices you trust with that authority. |
| D004 | Pin a public key per installation. Addresses are routes and can change. Matching names or addresses cannot establish identity. |
| D005 | Keep providers, PTYs and repositories on the host. Retrying an unacknowledged mutation risks repeating a side effect. Refresh state before making a new choice. |
| D006 | Attach to the live runtime. Launching a second process to own the same sessions could interrupt work. Closing Grove ends hosting. |
| D007 | Noise IK authenticates both static device keys with the host public key pinned from the invitation. The host issues a bearer invitation for the selected workspace and access level. Only transfer it privately. One invitation can be outstanding, expires after five minutes and is consumed on first successful registration. |
| D008 | Sharing is opt-in each time Grove starts. SSH mode listens on loopback, so a paired local client can also reach it. Direct mode binds IPv4 port 47219 on all interfaces. Use a trusted private network. No automatic router or firewall changes. |
| D009 | One remote connection holds control after an action. The lease expires five seconds after the last heartbeat. Other viewers continue observing. The host retains local control and can revoke a peer. No already-started process is undone by revocation. |
| D010 | Use ordered request and response records with bounded encrypted frames. Poll recent state every 750 ms when idle. This simplifies recovery but adds latency and bandwidth relative to incremental subscriptions. Terminal output is a text screen snapshot, so graphical terminal applications have reduced fidelity. |
| D011 | Keep up to 512 operation receipts without command bodies. A lost reply triggers a receipt lookup on reconnect. Dispatch means Grove handed work to its owner. Provider acceptance, process exit and Git outcomes are separate. The log is best-effort and cannot guarantee exactly-once execution after a crash. |
| D012 | Keep controller drafts and positions in memory per window and machine generation. A host restart invalidates ephemeral session IDs. There is no automatic session migration or draft upload. |
| D013 | Git uses the host's registered checkout inventory and the selected checkout's status and diff fingerprint. Pull only fast-forwards. Removal refuses main, active, dirty and ignored-content worktrees and never uses force. Terminal users still have the full authority of their host account. |
| D014 | Reuse the host's native provider action channel. Show a bounded recent conversation, task summaries and single nonsecret questions. Complex or secret requests stay on the host. Keep multi-root sessions outside the shared view until each root can be independently authorized. |

## Connect two desktops

1. On the host, choose the workspace to share. Open **Settings → Machines** and enable SSH, or enable SSH and direct connections.
2. Choose **View only**, **Control agents** or **Development** to copy a one-use invitation. Creating a new invitation replaces any unused one. The recipient receives that access until revoked. A workspace limits which Grove records are offered. It does not sandbox an agent or shell.
3. On the controller, open **Machines** in the workspace menu. To use a separate window, select **New window**. Enter an address such as `studio.local:47219` or `ssh:dev@studio`, paste the invitation and select **Connect**. SSH uses the system client in batch mode and requires an already trusted host and working key authentication.
4. Select a session or project. Use **Type in terminal** for direct keyboard input and Shift+Escape to release it. **Send line** sends the field and a carriage return. Use **Status** to review a checkout before making changes.
5. For another address on the same host, enter the address and select **Add route** on its saved row. A route must authenticate the saved key before Grove remembers it.
6. **Disconnect** ends this connection. **Forget** removes a local destination. On the host **Revoke** withdraws the device grant, and **Stop sharing** disables incoming connections until explicitly enabled again.

Device keys, grants, saved routes and the bounded activity log belong to Grove's private configuration directory. Keep it private and do not copy the machine key to another installation. On a shared or compromised system, revoke the device on each host.
