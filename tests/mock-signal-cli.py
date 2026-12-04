#!/usr/bin/env python3
"""Offline JSON-RPC fixture. Never contacts Signal or writes account credentials."""
import json
import os
import sys
import time

ACCOUNT = {"number": "+12025550199", "aci": "11111111-1111-4111-8111-111111111111"}
PEER = {"number": "+12025550123", "uuid": "22222222-2222-4222-8222-222222222222", "name": "Offline test contact"}
GROUP = {"id": "Z3JvdXA=", "name": "Offline test group", "isMember": True,
         "isBlocked": False, "permissionSendMessage": "EVERY_MEMBER"}
URI = "sgnl://linkdevice?uuid=only-a-local-test&pub_key=mock"
linked = os.getenv("MOCK_UNLINKED") != "1"


def write(frame):
    print(json.dumps({"jsonrpc": "2.0", **frame}), flush=True)


for line in sys.stdin:
    request = json.loads(line)
    method, params = request["method"], request["params"]
    if method == "listAccounts":
        result = [ACCOUNT] if linked else []
    elif method == "startLink":
        result = {"deviceLinkUri": URI}
    elif method == "finishLink":
        assert params == {"deviceLinkUri": URI, "deviceName": "Signal GPUI"}
        time.sleep(3)
        linked, result = True, ACCOUNT
    elif method == "subscribeReceive":
        assert linked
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
        result = {"timestamp": time.time_ns() // 1_000_000,
                  "results": [{"type": "SUCCESS", "recipientAddress": PEER}]}
    else:
        write({"id": request["id"], "error": {"code": -32601, "message": "Unexpected method"}})
        continue
    write({"id": request["id"], "result": result})
    if method == "subscribeReceive":
        for group in (False, True):
            data = {"timestamp": time.time_ns() // 1_000_000 - 500,
                    "expiresInSeconds": 0, "message": "Received through the offline fixture"}
            if group:
                data.update(message="Group text received through the offline fixture",
                            groupInfo={"groupId": GROUP["id"], "groupName": GROUP["name"], "type": "DELIVER"})
            write({"method": "receive", "params": {"subscription": 0, "result": {
                "account": ACCOUNT["number"], "envelope": {
                    "sourceNumber": PEER["number"], "sourceUuid": PEER["uuid"], "sourceName": PEER["name"],
                    "dataMessage": data,
                },
            }}})
