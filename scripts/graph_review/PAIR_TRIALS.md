# Boundary-pair trials

`pair_trials.py --compiler /absolute/semaprax --source /absolute/file.spx
--scratch /absolute/private-dir` checks a verified standalone source. For each
supported scalar function it constructs a domain target, each argument's fixed
boundary values (booleans: false/true; i64: minimum, -1, 0, 1, maximum), then
all pairs of boundary values on distinct arguments. Targets are ordered by
parameter index and boundary order. An empty target denotes the full domain;
each other target lists `[parameter_index, value]` assignments.

Each target asks the bounded solver for safe ordered preconditions and its
assignments. `sampled` means a witness was generated and sent through the live
checked interpreter, `unreachable` means the solver reported unsatisfiable for
that concrete target, `unknown` is a solver unknown, and `unattempted` is beyond
the query or witness cap. Witness indices refer to the full row's trial list. `covered_by` records all samples that satisfy each concrete target, including samples found incidentally when the target was unknown or unattempted. Every witness is independently checked against all ordered safe preconditions and its target.
No claim is made about values between boundaries. Samples are deduplicated.
At most four parameters, 96 solver queries and 16 distinct witnesses are
allowed per function; the module is limited to 16 functions and 64 total
witness executions (excess refuses the whole report); unsupported shapes have no target inventory. A failed
interpreter outcome is a failure, an unknown, limit or unsupported shape is
incomplete. An empty domain is not a successful sample. Sampling does not
prove behavior or establish branch coverage.

The full `semaprax.pair-trials.v1` receipt binds compiler, tool, source and
checked graph, and contains targets and interpreter observations. `--compact`
produces `semaprax.compact-pair-trials.v1`, a full-receipt digest, counts by
target status and all unknown/unattempted targets not covered by an actual sample. Counts retain solver states even when samples cover them incidentally. It refuses
rather than silently omit gaps if the byte budget is too small. `--verify`
accepts the full receipt only and regenerates all evidence before exact byte
comparison. Exit 0 means sampled, 3 failure, 4 incomplete, 2 refusal; a report
with an empty domain is incomplete overall. Neither report grants authority.
Run focused tests with `SPX` and private SSD `TMPDIR` set.
