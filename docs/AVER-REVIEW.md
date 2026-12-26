# Aver on certificates for delivered bytes, laws and effect lists

Status: Comparative review.

Audience: language, compiler and agent tooling contributors.

23 December 2026 · [Source snapshot](https://github.com/jasisz/aver/tree/fd090ae015c24b61814fe98d2a33ea5558f1e2ce) · [Release 0.40.0](https://github.com/jasisz/aver/releases/tag/v0.40.0) · [OPT #3005](https://github.com/wavect/semaprax/issues/3005)

**Follow-up, 26 December 2026.** The [25 December survey](https://github.com/wavect/semaprax/issues/3079)
ran SEMAPRAX at `00c562822`. A second manual check at `281ce0734` recorded the
loop, effect, law and plain match examples below. The survey read help for
`--boundary-answers` without executing that command. The original measurements
remain attached to 0.13.0.

Aver is a statically typed language "for AI to write and humans to review".
Its strongest idea is that a compiled WebAssembly file can ship with a Lean
proof of what its exports compute, checked against the delivered bytes by a
separate verifier. SEMAPRAX can emit a receipt for a narrower scalar profile. The table
distinguishes the proof attached to a module from the checks on its source.
The original review found strengths in persistent identities, semantic change tooling, ownership, loops, the MCP
server and the breadth of machine-readable evidence.

This review read Aver at commit `fd090ae` (tag `v0.40.0`, committed
21 December 2026, released 22 December): the README, the release notes,
`docs/language.md`, `docs/cli.md`, `docs/certification.md`, `docs/effects.md`,
`docs/lean.md`, `docs/pushback.md`, `docs/diagnostics-schema.md`, two programs
under `examples/core/` and the file tree. **Aver was read, not installed or
run.** Every statement about its behavior is its documentation's claim. The
SEMAPRAX observations come from a local debug build that reports
`semaprax 0.13.0`, on four small files kept outside the repository. No model
was called and no timing was measured.

**Correction, 25 December 2026.** The first version of the table compared the
certificate under "Is the delivered binary what the source means?" and set it
against our replay, which starts from the source and runs the compiler. A reader
pointed out that the certificate answers another question: what these exact bytes
compute. That is right. The table now separates the two questions and compares the
certificate with our receipt, which `--certify` writes since #3012. For these rows
the current [certification document](https://github.com/jasisz/aver/blob/main/docs/certification.md) was read again. Calling one of the two
"more general" was wrong. Follow-ups: #3065, #3066, #3067.

## What Aver is

A module states an `intent`, what it `exposes` and its `effects`. A function
carries a `?` description, an effect list such as `! [Console.print]` and a
`verify` block beside it. `decision` blocks record a choice, the rejected
alternatives and the functions affected. The language has no `if`, no loops,
no closures, no exceptions, no null and no mutation; branching is `match` and
iteration is recursion. `Int` is arbitrary precision. Backends are a bytecode
VM, generated Rust, wasm-gc, WASI 0.2 components and Lean proof export. The
repository is MIT licensed, was created in February 2026 and had 79 stars at
inspection.

```aver
fn safeDivide(a: Int, b: Int) -> Result<Int, String>
    ? "Safe integer division. Returns Err when divisor is zero."
    match Int.div(a, b)
        Result.Ok(q)  -> Result.Ok(q)
        Result.Err(_) -> Result.Err("Division by zero")

verify safeDivide
    safeDivide(10, 2) => Result.Ok(5)
    safeDivide(7, 0)  => Result.Err("Division by zero")
```

## Feature by feature

| Question | Aver 0.40.0 (as documented) | SEMAPRAX (as observed or documented) | Verdict |
| --- | --- | --- | --- |
| What do these exact bytes compute? | [`aver compile --target wasm-gc --certify`](https://github.com/jasisz/aver/blob/main/docs/certification.md) writes a certificate with a plan, the meaning of each certified function. `aver-cert verify` lowers the plan to Wasm itself, requires the result to equal the code in the file, and Lean checks that this code computes what the plan means. It needs the file, the certificate and the checker; not the source, and not the compiler. Pure functions over Int, Bool, String, records, variants, Option, Result and lists are admitted. A module may also hold uncertified functions, which are listed with a reason. The basic statement is about calls that return; a second level also proves that they return. | `build --target wasm --certify` writes a receipt, and [certificate.py](../proofs/kernel-stack/codec/README.md#check-a-module-without-the-compiler) checks the module with the receipt and Lean, without the compiler. The profile is `i64` and `bool` functions, also with assignments, loops, early exits, prints and recursion (#3067). Each export whose callees are in the profile has its own theorem for every argument list, and the others get a reason (#3065). A module with a memory has no certified export. The statement includes the output, the arithmetic failure codes and those of contracts. It includes termination for functions without `while`, `loop` and recursion; for the others it is about each run that ends, and the report says which case it is. | Aver ahead on data types (#3067). Both certify single functions of a module. SEMAPRAX states more about failures, for a far smaller profile. |
| Is that the function I wrote? | A separate proof, called a source bridge, that the plan computes the source function. Not every certified function has one, and it is relative to the source model that the compiler emits. Without a bridge the compiler is trusted for this link. | The receipt carries the canonical source text itself, and Lean checks that the certified functions render to that text. `--source` compares it with the copy of the reader, and the report says whether that was done (#3066). That the compiler reads the text as the model does remains an assumption. | Different designs. SEMAPRAX has no gap here inside its profile; Aver covers far more functions. |
| Can the build be repeated and compared? | Not what the certificate claims; its documentation says that it is no attestation of a reproducible build. | The [Kernel-0 theorem](../proofs/kernel-stack/README.md) and the [resource theorem](COMPARISON-TWENTY-SECOND-FOLLOW-UP.md) are replayed by a driver that starts from the source, runs the compiler and compared 18 complete Wasm files byte for byte. | Not comparable: the replay is about the compiler's output for given sources, a certificate is about a given file. |
| What must a certificate reader trust? | The verifier, one Wasm validator check, Lean, SHA-256 and named runtime helper contracts, which are pinned but not proved. A `--paranoid` mode uses every kernel the Lean release ships. | The local receipt binds tool executables by hash; at most `propext`, `Classical.choice` and `Quot.sound`; arithmetic imports are a modeled host ABI. | Comparable honesty. Both name what is not proved. |
| Examples beside the code | `verify fn` cases are required by `aver check` for every pure non-trivial function. | [`test_` cases](PROJECT-TEST-CASES-V1.md) in the same file ran with `semaprax test calc.spx`: 2 passed. They are optional. | Aver ahead on enforcement. |
| Universal properties | `verify f law name` with `given` domains, `when` guards, `because` steps, `induction x`; `aver proof` exports to Lean and auto-proves some shapes, emitting `sorry` otherwise. | A [file law](FILE-LAWS-V1.md) relates calls directly. `properties` samples it. Since [#3072](https://github.com/wavect/semaprax/issues/3072), `test` can prove some laws whenever the calls return. The separate [list induction](LIST-INDUCTION-V1.md) route covers five fixed laws. | Aver has source induction steps. Our file laws do not feed the general Lean or Z3 routes. |
| Termination | `shrinks` laws name a measure, are sampled by `verify` and proved by `aver proof`; mutual circles are allowed when something gets smaller. | A [`decreases` clause](PROPERTY-TESTS-V1.md#decreases-clauses) names a measure for a function or loop. Samples compare successive values and `SPX-LINT018` detects some failures statically. | The sample check alone cannot prove termination. |
| Adversarial inputs | `aver audit --hostile` adds type-boundary values to every law and hostile answers to classified effects. | [Boundary answers](PROJECT-TEST-CASES-V1.md#boundary-answers) vary one declared input at a time. [Result mutations](PROPERTY-MUTATIONS-V1.md) probe contract strength. | The 25 December survey at `00c562822` inspected help only for `--boundary-answers`. No matched run. |
| Effect lists | Method-level, such as `Disk.readText`. `aver effects` reports missing and unused entries against the computed minimum and `--write` rewrites them. | A missing effect is `SPX-E102`. A surplus declaration can trigger `SPX-LINT019` and a [fix plan](https://github.com/wavect/semaprax/issues/3014). | Both detect extra effects. Compare fixes separately from runtime grants. |
| Capabilities per target | `aver capabilities` prints one row per contract for each of four targets. | [`capability-manifest`](CAPABILITY-MANIFEST-V1.md#language-effects-and-targets) keeps the five ambient domains and adds `language_effects` rows for interpreter, native and Wasm. | A row distinguishes provided, host-bound and unsupported effects. |
| Record and replay | `aver run --record`, `aver replay --test --diff`; recordings are stated to be byte-compatible across three backends. | `run --caps --policy --record` and `--replay`. | Comparable; cross-backend equality not checked here. |
| Context for an agent | `aver context --budget 10kb`, `--decisions-only`. | `context`, `doc --max-bytes`, `query`, `compact`, and the [MCP service](PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md). | SEMAPRAX ahead in depth; Aver has decisions as data. |
| Onboarding | `aver agent-connect` writes two skill files and a marked `AGENTS.md` section, idempotently; `llms.txt`; a browser playground. | [`llms.txt`](../llms.txt), a [skill](../skills/semaprax/SKILL.md), `skills get` and generated guides. [Playground source](PLAYGROUND-V1.md) exists. | No hosted SEMAPRAX playground was verified in this survey. |
| Editor and agent protocol | LSP and a VS Code extension. The README and CLI reference do not mention MCP. | LSP, VS Code extension, MCP. | SEMAPRAX ahead. |
| Changing code safely | Text edits and `aver format`. | Stable `@id`s, semantic patches, `change preview`, `assurance-diff`, [contract lock](CONTRACT-LOCK-V1.md). | SEMAPRAX ahead. |

## Paired programs

**26 December 2026, comparison with `00c562822` and `281ce0734`.** The three
observations below record 0.13.0. A plain match on the owned `Result` of a call
subsequently ran. This does not establish every `if let` form. A single file
can declare a law comparing two calls. [#3013](https://github.com/wavect/semaprax/issues/3013)
also records support for matches and `Result` in properties, two-sided input
bounds and strict failure on deferred functions. The old 7-of-32 count was
never remeasured for this review.

**Calculator.** The Aver example above was ported with a `Result<i64, string>`
function, an `add` with two bounded `requires` and `ensures result == b + a`,
and two `test_` cases. `check`, `run`, `test` and `--lint` passed. Three
things were learned on the way.

- `match safe_divide(10, 2) { Ok(q) => …, Err(e) => … }` is refused with
  `SPX-O111` "plain variant match requires a Copy scrutinee" and two
  `SPX-T216` lines. The accepted spelling is `match own …`. Neither message
  has a `help:` line, and `help diagnostic SPX-O111` answers "No curated
  advice for this code". `if let Ok(q) = d(10, 2) { … }` is refused the same
  way. Aver's `match` on a `Result` needs no qualifier, because it has no
  ownership.
- `properties calc.spx --max-cases 32` analyzed 2 of 5 functions and exited 0.
  `safe_divide` was deferred as `unsupported_result_type` and both tests as
  `match_expression`. For `add`, 25 of 32 candidates were filtered by the
  bounds and 7 were checked. Aver's `given a: Int = -2..2` states the domain,
  and its `verify` reports a case it could not answer as declined and fails.
- A law that relates two calls, such as `add(a, b) => add(b, a)`, has no
  single-file form here; the `ensures` above states it by rewriting the body.

**Effects in 0.13.0.** A function declared `uses { clock.read }` and performed nothing.
`check` and `check --lint` reported no warning. `capability-manifest` on the
same file answered `SPX-K202`: `clock.read`, the effect used in our own skill
file, is outside the manifest's vocabulary. A stdout test with
`@expect_stdout("Hello, Ada!\n")` passed.

**25 December 2026, `281ce0734`.** The unused clock declaration drew
`SPX-LINT019`. The manifest accepted `clock.read`. Its target row distinguishes
a host binding on Wasm from provision on the interpreter and native target.

**Termination in 0.13.0.** `spin(i)` calls itself with `i + 0 * i + 1 - 1`, which equals
`i`. `check --lint` passed, since `SPX-LINT018` compares argument text.
`properties` reported `call_depth_exceeded` as a runtime reason, no
counterexample, and exit 0. In Aver the same function would need a `shrinks`
law or an automatic structural case, and a failed sample names the call line
and the measure before and after.

**26 December 2026.** The `00c562822` survey revisited this case. With
`decreases i`, the [documented rule](LINT-V1.md#a-loop-or-recursion-without-progress)
at `322668b6b` recognizes the unchanged affine expression above. The manual
check at `281ce0734` also flagged a growing loop measure. Neither observation
proves that the original unannotated program terminates.

## What is not comparable

- Aver has no loops, mutation or ownership; SEMAPRAX has all three and a
  native C backend. Ease of authoring was not measured in either direction.
- Aver's `Int` cannot overflow. SEMAPRAX faults on `i64` overflow with a code.
- Aver's independent products (`(a, b)?!`) and its process coordinator have
  no counterpart examined here.
- Source size was not compared: the two calculator files do not state the
  same things.

## Aver claims not verified

- That `aver-cert verify` accepts the shipped examples and rejects other
  bytes. Not run.
- That recordings replay identically on VM, self-host and wasm-gc.
- That Lean "checks all twenty laws universally" for `examples/knowledge`.
- "A 45-module project loads in about half the time" (release notes).
- That models pick the language up quickly (`docs/pushback.md`). The author's
  own [intent-trace](https://github.com/jasisz/intent-trace) study, read from
  its README, reports that Aver and a Python transliteration with the same
  prose are level within noise for four of six reviewer models, and that
  Python is ahead once the prose is removed. It measures review of diffs, not
  authoring, and its judges are models.
- The release notes state that the proof kernel accepted a false law in
  versions 0.31.0 to 0.39.0 and that 0.40.0 refuses it. This is a disclosed
  soundness fix, taken from the notes.

## Gaps

These requests record the gaps seen in SEMAPRAX 0.13.0.

**26 December 2026.** Read items 2–7 against the `00c562822` survey above
and [#3013](https://github.com/wavect/semaprax/issues/3013) and
[#3014](https://github.com/wavect/semaprax/issues/3014). The proposals preserve
the original scope, including the outstanding solver request in item 3.

1. **[OPT] Certify a Wasm build from the command line and verify it with a separate tool**
   Add `build --target wasm --certify` for the Kernel-0 profile, writing the receipt beside the module.
   Ship the verifier as its own command that needs only the bytes and the receipt.
   List every export outside the profile as uncertified with a reason.

2. **[OPT] Check properties of functions that match or return Result, and fail when functions are skipped**
   `properties` defers `match_expression` and `unsupported_result_type`, then exits 0.
   Admit both, and add `--strict` so that a deferred function or `call_depth_exceeded` fails the run.
   Let a function state its sample domain so that narrow bounds do not filter most candidates.

3. **[OPT] State a law over several calls in a single file**
   A law such as `add(a, b) == add(b, a)` or `f(x) == spec(x)` needs a Project LawSet today.
   Add a file-level law with named inputs and an optional guard, sampled by `test` and `properties`.
   Send the same law to the existing Z3 and Lean routes.

4. **[OPT] Declare a termination measure and check it**
   Add a `decreases` clause for recursive functions and loops.
   Check it on sampled calls, reporting the call site and both values, and discharge it with the solver where possible.
   `spin(i + 0 * i + 1 - 1)` passes `check --lint` today.

5. **[OPT] Report declared effects that nothing performs, and offer the minimal lists**
   A function with `uses { clock.read }` and a pure body passes `check --lint` without a warning in 0.13.0.
   Compute the least set over the call graph and warn on surplus entries in `uses` and `permit`.
   Attach a fix plan that rewrites the lists; overlaps the unused-effect line of #2991.

6. **[OPT] Give capability-manifest a row for every effect the language has**
   The manifest refuses `clock.read` with `SPX-K202`, so a file from our own skill text gets no manifest.
   Cover each language effect, and state per target whether it is provided, host-bound or unsupported.
   Keep the closed ambient domains as a view of that table.

7. **[OPT] Answer effects adversarially in tests**
   Tests take fixed `@given_file`, `@given_env` and `@given_stdin` texts.
   Add an opt-in run that substitutes boundary answers: empty, maximum size, missing file, invalid UTF-8.
   Report these failures under their own outcome so that they can be routed separately.

8. **[OPT] Say `match own` in SPX-O111 and SPX-T216, and accept `if let` on an owned Result**
   A plain `match` on `Result<i64, string>` gives three errors and no `help:` line.
   Add the help line and curated advice with the accepted spelling.
   Admit `if let Ok(v) = call() { … } else { … }` for owned Option and Result.

9. **[OPT] Record design decisions as checked declarations**
   Add a declaration with reason, chosen, rejected and the affected `@id`s; refuse unknown ids.
   Export them alone within a byte budget through `doc` and MCP.
   Low priority: Aver's own study found the benefit comes from the prose, not the syntax.

10. **[OPT] Install the skill files into an existing project with one idempotent command**
    `skills get` prints text; nothing writes `.claude/skills/` and a marked `AGENTS.md` section.
    Write only between markers, refuse unmanaged files, and print created, updated or unchanged.
    Not verified here whether `semaprax new` already does this for fresh projects only.

A browser playground is the eleventh gap and was reported in the earlier
research list.

## Short verdicts on four other languages

Read from each repository's README and release notes at the stated commit.
Nothing was installed or run.

**NanoLang** — [jordanhubbard/nanolang@45b2c50](https://github.com/jordanhubbard/nanolang/tree/45b2c502d94fbde8a95f80b5ecafac48492e0ec0), v5.1.0 of 11 December 2026, 645 stars, Apache-2.0, written in C.
Prefix-call syntax with a mandatory `shadow` test block for every function; compiles to C and to a bytecode VM that runs foreign calls in a separate process.
Core semantics are stated to be proved in Coq without `Admitted`: soundness, progress, determinism and big-step/small-step equivalence. This is a proof about the calculus, not about the compiler.
The README says v5.1.0 shipped with its planned scope deferred to v5.2.0 and that the architecture gates are unfinished.
Worth a review for mandatory tests and the isolated-FFI runtime. No agent benchmark was found in the README.

**Thermite** — [Corvidae-Coding-Projects/Thermite@84d276e](https://github.com/Corvidae-Coding-Projects/Thermite/tree/84d276e76ed02509ea58812efc15861d58580a42), last commit 1 August 2026, 56 stars, MIT, written in Rust.
Every function states `req`, `ens` and `fx`; loops carry `inv` and `dec`; `forge check` proves or returns a counterexample and writes an assurance manifest.
`forge build` lowers to Rust with runtime checks and confines the executable with a seccomp filter derived from `fx`.
The full proof stack needs Verus, Lean, Mathlib, CVC5 and Z3, and is tested on x86-64 Linux only. The README calls it experimental research software.
Closest to our assurance manifest. Its loop `dec` clause and effect-derived sandbox are the two ideas to compare. Quiet for four months.

**Jacquard** — [FriendMachine/jacquard-lang@07add54](https://github.com/FriendMachine/jacquard-lang/tree/07add54c1eb7ad6a81a9c471009f12c427a6fc2c), Core 0.4.0 of 18 December 2026, 123 stars, Apache-2.0, written in OCaml.
Effect rows in every signature; the runtime refuses any world effect not granted with `--allow`; handlers let one program run against a stub, a script, a recorded trace or a probability model.
`jac review run` compares two versions over modeled failures and flags a changed order of effect calls even when results are equal.
The README calls it a research prototype and says no real network adapter ships; the release notes disclaim any saving in review time.
Worth a full review for behavioral diff over effect traces, which our `assurance-diff` does not do.

**Truss** — [finiteloop/truss@281b961](https://github.com/finiteloop/truss/tree/281b9611f459b8e43b5934046649de40edeff162), last commit 4 December 2026, 946 stars, Apache-2.0, written in Rust, no tagged release.
Packages are contracts; providers implement them and ship a `package.proof` that the consumer replays when binding the provider.
Callers are proved against the contract's claims only, so a provider can be swapped without re-proving callers.
The claim that replay "can be an order of magnitude faster" than proof construction has no measurement in the README; the author calls Truss "just a prototype".
Worth a review for proofs shipped with dependencies, next to our contract lock and package evidence.

## Evidence and limits

| Subject | Evidence |
| --- | --- |
| Aver | Files read at `fd090ae` through the GitHub API and raw content. No build, no run. |
| SEMAPRAX | `check`, `run`, `test`, `properties`, `check --lint`, `capability-manifest`, `doc` and `help` on four scratch files with one local debug build, 0.13.0. |
| Other four languages | README and release metadata at the commits above. |

The local build may be older than this branch. Gaps 2, 5 and 8 should be
rechecked on a current build before work starts. No full gate, hosted
qualification, timing, token count or agent trial is claimed.
