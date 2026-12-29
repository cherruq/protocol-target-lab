#!/usr/bin/env python3
"""Unit tests for DHCP Server wire codec, config validation, dnsmasq rendering, and lease parsing."""

from __future__ import annotations

import unittest

from dhcp_wire import (
    BOOTREPLY,
    BOOTREQUEST,
    BROADCAST_IP,
    BROADCAST_MAC,
    DHCP_CLIENT_PORT,
    DHCP_SERVER_PORT,
    DhcpConfigError,
    DhcpWireError,
    FLAG_BROADCAST,
    MSG_ACK,
    MSG_DISCOVER,
    MSG_NAK,
    MSG_OFFER,
    MSG_RELEASE,
    MSG_REQUEST,
    ZERO_IP,
    build_malformed_dhcp_frame,
    config_sha256,
    decode_dhcp_ethernet_frame,
    decode_dhcp_packet,
    encode_dhcp_ethernet_frame,
    encode_dhcp_packet,
    parse_dnsmasq_leases,
    render_dnsmasq_conf,
    validate_config,
)


def default_config() -> dict:
    return {
        "subnet_cidr": "10.240.67.0/24",
        "server_ip": "10.240.67.2",
        "pool_start": "10.240.67.50",
        "pool_end": "10.240.67.150",
        "lease_seconds": 300,
        "router_ip": "10.240.67.1",
        "dns_server_ip": "10.240.67.2",
        "domain_name": "dhcp.protocol-target-lab.test",
        "authoritative": True,
        "test_peer_mac": "02:42:ac:11:67:01",
    }


class TestDhcpConfigAndDnsmasq(unittest.TestCase):
    def test_valid_defaults_and_hash_stability(self) -> None:
        cfg = validate_config(default_config())
        self.assertEqual(cfg["subnet_cidr"], "10.240.67.0/24")
        self.assertEqual(cfg["test_peer_mac"], "02:42:ac:11:67:01")
        h1 = config_sha256(cfg)
        self.assertEqual(len(h1), 64)
        self.assertEqual(h1, config_sha256(dict(reversed(list(cfg.items())))))

    def test_mac_uppercase_normalized(self) -> None:
        raw = default_config()
        raw["test_peer_mac"] = "02:42:AC:11:67:AA"
        cfg = validate_config(raw)
        self.assertEqual(cfg["test_peer_mac"], "02:42:ac:11:67:aa")

    def test_optional_empty_fields_allowed(self) -> None:
        raw = default_config()
        raw["router_ip"] = ""
        raw["dns_server_ip"] = ""
        raw["domain_name"] = ""
        raw["authoritative"] = False
        cfg = validate_config(raw)
        conf = render_dnsmasq_conf(cfg, "eth1", "/run/protocol-target-lab/dnsmasq.leases")
        self.assertIn("port=0\n", conf)
        self.assertIn("interface=eth1\n", conf)
        self.assertIn("dhcp-option=option:router\n", conf)
        self.assertIn("dhcp-option=option:dns-server\n", conf)
        self.assertNotIn("option:domain-name", conf)
        self.assertNotIn("dhcp-authoritative", conf)

    def test_render_full_dnsmasq_conf(self) -> None:
        cfg = validate_config(default_config())
        conf = render_dnsmasq_conf(cfg, "eth1", "/run/protocol-target-lab/dnsmasq.leases")
        self.assertIn("port=0\n", conf)
        self.assertIn("bind-interfaces\n", conf)
        self.assertIn("no-ping\n", conf)
        self.assertIn("dhcp-range=10.240.67.50,10.240.67.150,255.255.255.0,300s\n", conf)
        self.assertIn("dhcp-option=option:router,10.240.67.1\n", conf)
        self.assertIn("dhcp-option=option:dns-server,10.240.67.2\n", conf)
        self.assertIn("dhcp-option=option:domain-name,dhcp.protocol-target-lab.test\n", conf)
        self.assertIn("dhcp-authoritative\n", conf)

    def test_rejects_invalid_configs(self) -> None:
        cases = [
            {"unknown": 1},
            {"subnet_cidr": "8.8.8.0/24"},  # non-RFC1918
            {"subnet_cidr": "10.240.67.1/24"},  # non-zero host bits
            {"subnet_cidr": "10.240.67.0/23"},  # prefix < 24
            {"subnet_cidr": "10.240.67.0/29"},  # prefix > 28
            {"server_ip": "10.240.67.1"},  # collides with gateway
            {"server_ip": "10.240.67.0"},  # network address
            {"server_ip": "10.240.68.2"},  # outside subnet
            {"pool_start": "10.240.67.1", "pool_end": "10.240.67.10"},  # contains gateway
            {"pool_start": "10.240.67.2", "pool_end": "10.240.67.10"},  # contains server_ip
            {"pool_start": "10.240.67.150", "pool_end": "10.240.67.50"},  # inverted
            {"pool_start": "10.240.67.10", "pool_end": "10.240.67.220"},  # > 200 hosts
            {"lease_seconds": 119},  # below dnsmasq 120s minimum
            {"lease_seconds": 86401},
            {"lease_seconds": True},
            {"router_ip": "127.0.0.1"},
            {"router_ip": "224.0.0.1"},
            {"dns_server_ip": "0.0.0.0"},
            {"dns_server_ip": "255.255.255.255"},
            {"domain_name": "bad domain"},
            {"domain_name": "evil,inject=1"},
            {"domain_name": "-leading.example"},
            {"authoritative": "yes"},
            {"test_peer_mac": "01:80:c2:00:00:0e"},  # multicast
            {"test_peer_mac": "00:00:00:00:00:00"},
        ]
        for patch in cases:
            cfg = default_config()
            cfg.update(patch)
            with self.subTest(patch=patch):
                with self.assertRaises(DhcpConfigError):
                    validate_config(cfg)

    def test_parse_dnsmasq_leases(self) -> None:
        sample = (
            "1700000300 02:42:ac:11:67:01 10.240.67.50 plab-dhcp-abc 01:02:42:ac:11:67:01\n"
            "1700000250 02:42:ac:11:67:02 10.240.67.51 * *\n"
            "bad line\n"
        )
        leases = parse_dnsmasq_leases(sample, now=1700000000.0)
        self.assertEqual(len(leases), 2)
        self.assertEqual(leases[0]["ip"], "10.240.67.50")
        self.assertEqual(leases[0]["hostname"], "plab-dhcp-abc")
        self.assertEqual(leases[0]["expires_in_seconds"], 300)
        self.assertEqual(leases[1]["ip"], "10.240.67.51")
        self.assertIsNone(leases[1]["hostname"])
        self.assertIsNone(leases[1]["client_id"])


class TestDhcpWireCodec(unittest.TestCase):
    def test_roundtrip_dora_and_ethernet_frame(self) -> None:
        pkt = encode_dhcp_packet(
            op=BOOTREPLY,
            xid=0x12345678,
            chaddr="02:42:ac:11:67:01",
            message_type=MSG_ACK,
            flags=FLAG_BROADCAST,
            yiaddr="10.240.67.50",
            server_id="10.240.67.2",
            subnet_mask="255.255.255.0",
            lease_time=300,
            routers=["10.240.67.1"],
            dns_servers=["10.240.67.2"],
            domain_name="dhcp.protocol-target-lab.test",
            hostname="peer-01",
        )
        self.assertGreaterEqual(len(pkt), 300)
        decoded = decode_dhcp_packet(pkt)
        self.assertEqual(decoded["op"], BOOTREPLY)
        self.assertEqual(decoded["xid"], 0x12345678)
        self.assertEqual(decoded["chaddr"], "02:42:ac:11:67:01")
        self.assertEqual(decoded["yiaddr"], "10.240.67.50")
        self.assertEqual(decoded["message_type"], MSG_ACK)
        self.assertEqual(decoded["message_type_name"], "ACK")
        self.assertEqual(decoded["server_id"], "10.240.67.2")
        self.assertEqual(decoded["subnet_mask"], "255.255.255.0")
        self.assertEqual(decoded["lease_time"], 300)
        self.assertEqual(decoded["routers"], ["10.240.67.1"])
        self.assertEqual(decoded["dns_servers"], ["10.240.67.2"])
        self.assertEqual(decoded["domain_name"], "dhcp.protocol-target-lab.test")
        self.assertEqual(decoded["hostname"], "peer-01")

        frame = encode_dhcp_ethernet_frame(
            src_mac="02:42:ac:11:67:ff",
            dst_mac=BROADCAST_MAC,
            src_ip="10.240.67.2",
            dst_ip=BROADCAST_IP,
            src_port=DHCP_SERVER_PORT,
            dst_port=DHCP_CLIENT_PORT,
            dhcp_payload=pkt,
        )
        eth_decoded = decode_dhcp_ethernet_frame(frame)
        self.assertIsNotNone(eth_decoded)
        assert eth_decoded is not None
        self.assertEqual(eth_decoded["src_ip"], "10.240.67.2")
        self.assertEqual(eth_decoded["dst_ip"], BROADCAST_IP)
        self.assertEqual(eth_decoded["src_port"], 67)
        self.assertEqual(eth_decoded["dst_port"], 68)
        self.assertEqual(eth_decoded["yiaddr"], "10.240.67.50")

    def test_malformed_frame_raises_wire_error(self) -> None:
        bad = build_malformed_dhcp_frame("02:42:ac:11:67:01")
        with self.assertRaises(DhcpWireError):
            decode_dhcp_ethernet_frame(bad)

    def test_non_dhcp_udp_frame_ignored(self) -> None:
        pkt = encode_dhcp_packet(
            op=BOOTREQUEST,
            xid=1,
            chaddr="02:42:ac:11:67:01",
            message_type=MSG_DISCOVER,
        )
        non_dhcp = encode_dhcp_ethernet_frame(
            src_mac="02:42:ac:11:67:01",
            dst_mac=BROADCAST_MAC,
            src_ip=ZERO_IP,
            dst_ip=BROADCAST_IP,
            src_port=12345,
            dst_port=53,
            dhcp_payload=pkt,
        )
        self.assertIsNone(decode_dhcp_ethernet_frame(non_dhcp))

    def test_release_and_nak_message_types(self) -> None:
        for msg_type, op, name in (
            (MSG_DISCOVER, BOOTREQUEST, "DISCOVER"),
            (MSG_OFFER, BOOTREPLY, "OFFER"),
            (MSG_REQUEST, BOOTREQUEST, "REQUEST"),
            (MSG_NAK, BOOTREPLY, "NAK"),
            (MSG_RELEASE, BOOTREQUEST, "RELEASE"),
        ):
            pkt = encode_dhcp_packet(
                op=op,
                xid=42,
                chaddr="02:42:ac:11:67:01",
                message_type=msg_type,
            )
            decoded = decode_dhcp_packet(pkt)
            self.assertEqual(decoded["message_type_name"], name)


if __name__ == "__main__":
    unittest.main()
