"""Explicit test-only bindings. Never imported by the manager."""
import json
import sys
from pathlib import Path

__all__ = ["client", "server", "MATRICES"]

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from roles.bfd_peer.tests import cases as peer
from roles.http_client.tests import cases as client
from roles.http_server.tests import cases as server


ROOT = Path(__file__).resolve().parents[1]


def registered_matrices():
    modules = {Path(module.__file__).resolve(): module for module in (server, peer)}
    result = {}
    for role_id in json.loads((ROOT / "roles/product.json").read_text())["role_ids"]:
        root = ROOT / "roles" / role_id
        entry = json.loads((root / "manifest.json").read_text()).get("matrix")
        if entry:
            result[role_id] = modules.pop(root / entry)
    if modules:
        raise ValueError(f"Unlisted matrix modules: {list(modules)}")
    return result


MATRICES = registered_matrices()
