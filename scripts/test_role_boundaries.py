"""Regression tests for role ownership and release inputs."""
import re
import subprocess
import sys
import unittest
from unittest.mock import patch

import roles
from role_boundaries import check_source


class Boundaries(unittest.TestCase):
    def check(self, path, source):
        check_source(path, source, ["sample_service", "sample_peer"], {"sample-private.json"})

    def test_rejects_business_rules_outside_owner(self):
        cases = [
            ("backend/src/roles/verification.rs", "Self::Sample => (128 * 1024, 45),"),
            ("backend/src/testing.rs", "ProtocolConfig::Sample(c) => check(c),"),
            ("packaging/debian/postrm", 'rm -f "$state/sample-private.json"'),
            ("scripts/deploy.sh", 'if [[ $role == sample_peer ]]; then run; fi'),
            ("scripts/smoke.sh", "case $role in sample_service) run ;; esac"),
            ("frontend/src/pages.ts", 'if (id === "sample_peer") return 45;'),
            ("backend/src/roles/sample_peer/mod.rs", "use crate::roles::sample_service;"),
            ("frontend/src/roles/sample_peer/Page.tsx", 'import x from "../sample_service/x";'),
            ("roles/sample_peer/tests/test.py", "from roles.sample_service import cases"),
        ]
        for path, source in cases:
            with self.subTest(path=path), self.assertRaises(ValueError):
                self.check(path, source)

    def test_accepts_static_bindings_transport_and_system_samples(self):
        self.check("backend/src/roles/mod.rs", "    sample_peer::MODULE,")
        self.check("backend/src/roles/verification.rs", "Self::Peer => sample_peer::LIMITS,")
        self.check("frontend/src/pages.ts", 'import Peer from "./roles/sample_peer/Peer";')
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
            role = relative.parts[1] if relative.parts[0] == "roles" else None
            for literal, prefix in re.findall(r'className=(?:"([^"]+)"|\{\x60([^$\x60]+))', path.read_text()):
                for name in (literal or prefix).split():
                    owners.setdefault(name, set()).add(role)
        for name in set(re.findall(r"\.([a-zA-Z][\w-]+)", (root / "style.css").read_text())):
            used_by = owners.get(name, set())
            self.assertFalse(len(used_by) == 1 and None not in used_by, f".{name} belongs to {used_by}")

    def test_matrix_bindings_match_manifests_without_starting_services(self):
        subprocess.run([sys.executable, "-B", "public-tests/managed_matrix.py", "--help"],
                       cwd=roles.ROOT, check=True, stdout=subprocess.DEVNULL)

    def test_missing_delivery_input_fails(self):
        role = next(role for role in roles.ROLES.values() if role["tests"])
        with patch.dict(role, tests=role["tests"][1:]), self.assertRaises(ValueError):
            roles.check()

    def test_rejects_single_role_shared_guidance(self):
        with patch("roles.json.loads", return_value={"entries": [
            {"id": "single", "text": "test", "section": "overview", "role_ids": roles.RELEASE[:1]}
        ]}), self.assertRaisesRegex(ValueError, "shared guidance scope"):
            roles.check_guidance()
