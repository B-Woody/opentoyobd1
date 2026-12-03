"""Offline native-reader regressions. Run: python3 -m unittest discover -s docs/examples"""
import contextlib
import io
import socket
import unittest
from unittest.mock import MagicMock, patch

import minimal_reader as reader


class NativeReaderTests(unittest.TestCase):
    def test_control_replies_are_not_printed_as_telemetry_or_raw_data(self):
        config = bytes([4]) + b"private-fixture-bytes" * 3
        self.assertIsNone(reader.async_bits(config))
        self.assertNotIn(config.hex(" "), str(reader.decode(4, config)))

    def test_incomplete_gauge_is_ignored_and_empty_async_opcode_is_valid(self):
        self.assertIsNone(reader.decode(69, bytes([69])))
        self.assertIsNotNone(reader.decode(83, bytes([83])))

    def test_warning_uses_flag_position_and_only_complete_words(self):
        p = bytearray([83, 0] + [255] * 16)
        p[12:14] = [0, 1]
        self.assertEqual(reader.async_bits(p), "WARN(2)")
        p[12:14] = [1, 1]
        self.assertEqual(reader.async_bits(p), "WARN(1)")
        self.assertIsNone(reader.async_bits(p[:13]))
        self.assertEqual(reader.async_bits(bytes([69, 0, 2, 155])), "batt 13.37 V")

    def test_silent_socket_still_gets_keepalives_and_is_closed(self):
        sock = MagicMock()
        sock.__enter__.return_value = sock
        # Advance a virtual monotonic clock only while waiting for input.
        now = [0.0]
        def recv(_size):
            if now[0] == 0:
                now[0] += reader.PING_INTERVAL_S
                raise socket.timeout()
            return b""  # EOF, not another timeout
        sock.recv.side_effect = recv
        with patch.object(reader.socket, "socket", return_value=sock), \
             patch.object(reader.time, "monotonic", side_effect=lambda: now[0]), \
             contextlib.redirect_stdout(io.StringIO()), self.assertRaises(ConnectionError):
            reader.run("00:00:00:00:00:00", 1)
        self.assertEqual([call.args for call in sock.sendall.call_args_list], [(reader.make_frame(b"PING"),)] * 2)
        self.assertTrue(sock.__exit__.called or sock.close.called)

    def test_stream_skips_empty_and_short_records_and_prints_next_reading(self):
        sock = MagicMock()
        sock.__enter__.return_value = sock
        sock.recv.side_effect = [b"".join(reader.make_frame(p) for p in (b"", b"E", bytes([69, 75]))), b""]
        output = io.StringIO()
        with patch.object(reader.socket, "socket", return_value=sock), contextlib.redirect_stdout(output), self.assertRaises(ConnectionError):
            reader.run("00:00:00:00:00:00", 1)
        self.assertIn("RPM: 1875", output.getvalue())

    def test_exhausted_retries_fail_without_sleeping_after_the_last_attempt(self):
        with patch.object(reader.sys, "argv", ["reader", "00:00:00:00:00:00"]), \
             patch.object(reader, "run", side_effect=ConnectionError("fixture")) as run, \
             patch.object(reader.time, "sleep") as sleep, contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(reader.main(), 1)
        self.assertEqual(run.call_count, reader.RECONNECT_ATTEMPTS)
        self.assertEqual(sleep.call_count, reader.RECONNECT_ATTEMPTS - 1)

    def test_golden_ping_and_fragmented_input(self):
        wire = bytes.fromhex("0a 0a 50 49 4e 47 68 ed 95 31")
        self.assertEqual(reader.make_frame(b"PING"), wire)
        for i in range(len(wire) + 1):
            buf = bytearray(wire[:i]); frames = list(reader.parse(buf))
            buf.extend(wire[i:]); frames.extend(reader.parse(buf))
            self.assertEqual(frames, [b"PING"])
            self.assertFalse(buf)

    def test_rpm_sentinel_is_scaled_not_the_raw_byte(self):
        # Z/q.java:17–19,45–50. The Android app compares *after* multiplying by 25.
        self.assertEqual(reader.decode(69, bytes([69, 75])), ("RPM", "1875"))
        self.assertEqual(reader.decode(69, bytes([69, 3])), ("RPM", "0 (stopped)"))


if __name__ == "__main__":
    unittest.main()
