//! Records that own a vector, stored in a vector, in the published Web package,
//! which keeps rows, texts and vectors in module memory (#3043).

use super::default_prints;

const SOURCE: &str = r##"module app.grades;

@id("g.student") record Student {
    @id("g.student.name") name: string,
    @id("g.student.scores") scores: Vec<i64>,
}

@id("g.average") fn average(scores: borrow Vec<i64>) -> i64
{
    let mut sum = 0;
    for score in scores { sum += score; }
    sum / i64_from_usize(vec_len<i64>(scores))
}

@id("g.student.of") fn student(index: i64) -> Student
{
    let mut scores: Vec<i64> = vec_with_capacity<i64>(3usize);
    for step in 0..3 { scores = vec_push<i64>(scores, index * 10 + step); }
    Student { name: string_from_i64(index), scores: scores }
}

@id("app.main") fn main() -> i64
{
    let mut rows: Vec<Student> = vec_with_capacity<Student>(1usize);
    for index in 0..40 {
        rows = vec_reserve_owned<Student>(rows, 1usize);
        rows = vec_push<Student>(rows, student(index));
    }
    let last = vec_clone_at<Student>(rows, 39usize);
    rows = vec_replace<Student>(rows, 0usize, last);
    let mut total = 0;
    for i in 0usize..vec_len<Student>(rows) {
        let one = vec_clone_at<Student>(rows, i);
        total += average(one.scores);
        if i < 2usize { println("{} {}", one.name, average(one.scores)); }
    }
    if total == 8230 { 0 } else { 1 }
}
"##;

#[test]
fn rows_with_vectors_live_in_the_memory_of_the_module() {
    // 7,800 + 40 + 390: 0 + 10 + … + 390, each plus one, with the last row also
    // in place of the first.
    default_prints(SOURCE, 0, "39 391\n1 11\n");
}
