"""Model an injected deadline at every point of one finished schedule.

This is fault injection on a model. Pure CPU tasks admit no live deadline, so
nothing here describes a native run, and no task, clock or provider runs.

A deadline may fall after ``open``, after a dispatch or after a settlement,
up to the point before ``join``. A ``cancel`` or ``drain`` that the queue
records at once belongs to the event before it, so no deadline separates them.

At the deadline all pending work is cancelled. Tasks that already started
settle in their recorded order with their recorded results. The scope then
joins, cleans up each settled task once in reverse settlement order and
closes, as the replay orders those events.

The outcome is fixed at the deadline and nothing later replaces it:

- ``failure`` if a failure had settled, selecting the earliest source index
  among the failures settled by then;
- ``success`` if every task had settled without failure;
- ``timeout`` otherwise, even if a task still running fails afterwards.
"""

import hashlib
import json

MAX_TASKS = 32
SCOPE_SLOT = -1
FIELDS = 8
SETTLEMENTS = ("success", "failure")
ATTACHED = ("cancel", "drain")
CHECKS = ("no_dispatch_after_deadline", "every_started_task_settled_before_join",
          "cleanup_once_in_reverse_settlement_order", "no_callback_after_return",
          "no_orphan_tasks", "sticky_selection", "distinct_placements",
          "settled_schedule_keeps_result")


def _outcome(kind, task=None):
    return dict(kind=kind, task=task) if kind == "failure" else dict(kind=kind)


def _bits(mask):
    return [index for index in range(mask.bit_length()) if mask >> index & 1]


def _load(events):
    """Return the events as lists, the task count and the position of join."""
    if not isinstance(events, (list, tuple)) or not events:
        raise ValueError("events must be a non-empty list")
    events = [list(event) for event in events]
    for position, event in enumerate(events):
        if len(event) != FIELDS or event[0] != position or type(event[1]) is not str:
            raise ValueError(f"event {position}: not a replay event")
    if events[0][1] != "open" or events[-1][1] != "close":
        raise ValueError("events must be one finished schedule from open to close")
    count = events[0][7]
    if type(count) is not int or not 1 <= count <= MAX_TASKS:
        raise ValueError(f"schedule must have 1..{MAX_TASKS} tasks")
    if events[0][4] != (1 << count) - 1:
        raise ValueError("event 0: pending must hold every task")
    joins = [position for position, event in enumerate(events) if event[1] == "join"]
    if len(joins) != 1:
        raise ValueError("events must hold exactly one join")
    return events, count, joins[0]


def _tail(pending, draining, results, settled):
    """Decisions from the deadline to close, as ``[kind, slot]`` pairs."""
    tail = [["timeout", SCOPE_SLOT]]
    if pending:
        tail.append(["cancel", SCOPE_SLOT])
    tail.extend([results[task], task] for task in draining)
    tail.append(["join", SCOPE_SLOT])
    tail.extend(["cleanup", task] for task in reversed([*settled, *draining]))
    tail.append(["close", SCOPE_SLOT])
    return tail


def _check(count, prefix, tail, cancelled, outcome, passed):
    """Scan one whole alternative and clear every check it breaks."""
    started, settled, cleaned, failed_before = [], [], [], []
    deadline = joined = closed = False
    settled_before = 0
    for kind, slot in (*prefix, *tail):
        if closed or joined and kind in ("dispatch", *SETTLEMENTS):
            passed["no_callback_after_return"] = False
        if kind == "timeout":
            deadline = True
            settled_before = len(settled)
        elif kind == "dispatch":
            started.append(slot)
            if deadline:
                passed["no_dispatch_after_deadline"] = False
        elif kind in SETTLEMENTS:
            settled.append(slot)
            if kind == "failure" and not deadline:
                failed_before.append(slot)
        elif kind == "join":
            joined = True
            if sorted(started) != sorted(settled) or len(set(started)) != len(started):
                passed["every_started_task_settled_before_join"] = False
        elif kind == "cleanup":
            cleaned.append(slot)
        elif kind == "close":
            closed = True
    if not closed or cleaned != settled[::-1]:
        passed["cleanup_once_in_reverse_settlement_order"] = False
    # Every task either started, and so settled, or was cancelled unstarted.
    if sorted([*started, *_bits(cancelled)]) != list(range(count)):
        passed["no_orphan_tasks"] = False
    expected = (_outcome("failure", min(failed_before)) if failed_before else
                _outcome("success") if settled_before == count else
                _outcome("timeout"))
    if outcome != expected:
        passed["sticky_selection"] = False


def race(events):
    """Place a deadline at every point of one replay-verified finished schedule.

    ``events`` must already have passed ``replay``; only its shape is checked
    here. Raises ValueError for another shape or for more than 32 tasks.
    Returns deterministic, JSON-serializable data.
    """
    events, count, join = _load(events)
    results = {event[2]: event[1] for event in events[:join] if event[1] in SETTLEMENTS}
    order = [event[2] for event in events[:join] if event[1] in SETTLEMENTS]
    limit = events[join][7]
    baseline = _outcome("failure", limit) if limit < count else _outcome("success")

    passed = dict.fromkeys(CHECKS, True)
    counts = dict(failure=0, success=0, timeout=0)
    divergent = dict(timeout_replaces_result=0, later_failure_selected=0)
    alternatives, states = [], set()
    witness = None
    witness_selects = False
    active, settled, failed = [], [], []
    cancelled = 0

    for position in range(join):
        _, kind, slot = events[position][:3]
        if kind == "dispatch":
            active.append(slot)
        elif kind in SETTLEMENTS:
            if slot not in active:
                raise ValueError(f"event {position}: settles a task that is not running")
            active.remove(slot)
            settled.append(slot)
            if kind == "failure":
                failed.append(slot)
        elif kind == "cancel":
            # Preserve unstarted tasks removed by a failure before the timer.
            cancelled |= events[position][4] & ~events[position + 1][4]
        elif kind not in ATTACHED and position:
            raise ValueError(f"event {position}: unexpected {kind} before join")
        if events[position + 1][1] in ATTACHED:
            continue

        # The next event records the queue as this one left it.
        pending = events[position + 1][4]
        draining = [task for task in order[len(settled):] if task in active]
        if len(draining) != len(active):
            raise ValueError(f"event {position}: a running task never settles")
        outcome = (_outcome("failure", min(failed)) if failed else
                   _outcome("success") if not pending and not active else
                   _outcome("timeout"))
        tail = _tail(pending, draining, results, settled)
        prefix = [event[1:3] for event in events[:position + 1]]
        _check(count, prefix, tail, pending | cancelled, outcome, passed)
        states.add((pending, tuple(sorted(active)), tuple(settled)))
        counts[outcome["kind"]] += 1
        alternatives.append([position, outcome["kind"], outcome.get("task", SCOPE_SLOT),
                             pending, tail])

        if outcome == baseline:
            continue
        selects = outcome["kind"] == "failure"
        divergent["later_failure_selected" if selects else "timeout_replaces_result"] += 1
        # Prefer a deadline that selects another failure over a plain timeout.
        if witness is None or selects and not witness_selects:
            witness_selects = selects
            witness = dict(
                after_sequence=position, after_kind=kind, after_slot=slot,
                outcome=outcome, baseline=baseline,
                selected_failure=outcome.get("task"),
                baseline_failure=baseline.get("task"),
                failures_observed=list(failed),
                failures_after_deadline=[task for task in draining
                                         if results[task] == "failure"],
                running_at_deadline=sorted(active),
                cancelled_at_deadline=_bits(pending))

    if active or len(states) != len(alternatives):
        passed["distinct_placements"] = False
    # A deadline after the last settlement cannot change the result.
    if not alternatives or alternatives[-1][1:3] != [baseline["kind"],
                                                    baseline.get("task", SCOPE_SLOT)]:
        passed["settled_schedule_keeps_result"] = False

    encoded = json.dumps([events, alternatives], separators=(",", ":")).encode()
    return dict(
        schema="semaprax.task-schedule-deadlines.v1",
        evidence="injected model deadlines; no task, clock or provider ran",
        tasks=count, baseline=baseline, races=len(alternatives), outcomes=counts,
        divergent=dict(divergent, total=sum(divergent.values())),
        assertions=dict(passed, holds=all(passed.values())),
        alternatives_sha256=hashlib.sha256(encoded).hexdigest(),
        alternatives_bytes=len(encoded),
        witness=witness)
