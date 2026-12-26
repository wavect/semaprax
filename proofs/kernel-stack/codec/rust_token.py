"""One ordinary quoted .spx token through the scalar Wasm literal path.

The trusted rustc compiles the pinned lexer, including its integer submodule.
Only the lexer inputs travel on stdin. The controls assume Rust's valid UTF-8
str, scalar iteration, radix conversion, char::from_u32 and String::push.
The lexer diagnostic stand-in retains the code and span, not help or wording.
We pin the ordinary parser and HIR forwarding sites and exercise their value
expressions with minimal types. Token rewrites, parsing a module, resolution,
ownership and the traversal that selects occurrences remain assumptions.
The successful Vec sink and scalar-only limits of rust_table.py apply.
"""

from hashlib import sha256
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
SRC = ROOT / "src"
TABLE = runpy.run_path(str(HERE / "rust_table.py"))
PINS = {
    "lexer.rs": "531d02b3226028e01eb69c5bd4aee5701c8bb71b11b3b761a6eb2fdc815fe8b9",
    "lexer/integers.rs": "79df041c4c93a70f98ff05d38141a8e7015a26a9fc814570ab18d8f98e9f1954",
}
SPAN = b"""#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}
"""
ATOM = b"""            TokenKind::String(value) => Expr {
                kind: ExprKind::String(value),
                span: token.span,
            },
"""
RESOLVE = b"""                    ExprKind::String(value) => {
                        let ty = ResolvedType::String;
                        results.push(ResolvedExpr {
                            id: paths.at(path).expression_id(function),
                            ownership: self.expression_ownership(
                                &ty,
                                OwnershipMode::Own,
                                expr.span,
                            )?,
                            ty,
                            kind: ResolvedExprKind::String(value.clone()),
                            span: expr.span,
                        });
                    }
"""
COLLECT = b"""        if let ResolvedExprKind::String(value) = &expression.kind {
            data.intern(value)?;
        }
"""
FORWARD = {
    "ast.rs": SPAN,
    "parser/prefix_atoms.rs": ATOM,
    "hir/resolve_expr.rs": RESOLVE,
    "wasm.rs": COLLECT,
}


def require_source(name, source):
    if name in PINS:
        if sha256(source).hexdigest() != PINS[name]:
            raise ValueError(f"review the lexer in {name}")
    elif source.count(FORWARD[name]) != 1:
        raise ValueError(f"review string forwarding in {name}")


def binding():
    """Check all pins before compiling the harness or emitting a Lean unit."""
    sources = {}
    for name in (*PINS, *FORWARD):
        source = (SRC / name).read_bytes()
        require_source(name, source)
        sources[name] = source
    kind = b"kind: ResolvedExprKind::String(value.clone()),"
    if RESOLVE.count(kind) != 1:
        raise ValueError("review the HIR string expression")
    unit = b"\n".join((
        TABLE["binding"](), b"mod ast {", SPAN, b"}",
        br"""
mod diagnostic {
    use crate::ast::Span;
    #[derive(Debug)]
    pub struct Diagnostic { pub code: &'static str, pub span: Span }
    impl Diagnostic {
        pub fn error(code: &'static str, _: impl Into<String>, span: Span) -> Self {
            Self { code, span }
        }
        pub fn at_path(self, _: &str) -> Self { self }
        pub fn with_help(self, _: impl Into<String>) -> Self { self }
    }
}
mod lexer;
use lexer::{Token, TokenKind};
enum ExprKind { String(String) }
struct Expr { kind: ExprKind, span: ast::Span }
struct ResolvedExpr { kind: ResolvedExprKind }

fn forward(token: Token) -> ResolvedExpr {
    let expr = match token.kind {
""", ATOM, br"""
        _ => panic!("expected a string token"),
    };
    assert_eq!(expr.span, token.span);
    let ExprKind::String(value) = &expr.kind;
    ResolvedExpr {
""", kind, br"""
    }
}
#[allow(irrefutable_let_patterns)]
fn visit(data: &mut StringData, expression: &ResolvedExpr) -> Result<(), Diagnostic> {
""", COLLECT, b"    Ok(())\n}",
    ))
    return unit, sources["lexer.rs"], sources["lexer/integers.rs"]


def drift_controls():
    changes = [
        (b"return self.string_token(", b"return self.char_token("),
        (b"digits.len() > 6", b"digits.len() > 7"),
        (b"from_str_radix(&digits, 16)", b"from_str_radix(&digits, 10)"),
        (b"char::from_u32(scalar)", b"char::from_u32(0)"),
        (b"value.push(scalar)", b"value.push('x')"),
        (b"character.len_utf8()", b"1"),
        (b"SPX-P005", b"SPX-P004"),
    ]
    lexer = (SRC / "lexer.rs").read_bytes()
    mutations = []
    for old, new in changes:
        if old not in lexer:
            raise AssertionError(f"missing drift site {old!r}")
        mutations.append(("lexer.rs", lexer.replace(old, new, 1)))
    for name, snippet in FORWARD.items():
        source = (SRC / name).read_bytes()
        mutations.append((name, source.replace(snippet, b"", 1)))
        mutations.append((name, source + snippet))
    for name, changed in mutations:
        try:
            require_source(name, changed)
        except ValueError:
            continue
        raise AssertionError(f"unnoticed source drift in {name}")
    return len(mutations)


# Start after actual multibyte trivia. Splitting each input at its expected
# stop tests the first unconsumed character as well as the byte count.
PREFIX = "// π\n  "
SUFFIX = ' + "次"'


def cases():
    simple = r'''"' \n\r\t\"\'\\"'''
    for token, decoded in (
        ('""', ""),
        ('"é"', "é"),
        (r'"\u{e9}"', "é"),
        (r'"\u{0000E9}"', "é"),
        (r'"e\u{301}"', "e\u0301"),
        ('"e\u0301"', "e\u0301"),
        (simple, "' \n\r\t\"'\\"),
        ('"a\nb\r\nc"', "a\nb\r\nc"),
        ('"a\0b"', "a\0b"),
        (r'"a\u{0}b"', "a\0b"),
        (r'"\u{22}\u{5c}n"', '"\\n'),
        ('"λ😀é"', "λ😀é"),
    ):
        yield token, SUFFIX, "", decoded
    for scalar in (0, 0x7F, 0x80, 0x7FF, 0x800, 0xD7FF, 0xE000,
                   0xFFFF, 0x10000, 0x10FFFF):
        yield f'"{chr(scalar)}"', SUFFIX, "", chr(scalar)
        yield f'"\\u{{{scalar:X}}}"', SUFFIX, "", chr(scalar)
    for partial in ('"', '"é', '"abc\\', r'"abc\"', r'"\u{1F600}'):
        yield partial, "", "SPX-P004", ""
    for partial, rest in (
        (r'"\0', '"'), (r'"\b', '"'), (r'"\x', '41"'), ('"\\λ', '"'),
        (r'"\u', 'Z"'), (r'"\u', ""), (r'"\u{', ""),
        (r'"\u{', 'G}"'), (r'"\u{41', '"'), (r'"\u{41', ""),
        (r'"\u{}', '"'), (r'"\u{0000000}', '"'), (r'"\u{D800}', '"'),
        (r'"\u{dFff}', '"'), (r'"\u{110000}', '"'), (r'"\u{FFFFFF}', '"'),
    ):
        yield partial, rest, "SPX-P005", ""


# This shim is appended in the same Rust module to reach the private scanner.
SCAN = br"""
pub fn first(source: &str) -> Result<Token, Diagnostic> {
    let mut scan = Lexer {
        source, path: "token.spx", offset: 0, line: 1, column: 1,
        token_on_line: false, previous_token_line: 0, comments: None,
    };
    scan.skip_trivia();
    let result = scan.next_token();
    let whole = lex(source, "token.spx");
    match (&result, &whole) {
        (Ok(token), Ok(all)) => {
            assert_eq!(token.kind, all[0].kind);
            assert_eq!(token.span, all[0].span);
            assert_eq!(token.span.end, scan.offset);
        }
        (Err(one), Err(all)) => {
            assert_eq!((one.code, one.span), (all.code, all.span));
            assert_eq!(one.span.end, scan.offset);
        }
        _ => panic!("inconsistent lexer result"),
    }
    result
}
"""

DRIVER = br"""
use std::io::{Read, Write};
fn number(input: &mut impl Read) -> usize {
    let mut n = [0; 4];
    input.read_exact(&mut n).unwrap();
    u32::from_le_bytes(n) as usize
}
fn frame(out: &mut impl Write, bytes: &[u8]) {
    out.write_all(&(bytes.len() as u32).to_le_bytes()).unwrap();
    out.write_all(bytes).unwrap();
}
fn main() {
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    let mut table = StringData::default();
    let mut values = Vec::new();
    for _ in 0..number(&mut input) {
        let mut bytes = vec![0; number(&mut input)];
        input.read_exact(&mut bytes).unwrap();
        let source = std::str::from_utf8(&bytes).unwrap();
        let span = match lexer::first(source) {
            Ok(token) => {
                let span = token.span;
                let expression = forward(token);
                visit(&mut table, &expression).unwrap();
                let ResolvedExprKind::String(value) = &expression.kind;
                frame(&mut out, b"");
                frame(&mut out, value.as_bytes());
                values.push(expression.kind);
                span
            }
            Err(error) => {
                frame(&mut out, error.code.as_bytes());
                frame(&mut out, b"");
                error.span
            }
        };
        for n in [span.start, span.end, span.line, span.column] {
            out.write_all(&(n as u32).to_le_bytes()).unwrap();
        }
        frame(&mut out, &bytes[span.end..]);
    }
    let end = table.end(0).unwrap();
    frame(&mut out, &[(table.offsets.len() as u32).to_le_bytes(), end.to_le_bytes()].concat());
    frame(&mut out, &sections(&table, true).unwrap());
    for expr in values {
        let mut out_code = Vec::new();
        operand(&mut out_code, Layout { string_data: Some(&table) }, &expr).unwrap();
        frame(&mut out, &out_code);
    }
}
"""


def frame(data):
    return len(data).to_bytes(4, "little") + data


def run(bound):
    unit, lexer, integers = bound
    samples = list(cases())
    wire = bytearray(len(samples).to_bytes(4, "little"))
    expected = []
    values = []
    for token, suffix, code, decoded in samples:
        wire.extend(frame((PREFIX + token + suffix).encode()))
        value = decoded.encode()
        if not code:
            values.append(value)
        start = len(PREFIX.encode())
        location = (start, start + len(token.encode()), 2, 3)
        expected.append(frame(code.encode()) + frame(value) +
                        b"".join(n.to_bytes(4, "little") for n in location) +
                        frame(suffix.encode()))
    expected.extend(frame(data) for data in TABLE["reference"](True, values))
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target, prefix="rust-token-") as work:
        source, binary = Path(work) / "token.rs", Path(work) / "token"
        source.write_bytes(unit + DRIVER)
        source.with_name("lexer.rs").write_bytes(lexer + SCAN)
        (source.parent / "lexer").mkdir()
        (source.parent / "lexer/integers.rs").write_bytes(integers)
        subprocess.run(["rustc", "--edition=2021", source, "-o", binary], check=True,
                       cwd=work, env=dict(os.environ, TMPDIR=work), timeout=60)
        actual = subprocess.check_output([binary], input=wire, cwd=work, timeout=10)
    for index, chunk in enumerate(expected):
        if not actual.startswith(chunk):
            label = repr(samples[index]) if index < len(samples) else f"table frame {index - len(samples)}"
            raise AssertionError(f"Rust token mismatch at {label}")
        actual = actual[len(chunk):]
    if actual:
        raise AssertionError("unexpected trailing bytes")
    return len(values), len(samples) - len(values)


def lean_unit(*, headers=False):
    return b"\n".join((
        TABLE["lean_unit"](headers=headers), (HERE / "RustEscapes.lean").read_bytes(),
        (HERE / "RustToken.lean").read_bytes(),
    ))


def main():
    bound = binding()
    if sys.argv[1:] == ["--lean"]:
        sys.stdout.buffer.write(lean_unit())
        return
    if len(sys.argv) != 1:
        raise SystemExit("usage: rust_token.py [--lean]")
    rejected = drift_controls()
    accepted, errors = run(bound)
    print(f"Rust string tokens passed {accepted} values, {errors} errors and {rejected} drift controls")


if __name__ == "__main__":
    main()
