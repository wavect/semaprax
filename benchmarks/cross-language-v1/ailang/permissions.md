# Checking all 18 combinations of a policy record

Audience: developers choosing between guided checks and sampling.

Status: local checks on macOS arm64, using the reference interpreter.

The [SEMAPRAX](permissions.spx) and [AILANG](permissions.ail) examples each
have two optional boolean fields and a required flag. The contract asks the
function to return true. The control does so on every input. The deliberately
faulty version returns false only when both optional fields hold true and
the flag is true. This is a coverage test with synthetic data.

An optional boolean has three values. A required boolean has two. The input
domain therefore contains 3 × 3 × 2 = 18 values. In declaration order the
two optional fields run from `None` through `Some(false)` to `Some(true)`.
The required flag varies fastest. The failing tuple comes last.

## Reproduce the checks

Run these commands individually from this directory. The last three
commands intentionally produce nonzero exits.

```sh
receipt=$(mktemp)
semaprax properties permissions.spx --guided permissions.allowed --seed 7 --max-cases 18 --strict > "$receipt"
semaprax properties permissions.spx --guided permissions.allowed --seed 7 --max-cases 18 --strict --brief --verify "$receipt"
semaprax properties permissions.spx --guided permissions.allowed --seed 7 --max-cases 17 --strict
semaprax properties permissions.spx --guided permissions.faulty --seed 7 --max-cases 18 --strict
ailang test --seed 7 permissions.ail
```

| Guided check | Cases attempted | Passed | Complete | Strict exit |
| --- | ---: | ---: | --- | ---: |
| Control, budget 18 | 18 | 18 | Yes | 0 |
| Control, budget 17 | 17 | 17 | No | 4 |
| Faulty, budget 18 | 18 | 17 | Yes | 3 |
| Faulty, budget 2 | 2 | 1 | No | 3 |

Completion tracks coverage. A counterexample on the final candidate still
fails strict mode. With a budget of two the first and last candidates are
checked, exposing this failure without a complete result. Changing the
budget invalidates an earlier receipt.

The local focused driver exercised guided CLI parsing, the checker and
the reference interpreter. With seed 7 the control report took 736 bytes
and the brief report 225. The failure took 1,065 and 371 bytes respectively.
Counting the complete stdout with tiktoken 0.12.0, the control fell from
241 to 81 tokens with `o200k_base` and 238 to 80 with `cl100k_base`.
The failure fell from 334 to 125 and 327 to 121. Each evidence digest
expanded to the exact full report. These counts depend on the fixture
bytes and the resulting hashes.

[AILANG 1.10.0](https://github.com/sunholo-data/ailang/releases/tag/v1.10.0)
sampled 100 passing cases for the control and found the same failing input
on case nine with seed 7. A sample count does not show how many distinct
inputs ran. For a case that includes text and an integer and stays sampled
in SEMAPRAX, see [mixed record fields](record_fields.md).


## Independent solver check

Run `ailang verify --json --strict permissions.ail` with Z3 available.
AILANG 1.10.0 and Z3 4.12.5 verified the control and returned the same
all-true counterexample for the faulty function. AILANG reported runtime
equivalence as unestablished. SEMAPRAX checked each concrete value
under the interpreter. Neither observation establishes backend equivalence
or a performance ranking.
