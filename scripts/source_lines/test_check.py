import unittest
from unittest.mock import patch
from pathlib import Path
import check


class Bytes:
    def count(self, data, tokenizer):
        return len(data)


class Transfer(unittest.TestCase):
    def setUp(self):
        self.base = "π\n".encode() + b"".join(f"row{i}\n".encode() for i in range(90))
        self.plan = check.resident.encode(
            [check.resident.digest(self.base), [[0, 2, "λ"]]]
        )
        choices = check.alternatives(self.base, self.plan, Bytes(), "test")

        self.raw, self.packed = choices["raw"], choices["packet"]

    def test_dictionary_frame_and_drift(self):
        base = b"let answer = calculate(amount);\n" * 48
        plan = check.resident.encode([check.resident.digest(base), [[0, 0, "a"]]])
        request = check.alternatives(base, plan, Bytes(), "test")["dictionary"]
        self.assertEqual(check.split(request), (base, plan))
        with self.assertRaises(ValueError):
            check.split(request + b"!")

    def test_choice_and_exact_ipc(self):
        self.assertEqual(
            check.encode(self.base, self.plan, Bytes(), "test"), self.packed
        )
        with patch.object(Bytes, "count", return_value=1):
            self.assertEqual(
                check.encode(self.base, self.plan, Bytes(), "test"), self.raw
            )
        frames = check.resident.prepare(self.base, self.plan)[1]
        for request in (self.packed, self.raw):
            with patch.object(
                check.resident, "invoke", return_value=(0, b"[0]\n[0]\n")
            ) as proc:
                self.assertEqual(
                    check.run(Path(__file__).resolve(), Path.cwd(), request),
                    (0, b"[0]\n[0]\n"),
                )
                self.assertEqual(proc.call_args.args[1], b"".join(frames))

    def test_refusals_precede_launch(self):
        for request in (
            self.packed[:-1],
            self.raw + b"!",
            self.raw.replace(b"\nR", b"\r\nR"),
            self.raw.replace(b"\nR", b"\nZ"),
            self.plan + self.raw,
            self.plan + b"D{}",
            self.plan + b"P{}",
            b"",
            b"\xff\nR",
            b"\nR",
            self.plan + b"R" + b"x" * (check.resident.MAX_SOURCE + 1),
        ):
            with patch.object(check.resident, "invoke") as proc:
                with self.assertRaises(ValueError):
                    check.run(Path(__file__).resolve(), Path.cwd(), request)
                proc.assert_not_called()

    def test_truncated_and_swapped_replies(self):
        for out in (b"[0]\n", b"[0]\n[0]", b"[0]\n[0]\n[0]\n", b"[1]\n[0]\n"):
            with (
                patch.object(check.resident, "invoke", return_value=(0, out)),
                self.assertRaises(ValueError),
            ):
                check.run(Path(__file__).resolve(), Path.cwd(), self.raw)

    def test_beyond_packet_line_budget(self):
        data = b"\n" * (check.packet.MAX_LINES + 1)
        plan = check.resident.encode([check.resident.digest(data), [[0, 0, "a"]]])
        self.assertEqual(check.encode(data, plan, Bytes(), "test"), plan + b"R" + data)

    def test_numeric_width_transition(self):
        data = b"".join(
            f"declaration{i}\n".encode() for i in range(999999950, 1000000002)
        )
        self.assertEqual(
            check.packet.unpack(check.packet.pack(data, Bytes(), "test")), data
        )
