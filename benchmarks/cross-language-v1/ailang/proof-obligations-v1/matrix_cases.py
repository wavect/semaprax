"""Matched sources for the obligation matrix.

`truth` states what checked execution does on the whole declared domain. It is
never a predicted tool verdict. None marks an obligation whose answer depends on
whether a caller is checked against its helper's body or only its guarantee.
"""
from dataclasses import dataclass, field
import re

MAIN = b'@id("app.main")'
ENTRY = MAIN + b"\nfn main() -> i64\n%s{\n    %s\n}\n"


@dataclass(frozen=True)
class Case:
    category: str
    kind: str  # "true", "false" or "weak"
    module: str
    body: bytes  # SEMAPRAX declarations without the entry point
    ail: bytes
    targets: dict  # SEMAPRAX declaration ID -> AILANG function name
    truth: dict  # AILANG function name -> True, False or None
    contracted_entry: bool = True
    helpers: dict = field(default_factory=dict)  # caller -> direct callees
    bounded: dict = field(default_factory=dict)  # lane -> why a proof is bounded
    probe: tuple = ()  # (AILANG expression, SEMAPRAX expression, integer result)

    @property
    def name(self):
        return f"{self.category}.{self.kind}"

    @property
    def spx(self):
        clause = b"    ensures result == 0\n" if self.contracted_entry else b""
        return self.body + ENTRY % (clause, b"0")

    def probe_spx(self):
        return self.body + ENTRY % (b"", self.probe[1].encode())


def once(data, old, new):
    if data.count(old) != 1:
        raise ValueError("fixture anchor changed")
    return data.replace(old, new, 1)


def before_main(data):
    if data.count(MAIN) != 1:
        raise ValueError("fixture entry changed")
    return data[: data.index(MAIN)]


def without(data, name, pattern):
    """Remove one function, up to the next function or the end of the text."""
    found = list(re.finditer(pattern, data))
    chosen = [i for i, m in enumerate(found) if m.group(1) == name.encode()]
    if len(chosen) != 1:
        raise ValueError("fixture function changed")
    at = chosen[0]
    end = found[at + 1].start() if at + 1 < len(found) else len(data)
    return data[: found[at].start()] + data[end:]


AIL_FN = rb"(?m)^export pure func (\w+)"
SPX_FN = rb'(?m)^@id\("([^"]+)"\)\s*fn '


def records(square):
    for kind, label in (("true", "exact"), ("false", "false"), ("weak", "weak")):
        spx, ail = square[label]
        yield Case("records", kind, "square", before_main(spx), ail,
                   {"square.bounded": "bounded"}, {"bounded": kind != "false"},
                   contracted_entry=False)


def variants():
    spx = b'''module variants;
@id("choice.type")
variant Choice {
    @id("choice.picked")
    Picked {
        @id("choice.value")
        value: i64,
    },
    @id("choice.missing")
    Missing,
}
@id("choice.step")
fn step(x: i64) -> i64
    ensures %s
{
    let choice = if x == 0 { Choice::Missing {} } else { Choice::Picked { value: x } };
    match choice { Choice::Picked { value: v } => v, Choice::Missing {} => 0, }
}
'''
    ail = b'''module variants
export type Choice = Picked(int) | Missing
export pure func step(x: int) -> int
  ensures { %s }
{ match (if x == 0 then Missing else Picked(x)) { Picked(v) => v, Missing => 0 } }
'''
    for kind, clause in (("true", b"result == x"), ("false", b"result >= 0"), ("weak", b"result >= x")):
        yield Case("variants", kind, "variants", spx % clause, ail % clause,
                   {"choice.step": "step"}, {"step": kind != "false"},
                   probe=("step(5)", "step(5)", 5))


def utf8(root):
    spx = before_main((root / "record_text.spx").read_bytes())
    ail = (root / "record_text.ail").read_bytes()
    rest = {"contracted_entry": False}
    for kind, keep, drop in (("true", "control", "faulty"), ("false", "faulty", "control"), ("weak", "faulty", "control")):
        s = without(spx, "record_text." + drop, SPX_FN)
        a = without(ail, drop, AIL_FN)
        if kind == "weak":
            s = once(s, b"ensures result == true", b"ensures result == true || result == false")
            a = once(a, b"ensures { result == true }", b"ensures { result == true || result == false }")
        yield Case("utf8", kind, "record_text", s, a, {"record_text." + keep: keep},
                   {keep: kind != "false"}, **rest, probe=(
                       f'if {keep}({{title: Some("éclair")}}) then 1 else 0',
                       f'if ({keep}(Input {{ title: Some("éclair") }})) {{ 1 }} else {{ 0 }}', 1)
                   if kind == "true" else ())


def nested_calls(root):
    spx = before_main((root / "shipping.spx").read_bytes())
    ail = (root / "shipping.ail").read_bytes()
    targets = {"shipping.step": "step", "shipping.total": "total", "shipping.plan": "plan"}
    helpers = {"total": ["step"], "plan": ["total"]}
    common = dict(contracted_entry=False, helpers=helpers, probe=("plan(5)", "plan(5)", 5))
    yield Case("nested_calls", "false", "shipping", spx, ail, targets,
               {"step": True, "total": False, "plan": None}, **common)
    spx = once(spx, b"if r.enabled {", b"if r.enabled && r.n >= 0 {")
    ail = once(ail, b"if r.enabled then", b"if r.enabled && r.n >= 0 then")
    holds = dict.fromkeys(targets.values(), True)
    yield Case("nested_calls", "weak", "shipping", spx, ail, targets, holds, **common)
    used = b"(r.enabled && r.n >= 0)"
    total = b"(!" + used + b" || result == r.n) && (" + used + b" || result == 0)"
    clauses = (b"result == n", total, b"(n < 0 || result == n) && (n >= 0 || result == 0)")
    for clause in clauses:
        # Each pass strengthens the first remaining weak guarantee in source order.
        if b"ensures result >= 0" not in spx or b"ensures { result >= 0 }" not in ail:
            raise ValueError("fixture guarantees changed")
        spx = spx.replace(b"ensures result >= 0", b"ensures " + clause, 1)
        ail = ail.replace(b"ensures { result >= 0 }", b"ensures { " + clause + b" }", 1)
    yield Case("nested_calls", "true", "shipping", spx, ail, targets, holds, **common)


def recursion(root, review):
    spx = before_main((review / "record-countdown.spx").read_bytes())
    ail = (root / "countdown.ail").read_bytes()
    common = dict(contracted_entry=False, probe=(
        "if down({count: 3, enabled: true}) then 1 else 0",
        "if (down(Countdown { count: 3, enabled: true })) { 1 } else { 0 }", 1))
    unrolled = {"ailang": "recursion is checked by bounded unrolling"}
    for kind, clause in (("true", b"result == d.enabled"), ("false", b"result == true"),
                         ("weak", b"result == d.enabled || !d.enabled")):
        yield Case("recursion", kind, "countdown",
                   once(spx, b"ensures result == d.enabled", b"ensures " + clause),
                   once(ail, b"ensures { result == d.enabled }", b"ensures { " + clause + b" }"),
                   {"countdown.down": "down"}, {"down": kind != "false"},
                   bounded=unrolled, **common)
    limit = b"d.count >= 0 && d.count <= 3"
    small = once(ail, b"requires { d.count >= 0 }", b"requires { " + limit + b" }")
    small = once(small, b"export pure func down", b"@verify(depth: 6)\nexport pure func down")
    yield Case("recursion_bounded", "true", "countdown",
               once(spx, b"requires d.count >= 0", b"requires " + limit), small,
               {"countdown.down": "down"}, {"down": True}, bounded=unrolled, **common)


def collections(root):
    spx = before_main((root / "manifest_names.spx").read_bytes())
    ail = without((root / "manifest_names.ail").read_bytes(), "control", AIL_FN)
    targets = {"manifest.valid": "valid"}
    limit = "the precondition admits at most eight elements"
    common = dict(bounded={"semaprax": limit, "ailang": limit})
    yield Case("collections", "false", "manifest_names", spx, ail, targets, {"valid": False}, **common)
    yield Case("collections", "true", "manifest_names",
               once(spx, b"    requires names.len() <= 8usize\n",
                    b'    requires names.len() <= 8usize\n    requires forall name in names: str_starts_with(name, str"pkg-")\n'),
               once(ail, b"length(names) <= 8", b'length(names) <= 8 && all(\\name. startsWith(name, "pkg-"), names)'),
               targets, {"valid": True}, **common)
    yield Case("collections", "weak", "manifest_names",
               once(spx, b'ensures forall name in names: str_starts_with(name, str"pkg-")',
                    b"ensures result == true || result == false"),
               once(ail, b'ensures { all(\\name. startsWith(name, "pkg-"), names) }',
                    b"ensures { result == true || result == false }"),
               targets, {"valid": True}, **common)


def generics():
    spx = b'''module generics;
@id("generic.choose")
fn choose<T>(x: T, y: T) -> T
    ensures %s
{ %s }
@id("generic.pick")
fn pick(x: i64, y: i64) -> i64
    ensures %s
{ choose<i64>(x, y) }
'''
    ail = b'''module generics
export pure func choose[a](x: a, y: a) -> a
  ensures { %s }
{ %s }
export pure func pick(x: int, y: int) -> int
  ensures { %s }
{ choose(x, y) }
'''
    either = b"result == x || result == y"
    for kind, clause, value, truth in (
            ("true", b"result == x", b"x", {"choose": True, "pick": True}),
            ("false", b"result == x", b"y", {"choose": False, "pick": None}),
            ("weak", either, b"y", {"choose": True, "pick": True})):
        yield Case("generics", kind, "generics", spx % (clause, value, clause), ail % (clause, value, clause),
                   {"generic.choose": "choose", "generic.pick": "pick"}, truth,
                   helpers={"pick": ["choose"]}, probe=("pick(4, 4)", "pick(4, 4)", 4))


def scalar(category, module, name, spx_args, ail_args, body, rows, probe):
    for kind, requires, ensures in rows:
        spx = f"module {module};\n@id(\"{module}.{name}\")\nfn {name}({spx_args}) -> i64\n"
        ail = f"module {module}\nexport pure func {name}({ail_args}) -> int\n"
        if requires:
            spx += f"    requires {requires}\n"
            ail += f"  requires {{ {requires} }}\n"
        spx += f"    ensures {ensures}\n{{ {body} }}\n"
        ail += f"  ensures {{ {ensures} }}\n{{ {body} }}\n"
        yield Case(category, kind, module, spx.encode(), ail.encode(), {f"{module}.{name}": name},
                   {name: kind != "false"}, probe=probe)


def calendar(root):
    spx = before_main((root / "calendar/calendar.spx").read_bytes())
    ail = (root / "calendar/calendar.ail").read_bytes()
    ail = once(ail, b"export func main() -> int ! {} { days(2, 1900) }", b"")
    body = b"y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)"
    ail_body = b"(y % 4 == 0) && ((y % 100 != 0) || (y % 400 == 0))"
    targets = {"date.leap": "leap", "date.days": "days"}
    common = dict(helpers={"days": ["leap"]}, probe=("days(2, 1900)", "days(2, 1900)", 28))
    holds = {"leap": True, "days": True}
    yield Case("application_calendar", "true", "calendar", spx, ail, targets, holds, **common)
    bad_spx, bad_ail = once(spx, body, b"y % 4 == 0"), once(ail, ail_body, b"y % 4 == 0")
    yield Case("application_calendar", "false", "calendar", bad_spx, bad_ail, targets,
               {"leap": False, "days": None}, **common)
    any_bool = b"result == true || result == false"
    yield Case("application_calendar", "weak", "calendar",
               once(bad_spx, b"ensures result == (y % 4 == 0 && y % 100 != 0 || y % 400 == 0)", b"ensures " + any_bool),
               once(bad_ail, b"ensures { result == (((y % 4 == 0) && (y % 100 != 0)) || (y % 400 == 0)) }",
                    b"ensures { " + any_bool + b" }"),
               targets, holds, **{**common, "probe": ("days(2, 1900)", "days(2, 1900)", 29)})


def checkout(root):
    """The two predicates of application-repair, joined into one module."""
    app = root / "application-repair"
    for path, text in (("ail/age.ail", b"age > 18"), ("spx/src/age.spx", b"age > 18"),
                       ("ail/discount.ail", b"total > 100"), ("spx/src/discount.spx", b"total > 100")):
        if (app / path).read_bytes().count(text) != 1:
            raise ValueError("application predicate changed")
    spx = '''module checkout;
@id("checkout.adult")
fn adult(age: i64) -> bool
    ensures {adult}
{{ age {op} 18 }}
@id("checkout.discounted")
fn discounted(total: i64) -> bool
    ensures {discounted}
{{ total {op} 100 }}
@id("checkout.flags")
fn checkout_flags(age: i64, total: i64) -> i64
    ensures {flags}
{{ (if adult(age) {{ 1 }} else {{ 0 }}) + (if discounted(total) {{ 2 }} else {{ 0 }}) }}
'''
    ail = '''module checkout
export pure func adult(age: int) -> bool
  ensures {{ {adult} }}
{{ age {op} 18 }}
export pure func discounted(total: int) -> bool
  ensures {{ {discounted} }}
{{ total {op} 100 }}
export pure func checkout_flags(age: int, total: int) -> int
  ensures {{ {flags} }}
{{ (if adult(age) then 1 else 0) + (if discounted(total) then 2 else 0) }}
'''
    limits = "result >= 0 && result <= 3"
    exact = dict(
        adult="result == (age >= 18)", discounted="result == (total >= 100)",
        flags=f"({limits}) && ((result == 1 || result == 3) == (age >= 18)) && ((result == 2 || result == 3) == (total >= 100))")
    loose = dict(adult="result == true || result == false", discounted="result == true || result == false", flags=limits)
    names = ("adult", "discounted", "checkout_flags")
    holds = dict.fromkeys(names, True)
    for kind, op, clauses, truth in (
            ("true", ">=", exact, holds),
            ("false", ">", exact, {"adult": False, "discounted": False, "checkout_flags": None}),
            ("weak", ">", loose, holds)):
        values = dict(clauses, op=op)
        yield Case("application_checkout", kind, "checkout", spx.format(**values).encode(), ail.format(**values).encode(),
                   dict(zip(("checkout.adult", "checkout.discounted", "checkout.flags"), names)), truth,
                   helpers={"checkout_flags": ["adult", "discounted"]},
                   probe=("checkout_flags(18, 100)", "checkout_flags(18, 100)", 3 if op == ">=" else 0))


def build(root, review, square):
    top = "9223372036854775807"
    cases = [
        *records(square), *variants(), *utf8(root), *nested_calls(root),
        *recursion(root, review), *collections(root), *generics(),
        *scalar("overflow", "overflow", "increment", "x: i64", "x: int", "x + 1", (
            ("true", f"x < {top}", "result - 1 == x"),
            ("false", "", "result > x"),
            ("weak", f"x < {top}", "result >= x")), ("increment(4)", "increment(4)", 5)),
        *scalar("failure_path", "division", "share", "parts: i64", "parts: int", "100 / parts", (
            ("true", "parts >= 1 && parts <= 4", "(parts != 1 || result == 100) && (parts != 2 || result == 50) && (parts != 3 || result == 33) && (parts != 4 || result == 25)"),
            ("false", "parts >= 0 && parts <= 4", "result >= 0"),
            ("weak", "parts >= 1 && parts <= 4", "result >= 0")), ("share(4)", "share(4)", 25)),
        *calendar(root), *checkout(root),
    ]
    if len({case.name for case in cases}) != len(cases):
        raise ValueError("duplicate matrix case")
    for case in cases:
        if set(case.targets.values()) != set(case.truth) or b"func main" in case.ail:
            raise ValueError("invalid matrix case")
    return cases
