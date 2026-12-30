# Unicode traversal in SEMAPRAX and AILANG

Audience: developers choosing a traversal and benchmark maintainers.

Status: local arm64 macOS comparison of four programs per language.

[AILANG PR 3086](https://github.com/sunholo-data/ailang/pull/3086) describes
a cost when each step discards the first scalar and takes the remaining
substring. These fixtures use 2,048 scalars. Each source builds its own
input by repetition. The ASCII seed is `abcdefgh`. The mixed seed is
`aé日🙂`, with one through four bytes per scalar. Every process must
print exactly `2048` and a newline, exit successfully and leave stderr empty.

Choose a single pass for counting or scanning. SEMAPRAX uses `for c in text`.
AILANG uses `foldChars`. The suffix variants deliberately keep taking
`[1, n)`, decrementing `n` and adding the final length to the step count.
The SEMAPRAX result owns its bytes. Copying all those suffixes still
requires quadratic total bytes. For a suffix ending at the scalar count,
the new helper uses a bulk count when byte bounds alone cannot tell
whether it reaches the end. It then walks just to the start. A shorter
interior interval can incur an extra count. For an end less than one
quarter of the byte length rounded down it skips the count.

## Local observations

Median milliseconds per process and full source token counts follow.
All 70 outputs agreed, including warmups.

| Workload | Native before | Native after | AILANG run | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: | ---: | ---: |
| Single pass, ASCII | — | 2.470 | 21.943 | 55 / 67 | 55 / 67 |
| Single pass, mixed | — | 2.466 | 21.131 | 58 / 71 | 59 / 72 |
| Suffixes, ASCII | 2.562 | 2.487 | 22.769 | 89 / 102 | 89 / 102 |
| Suffixes, mixed | 21.740 | 12.658 | 27.536 | 92 / 106 | 93 / 107 |

For mixed suffixes the native median fell 41.8%. Individual times ranged
from 20.79 to 22.09 ms before and 12.32 to 13.12 ms after. The ASCII
ranges overlapped. Both single-pass programs emitted byte-identical C
before and after the change, so only one binary was timed for each.

The two SEMAPRAX columns time native binaries compiled ahead of time,
including process launch. The AILANG column times the released
[1.10.0](https://github.com/sunholo-data/ailang/releases/tag/v1.10.0)
`run` command, including its startup and frontend. These columns describe
different workflows. A pure runtime speed ratio between languages cannot
be inferred. Process startup is a substantial part of short runs.

Token pairs are SEMAPRAX / AILANG for each entire UTF-8 source file,
including module, imports, IDs and trailing newline. Counts use
`tiktoken` 0.12.0 with `encode_ordinary`. They measure these spellings only.
For [a separate contract comparison](../optional-field.md), both tools
found the same failing optional field.

## Replay

From this directory, set `BIN` to an empty private output directory,
`SPX` to the current compiler and `AILANG` to the released executable.
For the earlier native column, build the two suffix files with the
compiler from 4475c0a660 into a separate directory and append
`--previous "$OLD_BIN"` to the Python command.

```sh
for f in linear_ascii linear_mixed suffix_ascii suffix_mixed
do
  "$SPX" build "$f.spx" --target native --output "$BIN/$f" || exit 1
done
GOMAXPROCS=1 python3 measure.py --ailang "$AILANG" --bin-dir "$BIN"
```

The recorded run used focused compiler drivers calling the checked C
emitter and Apple Clang with `-std=c11 -O2`. Native build flags can affect
the replay. The AILANG Darwin arm64 executable had SHA-256
`ddc2837c53bb51325b81c0e50191119b86c886bcbf22ca44e13c98ac6721bb10`.
Network access was disabled. The runner warms each command once, then
records six observations per command. It alternates two commands or
cycles through all six permutations of three. It reports source and
executable hashes, individual times and medians. Supply binaries built
from these exact sources. The runner checks outputs and cannot attest
how the binaries were built.
