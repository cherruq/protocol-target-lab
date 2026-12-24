"""Regression tests for role ownership and release inputs."""
from pathlib import Path
import re
from tempfile import TemporaryDirectory
import subprocess
import sys
import unittest
from unittest.mock import patch

import roles
from role_boundaries import check_source


class Boundaries(unittest.TestCase):
    def check(self, path, source):
        check_source(path, source, {"sample_service":"sample","sample_peer":"sample","third_role":"third"}, {"sample-private.json"})

    def test_rejects_business_rules_outside_owner(self):
        cases = [
            ("backend/src/protocols/sample/common/lib.rs", "use super::sample_peer;"),
            ("frontend/src/protocols/sample/common/types.ts", 'import x from "../../third/common/x";'),
            ("backend/src/protocols/sample/sample_peer/mod.rs", "use crate::protocols::third::common;"),
            ("backend/src/protocols/verification.rs", "Self::Sample => (128 * 1024, 45),"),
            ("backend/src/testing.rs", "ProtocolConfig::Sample(c) => check(c),"),
            ("backend/src/shared/adapter.rs", "use crate::protocols::third::common;"),
            ("frontend/src/shared/adapter.ts", 'import x from "../protocols/third/common/x";'),
            ("backend/src/framework/router.rs", "use crate::protocols::sample::common;"),
            ("shared/common.py", "from protocols.third.common import helper"),
            ("packaging/debian/postrm", 'rm -f "$state/sample-private.json"'),
            ("scripts/deploy.sh", 'if [[ $role == sample_peer ]]; then run; fi'),
            ("scripts/smoke.sh", "case $role in sample_service) run ;; esac"),
            ("backend/src/api.rs", ".merge(crate::protocols::sample::common::routes())"),
            ("frontend/src/product.ts", 'export const defaultRole = "sample_peer";'),
            ("frontend/src/pages.ts", 'if (id === "sample_peer") return 45;'),
            ("backend/src/protocols/sample/sample_peer/mod.rs", "use crate::protocols::sample::sample_service;"),
            ("frontend/src/protocols/sample/sample_peer/Page.tsx", 'import x from "../sample_service/x";'),
            ("protocols/sample/sample_peer/tests/test.py", "from protocols.sample.sample_service import cases"),
        ]
        for path, source in cases:
            with self.subTest(path=path), self.assertRaises(ValueError):
                self.check(path, source)

    def test_accepts_static_bindings_transport_and_system_samples(self):
        self.check("backend/src/protocols/mod.rs", "    sample_peer::MODULE,")
        self.check("backend/src/protocols/verification.rs", "Self::Peer => sample_peer::LIMITS,")
        self.check("frontend/src/pages.ts", 'import Peer from "./protocols/sample/sample_peer/Peer";')
        self.check("frontend/src/framework/api.ts", 'fetch("http://localhost", { method: "GET" });')
        fixture = '#[cfg(test)]\nmod tests {\n    let id = "sample_peer";\n}\n'
        self.check("backend/src/docker.rs", fixture)
        with self.assertRaises(ValueError):
            self.check("backend/src/docker.rs", fixture + 'const ROLE: &str = "sample_peer";')

    def test_state_cleanup_allows_only_unique_private_files(self):
        first, second = roles.RELEASE[:2]
        for name in ["../outside.json", "/tmp/file.json", "*.json", "instances.json", "deployment-id",
                     "x.json\n", "x.json;true", "known.json"]:
            with self.subTest(name=name), patch.dict(roles.ROLES, {
                first: {"state_files": {"form": name}}, second: {"state_files": {"form": "known.json"}},
            }), self.assertRaises(ValueError):
                roles.render_postrm()
        with patch.dict(roles.ROLES, {roles.TEST[0]: {"state_files": {"fixture": "x.json"}}}):
            with self.assertRaises(ValueError):
                roles.render_postrm()

    def test_shared_css_has_no_single_role_selectors(self):
        # Check literal class names and the static prefix of template literals.
        root = roles.ROOT / "frontend/src"
        owners = {}
        for path in root.rglob("*.tsx"):
            relative = path.relative_to(root)
            role = relative.parts[2] if relative.parts[0] == "protocols" else None
            for literal, prefix in re.findall(r'className=(?:"([^"]+)"|\{\x60([^$\x60]+))', path.read_text()):
                for name in (literal or prefix).split():
                    owners.setdefault(name, set()).add(role)
        for name in set(re.findall(r"\.([a-zA-Z][\w-]+)", (root / "style.css").read_text())):
            used_by = owners.get(name, set())
            self.assertFalse(len(used_by) == 1 and None not in used_by, f".{name} belongs to {used_by}")

    def test_matrix_bindings_match_manifests_without_starting_services(self):
        subprocess.run([sys.executable, "-B", "public-tests/managed_matrix.py", "--help"],
                       cwd=roles.ROOT, check=True, stdout=subprocess.DEVNULL)

    def test_mixed_shared_and_exclusive_images(self):
        shared = dict(image_id="sample_runtime", key="SHARED", reference="sample:1")
        own = dict(image_id="private_runtime", key="PRIVATE", reference="private:1")
        group = {"sample": {"images": [shared]}}
        members = {"one": {"image_id": "sample_runtime"}, "two": {"image_id": "sample_runtime"},
                   "three": {"image": own}}
        owners = dict.fromkeys(members, "sample")
        images, _, bindings = roles.resolve_images(group, members, owners)
        self.assertEqual(len(images), 2)
        self.assertEqual(bindings["one"], bindings["two"])
        for bad in [{"image_id": "missing"}, {"image": shared}, {"image_id": "sample_runtime", "image": own},
                    {"image": {**own, "reference": "sample:1"}}]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                roles.resolve_images(group, {**members, "three": bad}, owners)
        with self.assertRaises(ValueError):
            roles.resolve_images(group, members, {**owners, "one": "third"})
        del members["one"]
        self.assertEqual(len(roles.resolve_images(group, members, owners)[0]), 2)

    def test_no_obsolete_inventory_or_role_paths(self):
        # Ignore API routes and historical OpenSpec archives.
        old_id = "|".join(map(re.escape, [*roles.ALL, "product.json"]))
        obsolete = re.compile(rf"(?<!api/)\b(?:src/roles/|roles/(?:{old_id})(?:/|\b)|workers/tls/)")
        files = [roles.ROOT / name for name in ("Makefile", "Cargo.toml", "README.md", "THIRD_PARTY_NOTICES")]
        for root in ("backend/src", "frontend/src", "frontend/tests", "protocols", "docs",
                     "scripts", "public-tests", "packaging", "openspec/specs"):
            for source in (roles.ROOT / root).rglob("*"):
                if source.suffix in {".md", ".rs", ".ts", ".tsx", ".py", ".mjs", ".json", ".sh"} or source.name == "Dockerfile":
                    files.append(source)
        for source in files:
            if source != Path(__file__).resolve():
                self.assertIsNone(obsolete.search(source.read_text()), source)

    def test_build_inputs_are_canonical_and_owned(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "data").write_text("data")
            (root / "link").symlink_to("data")
            self.assertEqual(list(roles.files(root, ["data"])), [root / "data"])
            for name in ["./data", "link", "missing", str(root / "data"), "x/../data"]:
                with self.subTest(name=name), self.assertRaises(ValueError):
                    list(roles.files(root, [name]))

    def test_protocol_delivery_requires_shared_scope(self):
        group = next(iter(roles.PROTOCOLS))
        manifest = roles.PROTOCOLS[group]
        member = next(role for role in roles.ALL if roles.OWNER[role] == group)
        with patch.dict(manifest, assets=[member + "/manifest.json"]), self.assertRaisesRegex(
                ValueError, "Misplaced shared input"):
            roles.check_delivery()

    def test_images_must_be_used_by_one_release_set(self):
        shared = dict(image_id="sample_runtime", key="SHARED", reference="sample:1")
        group = {"sample": {"images": [shared]}}
        with self.assertRaisesRegex(ValueError, "Unused image"):
            roles.resolve_images(group, {}, {})
        members = dict.fromkeys([roles.PUBLIC[0], roles.TEST[0]], {"image_id": "sample_runtime"})
        with self.assertRaisesRegex(ValueError, "release boundary"):
            roles.resolve_images(group, members, dict.fromkeys(members, "sample"))

    def test_missing_delivery_input_fails(self):
        role = next(role for role in roles.ROLES.values() if role["tests"])
        with patch.dict(role, tests=role["tests"][1:]), self.assertRaises(ValueError):
            roles.check()

    def test_rejects_single_role_shared_guidance(self):
        with patch("roles.json.loads", return_value={"entries": [
            {"id": "single", "text": "test", "section": "overview", "role_ids": roles.RELEASE[:1]}
        ]}), self.assertRaisesRegex(ValueError, "shared guidance scope"):
            roles.check_guidance()

    def test_rejects_invalid_or_mixed_shared_guidance_scope(self):
        for bad in (
            {"id": "bad_scope", "text": "test", "section": "overview", "scope": "all"},
            {
                "id": "mixed_scope",
                "text": "test",
                "section": "overview",
                "scope": "managed_services",
                "role_ids": roles.RELEASE[:2],
            },
        ):
            with self.subTest(bad=bad), patch("roles.json.loads", return_value={"entries": [bad]}), \
                 self.assertRaisesRegex(ValueError, "shared guidance scope"):
                roles.check_guidance()

    def test_build_image_requires_context_and_valid_schema(self):
        key = next(k for k, spec in roles.DEFINITIONS.items() if "build_image" in spec)
        spec = roles.DEFINITIONS[key]
        ref, dockerfile = roles.build_image_spec(key)
        self.assertEqual(ref, spec["build_image"]["reference"])
        self.assertTrue(dockerfile.is_file())
        for bad in (
            {"reference": ref},
            {"reference": spec["reference"], "dockerfile": spec["build_image"]["dockerfile"]},
            {"reference": "INVALID REF", "dockerfile": spec["build_image"]["dockerfile"]},
            {"reference": ref, "dockerfile": "image/missing.Dockerfile"},
        ):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                roles.build_image_spec(key, {**spec, "build_image": bad})
        with self.assertRaisesRegex(ValueError, "image.context"):
            roles.build_image_spec(
                key,
                {**spec, "context": [p for p in spec["context"] if p != spec["build_image"]["dockerfile"]]},
            )

    def test_helpers_require_declared_executable_worker_files_with_unique_basenames(self):
        declared = roles.helpers()
        self.assertTrue(declared)
        for rel in declared:
            self.assertTrue((roles.ROOT / rel).is_file())
        owner = next(r for r in roles.RELEASE if roles.ROLES[r].get("helpers"))
        other = next(r for r in roles.RELEASE if r != owner and roles.ROLES[r]["worker"])
        with patch.dict(roles.ROLES[owner], helpers=["docs/missing.py"]):
            with self.assertRaises(ValueError):
                roles.helpers()
        with patch.dict(roles.ROLES[owner], helpers=["../outside.py"]):
            with self.assertRaises(ValueError):
                roles.helpers()
        non_worker = roles.ROLES[owner]["unit_tests"][0]
        with patch.dict(roles.ROLES[owner], helpers=[non_worker]):
            with self.assertRaisesRegex(ValueError, "worker"):
                roles.helpers()
        dup_worker = roles.ROLES[other]["worker"][0]
        with patch.dict(roles.ROLES[other], helpers=[dup_worker]), \
             patch.dict(roles.ROLES[owner], helpers=[roles.ROLES[owner]["worker"][0]]), \
             patch("roles.os.access", return_value=True):
            # Both roles have worker/client.py -> duplicate basename rejected.
            with self.assertRaisesRegex(ValueError, "duplicate helper basename"):
                roles.helpers()

    def test_implementation_requires_non_empty_trimmed_string(self):
        roles.check_implementations()
        public_role = roles.PUBLIC[0]
        test_role = roles.TEST[0]
        public_without_impl = {k: v for k, v in roles.ROLES[public_role].items() if k != "implementation"}
        with patch.dict(roles.ROLES, {public_role: public_without_impl}):
            with self.assertRaisesRegex(ValueError, "Missing implementation"):
                roles.check_implementations()
        for bad in ("", "   ", " leading", "trailing ", None, 123, []):
            with self.subTest(role=public_role, bad=bad), \
                 patch.dict(roles.ROLES[public_role], implementation=bad), \
                 self.assertRaisesRegex(ValueError, "Invalid implementation"):
                roles.check_implementations()
            with self.subTest(role=test_role, bad=bad), \
                 patch.dict(roles.ROLES[test_role], implementation=bad), \
                 self.assertRaisesRegex(ValueError, "Invalid implementation"):
                roles.check_implementations()
        with patch.dict(roles.ROLES[test_role], implementation="Python 自实现"):
            roles.check_implementations()
