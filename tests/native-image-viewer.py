#!/usr/bin/env python3
"""Native Hyprland image-viewer smoke test. No Signal account or network needed."""
import json
import os
from pathlib import Path
import runpy
import shlex
import shutil
import signal
import sqlite3
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from contextlib import ExitStack

ROOT = Path(__file__).resolve().parents[1]
ACI = "11111111-1111-4111-8111-111111111111"
PEER = "22222222-2222-4222-8222-222222222222"
STAMP = 1796688000000
RED, GREEN, BLUE = bytes((224, 32, 32)), bytes((32, 224, 32)), bytes((32, 32, 224))


def png(left, right):
    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    return (b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">IIBBBBB", 960, 480, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress((b"\0" + left * 480 + right * 480) * 480))
            + chunk(b"IEND", b""))


def fixture():
    data = Path(sys.argv[3])
    assert sys.argv[2:] == ["--data-dir", str(data), "--trust-new-identities", "on-first-use",
                            "jsonRpc", "--receive-mode=manual", "--ignore-attachments",
                            "--ignore-stories", "--ignore-avatars", "--ignore-stickers",
                            "--receive-images-only"]
    cache = data / "data" / f"received-images-{ACI}"
    replay = not (data / "fixture-no-replay").exists()
    images = [png(RED, GREEN), png(BLUE, BLUE), b"not a PNG"]
    if replay:
        cache.mkdir(parents=True, mode=0o700)
        cache.parent.chmod(0o700)
        for i, image in enumerate(images):
            path = cache / ("v1-" + str(i) * 64)
            path.write_bytes(image)
            path.chmod(0o600)

    def write(**frame):
        print(json.dumps({"jsonrpc": "2.0", **frame}), flush=True)

    for line in sys.stdin:
        request = json.loads(line)
        method = request["method"]
        result = {
            "listAccounts": [{"number": None, "aci": ACI}],
            "subscribeReceive": 0,
            "listContacts": [],
            "listGroups": [],
        }[method]
        write(id=request["id"], result=result)
        if method == "subscribeReceive":
            # Deliberately not timestamp order. The two live images arrive by
            # different envelope paths but belong to the same conversation.
            for n in ((2, 0, 1) if replay else ()):
                message = {"timestamp": STAMP + (n if n < 2 else -1),
                           "message": f"Fixture image {n}" if n else None,
                           "expiresInSeconds": 0, "viewOnce": False,
                           "attachments": [{"contentType": "image/png", "size": len(images[n]),
                                            "sgiCacheHandle": "v1-" + str(n) * 64}]}
                envelope = ({"sourceUuid": ACI, "syncMessage": {"sentMessage": {
                    "destinationUuid": PEER, **message}}} if n == 1 else
                    {"sourceUuid": PEER, "sourceName": "Gallery", "dataMessage": message})
                write(method="receive", params={"subscription": 0, "result": {
                    "account": ACI, "envelope": envelope}})

            def delete_on_request():
                marker = data / "fixture-delete"
                while not marker.is_file():
                    time.sleep(0.05)
                write(method="receive", params={"subscription": 0, "result": {
                    "account": ACI, "envelope": {"sourceUuid": PEER, "sourceName": "Gallery",
                    "dataMessage": {"timestamp": STAMP + 3,
                                    "remoteDelete": {"targetTimestamp": STAMP}}}}})

            threading.Thread(target=delete_on_request, daemon=True).start()


def main():
    qa = runpy.run_path(str(ROOT / "tests/native-interrupted-send.py"))
    run, wait, windows, capture, crop = (qa[name] for name in ("run", "wait", "windows", "capture", "crop"))
    assert not windows(), "Close other Signal GPUI windows before running this test"
    with tempfile.TemporaryDirectory(prefix="native-viewer-", dir=ROOT / "target") as directory:
        tmp = Path(directory)
        launcher = tmp / "mock"
        fixture_command = shlex.join((sys.executable, str(Path(__file__).resolve()), "--fixture"))
        launcher.write_text(f'#!/bin/sh\nexec {fixture_command} "$@"\n')
        launcher.chmod(0o700)
        env = {**os.environ, "XDG_CONFIG_HOME": str(tmp / "config"),
               "XDG_DATA_HOME": str(tmp / "data"), "SIGNAL_CLI": str(launcher)}
        with (tmp / "app.log").open("wb") as log, ExitStack() as processes:
            def launch():
                return processes.enter_context(subprocess.Popen(
                    [ROOT / "target/debug/signal-gpui", "--experimental-images"], env=env,
                    stdout=log, stderr=subprocess.STDOUT,
                ))

            app = launch()
            window = f'window = "pid:{app.pid}"'

            def dispatch(action):
                run("hyprctl", "dispatch", action)

            def current():
                return next((win for win in windows() if win["pid"] == app.pid), None)

            def key(name, modifiers=""):
                dispatch(f'hl.dsp.send_shortcut({{{window}, mods = "{modifiers}", key = "{name}"}})')
                time.sleep(0.15)

            def move(x, y):
                left, top = current()["at"]
                dispatch(f"hl.dsp.cursor.move({{ x = {left + x}, y = {top + y} }})")
                time.sleep(0.2)

            def click(x, y):
                move(x, y)
                key("mouse:272")

            screen = tmp / "screen.png"

            def pixel(x, y):
                return crop(screen, f"1x1+{x}+{y}")

            def thumbnail(color=RED, left=65, width=250):
                top, height = 80, 340
                pixels = crop(screen, f"{width}x{height}+{left}+{top}")
                for index in range(0, len(pixels), 3):
                    if pixels[index:index + 3] == color:
                        return left + index // 3 % width, top + index // 3 // width
                return None

            def frame(probe, description, size=(740, 530)):
                def sampled():
                    assert app.poll() is None, "Native app exited"
                    try:
                        capture(screen, expected_size=None)
                    except subprocess.CalledProcessError as error:
                        # A toplevel capture can race the buffer exchange during
                        # a compositor resize. Retry only the capture crash.
                        if error.cmd[0] == "grim" and error.returncode == -signal.SIGSEGV:
                            return False
                        raise
                    with screen.open("rb") as image:
                        image.seek(16)
                        dimensions = struct.unpack(">II", image.read(8))
                    return dimensions == size and probe()
                wait(sampled, description)

            def size_window():
                win = wait(current, "test window")
                assert not win["xwayland"]
                if not win["floating"]:
                    dispatch(f"hl.dsp.window.float({{{window}}})")
                dispatch(f"hl.dsp.window.resize({{{window}, x = 740, y = 530}})")
                dispatch(f"hl.dsp.window.center({{{window}}})")
                wait(lambda: current()["size"] == [740, 530], "740x530 resize")

            try:
                size_window()
                def stored():
                    db = tmp / "data" / "signal-gpui" / "chats.sqlite3"
                    if not db.exists():
                        return False
                    with sqlite3.connect(f"{db.as_uri()}?mode=ro", uri=True) as conn:
                        return conn.execute("SELECT count(*) FROM messages").fetchone()[0] == 3

                wait(stored, "three synthetic messages")

                def open_gallery():
                    red, _, blue = pixel(231, 32)  # Gallery avatar in the chat header.
                    if red < 120 and red > blue:
                        return True
                    click(360, 156)  # Chat-list row; outside either image bubble.
                    return False

                frame(open_gallery, "Gallery conversation")
                frame(lambda: thumbnail() and thumbnail(BLUE, 450, 255),
                      "both thumbnails shown without a reveal click")
                assert bytes.fromhex("84aaff") not in crop(screen, "280x340+450+80"), \
                    "outgoing image still has an accent-colored text bubble"

                # This launch neither replays notifications nor rewrites cache
                # files. The transcript and viewer must use persisted handles.
                backend = tmp / "data" / "signal-gpui" / "signal-cli"
                (backend / "fixture-no-replay").touch()
                app.terminate()
                app.wait(timeout=5)
                wait(lambda: not windows(), "first app closed")
                app = launch()
                window = f'window = "pid:{app.pid}"'
                size_window()
                frame(open_gallery, "Gallery reopened")
                frame(lambda: thumbnail() and thumbnail(BLUE, 450, 255),
                      "both stored images reopen without backend replay")

                # Mouse activation opens the viewer; arrows use timestamp order.
                click(*thumbnail())
                frame(lambda: pixel(200, 243) == RED and pixel(510, 243) == GREEN
                      and pixel(354, 493) == RED and pixel(434, 493) == BLUE,
                      "fit image and conversation filmstrip")
                click(300, 243)
                frame(lambda: pixel(390, 243) == RED, "zoom around the point clicked")
                move(600, 243)
                frame(lambda: pixel(390, 243) == RED, "hover does not move the zoomed image")
                if drag := os.environ.get("QA_DRAG"):
                    move(490, 243)
                    run(drag, "-100", "0")
                    frame(lambda: pixel(390, 243) == GREEN, "drag pans the zoomed image")
                else:
                    key("Left")
                    frame(lambda: pixel(390, 243) == GREEN, "keyboard pans the zoomed image")
                key("1")
                frame(lambda: pixel(200, 65) == RED, "actual size uses the original dimensions")
                key("0")
                frame(lambda: pixel(200, 65) == bytes((21, 22, 26))
                      and pixel(200, 243) == RED, "fit reset")
                if scroll := os.environ.get("QA_VIEWER_SCROLL"):
                    move(300, 243)
                    run(scroll, "-45")
                    frame(lambda: pixel(390, 243) == RED, "wheel zoom anchors at the pointer")
                    key("0")
                click(434, 493)
                frame(lambda: pixel(330, 243) == BLUE and pixel(370, 493) == BLUE,
                      "filmstrip click navigates and centers the synced image")
                key("Left")
                frame(lambda: pixel(200, 243) == RED, "direct image via Left")
                key("Left")
                frame(lambda: pixel(220, 243) == bytes((21, 22, 26))
                      and bytes((199, 200, 206)) in crop(screen, "138x22+301+232"),
                      "corrupt image falls back")
                key("Right")
                frame(lambda: pixel(200, 243) == RED, "back from unavailable")
                key("Escape")
                frame(thumbnail, "close restores transcript")
                key("Return")
                frame(lambda: pixel(200, 243) == RED, "focus restored to thumbnail")
                key("Tab")
                key("Return")
                frame(lambda: pixel(220, 243) == bytes((21, 22, 26))
                      and bytes((199, 200, 206)) in crop(screen, "138x22+301+232"),
                      "Tab stays in viewer and focuses Previous")
                key("Right")
                frame(lambda: pixel(200, 243) == RED, "return to direct image")
                key("Right")
                frame(lambda: pixel(330, 243) == BLUE, "return to synced image")
                dispatch(f"hl.dsp.window.resize({{{window}, x = 880, y = 600}})")
                wait(lambda: current()["size"] == [880, 600], "wide viewer resize")
                frame(lambda: pixel(440, 300) == BLUE, "same image in wide layout", size=(880, 600))
                dispatch(f"hl.dsp.window.resize({{{window}, x = 740, y = 530}})")
                wait(lambda: current()["size"] == [740, 530], "narrow viewer resize")
                frame(lambda: pixel(330, 243) == BLUE, "same image after resizing")
                click(370, 75)
                frame(thumbnail, "backdrop closes viewer")
                click(*thumbnail())
                frame(lambda: pixel(200, 243) == RED, "red reopened")
                cache = backend / "data" / f"received-images-{ACI}"

                def cache_bytes():
                    return {entry.name: entry.read_bytes() for entry in cache.iterdir()}

                original_files = cache_bytes()
                (backend / "fixture-delete").touch()
                frame(lambda: pixel(15, 80) != bytes((21, 22, 26)) and not thumbnail(),
                      "remote deletion closes the viewer and drops the thumbnail")
                expected = {key: value for key, value in original_files.items() if key != "v1-" + "0" * 64}
                wait(lambda: cache_bytes() == expected, "only the deleted image publication was purged")
                print("PASS: native restart without replay, viewer, focus and deletion")
            except BaseException:
                if screen.exists() and os.environ.get("QA_VIEWER_SCREENSHOT"):
                    shutil.copyfile(screen, os.environ["QA_VIEWER_SCREENSHOT"])
                details = (tmp / "app.log").read_text(errors="replace")
                print("\n".join(details.splitlines()[:8]), file=sys.stderr)
                raise
            finally:
                app.terminate()
                app.wait(timeout=5)


if __name__ == "__main__":
    fixture() if sys.argv[1:] and sys.argv[1] == "--fixture" else main()
