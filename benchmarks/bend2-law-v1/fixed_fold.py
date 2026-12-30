"""Pinned fixed-term fold fixtures and an independent sequential oracle."""

from functools import cache

MODULUS = 8796093022151
COUNT = 12_000_000
PINS = {
    "plain.spx": "94318fca526de60a61a022183bcd55af35e688314028044d547a3919950df896",
    "pair.spx": "e9ea337613148ba40122e1e45bffeda1deb2dfe566cc624ab9ea425f7d38734e",
    "plain.bend": "397e3f0d560ca65f1e551822cc1c97a0d79116441a528d6ecd34f70ca39d1c5a",
    "pair.bend": "69c810295ba4f1aa11c1f6ee329006de4cbb4c93a8cc1b0930fef10f32152fed",
}


@cache
def expected():
    if max((MODULUS - 1) * 31 + 17, (MODULUS - 1) * 4) >= 1 << 48:
        raise ValueError("Bend Nat limit exceeded")
    a, b = 1, 17
    for _ in range(COUNT):
        a, b = (31 * a + 17) % MODULUS, (31 * b + 17) % MODULUS
    answer = (3 * a + b) % MODULUS
    if answer in (a, b, (3 * a) % MODULUS, (3 * b + a) % MODULUS):
        raise ValueError("missing or exchanged leaf masked")
    return f"{answer}\n"


def baseline(run, root, old, name, current, clang, flags):
    """Check that the only generated change is the guarded shortcut."""
    from pathlib import Path
    from parallel_fold import identity, require

    before = run(old, name)
    marker = b"    /* checked affine countdown */\n"
    require(current.count(marker) == 1, "expected one shortcut")
    prefix, added = current.split(marker)
    end = added.find(b"\n    }\n")
    require(
        end >= 0 and prefix + added[end + len(b"\n    }\n") :] == before,
        "change outside shortcut",
    )
    probe = None
    if name == "plain.spx":
        guard, body = added.split(b") {\n", 1)
        require(guard.startswith(b"    if (spx_ctx->trace == NULL"), "missing guard")
        unit = root / "instrumented.c"
        unit.write_bytes(prefix + marker + guard + b") {\n        ++hits;\n" + body)
        harness = Path(__file__).with_name("wide_fold.c")
        test = root / "check.c"
        test.write_bytes(harness.read_bytes())
        run(clang, *flags, "-DSPX_FIXED_INCREMENT", test.name, "-o", "check")
        require(
            run(root / "check") == b"" and test.read_bytes() == harness.read_bytes(),
            "unexpected probe result or drift",
        )
        probe = dict(
            harness=identity(test),
            source=identity(unit),
            binary=identity(root / "check"),
        )
    return before, probe
