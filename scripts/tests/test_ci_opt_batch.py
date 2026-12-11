"""Partial-image failures collect evidence without authorizing stale binaries.

The orchestration checks use synthetic Cargo and libtest peers. The cleanup
check starts a disposable process in its own group.
"""
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
with patch.object(sys, 'path', [str(ROOT / 'scripts'), *sys.path]):
    RUNNER = runpy.run_path(str(ROOT / 'scripts/ci-opt-batch.py'))
GLOBALS = RUNNER['main'].__globals__


class FocusedBatch(unittest.TestCase):
    def test_memory_sample_reads_numeric_fields_after_arbitrary_process_name_bytes(self):
        with tempfile.TemporaryDirectory() as directory:
            proc = Path(directory)
            (proc / 'meminfo').write_text('MemAvailable: 7 kB\n')
            for pid, group, pages in [(21, 21, 5), (22, 21, 3), (23, 23, 10)]:
                entry = proc / str(pid)
                entry.mkdir()
                stat = [b'S', b'1', str(group).encode(), *([b'0'] * 18), str(pages).encode()]
                (entry / 'stat').write_bytes(str(pid).encode() + b' (work)\xff\n) ' + b' '.join(stat))
            (proc / '24').mkdir()  # A process disappeared before its stat could be read.
            with patch.object(os, 'sysconf', return_value=4096, create=True):
                sample = RUNNER['memory_sample'](21, proc)
            self.assertEqual(sample['member_pids'], [21, 22])
            self.assertEqual(sample['command_group_rss_bytes'], 8 * 4096)
            self.assertEqual(sample['mem_available_bytes'], 7 * 1024)

    @unittest.skipUnless(hasattr(os, 'killpg'), 'command groups require POSIX')
    def test_recording_failure_reaps_the_started_command(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            children = []
            popen = subprocess.Popen

            def start(*args, **kwargs):
                children.append(popen(*args, **kwargs))
                return children[-1]

            def interrupt(_pid):
                raise KeyboardInterrupt

            commands = []
            try:
                with patch.dict(GLOBALS, {'ROOT': root, 'OUT': root, 'memory_sample': interrupt}), \
                        patch.object(subprocess, 'Popen', side_effect=start), \
                        self.assertRaises(KeyboardInterrupt):
                    RUNNER['run_command']('cleanup', [sys.executable, '-c', 'import time; time.sleep(60)'],
                                          90, env=os.environ.copy(), commands=commands, sample_memory=True)
                self.assertIsNotNone(children[0].returncode)
                self.assertEqual(commands[0]['memory']['samples'], 0)
            finally:
                for child in children:
                    if child.poll() is None:
                        child.kill()
                        child.wait()

    def test_committed_profiles_match_their_actual_filter_and_image_inventories(self):
        for profile, spec in RUNNER['SELECTIONS'].items():
            with self.subTest(profile=profile):
                document = json.loads((ROOT / 'scripts' / spec[0]).read_bytes())
                self.assertEqual(RUNNER['opt_batch_profiles'].selection_rows(document, profile, spec),
                                 document['commands'])
                document['expected_tests'] += 1
                with self.assertRaisesRegex(RuntimeError, 'filter/test/image profile'):
                    RUNNER['opt_batch_profiles'].selection_rows(document, profile, spec)

    def artifact(self, root, target, image):
        name, kind, source = ('semaprax', ['lib'], 'src/lib.rs') if image == 'lib' else (
            'owned_data', ['test'], 'tests/owned_data.rs')
        binary = target / 'debug/deps' / f'{image}-owning-image'
        binary.parent.mkdir(parents=True, exist_ok=True)
        binary.write_bytes(b'current immutable owning executable')
        binary.chmod(0o755)
        return binary, {
            'reason': 'compiler-artifact', 'manifest_path': str(root / 'Cargo.toml'),
            'target': {'name': name, 'kind': kind, 'src_path': str(root / source)},
            'profile': {'test': True}, 'executable': str(binary),
        }

    def build_record(self, root, target, messages, exit_code=0, timed_out=False, images=('lib',)):
        log = root / 'build.log'
        log.write_text(''.join(json.dumps(message) + '\n' for message in messages))
        command = {'label': 'build-lib', 'log': log.name,
                   'log_sha256': RUNNER['sha'](log), 'exit_code': exit_code,
                   'timed_out': timed_out}
        return RUNNER['build_images'](log, command, images, root, target)[images[0]]

    def test_only_exact_failed_production_dependency_blocks_other_images(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory); target = root / 'target/private'
            diagnostic = {
                'reason': 'compiler-message', 'manifest_path': str(root / 'Cargo.toml'),
                'target': {'name': 'semaprax', 'kind': ['lib'],
                           'src_path': str(root / 'src/lib.rs')},
                'message': {'level': 'error', 'message': 'unresolved production import'},
            }
            def record(message, images=('owned_data',), code=101, timeout=False):
                return self.build_record(root, target, [message, {
                    'reason': 'build-finished', 'success': False}], code, timeout, images)
            actual = record(diagnostic)
            self.assertEqual(actual['status'], 'unavailable')
            witness = actual['production_dependency_failure']
            self.assertEqual(witness['diagnostics'], [diagnostic['message']])
            self.assertEqual(witness['log_sha256'], RUNNER['sha'](root / 'build.log'))
            for images, code, timeout in [(('lib',), 101, False),
                                         (('lib', 'owned_data'), 101, False),
                                         (('owned_data',), 0, False),
                                         (('owned_data',), 101, True)]:
                self.assertNotIn('production_dependency_failure',
                                 record(diagnostic, images, code, timeout))
            for replacement in [
                {'manifest_path': str(root / 'other/Cargo.toml')},
                {'target': {'name': 'owned_data', 'kind': ['test'],
                            'src_path': str(root / 'tests/owned_data.rs')}},
                {'message': {'level': 'warning', 'message': 'a warning'}},
            ]:
                self.assertNotIn('production_dependency_failure',
                                 record({**diagnostic, **replacement}))

    def test_failed_dependency_skips_redundant_builds_without_claiming_execution(self):
        calls = []
        witness = {'build': 'build-owned_data', 'log': 'build-owned_data.log',
                   'log_sha256': 'a' * 64, 'diagnostics': [{'level': 'error'}]}
        def build(group):
            calls.append(group)
            if group == ('lib',):
                return {'lib': {'status': 'available'}}
            self.assertEqual(group, ('owned_data',))
            return {'owned_data': {'status': 'unavailable',
                                   'production_dependency_failure': witness}}
        images, attempts = RUNNER['collect_images'](
            ('lib', 'owned_data', 'cli', 'project'), False, build)
        self.assertEqual(calls, [('lib',), ('owned_data',)])
        self.assertEqual([item['attempted'] for item in attempts], [True, True, False, False])
        for name in ('cli', 'project'):
            self.assertEqual(images[name]['status'], 'unavailable')
            self.assertFalse(images[name]['attempted'])
            self.assertIsNone(images[name]['build'])
            self.assertEqual(images[name]['production_dependency_failure'], witness)
            row = RUNNER['unavailable_filter']({'binary': name}, 0, images[name])
            self.assertFalse(row['executed'])
            self.assertIsNone(row['observed_test_count'])

    def test_failed_build_cannot_adopt_even_an_emitted_existing_binary(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory); target = root / 'target/private'
            _, message = self.artifact(root, target, 'lib')
            for code, finished, timed_out in [(101, False, False), (101, True, False), (0, True, True)]:
                record = self.build_record(root, target, [message, {
                    'reason': 'build-finished', 'success': finished}], code, timed_out)
                self.assertEqual(record['status'], 'unavailable')
                self.assertNotIn('binary', record)
                self.assertEqual(record['build_exit_code'], code)
                self.assertTrue(record['build_log_sha256'])

    def test_success_needs_one_exact_selected_current_manifest_and_source(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory); target = root / 'target/private'
            _, message = self.artifact(root, target, 'lib')
            finished = {'reason': 'build-finished', 'success': True}
            self.assertEqual(self.build_record(root, target, [message, finished])['status'], 'available')
            for other in (1, 1.0, "true", "false", None):
                with self.subTest(non_boolean=other):
                    wrong_test = {**message, 'profile': {'test': other}}
                    wrong_finish = {**finished, 'success': other}
                    self.assertEqual(self.build_record(root, target, [wrong_test, finished])['status'], 'unavailable')
                    self.assertEqual(self.build_record(root, target, [message, wrong_finish])['status'], 'unavailable')
            for messages in ([finished], [message, message, finished], [message],
                             [message, finished, finished]):
                self.assertEqual(self.build_record(root, target, messages)['status'], 'unavailable')
            for field, value in [('manifest_path', str(root / 'foreign/Cargo.toml')),
                                 ('target', {**message['target'], 'src_path': str(root / 'foreign.rs')})]:
                wrong = {**message, field: value}
                self.assertEqual(self.build_record(root, target, [wrong, finished])['status'], 'unavailable')

    def test_binary_drift_symlink_and_foreign_target_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory); target = root / 'target/private'
            binary, _ = self.artifact(root, target, 'lib')
            snapshot = RUNNER['binary_snapshot'](binary, root, target)
            binary.write_bytes(b'tampered executable')
            with self.assertRaises(RuntimeError):
                RUNNER['verify_binary'](snapshot, root, target)
            binary.unlink(); binary.symlink_to(root / 'outside')
            with self.assertRaises(RuntimeError):
                RUNNER['binary_snapshot'](binary, root, target)
            outside = root / 'old-executable'; outside.write_bytes(b'old'); outside.chmod(0o755)
            with self.assertRaises(RuntimeError):
                RUNNER['binary_snapshot'](outside, root, target)

    def test_target_triple_image_uses_its_own_cargo_directory(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target = root / 'target/private'
            host = 'x86_64-unknown-linux-gnu'
            binary, _ = self.artifact(root, target / host, 'lib')
            snapshot = RUNNER['cargo_test_image'].binary_snapshot(binary, root, target, host)
            self.assertEqual(snapshot['path'], str(binary.relative_to(root)))
            self.assertEqual(snapshot['mtime_ns'], binary.stat().st_mtime_ns)
            self.assertEqual(snapshot['sha256'], RUNNER['sha'](binary))
            with self.assertRaises(RuntimeError):
                RUNNER['binary_snapshot'](binary, root, target)

    def test_historical_happy_command_group_is_preserved_and_failure_stays_failure(self):
        calls = []
        def successful(group):
            calls.append(group)
            return {image: {'status': 'available'} for image in group}
        images, attempts = RUNNER['collect_images'](('lib', 'hir_module_boundaries'), True, successful)
        self.assertEqual(calls, [('lib', 'hir_module_boundaries')])
        self.assertEqual(len(attempts), 1)
        calls.clear()
        def failing(group):
            calls.append(group)
            return {image: {'status': 'unavailable' if len(group) > 1 else 'available'} for image in group}
        images, attempts = RUNNER['collect_images'](('lib', 'hir_module_boundaries'), True, failing)
        self.assertEqual(calls, [('lib', 'hir_module_boundaries'), ('lib',), ('hir_module_boundaries',)])
        receipt = {'images': images, 'build_attempts': attempts,
                   'tests': [{'status': 'passed', 'completed': True, 'passed': 1}],
                   'clippy': {'passed': True}}
        self.assertFalse(RUNNER['qualification_passed'](receipt, 1, 1))

    def orchestration(self, *, failed_image=None, tamper_after_list=False, clippy_code=0,
                      test_output=None, lib_list_output=None):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory); target = root / 'target/private'; out = root / 'diagnostics'
            (root / 'scripts').mkdir()
            rows = [{'owner': image, 'binary': image, 'filter': f'{image}_case',
                     'exact': True, 'expected_tests': 1} for image in ('lib', 'owned_data')]
            (root / 'scripts/selection.json').write_text(json.dumps({
                'schema': 'semaprax.hosted-opt-batch-selection.v1',
                'filters': 2, 'expected_tests': 2, 'commands': rows}))
            calls = []
            test = self
            class Process:
                def __init__(self, args, *, cwd, env, stdout, **kwargs):
                    calls.append(args)
                    self.pid = 123456789
                    self.returncode = 0
                    output = ''
                    if args[:2] == ['cargo', 'test']:
                        test.assertIn('--message-format=json', args)
                        test.assertNotIn('--message-format=json-render-diagnostics', args)
                        image = 'lib' if '--lib' in args else 'owned_data'
                        _, artifact = test.artifact(root, target, image)
                        self.returncode = 101 if image == failed_image else 0
                        # Even failure deliberately emits a plausible old image;
                        # build-finished/exit still prohibit adopting it.
                        output = json.dumps(artifact) + '\n' + json.dumps({
                            'reason': 'build-finished', 'success': self.returncode == 0}) + '\n'
                    elif args[:2] == ['cargo', 'clippy']:
                        self.returncode = clippy_code
                    elif args[0] != 'cargo':
                        if '--list' in args:
                            if args[1] == 'lib_case' and lib_list_output is not None:
                                stdout.write(lib_list_output)
                                return
                            output = args[1] + ': test\n'
                            if tamper_after_list and args[1] == 'lib_case':
                                Path(args[0]).write_bytes(b'tampered after discovery')
                        else:
                            output = test_output if test_output is not None else (
                                'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n'
                            )
                    stdout.write(output.encode())
                def wait(self, timeout=None):
                    return self.returncode
            def metadata(args):
                return 'rustc 1.97.1 synthetic' if args[0] == 'rustc' else 'cargo synthetic'
            replacements = {'ROOT': root, 'OUT': out, 'TARGET': target,
                            'SELECTIONS': {'next': ('selection.json', 2, 2, ('lib', 'owned_data'))},
                            'state': lambda expected: {'head': expected, 'tree': 'fixed-tree'},
                            'text': metadata,
                            'memory_sample': lambda group: {'mem_available_bytes': 100,
                                                           'command_group_rss_bytes': 0}}
            with patch.dict(GLOBALS, replacements), patch.dict(os.environ, {
                    'GITHUB_SHA': 'a' * 40, 'CLANG': 'clang', 'SEMAPRAX_ARCHIVER': 'ar'}, clear=True), \
                    patch('sys.argv', ['ci-opt-batch.py', '--selection', 'next']), \
                    patch.object(RUNNER['subprocess'], 'Popen', Process):
                code = RUNNER['main']()
            return code, json.loads((out / 'receipt.json').read_text()), calls

    def test_partial_compile_failure_still_runs_other_owner_and_production_clippy(self):
        code, receipt, calls = self.orchestration(failed_image='lib')
        self.assertEqual(code, 1)
        self.assertEqual(receipt['status'], 'failed')
        self.assertTrue(receipt['clippy']['passed'])
        self.assertEqual(receipt['unavailable_images'], ['lib'])
        missing = receipt['tests'][0]
        self.assertEqual(missing['status'], 'not-executed')
        self.assertFalse(missing['attempted'] or missing['executed'] or missing['completed'])
        self.assertIsNone(missing['discovered_count'])
        self.assertIsNone(missing['observed_test_count'])
        self.assertNotIn('passed', missing)
        self.assertEqual(receipt['tests'][1]['status'], 'passed')
        self.assertFalse(receipt['summary_counts_complete'])
        self.assertFalse(any('lib_case' in command for command in calls))
        self.assertEqual([command[1] for command in calls if command[0] == 'cargo'],
                         ['fetch', 'test', 'test', 'clippy'])
        for command in calls:
            if command[:2] in (['cargo', 'test'], ['cargo', 'clippy']):
                self.assertEqual(command[command.index('--jobs') + 1], '1')

    def test_terse_discovery_checks_exact_names_and_keeps_substring_filters(self):
        names = RUNNER['terse_test_names']
        listing = 'owning::before_needle_after: test\nowning::needle_é: test\n'.encode()
        self.assertEqual(names(listing, 'needle', False),
                         ['owning::before_needle_after', 'owning::needle_é'])
        self.assertEqual(names('owning::needle_é: test\n'.encode(), 'owning::needle_é', True),
                         ['owning::needle_é'])
        self.assertEqual(names(b'', 'missing', False), [])
        with self.assertRaisesRegex(ValueError, 'does not match selector'):
            names(listing, 'needle', True)
        with self.assertRaisesRegex(ValueError, 'duplicate test'):
            names(listing + listing, 'needle', False)

    def test_invalid_discovery_does_not_execute_the_filter(self):
        for output, error in (
            (b'sibling::lib_case: test\n', 'does not match selector'),
            (b'warning\nlib_case: test\n', 'malformed'),
            ('warning\u2028lib_case: test\n'.encode(), 'malformed'),
            (b'warning\rlib_case: test\n', 'malformed'),
            (b'lib_case: test', 'incomplete'),
            (b'\xff: test\n', 'invalid start byte'),
        ):
            with self.subTest(output=output):
                code, receipt, calls = self.orchestration(lib_list_output=output)
                self.assertEqual(code, 1)
                row = receipt['tests'][0]
                self.assertEqual(row['status'], 'discovery-failed')
                self.assertFalse(row['executed'])
                self.assertIsNone(row['discovered_count'])
                self.assertIn(error, row['discovery_error'])
                self.assertFalse(any('lib_case' in command and '--nocapture' in command
                                     for command in calls))
                self.assertEqual(receipt['tests'][1]['status'], 'passed')

    def test_discovery_time_tamper_quarantines_owner_but_collects_other_outcomes(self):
        code, receipt, calls = self.orchestration(tamper_after_list=True)
        self.assertEqual(code, 1)
        self.assertEqual(receipt['tests'][0]['status'], 'binary-identity-failed')
        self.assertFalse(receipt['tests'][0]['executed'])
        self.assertEqual(receipt['tests'][1]['status'], 'passed')
        self.assertTrue(receipt['clippy']['passed'])
        self.assertFalse(any('lib_case' in command and '--nocapture' in command for command in calls))

    def test_overall_success_requires_every_owner_count_and_clippy(self):
        code, receipt, _ = self.orchestration()
        self.assertEqual(code, 0)
        self.assertEqual(receipt['status'], 'passed')
        self.assertEqual(receipt['passed_tests'], 2)
        self.assertTrue(receipt['summary_counts_complete'])
        code, receipt, _ = self.orchestration(clippy_code=101)
        self.assertEqual(code, 1)
        self.assertEqual(receipt['status'], 'failed')
        self.assertFalse(receipt['clippy']['passed'])

    def test_only_a_single_complete_libtest_summary_qualifies_the_selection(self):
        line = 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n'
        for output, complete in (
            ('sample: ' + line + line, True),
            ('sample: ' + line, False),
            (line + line, False),
            (line.rstrip() + ' example\n', False),
            (line.replace('0 ignored', '1 ignored'), False),
        ):
            with self.subTest(output=output):
                code, receipt, _ = self.orchestration(test_output=output)
                self.assertEqual(code, 0 if complete else 1)
                self.assertEqual(receipt['status'], 'passed' if complete else 'failed')
