# Backlog

## Offline RPC hardening
**Outcome:** Make malformed JSON-RPC subprocess output an explicit, redacted terminal event and cover the subprocess boundary using synthetic fixtures.

**Acceptance:**
- `cargo test --locked` passes without GUI, real account, or credentials.
- Tests cover correlated request IDs, normal responses, interleaved unsolicited receive events, malformed output, EOF after a request, and bounded teardown.
- Malformed output produces no raw frame in diagnostics and does not permit later frames on that stream to be processed.
- Unconfirmed sends remain explicit and are not retried automatically.

**Status:** Rust subprocess tests passed. An isolated native mock run verified the interrupted-send warning, draft preservation, and no automatic resend on Retry. A repeatable UI regression test remains outstanding. See `STATE.md`.

## Next milestones
1. **Lakshay:** verify link-time history transfer with the pinned backend, then implement initial import if supported. Build image previews for direct and group chats against the shared attachment interface.
2. **Repo owner:** build general attachment receive/retrieval, validation, storage, saving, and sending. Agree on the metadata and availability states before connecting the image UI.
3. Integrate image display for new messages first; use the same attachment path for imported images if history transfer is supported. See [the implementation plan](NEXT-IMPLEMENTATION.md) for acceptance gates.
4. Defer native anchor-deletion coverage and long-history profiling until a feature needs them. Retry and restart recovery have already been checked with synthetic data; see [current state](STATE.md).

## Desktop UI refresh

The desktop shell and responsive chat panes build, pass Rust checks, and open in a native synthetic demo. See `STATE.md` for the exercised transitions and remaining visual checks.

Next UI milestone: extend native QA to deletion of the anchor. The native history check covers pagination, backdated insertion above the visible message, and unread state across Retry.
