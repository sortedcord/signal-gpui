# Native UI smoke test

For the image viewer, run `python3 tests/native-image-viewer.py` with the same
Hyprland capture tools described below. It verifies inline previews, fit and
actual size, pointer-anchored click zoom, filmstrip selection, keyboard focus,
and deletion. The default run pans with the keyboard. To test real pointer
gestures, set `QA_DRAG` to a local helper taking relative `dx dy` pixels for a
left-button drag, and `QA_VIEWER_SCROLL` to a helper taking a signed vertical
wheel delta in pixels (negative is up). Both helpers should act at the
current pointer location. The fixture relaunches with the same database and
cache but without any message replay. It also verifies that remote deletion
closes the viewer and removes only the targeted cache entry.
It never connects a Signal account.

On Hyprland at scale 1, run `python3 tests/native-interrupted-send.py` after
building. It needs `hyprctl`, `grim` with toplevel capture, and ImageMagick.
Close other Signal GPUI windows first. The script opens and closes its own
synthetic test window and checks draft retention, the offline banner, and
exactly one send request across Retry. It retains synthetic captures on
failure under `target/`.

Optional: set `QA_WHEEL` to a local wheel-input helper executable that accepts
a positive count of upward detents. This also checks that the previous first
message stays near the top after loading the older page and that a backdated
message inserted above the viewport leaves the transcript in place. The
comparison starts just below the top edge because the partially clipped row can
re-rasterize by one pixel, and it requires the reader's anchor line to keep the
same y. Without the helper, manually scroll to the top and select **Load older
messages**. The fixture starts with message 040 as the earliest loaded message.
After loading, 040 should remain visible; scrolling upward should reveal
messages 000–039.

The same run asserts unread state across Retry: replayed history keeps the
direct chat read, and one new hidden message sets its dot again. It then
closes and restarts the app using the same isolated fixture directory. Replay
is paused until the test has opened the persisted transcript. After releasing
replay, the test checks the row count, unread indicator, and one total send
request, then injects another message. Draft retention is only asserted across
Retry within the same app process.

Set `QA_TIMEOUT=1` to include the production 30-second discovery timeout,
child reaping, and another Retry. Set `QA_TRUST=1` to append a structured
trust rejection and verify draft retention, diagnostic redaction, and that
the expiring and view-once fixture messages were not stored. Set `QA_KEEP=1`
to keep the synthetic captures of a passing run under `target/`.

Use only the offline fixture below. It seeds 120 numbered direct messages, a
group message and long conversation names, and replays the same stored messages
on reconnect. The fixture records one `send` line per request, never the message
body, and exits before acknowledging a send.

From the repository root, after a locked build:

```sh
(
scratch=$(mktemp -d "$PWD/target/native-qa.XXXXXXXX")
export XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data"
export MOCK_UI_QA_DIR="$scratch" SIGNAL_CLI="$PWD/tests/mock-linked-signal-cli.py"
mkdir -p "$XDG_CONFIG_HOME/signal-gpui"
printf 'theme = "light"\naccent = "#ffffff"\n' \
  > "$XDG_CONFIG_HOME/signal-gpui/settings.toml"
printf 'Fixture directory: %s\n' "$scratch"
./target/debug/signal-gpui
)
```

1. At 740×530, open the direct conversation. Scroll well above the latest
   message and note the first visible number. Resize to 820×530 and back.
   The anchor message should stay visible even though its wrapping or exact
   pixel offset can change. Check identity truncation in both layouts.
2. At 740×530, use **Back to chats**. In another terminal, read the fixture
   PID from `mock.pid` in the printed directory. Confirm that the PID is the
   mock child of this test window, then send it `SIGUSR1` to inject a new
   direct message. The direct chat gets an unread dot. Widen to 820 px to
   reveal it: only the direct dot should clear. Narrowing should return to the
   list, not mark the chat unread again.
3. Reopen the direct chat and send a synthetic draft. Expect the offline
   banner to say delivery could not be confirmed and the draft to stay in the
   composer. Use **Back to chats**, then **Retry** from the sidebar. Verify
   that the connection returns, the replay does not set the direct unread
   dot, and the fixture's `sends` file contains exactly one line. Reopen the
   direct conversation and check that the draft is still there.

Repeat with a fresh fixture directory and `theme = "dark"` / `accent = "#000000"`
to check the other theme. Close the test window before reusing the fixture
directory or running another mock instance.
