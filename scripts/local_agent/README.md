# Test a local repair under an operator policy

An operator can let an agent inspect declarations and test a change without
giving it a shell, project paths, publication rights or the compiler's stdin.
The [example](example/app) returns 41 where the test expects 42. A passing
repair leaves the original files untouched.

## Run the example

Use Python 3.11 or later on macOS or Linux. Set `SPX` to an absolute, resolved
compiler binary and `TMPDIR` to trusted scratch outside the project. Run from
the repository root. This operator example uses jq to copy the two bindings
from inspection.

```sh
agent_example() {
  python3 -IB scripts/local_agent/client.py --compiler "$SPX" \
    --project "$PWD/scripts/local_agent/example/app" \
    --policy "$PWD/scripts/local_agent/example/policy.json"
}
inspection=$(printf '%s\n' '{"operation":"inspect"}' | agent_example)
printf '%s\n' "$inspection" | jq '.result.functions'
printf '%s\n' "$inspection" | jq -c '{
  operation:"test", policy_digest, image_revision:.result.image_revision,
  target_id:"example.answer", replacement:{kind:"i64",value:42}
}' | agent_example
```

Look for `result.passed`, `result.test_reaches_target` and `settled` all true.
A passing test alone does not establish that it exercised the edited function.
Try 40 to see a failing test. Use `cancel` in place of `test` to prepare the
same candidate and cancel before its first step. Each invocation starts a
fresh session. It cannot cancel a different process's task.

## Operator boundary

The operator starts this command with fixed arguments. Give the agent only
the single request channel. Do not let it invoke the CLI with other arguments,
write the project, control the compiler or its environment, or edit the
profile. Use a staged project containing only material the agent may inspect.
Keep policy, compiler, scratch and credentials outside it. Code, ancestors
and scratch must remain trusted. Application checks provide no OS sandbox
against a hostile local user.

The [profile](example/policy.json) pins a sorted allowlist of function IDs,
an output budget, a deadline and a v7 workspace policy. Only interpreted
candidate testing is enabled alongside semantic reads, preparation and
diagnostics. Build, Git, archives and caches are disabled. The host chooses
the test step, execution and report limits. The client passes only `LC_ALL=C`
to the compiler. There is no command string, network grant or physical
source write. Protect test helpers by leaving them off the allowlist. The
workflow also rejects a target in the test module.

Send one UTF-8 JSON line of at most 65,536 bytes including LF. The first
request takes only `operation` set to `inspect`. Each subsequent request uses
exactly the fields in the test example. The replacement is one structured
expression up to 32 KiB. No filesystem path can select the edit. The client
copies a [bounded project tree](../package_proposals/snapshot.py) into private
scratch, rejecting file links and nonregular inputs. It checks the original
and copy again before releasing a successful result. A policy or image change
requires a new inspection. Compiler replay validates the candidate before
the [test task](../../docs/IMAGE-CANDIDATE-TEST-TASKS-V1.md) runs.

The deadline covers the MCP process from launch through exit. It excludes
waiting for the request, copying inputs and cleanup. The output limit counts
combined server stdout and stderr. On exhaustion the parent stops the process
group and allows two seconds to reap and drain it. A receipt records session
settlement separately from cooperative task settlement. This cannot account
for unrelated processes or a descendant that escapes the process group.

The receipt binds the request bytes, policy, source tree and, when available,
candidate and test report digests. Oversized requests have no request digest.
A refusal or unsuccessful test exits nonzero. No result grants authority to
publish the repair. Source publication requires a separately authorized step.

```sh
SPX="$SPX" TMPDIR="$TMPDIR" python3 -IB scripts/local_agent/test_client.py -v
```
