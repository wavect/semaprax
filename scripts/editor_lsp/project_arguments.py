"""Recover a direct call only through a verified whole-project insertion."""

from completion import _SCALAR
import module_signatures as signatures
import project_completion
from project_rename import _inventory, _stamp
from wire import require


def _hole(source, offset):
    """Find a possible empty slot. The compiler decides whether it really is one."""
    tokens = signatures._tokens(source)
    split = next((i for i, t in enumerate(tokens) if t[2] > offset), len(tokens))
    require(split > 0)
    previous, _, end = tokens[split - 1]
    require(previous in (b"(", b",") and not source[end:offset].strip())
    following = b""
    if split < len(tokens):
        following, start, _ = tokens[split]
        require(start >= offset and following in (b")", b",", b"}", b";", b"]"))
    stack = []
    pairs = {b")": b"(", b"]": b"[", b"}": b"{"}
    for i, (token, _, _) in enumerate(tokens[:split]):
        if token in (b"(", b"[", b"{"):
            stack.append([i, 0])
            require(len(stack) <= 1024)
        elif token in pairs:
            require(stack and tokens[stack.pop()[0]][0] == pairs[token])
        elif token == b"," and stack:
            stack[-1][1] += 1
    require(stack)
    op, active = stack[-1]
    require(op and tokens[op][0] == b"(")
    closing = sum((t == b"(") - (t == b")") for t, _, _ in tokens)
    require(0 <= closing <= 4)
    return tokens[op - 1], active, closing, following


def _signature(snapshot, target):
    report = _inventory(snapshot)
    rows = (f for f in report["functions"] if f["id"] == target)
    return signatures._extract(list(snapshot.sources.values()), rows)[target]


def _proposal(base, doc, source, offset):
    token, active, closing, following = _hole(source, offset)
    name = token[0].decode()
    report = _inventory(base)
    visible = [
        row[key]
        for kind, key in (("functions", "id"), ("imports", "target"))
        for row in report[kind]
        if row["doc"] == doc and row["name"] == name
    ]
    require(len(visible) == 1)
    target = visible[0]
    args, _ = _signature(base, target)
    require(active < len(args) <= 32)
    # Keep any following arguments in place. Otherwise fill the remaining
    # slots and close only the missing levels of parentheses.
    stop = active + 1 if following == b"," and not closing else len(args)
    literals = [_SCALAR[ty] for _, ty in args[active:stop]]
    text = ", ".join(literals) + ")" * closing
    return token, target, active, literals, text


def _confirmed(candidate, doc, offset, token, target, active, literals):
    # Bind the actual candidate, including the unsaved provider's parameter
    # names, and require each inserted literal to begin its own argument.
    signature = _signature(candidate, target)
    sources = list(candidate.sources.values())
    sites = signatures._sites(sources, candidate.projection, doc, {target: signature})
    site, slot = signatures.locate(sites, offset)
    call = site[0]
    require(
        slot == active
        and call["target"] == target
        and (call["name"].encode(), call["start"], call["end"]) == token
        and len(signature[0]) <= 32
    )
    for i, literal in enumerate(literals, active):
        require(site[3][i] == offset and _SCALAR[signature[0][i][1]] == literal)
        offset += len(literal.encode()) + 2
    return signatures.signature_help(call, signature, active)


def answer(server, snapshot, uri, method, params):
    empty = [] if method == "textDocument/completion" else None
    try:
        stamp = _stamp(snapshot, server.docs)
        identifier = params["textDocument"]
        require(uri in stamp and identifier["uri"] == uri)
        if "version" in identifier:
            require(
                type(identifier["version"]) is int
                and identifier["version"] == stamp[uri][0]
            )
        index = snapshot.index(uri, server.encoding)
        offset = index.offset(params["position"])
        previous = snapshot.sources[uri][max(0, offset - 1) : offset]
        if method == "textDocument/completion" and (
            previous.isalnum() or previous == b"_"
        ):
            return project_completion.complete_prefix(
                server, snapshot, uri, offset, stamp
            )
        doc = list(snapshot.sources).index(uri)
        base = server.project.repair_base(snapshot)
        token, target, active, literals, text = _proposal(
            base, doc, snapshot.sources[uri], offset
        )
        candidate = server.project.check_insertion(server, snapshot, uri, offset, text)
        require(candidate is not None and _stamp(snapshot, server.docs) == stamp)
        help_result = _confirmed(
            candidate, doc, offset, token, target, active, literals
        )
        require(server.project.authenticate_rename(server, snapshot))
        require(_stamp(snapshot, server.docs) == stamp)
        if method == "textDocument/signatureHelp":
            return help_result
        require(method == "textDocument/completion")
        return [
            {
                "label": text,
                "kind": 12,
                "detail": help_result["signatures"][0]["label"],
                "documentation": "Example arguments only. Check values and preconditions before use.",
                "insertTextFormat": 1,
                "textEdit": {"range": index.range(offset, offset), "newText": text},
            }
        ]
    except (
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        AttributeError,
        UnicodeError,
        RecursionError,
        OverflowError,
        OSError,
    ):
        return empty
