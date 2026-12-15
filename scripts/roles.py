"""Static product inventory and offline image build inputs."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

from role_boundaries import check_boundaries

ROOT = Path(__file__).resolve().parents[1]


def unique_fields(items):
    result = dict(items)
    if len(result) != len(items):
        raise ValueError("Duplicate JSON key in inventory")
    return result


PRODUCT = json.loads((ROOT / "roles/product.json").read_text(), object_pairs_hook=unique_fields)
RELEASE = PRODUCT["role_ids"]
TEST = PRODUCT["test_role_ids"]
ALL = RELEASE + TEST
ID = re.compile(r"[a-z][a-z0-9]*(_[a-z0-9]+)*")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def exact(actual, expected, context):
    actual, expected = sorted(actual), sorted(expected)
    require(actual == expected and len(set(actual)) == len(actual),
            f"{context}: {actual} differs from {expected} or contains duplicates")


def files(base, paths):
    for path in paths:
        source = base / path
        require(source.is_file() and source.resolve().is_relative_to(base)
                and not Path(path).is_absolute() and ".." not in Path(path).parts,
                f"Invalid input: {source}")
        yield source


def load_roles():
    require(RELEASE and all(ID.fullmatch(r) for r in ALL) and len(ALL) == len(set(ALL)),
            "Product role IDs must be unique lower snake_case identifiers")
    result = {}
    for role_id in ALL:
        root = ROOT / "roles" / role_id
        manifest = json.loads((root / "manifest.json").read_text(), object_pairs_hook=unique_fields)
        require(manifest["role_id"] == role_id, f"Wrong manifest for {role_id}")
        result[role_id] = manifest
    return result


ROLES = load_roles()
IMAGES = {r: ROLES[r]["image"] for r in RELEASE if "image" in ROLES[r]}


def base_image(role_id):
    base = (ROOT / "roles" / role_id / "image/base-image.lock").read_text().strip()
    require(re.fullmatch(r"\S+@sha256:[a-f0-9]{64}", base), f"Unlocked base for {role_id}")
    return base


def docs():
    yield from PRODUCT["shared_docs"]
    for role_id in RELEASE:
        for doc in ROLES[role_id]["docs"]:
            yield f"roles/{role_id}/{doc}"


def render_defaults():
    base = (ROOT / "packaging/debian/default").read_text()
    require(not re.search(r"^\s*PLAB_\w+_IMAGE\s*=", base, re.M), "Image defaults belong in role manifests")
    return base.rstrip() + "\n" + "".join(
        f"{image['key']}={image['reference']}\n" for image in IMAGES.values()
    )


def state_files():
    names = set()
    for role_id, manifest in ROLES.items():
        for key, name in manifest.get("state_files", {}).items():
            require(role_id in RELEASE and ID.fullmatch(key) and
                    re.fullmatch(r"[a-z][a-z0-9_-]*\.json", name) and
                    name != "instances.json" and name not in names,
                    f"Invalid or conflicting state file for {role_id}: {name}")
            names.add(name)
    return sorted(names)


def render_postrm():
    template = (ROOT / "packaging/debian/postrm").read_text()
    marker = "        # ROLE_STATE_CLEANUP"
    require(template.count(marker) == 1, "Missing or duplicate state cleanup marker")
    return template.replace(marker, "\n".join(
        f'        rm -f -- "$state/{name}"' for name in state_files()
    ))


def check_guidance():
    shared = json.loads((ROOT / "backend/descriptions/zh-CN.json").read_text())
    ids = set()

    def validate(entry):
        key = entry["id"]
        require(key and key not in ids and entry["text"].strip() and entry["section"] in
                {"overview", "configuration", "connection", "verification", "runtime"},
                f"Invalid or duplicate guidance: {key}")
        ids.add(key)

    for entry in shared["entries"]:
        validate(entry)
        scopes = entry["role_ids"]
        require(len(scopes) == len(set(scopes)) >= 2 and set(scopes) <= set(RELEASE),
                f"Invalid shared guidance scope: {entry['id']}")
    for role_id in RELEASE:
        local = json.loads((ROOT / "roles" / role_id / "descriptions/zh-CN.json").read_text())
        require(local, f"Empty guidance for {role_id}")
        for entry in local:
            validate(entry)
            require("role_ids" not in entry, f"Unexpected local scope: {entry['id']}")


def check():
    for layer in ("roles", "backend/src/roles", "frontend/src/roles"):
        exact((p.name for p in (ROOT / layer).iterdir() if p.is_dir()), ALL, layer)
    backend = (ROOT / "backend/src/roles/mod.rs").read_text()
    registered = re.findall(r"^\s*(\w+)::MODULE,", backend, re.M)
    require(registered == ALL, "Rust module order differs from product inventory")
    pages = (ROOT / "frontend/src/pages.ts").read_text()
    product = (ROOT / "frontend/src/product.ts").read_text()
    default = re.fullmatch(r'export const defaultRole = "(\w+)";', product.strip())
    require(default and default[1] in RELEASE, "Web default must be a released role")
    bindings = re.findall(r'^\s*"([^"]+)":\s*(\w+),', pages, re.M)
    tests = re.findall(r'pages\["([^"]+)"\]\s*=\s*(\w+)', pages)
    exact((k for k, _ in bindings), RELEASE, "Web pages")
    exact((k for k, _ in tests), TEST, "Web test pages")
    for role_id, component in bindings + tests:
        pattern = rf'\b{component}\b[^;\n]*"\./roles/{role_id}/'
        require(re.search(pattern, pages), f"Wrong component for {role_id}")
        source = (ROOT / "backend/src/roles" / role_id / "mod.rs").read_text()
        require(f'role_id: "{role_id}"' in source and f'page: "{role_id}"' in source
                and f'roles/{role_id}/manifest.json' in source,
                f"Wrong Rust binding for {role_id}")
    shipped = {ROOT / path for path in docs()} | {ROOT / "README.md"}
    for source in shipped:
        for link in re.findall(r"\]\(([^)]+)\)", source.read_text()):
            path = link.split("#", 1)[0]
            if path.endswith(".md") and "://" not in path:
                require((source.parent / path).resolve() in shipped,
                        f"Undelivered document linked from {source}: {link}")
    for name in ("shared_docs", "shared_assets", "system_tests"):
        list(files(ROOT, PRODUCT[name]))
    exact((str(p.relative_to(ROOT)) for p in (ROOT / "docs").glob("*.md")),
          PRODUCT["shared_docs"], "Shared docs")
    exact((str(p.relative_to(ROOT)) for p in (ROOT / "public-tests").glob("*") if p.is_file()),
          PRODUCT["system_tests"], "System tests")
    for role_id, manifest in ROLES.items():
        root = ROOT / "roles" / role_id
        for folder, paths in (("worker", manifest["worker"] + manifest["unit_tests"]),
                              ("docs", manifest["docs"]), ("tests", manifest["tests"])):
            list(files(root, paths))
            exact((str(p.relative_to(root)) for p in (root / folder).rglob("*")
                   if p.is_file() and "__pycache__" not in p.parts),
                  paths, str(root / folder))
        source_dir = ROOT / "backend/src/roles" / role_id
        used_keys = {key for source in source_dir.rglob("*.rs")
                     for key in re.findall(r'\.state_files\["(\w+)"\]', source.read_text())}
        exact(used_keys, manifest.get("state_files", {}), f"Private state of {role_id}")
        if "matrix" in manifest:
            require(manifest["matrix"] in manifest["tests"], f"Missing matrix: {role_id}")
        require(set(manifest.get("shared_sources", [])) <= set(PRODUCT["shared_assets"]),
                f"Undeclared shared sources for {role_id}")
        image_inputs = {"image/Dockerfile", "image/base-image.lock"} if "image" in manifest else set()
        image_inputs.update(p for p in manifest.get("image", {}).get("context", []) if p.startswith("image/"))
        exact((str(p.relative_to(root)) for p in (root / "image").rglob("*") if p.is_file()),
              image_inputs, f"Image inputs for {role_id}")
        if role_id in TEST:
            require("image" not in manifest, f"Unexpected release image for {role_id}")
            continue
        require(f"roles/{role_id}/descriptions/zh-CN.json" in
                (ROOT / "backend/src/roles" / role_id / "mod.rs").read_text(),
                f"Wrong guidance binding for {role_id}")
        if role_id not in IMAGES:
            continue
        image = IMAGES[role_id]
        require(re.fullmatch(r"PLAB_[A-Z0-9_]+_IMAGE", image["key"]) and
                re.fullmatch(r"[a-z0-9][a-zA-Z0-9_.:/@-]*", image["reference"]),
                f"Invalid image settings for {role_id}")
        dockerfile = (root / "image/Dockerfile").read_text()
        require(image["labels"] and all(f'io.protocol-target-lab.{k}="{v}"' in dockerfile
                                        for k, v in image["labels"].items()),
                f"Image capabilities differ for {role_id}")
        require("ARG BASE_IMAGE=" + base_image(role_id) in dockerfile,
                f"Base image differs for {role_id}")
        list(files(root, image.get("context", []) + ["descriptions/zh-CN.json"]))
        require(set(image.get("shared", [])) <= set(PRODUCT["shared_assets"]),
                f"Undeclared shared inputs for {role_id}")
    for field in ("key", "reference"):
        require(len({i[field] for i in IMAGES.values()}) == len(IMAGES), f"Duplicate image {field}")
    render_defaults()
    render_postrm()
    check_guidance()
    check_boundaries(ROOT, ROLES)


def build(role_id):
    root = ROOT / "roles" / role_id
    image = IMAGES[role_id]
    base = base_image(role_id)
    subprocess.run(["docker", "image", "inspect", base], stdout=subprocess.DEVNULL, check=True)
    with TemporaryDirectory() as directory:
        context = Path(directory)
        local = ["image/Dockerfile", *image.get("context", [])]
        if "binary" in image:
            binary = image["binary"]
            path = os.getenv(image["binary_env"], ROOT / ".local/build/ubuntu24/target/release" / binary)
            require(os.access(path, os.X_OK), f"Missing executable: {path}")
            shutil.copy(path, context / binary)
        else:
            local.extend(ROLES[role_id]["worker"])
        for path in [*files(root, local), *files(ROOT, image.get("shared", []))]:
            target = context / path.relative_to(ROOT)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(path, target)
        subprocess.run(["docker", "build", "--network=none", "--pull=false",
                        "--build-arg", "BASE_IMAGE=" + base, "--tag", image["reference"],
                        "-f", context / root.relative_to(ROOT) / "image/Dockerfile", context], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["check", "render-defaults", "render-postrm", "defaults", "docs", "bases", "build", "test", "binary"])
    parser.add_argument("target", nargs="?")
    args = parser.parse_args()
    check()
    if args.action == "render-defaults":
        print(render_defaults(), end="")
    elif args.action == "render-postrm":
        print(render_postrm(), end="")
    elif args.action == "defaults":
        defaults = sys.stdin.read()
        require(defaults.rstrip() == render_defaults().rstrip(),
                "Package defaults differ from the release inputs")
        for image in IMAGES.values():
            print(image["key"] + "=" + image["reference"])
    elif args.action == "docs":
        print(*docs(), sep="\n")
    elif args.action == "bases":
        print(*sorted({base_image(r) for r in IMAGES}), sep="\n")
    elif args.action == "build":
        for role_id in [args.target] if args.target else IMAGES:
            build(role_id)
    elif args.action == "test":
        for role_id in RELEASE:
            for path in ROLES[role_id]["unit_tests"]:
                test = ROOT / "roles" / role_id / path
                subprocess.run([sys.executable, "-B", "-m", "unittest", "discover",
                                "-s", test.parent, "-p", test.name], check=True)
    elif args.action == "binary":
        binary = sys.stdin.buffer.read() if args.target == "-" else Path(args.target).read_bytes()
        for role_id in ALL:
            manifest = ROOT / "roles" / role_id / "manifest.json"
            require((manifest.read_bytes() in binary) == (role_id in RELEASE),
                    f"Wrong binary role set or stale manifest: {role_id}")


if __name__ == "__main__":
    main()
