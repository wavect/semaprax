# Protect command inputs before publication

Status: Command policy guide with a runnable fixture.
Audience: Operators configuring command input and output policies.

A trusted host can add a `flow` object to its [command policy](HOSTED-COMMAND-BUDGETS-V1.md).
Omitting it preserves the existing behavior. For example, save this policy
in a private file and run the [echo fixture](../tests/fixtures/command-policy/echo.spx).

```json
{
  "schema": "semaprax.command-policy.v1",
  "entry": "line.run",
  "flow": {
    "protect": ["process.stdin.read"],
    "release": []
  }
}
```

```sh
semaprax run tests/fixtures/command-policy/echo.spx --caps process.stdin.read,process.stdout.write --policy policy.json
```

The command exits 2 with `flow denied` before reading stdin. A preview
uses the same check. A denial applies to the whole command, including an
earlier public message it would otherwise have emitted. The check runs on
the selected, verified program before backend emission or host I/O.
Capability checks, call budgets, directory limits and publication ceilings
still apply after it passes.

## What becomes protected

The [checker](../src/hosted_interpreter/flow/walk.rs) visits the selected
entry, arguments in execution order, direct callees, statically resolved
callbacks, requirements, bodies and guarantees. Once a path reads a
protected source, **all later output on that path** needs review. This
includes constant output and output selected by a condition. An output
before the first read can pass. Each arm starts with the condition's labels.
After a branch the checker retains labels from both arms. It includes a
lazy right operand if it might run, without evaluating the program. This
can reject safe programs, including unreachable branches.

| Protected source | What it covers |
| --- | --- |
| `process.args.read` | Argument count and values |
| `process.stdin.read` | Standard input |
| `fs.read` | File contents, metadata and listing |
| `process.environment.read` | Environment names and values |
| `network.read` | Network input and connection observations |
| `ai.prompt` | Host-labelled prompt material |

A sink is a channel. `process.stdout.write` and `process.stderr.write`
are separate. `fs.write` covers file publication and mutations.
`network.write` includes connection attempts, HTTP requests and network
writes. `ai.prompt` covers a request to the selected model adapter.
A combined operation such as streaming network data to stdout also
checks its output. Each execution profile retains its own operation limits.
Adding a label does not enable that operation on a profile.

Unsupported shapes including unresolved callbacks, unmodeled calls,
loops, recursion and process launch refuse with `flow incomplete`.
The analysis allows at most 50,000 function and expression visits, 32
active functions and expression depth 128. Command journals are refused
under this policy because recordings could retain protected inputs.

## Review a release

The trusted operator owns the policy file, the review record and the
choice of compiler. Never take the policy from an untrusted program.
List each protected source once. Supply at most 128 release rows.
A row covers one source and one sink for the entire named entry at the
reviewed semantic revision. A row is broader than an individual write.
Review every write to that channel before approving the row. When several
protected sources precede one sink, each needs its own row.

For an approved echo deployment, replace the empty array with the row below
using the actual `revision` from `semaprax graph` and an operator review ID.
The placeholder deliberately fails validation.

```json
[{
  "source": "process.stdin.read",
  "sink": "process.stdout.write",
  "entry": "line.run",
  "revision": "<reviewed graph revision>",
  "review": "ticket-123"
}]
```

The revision covers canonical source and its selected prelude. Formatting
alone can preserve the revision. A changed operation requires a fresh match.
The review ID is an operator assertion. The checker neither contacts a
review service nor authenticates the reviewer.

## Embed the policy

Use `semaprax::hosted_interpreter::flow::Policy::from_json` on the inner
object. `execute_filesystem` and `execute_network` check the same entry and
program they pass to the existing hosted interpreter. The host still supplies
the provider and step budget. The [provider tests](../tests/useful_data/command_flow/providers.rs)
fail on any provider callback during a denied command.

For model calls, wrap the provider with `PromptAdapter::new`. The trusted
host binds the destination to the concrete deployment and supplies all
sources influencing the prompt, including control dependencies. Empty
provenance is refused. A reviewed prompt uses the exact destination as
`entry` and `prompt_digest(destination, request_bytes)` as `revision`.
This binds the destination and request bytes, including whitespace. The
adapter still requires the ordinary invocation capability. The [mock tests](../tests/useful_data/command_flow/prompt.rs)
count dispatches, polls and cancellations.

## Limits

The protected boundary starts at the selected command or wrapped model
adapter. Only the opt-in routes above enforce it. A trusted host must use
those routes and supply complete provenance. Other entry points, custom
adapters, unwrapped model calls, managed workspaces and arbitrary native
code are outside the claim. Source, policy and the host receiving completion
status, usage metadata and diagnostics are trusted. Timing, termination,
resource use and other covert channels are outside the model. Denials
include no input bytes. A reviewed release can disclose the entire input
on the approved channel.
