"""Generate the shared Unicode classifier, or refresh its frozen boundaries."""

VERSION = "16.0.0"


def regenerate():
    """Only invoked by the offline refresh command in PATTERNS.md."""
    import unicodedata

    if unicodedata.unidata_version != VERSION:
        raise SystemExit(f"requires Unicode {VERSION}")
    inside = False
    boundaries = []
    for cp in range(0x110000):
        letter = unicodedata.category(chr(cp)).startswith("L")
        if letter != inside:
            boundaries.append(cp)
            inside = letter
    print(f'"""Unicode {VERSION} Letter boundaries. Regenerate with letters.py."""')
    print("\n# fmt: off\nBOUNDS = (")
    for start in range(0, len(boundaries), 10):
        print("    " + ", ".join(map(str, boundaries[start : start + 10])) + ",")
    print(")\n# fmt: on")


def classifier():
    from letter_bounds import BOUNDS

    # Pack three 21-bit Unicode boundaries into one nonnegative signed i64.
    # Split the match to bound the number of cases seen on each lookup.
    packed = [
        sum(n << (21 * k) for k, n in enumerate(BOUNDS[i : i + 3]))
        for i in range(0, len(BOUNDS), 3)
    ]
    blocks = []
    groups = []
    for start in range(0, len(packed), 24):
        name = f"letter_group{start // 24}"
        arms = " ".join(
            f"{i} => {value},"
            for i, value in enumerate(packed[start : start + 24], start)
        )
        blocks.append(f"""@id("schema.generated.{name}")
fn {name}(index: i64) -> i64
{{
    match index {{ {arms} _ => 0, }}
}}""")
        groups.append(f"{start // 24} => {name}(index),")
    blocks.append(f"""@id("schema.generated.letter_bound")
fn letter_bound(offset: i64) -> i64
{{
    let index = offset / 3;
    let packed = match index / 24 {{ {" ".join(groups)} _ => 0, }};
    let part = offset % 3;
    if part == 0 {{ packed % 2097152 }} else {{ if part == 1 {{ packed / 2097152 % 2097152 }} else {{ packed / 4398046511104 }} }}
}}""")
    # The upper-bound index is odd exactly inside a half-open letter range.
    blocks.append(f"""@id("schema.generated.letter_symbol")
fn letter_symbol(scalar: i64) -> i64
{{
    let mut low = 0;
    let mut high = {len(BOUNDS)};
    while low < high {{
        let mid = (low + high) / 2;
        let right = letter_bound(mid) <= scalar;
        low = if right {{ mid + 1 }} else {{ low }};
        high = if right {{ high }} else {{ mid }};
        low < high
    }}
    if low % 2 == 1 {{ scalar + 1114112 }} else {{ scalar }}
}}""")
    return blocks


if __name__ == "__main__":
    regenerate()
