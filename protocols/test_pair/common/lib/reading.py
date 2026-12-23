"""Shared test worker representation."""
import json
import signal
import sys


def serve(source):
    value = int(sys.argv[1])
    if not 0 <= value <= 255:
        raise ValueError("expected an unsigned byte")
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    print(json.dumps({"source": source, "value": value}), flush=True)
    signal.pause()
