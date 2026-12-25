//! Provided text functions run as one operation (`docs/INTERPRETER-V1.md`). With
//! `--step-profile` every step is attributed, so the source runs: both ways have
//! to give the same envelope, whose fuel counts every step.
use super::{cli, write_temp};

const SOURCE: &str = r#"module provided;

@id("app.shape")
fn shape(text: borrow str) -> i64
{
    let mark = ",";
    let set = " x\u{e9}";
    let fields: Vec<string> = string_split(text, string_as_str(mark));
    let lines: Vec<string> = string_lines(text);
    let words: Vec<string> = string_words(text);
    let letters: Vec<char> = string_chars(text);
    let joined = string_join(fields, string_as_str(set));
    let other = string_replace(text, string_as_str(mark), string_as_str(set));
    let trimmed = string_trim_chars(text, string_as_str(set));
    let left = string_trim_start(text, string_as_str(set));
    let right = string_trim_end(text, string_as_str(set));
    let padded = string_pad_left(text, 9, string_as_str(set));
    let filled = string_pad_right(text, 9, string_as_str(mark));
    let twice = string_repeat(text, 2);
    let ends = if string_ends_with(text, string_as_str(mark)) { 1 } else { 0 };
    let at = vec_index_of_string(words, string_as_str(mark));
    let sizes = i64_from_usize(vec_len<string>(lines)) + i64_from_usize(vec_len<string>(words)) * 10 + i64_from_usize(vec_len<char>(letters)) * 100;
    let texts = string_len(joined) + string_len(other) + string_len(trimmed) * 3 + string_len(left) * 5 + string_len(right) * 7;
    let turned: Vec<string> = vec_reverse_string(words);
    sizes + texts * 1000 + string_len(padded) + string_len(filled) + string_len(twice) + ends + at + string_count(text, string_as_str(mark)) + i64_from_usize(vec_len<string>(turned))
}

@id("app.main")
fn main() -> i64
{
    let text = "TEXT";
    let first = shape(string_as_str(text));
    let again = shape(string_as_str(text));
    let price = 12.25;
    let shown = string_from_f64(price);
    let read = match string_to_f64(string_as_str(shown)) { Some(x) => if x == price { 1 } else { 0 }, None => 0, };
    first * 2 - again + read * string_len(shown)
}
"#;

#[test]
fn a_provided_function_keeps_every_step_and_result_of_its_source() {
    for text in [
        "",
        ",",
        " x,\\u{e9}x ",
        "a,b,,c",
        "one\\ttwo\\r\\nthree\\n\\nfour\\u{b}five\\u{c}six seven eight nine ten",
        "a b c d e f g h i j k l m n o p q r s t\\n1\\n2\\n3\\n4\\n5\\n6\\n7\\n8\\n9",
        "\\u{6f22}\\u{1f600} \\u{e9}\\u{e9},x",
    ] {
        let path = write_temp(&SOURCE.replace("TEXT", text));
        let file = path.to_str().unwrap();
        for steps in ["100000", "2000", "700"] {
            let quick = cli(&["run", file, "--json", "--max-steps", steps]);
            let source = cli(&[
                "run",
                file,
                "--json",
                "--max-steps",
                steps,
                "--step-profile",
                "99",
            ]);
            assert_eq!((quick.0, &quick.1), (source.0, &source.1), "{text} {steps}");
        }
    }
}
