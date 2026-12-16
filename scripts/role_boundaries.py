"""Static checks for role ownership. Compilation and contract tests still apply."""
from pathlib import Path
import re

LAYERS = ("backend/src/protocols", "frontend/src/protocols", "protocols")
DISPATCH = {"backend/src/protocols/" + name + ".rs" for name in ("mod", "config", "verification")}
SOURCE = {".rs", ".ts", ".tsx", ".js", ".mjs", ".py", ".sh", ".css", ".service"}


def production_rust(text):
    # rustfmt places the closing brace of a top-level test module in column zero.
    return re.sub(r"^#\[cfg\(test\)]\s+(?:pub )?mod \w+ \{.*?^\}", "", text,
                  flags=re.M | re.S)


def check_source(path, text, role_ids, private):
    for layer in LAYERS:
        if not path.startswith(layer + "/"):
            continue
        parts = path[len(layer) + 1:].split("/")
        protocol = parts[0]
        if len(parts) == 1:
            break
        folder = parts[1]
        for other in set(role_ids.values()) - {protocol}:
            if re.search(rf"(?:protocols(?:::|[./])|super::|\.\./){other}(?:::|[./])", text):
                raise ValueError(f"{path}: direct dependency on protocol {other}")
        if folder == "mod.rs":
            # Protocol roots only bind members of this protocol.
            if re.search(r"\b\d[\d_]*\b|(?:if|match)\s+.*role_id", text):
                raise ValueError(f"{path}: business rule in protocol registration")
        for other in role_ids:
            if folder == other or (folder == "mod.rs" and role_ids[other] == protocol):
                continue
            if parts[1:3] == ["common", "tests"] and role_ids[other] == protocol:
                if not re.search(rf"(?:from|import|require).*\b{other}\b", text):
                    continue
            if re.search(rf"\b{other}\b", text):
                raise ValueError(f"{path}: direct reference to another role {other}")
        return

    if path.endswith(".rs"):
        text = production_rust(text)
    for value in private:
        if value in text:
            raise ValueError(f"{path}: role-owned value {value}")
    # Direct forwarding can bind types, never business constants or error text.
    if path in DISPATCH:
        body = re.sub(r'#\[cfg\(feature\s*=\s*"test-(?:role|pair)"\)\]|//[^\n]*', "", text)
        if re.search(r'\b\d[\d_]*\b|"', body):
            raise ValueError(f"{path}: literal in typed role dispatch")
        return
    if path == "backend/src/api.rs":
        text = re.sub(r"^\s*\.merge\(crate::protocols::\w+::common::routes\(\)\)$", "", text, flags=re.M)
    if path != "frontend/src/pages.ts" and path != "scripts/smoke.sh":
        for protocol in set(role_ids.values()):
            if re.search(rf"\bprotocols(?:::|[./]){protocol}(?:::|[./])", text):
                raise ValueError(f"{path}: direct dependency on protocol {protocol}")
    ids = "|".join(map(re.escape, role_ids))
    if path == "frontend/src/pages.ts":
        text = re.sub(r'^import \w+ from "\./protocols/\w+/\w+/\w+";$|'
                      r'^\s*"\w+": \w+,$|^\s*pages\["\w+"\] = \w+;$|'
                      r'^\s*const \{ default: \w+ \} = await import\("\./protocols/\w+/\w+/\w+"\);$',
                      "", text, flags=re.M)
    elif path == "frontend/src/product.ts":
        text = re.sub(r'^export const defaultRole = "\w+";$', "", text, flags=re.M)
    elif path == "scripts/smoke.sh":
        text = re.sub(r'^exec bash "\$project_root/protocols/\w+/\w+/tests/smoke.sh" "\$@"$', "", text, flags=re.M)
    if re.search(rf"\b(?:{ids})\b", text) or (
        path.endswith(".rs") and re.search(r"(?:ProtocolConfig|Verification)::[A-Z]\w*\b", text)
    ):
        raise ValueError(f"{path}: concrete role dependency outside static registration")


def check_boundaries(root: Path, owners, roles, images):
    private = set()
    for manifest in roles.values():
        private.update(manifest.get("state_files", {}).values())
    for image in images.values():
        private.update((image["key"], image["reference"]))
    for folder in ("backend/src", "frontend/src", "protocols", "shared", "scripts", "packaging/debian"):
        for source in (root / folder).rglob("*"):
            if not source.is_file():
                continue
            if source.suffix not in SOURCE and source.name != "Dockerfile" and folder != "packaging/debian":
                continue
            check_source(source.relative_to(root).as_posix(), source.read_text(), owners, private)
