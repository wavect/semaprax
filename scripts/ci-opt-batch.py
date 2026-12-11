#!/usr/bin/env python3
"""Run one committed focused OPT selection and production Clippy."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from functools import partial
from pathlib import Path
import re
import signal
import subprocess
import sys
import time

import cargo_test_image
import opt_batch_profiles
from opt_batch_profiles import SELECTIONS
from cargo_test_image import file_digest as sha

ROOT = Path(__file__).resolve().parents[1]

OUT = ROOT / 'diagnostic-opt-batch'
TARGET = ROOT / 'target/hosted-opt-batch'
PROFILE = {
    'CARGO_BUILD_JOBS': '1',
    'CARGO_INCREMENTAL': '0',
    **{f'CARGO_PROFILE_{kind}_{key}': value
       for kind in ('DEV', 'TEST')
       for key, value in {
           'DEBUG': '0', 'OPT_LEVEL': '0', 'CODEGEN_UNITS': '64',
           'DEBUG_ASSERTIONS': 'true', 'OVERFLOW_CHECKS': 'true',
           'INCREMENTAL': 'false', 'LTO': 'false',
       }.items()},
}
SUMMARY = re.compile(
    r'test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; '
    r'(\d+) measured; (\d+) filtered out'
)


def text(args: list[str]) -> str:
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def state(expected: str) -> dict[str, str]:
    head = text(['git', 'rev-parse', 'HEAD'])
    if head != expected:
        raise RuntimeError('checkout HEAD differs from the dispatched commit')
    subprocess.run(['git', 'diff', '--quiet', '--no-ext-diff', 'HEAD', '--'],
                   cwd=ROOT, check=True)
    tree = text(['git', 'rev-parse', 'HEAD^{tree}'])
    if text(['git', 'write-tree']) != tree:
        raise RuntimeError('index differs from the dispatched tree')
    return {'head': head, 'tree': tree}


def memory_sample(group: int, proc: Path = Path('/proc')) -> dict:
    # Observation only: no process RSS ceiling or available-memory stop policy.
    available = None
    for line in (proc / 'meminfo').read_text(encoding='ascii').splitlines():
        if line.startswith('MemAvailable:'):
            available = int(line.split()[1]) * 1024
    rss = 0
    members = []
    page = os.sysconf('SC_PAGE_SIZE')
    for entry in proc.iterdir():
        if not entry.name.isdecimal():
            continue
        try:
            raw = (entry / 'stat').read_bytes()
            # Linux process names are arbitrary bytes and may themselves contain ')'.
            fields = raw[raw.rfind(b')') + 2:].split()
            if int(fields[2]) == group:
                members.append(int(entry.name))
                rss += max(0, int(fields[21])) * page
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            continue
    return {'unix_ns': time.time_ns(), 'mem_available_bytes': available,
            'command_group_rss_bytes': rss, 'member_pids': sorted(members)}


def settle(process: subprocess.Popen) -> None:
    try:
        os.killpg(process.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        pass
    finally:
        # Reap the direct child and stop any descendant that ignored SIGTERM,
        # including when the direct child exited before its own descendants.
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        process.wait()


def binary_snapshot(binary: Path, root: Path, target: Path) -> dict:
    snapshot = cargo_test_image.binary_snapshot(binary, root, target)
    # Keep the original hosted batch receipt fields.
    del snapshot['mtime_ns']
    return snapshot


def verify_binary(snapshot: dict, root: Path, target: Path) -> None:
    if binary_snapshot(root / snapshot['path'], root, target) != snapshot:
        raise RuntimeError('test executable drift')


def build_images(log: Path, command: dict, images: tuple[str, ...],
                 root: Path, target: Path) -> dict:
    """A failed Cargo invocation grants no artifact, even if an old file exists."""
    artifacts: dict[str, list[Path]] = {image: [] for image in images}
    finished = []
    production_errors = []
    for message in cargo_test_image.build_messages(log):
        if message.get('reason') == 'build-finished':
            finished.append(message.get('success'))
        # A lib-test error may be cfg(test)-only. An integration/bin-only
        # invocation, however, compiles this exact library as a dependency.
        diagnostic = message.get('message')
        if ('lib' not in images and command.get('exit_code') not in (None, 0)
                and not command.get('timed_out') and message.get('reason') == 'compiler-message'
                and cargo_test_image.matches_target(message, root, 'semaprax', 'lib', 'src/lib.rs')
                and isinstance(diagnostic, dict) and diagnostic.get('level') == 'error'):
            production_errors.append(diagnostic)
        executable = cargo_test_image.test_executable(message)
        if executable is None:
            continue
        for image in images:
            name, kind, source = ('semaprax', 'lib', 'src/lib.rs') if image == 'lib' else (
                ('semaprax', 'bin', 'src/main.rs') if image == 'cli' else
                (image, 'test', f'tests/{image}.rs'))
            if cargo_test_image.matches_target(message, root, name, kind, source):
                artifacts[image].append(executable)
    successful = (command.get('exit_code') == 0 and not command.get('timed_out')
                  and cargo_test_image.successful_build(finished))
    results = {}
    for image in images:
        item = {'status': 'unavailable', 'build': command['label'],
                'build_log': command['log'], 'build_log_sha256': command['log_sha256'],
                'build_exit_code': command.get('exit_code'),
                'build_timed_out': command.get('timed_out', False),
                'build_finished_events': finished,
                'emitted_candidates': [str(path) for path in artifacts[image]]}
        if not successful:
            item['error'] = 'Cargo failed, timed out, or lacked one successful build-finished event'
            if production_errors:
                item['production_dependency_failure'] = {
                    'build': command['label'], 'log': command['log'],
                    'log_sha256': command['log_sha256'],
                    'diagnostics': production_errors,
                }
        elif len(artifacts[image]) != 1:
            item['error'] = 'Cargo did not emit exactly one matching owning artifact'
        else:
            try:
                item.update(status='available', binary=binary_snapshot(artifacts[image][0], root, target))
            except (OSError, RuntimeError, ValueError) as error:
                item['error'] = str(error)
        results[image] = item
    return results


def collect_images(images: tuple[str, ...], historical: bool, build_once) -> tuple[dict, list]:
    # The historical successful command stays byte-for-byte the same. Only a
    # failed combined invocation adds serial owning-image recovery attempts;
    # the failed attempt remains an overall failure even if recovery succeeds.
    groups = [images] if historical else [(image,) for image in images]
    results = {}
    attempts = []
    blocked = None
    while groups:
        group = groups.pop(0)
        if blocked is None:
            result = build_once(group)
        else:
            result = {image: {
                'status': 'unavailable', 'build': None, 'attempted': False,
                'error': 'not built: exact current production dependency already failed',
                'production_dependency_failure': blocked,
            } for image in group}
        attempts.append({'images': list(group), 'attempted': blocked is None,
                         'outcomes': result})
        results.update(result)
        if blocked is None:
            blocked = next((item['production_dependency_failure'] for item in result.values()
                            if item.get('production_dependency_failure')), None)
        if historical and len(group) > 1 and any(
                item['status'] != 'available' for item in result.values()):
            groups.extend((image,) for image in group)
    return results, attempts


def unavailable_filter(row: dict, index: int, image: dict) -> dict:
    return {**row, 'index': index, 'status': 'not-executed', 'attempted': False,
            'executed': False, 'completed': False, 'discovered_count': None,
            'observed_test_count': None, 'summaries': [],
            'error': 'owning image unavailable; counts unknown; filter not executed',
            'image_error': image.get('error'), 'image_build': image.get('build')}


def qualification_passed(receipt: dict, filters: int, tests: int) -> bool:
    return (all(image['status'] == 'available' for image in receipt['images'].values())
            and all(item['status'] == 'available'
                    for attempt in receipt['build_attempts'] for item in attempt['outcomes'].values())
            and len(receipt['tests']) == filters
            and all(row['status'] == 'passed' and row.get('completed') for row in receipt['tests'])
            and sum(row.get('passed', 0) for row in receipt['tests']) == tests
            and receipt['clippy']['passed'])


def run_command(label: str, args: list[str], timeout: int, *, env: dict, commands: list,
                allow_failure: bool = False, sample_memory: bool = False) -> tuple[Path, dict]:
    log = OUT / f'{label}.log'
    item = {'label': label, 'argv': args, 'log': log.name}
    commands.append(item)
    started = time.monotonic()
    pressure_path = OUT / f'{label}.memory.jsonl'
    pressure = pressure_path.open('w') if sample_memory else None
    samples = 0
    lowest_available = None
    highest_rss = None
    process = None
    try:
        print(f'Starting {label}', flush=True)
        with log.open('wb') as stream:
            process = subprocess.Popen(args, cwd=ROOT, env=env, stdout=stream,
                                       stderr=subprocess.STDOUT, start_new_session=True)
            while True:
                if pressure is not None:
                    try:
                        sample = memory_sample(process.pid)
                        sample['elapsed_seconds'] = time.monotonic() - started
                        available = sample['mem_available_bytes']
                        if available is not None:
                            lowest_available = available if lowest_available is None else min(lowest_available, available)
                        rss = sample['command_group_rss_bytes']
                        highest_rss = rss if highest_rss is None else max(highest_rss, rss)
                        samples += 1
                    except (OSError, ValueError, IndexError) as error:
                        sample = {'unix_ns': time.time_ns(), 'sampling_error': str(error)}
                    pressure.write(json.dumps(sample) + '\n')
                    pressure.flush()
                remaining = timeout - (time.monotonic() - started)
                if remaining <= 0:
                    item['timed_out'] = True
                    settle(process)
                    code = process.returncode
                    break
                try:
                    code = process.wait(timeout=min(1.0, remaining))
                    break
                except subprocess.TimeoutExpired:
                    continue
        item['exit_code'] = code
        if (code or item.get('timed_out')) and not allow_failure:
            raise RuntimeError(f'{label} exited {code}; timeout={item.get("timed_out", False)}; see {log.name}')
    except OSError as error:
        item['exit_code'] = None
        item['spawn_error' if process is None else 'command_error'] = f'{type(error).__name__}: {error}'
        if not allow_failure:
            raise
    finally:
        if process is not None and process.returncode is None:
            settle(process)
        item['wall_seconds'] = time.monotonic() - started
        item['log_sha256'] = sha(log)
        if pressure is not None:
            pressure.close()
            item['memory'] = {
                'log': pressure_path.name, 'sha256': sha(pressure_path), 'samples': samples,
                'min_sampled_mem_available_bytes': lowest_available,
                'max_sampled_command_group_rss_bytes': highest_rss,
                'target_interval_seconds': 1.0,
                'scope': 'system MemAvailable and summed member RSS (shared pages may repeat); not compiler phase or agent token usage',
                'rss_cap_applied': False,
            }
    return log, item


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--selection', choices=tuple(SELECTIONS), default='historical')
    options = parser.parse_args()
    specification = SELECTIONS[options.selection]
    filename, expected_filters, expected_tests, image_names = specification
    selection = ROOT / 'scripts' / filename
    # Only the five new census controls need this diagnostic feature.
    features = ('unstable-workflow-profiling',) if options.selection == 'observed-census' else ()
    feature_args = ['--features', ','.join(features)] if features else []
    OUT.mkdir(exist_ok=False)
    receipt: dict = {
        'schema': 'semaprax.hosted-opt-batch.v1', 'status': 'running',
        'repository': os.environ.get('GITHUB_REPOSITORY'),
        'run_id': os.environ.get('GITHUB_RUN_ID'),
        'run_attempt': os.environ.get('GITHUB_RUN_ATTEMPT'),
        'qualification': 'focused OPT batch only; not the full quality profile',
        'commands': [], 'tests': [], 'binaries': {}, 'images': {}, 'build_attempts': [],
    }
    env = os.environ.copy()
    env.update(PROFILE)
    env['CARGO_TARGET_DIR'] = str(TARGET)
    tmp = TARGET / 'opt-batch-tmp'
    tmp.mkdir(parents=True)
    env['TMPDIR'] = str(tmp)

    run = partial(run_command, env=env, commands=receipt['commands'])

    try:
        for name in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS'):
            if env.get(name):
                raise RuntimeError(f'unexpected compiler flags: {name}')
        expected = os.environ['GITHUB_SHA']
        receipt.update(state(expected))
        receipt['profile_environment'] = {**PROFILE, 'CARGO_TARGET_DIR': str(TARGET)}
        receipt['runner_sha256'] = sha(Path(__file__))
        receipt['cargo_test_image_sha256'] = sha(Path(cargo_test_image.__file__))
        receipt['selection'] = {'profile': options.selection, 'path': str(selection.relative_to(ROOT)),
                                'expected_filters': expected_filters, 'expected_tests': expected_tests}
        receipt['opt_batch_profiles_sha256'] = sha(Path(opt_batch_profiles.__file__))
        selection_bytes = selection.read_bytes()
        receipt['selection_sha256'] = hashlib.sha256(selection_bytes).hexdigest()
        receipt['features'] = list(features)
        receipt['rustc'] = text(['rustc', '-vV'])
        receipt['cargo'] = text(['cargo', '--version'])
        if options.selection in ('private-partition', 'fused-source'):
            receipt['node'] = text(['node', '--version'])
            if receipt['node'] != 'v24.15.0':
                raise RuntimeError('the selected Wasm checks require Node v24.15.0')
        receipt['native_tools'] = {name: env[name] for name in ('CLANG', 'SEMAPRAX_ARCHIVER')}
        receipt['history_inputs'] = 'Selected historical-body owners read committed fixtures, not historical Git objects; shallow checkout retained.'
        if not receipt['rustc'].startswith('rustc 1.97.1 '):
            raise RuntimeError('the owning toolchain must remain Rust 1.97.1')
        rows = opt_batch_profiles.selection_rows(
            json.loads(selection_bytes), options.selection, specification)
        run('fetch', ['cargo', 'fetch', '--locked'], 900)
        def build_once(group: tuple[str, ...]) -> dict:
            state(expected)
            image_args = []
            for image in group:
                image_args.extend(['--lib'] if image == 'lib' else ['--bin', 'semaprax'] if image == 'cli' else ['--test', image])
            label = 'build' if len(group) > 1 else f'build-{group[0]}'
            # Rendered diagnostics suppress Cargo's compiler-message JSON.
            # Keep the historical argv, but retain structured diagnostics for
            # the new independent-image dependency-failure witness.
            message_format = ('json-render-diagnostics'
                              if options.selection == 'historical' else 'json')
            try:
                build, command = run(label, [
                    'cargo', 'test', '--locked', '--offline', '-p', 'semaprax',
                    *feature_args, *image_args, '--no-run', '--jobs', '1',
                    f'--message-format={message_format}',
                ], 7200, allow_failure=True, sample_memory=True)
                result = build_images(build, command, group, ROOT, TARGET)
            except Exception as error:
                result = {image: {'status': 'unavailable', 'build': label,
                                  'build_log': f'{label}.log',
                                  'error': f'{type(error).__name__}: {error}'} for image in group}
            # Source drift is a global authority failure, never an independent
            # image failure that permits more compiler or test execution.
            state(expected)
            return result

        images, attempts = collect_images(image_names, options.selection == 'historical', build_once)
        receipt['images'] = images
        receipt['build_attempts'] = attempts
        binaries = {}
        for kind, image in images.items():
            if image['status'] == 'available':
                snapshot = image['binary']
                receipt['binaries'][kind] = snapshot
                binaries[kind] = ROOT / snapshot['path']

        def unchanged_binary(kind: str) -> bool:
            try:
                verify_binary(receipt['binaries'][kind], ROOT, TARGET)
                return True
            except (OSError, RuntimeError, ValueError) as error:
                images[kind].update(status='unavailable', error=f'executable identity failure: {error}')
                binaries.pop(kind, None)
                # Keep exact logs, but never retain a positive qualification
                # verdict or authoritative counts for a tampered executable.
                for record in receipt['tests']:
                    if record['binary'] == kind:
                        record.update(status='binary-identity-failed', completed=False,
                                      error=images[kind]['error'])
                        record['unverified_summaries'] = record.pop('summaries', [])
                        for key in ('result', 'passed', 'failed', 'ignored', 'measured', 'filtered_out'):
                            record.pop(key, None)
                return False

        for index, row in enumerate(rows):
            state(expected)
            kind = row['binary']
            if kind not in binaries or not unchanged_binary(kind):
                receipt['tests'].append(unavailable_filter(row, index, images[kind]))
                continue
            binary = binaries[kind]
            record = {**row, 'index': index, 'status': 'discovery-pending',
                      'attempted': True, 'executed': False,
                      'binary_sha256': receipt['binaries'][kind]['sha256']}
            receipt['tests'].append(record)
            prefix = [str(binary), row['filter']]
            if row['exact']:
                prefix.append('--exact')
            listed, discovery = run(f'{index:02d}-list', prefix + ['--list', '--format', 'terse'],
                                    120, allow_failure=True)
            state(expected)
            if not unchanged_binary(kind):
                record.update(discovery=discovery, discovery_log=listed.name)
                continue
            names = [line.removesuffix(': test').strip()
                     for line in listed.read_text(errors='replace').splitlines() if line.endswith(': test')]
            record.update(listed_tests=names, discovered_count=len(names), discovery=discovery)
            if (discovery.get('exit_code') != 0 or discovery.get('timed_out')
                    or len(names) != row['expected_tests'] or not names):
                record['status'] = 'discovery-failed'
                record['error'] = 'failed discovery or exact nonzero count mismatch; filter not executed'
                record['completed'] = True
                continue
            record.update(status='failed', executed=True)
            log, command = run(f'{index:02d}-test', prefix + ['--nocapture', '--test-threads=1'],
                               900, allow_failure=True)
            state(expected)
            record.update(log=log.name, exit_code=command['exit_code'],
                          timed_out=command.get('timed_out', False))
            if not unchanged_binary(kind):
                continue
            summaries = []
            with log.open(errors='replace') as stream:
                for line in stream:
                    match = SUMMARY.search(line)
                    if match:
                        summaries.append({'result': match[1], **dict(zip(
                            ('passed', 'failed', 'ignored', 'measured', 'filtered_out'),
                            map(int, match.groups()[1:])))})
            record['summaries'] = summaries
            if len(summaries) == 1:
                summary = summaries[0]
                record.update(summary)
                if (command['exit_code'] == 0 and not command.get('timed_out')
                        and summary['result'] == 'ok'
                        and (summary['passed'], summary['failed'], summary['ignored'], summary['measured'])
                        == (row['expected_tests'], 0, 0, 0)):
                    record['status'] = 'passed'
            if record['status'] != 'passed':
                record['error'] = 'nonzero exit, timeout, missing/ambiguous summary, or nonpassing exact count'
            record['completed'] = True
        receipt['completed_filters'] = len(receipt['tests'])
        receipt['passed_filters'] = sum(row['status'] == 'passed' for row in receipt['tests'])
        receipt['failed_filters'] = sum(row['status'] != 'passed' for row in receipt['tests'])
        # Observed partial test counts are retained even when a filter fails.
        # A missing/ambiguous summary is unknown, never invented zero passes.
        receipt['observed_passed_tests'] = sum(row.get('passed', 0) for row in receipt['tests'])
        receipt['observed_failed_tests'] = sum(row.get('failed', 0) for row in receipt['tests'])
        receipt['filters_without_unique_summary'] = [row['index'] for row in receipt['tests']
                                                     if len(row.get('summaries', [])) != 1]
        state(expected)
        for kind in tuple(binaries):
            unchanged_binary(kind)
        _, clippy = run('clippy-production', [
            'cargo', 'clippy', '--locked', '--offline', '-p', 'semaprax',
            *feature_args, '--lib', '--bin', 'semaprax', '--jobs', '1', '--', '-D', 'warnings',
        ], 7200, allow_failure=True, sample_memory=True)
        receipt['clippy'] = {'scope': 'production lib + semaprax binary; warnings denied',
                            'passed': clippy['exit_code'] == 0 and not clippy.get('timed_out')}
        receipt['final_checkout'] = state(expected)
        for kind in tuple(binaries):
            unchanged_binary(kind)
        if not qualification_passed(receipt, expected_filters, expected_tests):
            receipt['status'] = 'failed'
            receipt['error'] = 'one or more image builds, binary identities, focused filters or production Clippy failed; see all collected outcomes'
            return 1
        receipt['passed_tests'] = expected_tests
        receipt['status'] = 'passed'
        return 0
    except Exception as error:
        receipt.update(status='failed', execution_aborted=True, error=f'{type(error).__name__}: {error}')
        print(receipt['error'], file=sys.stderr)
        return 1
    finally:
        receipt['attempted_filters'] = sum(row.get('attempted', False) for row in receipt['tests'])
        receipt['completed_filters'] = sum(row.get('completed', False) for row in receipt['tests'])
        receipt['passed_filters'] = sum(row['status'] == 'passed' for row in receipt['tests'])
        receipt['failed_filters'] = sum(row['status'] != 'passed' for row in receipt['tests'])
        receipt['observed_passed_tests'] = sum(row.get('passed', 0) for row in receipt['tests'])
        receipt['observed_failed_tests'] = sum(row.get('failed', 0) for row in receipt['tests'])
        receipt['filters_without_unique_summary'] = [row['index'] for row in receipt['tests']
                                                     if len(row.get('summaries', [])) != 1]
        receipt['unavailable_images'] = [kind for kind, image in receipt['images'].items() if image['status'] != 'available']
        receipt['not_executed_filters'] = [row['index'] for row in receipt['tests'] if not row.get('executed', False)]
        receipt['summary_counts_complete'] = (receipt['completed_filters'] == expected_filters and not receipt['filters_without_unique_summary'])
        (OUT / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
        print(f'OPT batch status: {receipt["status"]}; receipts/logs: {OUT.name}', flush=True)


if __name__ == '__main__':
    raise SystemExit(main())
