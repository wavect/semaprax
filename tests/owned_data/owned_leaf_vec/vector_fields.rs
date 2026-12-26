//! `Vec<Student>` for a record that owns a vector of scalars beside its texts
//! (#3043): every engine copies, replaces and releases the vector with its row,
//! also when a copy fails half-way.
use super::nested_vec::run_counted;
use semaprax::{codegen, format, graph, wasm};

const SCHOOL: &str = r#"module app.school;

@id("s.student") record Student {
    @id("s.student.name") name: string,
    @id("s.student.scores") scores: Vec<i64>,
    @id("s.student.year") year: i64,
    @id("s.student.passed") passed: Vec<bool>,
}
@id("s.student.of") fn student(name: string, a: i64, b: i64) -> Student {
    let scores = vec_of<i64>(a, b);
    let passed = vec_of<bool>(a < b);
    Student { name: name, scores: scores, year: 1, passed: passed }
}
@id("s.sum") fn sum(scores: borrow Vec<i64>) -> i64 {
    let mut total = 0;
    for score in scores { total += score; }
    total
}
@id("s.of-one") fn of_one(one: borrow Student) -> i64 {
    sum(one.scores) + one.year + i64_from_usize(vec_len<bool>(one.passed))
}
@id("s.total") fn total(school: borrow Vec<Student>) -> i64 {
    let mut total = 0;
    for i in 0usize..vec_len<Student>(school) {
        let one = vec_clone_at<Student>(school, i);
        total += sum(one.scores) + string_len(one.name);
        total += of_one(one);
    }
    total
}
@id("s.school") fn school() -> Vec<Student> {
    let mut rows: Vec<Student> = vec_with_capacity<Student>(2usize);
    rows = vec_push<Student>(rows, student("ann", 1, 2));
    rows = vec_push<Student>(rows, student("", 5, 4));
    rows
}
"#;

fn run(source: &str, failure: Option<(u32, &str)>) {
    run_counted(source, failure, "none", None);
}

fn school(body: &str) -> String {
    format!("{SCHOOL}@id(\"app.main\") fn main() -> i64 {{\n{body}\n}}\n")
}

#[test]
fn rows_with_vectors_agree_and_settle_on_every_engine() {
    for body in [
        // 2 * (3 + 9) + 3 + 2 * 2 for the two rows.
        "    let rows = school();\n    total(rows) + 11",
        // A copy is independent of its row, and a replaced row ends.
        "    let mut rows = school();
    let copy = vec_clone_at<Student>(rows, 0usize);
    rows = vec_replace<Student>(rows, 0usize, student(\"zoe\", 100, 200));
    sum(copy.scores) + total(rows) - 586",
        // A row moves within its vector.
        "    let mut rows = school();
    let copy = vec_clone_at<Student>(rows, 1usize);
    rows = vec_replace<Student>(rows, 0usize, copy);
    total(rows) + 2",
        // More room keeps the rows; clearing ends them.
        "    let mut rows = school();
    rows = vec_reserve_owned<Student>(rows, 3usize);
    rows = vec_push<Student>(rows, student(\"b\", 0, 0));
    let before = total(rows);
    rows = vec_clear<Student>(rows);
    rows = vec_push<Student>(rows, student(\"c\", 1, 0));
    before + total(rows) + 3",
        // The last row ends with its vectors.
        "    let mut rows = school();
    rows = vec_pop<Student>(rows);
    total(rows) + 31",
        // A loop and an index read the other fields in place.
        "    let rows: Vec<Student> = school();
    let mut years = 0;
    for borrow row in rows { years += row.year * 10 + str_len_bytes(row.name); }
    years + str_len_bytes(rows[0usize].name) + 16",
        // A loop reads the vectors of its rows, twice in one body, beside
        // the other fields and with a jump.
        "    let rows: Vec<Student> = school();
    let mut total = 0;
    for row in rows {
        total += sum(row.scores) + row.year;
        if row.scores[0] == 5 { continue; }
        for score in row.scores { total += score; }
        total += i64_from_usize(row.passed.len()) + string_len(string_from_str(row.name));
    }
    total + 21",
        // A named position is the one of the copy, also around another loop.
        "    let rows: Vec<Student> = school();
    let mut total = 0;
    for (i, row) in rows.enumerate() { total += sum(row.scores) * (i64_from_usize(i) + 1); }
    for borrow row at i in rows {
        if i == 1usize { break; }
        for other in rows { total += sum(other.scores) + row.scores[1] - 2; }
    }
    total + 9",
        // A vector changes in its row: 5, 4 and 1, 2 become 0, 1, 2, 4 and 2, 7.
        "    let mut rows: Vec<Student> = school();
    for k in 0..3 { rows[1].scores.push(k); }
    rows[0].scores[1] = 7;
    rows[0].scores[0] += 1;
    rows[rows.len() - 1].scores.sort();
    rows[0].passed.clear();
    rows[1].scores.pop();
    let mut total = 0;
    for row in rows { total += sum(row.scores) + i64_from_usize(row.passed.len()); }
    let last = vec_clone_at<Student>(rows, 1usize);
    (total + vec_get<i64>(last.scores, 3usize)) * 2",
        // The vectors of a copy move out of it.
        "    let rows = school();
    let copy = vec_clone_at<Student>(rows, 1usize);
    let scores = match own copy { Student { name, scores, year, passed } => scores };
    let more = vec_push<i64>(vec_reserve_exact<i64>(scores, 1usize), 33);
    sum(more)",
    ] {
        run(&school(body), None);
    }
}

#[test]
fn failures_settle_every_vector_of_every_row() {
    for (body, code, status) in [
        ("    let rows = school();\n    let copy = vec_clone_at<Student>(rows, 2usize);\n    sum(copy.scores)", 2, "14"),
        ("    let rows = vec_replace<Student>(school(), 2usize, student(\"x\", 1, 2));\n    total(rows)", 2, "14"),
        ("    let rows = vec_push<Student>(school(), student(\"x\", 1, 2));\n    total(rows)", 1, "13"),
        ("    let mut rows: Vec<Student> = school();\n    rows[2].scores.push(1);\n    total(rows)", 2, "14"),
        // The copy of the row is alive when its vector refuses the index.
        ("    let mut rows: Vec<Student> = school();\n    rows[0].scores[2] = 1;\n    total(rows)", 2, "14"),
        // The index of a vector in a copied row fails while the copy is alive.
        ("    let rows = school();\n    let copy = vec_clone_at<Student>(rows, 0usize);\n    vec_get<i64>(copy.scores, 2usize)", 2, "14"),
    ] {
        run(&school(body), Some((code, status)));
    }
}

/// A field before the failing one was copied already, and that copy ends: a text
/// before the first vector, and a vector before the second.
#[test]
fn a_copy_that_fails_half_way_releases_what_it_copied() {
    let two = r#"module app.two;
@id("t.two") record Two { @id("t.two.a") a: Vec<i64>, @id("t.two.b") b: Vec<u8> }
@id("app.main") fn main() -> i64 {
    let first = vec_of<i64>(1, 2);
    let second = vec_of<u8>(3u8);
    let rows = vec_push<Two>(vec_with_capacity<Two>(1usize), Two { a: first, b: second });
    let copy = vec_clone_at<Two>(rows, 0usize);
    vec_get<i64>(copy.a, 0usize)
}
"#;
    let text = school(
        "    let rows = school();\n    let copy = vec_clone_at<Student>(rows, 0usize);\n    sum(copy.scores)",
    );
    for (source, mode) in [
        (text.as_str(), "row-clone-allocation"),
        (text.as_str(), "second-clone"),
        (two, "row-clone-allocation"),
        (two, "second-clone"),
    ] {
        let program = semaprax::check(source, "half-way.spx").unwrap();
        super::run_host(&wasm::emit_module(&program).unwrap(), 15, 0, mode, None);
    }
    // Native C11 refuses the payload of a vector behind the copied text.
    let program = semaprax::check(&text, "half-way.spx").unwrap();
    crate::settlement::check(
        &codegen::emit_c(&program).unwrap(),
        crate::settlement::Carrier::Vec,
        "semaprax.vec.v1",
        3,
        0,
        "spx_leaf_payload_copy",
    );
}

/// The rows, two vectors and the two copies of them: nothing else allocates, and
/// the harness fails if a call releases fewer or more.
#[test]
fn a_row_of_vectors_allocates_only_its_vectors() {
    let source = r#"module app.pair;
@id("p.pair") record Pair { @id("p.pair.a") a: Vec<i64>, @id("p.pair.b") b: Vec<i64> }
@id("app.main") fn main() -> i64 {
    let first = vec_push<i64>(vec_with_capacity<i64>(1usize), 40);
    let second = vec_push<i64>(vec_with_capacity<i64>(1usize), 2);
    let rows = vec_push<Pair>(vec_with_capacity<Pair>(1usize), Pair { a: first, b: second });
    let copy = vec_clone_at<Pair>(rows, 0usize);
    vec_get<i64>(copy.a, 0usize) + vec_get<i64>(copy.b, 0usize)
}
"#;
    run_counted(source, None, "none", Some(5));
}

/// Every scalar, in the first and the last field of a full record.
#[test]
fn every_scalar_and_position_of_a_vector_field_is_kept() {
    for (ty, value) in [
        ("i64", "-7"),
        ("i32", "-7i32"),
        ("u8", "255u8"),
        ("usize", "9usize"),
        ("char", "'é'"),
        ("f32", "1.5f32"),
        ("f64", "-2.5"),
        ("bool", "true"),
    ] {
        run(
            &format!(
                r#"module app.wide;
@id("w.wide") record Wide {{
    @id("w.wide.a") a: Vec<{ty}>, @id("w.wide.b") b: i64, @id("w.wide.c") c: string,
    @id("w.wide.d") d: Bytes, @id("w.wide.e") e: Vec<{ty}>, @id("w.wide.f") f: {ty},
    @id("w.wide.g") g: string, @id("w.wide.h") h: Vec<{ty}>,
}}
@id("app.main") fn main() -> i64 {{
    let want: {ty} = {value};
    let first = vec_of<{ty}>(want);
    let middle = vec_with_capacity<{ty}>(0usize);
    let last = vec_of<{ty}>(want, want);
    let wide = Wide {{
        a: first, b: 3, c: "c", d: bytes_zeroed(2usize), e: middle, f: want, g: "", h: last,
    }};
    let rows = vec_push<Wide>(vec_with_capacity<Wide>(2usize), wide);
    let copy = vec_clone_at<Wide>(rows, 0usize);
    let more = vec_push<Wide>(rows, copy);
    let again = vec_clone_at<Wide>(more, 1usize);
    let kept = vec_get<{ty}>(again.a, 0usize) == want && vec_get<{ty}>(again.h, 1usize) == want;
    let sizes = vec_len<{ty}>(again.a) + vec_len<{ty}>(again.e) + vec_len<{ty}>(again.h);
    if kept && again.f == want && sizes == 3usize && again.b == 3 {{ 42 }} else {{ 0 }}
}}
"#
            ),
            None,
        );
    }
}

#[test]
fn rows_with_vectors_format_to_a_fixed_point_with_equal_graphs() {
    let source = school("    let rows = school();\n    total(rows)");
    let program = semaprax::check(&source, "school.spx").unwrap();
    let canonical = format::canonical(&program);
    let again = semaprax::check(&canonical, "school.spx").unwrap();
    assert_eq!(canonical, format::canonical(&again));
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&again).unwrap()
    );
}

/// One copy in each iteration, however often its vectors are read, and none in
/// a body that reads the other fields; the printed copy reads back.
#[test]
fn a_loop_over_rows_prints_the_copy_it_makes() {
    let shown = |body: &str| {
        let program = semaprax::check(&school(body), "school.spx").unwrap();
        let canonical = format::canonical(&program);
        let again = semaprax::check(&canonical, "school.spx").unwrap();
        assert_eq!(canonical, format::canonical(&again));
        let main = canonical.split("fn main").nth(1).unwrap().to_owned();
        main.matches("vec_clone_at<Student>(rows, ").count()
    };
    let rows = "    let rows: Vec<Student> = school();\n    let mut total = 0;\n";
    let twice = "for row in rows { total += sum(row.scores) + row.scores[0]; }";
    let none = "for row in rows { total += row.year; }";
    assert_eq!(shown(&format!("{rows}    {twice}\n    total")), 1);
    assert_eq!(shown(&format!("{rows}    {none}\n    total")), 0);
}

#[test]
fn refusals_name_a_form_that_runs() {
    let base = school("    let mut rows: Vec<Student> = school();\n    total(rows)");
    for (text, code, help) in [
        // The record needs an identity for every field.
        (
            base.replace("@id(\"s.student.name\") name", "name"),
            "SPX-T281",
            "needs an `@id` on each of its fields",
        ),
        // A vector of vectors in a field is not admitted.
        (
            base.replace("scores: Vec<i64>,\n", "scores: Vec<Vec<i64>>,\n"),
            "SPX-T281",
            "or a `Vec` of a Copy scalar",
        ),
        (
            base.replace("    total(rows)\n", "    rows = vec_sort_owned<Student>(rows);\n    total(rows)\n"),
            "SPX-T281",
            "such rows are not sorted",
        ),
        (
            base.replace(
                "    total(rows)\n",
                "    let mut n = 0;\n    for own row in vec_into_iter<Student>(rows) { n += row.year; }\n    n\n",
            ),
            "SPX-T290",
            "an iterator hands out no record that owns a vector",
        ),
        (
            base.replace("    total(rows)\n", "    rows[0usize].year = 2;\n    total(rows)\n"),
            "SPX-P106",
            "vec_replace<Student>",
        ),
        // A whole row goes only to a function that reads its scalars.
        (
            base.replace(
                "    total(rows)\n",
                "    let mut n = 0;\n    for row in rows { n += of_one(row); }\n    n\n",
            ),
            "SPX-T284",
            "vec_clone_at<Row>(rows, index)",
        ),
    ] {
        assert_ne!(text, base, "{help}");
        let found = match semaprax::check(&text, "school.spx") {
            Ok(_) => panic!("admitted: {help}\n{text}"),
            Err(found) => found,
        };
        assert!(
            found
                .iter()
                .any(|item| item.code == code && item.help.as_deref().unwrap_or("").contains(help)),
            "{code} {help}: {found:?}"
        );
    }
}

const TEAMS: &str = r#"module app.teams;

@id("t.member") record Member { @id("t.member.rank") rank: i64, @id("t.member.paid") paid: bool }
@id("t.team") record Team {
    @id("t.team.name") name: string,
    @id("t.team.members") members: Vec<Member>,
    @id("t.team.scores") scores: Vec<i64>,
}
@id("t.team.of") fn team(name: string, a: i64, b: i64) -> Team {
    let one = vec_push<Member>(vec_with_capacity<Member>(2usize), Member { rank: a, paid: true });
    let members = vec_push<Member>(one, Member { rank: b, paid: false });
    let scores = vec_of<i64>(a);
    Team { name: name, members: members, scores: scores }
}
@id("t.ranks") fn ranks(members: borrow Vec<Member>) -> i64 {
    let mut total = 0;
    for member in members { total += member.rank; }
    total
}
@id("t.total") fn total(teams: borrow Vec<Team>) -> i64 {
    let mut total = 0;
    for i in 0usize..vec_len<Team>(teams) {
        let one = vec_clone_at<Team>(teams, i);
        total += ranks(one.members) + vec_get<i64>(one.scores, 0usize) + string_len(one.name);
    }
    total
}
@id("t.teams") fn teams() -> Vec<Team> {
    let mut rows: Vec<Team> = vec_with_capacity<Team>(2usize);
    rows = vec_push<Team>(rows, team("ann", 1, 2));
    rows = vec_push<Team>(rows, team("", 5, 4));
    rows
}
"#;

fn teams(body: &str) -> String {
    format!("{TEAMS}@id(\"app.main\") fn main() -> i64 {{\n{body}\n}}\n")
}

/// `total(teams())` is (3 + 1 + 3) + (9 + 5 + 0).
#[test]
fn rows_with_vectors_of_records_agree_and_settle_on_every_engine() {
    for body in [
        "    let rows = teams();\n    total(rows) + 21",
        // A copy is independent of its row, and a replaced row ends.
        "    let mut rows = teams();
    let copy = vec_clone_at<Team>(rows, 0usize);
    rows = vec_replace<Team>(rows, 0usize, team(\"zoe\", 100, 200));
    ranks(copy.members) + total(rows) - 378",
        // The copy keeps the capacity, and its vector is sorted by a field.
        "    let rows = teams();
    let copy = vec_clone_at<Team>(rows, 1usize);
    let members = match own copy { Team { name, members, scores } => members };
    let room = i64_from_usize(vec_capacity<Member>(members));
    let sorted = vec_sort_by<Member>(members, \"rank:asc\");
    vec_get<Member>(sorted, 0usize).rank * 10 + room",
        // So is one that moved through a row twice.
        "    let mut rows = teams();
    let copy = vec_clone_at<Team>(rows, 1usize);
    rows = vec_replace<Team>(rows, 0usize, copy);
    let again = vec_clone_at<Team>(rows, 0usize);
    let members = match own again { Team { name, members, scores } => members };
    let sorted = vec_sort_by<Member>(members, \"rank:desc\");
    vec_get<Member>(sorted, 0usize).rank + total(rows) + 9",
        // The last row ends with its vectors, and then all of them.
        "    let mut rows = teams();
    rows = vec_pop<Team>(rows);
    let one = total(rows);
    rows = vec_clear<Team>(rows);
    one + total(rows) + 35",
    ] {
        run(&teams(body), None);
    }
}

#[test]
fn failures_settle_every_vector_of_records() {
    for (body, code, status) in [
        ("    let rows = teams();\n    let copy = vec_clone_at<Team>(rows, 2usize);\n    ranks(copy.members)", 2, "14"),
        ("    let rows = vec_replace<Team>(teams(), 2usize, team(\"x\", 1, 2));\n    total(rows)", 2, "14"),
        ("    let rows = vec_push<Team>(teams(), team(\"x\", 1, 2));\n    total(rows)", 1, "13"),
        ("    let rows = teams();\n    let copy = vec_clone_at<Team>(rows, 0usize);\n    vec_get<Member>(copy.members, 2usize).rank", 2, "14"),
    ] {
        run(&teams(body), Some((code, status)));
    }
    let copied = teams(
        "    let rows = teams();\n    let copy = vec_clone_at<Team>(rows, 0usize);\n    ranks(copy.members)",
    );
    let program = semaprax::check(&copied, "half-way.spx").unwrap();
    for mode in ["row-clone-allocation", "second-clone"] {
        super::run_host(&wasm::emit_module(&program).unwrap(), 15, 0, mode, None);
    }
    crate::settlement::check(
        &codegen::emit_c(&program).unwrap(),
        crate::settlement::Carrier::Vec,
        "semaprax.vec.v1",
        3,
        0,
        "spx_leaf_payload_copy",
    );
}

/// The rows, the vector of records and the copy of it.
#[test]
fn a_row_of_records_allocates_only_its_vectors() {
    let source = r#"module app.club;
@id("c.member") record Member { @id("c.member.a") a: i64, @id("c.member.b") b: i64 }
@id("c.club") record Club { @id("c.club.members") members: Vec<Member> }
@id("app.main") fn main() -> i64 {
    let members = vec_push<Member>(vec_with_capacity<Member>(1usize), Member { a: 40, b: 2 });
    let rows = vec_push<Club>(vec_with_capacity<Club>(1usize), Club { members: members });
    let copy = vec_clone_at<Club>(rows, 0usize);
    vec_get<Member>(copy.members, 0usize).a + vec_get<Member>(copy.members, 0usize).b
}
"#;
    run_counted(source, None, "none", Some(3));
}

const SQUADS: &str = r#"module app.squads;

@id("q.member") record Member { @id("q.member.name") name: string, @id("q.member.rank") rank: i64 }
@id("q.team") record Team {
    @id("q.team.name") name: string,
    @id("q.team.members") members: Vec<Member>,
    @id("q.team.tags") tags: Vec<string>,
}
@id("q.team.of") fn team(name: string, rank: i64) -> Team {
    let room = vec_with_capacity<Member>(3usize);
    let one = vec_push<Member>(room, Member { name: "mm", rank: rank });
    let members = vec_push<Member>(one, Member { name: "", rank: 2 });
    let tag = vec_push<string>(vec_with_capacity<string>(2usize), "x");
    let tags = vec_push<string>(tag, "yy");
    Team { name: name, members: members, tags: tags }
}
@id("q.members") fn members_of(members: borrow Vec<Member>) -> i64 {
    let mut total = 0;
    for borrow member in members { total += member.rank + str_len_bytes(member.name); }
    total
}
@id("q.tags") fn tags_of(tags: borrow Vec<string>) -> i64 {
    let mut total = 0;
    for i in 0usize..vec_len<string>(tags) { total += str_len_bytes(vec_str_at(tags, i)); }
    total
}
@id("q.total") fn total(teams: borrow Vec<Team>) -> i64 {
    let mut total = 0;
    for i in 0usize..vec_len<Team>(teams) {
        let one = vec_clone_at<Team>(teams, i);
        total += members_of(one.members) + tags_of(one.tags) + string_len(one.name);
    }
    total
}
@id("q.teams") fn teams_of() -> Vec<Team> {
    let mut rows: Vec<Team> = vec_with_capacity<Team>(2usize);
    rows = vec_push<Team>(rows, team("ann", 1));
    rows = vec_push<Team>(rows, team("", 4));
    rows
}
"#;

fn squads(body: &str) -> String {
    format!("{SQUADS}@id(\"app.main\") fn main() -> i64 {{\n{body}\n}}\n")
}

/// Each team counts its rank, 2 + 2 for its members, 3 for its tags and its name,
/// so `total(teams_of())` is 11 + 11.
#[test]
fn rows_with_vectors_of_texts_agree_and_settle_on_every_engine() {
    for body in [
        "    let rows = teams_of();\n    total(rows) + 20",
        // A copy is independent of its row, and a replaced row ends with its texts.
        "    let mut rows = teams_of();
    let copy = vec_clone_at<Team>(rows, 0usize);
    rows = vec_replace<Team>(rows, 0usize, team(\"zoe!\", 100));
    members_of(copy.members) + total(rows) - 85",
        // The vector moves out of the copy and keeps its capacity.
        "    let rows = teams_of();
    let copy = vec_clone_at<Team>(rows, 1usize);
    let members = match own copy { Team { name, members, tags } => members };
    let more = vec_push<Member>(members, Member { name: \"abc\", rank: 30 });
    members_of(more) + i64_from_usize(vec_capacity<Member>(more)) - 2",
        // The last row ends with its vectors, and then all of them.
        "    let mut rows = teams_of();
    rows = vec_pop<Team>(rows);
    let one = total(rows);
    rows = vec_clear<Team>(rows);
    one + total(rows) + 31",
        // Changes in a row.
        "    let mut rows: Vec<Team> = teams_of();
    rows[0].members[0].rank += 10;
    rows[1].tags[0] = \"abcd\";
    rows[1].tags.push(\"e\");
    total(rows) + 6",
    ] {
        run(&squads(body), None);
    }
}

#[test]
fn failures_settle_every_text_in_a_vector_of_a_row() {
    for (body, code, status) in [
        ("    let rows = teams_of();\n    let copy = vec_clone_at<Team>(rows, 2usize);\n    tags_of(copy.tags)", 2, "14"),
        ("    let rows = vec_push<Team>(teams_of(), team(\"x\", 1));\n    total(rows)", 1, "13"),
        // The copy of the row is alive when its vector refuses the index.
        ("    let mut rows: Vec<Team> = teams_of();\n    rows[0].tags[2] = \"x\";\n    total(rows)", 2, "14"),
    ] {
        run(&squads(body), Some((code, status)));
    }
    let copied = squads(
        "    let rows = teams_of();\n    let copy = vec_clone_at<Team>(rows, 0usize);\n    members_of(copy.members)",
    );
    let program = semaprax::check(&copied, "half-way.spx").unwrap();
    // `inner-clone` refuses the second text of the tags, behind the copied name,
    // the copied members and the first tag.
    for mode in ["row-clone-allocation", "second-clone", "inner-clone"] {
        super::run_host(&wasm::emit_module(&program).unwrap(), 15, 0, mode, None);
    }
    crate::settlement::check(
        &codegen::emit_c(&program).unwrap(),
        crate::settlement::Carrier::Vec,
        "semaprax.vec.v1",
        3,
        0,
        "spx_leaf_rows_copy",
    );
}

#[test]
fn vector_record_renewal_settles_success_and_failure_after_a_replacement() {
    let source = include_str!("../../fixtures/vector-record-renewal.spx");
    run(source, None);
    // The first iteration returns its new owner. The next one fails in add
    // after growing the vector, before returning a replacement to the caller.
    let failure = source.replace(
        "t.total += i;",
        "t.total += if i == 1 { vec_get<i64>(t.scores, 99usize) } else { i };",
    );
    run(&failure, Some((2, "14")));
}
