# Signal GPUI

An unofficial, Linux-first Signal desktop client in Rust and GPUI. The interface is native, with no Electron or webview. A separately installed [`signal-cli`](https://github.com/AsamK/signal-cli) subprocess handles the Signal protocol over newline-delimited JSON-RPC on stdin/stdout; the app does not open a local API port.

## Run it

Install current stable Rust, a C/C++ toolchain, `pkg-config`, and your distro’s Linux development packages for GPUI (notably XKB/XCB; a Vulkan-capable graphics driver is needed at runtime). The locked dependency set is important: older GPUI’s transitive `xattr` currently needs the versions in `Cargo.lock`.

```sh
# Preview the interface without a phone, an account, or signal-cli.
cargo run --locked -- --demo

# For real messaging, install a current signal-cli release first.
signal-cli --version
cargo run --locked --release
```

Use the Linux **native** build from [signal-cli releases](https://github.com/AsamK/signal-cli/releases) if you want to avoid a separate JVM. Install it on `PATH` or use `SIGNAL_CLI=/absolute/path/to/signal-cli` when launching. The integration targets the signal-cli 0.14 JSON-RPC API. On first launch, select **Generate QR code**, then scan it from **Signal → Settings → Linked devices → Link new device** on your phone. **New chat** accepts a contact, an international phone number, a Signal username (such as `name.01`), or an account UUID. It also lists groups you’ve already joined. Press **Enter** to send.

The bottom-left preferences button has light/dark themes, comfortable/compact spacing, accent presets, and a custom hex accent field. Outside demo mode, changes are stored in `${XDG_CONFIG_HOME:-$HOME/.config}/signal-gpui/settings.toml`.

## Scope and local data

- One linked account, with direct text chats and text in existing groups. Group creation and membership management, attachments, calls, reactions, edits, disappearing messages, view-once content, and history import are not implemented. Some received messages cannot be displayed by this client; keep the official app available. See [PARITY.md](PARITY.md) for the implementation roadmap.
- Received and synced regular texts are stored in a local **unencrypted** SQLite database. Messages sent here are displayed for the current session; the send acknowledgment does not include an expiry timer, so the app does not write that copy to disk.
- The dedicated `${XDG_DATA_HOME:-$HOME/.local/share}/signal-gpui/` directory holds the SQLite database and `signal-cli` credentials. It is owner-only and separate from both Signal Desktop’s and signal-cli’s default directories. File permissions are not disk encryption. Remove the linked device from your phone to revoke it.
- The UI does not change signal-cli’s trust-on-first-use policy to silently accept changed identity keys. Use the official client for safety-number verification. This client is experimental; no performance comparison with official Signal Desktop has been run.

## Development checks

```sh
cargo test --locked
```

To exercise the subprocess integration without Signal, launch with a temporary data directory and the Python fixture:

```sh
scratch=$(mktemp -d)
XDG_DATA_HOME="$scratch/data" XDG_CONFIG_HOME="$scratch/config" \
  SIGNAL_CLI="$PWD/tests/mock-signal-cli.py" cargo run --locked
```

It supplies a fake contact and joined group, inbound text in both conversations, and acknowledgments when you send to either. Set `MOCK_UNLINKED=1` to exercise provisioning with a **fake** QR code; the fixture completes it automatically. Close the client before removing the temporary directory.
