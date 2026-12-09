---
name: signal-transport
description: Use for signal-cli integration, process lifecycle, JSON-RPC contracts, message events, state reconciliation and failures.
---

Inspect pinned signal-cli and Rust dependencies; verify transport method/schema from version-matched upstream docs, help or source. Define adapter behavior and test synthetic response/event fixtures: correlation, unknown events, malformed lines, EOF, process failure, timeout, ordering, cancellation, bounded buffering and reconnect. Test ambiguous send failures without blind retries. Use fake process/transport first, then explicitly authorized isolated test account if available. Ensure diagnostics redact message contents and identifiers; never access real credentials or data directories for tests. Record protocol versions, commands and verified outcomes.
