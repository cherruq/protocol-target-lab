"""Read the installed version, environment and role catalog from deploy.sh."""
import json
import sys
from roles import IMAGES, RELEASE, ROLE_IMAGES

ROLES = set(RELEASE)
IMAGE_LABELS = {image["key"]: image["labels"] for image in IMAGES.values()}


def check_image(key, labels):
    for name, version in IMAGE_LABELS[key].items():
        if not isinstance(labels, dict) or labels.get(f"io.protocol-target-lab.{name}") != version:
            consumers = [r for r, logical in ROLE_IMAGES.items() if IMAGES[logical]["key"] == key]
            raise ValueError(f"{key} requires {name}={version} for {', '.join(consumers)}")


def check(stream):
    version = stream.readline().strip().removeprefix("protocol-target-lab ")
    env, catalog = (json.loads(stream.readline())["data"] for _ in range(2))
    if not version or not env["docker_available"] or not env["docker_version"] or env["config_error"] or env["error"]:
        raise ValueError("manager configuration or Docker is unavailable")
    if not env["deployment_id"] or set(env["images"]) != set(ROLE_IMAGES):
        raise ValueError("deployment identity or image inventory is incomplete")
    if len(catalog) != len(ROLES) or {row["role_id"] for row in catalog} != ROLES:
        raise ValueError("unexpected role catalog")
    inspected = {}
    for row in catalog:
        role = row["role_id"]
        if role in ROLE_IMAGES:
            image = env["images"][role]
            logical = ROLE_IMAGES[role]
            if inspected.setdefault(logical, image) != image:
                raise ValueError(f"{role} shared runtime identity mismatch")
            if not image["available"] or not image["image_id"] or image["image"] != row["image"]:
                raise ValueError(f"{role} image unavailable")
        if row["version"] != version or row["page"] != role or not row["available"] or row["error"]:
            raise ValueError(f"{role} unavailable or version mismatch")
        if row["status"] not in {"ready", "running", "stopped", "sending", "stopping"}:
            raise ValueError(f"{role} is {row['status']}")


if __name__ == "__main__":
    try:
        if sys.argv[1:2] == ["--image"]:
            check_image(sys.argv[2], json.load(sys.stdin))
        else:
            check(sys.stdin)
    except (KeyError, ValueError, TypeError, AttributeError) as exc:
        if sys.argv[1:2] == ["--image"]:
            sys.exit(f"Image capability check failed ({exc})")
        sys.exit(f"Waiting for manager readiness ({exc})")
