"""Unit tests for LLDP wire codec, config validation, and lldpcli JSON parsers."""

from __future__ import annotations

import struct
import unittest

from lldp_wire import (
    CHASSIS_SUBTYPE_MAC,
    LLDP_ETHERTYPE,
    LLDP_NEAREST_BRIDGE_MAC,
    LldpConfigError,
    LldpWireError,
    PORT_SUBTYPE_IFNAME,
    PORT_SUBTYPE_MAC,
    TLV_CHASSIS_ID,
    TLV_END,
    TLV_PORT_ID,
    TLV_SYSTEM_CAPABILITIES,
    TLV_TTL,
    build_malformed_frame,
    build_shutdown_frame,
    config_sha256,
    decode_ethernet_frame,
    decode_lldpdu,
    encode_ethernet_frame,
    encode_lldpdu,
    encode_tlv,
    parse_lldpcli_chassis,
    parse_lldpcli_neighbors,
    validate_config,
)


def default_config() -> dict:
    return {
        "system_name": "plab-lldp-agent",
        "system_description": "Protocol Target Lab LLDP Agent",
        "port_description": "lab-data-0",
        "tx_interval": 5,
        "tx_hold": 4,
        "receive_only": False,
        "agent_mac": "02:42:ac:11:88:cc",
        "test_peer_mac": "02:42:ac:11:88:cd",
    }


class TestLldpWire(unittest.TestCase):
    def test_encode_decode_full_frame_roundtrip(self) -> None:
        payload = encode_lldpdu(
            chassis_id="02:42:ac:11:88:cc",
            port_id="eth1",
            ttl=20,
            chassis_subtype=CHASSIS_SUBTYPE_MAC,
            port_subtype=PORT_SUBTYPE_IFNAME,
            port_description="lab-data-0",
            system_name="plab-lldp-agent",
            system_description="Protocol Target Lab LLDP Agent",
        )
        frame = encode_ethernet_frame(src_mac="02:42:ac:11:88:cc", payload=payload)
        self.assertGreaterEqual(len(frame), 60)

        decoded = decode_ethernet_frame(frame)
        self.assertEqual(decoded["dst_mac"], LLDP_NEAREST_BRIDGE_MAC)
        self.assertEqual(decoded["src_mac"], "02:42:ac:11:88:cc")
        self.assertEqual(decoded["ethertype"], LLDP_ETHERTYPE)
        self.assertEqual(decoded["chassis_subtype"], CHASSIS_SUBTYPE_MAC)
        self.assertEqual(decoded["chassis_id"], "02:42:ac:11:88:cc")
        self.assertEqual(decoded["port_subtype"], PORT_SUBTYPE_IFNAME)
        self.assertEqual(decoded["port_id"], "eth1")
        self.assertEqual(decoded["ttl"], 20)
        self.assertEqual(decoded["port_description"], "lab-data-0")
        self.assertEqual(decoded["system_name"], "plab-lldp-agent")
        self.assertEqual(decoded["system_description"], "Protocol Target Lab LLDP Agent")

    def test_mac_port_id_and_system_capabilities_decode(self) -> None:
        raw = (
            encode_tlv(TLV_CHASSIS_ID, bytes([CHASSIS_SUBTYPE_MAC, 0x02, 0x11, 0x22, 0x33, 0x44, 0x55]))
            + encode_tlv(TLV_PORT_ID, bytes([PORT_SUBTYPE_MAC, 0x02, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE]))
            + encode_tlv(TLV_TTL, struct.pack("!H", 120))
            + encode_tlv(TLV_SYSTEM_CAPABILITIES, struct.pack("!HH", 0x0014, 0x0004))
            + encode_tlv(TLV_END, b"")
        )
        decoded = decode_lldpdu(raw)
        self.assertEqual(decoded["chassis_id"], "02:11:22:33:44:55")
        self.assertEqual(decoded["port_id"], "02:aa:bb:cc:dd:ee")
        self.assertEqual(decoded["ttl"], 120)
        self.assertEqual(decoded["system_capabilities"], {"supported": 0x0014, "enabled": 0x0004})

    def test_shutdown_frame_has_zero_ttl(self) -> None:
        frame = build_shutdown_frame(
            src_mac="02:42:ac:11:88:cd",
            chassis_id="02:42:ac:11:88:cd",
            port_id="peer-eth0",
        )
        decoded = decode_ethernet_frame(frame)
        self.assertEqual(decoded["ttl"], 0)
        self.assertEqual(decoded["chassis_id"], "02:42:ac:11:88:cd")
        self.assertEqual(decoded["port_id"], "peer-eth0")
        self.assertEqual(len(frame), 60)

    def test_malformed_frames_are_rejected(self) -> None:
        bad = build_malformed_frame("02:42:ac:11:88:cd")
        with self.assertRaises(LldpWireError):
            decode_ethernet_frame(bad)

        # Short frame
        with self.assertRaises(LldpWireError):
            decode_ethernet_frame(b"\x00" * 10)

        # Wrong EtherType
        wrong_et = b"\x01\x80\xc2\x00\x00\x0e" + b"\x02\x42\xac\x11\x88\xcd" + b"\x08\x00" + b"\x00" * 46
        with self.assertRaises(LldpWireError):
            decode_ethernet_frame(wrong_et)

        # Missing End TLV
        no_end = (
            encode_tlv(TLV_CHASSIS_ID, bytes([CHASSIS_SUBTYPE_MAC, 0x02, 1, 2, 3, 4, 5]))
            + encode_tlv(TLV_PORT_ID, bytes([PORT_SUBTYPE_IFNAME]) + b"eth0")
            + encode_tlv(TLV_TTL, struct.pack("!H", 30))
        )
        with self.assertRaises(LldpWireError):
            decode_lldpdu(no_end)

        # Nonzero End TLV length
        bad_end = no_end + struct.pack("!H", (TLV_END << 9) | 1) + b"\x00"
        with self.assertRaises(LldpWireError):
            decode_lldpdu(bad_end)

        # Out-of-order mandatory TLVs
        reordered = (
            encode_tlv(TLV_PORT_ID, bytes([PORT_SUBTYPE_IFNAME]) + b"eth0")
            + encode_tlv(TLV_CHASSIS_ID, bytes([CHASSIS_SUBTYPE_MAC, 0x02, 1, 2, 3, 4, 5]))
            + encode_tlv(TLV_TTL, struct.pack("!H", 30))
            + encode_tlv(TLV_END, b"")
        )
        with self.assertRaises(LldpWireError):
            decode_lldpdu(reordered)

        # Wrong TTL length
        bad_ttl = (
            encode_tlv(TLV_CHASSIS_ID, bytes([CHASSIS_SUBTYPE_MAC, 0x02, 1, 2, 3, 4, 5]))
            + encode_tlv(TLV_PORT_ID, bytes([PORT_SUBTYPE_IFNAME]) + b"eth0")
            + encode_tlv(TLV_TTL, b"\x00\x00\x1e")
            + encode_tlv(TLV_END, b"")
        )
        with self.assertRaises(LldpWireError):
            decode_lldpdu(bad_ttl)


class TestLldpConfig(unittest.TestCase):
    def test_valid_config_normalizes_macs_and_hashes_deterministically(self) -> None:
        cfg = default_config()
        cfg["agent_mac"] = "02:42:AC:11:88:CC"
        validated = validate_config(cfg)
        self.assertEqual(validated["agent_mac"], "02:42:ac:11:88:cc")
        self.assertEqual(config_sha256(validated), config_sha256(validate_config(default_config())))

        # Leading dash and spaces are permitted and forwarded safely via `--` in lldpcli.
        dash_cfg = default_config()
        dash_cfg["system_description"] = "-v leading dash with spaces"
        dash_cfg["port_description"] = "--port-dash 0"
        validated_dash = validate_config(dash_cfg)
        self.assertEqual(validated_dash["system_description"], "-v leading dash with spaces")
        self.assertEqual(validated_dash["port_description"], "--port-dash 0")

    def test_rejects_invalid_fields(self) -> None:
        base = default_config()
        invalid_cases = [
            {**base, "unknown": 1},
            {k: v for k, v in base.items() if k != "tx_hold"},
            {**base, "system_name": ""},
            {**base, "system_name": "bad name"},
            {**base, "system_name": "a" * 65},
            {**base, "system_description": 'bad"quote'},
            {**base, "system_description": " leading"},
            {**base, "system_description": "semi;colon"},
            {**base, "system_description": "?"},
            {**base, "system_description": "help?token"},
            {**base, "port_description": "pipe|char"},
            {**base, "port_description": "?"},
            {**base, "port_description": "a" * 65},
            {**base, "tx_interval": 0},
            {**base, "tx_interval": 301},
            {**base, "tx_interval": True},
            {**base, "tx_hold": 1},
            {**base, "tx_hold": 11},
            {**base, "tx_hold": False},
            {**base, "receive_only": "false"},
            {**base, "agent_mac": "01:80:c2:00:00:0e"},  # multicast
            {**base, "agent_mac": "00:00:00:00:00:00"},  # zero
            {**base, "test_peer_mac": base["agent_mac"]},  # duplicate
        ]
        for case in invalid_cases:
            with self.assertRaises(LldpConfigError, msg=f"should reject {case}"):
                validate_config(case)


class TestLldpCliParsers(unittest.TestCase):
    def test_parse_chassis_and_single_or_multiple_neighbors(self) -> None:
        chassis_json = {
            "local-chassis": {
                "chassis": {
                    "plab-lldp-agent": {
                        "id": {"type": "mac", "value": "02:42:ac:11:88:cc"},
                        "descr": "Protocol Target Lab LLDP Agent",
                    }
                }
            }
        }
        parsed_chassis = parse_lldpcli_chassis(chassis_json)
        self.assertEqual(parsed_chassis["system_name"], "plab-lldp-agent")
        self.assertEqual(parsed_chassis["chassis_id"], "02:42:ac:11:88:cc")
        self.assertEqual(parsed_chassis["system_description"], "Protocol Target Lab LLDP Agent")

        # Single neighbor object shape (lldpcli emits dict instead of list when only 1 neighbor exists)
        single_neighbor_json = {
            "lldp": {
                "interface": {
                    "eth1": {
                        "via": "LLDP",
                        "age": "0 day, 00:00:02",
                        "chassis": {
                            "peer-a": {
                                "id": {"type": "mac", "value": "02:42:ac:11:88:cd"},
                                "descr": "Peer A Description",
                            }
                        },
                        "port": {
                            "id": {"type": "ifname", "value": "peer-eth0"},
                            "descr": "Peer Port 0",
                            "ttl": "120",
                        },
                    }
                }
            }
        }
        neighbors = parse_lldpcli_neighbors(single_neighbor_json)
        self.assertEqual(len(neighbors), 1)
        self.assertEqual(neighbors[0]["interface"], "eth1")
        self.assertEqual(neighbors[0]["system_name"], "peer-a")
        self.assertEqual(neighbors[0]["chassis_id"], "02:42:ac:11:88:cd")
        self.assertEqual(neighbors[0]["port_id"], "peer-eth0")
        self.assertEqual(neighbors[0]["port_description"], "Peer Port 0")
        self.assertEqual(neighbors[0]["ttl"], 120)

        # Multi-neighbor list shape
        multi_neighbor_json = {
            "lldp": {
                "interface": [
                    single_neighbor_json["lldp"]["interface"],
                    {
                        "eth1": {
                            "via": "LLDP",
                            "age": "0 day, 00:00:01",
                            "chassis": {
                                "peer-b": {
                                    "id": {"type": "mac", "value": "02:42:ac:11:88:ce"},
                                    "descr": "Peer B",
                                }
                            },
                            "port": {
                                "id": {"type": "ifname", "value": "peer-eth1"},
                                "descr": "Peer Port 1",
                                "ttl": "60",
                            },
                        }
                    },
                ]
            }
        }
        multi = parse_lldpcli_neighbors(multi_neighbor_json)
        self.assertEqual([n["system_name"] for n in multi], ["peer-a", "peer-b"])
        self.assertEqual([n["ttl"] for n in multi], [120, 60])

        # Empty neighbors
        self.assertEqual(parse_lldpcli_neighbors({"lldp": {}}), [])

    def test_parse_unnamed_neighbor_omitting_system_name_tlv(self) -> None:
        unnamed_json = {
            "lldp": {
                "interface": {
                    "eth1": {
                        "via": "LLDP",
                        "age": "0 day, 00:00:03",
                        "chassis": {
                            "id": {"type": "mac", "value": "02:42:ac:11:88:ef"},
                            "descr": "Unnamed Switch",
                        },
                        "port": {
                            "id": {"type": "ifname", "value": "ge-0/0/1"},
                            "descr": "Uplink 1",
                            "ttl": "90",
                        },
                    }
                }
            }
        }
        neighbors = parse_lldpcli_neighbors(unnamed_json)
        self.assertEqual(len(neighbors), 1)
        self.assertIsNone(neighbors[0]["system_name"])
        self.assertEqual(neighbors[0]["chassis_id_type"], "mac")
        self.assertEqual(neighbors[0]["chassis_id"], "02:42:ac:11:88:ef")
        self.assertEqual(neighbors[0]["system_description"], "Unnamed Switch")
        self.assertEqual(neighbors[0]["port_id"], "ge-0/0/1")
        self.assertEqual(neighbors[0]["port_description"], "Uplink 1")
        self.assertEqual(neighbors[0]["ttl"], 90)


if __name__ == "__main__":
    unittest.main()
