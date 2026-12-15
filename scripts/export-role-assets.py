"""Export all runtime images from the release inventory into a new directory."""
import argparse
import hashlib
import json
import sys
import shutil
from roles import ROOT, ROLES, IMAGES, check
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
        sources = {"LICENSE", "roles/product.json", "scripts/roles.py", "scripts/role_boundaries.py"}
        for role_id in [selected] if selected else IMAGES:
            spec = IMAGES[role_id]
            key, image = spec["key"], spec["reference"]
            role = ROLES[role_id]
            local = ["manifest.json", "descriptions/zh-CN.json", "image/base-image.lock", "image/Dockerfile",
                     *role["worker"], *role["unit_tests"], *role["docs"], *role["tests"],
                     *spec.get("context", [])]
            sources.update(f"roles/{role_id}/{path}" for path in local)
            sources.update(spec.get("shared", []))
            sources.update(role.get("shared_sources", []))
            labels = subprocess.check_output(
                ["docker", "image", "inspect", "--format", "{{json .Config.Labels}}", image]
            )
            subprocess.run(
                [sys.executable, "-B", ROOT / "scripts/check-deployment.py", "--image", key],
                input=labels, check=True,
            )
            archive = stage / f"{role_id}.tar"
            subprocess.run(["docker", "save", "-o", archive, image], check=True)
            with archive.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            images.append({"role_id": role_id, "image": image, "file": archive.name, "sha256": digest})
        records = []
        for source in sorted(sources):
            path = stage / "sources" / source
            path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / source, path)
            records.append({"file": str(path.relative_to(stage)),
                            "sha256": hashlib.sha256(path.read_bytes()).hexdigest()})
        manifest = {"schema_version": 2, "images": images, "sources": records}
        (stage / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
        stage.rename(output)
    print(f"Exported {len(images)} images to {output}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--role", choices=IMAGES)
    args = parser.parse_args()
    export(args.output, args.role)
