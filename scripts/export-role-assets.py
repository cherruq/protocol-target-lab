"""Export all runtime images from the release inventory into a new directory."""
import argparse
import hashlib
import json
import sys
import shutil
from roles import (ROOT, ROLES, IMAGES, ROLE_IMAGES, SCOPE, PROTOCOLS,
                   check, consumers, delivered_product, dockerfile_path, image_root,
                   protocol_root, role_root)
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory


def export(output: Path, selected: str | None) -> None:
    check()
    if output.exists():
        raise FileExistsError(f"Choose a fresh output directory: {output}")
    output.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=output.parent) as directory:
        stage = Path(directory)
        images = []
        sources = {"LICENSE", "product.json", "scripts/roles.py", "scripts/role_boundaries.py"}
        for image_id in [ROLE_IMAGES[selected]] if selected else IMAGES:
            spec = IMAGES[image_id]
            key, image = spec["key"], spec["reference"]
            protocol = SCOPE[image_id][0]
            common = PROTOCOLS[protocol]
            group = protocol_root(protocol).relative_to(ROOT)
            sources.add(str(group / "manifest.json"))
            for field in ("docs", "tests", "libraries"):
                sources.update(str(group / path) for path in common.get(field, []))
            if "guidance" in common:
                sources.add(str(group / common["guidance"]))
            for role_id in consumers(image_id):
                role = ROLES[role_id]
                local = ["manifest.json", "descriptions/zh-CN.json",
                         *role["worker"], *role["unit_tests"], *role["docs"], *role["tests"]]
                folder = role_root(role_id).relative_to(ROOT)
                sources.update(str(folder / path) for path in local)
                sources.update(role.get("shared_sources", []))
            dockerfile = dockerfile_path(image_id).relative_to(ROOT)
            sources.update([str(dockerfile), str(dockerfile.with_name("base-image.lock"))])
            sources.update(str(image_root(image_id).relative_to(ROOT) / path)
                           for path in spec.get("context", []))
            sources.update(spec.get("shared", []))
            labels = subprocess.check_output(
                ["docker", "image", "inspect", "--format", "{{json .Config.Labels}}", image]
            )
            subprocess.run(
                [sys.executable, "-B", ROOT / "scripts/check-deployment.py", "--image", key],
                input=labels, check=True,
            )
            archive = stage / f"{image_id}.tar"
            subprocess.run(["docker", "save", "-o", archive, image], check=True)
            with archive.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            images.append({"image_id": image_id, "role_ids": consumers(image_id), "image": image, "file": archive.name, "sha256": digest})
        records = []
        for source in sorted(sources):
            path = stage / "sources" / source
            path.parent.mkdir(parents=True, exist_ok=True)
            if source == "product.json":
                path.write_text(json.dumps(delivered_product(), indent=2) + "\n")
            else:
                shutil.copy(ROOT / source, path)
            records.append({"file": str(path.relative_to(stage)),
                            "sha256": hashlib.sha256(path.read_bytes()).hexdigest()})
        manifest = {"schema_version": 3, "images": images, "sources": records}
        (stage / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
        stage.rename(output)
    print(f"Exported {len(images)} images to {output}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--role", choices=ROLE_IMAGES)
    args = parser.parse_args()
    export(args.output, args.role)
