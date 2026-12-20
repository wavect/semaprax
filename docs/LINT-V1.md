# Standalone advisory lint v1

Run an explicit lint pass when reviewing a standalone module.

```sh
semaprax check example.spx --lint
semaprax check example.spx --lint --json
```

The pass runs ordinary source verification and HIR resolution first.
An error suppresses the advisory pass and the verified summary. The
ordinary `check` command, runtime behavior and project admission stay
unchanged. No program executes and no edits are applied.

## Interpreting warnings

| Code | Finding | Review action |
| --- | --- | --- |
| `SPX-LINT001` | An intermediate Copy scalar expression statement discards an inert value. | Use the result or remove that statement. |
| `SPX-LINT002` | An authored local with a leading underscore has a direct read. | If the read is intentional, rename the binding and its uses. |
| `SPX-LINT003` | An immutable local initialized with a scalar literal has no references. | Use the binding or add a leading underscore for an intentional unused value. |

The first rule checks parser-marked [scalar expression statements](SCALAR-EXPRESSION-STATEMENTS-V1.md)
in function bodies. It recognizes scalar literals and plain scalar variable
reads, plus one binary operation on two literal `i64` operands. Arithmetic
must produce a checked result. The admitted comparisons are equality,
inequality and ordering. The rule skips calls, control flow, indexing,
mutation, explicit bindings and block tails. It never recommends removing
a division by zero or an overflowing operation.

The second rule pairs authored let spans and variable references with
resolved binding identities. It reports the first direct read in source
order for each local, even when two disjoint blocks use the same name.
The bare `_` binding is exempt. Parameters, generated temporaries,
assignment targets and unread locals are exempt. Existing shadowing errors
still use their ordinary compiler diagnostics.

The third rule uses a conservative function-wide source census. It requires
an authored immutable let without a leading underscore, initialized by a
single scalar literal. Another declaration of that spelling anywhere in
the body excludes the name, even in a sibling block. Direct reads, calls
by name and assignment targets count as references. Calls as initializers
never qualify. Only scalar literals and variables, unary and binary
operations, direct calls, ordinary blocks, assignments, `if` and `while`
are in scope. An unsupported form such as a projection, pattern or
closure suppresses this rule for the entire containing function.

All three rules are conservative. They inspect bodies of top-level functions,
including nested blocks. The binding rule uses resolved ordinary functions
and available concrete instances. Uninstantiated templates, hidden
lowering operations, projections, implicit captures and separately scoped
closure bodies can escape this analysis. No findings is a statement about
these three checks alone. A flagged use may be intentional. The language
does not assign special runtime meaning to the underscore prefix.

## Limits and output

Supply a regular source file of at most 1 MiB at the input metadata check.
Keep it stable for the duration of the invocation. The path is limited to
1,024 UTF-8 bytes. Directories, `semaprax.toml`, missing files, paths
beginning with a hyphen and unsupported argument combinations are refused.
Use the explicit order shown above. The only optional trailing flag
is `--json`.

The CLI emits ordinary compiler diagnostics first. It then emits up to
64 lint warnings ordered by source byte range and code. That cap applies
only to the three lint rules. Human diagnostics go to stderr with the
verified summary and warning counts on stdout. In JSON mode stdout
contains one JSON object per line. Each advisory uses the compiler's
existing diagnostic fields, including `code`, `severity`, `message`,
`path`, `location` and `help`. The final verified object carries
`status`, `path`, `revision` and a `lint` object. For example, the
following `lint` value indicates six additional findings.

```json
{"schema":"semaprax.lint.v1","total":70,"shown":64,"omitted":6}
```

Exit 0 includes verified source with warnings. Exit 1 indicates compiler
failure. Exit 2 indicates invalid lint arguments or input selection.
The focused [CLI regression cases](../tests/cli_check_routing_v1.rs)
use the `lint_` filter.
