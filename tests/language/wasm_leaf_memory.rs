//! Vectors whose elements hold texts and that a Web module keeps in its own
//! memory. Every case gives the same on the interpreter, and the module calls the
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

// The host sorts and iterates, so it takes the vector apart.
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

@id("leaf.emptied")
fn emptied() -> i64
{
    let mut all = words(100);
    all = vec_clear<string>(all);
    all = vec_push<string>(all, "again");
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
    all = vec_reserve_owned<string>(all, 8190usize);
    joined(all)
}

"#;

/// Function, observation, and the most host calls for texts and vectors one call may make.
const CASES: &[(&str, &str, u32)] = &[
    ("edited", "ok|881438", 0),
    ("records", "ok|995846", 0),
    // The host sorts and gives the vector back.
    ("ordered", "ok|462797", 1),
    // It also hands out each element of a consuming loop.
    ("sorted", "ok|1028431", 205),
    ("large", "ok|2913315", 0),
    ("emptied", "ok|746416", 0),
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
