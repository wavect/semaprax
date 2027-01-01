# Use SEMAPRAX with Codex or Claude Code

Status: Project skill setup guide.
Audience: SEMAPRAX users setting up Codex or Claude Code.

Start in a trusted SEMAPRAX checkout with Python 3.11 or newer on a POSIX
host and an existing project. Pick the compiler explicitly. The setup checks
its reported version against this checkout's Cargo package version.
Choose an executable you trust. Version matching cannot authenticate a binary.

## Install a project skill

Set `SPX` to the absolute path of your installed compiler. Set `PROJECT`
to a directory containing `semaprax.toml`. For the calculator example,
use `PROJECT="$PWD/examples/calculator-project"`. For another project, find
a declaration ID with `"$SPX" doc "$PROJECT/semaprax.toml" --max-bytes 4096`.

```sh
export SPX=/absolute/path/to/semaprax
PROJECT="$PWD/examples/calculator-project"
CLIENT=codex
python3 -IB scripts/setup-agent.py install --client "$CLIENT" \
  --project "$PROJECT" --compiler "$SPX" --id calculator.add
```

Choose `CLIENT=claude` for Claude Code. The installer writes only
`SKILL.md` and an optional reading reference, `GUIDE.md`, under
[Codex's project skills](https://developers.openai.com/codex/skills/)
at `.agents/skills/semaprax/` or
[Claude Code's project skills](https://code.claude.com/docs/en/skills)
at `.claude/skills/semaprax/`. It leaves existing destinations alone.
It installs no executable, hook, server, client configuration or tool grant.
Keep the project directory free of concurrent changes during setup or removal.

The installer first runs a read-only context query with the exact ID,
both edge directions, depth one, 16 nodes and 4096 bytes of context.
Read `context.target` for the ID, kind, relative source path and module.
Check `context.truncation` before using the edges. Only this context
is subject to the 4096-byte budget. The project still has to verify.

Open the project in a new local session. Make the same `SPX` selection
available to the client. Try asking the agent to use the semaprax skill
to find the callers of `calculator.add` and explain the checked result.
Review project skills before trusting them.

## Check, repair or remove

```sh
python3 -IB scripts/setup-agent.py inspect --client "$CLIENT" \
  --project "$PROJECT" --compiler "$SPX" --id calculator.add
```

Inspection reads both installed files and recomputes context. If a
query fails, run `"$SPX" check "$PROJECT/semaprax.toml"`, correct the
first diagnostic, confirm the ID and retry. A missing ID, a version
mismatch or a modified skill exits 2 without a success report.

Use the same checkout revision to remove the skill before upgrading.

```sh
python3 -IB scripts/setup-agent.py uninstall --client "$CLIENT" --project "$PROJECT"
```

Removal requires the two unchanged files and no extra entries. Save local
changes separately and review any difference before restoring the originals.
Empty parent directories may remain. Removal is a sequence of file operations
and can be interrupted. It works even when the program no longer checks.

## Check discovery in local clients

On macOS, supply absolute paths to both installed executables, a checked
compiler and an existing scratch directory.

```sh
python3 -IB scripts/test-client-discovery.py --compiler "$SPX" --scratch "$TMPDIR" \
  --codex "$(command -v codex)" --claude "$(command -v claude)"
```

The probe uses temporary client homes and a test project. The sandbox
blocks network access. No model prompt is submitted. The local run on
31 December 2026 found no `semaprax` entry before setup or after cleanup.
Both clients discovered the project skill. With a conflicting personal
copy, Codex listed both enabled scopes, repository first. Inventory order
alone cannot establish which one a model would use. Claude Code listed
only the personal marker. Its inventory reports scope and description.
The probe recorded the absolute file it installed in each temporary project.

- codex-cli 0.180.0-alpha.5.1 used the test project containing
  `/Volumes/Extreme SSD/Semaprax/tmp/handover-1226/codex/r60/dec28/proof255.MJ1HzIPJ/skill-inventory-voi0ykld/project/.agents/skills/semaprax/SKILL.md`.
- 2.1.358 (Claude Code) used the test project containing
  `/Volumes/Extreme SSD/Semaprax/tmp/handover-1226/codex/r60/dec28/proof255.MJ1HzIPJ/skill-inventory-jvr21qg5/project/.claude/skills/semaprax/SKILL.md`.

The temporary directories were removed. The results apply to these builds only.

## Reproduce the local measurements

From the checkout, set `TMPDIR` to an existing scratch directory and run

```sh
SPX="$SPX" TMPDIR="$TMPDIR" python3 -IB scripts/test-setup-agent.py -v
python3 -IB scripts/agent_setup/measure.py --compiler "$SPX"
```

For counts, use Python with tiktoken 0.12.0 and append
`--token-cache /absolute/path/to/cache` with an existing `o200k_base` table.
The measurement disables the download fallback.

On an Apple M3 Pro with the local debug compiler built for
[4a6bf4e835](https://github.com/wavect/semaprax/commit/4a6bf4e83597c6cb4832a25d16f81dcdffb39a56),
one scripted trial per layout produced these timings.

| Layout | Install commands | Install and first query | Start to checked edit |
| --- | ---: | ---: | ---: |
| Codex | 1 | 122.91 ms | 209.55 ms |
| Claude Code | 1 | 93.90 ms | 164.82 ms |

Each trial copied the calculator into a fresh directory before timing.
The script installed the skill, used the returned path, introduced an unknown
name in `add`, required a diagnostic and repaired the sum by exchanging its
operands. Timing stopped at the successful check. Project tests then passed
before removal. These are local script timings. No model or client ran.

Both layouts used 30 tokens for the YAML fields, 276 for the entire skill
including those fields and 494 for the separate setup response. The reference
guide is loaded separately. These input sizes exclude client overhead.
Real client discovery and precedence are tracked in [#3941](https://github.com/wavect/semaprax/issues/3941).
