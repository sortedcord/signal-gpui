# Signal Desktop parity (Linux)

This is a working checklist, not a claim of full compatibility. The reference is the [Signal Messenger feature index](https://support.signal.org/hc/en-us/sections/360001602792-Signal-Messenger-Features), scoped to desktop, and the [signal-cli JSON-RPC API](https://github.com/AsamK/signal-cli/blob/master/man/signal-cli-jsonrpc.5.adoc).

| Area | Signal GPUI today | Remaining work |
| --- | --- | --- |
| Account and sync | QR linking, one local account, basic contact sync | History transfer, device management and unlinking, profile and privacy settings, contact requests and blocking |
| Direct and group chats | Direct text; list joined groups, send and receive group text, show sender names | Create/join/leave groups, invitations and links, member management, roles, settings and group avatars |
| Message actions | Incoming remote-delete events can remove stored text | Quote replies, reactions, edits and edit history, forwarding, outgoing delete-for-everyone and delete-for-me UI |
| Media | Text only | File/photo/video attachments, paste and drag-and-drop, attachment previews and saves, voice messages, stickers, GIFs and link previews |
| Delivery and attention | Session-local unread dots; sends show backend acknowledgment, not delivery | Delivered/read states, opt-in read receipts, typing indicators, desktop notifications, mentions, mute and unread sync |
| History and organization | Local unencrypted history for regular received and synced text, conversation-list search, pagination | Privacy-correct local history for locally sent messages, full-text search, pinned/archived chats, storage controls and delete-local actions |
| Privacy and trust | Signal transport delegated to signal-cli, trust on first use | Safety-number verification UI, key-change alerts, disappearing timers, view-once, screen lock, stronger local protection |
| Calls and stories | Not implemented | Direct/group voice and video calls, screen sharing, and stories; evaluate backend support before committing to a design |
| Desktop polish | Native Linux UI and customizable appearance | Shortcut coverage, keyboard navigation and accessibility, packaging and updates, performance measurement |

## Suggested implementation order

1. **First pass (implemented):** existing group conversations and sender attribution. The migration preserves existing direct history and makes group message keys sender-specific.
2. **Next, in parallel:** Lakshay is working on initial data sync (link-time history transfer, if supported) and image previews. The repo owner is working on general attachment receive, storage, saving, and sending. Image previews will use the shared attachment implementation.
3. **Then:** delivery/read status, edit/delete controls, group management, and richer navigation and notification preferences.
4. **Design separately:** disappearing and view-once content, durable outgoing history, and encrypted local storage. Calls and screen sharing need a backend feasibility pass.
