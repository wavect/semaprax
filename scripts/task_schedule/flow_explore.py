"""Exhaustive bounded exploration of a closed task/channel model (#4153).

Model data only: nothing here executes a task, touches a channel or grants an
effect. One ordinary transition moves one task. Cancellation is an optional,
atomic environment action: every unfinished task takes its escape and queued
messages are discarded. It is accounted for but never rescues a blocked path.
No fairness is assumed, so every reachable cycle is an infinite execution.
Host wakes are never fired: states behind them stay unexplored, and
``complete`` is false whenever one is reachable.

Verdict precedence: deadlock, budget, external, livelock, verified. A deadlock
is concrete even if the search stopped early; only ``verified`` is a proof.
"""

from array import array

MAX_TASKS = 6
MAX_CHANNELS = 8
MAX_OPS = 128
MAX_CAPACITY = 4
MAX_TERMINALS = 64
MAX_STATES = 250_000
MAX_STEPS = 4_000_000

PROPERTY = (
    "without cancellation, every execution of the finite model ends with all "
    "tasks terminal and all channels empty; cancellation settles atomically"
)
CHANNEL_KINDS = {"send": "sender", "close": "sender",
                 "receive": "receiver", "eof": "receiver"}
KINDS = {*CHANNEL_KINDS, "join", "tick", "host", "cancel"}


def _require(condition, message):
    if not condition:
        raise ValueError(f"flow model: {message}")


def _integer(value, low, high):
    return type(value) is int and low <= value <= high


def _text(value):
    return isinstance(value, str) and 0 < len(value) <= 256


def _names(items, limit, what):
    _require(isinstance(items, list) and len(items) <= limit, f"invalid {what} list")
    _require(all(isinstance(item, dict) and _text(item.get("name")) for item in items),
             f"invalid {what}")
    names = [item["name"] for item in items]
    _require(names == sorted(set(names)), f"{what} names must be unique and sorted")
    return names


def _validate(model):
    _require(isinstance(model, dict), "expected an object")
    tasks, channels = model.get("tasks"), model.get("channels")
    names = _names(tasks, MAX_TASKS, "task")
    _names(channels, MAX_CHANNELS, "channel")
    _require(bool(names), "no tasks")
    for channel in channels:
        _require(_integer(channel.get("capacity"), 1, MAX_CAPACITY), "invalid capacity")
        _require(channel.get("sender") in names and channel.get("receiver") in names
                 and channel["sender"] != channel["receiver"], "invalid channel endpoints")
    by_name = {channel["name"]: channel for channel in channels}
    total = 0
    for task in tasks:
        name, terminals, ops = task["name"], task.get("terminals"), task.get("ops")
        _require(_text(task.get("initial")), f"{name}: invalid initial state")
        _require(isinstance(terminals, list) and 0 < len(terminals) <= MAX_TERMINALS
                 and all(map(_text, terminals)) and len(set(terminals)) == len(terminals),
                 f"{name}: invalid terminals")
        _require(isinstance(ops, list), f"{name}: invalid operations")
        total += len(ops)
        _require(total <= MAX_OPS, "too many operations")
        states, escapes = {task["initial"]}, []
        for op in ops:
            _require(isinstance(op, dict) and _text(op.get("from")) and _text(op.get("to")),
                     f"{name}: invalid operation")
            kind, target, span = op.get("kind"), op.get("target"), op.get("span")
            _require(isinstance(kind, str) and kind in KINDS and isinstance(target, str),
                     f"{name}: unsupported operation")
            _require(isinstance(span, dict) and all(
                _integer(span.get(key), 0, 2**53) for key in ("start", "end", "line", "column")),
                f"{name}: invalid span")
            _require(op["from"] not in terminals, f"{name}: operation leaves a terminal")
            states.update((op["from"], op["to"]))
            if kind in CHANNEL_KINDS:
                _require(target in by_name and by_name[target][CHANNEL_KINDS[kind]] == name,
                         f"{name}: wrong channel endpoint for {kind} {target}")
            elif kind == "join":
                _require(target in names and target != name, f"{name}: invalid join target")
            elif kind == "host":
                _require(_text(target), f"{name}: invalid host name")
            else:
                _require(target == "", f"{name}: unexpected target")
            if kind == "cancel":
                _require(op["to"] in terminals, f"{name}: cancellation must reach a terminal")
                escapes.append(op["from"])
        _require(sorted(escapes) == sorted(states.difference(terminals)),
                 f"{name}: each unfinished state needs exactly one cancellation")


class _Compiled:
    """Integer tables for the search. A state is positions + queued + closed."""

    def __init__(self, model):
        tasks, channels = model["tasks"], model["channels"]
        task_ids = {task["name"]: index for index, task in enumerate(tasks)}
        channel_ids = {channel["name"]: index for index, channel in enumerate(channels)}
        self.tasks, self.channels = len(tasks), len(channels)
        self.capacity = [channel["capacity"] for channel in channels]
        self.sender = [task_ids[channel["sender"]] for channel in channels]
        self.receiver = [task_ids[channel["receiver"]] for channel in channels]
        self.terminal, self.ops, self.escape, self.codes = [], [], [], []
        initial = []
        for index, task in enumerate(tasks):
            positions = {}
            for name in [task["initial"], *task["terminals"],
                         *(op[end] for op in task["ops"] for end in ("from", "to"))]:
                positions.setdefault(name, len(positions))
            ops, escape = [[] for _ in positions], [0] * len(positions)
            for number, op in enumerate(task["ops"]):
                source, goal, kind = positions[op["from"]], positions[op["to"]], op["kind"]
                code = len(self.codes)
                self.codes.append([index, number])
                if kind == "cancel":
                    escape[source] = goal
                    continue
                target = (channel_ids[op["target"]] if kind in CHANNEL_KINDS
                          else task_ids[op["target"]] if kind == "join" else 0)
                ops[source].append((code, index, kind, target, goal))
            self.terminal.append([name in task["terminals"] for name in positions])
            self.ops.append(ops)
            self.escape.append(escape)
            initial.append(positions[task["initial"]])
        self.initial = bytes(initial + [0] * (2 * self.channels))

    def done(self, state, task):
        return self.terminal[task][state[task]]

    def enabled(self, state, op):
        _, _, kind, target, _ = op
        if kind == "tick":
            return True
        if kind == "join":
            return self.done(state, target)
        if kind == "host":
            return False
        queued = state[self.tasks + target]
        closed = state[self.tasks + self.channels + target]
        if kind == "send":
            return not closed and queued < self.capacity[target]
        if kind == "receive":
            return queued > 0
        if kind == "close":
            return not closed
        return bool(closed) and queued == 0

    def provider(self, state, op):
        """The only task whose move could help enable a disabled op, or -1."""
        _, _, kind, target, _ = op
        if kind == "join":
            return target
        closed = state[self.tasks + self.channels + target]
        if kind == "send":
            return -1 if closed else self.receiver[target]
        if kind == "receive":
            return -1 if closed else self.sender[target]
        if kind == "eof":
            return (self.receiver if state[self.tasks + target] else self.sender)[target]
        return -1

    def apply(self, state, op):
        _, task, kind, target, goal = op
        result = bytearray(state)
        result[task] = goal
        if kind == "send":
            result[self.tasks + target] += 1
        elif kind == "receive":
            result[self.tasks + target] -= 1
        elif kind == "close":
            result[self.tasks + self.channels + target] = 1
        return bytes(result)

    def orphaned(self, state):
        return any(state[self.tasks + channel] and self.done(state, self.receiver[channel])
                   for channel in range(self.channels))

    def stuck(self, state, active, live):
        """Whether an active task can never move, even if every host wakes."""
        live, waiting = set(live), [task for task in active if task not in live]
        changed = True
        while changed and waiting:
            changed = False
            for task in list(waiting):
                if any(self.provider(state, op) in live for op in self.ops[task][state[task]]):
                    live.add(task)
                    waiting.remove(task)
                    changed = True
        return bool(waiting)


def _path(parents, via, node):
    path = []
    while node:
        path.append(via[node])
        node = parents[node]
    path.reverse()
    return path


def _cycle(offsets, targets, labels):
    """Return (node, op codes, edges examined) for one reachable cycle, or None.

    An iterative depth-first pass finds a node on a cycle; a breadth-first pass
    then shortens that node's cycle. Each pass reads every stored edge at most
    once, so the node and edge budgets of the search bound this work too.
    """
    count = len(offsets) - 1
    colour, cursor = bytearray(count), array("I", offsets[:-1])
    stack, anchor, examined = [0], None, 0
    colour[0] = 1
    while stack and anchor is None:
        node = stack[-1]
        if cursor[node] == offsets[node + 1]:
            colour[node] = 2
            stack.pop()
            continue
        target = targets[cursor[node]]
        cursor[node] += 1
        examined += 1
        if colour[target] == 1:
            anchor = target
        elif colour[target] == 0:
            colour[target] = 1
            stack.append(target)
    if anchor is None:
        return None, [], examined
    previous, queue, head = {anchor: None}, [anchor], 0
    while head < len(queue):
        node = queue[head]
        head += 1
        for edge in range(offsets[node], offsets[node + 1]):
            target = targets[edge]
            examined += 1
            if target == anchor:
                codes = [labels[edge]]
                while previous[node] is not None:
                    node, code = previous[node]
                    codes.append(code)
                codes.reverse()
                return anchor, codes, examined
            if target not in previous:
                previous[target] = (node, labels[edge])
                queue.append(target)
    raise AssertionError("a back edge must close a cycle")


def explore(model, max_states, max_steps):
    """Search every ordinary state and cancellation settlement within budget."""
    _validate(model)
    _require(_integer(max_states, 1, MAX_STATES), f"max_states must be 1..{MAX_STATES}")
    _require(_integer(max_steps, 1, MAX_STEPS), f"max_steps must be 1..{MAX_STEPS}")
    net = _Compiled(model)
    states, seen = [net.initial], {net.initial: 0}
    parents, via = array("I", [0]), array("B", [0])
    offsets, targets, labels = array("I", [0]), array("I"), array("B")
    settlements = set()
    steps = terminals = cancellations = races = head = 0
    quiescent = partial = external = None
    exhausted = False
    while head < len(states) and not exhausted:
        state = states[head]
        active = [task for task in range(net.tasks) if not net.done(state, task)]
        moves, live = [], set()
        for task in active:
            for op in net.ops[task][state[task]]:
                if op[2] == "host":
                    live.add(task)
                    if external is None:
                        external = head
                elif net.enabled(state, op):
                    live.add(task)
                    moves.append(op)
        orphaned = net.orphaned(state)
        if not active and not orphaned:
            terminals += 1
        if quiescent is None and (not moves or partial is None):
            if orphaned or net.stuck(state, active, live):
                if not moves:
                    quiescent = head
                elif partial is None:
                    partial = head
        if active:
            if steps >= max_steps:
                exhausted = True
                break
            steps += 1
            cancellations += 1
            races += bool(moves)
            settled = bytes(net.escape[task][state[task]] if task in active else state[task]
                            for task in range(net.tasks))
            if settled not in settlements:
                if len(states) + len(settlements) >= max_states:
                    exhausted = True
                    break
                settlements.add(settled)
        for op in moves:
            if steps >= max_steps:
                exhausted = True
                break
            steps += 1
            following = net.apply(state, op)
            number = seen.get(following)
            if number is None:
                if len(states) + len(settlements) >= max_states:
                    exhausted = True
                    break
                number = len(states)
                seen[following] = number
                states.append(following)
                parents.append(head)
                via.append(op[0])
            targets.append(number)
            labels.append(op[0])
        offsets.append(len(targets))
        head += 1

    anchor, loop, cycle_steps = None, [], 0
    if not exhausted:
        anchor, loop, cycle_steps = _cycle(offsets, targets, labels)
    end, cycle_start, codes = None, None, []
    if quiescent is not None or partial is not None:
        verdict, end = "deadlock", quiescent if quiescent is not None else partial
    elif exhausted:
        verdict = "budget"
    elif external is not None:
        verdict, end = "external", external
    elif anchor is not None:
        verdict, end = "livelock", anchor
    else:
        verdict = "verified"
    if end is not None:
        codes = _path(parents, via, end)
    if verdict == "livelock":
        cycle_start = len(codes)
        codes += loop
    report = {
        "verdict": verdict,
        "property": PROPERTY,
        "states": len(states) + len(settlements),
        "normal_states": len(states),
        "cancellation_states": len(settlements),
        "steps": steps,
        "cycle_steps": cycle_steps,
        "complete": not exhausted and external is None,
        "exhausted": exhausted,
        "external_reachable": external is not None,
        "cycle_reachable": None if exhausted else anchor is not None,
        "terminals": terminals,
        "cancellations": cancellations,
        "cancellation_races": races,
        "witness": [list(net.codes[code]) for code in codes],
        "cycle_start": cycle_start,
        "blocked": [],
        "final": None,
    }
    if end is not None:
        machine, _, _ = _run(model, report["witness"])
        report["blocked"], report["final"] = machine.blocked(), machine.snapshot()
    replay(model, report)
    return report


class _Machine:
    """Name-based semantics, deliberately separate from the search tables."""

    def __init__(self, model):
        self.tasks = {task["name"]: task for task in model["tasks"]}
        self.channels = {channel["name"]: channel for channel in model["channels"]}
        self.at = {name: task["initial"] for name, task in self.tasks.items()}
        self.queues = {name: [] for name in self.channels}
        self.closed = set()

    def finished(self, name):
        return self.at[name] in self.tasks[name]["terminals"]

    def snapshot(self):
        return {
            "tasks": [{"name": name, "state": state, "terminal": self.finished(name)}
                      for name, state in self.at.items()],
            "channels": [self.channel(name) for name in self.channels],
        }

    def channel(self, name):
        return {"name": name, "capacity": self.channels[name]["capacity"],
                "queued": len(self.queues[name]), "closed": name in self.closed}

    def obstacle(self, op):
        """Return None if enabled, else (reason, task it depends on or None)."""
        kind, target = op["kind"], op["target"]
        if kind == "tick":
            return None
        if kind == "host":
            return "external wake is unresolved", None
        if kind == "join":
            return None if self.finished(target) else ("join target is unfinished", target)
        channel, queue = self.channels[target], self.queues[target]
        if kind == "close":
            return ("channel is already closed", None) if target in self.closed else None
        if kind == "send":
            if target in self.closed:
                return "channel is closed", None
            return None if len(queue) < channel["capacity"] else (
                "queue is full", channel["receiver"])
        if kind == "receive":
            if queue:
                return None
            return ("queue is closed and empty", None) if target in self.closed else (
                "queue is empty", channel["sender"])
        if queue:
            return "queue still holds messages", channel["receiver"]
        return None if target in self.closed else ("channel is open", channel["sender"])

    def step(self, name, op):
        _require(op["from"] == self.at[name], "witness operation starts in another state")
        _require(op["kind"] not in ("cancel", "host"), "witness uses an environment action")
        _require(self.obstacle(op) is None, "witness operation is not enabled")
        if op["kind"] == "send":
            self.queues[op["target"]].append(op)
        elif op["kind"] == "receive":
            self.queues[op["target"]].pop(0)
        elif op["kind"] == "close":
            self.closed.add(op["target"])
        self.at[name] = op["to"]

    def offers(self, name):
        return [(number, op) for number, op in enumerate(self.tasks[name]["ops"])
                if op["from"] == self.at[name] and op["kind"] != "cancel"]

    def quiescent(self):
        return all(self.obstacle(op) is not None
                   for name in self.tasks for _, op in self.offers(name))

    def permanent(self):
        """Unfinished tasks that no task move or host wake can ever unblock."""
        blocked = {name for name in self.tasks if not self.finished(name)}
        while True:
            freed = set()
            for name in blocked:
                for _, op in self.offers(name):
                    obstacle = self.obstacle(op)
                    if (obstacle is None or op["kind"] == "host"
                            or obstacle[1] is not None and obstacle[1] not in blocked
                            and not self.finished(obstacle[1])):
                        freed.add(name)
            if not freed:
                return blocked
            blocked -= freed

    def wait(self, number, op, reason, depends_on):
        kind, target = op["kind"], op["target"]
        return {
            "op": number, "kind": kind, "target": target, "span": dict(op["span"]),
            "reason": reason, "depends_on": depends_on,
            "channel": self.channel(target) if kind in CHANNEL_KINDS else None,
            "join": {"task": target, "state": self.at[target],
                     "terminal": self.finished(target)} if kind == "join" else None,
        }

    def blocked(self):
        permanent, entries = self.permanent(), []
        for name in self.tasks:
            if self.finished(name):
                continue
            offers = [(number, op, self.obstacle(op)) for number, op in self.offers(name)]
            if (any(obstacle is None for _, _, obstacle in offers)
                    and all(op["kind"] != "host" for _, op, _ in offers)):
                continue
            entries.append({
                "kind": "task", "task": name, "state": self.at[name],
                "permanent": name in permanent,
                "waits": [self.wait(number, op, *obstacle)
                          for number, op, obstacle in offers if obstacle is not None],
            })
        for name, channel in self.channels.items():
            receiver = channel["receiver"]
            if self.queues[name] and self.finished(receiver):
                sends = self.tasks[channel["sender"]]["ops"]
                entries.append({
                    "kind": "orphan", "task": receiver, "state": self.at[receiver],
                    "permanent": True,
                    "waits": [self.wait(sends.index(op), op,
                                        "message is unread after receiver exit", receiver)
                              for op in self.queues[name]],
                })
        return entries


def _run(model, witness, cycle_start=None):
    _require(isinstance(witness, list) and len(witness) <= 2 * MAX_STATES, "invalid witness")
    machine, trace, anchor = _Machine(model), [], None
    for offset, step in enumerate(witness):
        if offset == cycle_start:
            anchor = machine.snapshot()
        _require(isinstance(step, list) and len(step) == 2
                 and _integer(step[0], 0, len(model["tasks"]) - 1), "invalid witness task")
        task = model["tasks"][step[0]]
        _require(_integer(step[1], 0, len(task["ops"]) - 1), "invalid witness operation")
        op = task["ops"][step[1]]
        machine.step(task["name"], op)
        trace.append({"task": task["name"], "op": step[1], "kind": op["kind"],
                      "target": op["target"], "from": op["from"], "to": op["to"],
                      "span": dict(op["span"])})
    return machine, trace, anchor


def replay(model, report):
    """Re-apply a report's witness; raise ValueError on any inconsistency.

    Returns the trace with source spans and the final state. A witness can
    confirm a refutation or an external wait. It cannot confirm ``verified`` or
    ``budget``: those need a fresh ``explore`` with the same budgets.
    """
    _validate(model)
    _require(isinstance(report, dict), "expected a report object")
    verdict, witness = report.get("verdict"), report.get("witness")
    start, blocked = report.get("cycle_start"), report.get("blocked")
    _require(verdict in ("verified", "deadlock", "livelock", "external", "budget"),
             "unknown verdict")
    if verdict in ("verified", "budget"):
        _require(witness == [] and blocked == [] and start is None
                 and report.get("final") is None, "verdict cannot carry a witness")
        _require(report.get("complete") is (verdict == "verified"),
                 "verdict disagrees with coverage")
        return {"trace": [], "final": None}
    if verdict == "livelock":
        _require(isinstance(witness, list) and _integer(start, 0, len(witness) - 1),
                 "livelock needs a nonempty cycle")
    else:
        _require(start is None, "only a livelock has a cycle")
    machine, trace, anchor = _run(model, witness, start)
    final = machine.snapshot()
    _require(report.get("final") == final, "final state differs from the witness")
    _require(blocked == machine.blocked(), "blocked state differs from the witness")
    if verdict == "deadlock":
        _require(any(entry["permanent"] for entry in blocked), "witness end is not deadlocked")
    elif verdict == "external":
        _require(any(wait["kind"] == "host" for entry in blocked for wait in entry["waits"]),
                 "witness end has no external wait")
    else:
        _require(anchor == final, "witness does not close its cycle")
    return {"trace": trace, "final": final, "quiescent": machine.quiescent()}
