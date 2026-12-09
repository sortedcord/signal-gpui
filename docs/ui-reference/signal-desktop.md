# Official Signal Desktop visual reference

Research updated 2026-12-07. The best full-window reference here is a Signal-published Microsoft Store screenshot. The more implementation-specific references are upstream visual-test snapshots pinned to Signal Desktop **v8.37.0** (released 2026-12-03). These images provide visual guidance, not a guarantee of exact current UI behavior or pixel parity on Linux.

## Screenshots

### Full app window

[Open the full 3840 × 2160 Signal Desktop screenshot](screenshots/signal-desktop-store-full.png). It shows the app frame, navigation rail, chat list, active conversation, and composer.

### Version-pinned component snapshots

These are visual-test fixtures from the official v8.37.0 source tree, not full-window captures:

- [Chat list, light theme, all states](screenshots/signal-v8.37-chatlist-states-light.png)
- [Compact chat list/navigation, dark theme](screenshots/signal-v8.37-chatlist-compact-dark.png)
- [Message bubble examples, light theme](screenshots/signal-v8.37-messages-light.png)

### Official download-page promo images

These are older/undated and bottom-cropped; useful as supplementary styling references only:

- [macOS](screenshots/signal-desktop-mac.png)
- [Windows](screenshots/signal-desktop-windows.png)

## What to carry into this app

### App shell and adaptive widths

- The reference app uses an icon navigation rail, a separate conversation-list pane, and a conversation pane that fills the remaining space.
- In v8.37.0 source, the left pane's preferred width is clamped to **97–380 px**. Widths below **200 px** snap to the **97 px** compact state; full-width-required modes and expanded mode use at least **280 px**. Treat these as reference implementation values, not universal design rules.
- At widths too narrow to show the conversation list and conversation together, favor an intentional single-pane or compact-list transition rather than squeezing all three columns.
- The empty conversation state is designed rather than blank; any empty-state content in this client must remain honest about its actual functionality.

### Conversation list

- Keep search and unread filtering with the list.
- Rows show avatar, title and timestamp on the first line, then a one-line activity preview and state indicators below.
- Selection, unread count, mention state, and send/delivery error are distinct states. The visual snapshots are useful for keeping these indicators legible in both light and dark themes.
- Pinned chats and archive are separate structures in the reference. Folders are conditional; they should not be added to this client until implemented.

### Conversation and composer

- Use a conversation header for identity plus contextual actions, then a scrollable message timeline, then a bottom-anchored composer.
- Incoming and outgoing bubbles use neutral and saturated-blue fills respectively, with message timestamps visually secondary. Group sender attribution belongs with the incoming message.
- The upstream composer uses contextual controls instead of presenting every action at once: attachment affordance, microphone, and send are state-dependent.
- The full screenshot contains calls, audio, files, and other functions this client does not implement. Do not add those controls as decoration or imply feature parity.

## Repository mapping and implementation order

Current implementation is native GPUI, not Signal Desktop's web UI. Likely touchpoints:

- `src/ui/view.rs`: palette/theme near the top; app shell and navigation rail in `render`; conversation list in `sidebar`; conversation header/timeline/composer and bubbles in the chat render methods.
- `src/ui.rs`: view state, selected conversation, search, history, and compose/send behavior.
- `src/settings.rs`: dark/light theme, accent, and compact spacing preferences.

Suggested visual implementation sequence:

1. Rework proportions and layout hierarchy around the existing supported Chats/New/Settings flow; retain the native Linux GPUI architecture.
2. Add a deliberate compact/responsive left-pane behavior and test window resizing.
3. Refine selected/unread/error row states and message bubble spacing using synthetic data.
4. Tune the header and composer layout, but only surface actions backed by implemented behavior.
5. Compare light and dark themes, long histories/text, empty/loading/offline states, keyboard navigation, and accessibility.

Use synthetic fixtures only. Never capture or publish real conversations. Keep these images as internal design references; do not bundle screenshots, faces, or official branding in the application without checking applicable permissions.

## Sources

- Signal's Windows download page links the Microsoft Store listing and embeds the Windows promo screenshot: <https://signal.org/download/windows/>
- Signal's official Microsoft Store listing: <https://apps.microsoft.com/detail/xp89119p9f2pcq>
- Full-window Store screenshot asset: <https://images-eds-ssl.xboxlive.com/image?url=4rt9.lXDC4H_93laV1_eHHFT949fUipzkiFOBH3fAiZZUCdYojwUyX2aTonS1aIwMrx6NUIsHfUHSLzjGJFxxn756ABW9EbgTVkhBYCTzd1OjJQyej2dYLguc3O1QQKAcyCy.JOYo.imUcYMk6Vke4tb6QhGwu_EZY9TyErUrZs-&format=source>. The image endpoint reported a modification timestamp in October 2026, not the capture date or build.
- Signal Desktop v8.37.0 release: <https://github.com/signalapp/Signal-Desktop/releases/tag/v8.37.0>
- Pinned pane sizing implementation: <https://github.com/signalapp/Signal-Desktop/blob/v8.37.0/ts/util/leftPaneWidth.std.ts>
- Pinned navigation implementation: <https://github.com/signalapp/Signal-Desktop/blob/v8.37.0/ts/components/NavTabs.dom.tsx>
- Pinned chat-list visual snapshots: <https://github.com/signalapp/Signal-Desktop/tree/v8.37.0/ts/axo/chatList/__screenshots__>
- Pinned message visual snapshots: <https://github.com/signalapp/Signal-Desktop/tree/v8.37.0/ts/axo/message/__screenshots__>
- Official download page promo assets: <https://signal.org/download/> (`download-desktop-mac.png`, `download-desktop-windows.png`)
- Official Desktop repository: <https://github.com/signalapp/Signal-Desktop>

Research limitation: the app itself was not run. The full-window screenshot is a Store marketing image; component snapshots are version-pinned test output; neither establishes native Linux pixel parity. Check the upstream sources again before making detailed parity claims.
