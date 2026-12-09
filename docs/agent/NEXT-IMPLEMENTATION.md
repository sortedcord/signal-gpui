# Next implementation plan: history transfer, media, and useful settings

Keep the Rust/GPUI frontend and the existing `signal-cli` subprocess boundary. This is a feature plan, not a request for visual parity. Verify behavior against the pinned backend; use the supplied official Signal screenshots as product references.

## Highest priority: Telegram-inspired image viewer

**Baseline (commit `16a605b`):** The opt-in image path and a native GPUI lightbox supported fit, click-to-zoom, pointer/keyboard pan, same-conversation navigation, loading/unavailable states, replayed handles, and deletion invalidation. That build used a **Show image** button and had no filmstrip. See [STATE.md](STATE.md) for the current implementation and verification.

### Goal and safety boundary

- Make eligible images **visible inline by default** when the opt-in image backend supplies a valid cache handle. Queue thumbnail decoding off the UI thread; show a loading placeholder while it is decoding and an unavailable placeholder when the handle/file is missing, corrupt, or unsupported. Clicking a loaded image opens the viewer; remove the separate “Show image” reveal action.
- “Visible by default” is a presentation behavior, not permission to download arbitrary attachments. Keep image receiving gated behind the compatible patched backend until its safety policy, cache limits, and cleanup are reproducible. Stock signal-cli mode continues to ignore attachments and must not imply that image bytes are available.
- Style the viewer as a compact Telegram-inspired gallery, not a promise of Telegram feature or protocol parity. The viewer does not modify received originals.

### Implementation steps

1. **Restore the supported test backend.** Reconstruct or recover the pinned signal-cli 0.14.10 image-only patch, Java wire probe, and synthetic cache fixture in a durable documented location. Verify launch compatibility and preserve the default-off selective image policy. Do not use the linked personal account for setup or acceptance.
2. **Adapt Sh Images v0.1.0 components.** Use [Sh Images v0.1.0](https://github.com/Shoking01/Sh_Images-Reborn/tree/v0.1.0), which pins GPUI 0.2.2 like this checkout, as source for the viewer interactions and [filmstrip](https://github.com/Shoking01/Sh_Images-Reborn/blob/v0.1.0/crates/sh-app/src/filmstrip.rs). Port focused state/math/rendering into sgi rather than adding its standalone application shell or a second UI toolkit. Retain the MIT copyright/license notice for copied or adapted source. Do not copy later Sh Images code that targets a newer GPUI without a separate compatibility review.
3. **Show inline thumbnails automatically.** Replace the single active thumbnail state with keyed, bounded thumbnail state and a background decode queue. Prioritize newly received/visible messages, bound both decoded memory and in-flight work, and evict safely. Restore eligible handles on valid replay without changing unread/deduplication behavior. Keep unavailable and loading states in the bubble, and preserve captions/message text.
4. **Upgrade the viewer canvas.** Add the Telegram-inspired composition: image-focused canvas, conversation/date context, image position, clear close and toolbar controls, and a conversation-scoped bottom filmstrip. Port Sh Images’ fit/actual-size/zoom-level model, zoom centered at pointer, drag-to-pan with clamped bounds, and reset-to-fit. Keep keyboard navigation, focus restoration, loading/error handling, texture-size limits, and safe delayed GPUI image-atlas retirement.
5. **Verify with synthetic data.** Cover direct, group, and linked-phone sync envelopes; automatic inline display; replay; multiple thumbnails and cache eviction; zoom/pan/filmstrip ordering; loading, unavailable, malformed and oversized images; deletion/account switch; and retention rules. Run native GPUI checks at 740×530 and wider sizes, keyboard/focus checks, locked Rust checks, and the interrupted-send regression. No real-account traffic is required.

**Exit gate:** On the opt-in synthetic backend, an eligible image appears in the conversation without a reveal click; clicking it opens the viewer; gallery navigation and bounded zoom/pan work; invalid, deleted, expiring, or view-once images never produce an ordinary preview; stock mode still does not download attachments. Document backend/cache limitations and native verification in `STATE.md`.

### Viewer toolbar actions

Add actions one at a time; don't show controls that don't work.

- **Close preview:** Already implemented.
- **Show in chat:** First candidate. Close the viewer and scroll to the exact message using its conversation and message cursor. Load older history if needed, and handle messages that have been deleted.
- **Save As:** Feasible for cached JPEG/PNG files once the shared attachment save path and Linux file picker are verified. Write the original validated bytes only to a user-chosen destination; don't use the received filename as a path.
- **Open in another app (TBA):** Depends on the shared save path, or a deliberate temporary-copy policy with safe permissions, cleanup, and a supported OS handoff.
- **Copy image (TBA):** The pinned GPUI Wayland clipboard writer offers text, not image MIME types to other apps. Establish and test an interoperable image clipboard path before adding this button.
- **Reply and React (TBA):** The pinned backend has quote and reaction support. Wire message targeting, send results, and the incoming state needed to display replies and reactions correctly.
- **Forward (TBA):** Depends on the shared attachment-send path, recipient selection, and single-attempt send handling.

## Work split

- **Lakshay:** initial data sync (link-time history transfer feasibility and import only if supported). The image preview/lightbox first pass is implemented; remaining viewer and automatic-thumbnail work is in the priority section above.
- **Repo owner:** general attachment support, including receive/retrieval, validation and storage, and attachment sending and saving.
- **Handoff:** agree on the attachment metadata, safe media reference, and availability/error states before integrating. Lakshay can build image previews against synthetic attachment records while the owner builds the shared attachment path. Use that same path for live and imported media when supported; do not build a separate image download or upload pipeline.

## Starting point

- The native text-chat checkpoint was pushed to `neo-test-01` and is under review separately from this work.
- The app has native text chat, local SQLite history, retry/restart recovery, theme/accent/density preferences, metadata-only attachment placeholders, and an opt-in experimental JPEG/PNG preview/lightbox. See `STATE.md` for verified behavior and limits.
- The user's phone offered **Transfer message history** while linking: text plus the last 45 days of media. The linked app's local history remained empty. Do not conclude that history transfer is impossible based only on the absence of a post-link history RPC.
- Stock startup still passes `--ignore-attachments`. The opt-in experimental image mode requires the missing patched backend; do not remove the stock attachment ignore flag or describe arbitrary media as supported.
- Keep live account actions behind explicit approval. Never relink the user's personal account just to probe behavior; establish support with source inspection and synthetic fixtures first.
- Use `GPUI-ENGINEERING.md` for UI state/layout and `NATIVE-QA.md` for native checks. Keep transport/domain logic out of rendering. Record evidence in `STATE.md`.

## Gate 1: establish what happened during link-time history transfer (Lakshay)

Before changing the live account or writing a history importer:

1. Trace the exact `signal-cli 0.14.10` provisioning path and receive path for the history-transfer choice shown in the user's screenshot. Check whether the phone's choice is:
   - handled by signal-cli and emitted as one or more supported JSON-RPC receive events;
   - accepted by the phone but ignored by signal-cli; or
   - not offered/negotiated by this signal-cli version.
2. Compare that protocol path with `FinishLinkCommand`, provisioning code, receive handlers, `JsonSyncMessage`/related JSON models, and the app's `model::delivery` and `Client::frame`.
3. Identify any handshake timing, transfer progress/completion signal, pagination/chunking, retries, media transfer semantics, and the exact “text + last 45 days media” boundary. Do not infer history transfer from `sendSyncRequest`; its documented scope is contacts/groups and related account sync data.
4. Do not print or persist raw link URIs, phone numbers, message contents, attachment paths, or credentials during investigation.

**Exit gate:** write a short evidence-based finding in `STATE.md`: supported, unsupported, or blocked, with exact version/source and what a synthetic probe proves. If unsupported, decide whether a supported upstream signal-cli change or another approved backend path is viable. Do not implement a speculative Signal protocol or scrape another app's private database. Do not unlink/relink the live personal account until the implementation can receive the transfer and the user explicitly approves a fresh link attempt.

## Gate 2: implement history import if the backend supports it (Lakshay)

- Model history-transfer events separately from live receive events where their semantics differ. Preserve account, peer/group, sender, timestamp, ordering, deletion state, and transfer/source identity.
- Make replay idempotent. Importing the same batch twice must not duplicate rows or create new unread state. Preserve the reader's scroll anchor and keep UI responsive while batches arrive.
- Show truthful transfer progress, completion, interruption, and unsupported/error states. Never show “history synced” until the backend confirms completion.
- Apply current retention policy: do not persist expiring or view-once content as ordinary history. Preserve deletion tombstones and group sender isolation.
- Keep the user's existing SQLite disclosure: imported plaintext history is still plaintext. Do not claim secure backup or encryption at rest.

**Exit gate:** synthetic fixtures cover out-of-order/replayed chunks, interruption/retry, deduplication, direct/group identity, deletion, unread behavior, and the text/media cutoff. Native GPUI check at 740×530 covers progress, completion, interruption, retry, and opening an imported conversation. No live relink is required for this gate.

## Gate 3: attachment support and image display (parallel work)

- **Repo owner:** verify the exact pinned attachment contract before removing `--ignore-attachments`. In v0.14.10, inspect attachment IDs and metadata, download timing/storage, and `getAttachment` behavior. The API returns base64 and reads the whole attachment; do not route arbitrary media through the existing 1 MiB JSON frame or allocate unbounded buffers.
- **Repo owner:** design bounded retrieval/storage and a safe save action. Validate type and size, use app-controlled private paths/handles, reject traversal/symlinks, and never trust a filename or path supplied in a message. View-once and expiring media must not become ordinary durable history.
- **Lakshay:** render received images and captions in direct/group message bubbles, including image-only messages and loading, unavailable, and error states. Use the shared attachment path for the file and save action. Image display can land for new messages even if historical transfer is unsupported.
- **Later:** add video, audio/voice, documents, and per-category auto-download only where the backend can enforce the behavior. Keep initial image work independent of those controls.

**Exit gate:** fixtures cover image, video/audio/document metadata, missing/corrupt/oversized media, path attacks, groups, and ephemeral cases. Native checks verify received image display and manual save without leaking private paths in logs. Confirm actual signal-cli-created files and permissions with disposable data.

## Gate 4: send media and useful chat features

After receive/display is stable:

1. **Repo owner:** add image/file sending through the shared attachment path and the verified `send` attachment parameters. Keep sends single-attempt; represent ambiguous outcomes honestly and never auto-resend on Retry.
2. Add high-value conversation features in this order: reply/quote, reactions, edit/delete semantics, then conversation organization (archive and folders). Each action must be backed by the exact JSON-RPC contract before UI controls are shown.
3. Add local history export with a clear plaintext warning and explicit destination selection. Exclude disappearing/view-once content as promised by the UI. Treat contact import as a separate supported sync action, not history transfer.

**Exit gate:** explicit pending/success/partial/ambiguous states; sender-aware group behavior; no duplicate sends on reconnect; native keyboard and 740×530 checks.

## Official settings screenshots: scope and priority

Use the supplied official Signal settings screenshots as a capability checklist, not a requirement to clone every toggle:

- **Chats:** address-book photos, archive-muted behavior, text input preferences, chat folders, history export, and contact import. Prioritize archive/folders and export only after durable history semantics are correct.
- **Privacy:** phone-number visibility, block list, read receipts, typing indicators, disappearing messages, stories, sealed-sender indicator, and key verification. Expose only settings the pinned backend can enforce and read back; do not imply a local toggle changes server/account state when it does not.
- **Data usage:** per-category media auto-download and send quality; depends on Gate 3 media support.
- **Notifications:** enable/show-content policy, mute behavior, sounds, unread badges, and profiles. First establish a supported native Linux notification path; default to privacy-preserving content display.
- **General/device:** account/device identity is controlled by the phone for linked devices. “Delete application data” must clearly distinguish local chat history/credentials from unlinking/revoking the device and require confirmation. Update downloads, tray behavior, and OS permissions are separate platform work.
- **Appearance:** theme/accent/density already exist. Language/zoom may be considered later; no more appearance-only work ahead of history/media.
- **Calls and backups:** defer until exact backend and platform support is verified. Never add decorative controls that imply working calls or Signal Secure Backups.

## Verification and commit boundaries

- Run the narrowest relevant locked Rust checks and the native Hyprland/Wayland procedure. Browser screenshots are not native GPUI evidence.
- Synthetic tests/fixtures are a verification tool, not a user-facing feature. Keep test-only files out of a feature commit unless the user asks to include them; do not claim a behavior verified if its only regression check was omitted or not run.
- Keep reference screenshots as internal documentation only. Do not add user account screenshots, phone numbers, real conversations, or credentials to a commit.
- Do not broaden scope into virtualization, calls, secure backups, account management, or polish until a concrete feature gate requires it.
