"""Unit tests for the Modbus RTU PTY/TCP serial helper."""
from __future__ import annotations

import unittest

import modbus_rtu_serial as helper


class ModbusRtuSerialHelperTests(unittest.TestCase):
    def test_validate_config_accepts_unicast_ipv4_and_valid_port(self) -> None:
        self.assertEqual(
            helper.validate_config("127.0.0.1", 5020),
            {"host": "127.0.0.1", "port": 5020},
        )
        self.assertEqual(helper.SYMLINK_NAME, "modbus-rtu")

    def test_validate_config_rejects_bad_inputs(self) -> None:
        for host, port in [
            ("0.0.0.0", 5020),
            ("224.0.0.1", 5020),
            ("255.255.255.255", 5020),
            ("localhost", 5020),
            ("127.0.0.1", 0),
            ("127.0.0.1", 65536),
            ("127.0.0.1", True),
        ]:
            with self.subTest(host=host, port=port):
                with self.assertRaises(helper.HelperError):
                    helper.validate_config(host, port)

    def test_pending_buffer_enforces_bound(self) -> None:
        pending = helper.Pending()
        pending.append(b"a" * 32768, 0.0)
        pending.append(b"b" * 32768, 0.0)
        with self.assertRaises(helper.HelperError):
            pending.append(b"c", 0.0)


if __name__ == "__main__":
    unittest.main()
