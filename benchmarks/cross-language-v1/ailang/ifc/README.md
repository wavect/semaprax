# Filesystem information-flow comparison

[Review XXI](../../../../docs/AILANG-TWENTY-FIRST-REVIEW.md) compares
release type checks with local, opt-in graph review. These are two
separate experiments. Neither executes the checked programs.

## AILANG v1.2.0

Use the [Darwin arm64 release](https://github.com/sunholo-data/ailang/releases/download/v1.2.0/darwin.arm64.ailang.tar.gz)
and the [matching source tree](https://github.com/sunholo-data/ailang/tree/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d).
Use absolute paths to a trusted Python 3.13 environment with `tiktoken`,
the binary, source tree and private scratch directory. The [driver](measure.py)
checks the release hash, exact version, two pinned upstream probes, custom
examples, diagnostic identity, source bytes and driver hashes. It uses
the [sandboxed release runner](../integers/measure.py) with
[network access disabled](../integers/run.sb). Each check runs in a new
directory. No release binary is downloaded by the driver.

```sh
D=benchmarks/cross-language-v1/ailang/ifc
set -- --ailang "$AILANG" --upstream "$UPSTREAM" --scratch "$SCRATCH"
"$PYTHON" -I -B "$D/measure.py" "$@" > "$SCRATCH/ailang.json"
"$PYTHON" -I -B "$D/measure.py" "$@" --verify "$SCRATCH/ailang.json"
```

The measured full JSON including LF had 6,439 bytes and SHA-256
`09d4a8681e0207c9ce66d382385688f0d0838554e1e8a559a94218cb5624deb2`.
Replay compares the entire receipt byte for byte. It contains the
source text for all eight checks.

## SEMAPRAX

[egress.py](egress.py) uses a local SEMAPRAX compiler, the same Python
environment and the pinned offline `o200k_base` cache. Set absolute
paths. It creates temporary modules and selectors under private scratch.

```sh
"$PYTHON" -I -B "$D/egress.py" --compiler "$SPX" --scratch "$SCRATCH"
```

The nine cases check the classification, argument role, call paths and
branch polarity. Three paired comparisons rotate order over three trials
each. A fresh process generates full evidence. A second process replays it
and prints a 1,024-byte brief. The driver requires the expected decision
and changes, stable full and brief bytes and a matching full digest with
zero omitted routes. Median times include process startup. Timing and
token counts for digests can vary with the machine and toolchain.
[Local results](local.json) are observations from one host.
