# Concurrent reference service on loopback

The [driver](measure.py) compares the original serial listener with one
and four workers using the same executable and checked service project.
One client pauses 50 ms between HTTP header fragments. Three send the
same requests without a pause. Each client starts another health request
as soon as the previous one finishes. The test checks HTTP 200, the exact
initial state digest and a zero sequence number on every response.

Each round rotates the three modes and starts a fresh process for each.
Traffic lasts one second plus the time to finish outstanding requests.
The denominator includes that final time. Only the two worker modes have a
drain measurement. After traffic stops, a separate client starts a partial
request, waits 30 ms, signals the process and waits another 50 ms before
finishing the request. The response must still be correct and the process
must exit successfully. The serial process receives SIGTERM after all
requests complete and exits by signal.

## Repeat locally

Use absolute paths to a trusted server, the service project and a private
scratch directory. The script creates disposable synthetic credentials,
state and run bundles under that directory. It requires Python on macOS
or Linux with permission to bind a loopback port and signal its own child.

```sh
python3 -IB benchmarks/reference-service-concurrency-v1/measure.py \
  --server "$SERVER" --project "$PWD/examples/task-service-project" \
  --scratch "$SSD_TMP" --repetitions 3
```

The [process tests](../../crates/semaprax-native-host/tests/runtime_host/reference_service_acceptance/concurrent.rs)
exercise TLS, conflicting mutations, delivery and restart separately.
Run the focused checks one at a time.

```sh
cargo test --locked --offline -p semaprax-native-host --features system-sqlite \
  --test runtime_host -- reference_service_acceptance::concurrent:: --test-threads=1
cargo test --locked --offline -p semaprax-native-host --features system-sqlite \
  --lib -- reference_service::serve:: --test-threads=1
cargo test --locked --offline -p semaprax-native-host --features system-sqlite \
  --bin semaprax-reference-service -- bounded:: --test-threads=1
```

## Local results

The macOS arm64 debug build with the `system-sqlite` feature enabled used
the snapshot store for this run. All 142 traffic responses passed, as did
the six separate drain probes. Each cell below is the median of three
trials for that mode. Fast p95 covers the three clients without the delay.
RSS is the server process peak, including startup. Drain is the time from
signal to exit, including the deliberate 50 ms delay.

| Listener | Requests/s | p50 ms | p95 ms | Fast p95 ms | RSS MiB | Drain ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Serial | 7.08 | 563.3 | 566.5 | 565.2 | 74.0 | — |
| One worker | 6.93 | 564.3 | 595.8 | 595.8 | 75.1 | 205.4 |
| Four workers | 24.66 | 150.3 | 209.1 | 153.6 | 80.2 | 207.6 |

The four-worker listener reduced waiting for the immediate clients while
using more memory. These [nine short trials](macos-arm64.json) cover only
plaintext health reads on loopback. They do not predict production throughput,
tail latency under sustained load, or TLS and durable write performance.
