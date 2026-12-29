"""Unit tests for RIPv2 configuration, BIRD 2 rendering, and RFC 2453 wire codec."""

from __future__ import annotations

from pathlib import Path
import sys
import unittest

_PROTOCOL_ROOT = Path(__file__).resolve().parents[2]
_COMMON_LIB = _PROTOCOL_ROOT / "common" / "lib"
if str(_COMMON_LIB) not in sys.path:
    sys.path.insert(0, str(_COMMON_LIB))

from rip_verify import _pick_non_colliding_prefix
from rip_wire import (
    CMD_REQUEST,
    CMD_RESPONSE,
    RipConfigError,
    config_sha256,
    decode_rip_packet,
    encode_rip_request,
    encode_rip_response,
    render_bird_conf,
    validate_config,
)


def base_v2_config(**overrides: object) -> dict[str, object]:
    cfg: dict[str, object] = {
        "subnet_cidr": "10.240.52.0/24",
        "router_ip": "10.240.52.2",
        "peer_ip": "10.240.52.3",
        "router_id": "10.240.52.2",
        "update_time": 5,
        "timeout_time": 30,
        "advertised_routes": ["192.168.201.0/24", "10.99.1.0/26"],
        "auth_mode": "none",
        "auth_password": "labripv2",
    }
    cfg.update(overrides)
    return cfg


class RipV2Tests(unittest.TestCase):
    def test_valid_config_and_bird_conf_rendering_with_and_without_auth(self) -> None:
        cfg_none = validate_config(base_v2_config(), 2)
        conf_none = render_bird_conf(cfg_none, 2, "eth1")
        self.assertIn("version 2;", conf_none)
        self.assertIn("version only on;", conf_none)
        self.assertIn("mode multicast;", conf_none)
        self.assertIn("authentication none;", conf_none)
        self.assertIn("route 10.99.1.0/26 blackhole;", conf_none)
        self.assertNotIn("protocol kernel", conf_none)
        self.assertNotIn("password", conf_none)

        cfg_auth = validate_config(base_v2_config(auth_mode="plaintext", auth_password="S3cret!Pass"), 2)
        conf_auth = render_bird_conf(cfg_auth, 2, "eth1")
        self.assertIn("authentication plaintext;", conf_auth)
        self.assertIn('password "S3cret!Pass";', conf_auth)

    def test_rejects_invalid_v2_fields_and_unsafe_passwords(self) -> None:
        for bad in [
            base_v2_config(auth_mode="md5"),
            base_v2_config(auth_password=""),
            base_v2_config(auth_password="a" * 17),
            base_v2_config(auth_password="has space"),
            base_v2_config(auth_password='bad"quote'),
            base_v2_config(auth_password="bad;semi"),
            base_v2_config(auth_password="bad\\slash"),
            base_v2_config(advertised_routes=["10.99.1.1/26"]),
            base_v2_config(advertised_routes=["10.99.1.0/31"]),
            base_v2_config(advertised_routes=["10.240.52.0/24"]),
            base_v2_config(subnet_cidr="10.240.52.0/024"),
            base_v2_config(subnet_cidr="10.240.52.0/+24"),
            base_v2_config(advertised_routes=["10.99.1.0/026"]),
            base_v2_config(advertised_routes=["10.99.1.0/+26"]),
            {**base_v2_config(), "unknown": True},
        ]:
            with self.assertRaises(RipConfigError, msg=str(bad)):
                validate_config(bad, 2)

    def test_ripv2_vlsm_and_auth_redaction_on_decode(self) -> None:
        req = encode_rip_request(2, auth_password="Secret123")
        dec_req = decode_rip_packet(req)
        self.assertEqual(dec_req["command"], CMD_REQUEST)
        self.assertEqual(dec_req["version"], 2)
        self.assertTrue(dec_req["auth_present"])
        self.assertEqual(dec_req["auth_type"], "plaintext")
        self.assertNotIn("Secret123", repr(dec_req))

        resp = encode_rip_response(
            2,
            [{"prefix": "10.99.1.0/26", "metric": 2, "next_hop": "10.240.52.3"}],
            auth_password="Secret123",
        )
        dec_resp = decode_rip_packet(resp)
        self.assertEqual(dec_resp["command"], CMD_RESPONSE)
        self.assertEqual(dec_resp["version"], 2)
        self.assertTrue(dec_resp["auth_present"])
        self.assertEqual(dec_resp["entries"][0]["prefix"], "10.99.1.0/26")
        self.assertEqual(dec_resp["entries"][0]["netmask"], "255.255.255.192")
        self.assertEqual(dec_resp["entries"][0]["next_hop"], "10.240.52.3")
        self.assertNotIn("Secret123", repr(dec_resp))

    def test_config_sha256_reflects_auth_changes(self) -> None:
        h1 = config_sha256(base_v2_config(auth_mode="none"), 2)
        h2 = config_sha256(base_v2_config(auth_mode="plaintext", auth_password="pass1"), 2)
        h3 = config_sha256(base_v2_config(auth_mode="plaintext", auth_password="pass2"), 2)
        self.assertEqual(len({h1, h2, h3}), 3)

    def test_pick_non_colliding_prefix_handles_covering_supernets(self) -> None:
        import ipaddress

        for routes in (
            ["10.99.0.0/16"],
            ["10.0.0.0/8"],
            [
                "10.99.0.0/16",
                "100.0.0.0/8",
                "172.0.0.0/8",
                "192.0.0.0/8",
                "198.0.0.0/8",
                "203.0.0.0/8",
                "193.0.0.0/8",
                "194.0.0.0/8",
            ],
        ):
            cfg = validate_config(
                base_v2_config(
                    subnet_cidr="172.16.52.0/24" if "10.0.0.0/8" in routes else "10.240.52.0/24",
                    router_ip="172.16.52.2" if "10.0.0.0/8" in routes else "10.240.52.2",
                    peer_ip="172.16.52.3" if "10.0.0.0/8" in routes else "10.240.52.3",
                    router_id="172.16.52.2" if "10.0.0.0/8" in routes else "10.240.52.2",
                    advertised_routes=routes,
                ),
                2,
            )
            picked = ipaddress.IPv4Network(
                _pick_non_colliding_prefix(cfg, rip_version=2, start_third_octet=199)
            )
            self.assertFalse(picked.overlaps(ipaddress.IPv4Network(cfg["subnet_cidr"])))
            for r in cfg["advertised_routes"]:
                self.assertFalse(picked.overlaps(ipaddress.IPv4Network(r)), (picked, r))


if __name__ == "__main__":
    unittest.main()
