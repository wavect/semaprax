# Ask a local agent to generate and run a SEMAPRAX calculation

“Compute 6 times 7.” gives the model two operands. It chooses the operator.
The server constructs a single `main` around that expression, checks the
file, then runs the interpreter on that same file. The client receives the
program and the interpreter's stdout alongside the compiler diagnostics.
Check the returned source against your intent. A successful run only means
that the selected program executed.

## Try it locally

This experimental [A2A 1.0 HTTP+JSON](https://a2a-protocol.org/latest/specification/)
subset uses Python 3.11+, Node 22+, an existing SEMAPRAX binary and the
Apple Silicon Homebrew layout for llama-completion, ggml, OpenMP and
OpenSSL. Supply a trusted local Qwen2.5 0.5B Instruct GGUF file and a
private scratch directory on the SSD. The probe starts its own loopback
listener and independent Node client. It creates two random credentials
in memory, stops the listener and checks that all child directories are gone.

```sh
python3 -IB -m unittest discover -s scripts/checked_agent -p 'test_*.py'
python3 -IB scripts/checked_agent/probe.py --compiler "$SPX" \
  --binary /opt/homebrew/bin/llama-completion --gguf "$MODEL" --scratch "$SCRATCH"
```

For another local client, use `serve.py` with the same four arguments.
Supply a single JSON line on stdin mapping one to eight distinct lowercase
tenant names to independent random bearer tokens. Generate each token with
`secrets.token_urlsafe(32)` and pass it privately to its client. Keep these
out of shell history, URLs and logs. The server prints only its loopback
base URL. Stop it with Ctrl-C to drain active tasks and invalidate all
tokens and receipts. Provision fresh credentials on restart.

## Send and verify

1. Read `GET /.well-known/agent-card.json`. Check the advertised origin
   against the loopback address the operator provided. Refuse redirects.
2. Send `Authorization: Bearer <token>` and `A2A-Version: 1.0` on all
   subsequent requests. Use `Content-Type: application/a2a+json` on POSTs.
   Send the following body to `POST /message:send`.

```json
{
  "message": {
    "messageId": "trial-1",
    "role": "ROLE_USER",
    "parts": [{"text": "Compute 6 times 7."}],
    "metadata": {"allowRun": true, "maxTokens": 32}
  },
  "configuration": {"returnImmediately": true}
}
```

3. Use `task.id` to poll `GET /tasks/{id}` or send `{}` to
   `POST /tasks/{id}:cancel`. Omit configuration to wait on send. Cancel
   waits for a running child to exit. A late result is discarded. Already
   settled tasks return 409 on cancellation. Unknown and other tenants'
   task IDs both return 404.
4. Read `artifacts[0].parts[0].data` on a settled execution. Hash the exact
   UTF-8 source and compare it with `sourceSha256`. The local extension
   `POST /verify` takes `{"receipt": ...}`. The server verifies the
   tenant-bound HMAC with a process-local key, checks the compiler digest,
   then checks and executes the original source again. A successful replay
   returns `{"verified":true}`. Replay spends no model tokens. It cannot
   authorize an edited program or authenticate a receipt after restart.

Each request must explicitly approve both execution and 1–64 output tokens.
Admission charges the whole reservation, including cancellation. Each tenant
gets 64 tokens and four tasks per server lifetime. The shared capacity is 32
tasks with one worker and eight HTTP handlers. Message IDs must be unique
per tenant. A one-token completion can exhaust its budget before emitting
an expression. This produces a failed task with no executable artifact.
The endpoint only accepts the documented fields and a single printable
ASCII prompt of at most 256 characters with two unsigned operands in
0–9999 in evaluation order. The server validates operand order, grammar
and end of generation before writing any candidate. It supports four
integer operations. It does not evaluate arbitrary supplied source.

## Authority and limits

Keep this on a trusted Mac. Both the model and compiler are selected by
the operator. Each invocation gets a separate temporary directory, limited
environment, no stdin and an explicit macOS sandbox profile. The model
gets the prompt, GGUF and its runtime libraries. Compiler invocations get
only the candidate and platform resources. The generated function has no
permits. The service has no issue submission operation. The service does
not log requests. Local process administrators remain trusted.

Each child has 12 CPU seconds, a 20-second wall deadline and 64 KiB per
output file. One execution slot serializes generation, checking, running
and receipt replay. There is no enforced memory ceiling. Tools, libraries,
model and scratch ancestors must remain trusted and unchanged during a
session. The receipt pins the three main files. Shared libraries and the OS
are outside those pins. The sandbox profile depends on private macOS
interfaces and refuses failed launches. Loopback HTTP has no TLS. Do not
forward or expose it. Hosted isolation and deployment remain under #3975.

## Evidence for #3976

The [local trial](local-trial.json) used macOS 26.5.1 arm64, Node 24.15.0,
llama-completion 0.5.0 build 11146 and the recorded tool digests.
[The independent client](independent_client.mjs) checked 11 groups,
including denial before execution, receipt tampering, cancellation,
model and tenant quotas, and cross-tenant refusal. Multiplication returned
42. Division by zero produced warning `SPX-S114`, arithmetic status 4 and
empty stdout. Both executions replayed. Fifteen model and task tests
passed separately with injected runners. No hosted deployment, general
agent interoperability suite or free-form program generation was tested.
