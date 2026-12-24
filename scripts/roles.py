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


PRODUCT = json.loads((ROOT / "product.json").read_text(), object_pairs_hook=unique_fields)
PUBLIC = [row["role_id"] for row in PRODUCT["roles"]]
TEST = [row["role_id"] for row in PRODUCT["test_roles"]]
ALL = PUBLIC + TEST
OWNER = {row["role_id"]: row["protocol"] for row in PRODUCT["roles"] + PRODUCT["test_roles"]}
PAIR = os.environ.get("PLAB_TEST_PAIR") == "1"
RELEASE = PUBLIC + [r for r in TEST if PAIR and OWNER[r] == "test_pair"]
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
        require(source.is_file() and source.resolve() == source
                and not Path(path).is_absolute() and ".." not in Path(path).parts and str(Path(path)) == path,
                f"Invalid input: {source}")
        yield source


def protocol_root(protocol):
    return ROOT / "protocols" / protocol


def role_root(role):
    return protocol_root(OWNER[role]) / role


def read_manifest(root, field, name):
    path, = files(root, ["manifest.json"])
    data = json.loads(path.read_text(), object_pairs_hook=unique_fields)
    require(data[field] == name, f"Wrong {field} binding in {path}")
    return data


require(PUBLIC and len(set(ALL)) == len(ALL) and
        all(ID.fullmatch(x) for x in [*ALL, *OWNER.values()]) and "common" not in ALL,
        "Invalid product identifiers")
PROTOCOLS = {g: read_manifest(protocol_root(g), "protocol", g)
             for g in dict.fromkeys(OWNER.values())}
ROLES = {r: read_manifest(role_root(r), "role_id", r) for r in ALL}


def resolve_images(protocols, roles, owners):
    images, scope, bindings = {}, {}, {}

    def define(spec, protocol, role=None):
        key = spec["image_id"]
        require(ID.fullmatch(key) and key not in images, f"Duplicate or invalid image ID: {key}")
        images[key] = spec
        scope[key] = (protocol, role)
        if role:
            bindings[role] = key

    for name, protocol in protocols.items():
        for spec in protocol.get("images", []):
            define(spec, name)
    for role, manifest in roles.items():
        if "image" in manifest:
            require("image_id" not in manifest, f"Ambiguous image for {role}")
            define(manifest["image"], owners[role], role)
        elif "image_id" in manifest:
            key = manifest["image_id"]
            require(scope.get(key) == (owners[role], None), f"Unknown or foreign image for {role}")
            bindings[role] = key
    for field in ("key", "reference"):
        require(len({i[field] for i in images.values()}) == len(images), f"Duplicate image {field}")
    for key in images:
        users = [r for r in roles if bindings.get(r) == key]
        require(users, f"Unused image: {key}")
        require(len({r in TEST for r in users}) == 1, f"Test image crosses release boundary: {key}")
    return images, scope, bindings


DEFINITIONS, SCOPE, BINDINGS = resolve_images(PROTOCOLS, ROLES, OWNER)
ROLE_IMAGES = {r: BINDINGS[r] for r in RELEASE if r in BINDINGS}
IMAGES = {key: DEFINITIONS[key] for key in ROLE_IMAGES.values()}


def consumers(key):
    return [role for role in ALL if BINDINGS.get(role) == key]


def image_root(key):
    protocol, role = SCOPE[key]
    return role_root(role) if role else protocol_root(protocol) / "common"


def dockerfile_path(key):
    protocol, role = SCOPE[key]
    if role:
        return role_root(role) / "image/Dockerfile"
    name = DEFINITIONS[key]["dockerfile"]
    path, = files(protocol_root(protocol), [name])
    require(path.resolve().is_relative_to(image_root(key)) and path.name == "Dockerfile",
            f"Invalid Dockerfile for {key}")
    return path


def base_image(key):
    base = dockerfile_path(key).with_name("base-image.lock").read_text().strip()
    require(re.fullmatch(r"\S+@sha256:[a-f0-9]{64}", base), f"Unlocked base for {key}")
    return base


def build_image_spec(key, image=None):
    spec = (DEFINITIONS[key] if image is None else image).get("build_image")
    if spec is None:
        return None
    require(isinstance(spec, dict) and set(spec) == {"reference", "dockerfile"},
            f"Invalid build_image declaration for {key}")
    reference = spec["reference"]
    require(re.fullmatch(r"[a-z0-9][a-zA-Z0-9_.:/@-]*", reference)
            and reference != (DEFINITIONS[key] if image is None else image)["reference"],
            f"Invalid build_image reference for {key}")
    context = (DEFINITIONS[key] if image is None else image).get("context", [])
    require(spec["dockerfile"] in context,
            f"build_image dockerfile must be listed in image.context for {key}")
    dockerfile, = files(image_root(key), [spec["dockerfile"]])
    return reference, dockerfile


def docs():
    yield from PRODUCT["shared_docs"]
    for g in dict.fromkeys(OWNER[r] for r in RELEASE):
        for doc in PROTOCOLS[g].get("docs", []):
            yield f"protocols/{g}/{doc}"
    for role_id in RELEASE:
        for doc in ROLES[role_id]["docs"]:
            yield f"protocols/{OWNER[role_id]}/{role_id}/{doc}"


def delivered_product():
    return {k: v for k, v in PRODUCT.items() if k not in ("test_roles", "system_tests")} | {
        "roles": [dict(protocol=OWNER[r], role_id=r) for r in RELEASE]
    }


def shared_sources(protocol):
    return [f"protocols/{protocol}/{name}" for name in PROTOCOLS[protocol].get("assets", [])]


def helpers():
    seen = {}
    for role_id in RELEASE:
        manifest = ROLES[role_id]
        declared = manifest.get("helpers", [])
        require(isinstance(declared, list), f"Invalid helpers declaration for {role_id}")
        root = role_root(role_id)
        for path in files(root, declared):
            rel = str(path.relative_to(root))
            require(rel in manifest["worker"], f"Helper must be declared in worker for {role_id}: {rel}")
            require(os.access(path, os.X_OK), f"Helper must be executable for {role_id}: {path}")
            name = path.name
            require(re.fullmatch(r"[a-z][a-z0-9_.-]*", name) and name not in seen,
                    f"Invalid or duplicate helper basename: {name}")
            seen[name] = path.relative_to(ROOT).as_posix()
    return [seen[name] for name in sorted(seen)]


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
            require(role_id in PUBLIC and ID.fullmatch(key) and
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
        if "scope" in entry:
            require(
                entry["scope"] == "managed_services" and "role_ids" not in entry,
                f"Invalid shared guidance scope: {entry['id']}",
            )
            require(
                len(PUBLIC) >= 2 and len({OWNER[r] for r in PUBLIC}) >= 2,
                f"Invalid shared guidance scope: {entry['id']}",
            )
            continue
        scopes = entry["role_ids"]
        require(len(scopes) == len(set(scopes)) >= 2 and set(scopes) <= set(PUBLIC) and
                len({OWNER[r] for r in scopes}) >= 2,
                f"Invalid shared guidance scope: {entry['id']}")
    for g, protocol in PROTOCOLS.items():
        if "guidance" in protocol:
            path, = files(protocol_root(g), [protocol["guidance"]])
            for entry in json.loads(path.read_text()):
                validate(entry)
                scopes = entry["role_ids"]
                require(len(set(scopes)) == len(scopes) >= 2 and
                        all(OWNER.get(r) == g for r in scopes), f"Invalid guidance for {g}")
    for role_id in ALL:
        if role_id in TEST and role_id not in BINDINGS:
            continue
        local = json.loads((role_root(role_id) / "descriptions/zh-CN.json").read_text())
        require(local, f"Empty guidance for {role_id}")
        for entry in local:
            validate(entry)
            require("role_ids" not in entry, f"Unexpected local scope: {entry['id']}")


def check_implementations():
    for role_id, manifest in ROLES.items():
        if "implementation" not in manifest:
            require(role_id not in PUBLIC, f"Missing implementation for {role_id}")
            continue
        value = manifest["implementation"]
        require(
            isinstance(value, str) and bool(value) and value == value.strip(),
            f"Invalid implementation for {role_id}",
        )


def check():
    for layer in ("protocols", "backend/src/protocols", "frontend/src/protocols"):
        base = ROOT / layer
        require(not (base.parent / "roles").exists(), f"Obsolete role tree next to {base}")
        exact((p.name for p in base.iterdir() if p.is_dir()), PROTOCOLS, layer)
        for protocol in PROTOCOLS:
            directory = base / protocol
            exact((p.name for p in directory.iterdir() if p.is_dir() and p.name != "common"),
                  (r for r in ALL if OWNER[r] == protocol), str(directory))
    for g, manifest in PROTOCOLS.items():
        binding = (ROOT / "backend/src/protocols" / g / "mod.rs").read_text()
        require(f"protocols/{g}/manifest.json" in binding, f"Wrong protocol binding for {g}")
        if "guidance" in manifest:
            require(manifest["guidance"].startswith("common/") and
                    f'protocols/{g}/{manifest["guidance"]}' in binding,
                    f"Wrong protocol guidance binding for {g}")
    backend = (ROOT / "backend/src/protocols/mod.rs").read_text()
    registered = re.findall(r"^\s*(\w+)::(\w+)::MODULE,", backend, re.M)
    require(registered == [(OWNER[r], r) for r in ALL], "Rust module order differs from inventory")
    pages = (ROOT / "frontend/src/pages.ts").read_text()
    product = (ROOT / "frontend/src/product.ts").read_text()
    require('from "../../product.json"' in product and "product.roles[0].role_id" in product,
            "Web default must come from product.json")
    bindings = re.findall(r'^\s*"([^"]+)":\s*(\w+),', pages, re.M)
    tests = re.findall(r'pages\["([^"]+)"\]\s*=\s*(\w+)', pages)
    exact((k for k, _ in bindings), PUBLIC, "Web pages")
    exact((k for k, _ in tests), TEST, "Web test pages")
    for role_id, component in bindings + tests:
        pattern = rf'\b{component}\b[^;\n]*"\./protocols/{OWNER[role_id]}/{role_id}/'
        require(re.search(pattern, pages), f"Wrong component for {role_id}")
        source = (ROOT / "backend/src/protocols" / OWNER[role_id] / role_id / "mod.rs").read_text()
        require(f'role_id: "{role_id}"' in source and f'page: "{role_id}"' in source
                and f'protocol: "{OWNER[role_id]}"' in source and "protocol: &super::PROTOCOL" in source
                and f'protocols/{OWNER[role_id]}/{role_id}/manifest.json' in source,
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
        root = role_root(role_id)
        for folder, paths in (("worker", manifest["worker"] + manifest["unit_tests"]),
                              ("docs", manifest["docs"]), ("tests", manifest["tests"])):
            list(files(root, paths))
            exact((str(p.relative_to(root)) for p in (root / folder).rglob("*")
                   if p.is_file() and "__pycache__" not in p.parts),
                  paths, str(root / folder))
        source_dir = ROOT / "backend/src/protocols" / OWNER[role_id] / role_id
        used_keys = {key for source in source_dir.rglob("*.rs")
                     for key in re.findall(r'\.state_files\["(\w+)"\]', source.read_text())}
        exact(used_keys, manifest.get("state_files", {}), f"Private state of {role_id}")
        if "matrix" in manifest:
            require(manifest["matrix"] in manifest["tests"], f"Missing matrix: {role_id}")
        allowed = set(PRODUCT["shared_assets"] + shared_sources(OWNER[role_id]))
        require(set(manifest.get("shared_sources", [])) <= allowed, f"Undeclared sources for {role_id}")
        if role_id in BINDINGS or role_id in PUBLIC:
            require(f"protocols/{OWNER[role_id]}/{role_id}/descriptions/zh-CN.json" in
                    (source_dir / "mod.rs").read_text(), f"Wrong guidance binding for {role_id}")
    for key, image in DEFINITIONS.items():
        root = image_root(key)
        require(re.fullmatch(r"PLAB_[A-Z0-9_]+_IMAGE", image["key"]) and
                re.fullmatch(r"[a-z0-9][a-zA-Z0-9_.:/@-]*", image["reference"]),
                f"Invalid image settings for {key}")
        dockerfile = dockerfile_path(key).read_text()
        require(image["labels"] and all(f'io.protocol-target-lab.{k}="{v}"' in dockerfile
                                        for k, v in image["labels"].items()),
                f"Image capabilities differ for {key}")
        require("ARG BASE_IMAGE=" + base_image(key) in dockerfile, f"Base image differs for {key}")
        builder = build_image_spec(key, image)
        if builder is not None:
            builder_ref, builder_df = builder
            require("ARG BASE_IMAGE=" + base_image(key) in builder_df.read_text(),
                    f"Builder base image differs for {key}")
            require("ARG BUILD_IMAGE=" + builder_ref in dockerfile,
                    f"Runtime Dockerfile missing ARG BUILD_IMAGE={builder_ref} for {key}")
        list(files(root, image.get("context", [])))
        allowed = set(PRODUCT["shared_assets"] + shared_sources(SCOPE[key][0]))
        require(set(image.get("shared", [])) <= allowed, f"Undeclared shared inputs for {key}")
    check_implementations()
    check_delivery()
    helpers()
    render_defaults()
    render_postrm()
    check_guidance()
    check_boundaries(ROOT, OWNER, ROLES, DEFINITIONS)


def check_delivery():
    for name, protocol in PROTOCOLS.items():
        root = protocol_root(name)
        expected = {"manifest.json"}
        for field in ("assets", "docs", "tests", "libraries"):
            for path in files(root, protocol.get(field, [])):
                require(path.is_relative_to(root / "common"), f"Misplaced shared input: {path}")
                expected.add(str(path.relative_to(root)))
        if "guidance" in protocol:
            expected.add(protocol["guidance"])
        for r in (r for r in ALL if OWNER[r] == name):
            expected.add(f"{r}/manifest.json")
            if r in BINDINGS or r in PUBLIC:
                expected.add(f"{r}/descriptions/zh-CN.json")
            for field in ("worker", "unit_tests", "tests", "docs"):
                expected.update(f"{r}/{file}" for file in ROLES[r][field])
        for key, spec in DEFINITIONS.items():
            if SCOPE[key][0] == name:
                dockerfile = dockerfile_path(key)
                for path in (dockerfile, dockerfile.with_name("base-image.lock"),
                             *files(image_root(key), spec.get("context", []))):
                    expected.add(str(path.relative_to(root)))
        exact((str(p.relative_to(root)) for p in root.rglob("*")
               if p.is_file() and "__pycache__" not in p.parts), expected, name)


def build_builders(keys):
    built = set()
    for key in keys:
        builder = build_image_spec(key)
        if builder is None:
            continue
        reference, builder_df = builder
        if reference in built:
            continue
        base = base_image(key)
        subprocess.run(["docker", "image", "inspect", base], stdout=subprocess.DEVNULL, check=True)
        with TemporaryDirectory() as directory:
            subprocess.run(
                ["docker", "build", "--pull=false", "--build-arg", "BASE_IMAGE=" + base,
                 "--tag", reference, "-f", builder_df, directory],
                check=True,
            )
        built.add(reference)


def build(key):
    root = image_root(key)
    image = IMAGES[key]
    base = base_image(key)
    subprocess.run(["docker", "image", "inspect", base], stdout=subprocess.DEVNULL, check=True)
    build_args = ["--build-arg", "BASE_IMAGE=" + base]
    builder = build_image_spec(key)
    if builder is not None:
        builder_ref, _ = builder
        subprocess.run(["docker", "image", "inspect", builder_ref], stdout=subprocess.DEVNULL, check=True)
        build_args.extend(["--build-arg", "BUILD_IMAGE=" + builder_ref])
    with TemporaryDirectory() as directory:
        context = Path(directory)
        local = [dockerfile_path(key), *files(root, image.get("context", []))]
        if "binary" in image:
            binary = image["binary"]
            path = os.getenv(image["binary_env"], ROOT / ".local/build/ubuntu24/target/release" / binary)
            require(os.access(path, os.X_OK), f"Missing executable: {path}")
            shutil.copy(path, context / binary)
        else:
            for role in consumers(key):
                local.extend(files(role_root(role), ROLES[role]["worker"]))
        for path in [*local, *files(ROOT, image.get("shared", []))]:
            target = context / path.relative_to(ROOT)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(path, target)
        subprocess.run(["docker", "build", "--network=none", "--pull=false",
                        *build_args, "--tag", image["reference"],
                        "-f", context / dockerfile_path(key).relative_to(ROOT), context], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["check", "product", "roles", "helpers", "render-defaults", "render-postrm", "defaults", "docs", "bases", "builders", "build-builders", "build", "test", "smoke", "binary"])
    parser.add_argument("target", nargs="?")
    args = parser.parse_args()
    check()
    if args.action == "product":
        print(json.dumps(delivered_product(), indent=2))
    elif args.action == "roles":
        print(", ".join(RELEASE))
    elif args.action == "helpers":
        items = helpers()
        if items:
            print(*items, sep="\n")
    elif args.action == "render-defaults":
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
    elif args.action == "builders":
        refs = sorted({spec[0] for key in IMAGES if (spec := build_image_spec(key)) is not None})
        if refs:
            print(*refs, sep="\n")
    elif args.action == "build-builders":
        build_builders([ROLE_IMAGES[args.target]] if args.target else list(IMAGES))
    elif args.action == "build":
        for key in [ROLE_IMAGES[args.target]] if args.target else IMAGES:
            build(key)
    elif args.action == "test":
        for role_id in RELEASE:
            for path in ROLES[role_id]["unit_tests"]:
                test = role_root(role_id) / path
                subprocess.run([sys.executable, "-B", "-m", "unittest", "discover",
                                "-s", test.parent, "-p", test.name], check=True)
    elif args.action == "smoke":
        targets = [args.target] if args.target else [r for r in RELEASE if "tests/smoke.sh" in ROLES[r]["tests"]]
        require(targets, "No smoke tests registered")
        for role_id in targets:
            require(role_id in RELEASE and "tests/smoke.sh" in ROLES[role_id]["tests"],
                    f"No smoke test registered for {role_id}")
            subprocess.run(["bash", str(role_root(role_id) / "tests/smoke.sh")], check=True)
    elif args.action == "binary":
        binary = sys.stdin.buffer.read() if args.target == "-" else Path(args.target).read_bytes()
        for g in PROTOCOLS:
            require(((protocol_root(g) / "manifest.json").read_bytes() in binary) ==
                    any(OWNER[r] == g for r in RELEASE), f"Wrong binary protocol: {g}")
        for role_id in ALL:
            manifest = role_root(role_id) / "manifest.json"
            require((manifest.read_bytes() in binary) == (role_id in RELEASE),
                    f"Wrong binary role set or stale manifest: {role_id}")


if __name__ == "__main__":
    main()
