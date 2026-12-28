"""Pure hostile protocol checks. No app-server/compiler/provider process is run."""
from __future__ import annotations
import base64
import copy
import hashlib
import json
import os
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

import compiler_execution_broker as broker
import compiler_shared_runtime as runtime
from compiler_runtime_protocol import Protocol, Refusal, decode, encode


class SharedRuntimeChecks(unittest.TestCase):
    def setUp(self):
        self.protocol = Protocol()

    def config(self):
        return {'backend': runtime.BACKEND, 'model': 'test-model-not-executed',
            'effort': 'medium', 'arms': ['semaprax', 'typescript'],
            'runtime_contracts_sha256': {'semaprax': 'a' * 64, 'typescript': 'd' * 64},
            'runtime_sha256': 'b' * 64, 'compiler_sha256': 'c' * 64, 'compiler_tool_arms': ['semaprax'],
            'allow_model_fallback': False}

    def test_matched_backend_is_explicit_and_legacy_labels_refuse(self):
        good = self.config()
        self.assertEqual(runtime.matched_configuration(good), good)
        for field, value in [('backend', 'codex-exec'), ('arms', ['semaprax']),
                ('allow_model_fallback', True), ('compiler_tool_arms', ['typescript']),
                ('runtime_sha256', 'z' * 64)]:
            with self.subTest(field=field):
                bad = dict(good, **{field: value})
                self.assertRaises(Refusal, runtime.matched_configuration, bad)
        self.assertRaises(Refusal, runtime.matched_configuration, dict(good, qualified=True))

    def test_caller_dict_cannot_create_live_authority_or_start_a_process(self):
        with mock.patch.object(runtime.subprocess, 'Popen', side_effect=AssertionError('no process')):
            with tempfile.TemporaryDirectory(prefix='869-offline-') as tmp:
                self.assertRaises(Refusal, runtime.Session, {'qualified': True}, Path(tmp) / 'private', self.config())

    def test_duplicate_unknown_and_malformed_frames_refuse(self):
        for raw in [b'{"id":1,"id":1}', b'{"id":NaN}', b'\xff', b'{' , b' ' * (1024 * 1024 + 1)]:
            self.assertRaises(Refusal, decode, raw)
        command = {'command': ['/protected/compiler'], 'cwd': '/workspace',
            'sandboxPolicy': {'type': 'workspaceWrite', 'writableRoots': ['/workspace'],
                'networkAccess': False, 'excludeSlashTmp': True, 'excludeTmpdirEnvVar': True},
            'env': {'DYLD_INSERT_LIBRARIES': None}, 'processId': 'offline',
            'streamStdoutStderr': True, 'outputBytesCap': 513, 'timeoutMs': 1000}
        self.protocol.validate('command/exec', command)
        self.assertRaises(Refusal, self.protocol.validate, 'command/exec', dict(command, guessedField=True))
        bad = copy.deepcopy(command)
        bad['sandboxPolicy']['foreignPolicy'] = True
        self.assertRaises(Refusal, self.protocol.validate, 'command/exec', bad)
        self.assertRaises(Refusal, self.protocol.validate, 'process/spawn', command)

    def test_real_installed_truncation_shape_and_foreign_stream_refuse(self):
        session = object.__new__(runtime.Session)
        session.command = {'process_id': 'owned', 'stdout': bytearray(), 'stderr': bytearray()}
        params = {'capReached': False, 'deltaBase64': base64.b64encode(b'ok\n').decode(),
            'processId': 'owned', 'stream': 'stdout'}
        notification = {'method': 'command/exec/outputDelta', 'params': params}
        self.protocol.validate('notification', notification)
        self.protocol.validate('notification', dict(notification, emittedAtMs=1))
        self.assertRaises(Refusal, self.protocol.validate, 'notification',
            dict(notification, emittedAtMs='foreign'))
        session._command_delta(params)
        self.assertEqual(session.command['stdout'], b'ok\n')
        for key, value in [('capReached', True), ('processId', 'foreign'),
                ('stream', 'unknown'), ('deltaBase64', '!!!!')]:
            self.assertRaises(Refusal, session._command_delta, dict(params, **{key: value}))
        self.assertRaises(Refusal, session._command_delta,
            dict(params, deltaBase64=base64.b64encode(b'x' * 513).decode()))
        self.assertRaises(Refusal, self.protocol.validate, 'notification',
            {'method': 'command/exec/outputDelta', 'params': {k:v for k,v in params.items() if k != 'capReached'}})

    def test_exact_complete_stdout_seal_binds_nonce_length_and_retained_bytes(self):
        artifact = b'{"retained":"exact"}\n'
        seal = {'schema': 'semaprax.json-codec-publication-seal.v1', 'nonce': 'runner-owned',
            'receipt_bytes': len(artifact), 'receipt_sha256': 'sha256:' + hashlib.sha256(artifact).hexdigest()}
        raw = encode(seal)
        self.assertEqual(raw, b'{"schema":"semaprax.json-codec-publication-seal.v1",'
                         b'"nonce":"runner-owned","receipt_bytes":' + str(len(artifact)).encode() +
                         b',"receipt_sha256":"sha256:' + hashlib.sha256(artifact).hexdigest().encode() + b'"}\n')
        self.assertEqual(broker.publication_seal(raw, 'runner-owned', artifact), seal)
        for changed in [encode(dict(reversed(list(seal.items())))), b' ' + raw,
                        raw.replace(b',"nonce"', b', "nonce"'), raw[:-1] + b' \n',
                        raw.replace(b'runner-owned', br'\u0072unner-owned'), raw + b'\n']:
            with self.subTest(changed=changed):
                self.assertEqual(decode(changed), seal)
                self.assertRaises(Refusal, broker.publication_seal, changed, 'runner-owned', artifact)
        for changed in [raw[:-1], raw[:-1] + b'\r\n', raw + raw, raw + b'garbage',
                raw.replace(b'runner-owned', b'foreign'),
                encode(dict(seal, receipt_bytes=True)), encode(dict(seal, receipt_bytes=len(artifact)+1)),
                encode(dict(seal, receipt_sha256='sha256:'+'0'*64)), encode(dict(seal, extra=True))]:
            self.assertRaises(Refusal, broker.publication_seal, changed, 'runner-owned', artifact)
        self.assertRaises(Refusal, broker.publication_seal, raw, 'runner-owned', artifact + b' ')

    def test_matching_seal_requires_exactly_one_terminal_lf_in_the_receipt(self):
        for artifact in (b'{"retained":"exact"}', b'{"retained":"exact"}\n\n',
                         b'{"retained":"exact"}\r\n', b'{\n"retained":"exact"}\n'):
            with self.subTest(artifact=artifact):
                seal = encode({
                    'schema': 'semaprax.json-codec-publication-seal.v1',
                    'nonce': 'runner-owned',
                    'receipt_bytes': len(artifact),
                    'receipt_sha256': 'sha256:' + hashlib.sha256(artifact).hexdigest(),
                })
                with self.assertRaisesRegex(Refusal, 'terminal LF'):
                    broker.publication_seal(seal, 'runner-owned', artifact)

    def test_closed_request_has_no_caller_nonce_binary_policy_or_environment(self):
        authority = SimpleNamespace(workspace_root='/workspace/candidate', authorize_cwd=lambda _: None)
        request = {'cwd': '/workspace/candidate', 'argv': ['json-codec', '.', '--source', 'main.spx',
            '--type', 'record.id', '--output', 'result.json', '--retained-receipt']}
        self.assertEqual(broker._request(request, authority, Path('/workspace/candidate'))[0], tuple(request['argv']))
        for field in ['nonce', 'binary', 'policy', 'env', 'exit_code', 'stdout']:
            self.assertRaises(Refusal, broker._request, dict(request, **{field: 'forged'}), authority, Path('/workspace/candidate'))
        for argv in [request['argv'] + ['--receipt-stdout-seal', 'attacker'],
                ['/foreign/compiler', *request['argv']], ['sh', '-c', 'echo fake']]:
            self.assertRaises(Refusal, broker._request, dict(request, argv=argv), authority, Path('/workspace/candidate'))
        self.assertRaises(Refusal, broker._request, dict(request, cwd='/foreign'), authority, Path('/workspace/candidate'))
        escaped = request['argv'][:]
        escaped[escaped.index('--output')+1] = '../foreign'
        self.assertRaises(ValueError, broker._request, dict(request, argv=escaped), authority, Path('/workspace/candidate'))

    def test_selected_actual_response_id_and_replay_are_closed(self):
        session = object.__new__(runtime.Session)
        session.protocol = self.protocol
        session.pending = {7}
        session.responses = {}
        session._dispatch({'id': 7, 'result': {'exitCode': 0, 'stdout': '', 'stderr': ''}})
        self.assertIn(7, session.responses)
        for value in [{'id': 7, 'result': {}}, {'id': 8, 'result': {}},
                {'id': True, 'result': {}}, {'id': 7, 'result': {}, 'error': {}},
                {'id': 7, 'result': {}, 'forged': 'policy'}]:
            self.assertRaises(Refusal, session._dispatch, value)

    def test_each_receipt_object_requires_all_wire_fields_on_both_routes(self):
        from test_compiler_retained_receipt import CompilerRetainedReceiptTests

        fixture = CompilerRetainedReceiptTests()
        with tempfile.TemporaryDirectory() as tmp:
            candidate, compiler, argv, document, selected, observation = fixture.fixture(Path(tmp))
            object_paths = [
                (), ('held_inputs', 0), ('derivations', 1), ('bundle',),
                ('bundle', 'authored_sources', 0), ('bundle', 'candidate_sources', 0),
                ('bundle', 'entries', 0),
            ]
            for path in object_paths:
                original = document
                for part in path:
                    original = original[part]
                for field in original:
                    with self.subTest(path=path, field=field):
                        changed = copy.deepcopy(document)
                        row = changed
                        for part in path:
                            row = row[part]
                        del row[field]
                        raw = fixture.raw(changed)
                        with self.assertRaises(ValueError):
                            broker.retained.validate(raw, argv, str(candidate), compiler, observation, selected)
                        with self.assertRaises(ValueError):
                            broker.validate_trusted_receipt(raw, argv, str(candidate), compiler, selected)

    def test_authority_scope_rejects_valid_but_wider_installed_protocol_requests(self):
        # Static plan-shaped metadata only: this does not construct a grant,
        # initialize a Session, or run any RPC.
        session = object.__new__(runtime.Session)
        session.authority = SimpleNamespace(workspace_root=Path('/candidate'),
            compiler_binary=Path('/protected/compiler'), command_env={'LANG': 'C'},
            sandbox_policy={'type': 'workspaceWrite', 'writableRoots': ('/candidate',),
                'networkAccess': False, 'excludeSlashTmp': True, 'excludeTmpdirEnvVar': True})
        session.config = self.config()
        session.thread_id = 'owned-thread'
        session.declared_tools = []
        session.command = {'process_id': 'owned-process'}
        command = {'command': ['/protected/compiler', 'json-codec', '.', '--source', 'schema.spx',
                '--type', 'record.id', '--output', 'receipt.json', '--retained-receipt',
                '--receipt-stdout-seal', 'a' * 64],
            'cwd': '/candidate', 'env': {'LANG': 'C'},
            'sandboxPolicy': {'type': 'workspaceWrite', 'writableRoots': ['/candidate'],
                'networkAccess': False, 'excludeSlashTmp': True, 'excludeTmpdirEnvVar': True},
            'processId': 'owned-process', 'tty': False, 'streamStdin': False,
            'streamStdoutStderr': True, 'outputBytesCap': 513, 'timeoutMs': 1000}
        self.protocol.validate('command/exec', command)
        session._authorize_parameters('command/exec', command)
        attacks = []
        for key, value in [('cwd', '/foreign'), ('env', {'LANG': 'C', 'DYLD_INSERT_LIBRARIES': '/evil'}),
                ('sandboxPolicy', {'type': 'dangerFullAccess'}), ('processId', 'foreign'),
                ('tty', True), ('streamStdin', True), ('streamStdoutStderr', False),
                ('outputBytesCap', 512), ('timeoutMs', 0), ('timeoutMs', 60001)]:
            attacks.append(dict(command, **{key: value}))
        for argv in [['/protected/compiler', 'project', 'repair'],
                ['/foreign/compiler', *command['command'][1:]],
                [*command['command'][:-1], 'foreign_nonce']]:
            attacks.append(dict(command, command=argv))
        for attack in attacks:
            self.assertRaises(Refusal, session._authorize_parameters, 'command/exec', attack)
        self.assertRaises(Refusal, session._authorize_parameters, 'process/spawn', command)
        thread = {'cwd': '/candidate', 'runtimeWorkspaceRoots': ['/candidate'], 'environments': [],
            'sandbox': 'workspace-write', 'approvalPolicy': 'never', 'model': self.config()['model'],
            'allowProviderModelFallback': False, 'config': {'model_reasoning_effort': 'medium'},
            'dynamicTools': []}
        session._authorize_parameters('thread/start', thread)
        for key, value in [('approvalPolicy', 'onRequest'), ('environments', [{'environmentId': 'foreign'}]),
                ('config', {'model_reasoning_effort': 'medium', 'sandbox_mode': 'danger-full-access'}),
                ('dynamicTools', [{'name': 'foreign'}]), ('runtimeWorkspaceRoots', ['/'])]:
            self.assertRaises(Refusal, session._authorize_parameters, 'thread/start', dict(thread, **{key:value}))

    def test_dynamic_request_binding_duplicate_ids_and_call_replay_refuse(self):
        session = object.__new__(runtime.Session)
        session.protocol = self.protocol
        session.thread_id, session.turn_id = 'thread', 'turn'
        session.server_ids, session.call_ids = set(), set()
        session.deferred_requests = []
        sent, handled = [], []
        session.send = sent.append
        session.handler = lambda value: (handled.append(value) or {'success': False,
            'contentItems': [{'type': 'inputText', 'text': 'synthetic refusal; no execution'}]})
        message = {'method': 'item/tool/call', 'id': 30, 'params': {'arguments': {'synthetic': True},
            'callId': 'one-call', 'threadId': 'thread', 'turnId': 'turn', 'tool': runtime.TOOL}}
        session._dispatch(message)
        self.assertEqual(len(handled), 1)
        self.assertEqual(sent[0]['id'], 30)
        self.assertRaises(Refusal, session._dispatch, message)
        self.assertRaises(Refusal, session._dispatch, dict(message, id=31))
        foreign = copy.deepcopy(message)
        foreign['id'] = 32
        foreign['params'].update(callId='foreign-call', threadId='foreign-thread')
        self.assertRaises(Refusal, session._dispatch, foreign)
        self.assertEqual(len(handled), 1)

    def test_protocol_integer_overflow_and_nonfinite_exponent_are_refused(self):
        for value in [True, 2**31, -(2**31)-1]:
            self.assertRaises(Refusal, self.protocol.validate, 'command_result',
                {'exitCode': value, 'stdout': '', 'stderr': ''})
        self.assertRaises(Refusal, decode, b'{"value":1e9999}')

    def test_both_receipt_routes_bind_original_and_candidate_inventories(self):
        from test_compiler_retained_receipt import CompilerRetainedReceiptTests
        old = CompilerRetainedReceiptTests()
        with tempfile.TemporaryDirectory(prefix='869-structure-only-') as tmp:
            fixture = old.fixture(Path(tmp))
            candidate, compiler, argv, document, selected, _ = fixture
            original = old.validate(fixture)
            current = broker.validate_trusted_receipt(old.raw(document), argv, str(candidate), compiler, selected)
            groups = [
                ('compiler_reported_original_held_inputs', document['held_inputs']),
                ('compiler_reported_resolved_original_sources', document['bundle']['authored_sources']),
                ('compiler_reported_full_mixed_candidate_sources', document['bundle']['candidate_sources']),
            ]
            expected = []
            for kind, sources in groups:
                files = []
                for row in sources:
                    data = row['source'].encode('utf-8')
                    files.append({'path': row['path'], 'bytes': len(data),
                                  'sha256': hashlib.sha256(data).hexdigest()})
                expected.append({'kind': kind, 'files': files})
            self.assertEqual(current['inventories'], expected)
            self.assertEqual(original['inventories'], expected)
            self.assertFalse(current['ratio_eligible'])
            self.assertIsNone(current['actual_billed_usd'])
            self.assertEqual(current['schema'], 'semaprax.trusted-receipt-structure.v1')
            self.assertNotIn('compiler_binary_sha256_proxy_observed', current)
            self.assertNotIn('exit_code_proxy_observed', current)
            self.assertNotIn('execution_independently_authenticated', current)
            for kind in range(9):
                bad = copy.deepcopy(document)
                if kind == 0: bad['held_inputs'].pop()
                elif kind == 1: bad['held_inputs'][1]['source'] += 'foreign'
                elif kind == 2: bad['derivations'].pop()
                elif kind == 3: bad['derivations'][1]['bundle_sha256'] = 'sha256:' + '0'*64
                elif kind == 4: bad['bundle']['entries'][0]['record_id'] = 'foreign'
                elif kind == 5: bad['independent_execution'] = True
                elif kind == 6: bad['bundle']['candidate_sources'][0]['source'] += 'foreign'
                elif kind == 7: bad['bundle']['candidate_sources'].pop()
                else: bad['unknown_origin_field'] = True
                self.assertRaises(ValueError, broker.validate_trusted_receipt,
                    old.raw(bad), argv, str(candidate), compiler, selected)

    def test_runner_retains_and_compares_all_original_inputs_before_adopting_a_receipt(self):
        from compiler_executor_channel_tests import CompletionChannelChecks
        from test_compiler_retained_receipt import CompilerRetainedReceiptTests

        for changed in (None, 'src/app.spx', 'deps/subject.json'):
            with self.subTest(changed=changed), tempfile.TemporaryDirectory(prefix='869-snapshot-') as tmp:
                root = Path(tmp).resolve()
                old = CompilerRetainedReceiptTests()
                project, compiler, argv, document, selected, _ = old.fixture(root)
                workspace = root / 'workspace'
                workspace.mkdir()
                project.rename(workspace / 'project')
                project = workspace / 'project'
                argv[1] = 'project'
                evidence = root / 'evidence'

                def set_input(row, text):
                    data = text.encode('utf-8')
                    row.update(source=text, bytes=len(data), sha256='sha256:' + hashlib.sha256(data).hexdigest())

                manifest = document['held_inputs'][0]
                set_input(manifest, manifest['source'] + '\n[dependency-sources]\n"example.dep" = "deps/subject.json"\n')
                subject = {'role': 'dependency_subject', 'path': 'deps/subject.json'}
                set_input(subject, '{"fixture":"before"}\n')
                document['held_inputs'].append(subject)
                document['bundle']['manifest'] = manifest['source']
                selected[0].update(bytes=manifest['bytes'], sha256=manifest['sha256'][7:])
                for row in document['held_inputs']:
                    path = project / row['path']
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(row['source'].encode('utf-8'))
                original = {f"project/{row['path']}": row['source'].encode('utf-8') for row in document['held_inputs']}

                if changed is not None:
                    row = next(row for row in document['held_inputs'] if row['path'] == changed)
                    set_input(row, row['source'] + 'changed after the before snapshot\n')
                    for inventory in ('authored_sources', 'candidate_sources'):
                        for item in document['bundle'][inventory]:
                            if item['path'] == changed:
                                item.update(source=row['source'], sha256=row['sha256'])
                encoded = json.dumps(document['bundle'], ensure_ascii=False, separators=(',', ':')).encode('utf-8')
                for repeat in document['derivations']:
                    repeat.update(bundle_bytes=len(encoded), bundle_sha256='sha256:' + hashlib.sha256(encoded).hexdigest())
                raw = old.raw(document)
                for row in selected:
                    row['path'] = 'project/' + row['path']
                # The old selected-pair validator alone accepts these internally
                # consistent receipts, even when another held input has changed.
                broker.validate_trusted_receipt(raw, argv, str(workspace), compiler, selected)

                def respond(frames):
                    pending, = evidence.iterdir()
                    snapshot = pending / 'before' / 'snapshot.json'
                    rows = broker.provenance.validate_input_snapshot(snapshot, broker.provenance.digest(snapshot))
                    self.assertEqual([row['path'] for row in rows], sorted(original))
                    for path, data in original.items():
                        self.assertEqual((snapshot.parent / 'inputs' / path).read_bytes(), data)
                    if changed is not None:
                        (project / changed).write_bytes(next(row['source'].encode('utf-8')
                            for row in document['held_inputs'] if row['path'] == changed))
                    (workspace / 'receipt.json').write_bytes(raw)
                    nonce = sent[0]['params']['command'][-1]
                    seal = encode({'schema': 'semaprax.json-codec-publication-seal.v1', 'nonce': nonce,
                        'receipt_bytes': len(raw), 'receipt_sha256': 'sha256:' + hashlib.sha256(raw).hexdigest()})
                    frames[0]['params']['deltaBase64'] = base64.b64encode(seal).decode('ascii')

                # Real Session and completion logic on an in-memory connection.
                # No authority grant, subprocess, RPC server or compiler exists.
                session, sent = CompletionChannelChecks().session(attack=respond)
                session.authority.workspace_root = workspace
                session.authority.compiler_binary = Path(compiler['real_binary'])
                session.authority.compiler_sha256 = compiler['binary_sha256']
                session.authority.sandbox_policy['writableRoots'] = [str(workspace)]
                session.authority.authorize_cwd = lambda cwd: self.assertEqual(cwd, str(workspace))
                session.authority.check_private_path = lambda path: self.assertEqual(path, evidence)
                session.authority.check_current = mock.Mock()
                with mock.patch.object(broker, 'require_authority'), mock.patch.object(runtime, 'require_authority'), \
                        broker.ExecuteBroker(session, workspace, evidence) as runner:
                    result = runner.execute({'argv': argv, 'cwd': str(workspace)})
                self.assertEqual(len(sent), 1)
                self.assertEqual(result['trusted_exit_code'], 0)
                self.assertIs(result['before_snapshot_matches_compiler_held_inputs'], changed is None)
                self.assertIs(result['execution_independently_authenticated'], changed is None)
                self.assertFalse(result['ratio_eligible'])
                self.assertIsNone(result['authored_token_subtraction'])
                self.assertIsNone(result['actual_billed_usd'])
                self.assertIsNone(result['independent_repeat'])
                if changed is None:
                    self.assertEqual(result['status'], 'trusted_compiler_receipt_retained')
                    self.assertFalse(result['structural_report']['exact_compiler_input_binding'])
                    self.assertEqual(len(result['structural_report']['inventories']), 3)
                else:
                    self.assertEqual(result['status'], 'execution_or_observation_refused')
                    self.assertIn('held inputs differ', result['refusal'])

    def test_before_generation_capture_checks_manifest_stability_and_input_policy(self):
        from test_compiler_retained_receipt import CompilerRetainedReceiptTests

        with tempfile.TemporaryDirectory(prefix='869-snapshot-refusal-') as tmp:
            root = Path(tmp).resolve()
            candidate, _, argv, _, _, _ = CompilerRetainedReceiptTests().fixture(root)
            values = broker.retained.options(argv)
            fd = os.open(candidate, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
            try:
                path = candidate / 'semaprax.toml'
                manifest = path.read_bytes()
                original_capture = broker.provenance.capture_inputs

                def capture_after_manifest_change(*args, **kwargs):
                    path.write_bytes(manifest + b'# changed during capture\n')
                    return original_capture(*args, **kwargs)

                with mock.patch.object(broker.provenance, 'capture_inputs', side_effect=capture_after_manifest_change):
                    with self.assertRaisesRegex(Refusal, 'manifest changed during'):
                        broker._capture_before_inputs(candidate, str(candidate), values, 'receipt.json', fd, root / 'drift')
                path.write_bytes(manifest)
                with self.assertRaisesRegex(Refusal, 'output overlaps'):
                    broker._capture_before_inputs(candidate, str(candidate), values, 'src/app.spx', fd, root / 'overlap')
                for bad in (b'.git/config.spx', b'src/example.json'):
                    path.write_bytes(manifest.replace(b'src/app.spx', bad))
                    with self.assertRaisesRegex(Refusal, 'portable Project scope'):
                        broker._capture_before_inputs(candidate, str(candidate), values, 'receipt.json', fd, root / 'bad')
                path.write_bytes(manifest)
                (candidate / 'src/app.spx').unlink()
                outside = root / 'outside.spx'
                outside.write_text('must not capture this outside file\n')
                (candidate / 'src/app.spx').symlink_to(outside)
                with self.assertRaisesRegex(ValueError, 'without following symlinks'):
                    broker._capture_before_inputs(candidate, str(candidate), values, 'receipt.json', fd, root / 'symlink')
                for name in ('overlap', 'bad', 'symlink'):
                    self.assertFalse((root / name).exists())
            finally:
                os.close(fd)

    def test_before_capture_preserves_project_strict_law_refusal(self):
        from test_compiler_retained_receipt import CompilerRetainedReceiptTests

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            workspace = root / 'workspace'
            workspace.mkdir()
            project, _, argv, _, _, _ = CompilerRetainedReceiptTests().fixture(workspace)
            values = broker.retained.options(argv)
            values['project'] = project.name
            fd = os.open(workspace, os.O_RDONLY | os.O_DIRECTORY)
            self.addCleanup(os.close, fd)

            def snapshot(name):
                return broker._capture_before_inputs(
                    workspace, str(workspace), values, 'receipt.json', fd, root / name)

            (workspace / '.semaprax-strict-law').mkdir()
            snapshot('unrelated-parent-policy')
            marker = project / '.semaprax-strict-law'
            marker.mkdir()
            with self.assertRaisesRegex(Refusal, 'strict-law selection'):
                snapshot('selected')
            self.assertFalse((root / 'selected').exists())
            marker.rmdir()
            marker.symlink_to(project / 'absent')
            with self.assertRaisesRegex(Refusal, 'strict-law selection'):
                snapshot('dangling')
            marker.unlink()

            capture_inputs = broker.provenance.capture_inputs

            def select_after_capture(*args, **kwargs):
                result = capture_inputs(*args, **kwargs)
                marker.mkdir()
                return result

            with mock.patch.object(broker.provenance, 'capture_inputs', side_effect=select_after_capture):
                with self.assertRaisesRegex(Refusal, 'strict-law selection'):
                    snapshot('changed')

    def test_timeout_eof_and_oversized_runtime_frames_refuse_without_a_runtime(self):
        session = object.__new__(runtime.Session)
        session.buffer = bytearray()
        self.assertRaises(Refusal, session._next, 0)
        session.buffer = bytearray(b'x' * (1024 * 1024 + 1))
        self.assertRaises(Refusal, session._next, float('inf'))
        session.buffer = bytearray()
        stdout = object()
        session.process = SimpleNamespace(stdout=stdout)
        session.selector = SimpleNamespace(select=lambda _: [(SimpleNamespace(fd=-1, fileobj=stdout), 1)],
            unregister=lambda _: None)
        with mock.patch.object(runtime.os, 'read', return_value=b''):
            self.assertRaises(Refusal, session._next, float('inf'))

    def test_owned_group_timeout_escalates_and_all_local_handles_close(self):
        # In-memory process interface only; os.killpg is mocked, no process starts.
        class Pipe:
            def __init__(self): self.closed = False
            def close(self): self.closed = True
        session = object.__new__(runtime.Session)
        session.closed = False
        pipes = [Pipe() for _ in range(5)]
        session.process = SimpleNamespace(pid=987654321, stdin=pipes[0], stdout=pipes[1], stderr=pipes[2],
            wait=mock.Mock(side_effect=[runtime.subprocess.TimeoutExpired('synthetic', 2), 0]))
        session.selector = Pipe()
        session.transcript, session.stderr = pipes[3:]
        calls = []
        def kill(pid, sig):
            calls.append((pid, sig))
            if sig == 0: raise ProcessLookupError()
        with mock.patch.object(runtime.os, 'killpg', side_effect=kill):
            session.close()
            session.close()
        self.assertEqual(calls, [(987654321, runtime.signal.SIGTERM),
            (987654321, runtime.signal.SIGKILL), (987654321, 0)])
        self.assertTrue(all(pipe.closed for pipe in pipes))
        self.assertTrue(session.selector.closed)

    def test_direct_request_ingress_cannot_skip_authority_or_mutate_request_state(self):
        session = object.__new__(runtime.Session)
        session.authority = {'qualified': True}
        session.sequence, session.pending = 4, set()
        sent = []
        session.send = sent.append
        self.assertRaises(Refusal, session.request, 'command/exec', {}, 1)
        self.assertEqual(sent, [])
        self.assertEqual(session.sequence, 4)
        self.assertEqual(session.pending, set())

    def test_matched_configuration_binds_both_distinct_trial_contracts_and_fixed_policy(self):
        config = self.config()
        self.assertNotEqual(config['runtime_contracts_sha256']['semaprax'],
                            config['runtime_contracts_sha256']['typescript'])
        valid = config['runtime_contracts_sha256']
        self.assertEqual(runtime.matched_configuration(config), config)
        for contracts in [None, {'semaprax': valid['semaprax']}, {'typescript': valid['typescript']},
                          dict(valid, typescript='bad'), dict(valid, semaprax='A' * 64),
                          dict(valid, foreign='f' * 64)]:
            with self.subTest(contracts=contracts):
                self.assertRaises(Refusal, runtime.matched_configuration,
                    dict(config, runtime_contracts_sha256=contracts))
        authority = SimpleNamespace(workspace_root=Path('/candidate'), sandbox_policy={
            'type': 'workspaceWrite', 'writableRoots': ('/candidate',), 'networkAccess': False,
            'excludeSlashTmp': True, 'excludeTmpdirEnvVar': True})
        self.assertEqual(runtime.fixed_policy(authority)['writableRoots'], ['/candidate'])
        for key, value in [('writableRoots', ['/candidate','/foreign']), ('networkAccess', True),
                ('excludeSlashTmp', False), ('excludeTmpdirEnvVar', False)]:
            self.assertRaises(Refusal, runtime.fixed_policy, SimpleNamespace(
                workspace_root=Path('/candidate'), sandbox_policy=dict(authority.sandbox_policy, **{key:value})))

    def test_identical_trial_contracts_refuse_before_session_launch(self):
        for arm, other in [('semaprax', 'typescript'), ('typescript', 'semaprax')]:
            with self.subTest(arm=arm):
                config = self.config()
                contracts = config['runtime_contracts_sha256']
                contracts[arm] = contracts[other]
                with self.assertRaisesRegex(Refusal, 'distinct trial contracts required'):
                    runtime.matched_configuration(config)
                # Exercise the runner entry without supplying or imitating a grant.
                with mock.patch.object(runtime, 'Session', side_effect=AssertionError('no session')) as session:
                    with self.assertRaisesRegex(Refusal, 'distinct trial contracts required'):
                        broker.run_shared_trial(None, config, arm, 'not sent', Path('candidate'), Path('evidence'))
                    session.assert_not_called()

    def test_trial_root_and_arm_must_match_before_evidence_or_session(self):
        config = self.config()
        root = Path('/candidate')
        for arm, other in [('semaprax', 'typescript'), ('typescript', 'semaprax')]:
            contract = config['runtime_contracts_sha256'][arm]
            plan = SimpleNamespace(workspace_root=root, contract_sha256=contract,
                                   authorize_cwd=mock.Mock(), check_private_path=mock.Mock())
            self.assertIs(broker._trial_root(plan, config, arm, root), root)
            plan.authorize_cwd.assert_called_once_with(str(root))
            plan.authorize_cwd.reset_mock()
            # Stop at preflight. The real authority still refuses this plan.
            with self.assertRaises(Refusal):
                broker.require_authority(plan)
            with mock.patch.object(broker, 'require_authority'), \
                    mock.patch.object(runtime, 'Session', side_effect=AssertionError('no session')) as session, \
                    mock.patch.object(Path, 'mkdir', side_effect=AssertionError('no evidence')) as mkdir:
                for selected, path in [(other, root), ('unknown', root), ([], root),
                                       (arm, Path('/elsewhere')), (arm, Path('candidate')),
                                       (arm, Path('/other/../candidate')), (arm, root / 'child')]:
                    with self.subTest(arm=arm, selected=selected, path=path), self.assertRaises(Refusal):
                        broker.run_shared_trial(plan, config, selected, 'not sent', path, Path('evidence'))
                plan.authorize_cwd.assert_not_called()
                plan.authorize_cwd.side_effect = Refusal('cwd not authorized')
                with self.assertRaisesRegex(Refusal, 'cwd not authorized'):
                    broker.run_shared_trial(plan, config, arm, 'not sent', root, Path('evidence'))
                plan.check_private_path.assert_not_called()
                mkdir.assert_not_called()
                session.assert_not_called()

    def test_evidence_collision_does_not_open_or_leak_a_candidate_descriptor(self):
        with tempfile.TemporaryDirectory(prefix='869-resource-only-') as tmp:
            root = Path(tmp)
            evidence = root / 'evidence'
            evidence.mkdir()
            with mock.patch.object(broker.os, 'open', side_effect=AssertionError('must not open')) as opened:
                self.assertRaises(FileExistsError, broker._root_and_evidence, root, evidence)
                opened.assert_not_called()
            fresh = root / 'fresh'
            self.assertRaises(FileNotFoundError, broker._root_and_evidence, root / 'absent', fresh)
            self.assertFalse(fresh.exists())

    def test_turn_wall_bound_cannot_be_disabled_or_made_unbounded(self):
        session = object.__new__(runtime.Session)
        for timeout in [0, -1, 1801, float('inf'), float('nan'), True, 'unlimited']:
            with self.assertRaisesRegex(Refusal, 'runtime turn wall bound differs'):
                session.run_turn('not sent', None, timeout)


# Child controls use only synthetic transport frames, never a live grant.
from compiler_executor_channel_tests import CompletionChannelChecks


if __name__ == '__main__':
    unittest.main()
