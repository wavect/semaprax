"""Explicit durable local inbox shared by independent developer agents."""

import argparse
from contextlib import contextmanager
import fcntl
import hashlib
import json
import os
import re
import stat
import sys
import time

SCHEMA = "semaprax.agent-inbox.v1"
STATE, TEMP = "state.json", "state.tmp"
MAX_BODY = 16 * 1024
MAX_STATE = 8 * 1024 * 1024
MAX_RECORDS = 4096
MAX_PAGE = 100
LOCK_SECONDS = 10.0
NAME = re.compile(r"[a-z0-9][a-z0-9._-]{0,63}")
KEY = re.compile(r"[A-Za-z0-9][A-Za-z0-9._:-]{0,127}")
DIGEST = re.compile(r"[0-9a-f]{64}")
FIELDS = set("ack body bytes from id key reply_to seq thread time_ms to".split())


class InboxError(ValueError):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


def _require(condition, code, message):
    if not condition:
        raise InboxError(code, message)


def _matches(pattern, value):
    return type(value) is str and pattern.fullmatch(value) is not None


def _encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode("ascii")


def _identity(sender, to, key, reply_to, body):
    return hashlib.sha256(
        _encode([SCHEMA, sender, to, key, reply_to, body])
    ).hexdigest()


def _body_bytes(body):
    _require(type(body) is str and body, "invalid", "body must be nonempty text")
    try:
        size = len(body.encode("utf-8"))
    except UnicodeEncodeError:
        raise InboxError("invalid", "body must be valid UTF-8") from None
    _require(size <= MAX_BODY, "invalid", f"body exceeds {MAX_BODY} bytes")
    return size


def _open_root(root):
    parts = root.split("/") if type(root) is str else []
    _require(
        len(parts) > 1
        and parts[0] == ""
        and not any(part in ("", ".", "..") for part in parts[1:])
        and "\0" not in root,
        "unauthorized",
        "store must be an absolute path without empty, '.' or '..' components",
    )
    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    fd = os.open("/", flags)
    try:
        for part in parts[1:]:
            try:
                child = os.open(part, flags, dir_fd=fd)
            except OSError as error:
                raise InboxError(
                    "unauthorized",
                    "store must be an accessible existing directory with no symlinks",
                ) from error
            os.close(fd)
            fd = child
        _private(os.fstat(fd), "store directory")
        return fd
    except BaseException:
        os.close(fd)
        raise


def _private(info, label):
    _require(
        info.st_uid == os.geteuid() and not stat.S_IMODE(info.st_mode) & 0o077,
        "unauthorized",
        f"{label} must be owned by the caller with no group or other access",
    )


def _lock(fd):
    deadline = time.monotonic() + LOCK_SECONDS
    while True:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return
        except BlockingIOError:
            _require(time.monotonic() < deadline, "busy", "store is locked")
            time.sleep(0.01)


def _sync(fd):
    # Darwin's fsync alone does not flush the drive cache.
    full = getattr(fcntl, "F_FULLFSYNC", None)
    if full is not None:
        try:
            fcntl.fcntl(fd, full)
            return
        except OSError:
            pass
    os.fsync(fd)


def _load(root_fd):
    try:
        fd = os.open(
            STATE, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=root_fd
        )
    except FileNotFoundError:
        raise InboxError("missing", "store is not initialized") from None
    except OSError as error:
        raise InboxError("unauthorized", "state file cannot be opened") from error
    with os.fdopen(fd, "rb") as stream:
        info = os.fstat(fd)
        # A lock-free reader may see zero links after a concurrent replacement.
        _require(
            stat.S_ISREG(info.st_mode) and info.st_nlink <= 1,
            "unauthorized",
            "state must be a regular file with no extra hard links",
        )
        _private(info, "state file")
        raw = stream.read(MAX_STATE + 1)
    try:
        _require(len(raw) <= MAX_STATE, "malformed", "oversized")
        value = json.loads(raw)
        _require(_encode(value) == raw, "malformed", "noncanonical")
        _check(value)
    except (ValueError, RecursionError) as error:
        raise InboxError(
            "malformed", "state is malformed; it was left unchanged"
        ) from error
    return value["messages"]


def _check(value):
    def need(condition):
        _require(condition, "malformed", "invalid record")

    need(type(value) is dict and value.keys() == {"messages", "schema"})
    need(value["schema"] == SCHEMA and type(value["messages"]) is list)
    need(len(value["messages"]) <= MAX_RECORDS)
    ids, keys = {}, set()
    for index, item in enumerate(value["messages"], 1):
        need(type(item) is dict and item.keys() == FIELDS)
        need(type(item["seq"]) is int and item["seq"] == index)
        need(type(item["time_ms"]) is int and item["time_ms"] >= 0)
        need(type(item["bytes"]) is int and 0 < item["bytes"] <= MAX_BODY)
        need(type(item["ack"]) is bool and _matches(DIGEST, item["id"]))
        need(_matches(NAME, item["from"]) and _matches(NAME, item["to"]))
        need(_matches(KEY, item["key"]))
        if item["body"] is None:
            need(item["ack"])
        else:
            need(_body_bytes(item["body"]) == item["bytes"])
            need(
                item["id"]
                == _identity(
                    item["from"],
                    item["to"],
                    item["key"],
                    item["reply_to"],
                    item["body"],
                )
            )
        if item["reply_to"] is None:
            need(item["thread"] == item["id"])
        else:
            need(type(item["reply_to"]) is str and item["reply_to"] in ids)
            parent = ids[item["reply_to"]]
            need(item["thread"] == parent["thread"])
            need((item["from"], item["to"]) == (parent["to"], parent["from"]))
        key = (item["from"], item["key"])
        need(item["id"] not in ids and key not in keys)
        ids[item["id"]] = item
        keys.add(key)


def _commit(root_fd, messages):
    raw = _encode({"messages": messages, "schema": SCHEMA})
    _require(
        len(raw) <= MAX_STATE,
        "full",
        "store byte limit reached; acknowledge and prune, or use a new store",
    )
    # The lock is held, so any existing temporary is an abandoned commit.
    try:
        os.unlink(TEMP, dir_fd=root_fd)
    except FileNotFoundError:
        pass
    fd = os.open(
        TEMP,
        os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW,
        0o600,
        dir_fd=root_fd,
    )
    try:
        remaining = memoryview(raw)
        while remaining:
            written = os.write(fd, remaining)
            if not written:
                raise OSError("no progress writing inbox state")
            remaining = remaining[written:]
        _sync(fd)
    finally:
        os.close(fd)
    os.replace(TEMP, STATE, src_dir_fd=root_fd, dst_dir_fd=root_fd)
    _sync(root_fd)


def _received(messages, inbox, message_id):
    for item in messages:
        if item["id"] == message_id and item["to"] == inbox:
            return item
    raise InboxError("missing", "message is not in this inbox")


def _header(item):
    return {name: item[name] for name in sorted(FIELDS - {"body"})} | {
        "pruned": item["body"] is None
    }


def _page(items, limit, after):
    _require(
        type(limit) is int and 1 <= limit <= MAX_PAGE,
        "invalid",
        f"limit must be 1 to {MAX_PAGE}",
    )
    _require(type(after) is int and after >= 0, "invalid", "after must be >= 0")
    rest = [item for item in items if item["seq"] > after]
    page = [_header(item) for item in rest[:limit]]
    return {
        "messages": page,
        "next_after": page[-1]["seq"] if len(rest) > limit else None,
    }


class Store:
    """Each operation reopens and revalidates the explicit root and state."""

    def __init__(self, root, clock=time.time_ns):
        self.root, self.clock = root, clock

    @contextmanager
    def _open(self, write=False):
        try:
            fd = _open_root(self.root)
            try:
                if write:
                    _lock(fd)
                yield fd
            finally:
                os.close(fd)
        except OSError as error:
            raise InboxError(
                "io", "storage failed; outcome may be unknown, retry the same request"
            ) from error

    def init(self):
        with self._open(write=True) as fd:
            _require(
                set(os.listdir(fd)) <= {TEMP},
                "exists",
                "init requires an empty directory",
            )
            _commit(fd, [])
        return {"initialized": True}

    def send(self, sender, to, key, body):
        _require(_matches(NAME, to), "invalid", "invalid inbox name")
        return self._append(sender, key, body, to=to)

    def reply(self, inbox, message_id, key, body):
        return self._append(inbox, key, body, parent_id=message_id)

    def _append(self, sender, key, body, to=None, parent_id=None):
        _require(_matches(NAME, sender), "invalid", "invalid inbox name")
        _require(_matches(KEY, key), "invalid", "invalid idempotency key")
        size = _body_bytes(body)
        with self._open(write=True) as fd:
            messages = _load(fd)
            thread = None
            if parent_id is not None:
                parent = _received(messages, sender, parent_id)
                to, thread = parent["from"], parent["thread"]
            message_id = _identity(sender, to, key, parent_id, body)
            for item in messages:
                if (item["from"], item["key"]) == (sender, key):
                    _require(
                        item["id"] == message_id,
                        "conflict",
                        "key already binds a different payload or destination",
                    )
                    # The earlier writer may have died before its directory sync.
                    _sync(fd)
                    return {"duplicate": True, "message": _header(item)}
            _require(
                len(messages) < MAX_RECORDS,
                "full",
                "store record limit reached; use a new store",
            )
            item = {
                "ack": False,
                "body": body,
                "bytes": size,
                "from": sender,
                "id": message_id,
                "key": key,
                "reply_to": parent_id,
                "seq": len(messages) + 1,
                "thread": thread or message_id,
                "time_ms": max(0, self.clock() // 1_000_000),
                "to": to,
            }
            _commit(fd, messages + [item])
            return {"duplicate": False, "message": _header(item)}

    def unread(self, inbox, limit=20, after=0):
        _require(_matches(NAME, inbox), "invalid", "invalid inbox name")
        with self._open() as fd:
            items = [m for m in _load(fd) if m["to"] == inbox and not m["ack"]]
        return _page(items, limit, after)

    def thread(self, inbox, message_id, limit=20, after=0):
        with self._open() as fd:
            messages = _load(fd)
        mine = [m for m in messages if inbox in (m["from"], m["to"])]
        root = next((m["thread"] for m in mine if m["id"] == message_id), None)
        _require(root is not None, "missing", "message is not visible to this inbox")
        return _page([m for m in mine if m["thread"] == root], limit, after)

    def peek(self, inbox, message_id):
        with self._open() as fd:
            item = _received(_load(fd), inbox, message_id)
        return {"message": _header(item), "untrusted_body": item["body"]}

    def ack(self, inbox, message_id):
        with self._open(write=True) as fd:
            messages = _load(fd)
            item = _received(messages, inbox, message_id)
            if item["ack"]:
                _sync(fd)
            else:
                item["ack"] = True
                _commit(fd, messages)
            return {"message": _header(item)}

    def prune(self, inbox, keep):
        _require(_matches(NAME, inbox), "invalid", "invalid inbox name")
        _require(type(keep) is int and keep >= 0, "invalid", "keep must be >= 0")
        with self._open(write=True) as fd:
            messages = _load(fd)
            held = [
                m
                for m in messages
                if m["to"] == inbox and m["ack"] and m["body"] is not None
            ]
            dropped = held[: max(0, len(held) - keep)]
            for item in dropped:
                item["body"] = None
            if dropped:
                _commit(fd, messages)
            return {"pruned": len(dropped)}


def _safe(text):
    return "".join(
        "\\\\"
        if char == "\\"
        else char
        if char.isprintable()
        else char.encode("unicode_escape").decode("ascii")
        for char in text
    )


def _human(result):
    lines = []
    items = result.get("messages", [result["message"]] if "message" in result else [])
    for item in items:
        flags = ("acknowledged" if item["ack"] else "unread") + (
            " pruned" if item["pruned"] else ""
        )
        lines.append(f"#{item['seq']} {item['id']} {flags}")
        lines.append(
            f"  {item['from']} -> {item['to']} key={item['key']}"
            f" bytes={item['bytes']} time_ms={item['time_ms']}"
        )
        if item["reply_to"]:
            lines.append(f"  reply_to={item['reply_to']} thread={item['thread']}")
    if "messages" in result:
        lines.append(f"{len(items)} message(s)")
        if result["next_after"] is not None:
            lines.append(f"more: --after {result['next_after']}")
    if "untrusted_body" in result:
        body = result["untrusted_body"]
        lines.append("untrusted body:" if body is not None else "body pruned")
        if body is not None:
            lines.extend("  | " + _safe(line) for line in body.split("\n"))
    for name in ("duplicate", "initialized", "pruned"):
        if name in result:
            lines.append(f"{name}: {str(result[name]).lower()}")
    return "\n".join(lines)


def _parser():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--store", required=True, help="absolute private directory")
    parser.add_argument("--json", action="store_true", help="machine-readable output")
    commands = parser.add_subparsers(dest="command", required=True)

    def command(name, text, *options):
        sub = commands.add_parser(name, help=text, allow_abbrev=False)
        for option in options:
            if option in ("--limit", "--after"):
                sub.add_argument(
                    option, type=int, default=20 if option == "--limit" else 0
                )
            elif option == "--keep":
                sub.add_argument(option, type=int, required=True)
            else:
                dest = "sender" if option == "--from" else None
                sub.add_argument(option, required=True, dest=dest)

    command("init", "initialize an empty private directory")
    command("send", "send stdin as a message", "--from", "--to", "--key")
    command("reply", "reply with stdin", "--inbox", "--id", "--key")
    command("list", "list unread headers", "--inbox", "--limit", "--after")
    command("thread", "list thread headers", "--inbox", "--id", "--limit", "--after")
    command("peek", "show one message, unacknowledged", "--inbox", "--id")
    command("ack", "acknowledge one message", "--inbox", "--id")
    command("prune", "drop old acknowledged bodies", "--inbox", "--keep")
    return parser


def _stdin_body():
    raw = sys.stdin.buffer.read(MAX_BODY + 1)
    _require(len(raw) <= MAX_BODY, "invalid", f"body exceeds {MAX_BODY} bytes")
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError:
        raise InboxError("invalid", "body must be valid UTF-8") from None


def _run(args):
    store = Store(args.store)
    if args.command == "init":
        return store.init()
    if args.command == "send":
        return store.send(args.sender, args.to, args.key, _stdin_body())
    if args.command == "reply":
        return store.reply(args.inbox, args.id, args.key, _stdin_body())
    if args.command == "list":
        return store.unread(args.inbox, args.limit, args.after)
    if args.command == "thread":
        return store.thread(args.inbox, args.id, args.limit, args.after)
    if args.command == "prune":
        return store.prune(args.inbox, args.keep)
    return getattr(store, args.command)(args.inbox, args.id)


def main(argv=None):
    args = _parser().parse_args(argv)
    try:
        result = _run(args)
    except InboxError as error:
        if args.json:
            text = _encode({"error": error.code, "message": str(error)}).decode()
        else:
            text = f"error[{error.code}]: {error}"
        print(text, file=sys.stderr)
        return 2
    text = _encode(result) if args.json else _human(result).encode("utf-8")
    sys.stdout.buffer.write(text + b"\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
