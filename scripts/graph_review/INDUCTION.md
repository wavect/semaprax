# Check recursion before accepting a repair

Use [prove_induction.py](prove_induction.py) to check one ordinary scalar
module. When an edit must preserve a trusted contract, use
[check_recursive_repair.py](check_recursive_repair.py). Both commands are
optional local checks. They use the compiler's checked graph and leave
source, compiler admission and runtime policy unchanged.

## Try a countdown

The [countdown fixture](../../benchmarks/cross-language-v1/vera/recursion/good.spx)
accepts any nonnegative signed input and promises zero. For positive
`x`, `down(x - 1)` has a smaller, nonnegative argument. The checker uses
the callee's proposed result of zero for that smaller input. It has to
show that the actual base case and recursive step both return zero, that
arithmetic is safe, and that every reachable recursive call descends.

Use a trusted checkout, an absolute `SPX` compiler path and an absolute
`PYTHON` path to an isolated interpreter with `z3-solver==5.5.0.0`.
The study used CPython 3.13.13. Set `TMPDIR` to an existing private
scratch directory. No command installs software or needs network access.

```sh
D=scripts/graph_review
F=benchmarks/cross-language-v1/vera/recursion
"$PYTHON" -I -B "$D/prove_induction.py" --compiler "$SPX" \
  --source "$F/good.spx" --scratch "$TMPDIR" > "$TMPDIR/down.json"
"$PYTHON" -I -B "$D/prove_induction.py" --compiler "$SPX" \
  --source "$F/good.spx" --scratch "$TMPDIR" --verify "$TMPDIR/down.json" \
  --compact --max-bytes 2048
```

Try the same command with `stuck.spx`. Replacing the decrement with
`down(x)` leaves the proposed result unchanged. The solver supplies a
positive input on which strict descent fails. That input challenges
this proof strategy. The checker never runs the loop to justify the
rank decision.

For a concrete fault try `bad_step.spx`. It subtracts two, so the
admitted input 1 calls `down(-1)`. The next frame fails its requirement.
The report also retains the longer path from main through 3 and 1.
The same call expression appears twice on this path.

## Compare a proposed edit with the original

Keep the trusted baseline outside the candidate's control. For this
example the candidate breaks the base case. Expect exit 3.

```sh
"$PYTHON" -I -B "$D/check_recursive_repair.py" --compiler "$SPX" \
  --baseline "$F/good.spx" --source "$F/bad_base.spx" \
  --scratch "$TMPDIR" --compact --max-bytes 8192
```

The repair report preserves two independent decisions. The
[contract comparison](AGAINST.md) looks for newly excluded inputs,
weaker promises, signature or effect changes and unexamined differences.
Induction checks execution against the candidate's own contracts.
The combined result requires both compatibility and proof. This does
not establish that a weak baseline expresses the user's intent.
See [five live repair controls](test_recursive_repair.py).

| Exit | Decision | Meaning |
| --- | --- | --- |
| 0 | `proved` | Complete module proof in this profile and, for repair, compatible contracts |
| 2 | Refusal | Invalid input, unsupported graph, tool drift, mismatched replay, stale receipt or insufficient output budget. No partial JSON |
| 3 | `refuted` | A reproduced program fault or a breaking contract comparison. Inspect the two decisions separately |
| 4 | `incomplete` | No decisive refutation and at least one unresolved step, rank or dependency |

## Induction rule

1. Require one module graph v10, v15 or v16 with explicit persistent function
   identities. The v16 path translates [guarded scalar matches](VERIFY-CONTRACTS.md#guarded-scalar-matches)
   before checking descent. A recursive call inside an arm must decrease
   whenever that arm runs. Resolve body calls by declaration and graph expression ID.
   Build the transitive call graph and group mutually reachable functions.
   Direct self-calls form recursive edges too.
2. Every called scalar function supplies its first guarantee as
   `ensures result == expression` or a signed bound `result >= expression`
   or `result <= expression`. The expression can depend on
   arguments but cannot use `result`, including inside builtin operands.
   Contracts admit the supported signed i64 [word operations](VERIFY-CONTRACTS.md#scalar-word-helpers).
   User calls are excluded even inside a builtin argument. Every function needs a guarantee to
   earn a proof. Missing summaries,
   unsupported expressions and unknown solver results never justify
   an induction hypothesis.
3. For each root check ordered requirement safety and require an
   inhabited domain. Check argument evaluation, callee requirements,
   arithmetic and the result expression in a fresh binding environment.
   For equality use the proposed result at each call. For a lower
   bound, take the signed maximum of the bound and a fresh arbitrary
   word. For an upper bound take the signed minimum. Every allowed
   answer is reachable by choosing that word. This remains true at
   both signed extremes. Different calls get independent words, so
   a client cannot assume that two calls agree from a bound alone.
   Check every guarantee against the actual one-step body. A loose
   bound can leave a caller incomplete even when the body is correct.
   Use [scalar uniqueness](VERIFY-CONTRACTS.md#check-for-a-second-scalar-answer)
   to check whether the full contract permits multiple answers.
4. To recover reachability, add a distinct Boolean marker to each call's
   safety condition. Establish body safety with all markers true first.
   Disable exactly one marker. Safety then fails precisely on paths
   requiring that call. This retains the conditional and short-circuit
   semantics of the checked lowering. A call in an untaken branch
   imposes no descent condition on that input. The checker evaluates builtins
   as scalar operations. A user call in either operand still contributes
   its own reachability and descent obligation.
5. On each reachable edge inside a recursive group, form a tuple from
   **all signed 64-bit parameters in declaration order**. Require
   matching nonempty arity, nonnegative values on both sides and strict
   lexicographic descent. An earlier decrease permits a later counter to
   reset. A constant first coordinate requires a later decrease. This
   fixed rule will reject some terminating programs, including programs
   needing a different parameter order or a derived measure.
6. Discharge dependencies together. A proof is valid only when every
   local step in the root's transitive closure succeeded. Failed members
   block the group and affected callers. Independently proved roots
   retain their own result. A disconnected failure still affects the
   module verdict.

A failed symbolic step can depend on a faulty proposed result. A solver
model alone therefore gives no execution verdict. The independent graph
evaluator must reach a real failure before interpretation. The original
outcome and the checked private caller's complete clause trace must agree.
Replay records the actual failing frame, which can differ from the
obligation that produced the model. A zero-argument caller whose blockers
are all refuted can also reproduce their failure. If bounded evaluation
returns normally or runs out of capacity the model remains unconfirmed.

## Receipts

`semaprax.induction.v1` records exact source and graph hashes, revision,
compiler identity, analysis code, Python executable, loaded solver library
and bindings, limits, and ordered function rows. A row lists group
members, rank parameter positions and obligations. `conditional` marks
a successful symbolic check whose dependencies or enclosing proof remain
unresolved. `blocked` records an unavailable check. A domain can carry an
input or a [contradiction core](CALL_PROOF.md#read-a-report).
The `replay` field belongs to the function, independently of any local
step model. `runtime_limits_proved` is always false.

`semaprax.compact-induction.v1` includes the exact full digest and
retains the runtime disclaimer. Function references are zero-based
indexes into the ordered function array.

| Record | Positional fields |
| --- | --- |
| Function | ID, status, rank positions, group references, reason, blocking references, obligations, replay or null |
| Obligation | phase, ordinal, status, reason, arguments or null, followed on edges by target reference and expression ID, or on an empty domain by the core or null |
| Replay | mode, root arguments, frame references, expression IDs, phase, ordinal, clause ID or null, status domain, code |

`semaprax.recursive-repair.v1` holds the full comparison and induction
reports bound to one candidate snapshot. Its compact form
`semaprax.compact-recursive-repair.v1` includes both compact decisions
and the combined full digest. For both tools `--verify` regenerates the
full report and demands exact bytes. Only full receipts qualify. Never
redirect stdout onto a source file or a receipt you still need.

The [module checker](VERIFY-CONTRACTS.md#choose-the-countdown-parameters)
can explicitly select a prefix of the signed tuple. This standalone
command always uses the complete tuple.

## Resource and trust limits

Inputs are pure, by-value `bool` and `i64` functions in the
[scalar expression subset](BODY_PROOF.md#limits-and-trust), including signed
AND, OR, XOR, complement, shifts, minimum, maximum and checked magnitude
in bodies, requirements and guarantees.
Every operand must be safe, even when a mask clears its bits. A reached
shift requires a count from 0 through 63. Builtin identities and signatures
must be unambiguous. Concrete replay independently evaluates these operations
and checks the result against the interpreter trace. Use
[call verification](CALL_PROOF.md) for nonrecursive generic instances.
There is no cross-module or generic induction in this command.

At most 32 functions and 128 obligations, including edges, are admitted.
Each function has at most four parameters, eight requirements and eight
guarantees. Symbolic lowering allows 512 expressions and 512 bindings
per expansion, with at most 64 bindings per frame. Queries use a 1,000 ms
timeout and 100,000 resource limit. Concrete replay stops at 32 frames,
10,000 steps, 512 events or a conservative trace size bound. Source,
graph and report limits are 1, 16 and 4 MiB. A smaller output budget
affects presentation only.

The proof is relative to the checked graph, proposed induction rule,
symbolic translation and trusted local solver. It assumes adequate
resources. The [interpreter](../../docs/INTERPRETER-V1.md) separately
enforces fuel and call depth. Neither a proof nor a replay certifies
emitted machine code. A hash binds bytes and conveys no authority.
