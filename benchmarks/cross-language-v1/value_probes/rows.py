"""Seeded map-of-records probe with a key-based reference model."""

import random


def fixture(seed: int) -> tuple[str, int]:
    """Return one closed program and its expected nonzero calculated value."""
    rng = random.Random(seed)
    old, other, target, fresh = rng.sample(range(1, 50), 4)
    rows: dict[int, tuple[int, int]] = {}
    lines = [
        "module probes.rows;",
        '@id("probe.row") record Row { @id("probe.n") n: i64, @id("probe.tag") tag: i64 }',
        '@id("app.main") fn main() -> i64 {',
        "    let mut m: Map<i64, Row> = {};",
    ]

    def insert(key: int, spelling: str, indent: int = 4) -> None:
        n, tag = rng.randint(1, 40), rng.randint(1, 40)
        rows[key] = (n, tag)
        lines.append(" " * indent + f"m[{spelling}] = Row {{ n: {n}, tag: {tag} }};")

    # Removing a nonfinal row relocates the target while its field update
    # is outstanding. Changing k must not redirect that pending update.
    for key in (old, other, target):
        insert(key, str(key))
    delta = rng.randint(1, 20)
    lines.extend([
        f"    let mut k = {target};",
        "    m[k].n += {",
        f"        m.remove({old});",
        f"        k = {fresh};",
    ])
    del rows[old]
    insert(fresh, "k", 8)
    n, tag = rows[target]
    rows[target] = (n + delta, tag)
    lines.extend([
        f"        {delta}",
        "    };",
        f"    let mut total = k + m[{target}].n * 13 + m[k].tag;",
    ])
    total = fresh + rows[target][0] * 13 + rows[fresh][1]

    # The new last row now moves during a whole-row replacement. Reinsert
    # the original key, then read the moved row before publishing its update.
    tag = rng.randint(1, 40)
    lines.extend([
        "    m[k] = Row { n: {",
        f"        m.remove({other});",
    ])
    del rows[other]
    insert(old, str(old), 8)
    lines.extend([
        f"        m[{target}].n + m[k].n",
        f"    }}, tag: {tag} }};",
        f"    m[{target}].n += m[k].n;",
        f"    m[k].tag += m[{target}].n;",
    ])
    rows[fresh] = (rows[target][0] + rows[fresh][0], tag)
    rows[target] = (rows[target][0] + rows[fresh][0], rows[target][1])
    rows[fresh] = (rows[fresh][0], tag + rows[target][0])

    # The oracle has no row slots. Traversal follows signed numeric keys,
    # independent of insertion, replacement and deletion order.
    lines.extend([
        "    for (key, row) in m {",
        "        total = (total * 31 + key * 17 + row.n * 7 + row.tag) % 1000003;",
        "    }",
        "    total % 119 + 1",
        "}",
    ])
    for key, (n, tag) in sorted(rows.items()):
        total = (31 * total + 17 * key + 7 * n + tag) % 1_000_003
    return "\n".join(lines) + "\n", total % 119 + 1
