"""Exact equality, prefix and substring partitions for text vectors.

A leading literal bound of at most eight enumerates lengths. Any other target
must fit the element-local fragment of text_list_elements.
"""

from collections import deque
from itertools import chain, islice

import z3

from list_contracts import BOUND, COMPARE, entry_row, place, solve
from list_replay import ReplayBudget, TEXT_VECTOR, replay
import range_shape
from regression import require

CONTAINS = "core.str.contains"
MAX_SIGNATURES = 128
MAX_TRANSITIONS = 1 << 17


def need(ok):
    require(ok, "unsupported text list profile")


def representatives(nodes):
    """Preserve equality classes inside each longest matching literal prefix.

    Keep literals themselves. For any other word, take its longest literal
    prefix (possibly empty) and append a fresh character outside every child
    edge. At most BOUND distinct nonliteral words per prefix can coexist.
    Conversely every representative is a real UTF-8 word. Nonempty containment
    needles refine these classes in substring_words.
    """
    literals, needles = {""}, set()
    pending = list(nodes.values())
    while pending:
        value = pending.pop()
        if type(value) is list:
            pending.extend(value)
        elif type(value) is dict:
            found = literals
            # The call-site index also names the callee, without argument nodes.
            if value.get("kind") == "call" and value.get("callee") == CONTAINS:
                args = value["args"]
                need(type(args) is list and len(args) == 2)
                need(args[1]["kind"] == "borrowed_utf8_literal")
                pending.append(args[0])
                value, found = args[1], needles
            if value.get("kind") == "borrowed_utf8_literal":
                text = value["value"]
                need(type(text) is str and len(text.encode("utf-8")) <= 255)
                found.add(text)
                need(len(literals | needles) <= 33)
            pending.extend(value.values())
    # Every word contains the empty needle, so it cannot split a class.
    needles.discard("")
    if needles:
        return "utf8_literal_substring_prefix_equality", substring_words(
            literals, needles
        )
    words = sorted(literals)
    for prefix in sorted(literals):
        fresh = [
            prefix + chr(code)
            for code in range(48, 123)
            if not any(s.startswith(prefix + chr(code)) for s in literals)
        ]
        need(len(fresh) >= BOUND)
        words.extend(fresh[:BOUND])
    return "utf8_literal_prefix_equality", words


def substring_words(literals, needles):
    """Cover every reachable (longest prefix, contained needles) signature.

    A finite automaton observes each word. Characters absent from all literals
    have identical transitions, so one fresh character stands for all of them
    and breadth-first search reaches every signature without a length bound.
    Appending a fresh character to a word changes neither its longest literal
    prefix nor its contained needles, and the result is never a literal. Eight
    fresh characters therefore give each signature BOUND distinct words, which
    preserves every equality pattern among at most BOUND elements.
    """
    known = set("".join(literals | needles))
    # The second range alone exceeds the characters in 32 literals of 255 bytes.
    candidates = (chr(c) for c in chain(range(48, 123), range(0x4E00, 0x9FA6)))
    fresh = list(islice((c for c in candidates if c not in known), BOUND))
    need(len(fresh) == BOUND)
    alphabet = [*sorted(known), fresh[0]]
    trie = {text[:i] for text in literals for i in range(len(text) + 1)}
    partial = {text[:i] for text in needles for i in range(len(text) + 1)}

    # State: exact word while still on the literal trie (otherwise None), its
    # longest literal prefix, longest partial needle suffix, needles contained.
    start = ("", "", "", frozenset())
    seen, queue, groups, work = {start}, deque([(start, "")]), {}, 0
    while queue:
        (node, prefix, suffix, hits), word = queue.popleft()
        groups.setdefault((prefix, hits), word)
        need(len(groups) <= MAX_SIGNATURES)
        for char in alphabet:
            work += 1
            need(work <= MAX_TRANSITIONS)
            after = None if node is None or node + char not in trie else node + char
            tail = suffix + char
            # A completed needle minus its last character is a partial needle,
            # so the retained suffix is long enough to expose every match,
            # including overlapping ones.
            added = {text for text in needles if tail.endswith(text)}
            while tail not in partial:
                tail = tail[1:]
            state = (
                after,
                after if after in literals else prefix,
                tail,
                hits | added,
            )
            if state not in seen:
                seen.add(state)
                queue.append((state, word + char))
    words = sorted(literals)
    for word in groups.values():
        words.extend(word + char for char in fresh)
    # Replay uses literals. A longer shortest witness is exhaustion, not absence.
    need(all(len(word.encode("utf-8")) <= 255 for word in words))
    return words


def profile(node):
    """Return a small leading length bound, or None for element induction."""
    param, body = node["params"][0], node["body"]
    need(
        param["ownership_mode"] == "borrow"
        and param["type_id"] == TEXT_VECTOR
        and node["return_type_id"] == "bool"
        and body["kind"] == "block"
        and not body["statements"]
        and node["ensures_graph"]
    )
    for first in node["requires_graph"][:1]:
        if (
            first["kind"] == "binary"
            and first["op"] == "<="
            and first["left"]["kind"] == "call"
            and first["left"]["callee"] == "core.vec.len"
            and len(first["left"]["args"]) == 1
            and place(first["left"]["args"][0]) == param["id"]
            and first["right"]["kind"] == "usize"
        ):
            limit = int(first["right"]["value"])
            need(limit >= 0)
            return limit if limit <= BOUND else None
    return None


def quantifier(nodes, target, phase, expr):
    """Authenticate a generated loop from a literal start through the length."""
    key, args = expr["callee"], expr["args"]
    need(key.rsplit("#", 1)[0] == f"quantifier:{phase}:{target['id']}")
    mode, at = range_shape.inspect_loop(nodes, key, phase, text_lists=True)
    need(
        len(args) == 3
        and len(at["params"]) == 2
        and [p["type_id"] for p in at["params"]] == ["usize", TEXT_VECTOR]
        and expr["kind"] == "call"
        and args[0]["kind"] == "usize"
        and args[1]["kind"] == "call"
        and args[2]["type_id"] == TEXT_VECTOR
        and args[1].get("callee") == "core.vec.len"
        and len(args[1]["args"]) == 1
        and place(args[1]["args"][0]) == place(args[2]) == target["params"][0]["id"]
    )
    return mode, at, int(args[0]["value"])


def fault_status(domain, category):
    return dict(
        schema="semaprax.status.v1",
        domain_id=f"semaprax.{domain}.v1",
        code=2,
        retryable=False,
        **{"class": category},
    )


class Case:
    def __init__(self, words, length):
        self.words = words
        self.values = [z3.Int(f"name{i}") for i in range(length)]
        self.path = z3.And(*[z3.And(x >= 0, x < len(words)) for x in self.values])
        self.events = []
        self.failures = []
        self.steps = 0

    def term(self, expr, env, guard, faults):
        self.steps += 1
        require(self.steps <= 2048, "unsupported text list expression budget")
        kind = expr["kind"]

        def read(x):
            return self.term(x, env, guard, faults)

        if kind == "place":
            key = place(expr)
            need(key in env)
            return env[key]
        if kind == "bool":
            return z3.BoolVal(expr["value"])
        if kind == "usize":
            n = int(expr["value"])
            need(0 <= n <= 2**32 - 1)
            return n
        if kind == "borrowed_utf8_literal":
            return z3.IntVal(self.words.index(expr["value"]))
        if kind == "call":
            callee, args = expr["callee"], expr["args"]
            if callee == "core.vec.len":
                need(len(args) == 1 and args[0]["type_id"] == TEXT_VECTOR)
                return len(read(args[0]))
            need(len(args) == 2)
            if callee == "core.vec.str-at":
                items, index = map(read, args)
                need(type(items) is list and type(index) is int)
                if not 0 <= index < len(items):
                    faults.append((guard, "vec", "adapter"))
                    return z3.IntVal(0)
                return items[index]
            need(
                callee in ("core.str.starts_with", CONTAINS)
                and args[1]["kind"] == "borrowed_utf8_literal"
            )
            word, text = read(args[0]), args[1]["value"]
            # Representatives are grouped by class, so index runs stay few.
            runs = []
            for i, w in enumerate(self.words):
                matches = text in w if callee == CONTAINS else w.startswith(text)
                if matches:
                    if runs and runs[-1][1] == i - 1:
                        runs[-1][1] = i
                    else:
                        runs.append([i, i])
            return z3.Or(*[z3.And(word >= a, word <= b) for a, b in runs])
        if kind == "unary":
            need(expr["op"] == "!" and expr["type_id"] == "bool")
            return z3.Not(read(expr["value"]))
        need(kind == "binary")
        op, a, b = expr["op"], expr["left"], expr["right"]
        ty = a["type_id"]
        need(ty == b["type_id"] and ty in ("usize", "str", "bool"))
        left = read(a)
        if op in ("&&", "||"):
            need(ty == "bool")
            active = z3.And(guard, left if op == "&&" else z3.Not(left))
            right = self.term(b, env, active, faults)
            return z3.And(left, right) if op == "&&" else z3.Or(left, right)
        right = read(b)
        if ty == "usize" and op in ("+", "-"):
            result = left + right if op == "+" else left - right
            # Admit only platform-independent results or definite underflow.
            need(result <= 2**32 - 1)
            if result < 0:
                faults.append((guard, "arithmetic", "arithmetic"))
                return 0
            return result
        need(op in ("==", "!=") or (ty == "usize" and op in COMPARE))
        return COMPARE[op](left, right)

    def evaluate(self, expr, env, site, outer=None, index=None, *, checked=True):
        faults = []
        passed = self.term(expr, env, self.path, faults)
        for condition, domain, category in faults:
            self.failure(condition, site, outer, index, domain, category)
            self.path = z3.And(self.path, z3.Not(condition))
        if checked:
            self.check(passed, site, outer, index)
        return passed

    def failure(self, condition, site, outer, index, domain, category):
        failure = dict(site, status=fault_status(domain, category))
        if index is not None:
            failure["index"] = index
        # The interpreter only emits events for contract clauses. A body
        # fault keeps the exact precondition trace and never enters ensures.
        trace = list(self.events)
        if site["phase"] != "body":
            trace.append(
                dict(site, outcome="failed" if domain == "contract" else "aborted")
            )
        if outer:
            trace.append(dict(outer, outcome="aborted"))
        need(len(trace) <= 64)
        need(len(self.failures) < 128)
        self.failures.append((condition, failure, trace))

    def check(self, passed, site, outer=None, index=None):
        if site["phase"] == "ensures":
            self.failure(
                z3.And(self.path, z3.Not(passed)),
                site,
                outer,
                index,
                "contract",
                "contract",
            )
        self.events.append(dict(site, outcome="passed"))
        need(len(self.events) <= 64)
        self.path = z3.And(self.path, passed)

    def clause(self, nodes, target, phase, expr, env, used):
        site = dict(function=target["id"], phase=phase, clause=expr["id"])
        key = expr.get("callee", "")
        if not key.startswith("quantifier:"):
            self.evaluate(expr, env, site)
            return
        mode, at, start = quantifier(nodes, target, phase, expr)
        need(0 <= start <= BOUND)
        used.update((key, at["id"]))
        checked = mode == "checked"
        predicate = at[phase + "_graph"][0] if checked else at["body"]["tail"]
        inner = dict(function=at["id"], phase=phase, clause=predicate["id"])

        def bindings(i):
            return {at["params"][0]["id"]: i, at["params"][1]["id"]: self.values}

        if start >= len(self.values):
            # Reject unsupported syntax even when the loop executes zero times.
            self.term(predicate, bindings(start), False, [])
        result = z3.BoolVal(mode != "any")
        for i in range(start, len(self.values)):
            if checked:
                self.evaluate(predicate, bindings(i), inner, site, i)
            else:
                previous = self.path
                active = z3.Not(result) if mode == "any" else result
                self.path = z3.And(previous, active)
                test = self.evaluate(
                    predicate, bindings(i), site, index=i, checked=False
                )
                result = z3.Or(result, test) if mode == "any" else z3.And(result, test)
                # A decisive predicate skips later iterations. A fault also
                # stops the fold, regardless of the placeholder test value.
                self.path = z3.Or(z3.And(previous, z3.Not(active)), self.path)
        self.check(result, site)

    def run(self, nodes, target, used):
        env = {target["params"][0]["id"]: self.values}
        for expr in target["requires_graph"]:
            self.clause(nodes, target, "requires", expr, env, used)
        domain = self.path
        body_site = dict(function=target["id"], phase="body", clause=None)
        env[target["result_id"]] = self.evaluate(
            target["body"]["tail"], env, body_site, checked=False
        )
        for expr in target["ensures_graph"]:
            self.clause(nodes, target, "ensures", expr, env, used)
        state, model = solve([z3.Or(*[c for c, _, _ in self.failures])])
        require(state != z3.unknown, "solver_unknown")
        if state == z3.sat:
            _, failure, events = next(
                f
                for f in self.failures
                if z3.is_true(model.eval(f[0], model_completion=True))
            )
            values = [
                self.words[model.eval(x, model_completion=True).as_long()]
                for x in self.values
            ]
            return "refuted", (values, failure, events)
        state, _ = solve([domain])
        require(state != z3.unknown, "solver_unknown")
        return ("proved" if state == z3.sat else "excluded"), None


def analyze(compiler, data, binary, graph, declarations):
    nodes = {n["id"]: n for n in declarations}
    report = dict(
        engine="text_list_contracts",
        status="incomplete",
        templates=[],
        functions=[dict(id=k, status="incomplete") for k in nodes],
    )
    try:
        need(
            graph["view"] == {"kind": "module"}
            and not graph["permits"]
            and len(nodes) == len(declarations) <= 24
            and all(
                n["kind"] == "function" or n.get("identity_origin") == "compiler_owned"
                for n in graph["nodes"]
            )
            and all(
                n["kind"] == "function"
                and not n["effects"]
                and n["persistent"]
                and n["identity_origin"] == "explicit"
                for n in declarations
            )
        )
        targets = [
            n
            for n in declarations
            if len(n["params"]) == 1 and n["params"][0]["type_id"] == TEXT_VECTOR
        ]
        need(len(targets) == 1)
        target = targets[0]
        limit = profile(target)
        model, words = representatives(nodes)
        used = {target["id"]}
        rows = []
        if graph["entrypoint"] is not None:
            entry = nodes[graph["entrypoint"]]
            rows.append(entry_row(entry))
            used.add(entry["id"])
        if limit is None:
            # Imported here because the element checker shares Case.
            import text_list_elements

            obligations, witness = text_list_elements.prove(nodes, target, words, used)
            lengths = text_list_elements.scope()
        else:
            obligations, lengths = [], dict(max_length=limit)
            for length in range(limit + 1):
                status, witness = Case(words, length).run(nodes, target, used)
                obligations.append(dict(length=length, status=status))
                if witness is not None:
                    break
        need(set(nodes) == used)
        require(
            witness or any(o["status"] == "proved" for o in obligations), "empty_domain"
        )
    except ValueError as error:
        if not str(error).startswith("unsupported ") and str(error) not in (
            "solver_unknown",
            "empty_domain",
            "empty_element_domain",
        ):
            raise
        return dict(report, reason=str(error))
    status = "refuted" if witness else "proved"
    if witness:
        try:
            obligations[-1]["replay"] = replay(
                compiler, binary, data, nodes, target, *witness, text=True
            )
        except ReplayBudget:
            # Only exhaustion is incomplete. Every mismatch still refuses.
            return dict(report, reason="unsupported text list replay budget")
    rows.insert(0, dict(id=target["id"], status=status, obligations=obligations))
    return dict(
        report,
        status=status,
        functions=rows,
        expanded=sorted(used.difference(r["id"] for r in rows)),
        scope=dict(
            input="Vec<string>",
            model=model,
            representatives=len(words),
            **lengths,
        ),
    )
