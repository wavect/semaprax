"""Derive a closed task-flow model from checked, erased session protocols.

The input is a parsed graph that the caller obtained from a fresh compiler run.
Every protocol in the module becomes one task. Anything outside the profile
raises ValueError, so no caller can receive a partial model. Nothing here
executes a task, grants an effect or explores a schedule.
"""
import re

GRAPH_SCHEMA = "semaprax.graph.v48"
MAX_TASKS = 6
MAX_CHANNELS = 8
MAX_OPS = 128
MAX_STATES = 64
MAX_NAME = 128

_WORD = "[a-z][a-z0-9]{0,31}"
_NAME = re.compile(_WORD)
_QUEUE = re.compile(f"Q_({_WORD})_([1-4])")
_NAMED = {
    "send": ((re.compile(f"Close_({_WORD})"), "close"),),
    "receive": ((re.compile(f"Eof_({_WORD})"), "eof"),
                (re.compile(f"Join_({_WORD})"), "join"),
                (re.compile(f"Host_({_WORD})"), "host")),
}

_SECTION = {"base_schema", "authority", "declarations"}
# A declared endpoint adds a key and is refused with every other unknown key.
_DECLARATION = {"stable_id", "name", "span", "states", "initial", "terminals",
                "transitions", "static_validation", "bounded_reachability", "authority"}
_TRANSITION = {"from", "label", "kind", "payload_type", "required_capability",
               "capability_binding", "ownership", "via", "next", "span"}
_SPAN = {"start", "end", "line", "column"}


def _require(ok, reason):
    if not ok:
        raise ValueError(f"flow source: {reason}")


def _object(value, keys, what):
    _require(type(value) is dict and value.keys() == keys, f"unexpected fields in {what}")
    return value


def _array(value, limit, what):
    _require(type(value) is list and len(value) <= limit, f"invalid or over-budget {what}")
    return value


def _text(value, what):
    _require(type(value) is str and 0 < len(value) <= MAX_NAME, f"invalid {what}")
    return value


def _span(value, what):
    _object(value, _SPAN, f"{what} span")
    _require(all(type(part) is int for part in value.values()) and
             0 <= value["start"] < value["end"] and
             value["line"] >= 1 and value["column"] >= 1, f"invalid {what} span")
    return {key: value[key] for key in ("start", "end", "line", "column")}


def _operation(kind, payload, where):
    """Return the model kind, target and queue capacity (None except for Q)."""
    if kind == "cancel":
        _require(payload == "Unit", f"{where}: cancel must carry Unit")
        return "cancel", "", None
    _require(kind in ("send", "receive"), f"{where}: unsupported transition kind")
    if kind == "send" and payload == "Tick":
        return "tick", "", None
    match = _QUEUE.fullmatch(payload)
    if match:
        return kind, match[1], int(match[2])
    for pattern, operation in _NAMED[kind]:
        match = pattern.fullmatch(payload)
        if match:
            return operation, match[1], None
    raise ValueError(f"flow source: {where}: unsupported {kind} payload")


def _task(declaration):
    """Derive one task and the (channel, capacity) of each operation."""
    _object(declaration, _DECLARATION, "protocol")
    name = declaration["name"]
    _require(type(name) is str and _NAME.fullmatch(name), "invalid task name")
    where = f"task {name}"
    _require(declaration["stable_id"] == "flow." + name,
             f"{where}: expected stable identity flow.{name}")
    _require(declaration["static_validation"] == "passed" and
             declaration["bounded_reachability"] == "passed",
             f"{where}: protocol was not validated by the compiler")
    _require(declaration["authority"] == "none", f"{where}: protocol claims authority")
    outer = _span(declaration["span"], where)

    listed = [_text(state, f"{where} state")
              for state in _array(declaration["states"], MAX_STATES, f"{where} states")]
    states = set(listed)
    _require(len(states) == len(listed), f"{where}: duplicate state")
    initial = _text(declaration["initial"], f"{where} initial state")
    _require(initial in states, f"{where}: unknown initial state")
    terminals = []
    for terminal in _array(declaration["terminals"], MAX_STATES, f"{where} terminals"):
        _object(terminal, {"state", "cleanup"}, f"{where} terminal")
        state = _text(terminal["state"], f"{where} terminal state")
        _require(state in states and state not in terminals,
                 f"{where}: unknown or duplicate terminal")
        _require(terminal["cleanup"] == [], f"{where}: cleanup is unsupported")
        terminals.append(state)
    _require(terminals, f"{where}: no terminal state")

    ops, capacities, labels, escapes = [], [], set(), set()
    position = outer["start"]
    transitions = _array(declaration["transitions"], MAX_OPS, f"{where} transitions")
    for index, transition in enumerate(transitions):
        at = f"{where} transition {index}"
        _object(transition, _TRANSITION, at)
        _require(transition["required_capability"] is None and
                 transition["capability_binding"] is None, f"{at}: capabilities are unsupported")
        _require(transition["via"] is None, f"{at}: via is unsupported")
        _require(transition["ownership"] == "none", f"{at}: ownership is unsupported")
        following = transition["next"]
        _require(type(following) is dict and following.get("kind") == "then",
                 f"{at}: choice is unsupported; declare one transition per outcome")
        _object(following, {"kind", "state"}, f"{at} continuation")
        source = _text(transition["from"], f"{at} source state")
        target_state = _text(following["state"], f"{at} next state")
        _require(source in states and target_state in states, f"{at}: unknown state")
        _require(source not in terminals, f"{at}: terminal has an outgoing transition")
        label = (source, _text(transition["label"], f"{at} label"))
        _require(label not in labels, f"{at}: duplicate label")
        labels.add(label)
        span = _span(transition["span"], at)
        _require(position <= span["start"] and span["end"] <= outer["end"],
                 f"{at}: span is out of order or outside its protocol")
        position = span["end"]

        kind, target, capacity = _operation(
            _text(transition["kind"], f"{at} kind"),
            _text(transition["payload_type"], f"{at} payload"), at)
        if kind == "cancel":
            _require(source not in escapes, f"{at}: state has more than one cancel")
            _require(target_state in terminals, f"{at}: cancel must reach a terminal")
            escapes.add(source)
        ops.append({"from": source, "to": target_state, "kind": kind,
                    "target": target, "span": span})
        capacities.append(capacity)
    _require(escapes == states - set(terminals), f"{where}: unfinished state has no cancel")
    return ({"name": name, "initial": initial, "terminals": terminals, "ops": ops}, capacities)


def _channels(derived):
    """Collect channels from Q operations, then check every role against them."""
    found = {}
    for task, capacities in derived:
        for op, capacity in zip(task["ops"], capacities):
            if capacity is None:
                continue
            name = op["target"]
            channel = found.setdefault(name, {"name": name, "capacity": capacity,
                                              "sender": None, "receiver": None})
            _require(len(found) <= MAX_CHANNELS, "too many channels")
            _require(channel["capacity"] == capacity, f"channel {name}: inconsistent capacity")
            role = "sender" if op["kind"] == "send" else "receiver"
            _require(channel[role] in (None, task["name"]), f"channel {name}: more than one {role}")
            channel[role] = task["name"]
    for name, channel in found.items():
        _require(channel["sender"] is not None and channel["receiver"] is not None,
                 f"channel {name}: needs one sender and one receiver")
        _require(channel["sender"] != channel["receiver"],
                 f"channel {name}: sender and receiver are the same task")

    names = {task["name"] for task, _ in derived}
    for task, _ in derived:
        for op in task["ops"]:
            kind, target = op["kind"], op["target"]
            if kind in ("close", "eof"):
                _require(target in found, f"task {task['name']}: {kind} names unknown channel {target}")
                role = "sender" if kind == "close" else "receiver"
                _require(found[target][role] == task["name"],
                         f"channel {target}: only its {role} may use {kind}")
            elif kind == "join":
                _require(target in names and target != task["name"],
                         f"task {task['name']}: join must name another declared task")
    return [found[name] for name in sorted(found)]


def derive(graph):
    """Return the complete model for an admitted v48 graph or raise ValueError.

    The caller must bound and authenticate the graph and check its entrypoint
    and source bytes. Spans are copied from the compiler without reading source.
    """
    _require(type(graph) is dict and graph.get("schema") == GRAPH_SCHEMA,
             f"expected {GRAPH_SCHEMA}")
    _require(graph.get("permits") == [], "module permits effects")
    nodes = graph.get("nodes", [])
    _require(type(nodes) is list and
             all(type(node) is dict and not node.get("effects") for node in nodes),
             "invalid or effectful graph nodes")
    section = _object(graph.get("session_protocols"), _SECTION, "session protocols")
    _require(section["authority"] == "none", "session protocols claim authority")
    _require(section["base_schema"] == "semaprax.graph.v10",
             "invalid base schema")
    declarations = _array(section["declarations"], MAX_TASKS, "task list")
    _require(declarations, "no tasks declared")

    derived, names, total = [], set(), 0
    for declaration in declarations:
        task, capacities = _task(declaration)
        _require(task["name"] not in names, f"duplicate task {task['name']}")
        names.add(task["name"])
        total += len(task["ops"])
        _require(total <= MAX_OPS, "too many operations")
        derived.append((task, capacities))
    channels = _channels(derived)
    return {"tasks": sorted((task for task, _ in derived), key=lambda task: task["name"]),
            "channels": channels}
