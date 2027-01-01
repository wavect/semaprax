#!/usr/bin/env python3
"""Opt-in local reference-service concurrency measurement; emits one JSON document."""
import argparse
import hashlib
import json
import math
import os
import queue
import re
import selectors
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

# Exact HOST_CONFIG from reference_service_acceptance.rs, including its trailing LF.
CONFIG = '{"database":{"adapter":"snapshot","dsn_secret_ref":null,"migration_table":"semaprax_migrations"},"http":{"adapter":"native","listen_origin":"https://service.invalid","tls_profile":"modern"},"mode":"host","schema":"semaprax.service-config.v1","secrets":{"password_pepper_ref":"auth.pepper","session_signing_key_ref":"auth.session","webhook_signing_key_ref":"webhook.signing"},"telemetry":{"adapter":"semaprax-json-events","endpoint_origin":"https://telemetry.invalid:9"}}\n'
FIRST = b'GET /v1/health HTTP/1.1\r\nHost: 127.0.0.1\r\n'
LAST = b'Content-Length: 0\r\nConnection: close\r\n\r\n'


def digest(path):
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b''):
            h.update(chunk)
    return h.hexdigest()


def absolute(value):
    path = Path(value)
    if not path.is_absolute():
        raise argparse.ArgumentTypeError('must be an absolute path')
    return path.resolve(strict=True)


def percentile(values, fraction):
    return sorted(values)[math.ceil(len(values) * fraction) - 1]


def reap(child, timeout):
    deadline = time.monotonic() + timeout
    while True:
        pid, status, usage = os.wait4(child.pid, os.WNOHANG)
        if pid:
            child.returncode = os.waitstatus_to_exitcode(status)
            # Darwin reports bytes; Linux reports KiB.
            rss = usage.ru_maxrss if sys.platform == 'darwin' else usage.ru_maxrss * 1024
            return child.returncode, rss
        if time.monotonic() >= deadline:
            raise TimeoutError('server exit timeout')
        time.sleep(0.001)


def trial(server, project, scratch, workers, duration, gap):
    with tempfile.TemporaryDirectory(prefix='reference-service-', dir=scratch) as root:
        root = Path(root)
        for name in ('state', 'outbound', 'secrets', 'bundle'):
            (root / name).mkdir(mode=0o700)
        (root / 'config.json').write_text(CONFIG, encoding='utf-8')
        for name, value in (('auth.pepper', 1), ('auth.session', 2), ('webhook.signing', 3)):
            (root / 'secrets' / name).write_bytes(bytes([value]) * 32)
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0))
            port = sock.getsockname()[1]
        args = [str(server), 'serve', '--project', str(project), '--config', str(root / 'config.json'),
                '--state-dir', str(root / 'state'), '--outbound-dir', str(root / 'outbound'),
                '--secrets-dir', str(root / 'secrets'), '--bundle-dir', str(root / 'bundle'),
                '--port', str(port)]
        if workers is not None:
            args += ['--workers', str(workers), '--queue-capacity', '16',
                     '--request-timeout-ms', '5000', '--drain-timeout-ms', '1000']
        child = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                 stderr=subprocess.DEVNULL, bufsize=0)
        threads = []
        stop = threading.Event()
        results = queue.Queue()
        try:
            selector = selectors.DefaultSelector()
            selector.register(child.stdout, selectors.EVENT_READ)
            deadline = time.monotonic() + 30
            output = b''
            ready = None
            while time.monotonic() < deadline and ready is None:
                if not selector.select(max(0, deadline - time.monotonic())):
                    break
                chunk = os.read(child.stdout.fileno(), 4096)
                if not chunk:
                    break
                output += chunk
                for line in output.splitlines():
                    if line.startswith(b'ready '):
                        ready = line
                        break
                if len(output) > 65536:
                    raise RuntimeError('excessive startup output')
            selector.close()
            if ready is None:
                raise RuntimeError('server did not become ready')
            match = re.search(rb'(?:^| )state=([^ ]+)', ready)
            if not match:
                raise RuntimeError('ready line lacks state')
            expected = match.group(1).decode('ascii')

            def finish(conn):
                conn.sendall(LAST)
                response = bytearray()
                while True:
                    chunk = conn.recv(65536)
                    if not chunk:
                        break
                    response.extend(chunk)
                    if len(response) > 65536:
                        raise ValueError('oversized response')
                head, body = response.split(b'\r\n\r\n', 1)
                status = head.split(b'\r\n', 1)[0].split()[1]
                data = json.loads(body)
                if status != b'200' or data != {'state': expected, 'seq': 0}:
                    raise ValueError('incorrect response or state')

            def client(slow):
                while not stop.is_set():
                    started = time.monotonic()
                    try:
                        with socket.create_connection(('127.0.0.1', port), timeout=6) as conn:
                            conn.sendall(FIRST)
                            if slow:
                                time.sleep(gap)
                            finish(conn)
                        results.put((time.monotonic() - started, True, slow))
                    except (OSError, ValueError, KeyError, IndexError, TypeError):
                        results.put((time.monotonic() - started, False, slow))
                        return

            threads = [threading.Thread(target=client, args=(i == 0,)) for i in range(4)]
            start = time.monotonic()
            for thread in threads:
                thread.start()
            time.sleep(duration)
            stop.set()
            for thread in threads:
                thread.join(timeout=8)
            if any(thread.is_alive() for thread in threads):
                raise RuntimeError('client did not terminate')
            traffic_seconds = time.monotonic() - start
            if workers is None:
                # The original serial loop has no cooperative shutdown.
                child.send_signal(signal.SIGTERM)
                code, rss = reap(child, 8)
                drain = None
                expected_exit = -signal.SIGTERM
            else:
                # A separate in-flight probe avoids racing the last connect with
                # listener shutdown. Refuse the sample if it never got admitted.
                with socket.create_connection(('127.0.0.1', port), timeout=6) as peer:
                    peer.sendall(FIRST)
                    time.sleep(.03)
                    drain_start = time.monotonic()
                    child.send_signal(signal.SIGTERM)
                    time.sleep(.05)
                    finish(peer)
                code, rss = reap(child, 8)
                drain = time.monotonic() - drain_start
                expected_exit = 0
            entries = list(results.queue)
            latencies = [latency * 1000 for latency, ok, _ in entries if ok]
            fast = [latency * 1000 for latency, ok, slow in entries if ok and not slow]
            failures = len(entries) - len(latencies)
            if code != expected_exit or failures or not fast or len(fast) == len(latencies):
                raise RuntimeError('trial failed: exit=%s correct=%s incorrect=%s' % (code, len(latencies), failures))
            return {'workers': workers, 'mode': 'serial' if workers is None else 'bounded', 'correct_200': len(latencies), 'incorrect': failures,
                    'throughput_per_second': len(latencies) / traffic_seconds,
                    'traffic_seconds': traffic_seconds, 'fast_requests': len(fast),
                    'fast_p50_ms': percentile(fast, .50), 'fast_p95_ms': percentile(fast, .95),
                    'latency_ms_p50': percentile(latencies, .50), 'latency_ms_p95': percentile(latencies, .95),
                    'peak_rss_bytes': rss, 'drain_seconds': drain, 'exit_code': code}
        finally:
            stop.set()
            if child.returncode is None:
                try:
                    child.kill()
                except ProcessLookupError:
                    pass
                reap(child, 8)
            for thread in threads:
                thread.join(timeout=8)
            child.stdout.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--server', required=True, type=absolute)
    parser.add_argument('--project', required=True, type=absolute)
    parser.add_argument('--scratch', required=True, type=absolute)
    parser.add_argument('--repetitions', type=int, default=3)
    parser.add_argument('--seconds', type=float, default=1.0)
    parser.add_argument('--gap-ms', type=float, default=50.0)
    args = parser.parse_args()
    if not args.server.is_file() or not args.project.is_dir() or not args.scratch.is_dir():
        parser.error('server must be a file; project and scratch must be directories')
    if not 1 <= args.repetitions <= 100 or not 0.1 <= args.seconds <= 60 or not 1 <= args.gap_ms <= 500:
        parser.error('repetitions, seconds or gap outside supported bounds')
    inputs = ['semaprax.toml', 'src/app.spx', 'src/core.spx', 'src/tests.spx']
    report = {'schema': 'semaprax.reference-service-concurrency-benchmark.v1',
              'authority': 'none', 'platform': sys.platform, 'machine': os.uname().machine,
              'sha256': {'server': digest(args.server), 'benchmark': digest(Path(__file__)),
                         'project_files': {name: digest(args.project / name) for name in inputs},
                         'host_config': hashlib.sha256(CONFIG.encode()).hexdigest()},
              'parameters': {'repetitions': args.repetitions, 'seconds': args.seconds,
                             'clients': 4, 'slow_clients': 1, 'fragment_gap_ms': args.gap_ms, 'queue_capacity': 16,
                             'request_timeout_ms': 5000, 'drain_timeout_ms': 1000},
              'limits': ['Local loopback health requests from one delayed sender and three immediate senders.',
                         'Throughput includes time to finish the last traffic requests. Drain includes a separate 50 ms delayed probe.',
                         'Peak RSS is for the server process only. p50 and p95 use nearest rank.'], 'trials': []}
    for repetition in range(args.repetitions):
        for workers in ((None, 1, 4), (1, 4, None), (4, None, 1))[repetition % 3]:
            result = trial(args.server, args.project, args.scratch, workers, args.seconds, args.gap_ms / 1000)
            result['repetition'] = repetition + 1
            report['trials'].append(result)
    pins = report['sha256']
    if (digest(args.server) != pins['server'] or digest(Path(__file__)) != pins['benchmark']
            or any(digest(args.project / name) != pins['project_files'][name] for name in inputs)):
        raise RuntimeError('benchmark input changed')
    print(json.dumps(report, sort_keys=True, indent=2))


if __name__ == '__main__':
    try:
        main()
    except (OSError, RuntimeError, TimeoutError) as exc:
        # Avoid including host paths or secret material in output.
        print(json.dumps({'error': type(exc).__name__}), file=sys.stderr)
        sys.exit(1)
