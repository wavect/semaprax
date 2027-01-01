"""Replay one recorded native task-graph schedule without running any task.

Each event is ``[sequence, kind, slot, ready, pending, succeeded, active,
limit]``. The last five fields describe the queue before the event. The model
follows ``task_queue.c``: dispatch takes the lowest ready task, and a failure
below ``limit`` lowers it and is followed at once by ``cancel``. ``drain``
follows at once when a dispatch or cancel first leaves nothing pending.

A recording is data. Acceptance shows that the schedule is possible for the
given graph and worker count, not that it was recorded from a real run.
"""

MAX_TASKS = 32
MAX_WORKERS = 16
SCOPE_SLOT = -1
FIELDS = ("sequence", "kind", "slot", "ready", "pending", "succeeded",
          "active", "limit")


def _check_graph(dependencies, workers):
    if type(dependencies) is not list or not 1 <= len(dependencies) <= MAX_TASKS:
        raise ValueError(f"dependencies must list 1 to {MAX_TASKS} masks")
    for index, mask in enumerate(dependencies):
        if type(mask) is not int or not 0 <= mask < 1 << index:
            raise ValueError(f"dependencies[{index}] must name earlier tasks only")
    if type(workers) is not int or not 1 <= workers <= MAX_WORKERS:
        raise ValueError(f"workers must be between 1 and {MAX_WORKERS}")


class _Scope:
    """Queue state plus the one event, if any, that must come next."""

    def __init__(self, dependencies, workers):
        self.dependencies = dependencies
        self.workers = workers
        self.pending = (1 << len(dependencies)) - 1
        self.succeeded = 0
        self.limit = len(dependencies)
        self.active = set()
        self.started = []
        self.settled = []
        self.cleanup = []
        self.peak_active = 0
        self.drained = False
        self.forced = ("open", SCOPE_SLOT)

    def ready(self):
        return sum(
            1 << index
            for index, mask in enumerate(self.dependencies)
            if self.pending >> index & 1 and not mask & ~self.succeeded
        )

    def allowed(self):
        """Map each event kind that may come next to its permitted slots."""
        if self.forced:
            kind, slot = self.forced
            return {kind: {slot}}
        choices = {}
        ready = self.ready()
        if ready and len(self.active) < self.workers:
            choices["dispatch"] = {(ready & -ready).bit_length() - 1}
        if self.active:
            choices["success"] = choices["failure"] = self.active
        return choices

    def snapshot(self):
        return [self.ready(), self.pending, self.succeeded,
                len(self.active), self.limit]

    def apply(self, kind, slot):
        self.forced = None
        if kind == "dispatch":
            self.pending &= ~(1 << slot)
            self.active.add(slot)
            self.started.append(slot)
            self.peak_active = max(self.peak_active, len(self.active))
        elif kind in ("success", "failure"):
            self.active.remove(slot)
            self.settled.append(slot)
            if kind == "success":
                self.succeeded |= 1 << slot
            elif slot < self.limit:
                self.limit = slot
                self.forced = ("cancel", slot)
                return
        elif kind == "cancel":
            self.pending &= (1 << self.limit) - 1
        elif kind == "drain":
            self.drained = True
        elif kind == "cleanup":
            self.cleanup.append(slot)
        elif kind == "close":
            return

        if kind in ("join", "cleanup"):
            remaining = len(self.settled) - len(self.cleanup)
            self.forced = (("cleanup", self.settled[remaining - 1]) if remaining
                           else ("close", SCOPE_SLOT))
        elif not self.pending and not self.drained:
            self.forced = ("drain", SCOPE_SLOT)
        elif self.drained and not self.active:
            self.forced = ("join", SCOPE_SLOT)


def _check_event(scope, position, event):
    """Validate one event and return its kind and slot."""
    def reject(reason):
        raise ValueError(f"event {position}: {reason}")

    if type(event) is not list or len(event) != len(FIELDS):
        reject(f"expected a list of {len(FIELDS)} fields")
    for name, value in zip(FIELDS, event):
        expected_type = str if name == "kind" else int
        if type(value) is not expected_type:
            reject(f"{name} must be {expected_type.__name__}")
    sequence, kind, slot = event[:3]
    if sequence != position:
        reject("sequence is not contiguous")
    allowed = scope.allowed()
    if kind not in allowed:
        reject(f"kind must be one of: {', '.join(sorted(allowed))}")
    if slot not in allowed[kind]:
        slots = ", ".join(map(str, sorted(allowed[kind])))
        reject(f"{kind} slot must be one of: {slots}")
    for name, actual, expected in zip(FIELDS[3:], event[3:], scope.snapshot()):
        if actual != expected:
            reject(f"{name} must be {expected}")
    return kind, slot


def replay(dependencies: list[int], workers: int, events: list[list]) -> dict:
    """Check a complete schedule and return the outcome it determines.

    Raises ``ValueError``. A schedule error starts with ``event N:``, where N
    is the first divergent position, or ``len(events)`` for a truncated list.
    """
    _check_graph(dependencies, workers)
    if type(events) is not list:
        raise ValueError("events must be a list")
    scope = _Scope(dependencies, workers)
    closed = False
    for position, event in enumerate(events):
        if closed:
            raise ValueError(f"event {position}: unexpected event after close")
        kind, slot = _check_event(scope, position, event)
        scope.apply(kind, slot)
        closed = kind == "close"
    if not closed:
        raise ValueError(f"event {len(events)}: schedule ends before close")
    return {
        "first_failure": scope.limit,
        "started": scope.started,
        "settled": scope.settled,
        "cleanup": scope.cleanup,
        "peak_active": scope.peak_active,
    }
