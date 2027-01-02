"""Explore bounded schedules of one pure task graph without running any task.

Every schedule is generated from the queue rules and then checked by the
independent replay. Injected faults change only how a wrong implementation
would select the outcome of a valid schedule. Nothing here is evidence about
which schedules a native run took.

A generated schedule records `cancel` whenever a failure lowers the limit, even
if no pending task is dropped. It records `drain` directly after the dispatch
or cancel that leaves nothing pending.
"""

import hashlib
import json
from typing import NamedTuple

from replay import replay
from deadlines import race

MAX_TASKS = 32
MAX_WORKERS = 16
MAX_SCHEDULES = 4096
MAX_STEPS = 1_000_000
# Enough for every schedule of a reduced graph, which has at most two tasks.
REDUCED_SCHEDULES = 64
REDUCED_STEPS = 1000

# How a wrong implementation picks from the failures in settlement order.
SELECTORS = {
    "first_settled_failure": lambda failed: failed[0],
    "last_settled_failure": lambda failed: failed[-1],
}


class Problem(NamedTuple):
    dependencies: tuple
    workers: int
    failures: frozenset

    @property
    def count(self):
        return len(self.dependencies)

    @property
    def expected(self):
        """No task below the smallest failing index fails, so it always runs."""
        return min(self.failures, default=self.count)

    def describe(self):
        return dict(dependencies=list(self.dependencies), workers=self.workers,
                    failures=sorted(self.failures))


class State(NamedTuple):
    pending: int
    succeeded: int
    active: tuple  # Ascending task indices.
    limit: int
    settled: tuple  # Settlement order.
    events: tuple


def _integer(value, low, high, name):
    if type(value) is not int or not low <= value <= high:
        raise ValueError(f"{name} must be an integer in {low}..{high}")


def _problem(dependencies, workers, failures):
    if not isinstance(dependencies, (list, tuple)) or not 1 <= len(dependencies) <= MAX_TASKS:
        raise ValueError(f"dependencies must list 1..{MAX_TASKS} masks")
    for index, mask in enumerate(dependencies):
        _integer(mask, 0, (1 << index) - 1, f"dependencies[{index}]")
    _integer(workers, 1, MAX_WORKERS, "workers")
    if not isinstance(failures, (list, tuple)):
        raise ValueError("failures must be a list")
    for index in failures:
        _integer(index, 0, len(dependencies) - 1, "failure index")
    if len(set(failures)) != len(failures):
        raise ValueError("failures must be unique")
    return Problem(tuple(dependencies), workers, frozenset(failures))


def _ready(problem, state):
    return sum(1 << index for index, mask in enumerate(problem.dependencies)
               if state.pending >> index & 1 and not mask & ~state.succeeded)


def _record(problem, state, kind, slot=-1):
    event = (len(state.events), kind, slot, _ready(problem, state), state.pending,
             state.succeeded, len(state.active), state.limit)
    return state._replace(events=state.events + (event,))


def _start(problem):
    state = State((1 << problem.count) - 1, 0, (), problem.count, (), ())
    return _record(problem, state, "open")


def _options(problem, state):
    """Legal next decisions: the lowest ready task, then each settlement."""
    options = []
    ready = _ready(problem, state)
    if ready and len(state.active) < problem.workers:
        options.append(("dispatch", (ready & -ready).bit_length() - 1))
    options.extend(("settle", index) for index in state.active)
    return options


def _apply(problem, state, option):
    action, index = option
    had_pending = state.pending != 0
    if action == "dispatch":
        state = _record(problem, state, "dispatch", index)
        state = state._replace(pending=state.pending & ~(1 << index),
                               active=tuple(sorted((*state.active, index))))
    else:
        failed = index in problem.failures
        state = _record(problem, state, "failure" if failed else "success", index)
        state = state._replace(active=tuple(task for task in state.active if task != index),
                               settled=(*state.settled, index))
        if not failed:
            state = state._replace(succeeded=state.succeeded | 1 << index)
        elif index < state.limit:
            state = _record(problem, state._replace(limit=index), "cancel", index)
            state = state._replace(pending=state.pending & ((1 << index) - 1))
    if had_pending and not state.pending:
        state = _record(problem, state, "drain")
    return state


def _finish(problem, state):
    """Close a drained schedule and require the replay to agree with it."""
    if state.pending or state.active:
        raise RuntimeError("generated schedule stopped before it drained")
    state = _record(problem, state, "join")
    for index in reversed(state.settled):
        state = _record(problem, state, "cleanup", index)
    state = _record(problem, state, "close")
    events = [list(event) for event in state.events]
    try:
        report = replay(list(problem.dependencies), problem.workers, events)
    except ValueError as error:
        raise ValueError(f"replay rejected a generated schedule: {error}") from error
    settled = list(state.settled)
    if report["first_failure"] != problem.expected:
        raise ValueError("replay selected an unstable result")
    if sorted(report["started"]) != sorted(settled) or sorted(report["settled"]) != sorted(settled):
        raise ValueError("replay found a task that started without settling")
    if list(report["cleanup"]) != settled[::-1]:
        raise ValueError("replay found a wrong cleanup order")
    if report["peak_active"] > problem.workers:
        raise ValueError("replay exceeded the worker bound")
    return state, report["peak_active"]


def _run(problem, choose, max_steps):
    """Follow one policy to the end. Returns None if the steps run out."""
    state, steps = _start(problem), 0
    while options := _options(problem, state):
        if steps == max_steps:
            return None, steps
        state = _apply(problem, state, choose(state, options))
        steps += 1
    return state, steps


def _eager_lowest(_state, options):
    return options[0]


def _eager_highest(_state, options):
    return options[0] if options[0][0] == "dispatch" else options[-1]


def _serial(_state, options):
    return options[-1]


POLICIES = (("eager_lowest", _eager_lowest), ("eager_highest", _eager_highest),
            ("serial", _serial))


def _enumerate(problem, max_schedules, max_steps):
    """Take three contrasting schedules, then search depth first.

    The search visits every schedule unless a bound stops it. Near a bound it
    mostly varies late decisions, which is why the policies go first.
    """
    found, seen = [], set()
    steps = branches = repeated = 0
    stopped = None

    def keep(state, origin):
        seen.add(state.events)
        found.append((*_finish(problem, state), origin))

    for name, choose in POLICIES:
        if len(found) == max_schedules:
            break
        state, used = _run(problem, choose, max_steps - steps)
        steps += used
        if state is None:
            stopped = "max_steps"
            break
        if state.events not in seen:
            keep(state, name)

    stack = [_start(problem)]
    while stack and not stopped:
        options = _options(problem, stack[-1])
        if not options:
            if stack[-1].events in seen:
                repeated += 1
            elif len(found) == max_schedules:
                stopped = "max_schedules"
                break
            else:
                keep(stack[-1], "depth_first")
            stack.pop()
            continue
        if steps + len(options) > max_steps:
            stopped = "max_steps"
            break
        state = stack.pop()
        branches += len(options) > 1
        steps += len(options)
        stack.extend(_apply(problem, state, option) for option in reversed(options))
    return found, dict(
        schedules=len(found), steps=steps, branch_points=branches,
        policy_schedules_met_again=repeated, truncated=stopped is not None,
        stopped_by=stopped, unexplored_prefixes=len(stack))


def _failed(problem, state):
    return [index for index in state.settled if index in problem.failures]


def _wrong(problem, state, selector):
    """The index a faulty selector reports, or None when it is right."""
    failed = _failed(problem, state)
    selected = SELECTORS[selector](failed) if failed else problem.count
    return None if selected == problem.expected else selected


def _encode(events):
    return json.dumps(events, separators=(",", ":")).encode()


def _summary(problem, state, peak, origin):
    encoded = _encode(state.events)
    return dict(
        origin=origin, event_count=len(state.events), events_bytes=len(encoded),
        events_sha256=hashlib.sha256(encoded).hexdigest(),
        decisions=[[event[1], event[2]] for event in state.events
                   if event[1] in ("dispatch", "success", "failure")],
        first_failure=problem.expected, settled=list(state.settled), peak_active=peak)


def _exhibit(problem, state, selected):
    return dict(problem.describe(), events=[list(event) for event in state.events],
                expected_outcome=dict(kind="failure", task=problem.expected),
                faulty_outcome=selected)


def _rival(problem):
    """The smallest other failing task that no failing task precedes."""
    ancestors = []
    for mask in problem.dependencies:
        ancestors.append(mask)
        for index in range(len(ancestors) - 1):
            if mask >> index & 1:
                ancestors[-1] |= ancestors[index]
    failing = sum(1 << index for index in problem.failures)
    return next((index for index in sorted(problem.failures)
                 if index != problem.expected and not ancestors[index] & failing), None)


def _race(pair):
    """Hold both tasks until they overlap, then settle them in this order."""
    def choose(state, options):
        for index in pair:
            if index in state.settled:
                continue
            if pair[0] in state.settled or all(task in state.active for task in pair):
                return ("settle", index)
            break
        return next((option for option in options
                     if option[0] == "dispatch" or option[1] not in pair), options[0])
    return choose


def _project(problem, slots, workers):
    """Remove all other tasks and references to their now-fixed inputs."""
    masks = tuple(sum(1 << new for new, old in enumerate(slots)
                      if problem.dependencies[slot] & (1 << old)) for slot in slots)
    failures = frozenset(i for i, old in enumerate(slots) if old in problem.failures)
    return Problem(masks, workers, failures)


def _selection_fault(problem, selector):
    """Show a wrong selection on the given graph, then on a minimal one."""
    rival = _rival(problem) if problem.failures else None
    if rival is None or problem.workers == 1:
        reason = ("no_failure" if not problem.failures else
                  "one_worker_runs_in_index_order" if problem.workers == 1 else
                  "no_second_failure_can_start")
        return dict(status="impossible", reason=reason)
    first = problem.expected
    pair = (rival, first) if selector == "first_settled_failure" else (first, rival)
    state, steps = _run(problem, _race(pair), 2 * problem.count)
    state, _ = _finish(problem, state)
    selected = _wrong(problem, state, selector)
    if selected is None:
        raise RuntimeError(f"race policy did not expose {selector}")

    # Keep only the two racing tasks. Neither depends on the other, even
    # through removed tasks, so the reduction adds no false race.
    # A third, unrelated failing task can settle before either target.
    # Retain the actual erroneous choice and the correct one.
    slots = sorted((first, selected))
    reduced = _project(problem, slots, 2)
    schedules, coverage = _enumerate(reduced, REDUCED_SCHEDULES, REDUCED_STEPS)
    smallest = min((state for state, _, _ in schedules
                    if _wrong(reduced, state, selector) is not None),
                   key=lambda state: (len(state.events), state.events))
    single = Problem((0,), 2, frozenset((0,)))
    checks = []
    for change, variant in (
            ("remove_task_0", single), ("remove_task_1", single),
            ("task_0_succeeds", reduced._replace(failures=frozenset((1,)))),
            ("task_1_succeeds", reduced._replace(failures=frozenset((0,)))),
            ("one_worker", reduced._replace(workers=1))):
        others, bounds = _enumerate(variant, REDUCED_SCHEDULES, REDUCED_STEPS)
        checks.append(dict(
            change=change, schedules=len(others), truncated=bounds["truncated"],
            fault_remains=any(_wrong(variant, state, selector) is not None
                              for state, _, _ in others)))
    return dict(
        status="reproduced",
        original=dict(_exhibit(problem, state, dict(kind="failure", task=selected)),
                      construction_steps=steps),
        reduced=dict(
            _exhibit(reduced, smallest,
                     dict(kind="failure", task=_wrong(reduced, smallest, selector))),
            original_tasks=slots, coverage=coverage,
            shortest_for_reduced_graph=not coverage["truncated"],
            locally_minimal=not any(check["fault_remains"] or check["truncated"]
                                    for check in checks),
            minimality_checks=checks))


def explore(dependencies, workers, failures, max_schedules=64, max_steps=50000):
    """Explore one graph whose tasks in `failures` fail whenever they run.

    Raises ValueError for invalid arguments or if the replay rejects a
    generated schedule. Returns deterministic, JSON-serializable data.
    """
    problem = _problem(dependencies, workers, failures)
    _integer(max_schedules, 1, MAX_SCHEDULES, "max_schedules")
    _integer(max_steps, 1, MAX_STEPS, "max_steps")
    schedules, coverage = _enumerate(problem, max_schedules, max_steps)

    faults = {}
    for selector in SELECTORS:
        affected = sum(_wrong(problem, state, selector) is not None for state, _, _ in schedules)
        faults[selector] = dict(_selection_fault(problem, selector),
                                explored_schedules_affected=affected)
    deadlines = [race(state.events) for state, _, _ in schedules]
    if not all(row["assertions"]["holds"] for row in deadlines):
        raise ValueError("injected deadline violated a settlement invariant")
    unresolved = [
        "deadline placements model injection only, with no live timer or native interruption",
        "thread wakeups and worker identities are not modeled",
    ]
    if coverage["truncated"]:
        unresolved.insert(0, f"schedules beyond {coverage['stopped_by']} were not explored")
    return dict(
        schema="semaprax.task-schedule-exploration.v1",
        evidence="generated model schedules; no task, clock or provider ran",
        problem=problem.describe(),
        bounds=dict(max_schedules=max_schedules, max_steps=max_steps,
                    reduced_max_schedules=REDUCED_SCHEDULES, reduced_max_steps=REDUCED_STEPS),
        coverage=dict(
            coverage, exhaustive=not coverage["truncated"],
            peak_active=max((peak for _, peak, _ in schedules), default=0),
            distinct_settlement_orders=len({state.settled for state, _, _ in schedules})),
        # Every kept schedule passed these checks. None passed if none was kept.
        verified=dict(
            schedules=len(schedules), first_failure=problem.expected if schedules else None,
            checks=["stable_selection", "cleanup_once_in_reverse_settlement_order",
                    "every_started_task_settled", "worker_bound", "replay_accepted"]),
        schedules=[dict(_summary(problem, *schedule), deadlines=deadline)
                   for schedule, deadline in zip(schedules, deadlines)],
        faults=faults, unresolved=unresolved)
