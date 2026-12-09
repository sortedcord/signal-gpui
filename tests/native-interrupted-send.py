#!/usr/bin/env python3
"""Hyprland smoke test. Run with no other signal-gpui windows at scale 1."""
from contextlib import ExitStack, closing
import json
import os
from pathlib import Path
import re
import shutil
import signal
import sqlite3
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]


def run(*args, **kwargs):
    return subprocess.run(args, check=True, capture_output=True, timeout=10, **kwargs).stdout


def wait(probe, description, seconds=8):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if result := probe():
            return result
        time.sleep(0.1)
    raise AssertionError(f"Timed out waiting for {description}")


def windows():
    return [w for w in json.loads(run("hyprctl", "-j", "clients"))
            if w["class"] == "signal-gpui" and w["mapped"]]


def capture(path, expected_size=b"740x530"):
    probe = subprocess.run(
        ("grim", "-T", "signal-gpui-test-no-such-toplevel", "-"),
        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
        env={**os.environ, "WAYLAND_DEBUG": "1"}, timeout=5, text=True,
    )
    handles = {}
    for handle, field, value in re.findall(
        r'ext_foreign_toplevel_handle_v1#(\d+)\.(app_id|identifier)\("([^"]*)"\)',
        probe.stderr,
    ):
        handles.setdefault(handle, {})[field] = value
    matches = [h["identifier"] for h in handles.values()
               if h.get("app_id") == "signal-gpui" and "identifier" in h]
    assert len(matches) == 1, "Expected one Signal GPUI toplevel"
    run("grim", "-T", matches[0], str(path))
    if expected_size is not None:
        assert run("magick", "identify", "-format", "%wx%h", str(path)) == expected_size


def crop(path, geometry, *filters):
    return run("magick", str(path), "-crop", geometry, "+repage", *filters, "-depth", "8", "rgb:-")


def settle(path, region="600x260+70+130", tries=16):
    """Capture until two consecutive frames match, so a delayed scroll is not
    mistaken for a layout change."""
    previous = None
    for _ in range(tries):
        capture(path)
        current = crop(path, region)
        if current == previous:
            return
        previous = current
        time.sleep(0.25)
    raise AssertionError("The window did not settle")


def main():
    assert not windows(), "Close other Signal GPUI windows before running this test"
    with tempfile.TemporaryDirectory(prefix="native-send-", dir=ROOT / "target") as tmp:
        scratch = Path(tmp)
        config = scratch / "config" / "signal-gpui"
        config.mkdir(parents=True)
        (config / "settings.toml").write_text('theme = "light"\naccent = "#2458cf"\n')
        env = {**os.environ, "XDG_CONFIG_HOME": str(config.parent),
               "XDG_DATA_HOME": str(scratch / "data"), "MOCK_UI_QA_DIR": tmp,
               "SIGNAL_CLI": str(ROOT / "tests/mock-linked-signal-cli.py")}
        with ExitStack() as stack:
            app_log = stack.enter_context((scratch / "app.log").open("wb"))

            def launch():
                app = stack.enter_context(subprocess.Popen(
                    [ROOT / "target/debug/signal-gpui"], env=env,
                    stdout=app_log, stderr=subprocess.STDOUT,
                ))
                return app, f'window = "pid:{app.pid}"'

            app, window = launch()

            def dispatch(action):
                run("hyprctl", "dispatch", action)

            def current():
                return next((w for w in windows() if w["pid"] == app.pid), None)

            def key(name):
                dispatch(f'hl.dsp.send_shortcut({{{window}, mods = "", key = "{name}"}})')

            def click(x, y):
                left, top = current()["at"]
                dispatch(f"hl.dsp.cursor.move({{ x = {left + x}, y = {top + y} }})")
                time.sleep(0.25)
                key("mouse:272")
                time.sleep(0.35)

            def size_window():
                info = wait(current, "test window")
                assert not info["xwayland"]
                if not info["floating"]:
                    dispatch(f"hl.dsp.window.float({{{window}}})")
                dispatch(f"hl.dsp.window.resize({{{window}, x = 740, y = 530}})")
                dispatch(f"hl.dsp.window.center({{{window}}})")
                wait(lambda: current()["size"] == [740, 530], "window resize")

            def close_app():
                if app.poll() is None:
                    if current():
                        dispatch(f"hl.dsp.window.close({{{window}}})")
                    else:
                        app.terminate()
                    try:
                        app.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        app.terminate()
                        app.wait(timeout=5)

            def stored_messages():
                db = scratch / "data" / "signal-gpui" / "chats.sqlite3"
                with closing(sqlite3.connect(f"{db.as_uri()}?mode=ro", uri=True)) as conn:
                    return conn.execute("SELECT count(*) FROM messages").fetchone()[0]

            try:
                size_window()
                pidfile = scratch / "mock.pid"
                old_pid = wait(lambda: pidfile.exists() and pidfile.read_text().strip(),
                               "initial mock subscription")
                wait(lambda: stored_messages() == 121, "initial history persisted")
                time.sleep(0.3)
                opened = scratch / "open.png"

                def open_chat():
                    click(190, 156)
                    capture(opened)
                    # The direct avatar is brown; the group avatar is purple.
                    red, _, blue = crop(opened, "1x1+231+32")
                    return red < 120 and red > blue

                wait(open_chat, "direct conversation")
                if wheel := os.environ.get("QA_WHEEL"):
                    left, top = current()["at"]
                    dispatch(f"hl.dsp.cursor.move({{ x = {left + 400}, y = {top + 245} }})")
                    run(wheel, "200")
                    before, after = (scratch / f"{state}-older.png" for state in ("before", "after"))
                    capture(before)

                    def mask(path, region):
                        return crop(path, region, "-colorspace", "gray", "-threshold", "65%")

                    button_ink = mask(before, "120x16+340+86")
                    assert b"\x00" in button_ink, "Load older messages was not visible"

                    def load_older():
                        click(400, 93)
                        capture(after)
                        actual = mask(after, "120x16+340+86")
                        return sum(a != b for a, b in zip(actual, button_ink)) > 240

                    wait(load_older, "older page")
                    anchor = mask(before, "143x17+88+187")
                    stride = 143 * 3
                    def anchor_y(path):
                        band = mask(path, "143x240+88+63")
                        return next((y for y in range(224)
                                     if band[y * stride:(y + 17) * stride] == anchor), None)

                    y = anchor_y(after)
                    assert b"\x00" in anchor and y is not None, "Pagination lost the anchor"
                    print("PASS: loading older messages kept the previous first message visible")

                    mock_pid = int(old_pid)
                    assert int(run("ps", "-o", "ppid=", "-p", str(mock_pid))) == app.pid
                    time.sleep(0.4)
                    run(wheel, "2")
                    # Park the pointer outside the transcript so a hover
                    # highlight cannot make the two captures differ.
                    dispatch(f"hl.dsp.cursor.move({{ x = {left + 680}, y = {top + 400} }})")
                    stable = scratch / "before-insertion.png"
                    settle(stable)
                    os.kill(mock_pid, signal.SIGUSR2)

                    def persisted():
                        db = scratch / "data" / "signal-gpui" / "chats.sqlite3"
                        with closing(sqlite3.connect(f"{db.as_uri()}?mode=ro", uri=True)) as conn:
                            return conn.execute("SELECT 1 FROM messages WHERE body = ?",
                                                ("Out-of-order synthetic message",)).fetchone()

                    wait(persisted, "out-of-order message in the fixture store")
                    time.sleep(0.4)
                    inserted = scratch / "after-insertion.png"
                    settle(inserted)
                    # Rows above the viewport must not move the reader. The
                    # partially clipped row at the very top can re-rasterize
                    # by one pixel, so compare from below the top edge and
                    # require the reader's anchor line to stay put.
                    visible = "600x220+70+195"
                    assert crop(stable, visible) == crop(inserted, visible), \
                        "Insertion above the viewport moved the transcript"
                    reader = anchor_y(stable)
                    assert reader is not None and anchor_y(inserted) == reader, \
                        "Insertion above the viewport moved the reader's line"
                    print("PASS: a live insertion above the viewport left the transcript in place")
                    click(160, 476)
                for letter in "testdraft":
                    key(letter)
                    time.sleep(0.08)
                ready, offline, retried = (scratch / f"{name}.png" for name in
                                           ("ready", "offline", "retried"))
                time.sleep(0.35)
                capture(ready)
                key("Return")
                count = scratch / "sends"
                wait(count.exists, "intercepted send")
                time.sleep(0.5)
                capture(offline)
                # Exclude the border and blinking caret from the short draft crop.
                def ink(path):
                    return crop(path, "38x18+96+468", "-colorspace", "gray",
                                "-threshold", "65%", "-trim", "+repage")

                assert b"\x00" in ink(ready), "Draft was not entered"
                assert ink(ready) == ink(offline), "Draft changed on disconnect"
                assert crop(ready, "480x44+76+7") != crop(offline, "480x44+76+7"), "Missing offline banner"
                click(599, 31)
                wait(lambda: pidfile.read_text().strip() not in ("", old_pid), "Retry subscription")
                time.sleep(0.6)
                capture(retried)
                assert ink(ready) == ink(retried), "Draft changed on Retry"
                assert count.read_text().splitlines() == ["send"], "Retry sent another request"
                print("PASS: native disconnect and Retry preserved the draft without resending")

                # A reconnect replays stored history. Messages already read must
                # stay read; only genuinely new messages may set unread.
                click(140, 31)  # Back to chats
                time.sleep(0.5)
                listing = scratch / "read-list.png"
                capture(listing)
                unread_color = bytes((36, 88, 207))
                assert crop(listing, "1x1+719+237") == unread_color, "Expected the untouched group chat to stay unread"
                assert crop(listing, "1x1+719+171") != unread_color, "Expected the direct chat to be read"

                new_pid = pidfile.read_text().strip()
                os.kill(int(new_pid), signal.SIGTERM)
                wait(lambda: not Path(f"/proc/{new_pid}").exists(), "mock exit")
                time.sleep(0.5)
                click(270, 504)  # Retry in the sidebar footer
                wait(lambda: pidfile.read_text().strip() not in ("", new_pid), "second Retry")
                replay_pid = pidfile.read_text().strip()
                time.sleep(1.0)
                replayed = scratch / "replayed-list.png"
                capture(replayed)
                assert crop(replayed, "1x1+719+171") != unread_color, \
                    "Replayed history made a read chat unread again"

                os.kill(int(replay_pid), signal.SIGUSR1)

                def new_unread():
                    capture(replayed)
                    return crop(replayed, "1x1+719+171") == unread_color

                wait(new_unread, "unread dot for a new hidden message")
                print("PASS: replay stayed read and a new hidden message became unread")

                persisted_count = stored_messages()
                pause = scratch / "pause-replay"
                pause.touch()
                close_app()
                wait(lambda: not windows(), "first window closed")
                app, window = launch()
                size_window()
                wait((scratch / "restart-ready").exists, "restart before mock replay")
                wait(open_chat, "persisted conversation before replay")
                # A visible message bubble distinguishes the restored transcript
                # from a reopened but empty conversation.
                assert b"\x00" in crop(opened, "600x300+70+105", "-colorspace", "gray",
                                       "-threshold", "40%"), "No restored text before replay"
                click(140, 31)  # Keep the direct conversation hidden for replay.
                pause.unlink()
                wait(lambda: pidfile.read_text().strip() not in ("", replay_pid), "restart replay")
                time.sleep(0.6)
                capture(replayed)
                assert crop(replayed, "1x1+719+171") != unread_color, "Restart replay set unread"
                assert stored_messages() == persisted_count, "Restart replay duplicated rows"
                assert count.read_text().splitlines() == ["send"], "Restart resent the draft"
                os.kill(int(pidfile.read_text().strip()), signal.SIGUSR1)
                wait(new_unread, "unread dot for a new message after restart")
                assert stored_messages() == persisted_count + 1
                print("PASS: restart reopened history before replay, with no duplicate, unread replay, or resend")

                if os.environ.get("QA_TIMEOUT"):
                    restarted_pid = pidfile.read_text().strip()
                    stall = scratch / "stall-discovery"
                    stall.touch()
                    os.kill(int(restarted_pid), signal.SIGTERM)
                    wait(lambda: not Path(f"/proc/{restarted_pid}").exists(), "restart mock exit")
                    time.sleep(0.5)
                    click(270, 504)
                    stalled = scratch / "stalled.pid"
                    stalled_pid = wait(lambda: stalled.exists() and stalled.read_text().strip(),
                                       "stalled account discovery")
                    wait(lambda: not Path(f"/proc/{stalled_pid}").exists(),
                         "discovery timeout and mock reaping", seconds=35)
                    stall.unlink()
                    click(270, 504)
                    wait(lambda: pidfile.read_text().strip() not in ("", restarted_pid),
                         "Retry after discovery timeout")
                    assert count.read_text().splitlines() == ["send"]
                    print("PASS: unanswered discovery timed out, reaped the child, and allowed Retry")

                if os.environ.get("QA_TRUST"):
                    (scratch / "reject-identity").touch()
                    wait(open_chat, "direct conversation for trust test")
                    before_trust, rejected = scratch / "trust-ready.png", scratch / "trust-rejected.png"
                    for letter in "trustdraft":
                        key(letter)
                    time.sleep(0.3)
                    capture(before_trust)
                    before_rows = stored_messages()
                    key("Return")
                    wait(lambda: stored_messages() >= before_rows + 1, "trust fixture completion")
                    banner = "480x44+76+7"
                    before_banner = crop(before_trust, banner)

                    def rejection_visible():
                        capture(rejected)
                        return crop(rejected, banner) != before_banner

                    wait(rejection_visible, "trust rejection banner")
                    assert count.read_text().splitlines() == ["send", "send"]
                    assert b"\x00" in ink(before_trust) and ink(before_trust) == ink(rejected)
                    assert stored_messages() == before_rows + 1, "Rejected or ephemeral text was stored"
                    assert b"SENSITIVE-FIXTURE" not in (scratch / "app.log").read_bytes()
                    print("PASS: structured trust rejection preserved the draft, redacted logs and stored only ordinary text")
                if os.environ.get("QA_KEEP"):
                    kept = Path(tempfile.mkdtemp(prefix="native-send-keep-", dir=ROOT / "target"))
                    for image in scratch.glob("*.png"):
                        shutil.copyfile(image, kept / image.name)
                    print(f"Captured test screenshots: {kept}")
            except Exception:
                artifacts = Path(tempfile.mkdtemp(prefix="native-send-failure-", dir=ROOT / "target"))
                for image in scratch.glob("*.png"):
                    shutil.copyfile(image, artifacts / image.name)
                print(f"Captured test screenshots: {artifacts}")
                raise
            finally:
                close_app()


if __name__ == "__main__":
    main()
