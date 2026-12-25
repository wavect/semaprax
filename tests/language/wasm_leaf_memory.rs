//! Vectors whose elements hold texts or are vectors, and that a Web module keeps
//! in its own memory. Every case gives the same on the interpreter, and the module calls the
//! host for at most the stated number of operations on texts and vectors.

use super::wasm_text_memory::{agree_in_the_interpreter, agree_on_the_web};

pub(super) const SOURCE: &str = r#"module test.leaf_memory;

@id("leaf.Person")
record Person {
    @id("leaf.Person.name")
    name: string,
    @id("leaf.Person.age")
    age: i64,
    @id("leaf.Person.member")
    member: bool,
    @id("leaf.Person.city")
    city: string,
}

@id("leaf.hash")
fn hash(check: i64, text: borrow str) -> i64
{
    let mut out = check;
    for i in 0..str_len_bytes(text) {
        let byte = match str_byte_at(text, usize_from_i64(i)) { Option::Some { value } => i64_from_u8(value), Option::None {} => 0 - 1, };
        out = (out * 31 + byte) % 1000003;
        0
    }
    out
}

@id("leaf.people")
fn people(count: i64) -> Vec<Person>
{
    let mut out = vec_with_capacity<Person>(usize_from_i64(count));
    for i in 0..count {
        let name = string_concat("p", string_from_i64(i * 37 % count));
        out = vec_push<Person>(out, Person { name: name, age: i * 7 % 50, member: i % 3 == 0, city: string_from_i64(i % 5) });
        0
    }
    out
}

@id("leaf.sum")
fn sum(all: borrow Vec<Person>) -> i64
{
    let mut check = 0;
    for i in 0usize..vec_len<Person>(all) {
        check = hash(check, vec_field<Person>(all, i, "name"));
        check = hash(check, vec_field<Person>(all, i, "city"));
        if vec_field<Person>(all, i, "member") { check = check + vec_field<Person>(all, i, "age"); 0 } else { 0 };
        0
    }
    check
}

@id("leaf.joined")
fn joined(words: borrow Vec<string>) -> i64
{
    let mut check = 0;
    for i in 0usize..vec_len<string>(words) {
        check = hash(check, vec_str_at(words, i));
        0
    }
    check
}

@id("leaf.words")
fn words(count: i64) -> Vec<string>
{
    let mut out = vec_with_capacity<string>(usize_from_i64(count));
    for i in 0..count {
        out = vec_push<string>(out, if i % 7 == 0 { "" } else { string_from_i64(i * 7919 % 10007) });
        0
    }
    out
}

// Every element is read, replaced and copied.
@id("leaf.edited")
fn edited() -> i64
{
    let mut all = words(300);
    for i in 0..300 {
        let at = usize_from_i64(i);
        if i % 4 == 0 { all = vec_replace<string>(all, at, "new"); 0 } else { 0 };
        let copy = vec_clone_at<string>(all, at);
        all = vec_replace<string>(all, at, string_concat(copy, "!"));
        0
    }
    let before = joined(all);
    all = vec_reserve_owned<string>(all, 200usize);
    all = vec_push<string>(all, "last");
    before + joined(all) + i64_from_usize(vec_capacity<string>(all))
}

// Records keep their scalars beside their texts.
@id("leaf.records")
fn records() -> i64
{
    let mut all = people(120);
    for i in 0..120 {
        all = vec_update_field<Person>(all, usize_from_i64(i), i, "age");
        0
    }
    let first = sum(all);
    let one = vec_clone_at<Person>(all, 9usize);
    all = vec_replace<Person>(all, 3usize, one);
    first + sum(all)
}

@id("leaf.ordered")
fn ordered() -> i64
{
    let mut all = words(200);
    all = vec_sort_owned<string>(all);
    joined(all)
}

@id("leaf.sorted")
fn sorted() -> i64
{
    let mut all = words(200);
    all = vec_sort_owned<string>(all);
    let mut check = joined(all);
    for own word in vec_into_iter<string>(all) {
        check = (check * 31 + string_len(word)) % 1000003;
        0
    }
    let mut some = people(50);
    some = vec_sort_by<Person>(some, "city:asc,name:desc");
    let unique = vec_unique_by<Person>(some, "name");
    check + sum(some) + if unique { 1 } else { 2 }
}

// More texts than a module without such vectors has room for.
@id("leaf.large")
fn large() -> i64
{
    let first = words(8192);
    let second = words(8000);
    joined(first) * 3 + joined(second)
}

// Beside more than 65,536 texts, one is made and dropped again and again.
@id("leaf.wide")
fn wide() -> i64
{
    let all = words(70000);
    let mut check = 0;
    for i in 0..70000 {
        let copy = string_concat(vec_clone_at<string>(all, usize_from_i64(i)), "!");
        check = check + string_len(copy);
        0
    }
    check
}

@id("leaf.emptied")
fn emptied() -> i64
{
    let mut all = words(100);
    all = vec_clear<string>(all);
    all = vec_push<string>(all, "again");
    joined(all) + i64_from_usize(vec_capacity<string>(all))
}

@id("leaf.reserved")
fn reserved() -> i64
{
    let mut all = words(20);
    all = vec_reserve_owned<string>(all, 20000usize);
    all = vec_push<string>(all, "one more");
    joined(all) + i64_from_usize(vec_capacity<string>(all))
}

@id("leaf.full")
fn full() -> i64
{
    let mut all = words(3);
    all = vec_push<string>(all, "one too many");
    joined(all)
}

@id("leaf.outside")
fn outside() -> i64
{
    let all = words(3);
    str_len_bytes(vec_str_at(all, 3usize))
}

@id("leaf.beyond")
fn beyond() -> i64
{
    let mut all = words(3);
    all = vec_reserve_owned<string>(all, 1048574usize);
    joined(all)
}

"#;

/// Function, observation, and the most host calls for texts and vectors one call may make.
const CASES: &[(&str, &str, u32)] = &[
    ("edited", "ok|881438", 0),
    ("records", "ok|995846", 0),
    ("ordered", "ok|462797", 0),
    ("sorted", "ok|1028431", 0),
    ("large", "ok|2913315", 0),
    ("wide", "ok|303389", 0),
    ("emptied", "ok|746416", 0),
    ("reserved", "ok|995175", 0),
    ("full", "semaprax.vec.v1|1", 0),
    ("outside", "semaprax.vec.v1|2", 0),
    ("beyond", "semaprax.vec.v1|3", 0),
];

#[test]
fn vectors_of_texts_in_the_interpreter() {
    agree_in_the_interpreter(SOURCE, CASES);
}

#[test]
fn web_modules_keep_vectors_of_texts_in_their_memory() {
    agree_on_the_web(SOURCE, CASES, "bytes|string|vec");
}

/// Vectors of vectors, in a module without texts.
const TABLES: &str = r#"module test.table_memory;

@id("table.row")
fn row(count: i64, seed: i64) -> Vec<i64>
{
    let mut cells = vec_with_capacity<i64>(40usize);
    for i in 0..count { cells = vec_push<i64>(cells, (seed * 31 + i * 7) % 101); }
    cells
}

@id("table.make")
fn make(rows: i64, size: usize) -> Vec<Vec<i64>>
{
    let mut table = vec_with_capacity<Vec<i64>>(size);
    for r in 0..rows { table = vec_push<Vec<i64>>(table, row(r % 5, r)); }
    table
}

@id("table.sum")
fn sum(table: borrow Vec<Vec<i64>>) -> i64
{
    let mut total = 0;
    for r in 0usize..vec_len<Vec<i64>>(table) {
        for c in 0usize..vec_row_len<Vec<i64>>(table, r) {
            total = (total * 31 + vec_cell<Vec<i64>>(table, r, c)) % 1000003;
        }
        total = total * 3 % 1000003 + 1;
    }
    total
}

@id("table.edited")
fn edited() -> i64
{
    let mut table = make(20, 20usize);
    let mut copy = vec_clone_at<Vec<i64>>(table, 4usize);
    let room = i64_from_usize(vec_capacity<i64>(copy));
    copy = vec_set<i64>(copy, 1usize, 1000);
    let before = sum(table);
    table = vec_replace<Vec<i64>>(table, 9usize, copy);
    table = vec_reserve_owned<Vec<i64>>(table, 300usize);
    for r in 0..300 { table = vec_push<Vec<i64>>(table, row(3, r)); }
    before * 1000 + sum(table) + room
}

@id("table.taken")
fn taken() -> i64
{
    let mut total = 0;
    for own cells in vec_into_iter<Vec<i64>>(make(50, 60usize)) {
        if vec_len<i64>(cells) == 4usize { total = total * 3 % 1000003 + vec_get<i64>(cells, 3usize); }
        if total > 900000 { break; }
    }
    total
}

@id("table.kinds")
fn kinds() -> i64
{
    let mut flags = vec_with_capacity<Vec<bool>>(2usize);
    flags = vec_push<Vec<bool>>(flags, vec_of<bool>(true, false, true));
    let mut parts = vec_with_capacity<Vec<f64>>(2usize);
    parts = vec_push<Vec<f64>>(parts, vec_of<f64>(0.5, -1.25));
    let again = vec_clone_at<Vec<f64>>(parts, 0usize);
    parts = vec_push<Vec<f64>>(parts, again);
    let cleared = vec_clear<Vec<i64>>(make(4, 9usize));
    let flag = if vec_cell<Vec<bool>>(flags, 0usize, 2usize) { 1 } else { 0 };
    let part = if vec_cell<Vec<f64>>(parts, 1usize, 1usize) == -1.25 { 10 } else { 0 };
    flag + part + i64_from_usize(vec_len<Vec<i64>>(cleared)) * 100 + i64_from_usize(vec_capacity<Vec<i64>>(cleared)) * 1000
}

@id("table.large")
fn large() -> i64
{
    let mut table = make(4200, 4200usize);
    let last = vec_clone_at<Vec<i64>>(table, 4199usize);
    table = vec_replace<Vec<i64>>(table, 7usize, last);
    sum(table)
}

// The module has room for 16,384 vectors, so the host holds the later rows.
@id("table.crowded")
fn crowded() -> i64
{
    let first = make(6000, 6000usize);
    let second = make(6000, 6000usize);
    let third = make(4600, 4600usize);
    (sum(first) * 7 + sum(second)) * 7 + sum(third)
}

@id("table.full")
fn full() -> i64
{
    let mut table = make(3, 3usize);
    table = vec_push<Vec<i64>>(table, row(1, 1));
    sum(table)
}

@id("table.outside")
fn outside() -> i64
{
    let table = make(3, 3usize);
    vec_cell<Vec<i64>>(table, 3usize, 0usize)
}

@id("table.column")
fn column() -> i64
{
    let table = make(3, 3usize);
    vec_cell<Vec<i64>>(table, 2usize, 2usize)
}

"#;

const TABLE_CASES: &[(&str, &str, u32)] = &[
    ("edited", "ok|73799732", 0),
    ("taken", "ok|640623", 0),
    ("kinds", "ok|9011", 0),
    ("large", "ok|833146", 0),
    ("crowded", "ok|26973221", 5_000),
    ("full", "semaprax.vec.v1|1", 0),
    ("outside", "semaprax.vec.v1|2", 0),
    ("column", "semaprax.vec.v1|2", 0),
];

#[test]
fn vectors_of_vectors_in_the_interpreter() {
    agree_in_the_interpreter(TABLES, TABLE_CASES);
}

#[test]
fn web_modules_keep_vectors_of_vectors_in_their_memory() {
    agree_on_the_web(TABLES, TABLE_CASES, "bytes|vec");
}
