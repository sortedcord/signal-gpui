#!/usr/bin/env python3
"""Offline JSON-RPC fixture. Never contacts Signal or writes account credentials."""
import json
import os
from pathlib import Path
from queue import SimpleQueue
import signal
import sys
import threading
import time

ACCOUNT = {"number": "+12025550199", "aci": "11111111-1111-4111-8111-111111111111"}
PEER = {"number": "+12025550123", "uuid": "22222222-2222-4222-8222-222222222222", "name": "Offline test contact"}
GROUP = {"id": "Z3JvdXA=", "name": "Offline test group", "isMember": True,
         "isBlocked": False, "permissionSendMessage": "EVERY_MEMBER"}
URI = "sgnl://linkdevice?uuid=only-a-local-test&pub_key=mock"
linked = os.getenv("MOCK_UNLINKED") != "1"
qa_dir = Path(os.environ["MOCK_UI_QA_DIR"]) if "MOCK_UI_QA_DIR" in os.environ else None
if qa_dir is not None:
    PEER["name"] = "Offline test contact with a deliberately long conversation identity " * 3
    GROUP["name"] = "Offline test group with a deliberately long conversation identity"
write_lock = threading.Lock()


def write(frame):
    with write_lock:
        print(json.dumps({"jsonrpc": "2.0", **frame}), flush=True)


def receive(text, timestamp, group=False, **fields):
    data = {"timestamp": timestamp, "expiresInSeconds": 0, "message": text, **fields}
    if group:
        data["groupInfo"] = {"groupId": GROUP["id"], "groupName": GROUP["name"], "type": "DELIVER"}
    write({"method": "receive", "params": {"subscription": 0, "result": {
        "account": ACCOUNT["number"], "envelope": {
            "sourceNumber": PEER["number"], "sourceUuid": PEER["uuid"], "sourceName": PEER["name"],
            "dataMessage": data,
        },
    }}})


def watch_injected_receive():
    """Inject a new (USR1) or out-of-order (USR2) synthetic direct message."""
    inject = SimpleQueue()
    signal.signal(signal.SIGUSR1, lambda *_: inject.put(False))
    signal.signal(signal.SIGUSR2, lambda *_: inject.put(True))

    def run():
        sequence = 0
        inserted = 0
        while True:
            if inject.get():
                inserted += 1
                receive("Out-of-order synthetic message", 1_600_000_000_000 + inserted)
                continue
            sequence += 1
            receive(f"Injected direct message {sequence}", time.time_ns() // 1_000_000)

    threading.Thread(target=run, daemon=True).start()


for line in sys.stdin:
    request = json.loads(line)
    method, params = request["method"], request["params"]
    if method == "listAccounts":
        if qa_dir is not None and (qa_dir / "stall-discovery").exists():
            (qa_dir / "stalled.pid").write_text(f"{os.getpid()}\n")
            continue
        result = [ACCOUNT] if linked else []
    elif method == "startLink":
        result = {"deviceLinkUri": URI}
    elif method == "finishLink":
        assert params == {"deviceLinkUri": URI, "deviceName": "Signal GPUI"}
        time.sleep(3)
        linked, result = True, ACCOUNT
    elif method == "subscribeReceive":
        assert linked
        if qa_dir is not None and not (qa_dir / "pause-replay").exists():
            receive("Synthetic group message", 1_700_000_000_000, group=True)
        result = 0
    elif method == "listContacts":
        assert params["account"] == ACCOUNT["number"]
        result = [PEER]
    elif method == "listGroups":
        assert params["account"] == ACCOUNT["number"]
        result = [GROUP]
    elif method == "send":
        assert params["account"] == ACCOUNT["number"]
        assert params["message"]
        if "groupId" in params:
            assert params["groupId"] == GROUP["id"] and "recipient" not in params
        else:
            assert params["recipient"] == [PEER["uuid"]]
        if qa_dir is not None:
            with (qa_dir / "sends").open("a") as marker:
                marker.write("send\n")
            if (qa_dir / "reject-identity").exists():
                print("SENSITIVE-FIXTURE-STDERR", file=sys.stderr, flush=True)
                write({"id": request["id"], "error": {
                    "code": -4, "message": "SENSITIVE-FIXTURE-ERROR sgnl://linkdevice?uuid=fixture",
                    "data": {"response": {"timestamp": 42, "results": [{
                        "type": "IDENTITY_FAILURE", "recipientAddress": {
                            "number": "+12025550123", "uuid": "SENSITIVE-FIXTURE-RECIPIENT",
                        },
                    }]}},
                }})
                receive("SENSITIVE-FIXTURE-EXPIRING", 1_800_000_000_001, expiresInSeconds=60)
                receive("SENSITIVE-FIXTURE-VIEW-ONCE", 1_800_000_000_002, viewOnce=True)
                receive("Synthetic trust test completion marker", 1_800_000_000_003)
                continue
            sys.exit(0)
        result = {"timestamp": time.time_ns() // 1_000_000,
                  "results": [{"type": "SUCCESS", "recipientAddress": PEER}]}
    else:
        write({"id": request["id"], "error": {"code": -32601, "message": "Unexpected method"}})
        continue
    write({"id": request["id"], "result": result})
    if method == "subscribeReceive":
        now = time.time_ns() // 1_000_000
        if qa_dir is None:
            receive("Received through the offline fixture", now - 500)
            receive("Group text received through the offline fixture", now - 500, group=True)
        else:
            watch_injected_receive()
            pause = qa_dir / "pause-replay"
            if pause.exists():
                (qa_dir / "restart-ready").touch()
                deadline = time.monotonic() + 15
                while pause.exists() and time.monotonic() < deadline:
                    time.sleep(0.05)
            # Stable keys make replay on Retry deterministic.
            for n in range(120):
                receive(f"Fixture message {n:03d}. " + "Wrapping text for resize checks. " * (n % 4 + 1),
                        1_700_000_000_000 + n * 60_000)
            receive("Synthetic group message", 1_700_000_000_000, group=True)
            (qa_dir / "mock.pid").write_text(f"{os.getpid()}\n")
