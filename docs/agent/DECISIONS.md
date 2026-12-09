# Architecture decisions
Only record durable non-obvious decisions. Do not invent past choices.

## Template
- Date / status:
- Context and alternatives:
- Decision and rationale:
- Tradeoffs / constraints:
- Evidence and revisit condition:

## Transport framing
- Date / status: 2026-12-06, implemented; synthetic subprocess tests passed on 2026-12-07.
- Context and alternatives: The stdout reader silently discarded malformed JSON, allowing a broken JSON-RPC stream to appear merely idle. Continuing after a bad line could mis-handle later frames; logging the raw line could expose message or account data.
- Decision and rationale: Treat malformed, non-object, or unreadable stdout lines as a terminal `ProtocolError`, report a generic UI notice, and drop the process session. Do not log or preserve the offending line. Keep clean EOF distinct as `Closed`.
- Tradeoffs / constraints: Any valid events after a malformed line are intentionally not processed; this is fail-closed, not recovery. Reconnection/history reconciliation is future work. Existing pending-send handling warns that delivery is unconfirmed and does not retry.
- Evidence and revisit condition: `cargo test --locked` covers malformed output followed by a valid frame and EOF. Revisit if signal-cli's documented stdout contract supports recoverable non-JSON lines or if a tested resynchronization/reconciliation flow is added.

## Transcript anchoring on history changes
- Date / status: 2026-12-07, implemented; native checks passed on 2026-12-07.
- Context and alternatives: Loading an older page or receiving a backdated message changed the row list under the transcript scroll handle. Restoring the first loaded message jumped the reader when the pagination row or a row above the viewport changed height. Relying on `ScrollHandle::logical_scroll_top` alone still moves when the stored index points at the pagination row.
- Decision and rationale: Represent the reader's position as the top visible message cursor plus the pixel offset from that row's top to the viewport top. After a reload, map the cursor into the new history (next surviving message if removed), scroll that child to the top, then correct the offset from the freshly measured row bounds in a next-frame callback. When the pagination row is on top, keep its own offset instead of inventing a message.
- Tradeoffs / constraints: Correction needs one frame when the change happens during render and two after an event that rewrote history. Row heights are fractional, so the partially clipped row at the very top can re-rasterize one pixel; the anchor line and everything below stay fixed. GPUI exposes no public pixel-precise scroll anchor, so the correction is computed locally.
- Evidence and revisit condition: `native-interrupted-send.py` with `QA_WHEEL` verifies pagination keeps message 040 visible and that a backdated insertion above the viewport leaves the transcript below the top edge pixel-identical. Revisit if GPUI adds a scroll-anchor API or if anchor deletion needs a different policy.
