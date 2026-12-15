"""Static checks for role ownership. Compilation and contract tests still apply."""
from pathlib import Path
import re

LAYERS = ("backend/src/roles", "frontend/src/roles", "roles")
DISPATCH = {"backend/src/roles/" + name + ".rs" for name in ("mod", "config", "verification")}
SOURCE = {".rs", ".ts", ".tsx", ".js", ".mjs", ".py", ".sh", ".css", ".service"}


def production_rust(text):
    # rustfmt places the closing brace of a top-level test module in column zero.
    return re.sub(r"^#\[cfg\(test\)]\s+(?:pub )?mod \w+ \{.*?^\}", "", text,
                  flags=re.M | re.S)


def check_source(path, text, role_ids, private):
    owner = None
    for layer in LAYERS:
        if path.startswith(layer + "/"):
            folder = path[len(layer) + 1:].split("/")[0]
            if folder in role_ids:
                owner = folder
                break
    if owner:
        for other in role_ids:
            if other != owner and re.search(rf"\b{other}\b", text):
                raise ValueError(f"{path}: direct reference to another role {other}")
        return

    if path.endswith(".rs"):
        text = production_rust(text)
    for value in private:
        if value in text:
            raise ValueError(f"{path}: role-owned value {value}")
    # Direct forwarding can bind types, never business constants or error text.
    if path in DISPATCH:
        body = re.sub(r'#\[cfg\(feature = "test-role"\)\]|//[^\n]*', "", text)
        if re.search(r'\b\d[\d_]*\b|"', body):
            raise ValueError(f"{path}: literal in typed role dispatch")
        return
    ids = "|".join(map(re.escape, role_ids))
    if path == "frontend/src/pages.ts":
        text = re.sub(r'^import \w+ from "\./roles/\w+/\w+";$|'
                      r'^\s*"\w+": \w+,$|^\s*pages\["\w+"\] = \w+;$|'
                      r'^\s*const \{ default: \w+ \} = await import\("\./roles/\w+/\w+"\);$',
                      "", text, flags=re.M)
    elif path == "frontend/src/product.ts":
        text = re.sub(r'^export const defaultRole = "\w+";$', "", text, flags=re.M)
    elif path == "scripts/smoke.sh":
        text = re.sub(r'^exec bash "\$project_root/roles/\w+/tests/smoke.sh" "\$@"$', "", text, flags=re.M)
    if re.search(rf"\b(?:{ids})\b", text) or (
        path.endswith(".rs") and re.search(r"(?:ProtocolConfig|Verification)::[A-Z]\w*\b", text)
    ):
        raise ValueError(f"{path}: concrete role dependency outside static registration")


def check_boundaries(root: Path, roles):
    private = set()
    for manifest in roles.values():
        private.update(manifest.get("state_files", {}).values())
        if "image" in manifest:
            image = manifest["image"]
            private.update((image["key"], image["reference"]))
    for folder in ("backend/src", "frontend/src", "roles", "scripts", "packaging/debian"):
        for source in (root / folder).rglob("*"):
            if not source.is_file():
                continue
            if source.suffix not in SOURCE and source.name != "Dockerfile" and folder != "packaging/debian":
                continue
            check_source(source.relative_to(root).as_posix(), source.read_text(), roles, private)
