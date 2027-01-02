"""Bounded, tenant-isolated task lifecycle for the checked agent (#3976).

This module owns admission, budgets, state and cancellation. It holds no
credentials and performs no I/O: the caller authenticates the tenant, and the
injected executor owns model, compiler and program authority.
"""

import collections
import json
import re
import threading
import uuid

import model

MAX_TOKENS = 64
MESSAGE_ID = re.compile(r"[A-Za-z0-9_-]{1,64}")

SUBMITTED = "TASK_STATE_SUBMITTED"
WORKING = "TASK_STATE_WORKING"
COMPLETED = "TASK_STATE_COMPLETED"
FAILED = "TASK_STATE_FAILED"
CANCELED = "TASK_STATE_CANCELED"
TERMINAL = frozenset((COMPLETED, FAILED, CANCELED))
OUTCOMES = frozenset(("success", "diagnostic", "runtime_failure"))


class Problem(Exception):
    """A refusal with an HTTP status and a fixed code, never request content."""

    def __init__(self, status, code):
        super().__init__(code)
        self.status = status
        self.code = code


class _Task:
    def __init__(self, tenant, prompt, max_tokens):
        self.id = uuid.uuid4().hex
        self.context_id = uuid.uuid4().hex
        self.tenant = tenant
        self.prompt = prompt
        self.max_tokens = max_tokens
        self.state = SUBMITTED
        self.cancel = threading.Event()
        self.error = None
        self.receipt = None  # JSON text, so no caller can mutate stored evidence.

    def view(self):
        task = {
            "id": self.id,
            "contextId": self.context_id,
            "status": {"state": self.state},
        }
        if self.error:
            task["status"]["message"] = {
                "messageId": self.id + "-error", "role": "ROLE_AGENT",
                "parts": [{"text": self.error}],
            }
        if self.receipt is not None:
            task["artifacts"] = [
                {
                    "artifactId": self.id + "-receipt",
                    "parts": [{"data": json.loads(self.receipt)}],
                }
            ]
        return task


def _require(condition):
    if not condition:
        raise Problem(400, "invalid_request")


def _keys(value, required, optional=()):
    """Require a plain object holding exactly the admitted fields."""
    _require(type(value) is dict)
    _require(set(required) <= set(value) <= set(required) | set(optional))


def _parse(body):
    """Return (message id, prompt, max tokens, return immediately) or refuse."""
    _keys(body, ("message",), ("configuration",))
    message = body["message"]
    _keys(message, ("messageId", "role", "parts", "metadata"))
    message_id = message["messageId"]
    _require(type(message_id) is str and MESSAGE_ID.fullmatch(message_id))
    _require(message["role"] == "ROLE_USER")

    parts = message["parts"]
    _require(type(parts) is list and len(parts) == 1)
    _keys(parts[0], ("text",))
    prompt = parts[0]["text"]
    _require(model.admissible(prompt))

    metadata = message["metadata"]
    _keys(metadata, ("maxTokens", "allowRun"))
    max_tokens = metadata["maxTokens"]
    # Exact type checks: bool is an int subclass, and 1 == True.
    _require(type(max_tokens) is int and 1 <= max_tokens <= MAX_TOKENS)
    _require(metadata["allowRun"] is True)

    configuration = body.get("configuration", {})
    _keys(configuration, (), ("returnImmediately",))
    immediate = configuration.get("returnImmediately", False)
    _require(type(immediate) is bool)
    return message_id, prompt, max_tokens, immediate


class Tasks:
    """Admit, run and cancel tasks.

    `capacity` bounds tasks over the lifetime of this object, across all
    tenants; nothing is evicted. Each tenant may reserve at most four tasks. `quota` bounds the model tokens each tenant
    may reserve. Reservations are never refunded, even on cancellation.
    """

    def __init__(self, execute, *, quota=256, capacity=32, workers=1):
        for limit in (quota, capacity, workers):
            if type(limit) is not int or limit < 1:
                raise ValueError("limits must be positive integers")
        self._execute = execute
        self._quota = quota
        self._capacity = capacity
        self._changed = threading.Condition()
        self._tasks = {}
        self._messages = set()
        self._reserved = collections.Counter()
        self._counts = collections.Counter()
        self._queue = collections.deque()
        self._closed = False
        # Non-daemon: interpreter exit must not abandon an executor's children.
        self._workers = [
            threading.Thread(target=self._work, name=f"checked-agent-{index}")
            for index in range(workers)
        ]
        for worker in self._workers:
            worker.start()

    def send(self, tenant, body):
        """Admit one task; wait for a terminal state unless told otherwise."""
        message_id, prompt, max_tokens, immediate = _parse(body)
        with self._changed:
            if self._closed:
                raise Problem(503, "closed")
            if (tenant, message_id) in self._messages:
                raise Problem(409, "duplicate_message")
            if len(self._tasks) >= self._capacity or self._counts[tenant] >= 4:
                raise Problem(429, "capacity_exhausted")
            if self._reserved[tenant] + max_tokens > self._quota:
                raise Problem(429, "quota_exhausted")
            task = _Task(tenant, prompt, max_tokens)
            self._messages.add((tenant, message_id))
            self._counts[tenant] += 1
            self._reserved[tenant] += max_tokens
            self._tasks[task.id] = task
            self._queue.append(task)
            self._changed.notify_all()
            if not immediate:
                self._changed.wait_for(lambda: task.state in TERMINAL)
            return task.view()

    def get(self, tenant, id):
        with self._changed:
            return self._find(tenant, id).view()

    def cancel(self, tenant, id):
        """Cancel and wait for the worker to reclaim its child.

        A queued task is canceled at once. A running task stays WORKING until
        its executor exits. Terminal tasks cannot be canceled.
        """
        with self._changed:
            task = self._find(tenant, id)
            if task.state in TERMINAL:
                raise Problem(409, "task_not_cancelable")
            self._cancel(task)
            self._changed.wait_for(lambda: task.state in TERMINAL)
            return task.view()

    def close(self):
        """Refuse new tasks, cancel outstanding ones and wait for workers."""
        with self._changed:
            self._closed = True
            for task in self._tasks.values():
                self._cancel(task)
            self._changed.notify_all()
        for worker in self._workers:
            worker.join()

    def _find(self, tenant, id):
        task = self._tasks.get(id) if type(id) is str else None
        # Another tenant's task is indistinguishable from a missing one.
        if task is None or task.tenant != tenant:
            raise Problem(404, "not_found")
        return task

    def _cancel(self, task):
        """Caller holds the lock."""
        if task.state in TERMINAL:
            return
        task.cancel.set()
        if task.state == SUBMITTED:
            self._queue.remove(task)
            task.state = CANCELED
            self._changed.notify_all()

    def _work(self):
        while True:
            with self._changed:
                self._changed.wait_for(lambda: self._queue or self._closed)
                if not self._queue:
                    return
                task = self._queue.popleft()
                task.state = WORKING
            try:
                state, receipt = self._run(task)
                error = "execution_failed" if state == FAILED and receipt is None else None
            except model.BudgetExceeded:
                state, receipt, error = FAILED, None, "model_budget_exhausted"
            with self._changed:
                task.error = None if task.cancel.is_set() else error
                task.receipt = None if task.cancel.is_set() else receipt
                task.state = CANCELED if task.cancel.is_set() else state
                self._changed.notify_all()

    def _run(self, task):
        """Run the executor outside the lock; return (state, receipt JSON)."""
        try:
            receipt = self._execute(
                task.tenant, task.id, task.prompt, task.max_tokens, task.cancel
            )
            if type(receipt) is not dict or receipt.get("taskId") != task.id:
                return FAILED, None
            outcome = receipt.get("outcome")
            if outcome not in OUTCOMES:
                return FAILED, None
            encoded = json.dumps(receipt, allow_nan=False)
            return (COMPLETED if outcome == "success" else FAILED), encoded
        except model.BudgetExceeded:
            raise
        except BaseException:
            # Even SystemExit must not kill the worker and strand waiters.
            # Details stay private: they may quote model text or host paths.
            return FAILED, None
