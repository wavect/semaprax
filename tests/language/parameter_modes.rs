//! A parameter mode that is not written is chosen from the body (#3052).

use crate::copy_try_engines::engines_return;
use semaprax::{format, graph, parse, verify};
use std::path::Path;

const EXPLICIT: &str = r#"module app.modes;

@id("app.person")
record Person {
    @id("app.person.name")
    name: string,
    @id("app.person.age")
    age: i64,
}

@id("app.team")
record Team {
    @id("app.team.scores")
    scores: Vec<i64>,
}

@id("app.shelf")
class Shelf {
    @id("app.shelf.base")
    base: i64,

    @id("app.shelf.count")
    fn count(self: Shelf, items: borrow Vec<i64>) -> i64
    {
        self.base + items.len()
    }
}

@id("app.age")
fn age(p: borrow Person) -> i64 { p.age }

@id("app.total")
fn total(v: borrow Vec<i64>) -> i64 {
    let mut t = 0;
    for x in v { t += x; }
    t
}

@id("app.look")
fn look(m: borrow Map<string, i64>) -> i64 { m["x"] }

@id("app.show")
fn show(r: own Result<string, i64>) -> string {
    match r { Ok(s) => s, Err(e) => string_from_i64(e), }
}

@id("app.peek")
fn peek(r: borrow Option<string>) -> i64 {
    match borrow r { Some(s) => string_len(s), None => 0, }
}

@id("app.more")
fn more(v: own Vec<i64>) -> Vec<i64> { let mut b = v; b.push(1); b }

@id("app.grow")
fn grow(v: own Vec<i64>) -> Vec<i64> { more(v) }

@id("app.team_of")
fn team_of(v: own Vec<i64>) -> Team { Team { scores: v } }

@id("app.scores")
fn scores(t: own Team) -> Vec<i64> { t.scores }

@id("app.best")
fn best(t: borrow Team) -> i64 { total(t.scores) }

@id("app.pick")
fn pick(v: own Vec<i64>, n: i64) -> Vec<i64> {
    if n > 0 { pick(v, n - 1) } else { v }
}

@id("app.even")
fn even(v: borrow Vec<i64>, n: i64) -> i64 { if n == 0 { v.len() } else { odd(v, n - 1) } }

@id("app.odd")
fn odd(v: borrow Vec<i64>, n: i64) -> i64 { if n == 0 { 0 } else { even(v, n - 1) } }

@id("app.ping")
fn ping(v: own Vec<i64>, n: i64) -> Vec<i64> { if n == 0 { v } else { pong(v, n - 1) } }

@id("app.pong")
fn pong(v: own Vec<i64>, n: i64) -> Vec<i64> { ping(v, n) }

@id("app.first")
fn first(text: borrow str) -> i64 { str_len_bytes(text) }

@id("app.main")
fn main() -> i64 {
    let p = Person { name: "ada", age: 36 };
    let v: Vec<i64> = [1, 2, 3];
    let mut m = map_new<string, i64>(4usize);
    m.insert("x", 7);
    let o = Option<string>::Some { value: "four" };
    let shelf = Shelf { base: 100 };
    let shown = show(Result<string, i64>::Err { error: 12 });
    let grown: Vec<i64> = grow(vec_of<i64>(5));
    let team = team_of(vec_of<i64>(4, 4));
    let kept: Vec<i64> = scores(team_of(vec_of<i64>(9)));
    let chosen: Vec<i64> = pick(vec_of<i64>(1, 1), 2);
    let sent: Vec<i64> = ping(vec_of<i64>(1), 3);
    let word = "hello";
    age(p) + age(p) + total(v) + total(v) + look(m) + look(m) + peek(o) + peek(o)
        + shelf.count(v) + shelf.count(v) + string_len(shown) + grown.len() + best(team) + best(team)
        + kept.len() + chosen.len() + even(v, 4) + odd(v, 3) + sent.len()
        + first(string_as_str(word))
}
"#;

/// [`EXPLICIT`] with no mode written, in a signature or on a `match`.
fn omitted() -> String {
    EXPLICIT
        .replace(": own ", ": ")
        .replace(": borrow ", ": ")
        .replace("match borrow ", "match ")
}

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("modes.spx")).unwrap()
}

fn errors(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    let mut found = verify::verify(&program(source));
    found.retain(|item| item.severity.is_error());
    found
}

#[test]
fn every_omitted_mode_is_the_one_the_body_needs() {
    let source = omitted();
    assert!(!source.contains(": own ") && !source.contains("borrow "));
    let chosen = program(&source);
    let canonical = format::canonical(&chosen);
    assert_eq!(canonical, format::canonical(&program(EXPLICIT)));
    let reparsed = program(&canonical);
    assert_eq!(format::canonical(&reparsed), canonical);
    assert_eq!(
        graph::to_json(&chosen).unwrap(),
        graph::to_json(&reparsed).unwrap()
    );
    assert!(errors(&source).is_empty(), "{:?}", errors(&source));
}

#[test]
fn omitted_modes_run_in_the_interpreter_and_natively() {
    // The CLI, whose interpreter also runs maps and owning outcomes.
    for native in [false, true] {
        let output = crate::probes::run_cli(&omitted(), "parameter-modes", native);
        let text = String::from_utf8_lossy(&output.stdout);
        assert_eq!(text.trim(), "347", "native={native}: {output:?}");
    }
}

/// Vectors only, which the Wasm probe also hosts.
const VECTORS: &str = r#"module app.sub;

@id("app.total")
fn total(v: Vec<i64>) -> i64 { let mut t = 0; for x in v { t += x; } t }

@id("app.more")
fn more(v: Vec<i64>) -> Vec<i64> { let mut b = v; b.push(1); b }

@id("app.pick")
fn pick(v: Vec<i64>, n: i64) -> Vec<i64> { if n > 0 { pick(v, n - 1) } else { v } }

@id("app.even")
fn even(v: Vec<i64>, n: i64) -> i64 { if n == 0 { v.len() } else { odd(v, n - 1) } }

@id("app.odd")
fn odd(v: Vec<i64>, n: i64) -> i64 { if n == 0 { 0 } else { even(v, n - 1) } }

@id("app.main")
fn main() -> i64 {
    let v: Vec<i64> = [1, 2, 3];
    let grown: Vec<i64> = more(vec_of<i64>(5));
    let chosen: Vec<i64> = pick(vec_of<i64>(1, 1), 2);
    total(v) + total(v) + total(grown) + chosen.len() + even(v, 4) + even(v, 2)
}
"#;

#[test]
fn omitted_modes_run_on_every_engine() {
    engines_return(VECTORS, "parameter-modes-vectors", 26);
}

#[test]
fn a_use_after_a_chosen_move_names_the_place() {
    let source = r#"module app.n;
@id("app.keep") fn keep(v: Vec<i64>) -> Vec<i64> { v }
@id("app.total") fn total(v: Vec<i64>) -> i64 { v.len() }
@id("app.main")
fn main() -> i64 {
    let v: Vec<i64> = [1];
    let a: Vec<i64> = keep(v);
    total(v) + total(a)
}
"#;
    let found = errors(source);
    let moved = found.iter().find(|item| item.code == "SPX-O101").unwrap();
    let help = moved.help.as_deref().unwrap();
    assert!(
        help.contains("`keep` takes `v` as `own` because line 2,"),
        "{help}"
    );
    assert!(help.contains("returns it"), "{help}");
}

/// A written mode keeps its refusals, and a signature without a body keeps
/// what it says.
#[test]
fn written_modes_and_signatures_without_a_body_are_untouched() {
    let wrong = r#"module app.w;
@id("app.keep") fn keep(v: borrow Vec<i64>) -> Vec<i64> { v }
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(errors(wrong).iter().any(|item| item.code == "SPX-O104"));
    let host = r#"module app.host;
@id("app.h")
interface Host permits { } {
    @id("app.h.put")
    import fn put(data: str) -> unit effects { } failure infallible consumes data always;
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(format::canonical(&program(host)).contains("put(data: str)"));
}

/// Two files of a Project: `fmt` knows from the other one that the imported
/// record owns a text.
#[test]
fn an_imported_record_that_owns_has_a_mode() {
    let data = r#"module app.data;
@id("app.data.person") record Person { @id("app.data.person.name") name: string, @id("app.data.person.age") age: i64, }
@id("app.data.point") record Point { @id("app.data.point.x") x: i64, }
"#;
    let main = r#"module app.main;
use type @id("app.data.person") from app.data as Person;
use type @id("app.data.point") from app.data as Point;

@id("app.main.age")
fn age(p: Person, at: Point) -> i64 { p.age + at.x }

@id("app.main.main")
fn main() -> i64 { 0 }
"#;
    let records = semaprax::ProjectRecords::of([data, main]);
    let printed = semaprax::formatted_among(main, "main.spx", &records).unwrap();
    assert!(
        printed.contains("fn age(p: borrow Person, at: Point)"),
        "{printed}"
    );
}

/// A call of an imported function that replaces the text it reads names the
/// result first, as a call in one file does.
#[test]
fn a_text_that_an_imported_function_reads_is_replaced() {
    let core = r#"module app.core;
@id("app.core.pad") fn pad(text: borrow str, by: borrow str) -> string { string_from_str(text) }
"#;
    let main = r#"module app.main;
use function @id("app.core.pad") from app.core as pad;

@id("app.main.main")
fn main() -> i64 {
    let mut text = "a";
    text = pad(text, "-");
    0
}
"#;
    let records = semaprax::ProjectRecords::of([core, main]);
    let printed = semaprax::formatted_among(main, "main.spx", &records).unwrap();
    assert!(
        printed.contains("= pad(string_as_str(text), str\"-\");"),
        "{printed}"
    );
    assert!(!printed.contains("text = pad("), "{printed}");
}
