# signal-gpui repository contract
Mission: responsive Rust/GPUI desktop client around signal-cli. Treat the backend as an unofficial, evolving Signal interface. Do not promise official-client parity or security equivalence. Inspect actual pinned Rust/GPUI and signal-cli versions first.

In this project, **sgi** is the user's shorthand for Signal GPUI.

## Domain rules
- Keep GPUI rendering/state separate from process transport and domain models. Use the existing runtime and backend mode; verify JSON-RPC/DBus/CLI contracts against the exact installed version and upstream docs. Do not invent method names or event schemas. Delegate protocol and cryptography to signal-cli, not custom implementations.
- Model transport lifecycle explicitly: startup, readiness, disconnected/reconnecting, shutdown. Correlate responses and requests, handle unsolicited events, malformed input, timeouts, process death, duplicates and ordering. Use bounded buffers/backpressure and cancellation; never block the UI thread on I/O. Avoid duplicate sends on retry; represent ambiguous delivery honestly.
- Treat local data as sensitive even if transport is encrypted. Never log message bodies, phone numbers, keys, tokens, QR/link URIs or attachment paths. Prefer redacted structured diagnostics and synthetic fixtures. Restrict IPC and filesystem access; avoid exposing endpoints on the network. Do not execute shell-interpolated user data or unsafe attachment paths. Do not disable certificate/identity checks. No real account linking, sending or uploads without explicit user approval.
- Preserve message semantics: account/conversation identity, ordering, pending/sent/failed states and applicable deletion behavior. Do not claim support for disappearing messages or encryption at rest without verified implementation. Check license compatibility and upstream obligations before distributing.
- Use pinned crate docs/source and GPUI examples at corresponding revision. Keep rendering responsive with realistic synthetic histories; benchmark before claiming faster performance. Use existing Rust toolchain and `cargo fmt`, `cargo check`, tests, and clippy where appropriate, with actual workspace flags. Avoid broad builds repeatedly on limited RAM.

## Acceptance
A narrow client flow connects to a mock and, with authorized test account, real backend; displays a conversation; sends and receives a test message; handles restart/disconnect without duplicate sends or UI freeze. Redacted logs, error-path tests, reproducible build. If real account or GUI is unavailable, label those steps not verified.

Use $signal-transport and $signal-ui-qa when relevant. Read docs/agent/STATE.md and BACKLOG.md as needed.
