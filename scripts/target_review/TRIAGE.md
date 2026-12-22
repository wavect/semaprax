# Triage independent source files

Use `triage.py` to see which positions in a list of standalone SEMAPRAX
sources have diagnostics. The compiler checks every entry independently.
For a project with cross-file imports, use a project check instead.

Use Python 3.11+ on POSIX, a stable trusted compiler at an absolute regular
file path and a private existing scratch directory at an absolute path.
Keep the inputs and parent directories stable during the check.

```sh
tool=scripts/target_review/triage.py
python3 -I -S -B "$tool" --compiler "$SPX" --scratch "$SCRATCH" \
  --max-bytes 1024 -- "$first" "$second" "$second"
python3 -I -S -B "$tool" --compiler "$SPX" --scratch "$SCRATCH" \
  --focus 2 -- "$first" "$second" "$second"
```

Pass 1 through 32 explicit regular file paths in order. Relative paths
use the caller's working directory. Repeated paths occupy distinct
positions. The reader rejects final symlinks, directories and special
files. It never searches directories or passes the source paths to
the compiler. Each file must be UTF-8 of at most 256 KiB. The compact
JSON request must fit 1 MiB after escaping. The compiler runs with the
operator's permissions. Use a trusted compiler and stable storage.

## Read the lines

The header reports input count, total errors, total warnings and the
SHA-256 of the exact JSON source array sent without a trailing LF.
It binds the ordered source bytes. File names and locations on disk
are outside this identity.

Each following summary line gives the zero-based argument index, error
count, warning count, first error code (or first warning when there are
no errors), and `start:end` in half-open UTF-8 bytes. A dash means no
location. A normal summary omits clean entries. Counts include duplicates.

The reader checks the [compiler responses](../../docs/DIAGNOSTIC-WRITER-V1.md)
before returning any line. It requires the exact request digest, a
complete canonically grouped sequence of runs, unsigned counts, valid
code and span shapes, UTF-8 byte boundaries for every covered input and
agreement with the compiler exit. It limits the summary receipt to 8 KiB.
The digest checks pairing with this request. It cannot authenticate the
compiler or prove the reported facts.

## Explain one position

`--focus INDEX` repeats the complete batch check, retains its aggregate
status and prints only the selected entry after the header. A clean
selection prints `INDEX clean`. The next line is `detail INDEX` followed
by the selected `--brief-json` array including status, all severities,
codes, spans and full diagnostic messages. These messages can contain
source text. Use the ordinary diagnostics route for help or derived
line and column information.

The reader asks the compiler independently about the selected snapshot.
It recomputes both counts and the first diagnostic of the highest
severity, then checks them against the run. It rereads every source
before returning a result. Changed bytes refuse the whole operation.
These comparisons provide no lock, atomic snapshot or permission to
apply changes. When making separate summary and focus calls, compare
the two header digests before connecting their results.

`--max-bytes` accepts 1 through 4,194,304 bytes, defaults to 4,096 and
includes the final LF. Each compiler invocation allows 60 seconds and a
4 MiB output ceiling. Exit 0 means no errors anywhere in the batch.
Exit 1 means at least one error, even with a clean selection. Exit 2
means refusal, including source drift, inconsistent reports or an
insufficient output budget. A refusal emits no partial result.

```sh
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/target_review -p test_triage.py -v
```
