"""Held-out micro-edit tasks for the exploratory guidance ladder (#4048).

Four rows, one per category. Each source has exactly one ``@HOLE@`` (replaced
verbatim by the returned fragment) and one ``@INPUT@`` (replaced by ``public``,
which is shown, or ``withheld``, which never is). ``correct`` is zero-based.
``expected`` is ``[main result with public, main result with withheld]``.

"""

TASKS = [
    # Wrong 1 fails the public run (250 is below 4096). Wrong 2 holds on the
    # public run and fails only on the withheld one.
    dict(
        id="held-contracts-burst-cap",
        family="burst_cap",
        category="contracts",
        split="held_out",
        request=(
            "A rate limiter admits as many queued calls as were requested, but "
            "never above the burst capacity. The admitted function already "
            "computes that number. Its postcondition is missing. Supply the "
            "condition after the ensures keyword which guarantees to every "
            "caller that the admitted count stays at or under capacity."
        ),
        source=(
            "module held.burst;\n"
            "\n"
            '@id("burst.admitted")\n'
            "fn admitted(requested: i64, capacity: i64) -> i64\n"
            "    requires requested >= 0 && capacity >= 0\n"
            "    ensures @HOLE@\n"
            "{\n"
            "    if requested > capacity { capacity } else { requested }\n"
            "}\n"
            "\n"
            '@id("burst.main")\n'
            "fn main() -> i64\n"
            "{\n"
            "    admitted(@INPUT@, 4096)\n"
            "}\n"
        ),
        choices=[
            "result <= capacity",
            "result >= capacity",
            "result == requested",
        ],
        correct=0,
        public="250",
        withheld="61834711",
        expected=[250, 4096],
    ),
    # Wrong 0 moves name twice (ownership refusal, SPX-O101 expected). Wrong 2
    # passes an integer where a borrowed str is required (type refusal).
    dict(
        id="held-ownership-badge-lend",
        family="badge_lend",
        category="ownership",
        split="held_out",
        request=(
            "A badge printer measures the visitor name and afterwards stores "
            "it. The store function takes its string argument for good, so "
            "name can be given away only once, on the last line. The width "
            "function only looks at a borrowed str. Complete the seen binding "
            "so the name is merely lent for measuring and main still owns it "
            "when store is called."
        ),
        source=(
            "module held.badge;\n"
            "\n"
            '@id("badge.width")\n'
            "fn width(text: borrow str) -> i64\n"
            "{\n"
            "    str_len_bytes(text)\n"
            "}\n"
            "\n"
            '@id("badge.store")\n'
            "fn store(text: string) -> i64\n"
            "{\n"
            "    string_len(text) + 1\n"
            "}\n"
            "\n"
            '@id("badge.main")\n'
            "fn main() -> i64\n"
            "{\n"
            "    let code = @INPUT@;\n"
            "    let name = string_from_i64(code);\n"
            "    let seen = @HOLE@;\n"
            "    seen + store(name) + code\n"
            "}\n"
        ),
        choices=[
            "store(name)",
            "width(string_as_str(name))",
            "width(code)",
        ],
        correct=1,
        public="42",
        withheld="90561312",
        expected=[47, 90561329],
    ),
    # Wrong 0 is the refused line itself (SPX-T208). Wrong 1 makes next an
    # i64, which i64_from_usize on the following line refuses.
    dict(
        id="held-diagnostics-pager-usize",
        family="pager_usize",
        category="diagnostics",
        split="held_out",
        request=(
            "The compiler refused this file with SPX-T208 at the line "
            "let next = page + 1i32; because page is a usize while 1i32 is "
            "an i32, and the two never mix without a conversion. Repair the "
            "right-hand side of that line. It must still add one to page, and "
            "next has to remain a usize for the conversion that follows."
        ),
        source=(
            "module held.pager;\n"
            "\n"
            '@id("pager.offset")\n'
            "fn offset(page: usize) -> i64\n"
            "{\n"
            "    let next = @HOLE@;\n"
            "    i64_from_usize(next) * 25\n"
            "}\n"
            "\n"
            '@id("pager.main")\n'
            "fn main() -> i64\n"
            "{\n"
            "    offset(usize_from_i64(@INPUT@))\n"
            "}\n"
        ),
        choices=[
            "page + 1i32",
            "i64_from_usize(page) + 1",
            "page + 1usize",
        ],
        correct=2,
        public="9",
        withheld="48295113",
        expected=[250, 1207377850],
    ),
    # Wrong 0 is the old flat fee: right on the public basket, wrong on the
    # withheld one. Wrong 1 inverts the rule and fails both.
    dict(
        id="held-application-delivery-fee",
        family="delivery_fee",
        category="application_edits",
        split="held_out",
        request=(
            "Our shop charged 499 cents delivery on every basket. Marketing "
            "now promises free delivery once the subtotal reaches 5000 cents, "
            "while smaller baskets keep paying the old fee. Amounts are whole "
            "cents. Rewrite the body of delivery_fee to follow the new rule "
            "and leave the total function as it is."
        ),
        source=(
            "module held.checkout;\n"
            "\n"
            '@id("checkout.delivery_fee")\n'
            "fn delivery_fee(subtotal: i64) -> i64\n"
            "{\n"
            "    @HOLE@\n"
            "}\n"
            "\n"
            '@id("checkout.total")\n'
            "fn total(subtotal: i64) -> i64\n"
            "{\n"
            "    subtotal + delivery_fee(subtotal)\n"
            "}\n"
            "\n"
            '@id("checkout.main")\n'
            "fn main() -> i64\n"
            "{\n"
            "    total(@INPUT@)\n"
            "}\n"
        ),
        choices=[
            "499",
            "if subtotal >= 5000 { 499 } else { 0 }",
            "if subtotal >= 5000 { 0 } else { 499 }",
        ],
        correct=2,
        public="1200",
        withheld="73184614",
        expected=[1699, 73184614],
    ),
]
