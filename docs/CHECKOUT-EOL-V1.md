# Indexed checkout line ending audit

Status: development source reference for the checks described below.

Audience: contributors, tool authors and reviewers.

Run `python3 scripts/audit_checkout_eol.py --root .` to check indexed Rust,
SEMAPRAX source and patch files, Lean and golden fixtures, JSONL and TOML.
The reader examines the Git index. It checks the effective
indexed `text` and `eol` attributes for each selected path and reads staged
blob bytes. Empty files and files without a final newline are admitted.
Active source inputs require explicit `text` and `eol=lf`, with no NUL
or carriage-return bytes. For the frozen inputs identified in the root
[attributes](../.gitattributes), the audit instead requires `-text` so
Git preserves historical bytes. This rule covers `docs/evidence/**`,
`e/**` and directories matching `law16-unified-*` or `law16-guest-cache-*`
directly under `benchmarks/bend2-law-v1/evidence/`. The audit still reads
these blobs and reports their NUL and carriage-return counts separately.
A nested override that enables normalization there fails the audit.
A `-text` override on ordinary source also fails.

The output is deterministic JSON, with exit 0 for no findings,
1 for findings and 2 when the audit cannot complete.

The reader caps path inventory, each blob at 32 MiB and total staged blob bytes
at 1 GiB. It streams blobs in 64 KiB chunks and emits up to 100 findings,
with an `omitted` count for the rest. Empty coverage fails. It does not
modify files or Git configuration. It does not examine worktree bytes,
all possible file types, or prove that a remote Windows checkout succeeds.
Effective attributes may include repository-local or system settings, as in
Git's own attribute resolution. Run it in the intended environment and
inspect overrides when comparing results across hosts.

[AnTT issue #19](https://github.com/anthropics/rattle/issues/19) reports
checkout conversion affecting proof inputs. [Rattle PR #57](https://github.com/anthropics/rattle/pull/57)
proposes line-ending rules and portable filenames. This audit checks the
selected staged inputs against the repository's existing LF policy.

Run `python3 -B scripts/test_audit_checkout_eol.py` for the isolated Git
fixture, including an override, binary content and index/worktree drift.
