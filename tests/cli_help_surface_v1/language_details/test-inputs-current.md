### Test inputs and comparisons

Fake test inputs, between `@id` and `fn`: `@given_file("p", "t")`,
`@given_env("N", "v")`, `@given_stdin("t")`, `@given_args("a")`,
`@expect_stdout("t")`, `@expect_stderr("t")`, `@expect_file("p", "t")`. More
answers run in combinations, up to 64 per test.
For a single-file test using `clock.read`, add `@given_clock("123")` for one
fixed Unix time in milliseconds. Use the interpreter or native target.
Interpreter only:
`@expect_called("file_read p")`, `@expect_not_called("c")`,
`@expect_followed_by("c", "d")`, `@expect_call_count("c", "2")`. Run
`semaprax test <file.spx|project> [--target native|wasm]`;
`--boundary-answers` tries empty, largest, missing and non-UTF-8 inputs
([declared inputs](PROJECT-TEST-CASES-V1.md#declared-inputs)).
`test before.spx --against after.spx` runs the tests of the first file in both
and reports the first effect call or result that differs; `test <file.spx>
--from-recording <recording.json>` prints a recorded run as a test
([compare](PROJECT-TEST-CASES-V1.md#compare-two-versions)).
