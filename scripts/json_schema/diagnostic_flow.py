"""Indexed traversal for the opt-in v5 generated validator."""


class Flow:
    # Non-positive state is the negated number of failures still to skip.
    # A positive result is final. In the older profiles only 0 can continue.
    diagnostics = False

    @property
    def active(self):
        return "err <= 0" if self.diagnostics else "err == 0"

    @property
    def parameter(self):
        return ", skip: i64" if self.diagnostics else ""

    def assign(self, test, code):
        return f"err = if {self.active} && ({test}) {{ {code} }} else {{ err }};"

    def predicate(self, path, arg="pos"):
        # Predicates always ask about validity. Consuming the caller's skip
        # counter here could change branch selection on later queries.
        if self.diagnostics:
            return f"{self.names[path]}(input, {arg}, 0)"
        return self.call(path, arg)


RECORD = """@id("schema.generated.record_failure")
fn record_failure(state: i64, code: i64, pos: usize) -> i64
{
    if state < 0 { state + 1 } else { code * 4096 + i64_from_usize(pos) }
}"""

API = """@id("schema.generated.diagnose")
fn diagnose(input: borrow Slice<u8>, index: i64) -> i64
{
    if index < 0 || index > 64 { return -1; }
    if byte_len(input) > 4096usize { return if index == 0 { 2 } else { 0 }; }
    if strict_end(input, 32usize, 1) != byte_len(input) { return if index == 0 { 1 } else { 0 }; }
    if !within_domain(input) { return if index == 0 { 2 } else { 0 }; }
    let word = rule0(input, root(input), 0 - index);
    if word > 0 { word } else { 0 }
}

@id("schema.generated.validate")
fn validate(input: borrow Slice<u8>) -> i64
{
    let word = diagnose(input, 0);
    if word < 4096 { word } else { word / 4096 }
}"""
