# Test Case Timeout v1

```sh
semaprax test [<file.spx>|<dir>|semaprax.toml] --case-timeout-ms N \
  [--case ID...] [--json|--summary] [--fail-undecided] [--max-steps N]
semaprax properties <file> --case-timeout-ms N [option...]
```

The focused interpreter checks passed locally. The `semaprax` binary's
`case_timeout` tests and the `project` and `property_tests_v1` integration
harnesses cover ordinary tests, laws, generated functions and instances.
The test `properties_fail_without_strict_when_a_function_exceeds_its_time`
checks exit status even without strict mode. The controlled-clock cases
include a timeout while shrinking a counterexample.

`N` is a decimal integer from 1 to 300000 without a sign or leading zeros. It
limits each case by the monotonic clock of the host:

- a `test_` case, or the `main` of a Project's test module. Each combination of
  [declared answers](PROJECT-TEST-CASES-V1.md#several-answers) is its own case;
- a [law](FILE-LAWS-V1.md). All its samples, its inputs at constants and the
  reduction of its counterexample are one case;
- in [`properties`](PROPERTY-TESTS-V1.md), one function or one `--instance`,
  again with all its samples. A `--guided` search is one case with its
  reduction and its `--mutate-results` probes.

Tests run first, then laws. The first case that exceeds the limit ends the run;
every later case is reported as `not_run`. The exit status of `test` is 1 unless
every case passed, and 2 for a refused option.

## Projects

A Project is loaded as plain `test` loads it:

| Project | Cases | Laws |
| --- | --- | --- |
| Linked by its profile, scalar or selected in the manifest | `main` and the `test_` cases of the test module | all sources outside `dependencies/` |
| Without a `profile` and refused by the scalar linker | as [one program](PROJECT-PROGRAM-V1.md): the same `main`, and the cases of all its own modules | all its own modules |

Every test runs on [declared answers](PROJECT-TEST-CASES-V1.md#declared-inputs),
also where plain `test` uses another runner, so a test that reads an input must
declare it. These Projects are refused with `SPX-F118` before any case starts:

- those whose tests reach an operation that declared answers do not cover, such
  as network, process, directory and stdin stream operations, or an interface;
- the three source-command profiles with selected files or resource output.

## Where a case is interrupted

The limit is cooperative. The clock is read before every counted step: each
expression, call, contract clause and loop iteration, at any depth, and each
step of a sample or a reduction. To make that true of scalar functions and
loops, a limited run does not use their
[register forms](INTERPRETER-V1.md), so it is slower than a plain run. The
clock is read again when the case ends.

Nothing interrupts the work between two steps: one built-in text, byte or
collection operation, starting the evaluation thread, and preparing the program
or the generated inputs for a case. Such work can overrun the limit. The case
then still counts as timed out, even if it returned. Parsing, checking and the
static proofs of laws are outside every limit.

Operations that could block in the host are refused with `SPX-F118` before any
case starts. The files, environment, stdin, arguments and time that remain are
answered from memory. Use
[private files](PROJECT-NATIVE-TEST-V1.md) for physical files. `properties`
runs only functions without effects, and admits every `--instance` before the
first one starts.

## Steps and bytes

`--max-steps` and the fixed byte limits keep their own meaning. Running out of
steps before the deadline is the failure `fuel_exhausted`, and the next case
runs. Where the deadline has also passed, the case is `wall_time_exceeded`.
Wall time depends on the machine, so this status is not reproducible evidence.

## Report of `test`

`--json` prints one `semaprax.case-timeout-tests.v1` object: `case_timeout_ms`,
`passed`, `totals` (`cases`, `passed`, `failed`, `timed_out`, `not_run`),
`cases` in run order and `incomplete`, the tests with more combinations than
may run. Each case has `kind` (`test` or `law`), `stable_id`, `status` and
`passed`. Tests and laws also keep the members of their ordinary reports. The
`outcome` of a test that timed out is `wall_time_exceeded`; for a law that is
in `deferred`, and its `decision` is `not_evaluated`.

A case that timed out or did not run has no output, files, calls or
counterexample in either report. The text
report names it on stderr as `timed out <id>: …` or `not run <id>: …` and ends
with the totals.

## Report of `properties`

A run in which no case exceeds the limit prints the same bytes as one without
it, so `--verify` takes the same receipts. Otherwise the run fails, also without
`--strict`, stderr names the cases, and the report has these members:

| Route | Exit | Added to the report |
| --- | --- | --- |
| all functions | 1 | `limits.case_timeout_ms`; `summary.functions_timed_out` and `functions_not_run`; a row with `outcome` `timed_out` or `not_run` and a `reason` |
| `--instance` | 1 | `case_timeout_ms`; `totals`; a row with that `status`. The report's `status` is `timed_out`, or `failed` if an earlier instance failed |
| `--guided` | 4 | `case_timeout_ms`; `observation.outcome` `timed_out`; `null` for the counts |

The other counts in `summary` cover only the functions that finished. A case
that timed out has no counts and no counterexample, even if it had found one:
its reduction belongs to the same limit. Functions beyond `--max-functions`
are omitted as usual and not counted as `not_run`. A receipt is not compared
when the limit stopped the run.

## Limits

- `--target native` and `wasm` have `--native-timeout-ms` instead.
- `--list`, `--affected-by`, `--lines`, `--brief`, `--decisions`,
  `--if-revision`, `--coverage`, `--max-bytes`, `--private-files`, `--against`
  and `--boundary-answers` of `test` do not combine with this option.
- `--case` takes `--json` or `--summary` here too, and names tests or laws.
- `properties` reads one file, not a Project. The laws of a Project have their
  limit in `test`.
- The MCP tools have no wall-time limit.
