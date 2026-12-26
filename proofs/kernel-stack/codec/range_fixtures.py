"""Small, deterministic HIR inputs for the binding decision replay."""


def _module(body: str, ty: str = "i64") -> str:
    return (
        'module test.bindings;\n'
        f'@id("test.probe") fn probe() -> {ty} {{ {body} }}\n'
        '@id("app.main") fn main() -> i64 { 0 }\n'
    )


def _chain(count: int, warm: bool = False) -> str:
    # v46 reaches its initializer at depth 48. For v47, the read of v0 is
    # at depth 48 and its initializer is at 49. A prior query of v0 avoids
    # the latter visit. Keep the same number of operations in both runs.
    lets = ["let v0 = 1;"]
    lets.extend(f"let v{i} = v{i - 1};" for i in range(1, count))
    lets.append(f"let prior = {'v0' if warm else '1'} + 1;")
    return _module(" ".join(lets) + f" v{count - 1} + 1")


def _counter(ty: str, overwrite: str = "") -> str:
    suffix = "usize" if ty == "usize" else ""
    maximum = (1 << (64 if suffix else 63)) - 1
    limit = f"{maximum}{suffix}"
    mode = "mut " if overwrite == "i" else ""
    extra = f"{overwrite} = {limit}; " if overwrite else ""
    return _module(
        f"let mut c = {maximum - 1}{suffix}; let mut t = 0{suffix}; "
        f"while c < {limit} {{ let {mode}i = c; c = c + 1{suffix}; "
        f"{extra}t = i + 1{suffix}; }} c + 2{suffix}",
        ty,
    )


def cases() -> dict[str, str]:
    """Probe decisions, including deliberately overflowing expressions."""
    return {
        "omission": _module("let mut v = 1; v = 9223372036854775807; v + 1"),
        "underflow": _module("let mut v = 1usize; v = 0usize; v - 1usize", "usize"),
        "cycle": _module("let mut n = 1; n = n + 1; n * 2"),
        "remainder": _module("let mut n = 1; n = n % 8; n + 1"),
        "mutual": _module(
            "let mut a = 1usize; let mut b = 2usize; a = b; b = a; a + b", "usize"
        ),
        "depth": _chain(47),
        "cold": _chain(48),
        "warm": _chain(48, warm=True),
        "counter": _counter("i64"),
        "counter_write": _counter("i64", "c"),
        "copy_write": _counter("i64", "i"),
        "unsigned_counter": _counter("usize"),
        "unsigned_counter_write": _counter("usize", "c"),
        "unsigned_copy_write": _counter("usize", "i"),
        "nested": _module("let mut n = 1; let v = { n = 9223372036854775807; 0 }; n + 1"),
        "branch": _module(
            "let mut d = 2; let v = if true { d = 4; 1 } else { d = 0; 2 }; 8 / d"
        ),
    }


def unsupported() -> str:
    """A valid program with a call outside the replay walker's vocabulary."""
    return _module("one() + 1") + '@id("test.one") fn one() -> i64 { 1 }\n'
