"""Unit tests for RIPv1 configuration, BIRD 2 rendering, and RFC 1058 wire codec."""

from __future__ import annotations

from pathlib import Path
import struct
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
    RipWireError,
    config_sha256,
    decode_rip_packet,
    encode_rip_request,
    encode_rip_response,
    parse_bird_protocols,
    parse_bird_rip_neighbors,
    parse_bird_routes,
    render_bird_conf,
    validate_config,
)


def base_v1_config(**overrides: object) -> dict[str, object]:
    cfg: dict[str, object] = {
        "subnet_cidr": "10.240.51.0/24",
        "router_ip": "10.240.51.2",
        "peer_ip": "10.240.51.3",
        "router_id": "10.240.51.2",
        "update_time": 5,
        "timeout_time": 30,
        "advertised_routes": ["192.168.101.0/24", "192.168.102.0/24"],
    }
    cfg.update(overrides)
    return cfg


class RipV1Tests(unittest.TestCase):
    def test_valid_config_and_bird_conf_rendering(self) -> None:
        cfg = validate_config(base_v1_config(), 1)
        conf = render_bird_conf(cfg, 1, "eth1")
        self.assertIn("router id 10.240.51.2;", conf)
        self.assertIn("version 1;", conf)
        self.assertIn("version only on;", conf)
        self.assertIn("mode broadcast;", conf)
        self.assertIn("update time 5;", conf)
        self.assertIn("timeout time 30;", conf)
        self.assertIn("route 192.168.101.0/24 blackhole;", conf)
        self.assertIn("route 192.168.102.0/24 blackhole;", conf)
        self.assertNotIn("protocol kernel", conf)
        self.assertNotIn("authentication", conf)

    def test_rejects_non_classful_and_v2_auth_fields(self) -> None:
        for bad in [
            base_v1_config(advertised_routes=["10.99.1.0/26"]),
            base_v1_config(advertised_routes=["192.168.101.0/25"]),
            base_v1_config(advertised_routes=["10.240.51.0/24"]),
            base_v1_config(advertised_routes=[]),
            base_v1_config(router_ip="10.240.51.1"),
            base_v1_config(peer_ip="10.240.51.2"),
            base_v1_config(timeout_time=10, update_time=5),
            base_v1_config(subnet_cidr="8.8.8.0/24"),
            base_v1_config(subnet_cidr="10.240.51.0/024"),
            base_v1_config(subnet_cidr="10.240.51.0/+24"),
            base_v1_config(advertised_routes=["192.168.101.0/024"]),
            base_v1_config(advertised_routes=["192.168.101.0/+24"]),
            {**base_v1_config(), "auth_mode": "none"},
            {**base_v1_config(), "auth_password": "secret"},
        ]:
            with self.assertRaises(RipConfigError, msg=str(bad)):
                validate_config(bad, 1)

    def test_ripv1_wire_roundtrip_and_zero_check(self) -> None:
        req = encode_rip_request(1)
        dec_req = decode_rip_packet(req)
        self.assertEqual(dec_req["command"], CMD_REQUEST)
        self.assertEqual(dec_req["version"], 1)
        self.assertTrue(dec_req["entries"][0]["table_request"])

        resp = encode_rip_response(
            1,
            [
                {"prefix": "192.168.101.0/24", "metric": 1},
                {"prefix": "172.30.0.0/16", "metric": 2},
            ],
        )
        dec_resp = decode_rip_packet(resp)
        self.assertEqual(dec_resp["command"], CMD_RESPONSE)
        self.assertEqual(dec_resp["version"], 1)
        self.assertEqual(dec_resp["entries"][0]["prefix"], "192.168.101.0/24")
        self.assertEqual(dec_resp["entries"][0]["netmask"], "0.0.0.0")
        self.assertEqual(dec_resp["entries"][1]["prefix"], "172.30.0.0/16")

        # Non-zero netmask in RIPv1 must be rejected
        bad_v1 = struct.pack(
            "!BBHHH4s4s4sI",
            CMD_RESPONSE,
            1,
            0,
            2,
            0,
            b"\xc0\xa8\x65\x00",
            b"\xff\xff\xff\x00",
            b"\x00\x00\x00\x00",
            1,
        )
        with self.assertRaises(RipWireError):
            decode_rip_packet(bad_v1)

    def test_bird_output_parsers_and_hash_stability(self) -> None:
        h1 = config_sha256(base_v1_config(), 1)
        h2 = config_sha256(base_v1_config(), 1)
        self.assertEqual(h1, h2)
        self.assertEqual(len(h1), 64)

        routes = parse_bird_routes(
            [
                "Table master4:",
                "192.168.101.0/24     blackhole [rip_static 04:49:05.195] * (200)",
                "192.168.199.0/24     unicast [rip_lab 04:49:10.001] * (120/3)",
                "\tvia 10.240.51.3 on eth1",
            ]
        )
        self.assertEqual(len(routes), 2)
        self.assertEqual(routes[0]["source"], "static")
        self.assertEqual(routes[1]["source"], "rip")
        self.assertEqual(routes[1]["next_hop"], "10.240.51.3")
        self.assertEqual(routes[1]["metric"], 3)

        protos = parse_bird_protocols(
            [
                "Name       Proto      Table      State  Since         Info",
                "rip_lab    RIP        master4    up     04:49:05.195",
            ]
        )
        self.assertEqual(protos["rip_lab"]["state"], "up")

        nbrs = parse_bird_rip_neighbors(
            [
                "rip_lab:",
                "IP address                Interface  Metric Routes    Seen",
                "10.240.51.3               eth1            1      1   0.500",
            ]
        )
        self.assertEqual(len(nbrs), 1)
        self.assertEqual(nbrs[0]["ip"], "10.240.51.3")
        self.assertEqual(nbrs[0]["routes"], 1)

    def test_parse_bird_routes_handles_multipath_same_prefix(self) -> None:
        routes = parse_bird_routes(
            [
                "Table master4:",
                "192.168.101.0/24     blackhole [rip_static 04:49:05.195] * (200)",
                "                     unicast [rip_lab 04:49:10.001] (120/3)",
                "\tvia 10.240.51.3 on eth1",
                "192.168.102.0/24     blackhole [rip_static 04:49:05.195] * (200)",
            ]
        )
        self.assertEqual(len(routes), 3)
        self.assertEqual(routes[0]["prefix"], "192.168.101.0/24")
        self.assertEqual(routes[0]["source"], "static")
        self.assertIsNone(routes[0]["next_hop"])
        self.assertIsNone(routes[0]["interface"])
        self.assertEqual(routes[1]["prefix"], "192.168.101.0/24")
        self.assertEqual(routes[1]["source"], "rip")
        self.assertEqual(routes[1]["metric"], 3)
        self.assertEqual(routes[1]["next_hop"], "10.240.51.3")
        self.assertEqual(routes[1]["interface"], "eth1")
        self.assertEqual(routes[2]["prefix"], "192.168.102.0/24")

    def test_pick_non_colliding_prefix_succeeds_even_with_broad_routes(self) -> None:
        cfg = validate_config(
            base_v1_config(
                advertised_routes=[
                    "192.168.199.0/24",
                    "192.168.198.0/24",
                    "198.51.100.0/24",
                    "203.0.113.0/24",
                    "192.0.2.0/24",
                    "198.18.199.0/24",
                    "198.19.199.0/24",
                    "193.10.199.0/24",
                ]
            ),
            1,
        )
        picked = _pick_non_colliding_prefix(cfg, rip_version=1, start_third_octet=199)
        self.assertNotIn(picked, cfg["advertised_routes"])


if __name__ == "__main__":
    unittest.main()
