"""Runner-owned retained codec execution, opt-in shared runtime only.

Mailbox/tool arguments request work; only the private runtime channel reports it.
This source does not grant runtime authority, authorship, billing or ratio claims.
"""
from __future__ import annotations
import hashlib
import os
from pathlib import Path
import re
import secrets

import compiler_input_capture as capture
import compiler_output_provenance as provenance
import compiler_retained_receipt as retained
from compiler_runtime_protocol import Refusal, closed, decode, encode
from compiler_shared_runtime import BACKEND, require_authority

MAX_REQUESTS = 128
MAX_ARGV_BYTES = 16384
MAX_SEAL_BYTES = 512
MAX_MANIFEST_BYTES = 64 * 1024
PORTABLE_INPUT_SEGMENT = re.compile(r'[a-z0-9][a-z0-9._-]{0,63}')
RESERVED_INPUT_STEM = re.compile(r'con|prn|aux|nul|com[1-9]|lpt[1-9]')


def publication_seal(raw, nonce, receipt):
    if (type(raw) is not bytes or not raw.endswith(b'\n')
            or len(raw) > MAX_SEAL_BYTES or raw.count(b'\n') != 1 or b'\r' in raw):
        raise Refusal('compiler stdout is not one complete bounded seal')
    if (type(receipt) is not bytes or not receipt.endswith(b'\n')
            or receipt.count(b'\n') != 1 or b'\r' in receipt):
        raise Refusal('compiler receipt must be one byte record with a terminal LF')
    fields = ('schema', 'nonce', 'receipt_bytes', 'receipt_sha256')
    seal = closed(decode(raw), fields)
    if (seal['schema'] != 'semaprax.json-codec-publication-seal.v1'
            or seal['nonce'] != nonce or type(seal['receipt_bytes']) is not int
            or seal['receipt_bytes'] != len(receipt)
            or seal['receipt_sha256'] != 'sha256:' + hashlib.sha256(receipt).hexdigest()):
        raise Refusal('compiler stdout seal and retained artifact differ')
    # Match the Rust PublicationSeal field order even if the input permutes it.
    if raw != encode({key: seal[key] for key in fields}):
        raise Refusal('compiler stdout seal differs from canonical publication bytes')
    return seal


def _request(value, authority, candidate):
    closed(value, ['cwd', 'argv'])
    argv, cwd = value['argv'], value['cwd']
    if (type(argv) is not list or not 1 <= len(argv) <= 32
            or any(type(arg) is not str or '\0' in arg for arg in argv)
            or sum(len(os.fsencode(arg)) for arg in argv) > MAX_ARGV_BYTES
            or type(cwd) is not str or cwd != str(authority.workspace_root)):
        raise Refusal('compiler argv/cwd request differs')
    authority.authorize_cwd(cwd)
    # No caller binary, shell, nonce, environment, output seal or policy override.
    values = retained.options(argv)
    if values is None:
        raise Refusal('compiler request is not closed retained codec grammar')
    output = capture._under(candidate, Path(cwd) / values['--output'])
    return tuple(argv), cwd, values, output


def _root_and_evidence(candidate, evidence):
    """Resource setup only; caller must already hold execution/path authority."""
    # Collision refuses before opening a held FD; a failed open leaves no FD.
    evidence.mkdir()
    try:
        return os.open(candidate, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    except BaseException:
        try:
            evidence.rmdir()
        except OSError:
            pass  # Never replace the original acquisition failure.
        raise


def _portable_input_path(path, suffix):
    # Apply the ordinary Project path constraints before the runner opens any
    # additional manifest-selected files outside the compiler sandbox.
    parts = path.split('/')
    if (len(path) > 240 or not path.endswith(suffix) or len(parts) > 16
            or any(not PORTABLE_INPUT_SEGMENT.fullmatch(part) or part.endswith('.')
                   or RESERVED_INPUT_STEM.fullmatch(part.split('.', 1)[0]) for part in parts)):
        raise Refusal('before-generation input path is outside the portable Project scope')


def _require_unselected_project(root_fd, manifest):
    # Ordinary Project routes refuse any host-selected strict-law directory.
    # A source-only snapshot cannot retain that host-owned selection.
    with provenance._snapshot_parent(root_fd, manifest) as (project_fd, _):
        try:
            os.stat('.semaprax-strict-law', dir_fd=project_fd, follow_symlinks=False)
        except FileNotFoundError:
            return
    raise Refusal('source-only snapshot cannot represent Project strict-law selection')


def _capture_before_inputs(candidate, cwd, values, output, root_fd, destination):
    manifest, schema = capture._selection(candidate, cwd, values, root_fd)
    manifest_path = Path(manifest)
    if manifest_path.name != 'semaprax.toml' or any(part.startswith('.') for part in manifest_path.parts):
        raise Refusal('before-generation snapshot requires a Project manifest in the candidate')
    _require_unselected_project(root_fd, manifest)
    manifest_bytes = provenance._snapshot_read(root_fd, manifest, MAX_MANIFEST_BYTES)
    if len(manifest_bytes) > MAX_MANIFEST_BYTES:
        raise Refusal('before-generation Project manifest exceeds the Project byte bound')
    sources, subjects = retained._manifest_paths(manifest_bytes.decode('utf-8'))
    if values['--source'] not in sources:
        raise Refusal('before-generation codec source is not declared by the Project manifest')
    for path in sources:
        _portable_input_path(path, '.spx')
    for path in subjects:
        _portable_input_path(path, '.json')
    project_relative = manifest_path.parent
    paths = [manifest, *((project_relative / path).as_posix() for path in sources + subjects)]
    if output in paths:
        raise Refusal('compiler receipt output overlaps before-generation inputs')
    snapshot, snapshot_sha = provenance.capture_inputs(candidate, destination, paths,
        max_bytes=retained.MAX_BYTES, authorized_directory_fd=root_fd)
    before = provenance.validate_input_snapshot(snapshot, snapshot_sha)
    held = {row['path']: row for row in before}
    if (held[manifest]['bytes'] != len(manifest_bytes)
            or held[manifest]['sha256'] != hashlib.sha256(manifest_bytes).hexdigest()):
        raise Refusal('Project manifest changed during before-generation capture')
    _require_unselected_project(root_fd, manifest)
    return snapshot_sha, before, [held[manifest], held[schema]]


def _require_matching_held_inputs(before, manifest, report):
    root = Path(manifest).parent
    held = report['inventories'][0]['files']
    expected = sorted(((root / row['path']).as_posix(), row['bytes'], row['sha256']) for row in held)
    if [(row['path'], row['bytes'], row['sha256']) for row in before] != expected:
        raise Refusal('compiler-held inputs differ from the before-generation snapshot')


class ExecuteBroker:
    def __init__(self, session, candidate: Path, evidence: Path):
        from compiler_shared_runtime import Session
        if type(session) is not Session or not session.initialized or session.closed:
            raise Refusal('trusted runtime session is unavailable')
        require_authority(session.authority)
        from compiler_executor_channel import CompletionChannel
        self.completions = CompletionChannel(session)
        self.session = session
        self.authority = session.authority
        self.candidate = Path(os.path.abspath(candidate))
        if str(self.candidate) != str(self.authority.workspace_root):
            raise Refusal('candidate must be the fixed qualified workspace root')
        self.authority.authorize_cwd(str(self.candidate))
        self.authority.check_private_path(evidence)
        self.root_fd = _root_and_evidence(self.candidate, evidence)
        self.evidence = evidence
        self.requests = 0
        self.records = []

    def execute(self, request):
        require_authority(self.authority)
        if self.requests >= MAX_REQUESTS:
            raise Refusal('trusted compiler request limit reached')
        self.requests += 1
        argv, cwd, values, output = _request(request, self.authority, self.candidate)
        identifier = secrets.token_hex(16)
        nonce = secrets.token_hex(32)
        destination = self.evidence / identifier
        destination.mkdir()
        record = {'schema': 'semaprax.runner-compiler-execution.v1', 'backend': BACKEND,
            'request': identifier, 'runtime_contract_sha256': self.authority.contract_sha256,
            'compiler_sha256': self.authority.compiler_sha256,
            'argv': list(argv), 'cwd': cwd, 'nonce': nonce,
            'status': 'not_executed', 'trusted_exit_code': None,
            'execution_independently_authenticated': False,
            'before_snapshot_matches_compiler_held_inputs': False,
            'independent_repeat': None, 'generated_source_classification': None,
            'authored_token_subtraction': None, 'ratio_eligible': False,
            'actual_billed_usd': None, 'fixed_context_tokens': None}
        try:
            snapshot_sha, before, selected_rows = _capture_before_inputs(
                self.candidate, cwd, values, output, self.root_fd, destination / 'before')
            compiler_argv = (str(self.authority.compiler_binary), *argv, '--receipt-stdout-seal', nonce)
            record['actual_argv'] = compiler_argv
            record['invocation_sha256'] = retained.invocation_sha256(
                str(self.authority.compiler_binary), compiler_argv[1:], cwd)
            record['before_snapshot_sha256'] = snapshot_sha
            # Actual execution occurs only here, once, through the private runtime.
            completion = self.session.execute_owned(self.completions, compiler_argv, cwd)
            observation = self.completions.consume(self.session, completion, compiler_argv, cwd)
            record['completion_binding_schema'] = observation['completion_binding_schema']
            record['completion_binding_sha256'] = observation['completion_binding_sha256']
            record['trusted_exit_code'] = observation['exit_code']
            record['process_id'] = observation['process_id']
            record['runtime_request_id'] = observation['request_id']
            record['compiler_status_independently_observed'] = True
            record['stdout_sha256'] = hashlib.sha256(observation['stdout']).hexdigest()
            record['stderr_sha256'] = hashlib.sha256(observation['stderr']).hexdigest()
            (destination / 'stdout').write_bytes(observation['stdout'])
            (destination / 'stderr').write_bytes(observation['stderr'])
            if observation['exit_code'] != 0:
                record['status'] = 'compiler_failed'
                return record
            # Fixed-width no-follow read plus seal compares the exact retained bytes,
            # never an agent-supplied finish/status/hash field or later live fallback.
            raw = provenance._snapshot_read(self.root_fd, output, retained.MAX_BYTES)
            if len(raw) > retained.MAX_BYTES:
                raise Refusal('compiler receipt exceeds unchanged host bound')
            seal = publication_seal(observation['stdout'], nonce, raw)
            with (destination / 'compiler-receipt.json').open('xb') as stream:
                stream.write(raw)
            compiler = {'real_binary': str(self.authority.compiler_binary),
                        'binary_sha256': self.authority.compiler_sha256}
            report = validate_trusted_receipt(raw, list(argv), cwd, compiler, selected_rows)
            _require_matching_held_inputs(before, selected_rows[0]['path'], report)
            self.authority.check_current()
            record.update(status='trusted_compiler_receipt_retained',
                execution_independently_authenticated=True, seal=seal,
                before_snapshot_matches_compiler_held_inputs=True,
                receipt_sha256=hashlib.sha256(raw).hexdigest(), structural_report=report)
            return record
        except (ValueError, OSError, UnicodeError) as error:
            record.update(status='execution_or_observation_refused', refusal=str(error)[:1024])
            return record
        finally:
            raw_record = encode(record)
            with (destination / 'execution.json').open('xb') as stream:
                stream.write(raw_record)
            self.records.append({'request': identifier,
                'receipt_sha256': hashlib.sha256(raw_record).hexdigest(), 'status': record['status']})

    def __call__(self, arguments):
        record = self.execute(arguments)
        # Agent can read this response, but cannot write the private runtime or
        # runner receipt. It is never accepted back as a completion proof.
        text = encode({'request': record['request'], 'status': record['status'],
            'exit_code': record['trusted_exit_code'], 'receipt_sha256': record.get('receipt_sha256')}).decode()
        return {'success': record['status'] == 'trusted_compiler_receipt_retained',
                'contentItems': [{'type': 'inputText', 'text': text}]}

    def close(self):
        if self.root_fd is not None:
            os.close(self.root_fd)
            self.root_fd = None

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()


def validate_trusted_receipt(raw, argv, cwd, compiler, selected):
    values = retained.options(argv)
    if values is None:
        raise Refusal('trusted receipt selector differs')
    version, repeat_digest, inventories = retained.validate_structure(raw, values, selected)
    return {'schema': 'semaprax.trusted-receipt-structure.v1',
        'status': 'structurally_valid_compiler_report',
        'compiler_package_version_reported': version,
        'compiler_reported_held_input_closure_complete': True,
        'compiler_reported_same_revision_repeat_sha256': repeat_digest,
        'semantic_replay_performed_by_host': False,
        'independent_execution_proof': None, 'input_closure_complete': False,
        'exact_compiler_input_binding': False, 'generated_source_classification': None,
        'authored_token_subtraction': None, 'ratio_eligible': False,
        'actual_billed_usd': None, 'fixed_context_tokens': None,
        'inventories': inventories}


def _trial_root(authority, configuration, arm, candidate):
    """Check the selected arm before creating evidence or starting a runtime."""
    if (type(arm) is not str or arm not in configuration['arms']
            or configuration['runtime_contracts_sha256'][arm] != authority.contract_sha256):
        raise Refusal('shared-runtime trial arm/contract differs')
    # Require the declared spelling, without resolving links or collapsing '..'.
    # Pass a held path to the broker, never a caller-controlled path-like object.
    root = authority.workspace_root
    if os.fspath(candidate) != str(root):
        raise Refusal('candidate must be the fixed qualified workspace root')
    authority.authorize_cwd(str(root))
    return root


def run_shared_trial(authority, configuration, arm, prompt, candidate, evidence):
    """Explicit new backend entry; callers retain old codex-exec unless selected.

    Both arms use the exact matched configuration. SEM alone receives the codec
    tool, as declared in that configuration. No usage/billing baseline is retargeted.
    """
    from compiler_shared_runtime import Session, matched_configuration
    configuration = matched_configuration(configuration)
    require_authority(authority)
    candidate = _trial_root(authority, configuration, arm, candidate)
    authority.check_private_path(evidence)
    evidence.mkdir()
    with Session(authority, evidence / 'runtime', configuration) as session:
        thread = session.start_thread(arm)
        if arm == 'semaprax':
            with ExecuteBroker(session, candidate, evidence / 'compiler') as broker:
                result = session.run_turn(prompt, broker)
                result['compiler_requests'] = list(broker.records)
        else:
            result = session.run_turn(prompt, None)
            result['compiler_requests'] = []
        result['thread_start_binding'] = {
            'cwd': thread['cwd'], 'sandbox': thread['sandbox'],
            'runtimeWorkspaceRoots': thread['runtimeWorkspaceRoots'],
            'model': thread['model'], 'reasoningEffort': thread['reasoningEffort']}
    # Publish trial success only after the runner-owned runtime group settles.
    result['runtime_server_group_settled'] = True
    raw = encode(result)
    with (evidence / 'result.json').open('xb') as stream:
        stream.write(raw)
    return result
