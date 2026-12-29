"""Unit tests for the Modbus ASCII PTY/TCP serial helper."""
from __future__ import annotations

import unittest

import modbus_ascii_serial as helper


class ModbusAsciiSerialHelperTests(unittest.TestCase):
    def test_validate_config_accepts_unicast_ipv4_and_valid_port(self) -> None:
        self.assertEqual(
            helper.validate_config("127.0.0.1", 5021),
            {"host": "127.0.0.1", "port": 5021},
        )
        self.assertEqual(helper.SYMLINK_NAME, "modbus-ascii")

    def test_validate_config_rejects_bad_inputs(self) -> None:
        for host, port in [
            ("0.0.0.0", 5021),
            ("224.0.0.1", 5021),
            ("255.255.255.255", 5021),
            ("localhost", 5021),
            ("127.0.0.1", 0),
            ("127.0.0.1", 65536),
            ("127.0.0.1", False),
        ]:
            with self.subTest(host=host, port=port):
                with self.assertRaises(helper.HelperError):
                    helper.validate_config(host, port)

    def test_pending_buffer_enforces_bound(self) -> None:
        pending = helper.Pending()
        pending.append(b"x" * 32768, 0.0)
        pending.append(b"y" * 32768, 0.0)
        with self.assertRaises(helper.HelperError):
            pending.append(b"z", 0.0)


if __name__ == "__main__":
    unittest.main()
