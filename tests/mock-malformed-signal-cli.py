#!/usr/bin/env python3
"""Synthetic process fixture; emits no account or message data."""
from pathlib import Path
import sys

match Path(sys.argv[2]).name:
    case "partial":
        print('{"jsonrpc":"2.0","id":1,"result":null}', end="", flush=True)
    case "oversized":
        print(" " * (1024 * 1024 + 1), flush=True)
    case "saturation":
        while True:
            print('{"jsonrpc":"2.0","result":null}', flush=True)
    case _:
        print("{malformed-json", flush=True)
        print('{"jsonrpc":"2.0","id":1,"result":null}', flush=True)
