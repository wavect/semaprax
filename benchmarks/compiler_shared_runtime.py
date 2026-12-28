"""Opt-in shared-runtime transport v1; never a replacement for codex-exec v1.

Only an admitted enforcement authority may launch this runner-private connection.
No nonce, profile name, schema, static hash or caller dictionary grants admission.
"""
from __future__ import annotations
import base64
from contextlib import contextmanager
import hashlib
import os
from pathlib import Path
import selectors
import select
import signal
import subprocess
import time
import uuid

from compiler_runtime_protocol import Protocol, Refusal, closed, decode, encode, MAX_FRAME

BACKEND = 'semaprax.shared-runtime-compiler.v1'
TOOL = 'semaprax_retained_codec'
MAX_MESSAGES = 20000
MAX_TRANSCRIPT = 32 * 1024 * 1024
MAX_STDERR = 1024 * 1024


def matched_configuration(value):
    closed(value, ['backend', 'model', 'effort', 'arms', 'runtime_contracts_sha256',
                   'runtime_sha256', 'compiler_sha256', 'compiler_tool_arms', 'allow_model_fallback'])
    if (value['backend'] != BACKEND or value['arms'] != ['semaprax', 'typescript']
            or value['compiler_tool_arms'] != ['semaprax']
            or value['allow_model_fallback'] is not False
            or type(value['model']) is not str or not 1 <= len(value['model']) <= 128
            or value['effort'] not in ['low', 'medium', 'high', 'xhigh', 'max', 'ultra']):
        raise Refusal('shared-runtime matched configuration differs')
    contracts = closed(value['runtime_contracts_sha256'], ['semaprax', 'typescript'])
    for digest in [*contracts.values(), value['runtime_sha256'], value['compiler_sha256']]:
        if type(digest) is not str or len(digest) != 64 or any(c not in '0123456789abcdef' for c in digest):
            raise Refusal('shared-runtime artifact/contract digest differs')
    # Each trial root requires its own contract. Distinct digests alone
    # establish neither root separation nor equivalent effective authority.
    if contracts['semaprax'] == contracts['typescript']:
        raise Refusal('distinct trial contracts required')
    return decode(encode(value))


def fixed_policy(authority):
    policy = decode(encode(dict(authority.sandbox_policy)))
    expected = {'type': 'workspaceWrite', 'writableRoots': [str(authority.workspace_root)],
        'networkAccess': False, 'excludeSlashTmp': True, 'excludeTmpdirEnvVar': True}
    if policy != expected:
        raise Refusal('unsupported shared-runtime policy scope')
    return policy


def require_authority(authority):
    try:
        from compiler_execution_authority import ExecutionAuthority
    except ImportError as error:
        raise Refusal('qualified runtime enforcement implementation unavailable') from error
    if type(authority) is not ExecutionAuthority:
        raise Refusal('qualified runtime enforcement authority unavailable')
    authority.check_current()


class Session:
    # Dispatch is synchronous and may recursively issue a compiler request.
    # A nested operation can shorten the outer wait but never restart it.
    _deadline = None

    @contextmanager
    def _within(self, seconds):
        outer = self._deadline
        end = time.monotonic() + seconds
        self._deadline = end if outer is None else min(outer, end)
        try:
            self._remaining()
            yield self._deadline
        finally:
            self._deadline = outer

    def _remaining(self, deadline=None):
        if self._deadline is not None:
            deadline = self._deadline if deadline is None else min(deadline, self._deadline)
        if deadline is None:
            return float('inf')
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise Refusal('runtime response timeout')
        return remaining

    def __init__(self, authority, evidence: Path, configuration):
        require_authority(authority)
        self.authority = authority
        self.config = matched_configuration(configuration)
        if (authority.contract_sha256 not in self.config['runtime_contracts_sha256'].values()
                or authority.runtime_sha256 != self.config['runtime_sha256']
                or authority.compiler_sha256 != self.config['compiler_sha256']):
            raise Refusal('configuration and authority artifacts/contracts differ')
        fixed_policy(authority)
        authority.check_private_path(evidence)
        self.protocol = Protocol()
        self.sequence = 0
        self.pending = set()
        self.responses = {}
        self.events = []
        self.command = None
        self.handler = None
        self.declared_tools = None
        self.deferred_requests = []
        self.server_ids = set()
        self.call_ids = set()
        self.messages = 0
        self.total = 0
        self.stderr_bytes = 0
        self.buffer = bytearray()
        self.thread_id = None
        self.turn_id = None
        self.closed = False
        self.initialized = False
        self.process = None
        evidence.mkdir()  # exclusive; no existing evidence reused
        self.transcript = (evidence / 'runtime.jsonl').open('xb')
        self.stderr = (evidence / 'runtime.stderr').open('xb')
        self.selector = selectors.DefaultSelector()
        try:
            authority.check_current()
            self.process = subprocess.Popen(list(authority.server_argv),
                cwd=authority.server_cwd, env=dict(authority.server_env),
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                close_fds=True, start_new_session=True)
            os.set_blocking(self.process.stdin.fileno(), False)
            for pipe in [self.process.stdout, self.process.stderr]:
                os.set_blocking(pipe.fileno(), False)
                self.selector.register(pipe, selectors.EVENT_READ)
            request = {'method': 'initialize', 'id': 1, 'params': {
                'clientInfo': {'name': 'semaprax-matched-runtime', 'version': '1'},
                'capabilities': {'experimentalApi': True, 'requestAttestation': False}}}
            self.protocol.validate('initialize_request', request)
            self.protocol.validate('initialize_result', self.request('initialize', request['params'], 20))
            self.send({'method': 'initialized'})
            self.initialized = True
        except BaseException:
            self.close()
            raise

    def send(self, message):
        if self.closed or self.process is None or self.process.poll() is not None:
            raise Refusal('runtime connection is not live')
        deadline = time.monotonic() + 10
        raw = encode(message)
        position = 0
        while position < len(raw):
            wait = min(0.2, self._remaining(deadline))
            _, ready, _ = select.select([], [self.process.stdin], [], wait)
            self._remaining(deadline)
            if ready:
                try:
                    position += os.write(self.process.stdin.fileno(), raw[position:])
                except BlockingIOError:
                    pass
        self._remaining(deadline)

    def _record(self, raw):
        self.total += len(raw)
        self.messages += 1
        if self.total > MAX_TRANSCRIPT or self.messages > MAX_MESSAGES:
            raise Refusal('runtime transcript exceeds bound')
        self.transcript.write(raw)
        self.transcript.flush()

    def _next(self, deadline):
        while True:
            self._remaining(deadline)
            newline = self.buffer.find(b'\n')
            if newline >= 0:
                raw = bytes(self.buffer[:newline + 1])
                del self.buffer[:newline + 1]
                self._record(raw)
                message = decode(raw)
                self._remaining(deadline)
                return message
            if len(self.buffer) > MAX_FRAME:
                raise Refusal('runtime frame exceeds bound')
            ready = self.selector.select(min(self._remaining(deadline), 0.2))
            for key, _ in ready:
                self._remaining(deadline)
                raw = os.read(key.fd, 65536)
                if not raw:
                    self.selector.unregister(key.fileobj)
                    if key.fileobj is self.process.stdout:
                        raise Refusal('runtime EOF before complete response')
                elif key.fileobj is self.process.stdout:
                    self.buffer.extend(raw)
                else:
                    self.stderr_bytes += len(raw)
                    if self.stderr_bytes > MAX_STDERR:
                        raise Refusal('runtime stderr exceeds bound')
                    self.stderr.write(raw)
                    self.stderr.flush()

    def _dispatch(self, message):
        self._remaining()
        if type(message) is not dict:
            raise Refusal('runtime message is not an object')
        if 'method' in message:
            if 'id' in message:
                self.protocol.validate('server_request', message)
                identifier = message['id']
                if type(identifier) not in (int, str) or identifier in self.server_ids:
                    raise Refusal('duplicate runtime server request')
                self.server_ids.add(identifier)
                if message['method'] != 'item/tool/call' or self.handler is None:
                    # Never approve permission, shell, file, network or auth requests.
                    raise Refusal('runtime requested unavailable authority')
                params = message['params']
                if self.turn_id is None:
                    if len(self.deferred_requests) >= 8:
                        raise Refusal('early runtime tool queue exceeds bound')
                    self.deferred_requests.append(message)
                    return
                if params['callId'] in self.call_ids:
                    raise Refusal('replayed runtime compiler call')
                self.call_ids.add(params['callId'])
                if (params['threadId'] != self.thread_id or params['turnId'] != self.turn_id
                        or params['tool'] != TOOL or params.get('namespace') is not None):
                    raise Refusal('foreign compiler tool call')
                self._remaining()
                result = self.handler(params['arguments'])
                self._remaining()
                self.protocol.validate('tool_result', result)
                self.send({'id': message['id'], 'result': result})
            else:
                self.protocol.validate('notification', message)
                if message['method'] == 'command/exec/outputDelta':
                    self._command_delta(message['params'])
                else:
                    # Kept verbatim for the versioned campaign trace, never as
                    # compiler origin/status or policy/environment authority.
                    if len(self.events) >= 20000:
                        raise Refusal('runtime event queue exceeds bound')
                    self.events.append(message)
            return
        closed(message, ['id'], ['result', 'error'])
        if (type(message['id']) is not int or message['id'] not in self.pending
                or message['id'] in self.responses
                or ('result' in message) == ('error' in message)):
            raise Refusal('foreign, duplicate or malformed runtime response')
        self.responses[message['id']] = message

    def _authorize_parameters(self, method, params):
        """Closed invocation scope in addition to installed-schema compatibility."""
        policy = fixed_policy(self.authority)
        root = str(self.authority.workspace_root)
        if method == 'initialize':
            if self.sequence != 0:
                raise Refusal('runtime connection was already initialized')
            return
        if method == 'thread/start':
            if (params.get('cwd') != root or params.get('runtimeWorkspaceRoots') != [root]
                    or params.get('environments') != [] or params.get('sandbox') != 'workspace-write'
                    or params.get('approvalPolicy') != 'never'
                    or params.get('model') != self.config['model']
                    or params.get('allowProviderModelFallback') is not False
                    or params.get('config') != {'model_reasoning_effort': self.config['effort']}
                    or self.declared_tools is None or params.get('dynamicTools') != self.declared_tools):
                raise Refusal('thread authority differs from matched configuration')
            if set(params) != {'cwd', 'runtimeWorkspaceRoots', 'environments', 'sandbox',
                    'approvalPolicy', 'model', 'allowProviderModelFallback', 'config', 'dynamicTools'}:
                raise Refusal('unadmitted thread configuration')
            return
        if method == 'turn/start':
            if (params.get('sandboxPolicy') != policy or params.get('cwd') != root
                    or params.get('runtimeWorkspaceRoots') != [root] or params.get('environments') != []
                    or params.get('approvalPolicy') != 'never' or params.get('threadId') != self.thread_id
                    or params.get('model') != self.config['model'] or params.get('effort') != self.config['effort']
                    or set(params) != {'sandboxPolicy', 'cwd', 'runtimeWorkspaceRoots', 'environments',
                        'approvalPolicy', 'threadId', 'model', 'effort', 'input'}):
                raise Refusal('turn authority differs from matched configuration')
            return
        if method == 'command/exec':
            from compiler_retained_receipt import options
            argv = params.get('command')
            if (type(argv) is not list or len(argv) > 35 or len(argv) < 4
                    or any(type(arg) is not str or '\0' in arg for arg in argv)
                    or argv[0] != str(self.authority.compiler_binary)
                    or argv[-2] != '--receipt-stdout-seal' or argv.count('--receipt-stdout-seal') != 1
                    or len(argv[-1]) != 64 or any(c not in '0123456789abcdef' for c in argv[-1])
                    or options(argv[1:-2]) is None):
                raise Refusal('compiler command is not the closed retained invocation')
            if (params.get('sandboxPolicy') != policy or params.get('cwd') != root
                    or params.get('env') != dict(self.authority.command_env)
                    or params.get('tty') is not False or params.get('streamStdin') is not False
                    or params.get('streamStdoutStderr') is not True or params.get('outputBytesCap') != 513
                    or type(params.get('timeoutMs')) is not int or not 0 < params['timeoutMs'] <= 60000
                    or self.command is None or params.get('processId') != self.command['process_id']
                    or set(params) != {'command', 'sandboxPolicy', 'cwd', 'env', 'tty', 'streamStdin',
                        'streamStdoutStderr', 'outputBytesCap', 'timeoutMs', 'processId'}):
                raise Refusal('compiler execution authority differs')
            return
        raise Refusal('unsupported shared-runtime operation')

    def request(self, method, params, timeout):
        if type(timeout) not in (int, float) or not 0 < timeout <= 1800 or len(self.pending) >= 8:
            raise Refusal('runtime request bound differs')
        with self._within(timeout) as deadline:
            return self._request(method, params, deadline)

    def _request(self, method, params, deadline):
        require_authority(self.authority)
        self._authorize_parameters(method, params)
        if method != 'initialize':
            self.protocol.validate(method, params)
        self.sequence += 1
        identifier = self.sequence
        self.pending.add(identifier)
        try:
            self._remaining()
            self.send({'method': method, 'id': identifier, 'params': params})
            while identifier not in self.responses:
                self._dispatch(self._next(deadline))
            self._remaining()
            reply = self.responses.pop(identifier)
            if 'error' in reply:
                raise Refusal('runtime refused request; no fallback execution')
            return reply['result']
        finally:
            self.responses.pop(identifier, None)
            self.pending.remove(identifier)

    def start_thread(self, arm):
        require_authority(self.authority)
        if (arm not in self.config['arms'] or self.thread_id is not None
                or self.config['runtime_contracts_sha256'][arm] != self.authority.contract_sha256):
            raise Refusal('shared-runtime arm/thread differs')
        tools = []
        if arm in self.config['compiler_tool_arms']:
            tools = [{'type': 'function', 'name': TOOL,
                'description': 'Run one retained-receipt codec through the trusted runner sandbox.',
                'inputSchema': {'type': 'object', 'properties': {
                    'cwd': {'type': 'string'}, 'argv': {'type': 'array', 'items': {'type': 'string'}}},
                    'required': ['cwd', 'argv'], 'additionalProperties': False}}]
        self.declared_tools = tools
        params = {'cwd': str(self.authority.workspace_root), 'model': self.config['model'],
            'sandbox': 'workspace-write', 'approvalPolicy': 'never',
            'runtimeWorkspaceRoots': [str(self.authority.workspace_root)],
            'environments': [], 'allowProviderModelFallback': False, 'dynamicTools': tools,
            'config': {'model_reasoning_effort': self.config['effort']}}
        result = self.protocol.validate('thread_start_result', self.request('thread/start', params, 20))
        if (result['cwd'] != str(self.authority.workspace_root)
                or result['runtimeWorkspaceRoots'] != [str(self.authority.workspace_root)]
                or result['sandbox'] != fixed_policy(self.authority)
                or result['approvalPolicy'] != 'never'
                or result['model'] != self.config['model']
                or result['reasoningEffort'] != self.config['effort']):
            raise Refusal('runtime effective thread binding differs')
        self.thread_id = result['thread']['id']
        return result

    def run_turn(self, prompt, handler, timeout=1800):
        if type(timeout) not in (int, float) or not 0 < timeout <= 1800:
            raise Refusal('runtime turn wall bound differs')
        with self._within(timeout) as deadline:
            return self._run_turn(prompt, handler, deadline)

    def _run_turn(self, prompt, handler, deadline):
        require_authority(self.authority)
        if self.thread_id is None or self.turn_id is not None:
            raise Refusal('runtime turn is not fresh')
        self.handler = handler
        params = {'threadId': self.thread_id, 'input': [{'type': 'text', 'text': prompt}],
            'cwd': str(self.authority.workspace_root),
            'runtimeWorkspaceRoots': [str(self.authority.workspace_root)],
            'environments': [], 'approvalPolicy': 'never',
            'sandboxPolicy': fixed_policy(self.authority),
            'model': self.config['model'], 'effort': self.config['effort']}
        result = self.protocol.validate('turn_start_result', self.request('turn/start', params, 20))
        self._remaining()
        self.turn_id = result['turn']['id']
        deferred, self.deferred_requests = self.deferred_requests, []
        for message in deferred:
            self.server_ids.remove(message['id'])
            self._dispatch(message)
        while True:
            self._remaining()
            for index, event in enumerate(self.events):
                if event['method'] == 'turn/completed':
                    params = event['params']
                    if params['threadId'] != self.thread_id or params['turn']['id'] != self.turn_id:
                        raise Refusal('foreign runtime turn completion')
                    self._remaining()
                    self.events.pop(index)
                    return {'backend': BACKEND, 'arm_configuration': self.config,
                            'thread_id': self.thread_id, 'turn': params['turn'],
                            'actual_billed_usd': None, 'ratio_eligible': False}
            self._dispatch(self._next(deadline))

    def _command_delta(self, value):
        # Shape was already checked against the exact installed notification schema.
        if self.command is None or value['processId'] != self.command['process_id']:
            raise Refusal('foreign command output')
        if value['capReached'] is not False:
            raise Refusal('compiler output was truncated')
        stream = value['stream']
        if stream not in ['stdout', 'stderr']:
            raise Refusal('unknown compiler output stream')
        try:
            raw = base64.b64decode(value['deltaBase64'], validate=True)
        except (ValueError, TypeError) as error:
            raise Refusal('malformed compiler output encoding') from error
        self.command[stream].extend(raw)
        if len(self.command[stream]) > 512:
            raise Refusal('compiler output exceeds trusted observation bound')

    def execute(self, argv, cwd, timeout=60):
        return self._execute_command(argv, cwd, timeout, None)

    def execute_owned(self, channel, argv, cwd, timeout=60):
        from compiler_executor_channel import CompletionChannel
        if (type(channel) is not CompletionChannel or channel._owner is not self
                or type(argv) is not tuple or type(cwd) is not str
                or type(timeout) not in (int, float) or not 0 < timeout <= 60):
            raise Refusal('compiler completion channel belongs to another session')
        return self._execute_command(argv, cwd, timeout, channel)

    def _execute_command(self, argv, cwd, timeout, channel):
        if type(timeout) not in (int, float) or not 0 < timeout <= 60 or self.command is not None:
            raise Refusal('nested or unbounded compiler execution')
        # Preserve the protocol's existing five seconds for settlement. The
        # enclosing turn bounds the whole interval including this allowance.
        with self._within(timeout + 5):
            return self._command_response(argv, cwd, timeout, channel)

    def _command_response(self, argv, cwd, timeout, channel):
        require_authority(self.authority)
        self.authority.authorize_cwd(cwd)
        argv = tuple(argv)
        if (not argv or argv[0] != str(self.authority.compiler_binary)
                or any(type(arg) is not str or '\0' in arg for arg in argv)):
            raise Refusal('compiler executable or argv differs')
        process_id = uuid.uuid4().hex
        self.command = {'process_id': process_id, 'stdout': bytearray(), 'stderr': bytearray()}
        params = {'command': list(argv), 'cwd': cwd, 'env': dict(self.authority.command_env),
            'sandboxPolicy': fixed_policy(self.authority),
            'processId': process_id, 'tty': False, 'streamStdin': False,
            'streamStdoutStderr': True, 'outputBytesCap': 513, 'timeoutMs': int(timeout * 1000)}
        ticket = None
        try:
            request_id = self.sequence + 1
            if channel is not None:
                ticket = channel._begin(self, argv, cwd, request_id, process_id)
            result = self.protocol.validate('command_result', self.request('command/exec', params, timeout + 5))
            if result['stdout'] != '' or result['stderr'] != '' or type(result['exitCode']) is not int:
                raise Refusal('streamed runtime completion differs')
            observed = {'request_id': request_id, 'process_id': process_id, 'exit_code': result['exitCode'],
                'stdout': bytes(self.command['stdout']), 'stderr': bytes(self.command['stderr']),
                'argv': tuple(argv), 'cwd': cwd,
                'runtime_contract_sha256': self.authority.contract_sha256}
            self._remaining()
            if channel is None:
                return observed
            self.command['completion'] = observed
            result_token = channel._complete(self, ticket)
            self._remaining()
            return result_token
        except BaseException:
            if channel is not None and ticket is not None:
                channel._abort(self, ticket)
            # A refused observation cannot become a success by accepting proxy
            # completion or retrying. Whole private runtime is terminated below.
            self.close()
            raise
        finally:
            self.command = None

    def close(self):
        if self.closed:
            return
        self.closed = True
        process = self.process
        settlement_error = None
        try:
            if process is not None:
                try:
                    os.killpg(process.pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
                try:
                    process.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    try:
                        os.killpg(process.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                    process.wait(timeout=2)
                # This proves only our server group. Qualified authority must
                # separately establish command-group/detached-child semantics.
                deadline = time.monotonic() + 2
                while True:
                    try:
                        os.killpg(process.pid, 0)
                    except ProcessLookupError:
                        break
                    if time.monotonic() >= deadline:
                        raise Refusal('runner-owned runtime group did not settle')
                    try:
                        os.killpg(process.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        break
                    time.sleep(0.01)
        except (OSError, subprocess.TimeoutExpired, Refusal) as error:
            settlement_error = Refusal('runner-owned runtime settlement refused')
            settlement_error.__cause__ = error
        finally:
            if process is not None:
                for pipe in [process.stdin, process.stdout, process.stderr]:
                    pipe.close()
            self.selector.close()
            self.transcript.close()
            self.stderr.close()
        if settlement_error is not None:
            raise settlement_error

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()
