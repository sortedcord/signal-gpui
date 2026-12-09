#!/usr/bin/env python3
"""Offline wire fixture for signal-cli v0.14.10, not an implementation."""

import json
import sys
from pathlib import Path


def write(**frame):
    print(json.dumps({"jsonrpc": "2.0", **frame}), flush=True)


data = Path(sys.argv[2])
scenario = "images" if (data / "synthetic-images").is_file() else data.name
assert sys.argv[1:] == [
    "--data-dir", sys.argv[2], "--trust-new-identities", "on-first-use",
    "jsonRpc", "--receive-mode=manual", "--ignore-attachments",
    "--ignore-stories", "--ignore-avatars", "--ignore-stickers",
] + (["--receive-images-only"] if scenario == "images" else [])
assert scenario in {"accountless", "early-receive", "images"}
aci = "11111111-1111-4111-8111-111111111111"

for line in sys.stdin:
    request = json.loads(line)
    assert request["jsonrpc"] == "2.0"
    request_id = request["id"]
    match request["method"], scenario:
        case "listAccounts", _:
            assert request["params"] == {}
            write(id=request_id, result=[] if scenario == "accountless" else [
                {"number": None, "aci": aci},
            ])
        case "listGroups", "accountless":
            assert request["params"] == {}
            write(id=request_id, error={
                "code": -32602, "message": "Method requires valid account parameter", "data": None,
            })
        case "subscribeReceive", "early-receive":
            assert request["params"] == {}
            write(method="receive", params={"subscription": 0, "result": {
                "account": aci,
                "envelope": {"sourceUuid": "22222222-2222-4222-8222-222222222222",
                             "dataMessage": {"timestamp": 12, "message": "Synthetic",
                                             "expiresInSeconds": 0}},
            }})
            write(id=request_id, result=0)
        case "subscribeReceive", "images":
            assert request["params"] == {}
            write(id=request_id, result=0)
            handle = "a" * 64
            cached = data / "data" / f"received-images-{aci}" / handle
            for n, (synced, fields) in enumerate([
                    (False, {}),
                    (False, {"groupInfo": {"groupId": "Z3JvdXA=", "type": "DELIVER"}}),
                    (False, {"viewOnce": True}),
                    (False, {"expiresInSeconds": 60}),
                    (False, {"attachments": [{"id": handle, "contentType": "image/png",
                                              "size": cached.stat().st_size}]}),
                    (True, {}),
                    (True, {"groupInfo": {"groupId": "Z3JvdXA=", "type": "DELIVER"}}),
                    (True, {"viewOnce": True}),
                    (True, {"expiresInSeconds": 60}),
                    (True, {"editMessage": {"targetSentTimestamp": 77}}),
            ], start=1):
                message = {"timestamp": n, "message": None, "viewOnce": False, "expiresInSeconds": 0,
                           "attachments": [{"id": "synthetic-attachment.png", "sgiCacheHandle": handle,
                                            "contentType": "image/png", "size": cached.stat().st_size}],
                           **fields}
                envelope = ({"sourceUuid": aci,
                             "syncMessage": {"sentMessage": {"destinationUuid": aci, **message}}}
                            if synced else
                            {"sourceUuid": "22222222-2222-4222-8222-222222222222", "dataMessage": message})
                write(method="receive", params={"subscription": 0, "result": {
                    "account": aci,
                    "envelope": envelope,
                }})
        case _:
            raise AssertionError("Unexpected fixture request")
