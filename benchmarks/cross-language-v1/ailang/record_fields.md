# When an empty title and a missing count occur together

Audience: developers testing record contracts and benchmark maintainers.

Status: local comparison on macOS arm64 with AILANG 1.10.0.

Both [SEMAPRAX](record_fields.spx) and [AILANG](record_fields.ail)
declare a record with an optional title, an optional integer count and
a required boolean. Both functions promise to return 1. The control
always does. The second returns 0 exactly when the title is present but
empty, the count is absent and the flag is false. This extends the
[single-field comparison](optional-field.md) with an interaction between
two options.

## What the tests observed

At SEMAPRAX revision `1d5b9ec496`, both functions were deferred with
`unsupported_parameter_mode`. The updated sampler reaches the failure
on its third candidate. These are the first four inputs to the control.

| Index | Title | Count | Active | Result of testing the second function |
| ---: | --- | --- | --- | --- |
| 0 | `None` | `None` | false | Passed |
| 1 | `Some("")` | `Some(0)` | false | Passed |
| 2 | `Some("")` | `None` | false | Failed clause 0 with result 0 |
| 3 | `None` | `Some(0)` | false | Search already stopped |

The full and brief bulk reports, guided search and individual property
witness agreed on the failing input and result. Both witness reports kept
the original value. Replaying the record in the interpreter produced
`semaprax.contract.v1` code 2. Three controls changed one field each.
Removing the title, supplying count zero or setting active to true each
returned 1.

The [released AILANG 1.10.0 tool](https://github.com/sunholo-data/ailang/releases/tag/v1.10.0)
reported 100 passing cases per function and zero skips for each of seeds
0, 1, 7 and 42. A direct call returned 0. With `--verify-contracts`, the same call
failed the postcondition and exited 1.
The two tools use different sampling schedules. The SEMAPRAX prefix
specifically exercises mixed option states. This result measures one
interaction. A passing run of either sampler leaves other values unchecked.

## Replay

From this directory, use the executables from the revisions being compared.
The bulk strict command should exit 1 and the guided strict command 3.

```sh
semaprax properties record_fields.spx --max-cases 4 --max-functions 8 --seed 7 --strict --brief
semaprax properties record_fields.spx --guided record_fields.dropped --max-cases 4 --max-probes 8 --seed 7 --strict
for seed in 0 1 7 42
do
  ailang test --seed "$seed" record_fields.ail
done
```

For direct replay, replace the body of `main` in a scratch copy of the
SEMAPRAX fixture with the following expression.

```spx
dropped(D { title: Some(""), count: None, active: false })
```

In a private directory copy the AILANG fixture as `record_fields.ail`
and append this entry point.

```ailang
export func main() -> int ! {} { dropped({title: Some(""), count: None, active: false}) }
```

Run `ailang run --verify-contracts --entry main record_fields.ail`.
The original comparison ran the release binary without network access,
a focused SEMAPRAX compiler driver for generation and witness checks,
and the cached interpreter for the direct replay.

## Solver cross-check

With Z3 4.12.5, `ailang verify --json --strict record_fields.ail` on
AILANG 1.10.0 verified the control and found the exact empty-title,
missing-count, false-flag counterexample. The missed case above concerns
the random sampler only. The solver report leaves runtime equivalence
unestablished.
