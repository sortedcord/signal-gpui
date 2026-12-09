# Architecture

Verified from the current source; backend behavior is not verified against an installed signal-cli in this environment.

- **Runtime and dependencies:** Rust 2024 binary (`src/main.rs`), native GPUI 0.2.2 with gpui-component 0.5.1, signal-cli subprocess via newline-delimited JSON-RPC, SQLite bundled with rusqlite 0.43. Versions are pinned in `Cargo.toml` / `Cargo.lock`; the README targets signal-cli 0.14 but the executable itself is not pinned.
- **Main flow / boundaries:** `src/ui.rs` owns GPUI state, pending request correlation/timeouts, and message presentation. `src/rpc.rs` owns child process stdin/stdout and emits frames, protocol errors, and closure events. `src/model.rs` parses account/contact/group/message payloads. `src/store.rs` persists received/synced messages and peer metadata.
- **Storage / trust boundaries:** signal-cli is launched with a dedicated data directory under the app's XDG data path; app settings use XDG config. SQLite chat history is unencrypted. `src/settings.rs` applies owner-only directory/file permissions and a process lock. No live account or credentials were accessed for this work.
- **Failure behavior:** JSON-RPC IDs correlate pending UI requests; UI timeouts disconnect and warn about unconfirmed sends without automatic retry. Reader channel is bounded (256 events), command channel bounded (32). Malformed/non-object JSON stdout frames now raise a redacted terminal protocol event; clean stdout EOF is `Closed`. UI disconnects on either terminal condition.
- **Build / test commands:** README specifies `cargo test --locked` and GUI/manual mock commands. The locked build and native GPUI demo now run in this environment with a workspace-local Rust toolchain; see `STATE.md` for setup and evidence.
- **Unknowns:** Exact signal-cli 0.14 method/event compatibility and live backend restart/reconnect behavior remain unverified. No UI test harness or performance benchmark exists.
