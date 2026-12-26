# Browser playground v1

Status: Built and run locally.

Audience: Playground users and maintainers.

The static page has been built and run locally. This repository does not
publish a hosted instance.

The playground is one static page with a program, its output and its
diagnostics. The checker, the formatter and the interpreter are the compiler's
own code, built as one WebAssembly module (`crates/semaprax-playground`). No
server runs or sees a program.

## Build it

```sh
scripts/build-playground.sh dist/playground
```

The directory must not exist. Any static web server can serve it; opening
`index.html` as a file does not work, because browsers load modules and workers
only over HTTP. The build needs the Rust standard library for
`wasm32-unknown-unknown` (`rustup target add wasm32-unknown-unknown`). A
toolchain without it, but with the `rust-src` component and LLVM's `wasm-ld`,
can build that library too:

```sh
RUSTC_BOOTSTRAP=1 \
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_LINKER="$(brew --prefix llvm)/bin/wasm-ld" \
PLAYGROUND_CARGO_ARGS="--locked -Zbuild-std=std,panic_abort -Zbuild-std-features=" \
scripts/build-playground.sh dist/playground
```

The first build downloads crates that a build for the host never needs. Most
of them are browser parts of `reqwest`, which the module leaves out but Cargo
still fetches.

The checks of the page and of the built module are:

```sh
node --test crates/semaprax-playground/tests/link.test.mjs
PLAYGROUND=dist/playground node --test crates/semaprax-playground/tests/module.test.mjs
```

At `71738e09a`, all nine module tests passed on Node 24.15.0 with its
default stack. The local browser verified the example, opened its fragment
in a fresh tab without running it, then printed three lines and returned
zero on Run. This used Rust 1.98.0 with the standard library built from
source, LTO disabled, optimization level 1 for dependencies and level 0
for the compiler library to limit build memory. The 31,116,527-byte module
had no imports. This check measures behavior, not optimized download size.

## What a program can do there

| Part of a program | In the playground |
| --- | --- |
| No permit | `main`'s value is shown |
| `process.stdout.write`, `process.stderr.write` | shown after the run |
| `process.args.read`, `process.stdin.read` | the two text fields |
| `clock.read` | the time at which the run started |
| `fs.read` | every read fails with `semaprax.filesystem.v1` status 6, access denied |
| Any other permit, imports | refused, as `semaprax run` refuses them for one file |

The module has no imports, so nothing in the browser can be reached from it.
The source is at most 256 KiB, a run at most 10,000,000 steps without a permit
for input, and the text that a run without permits builds at most 64 MiB. The
compiler has a worker of its own; Stop ends it and starts another one.

The Wasm module reserves 64 MiB for the stack in linear memory. The browser
also limits its own call stack. The interpreter checks for low linear stack
space and stops at 48 nested evaluator calls on Wasm. This host guard does
not charge calls performed iteratively by the scalar machine. The language
limit remains 256 frames. A browser can still run out of stack sooner, for
example in deeply nested expressions. In that case the worker reports the
trap and discards the instance.

## Links

"Copy link" puts the program, its arguments and its standard input into the
fragment of the address, the part after `#`, which a browser does not send to
the server. The form is `#1.` and the base64url text of the deflated JSON list
`[source, arguments, stdin]`. The UTF-8 JSON can occupy up to 1 MiB. The
compressed bytes have a separate limit of 1 MiB plus 64 KiB for deflate overhead.
Copying and opening a link enforce both limits. Opening a link shows its program
and does not run it.

The arguments field has one argument per line. A final line break ends the
last argument. A blank field means no arguments, and one blank line means
one empty argument. An argument containing a line break cannot be shown in
this editor, so the page refuses to open such a link.

## The module

The module exports `memory` and four functions. `playground_input(length)`
returns the place for a JSON request of that length, or 0 when it is too long.
`playground_answer()` answers it, and `playground_output()` and
`playground_output_length()` name the JSON answer. A request has `command`
(`check`, `fmt` or `run`) and `source`, and for `run` also `arguments`, `stdin`
and `clock_ms`. This is the page's own interface and may change with it.

On `wasm32` the compiler library leaves out `authentication`, `durable_jobs`,
`https_client`, `release_provenance` and the TCP network provider: they need
sockets, file locks or random bytes from a host.
