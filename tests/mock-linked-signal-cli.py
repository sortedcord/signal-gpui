#!/usr/bin/env python3
"""Run the shared mock CLI with deterministic linked-account behavior."""
import os
import runpy
from pathlib import Path

os.environ.pop("MOCK_UNLINKED", None)
runpy.run_path(str(Path(__file__).with_name("mock-signal-cli.py")), run_name="__main__")
