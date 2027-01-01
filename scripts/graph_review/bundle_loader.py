"""Import the compiler's embedded verifier from one digest-checked archive.

The launcher passes this text with python -c, followed by the archive path,
its expected digest, the entry module and that module's own arguments.
Modules run only from the verified bytes in memory, never from loose files.
"""

import hashlib
from importlib.machinery import ModuleSpec
import os
from pathlib import Path
import re
import stat
import sys
from types import ModuleType

MAX_ARCHIVE = 8 << 20
MAX_MODULES = 256
HEADER = re.compile(rb"([a-z][a-z0-9_]{0,63}\.py) (0|[1-9][0-9]{0,6})\n")


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def read(path):
    before = path.lstat()
    if not stat.S_ISREG(before.st_mode):
        raise ValueError("invalid verifier archive")
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
    with os.fdopen(os.open(path, flags), "rb") as stream:
        opened = os.fstat(stream.fileno())
        if not stat.S_ISREG(opened.st_mode) or not os.path.samestat(before, opened):
            raise ValueError("verifier archive changed before opening")
        data = stream.read(MAX_ARCHIVE + 1)
    if len(data) > MAX_ARCHIVE:
        raise ValueError("verifier archive too large")
    return data


def parse(data):
    """Split repeated "name length LF bytes" entries. Allow no slack."""
    modules = {}
    offset = 0
    while offset < len(data):
        header = HEADER.match(data, offset)
        if header is None:
            raise ValueError("malformed verifier archive")
        name = header[1].decode("ascii")
        end = header.end() + int(header[2])
        if end > len(data) or name in modules or len(modules) == MAX_MODULES:
            raise ValueError("malformed verifier archive")
        modules[name] = data[header.end() : end]
        offset = end
    return modules


class Bundle:
    def __init__(self, path, expected):
        self.path = path
        self.root = path.parent
        data = read(path)
        if digest(data) != expected:
            raise ValueError("verifier archive digest mismatch")
        self.expected = expected
        self.modules = parse(data)
        self.digests = {name: digest(text) for name, text in self.modules.items()}

    def paths(self):
        """Reread the whole archive, then name every module it contains."""
        if digest(read(self.path)) != self.expected:
            raise ValueError("verifier archive drift")
        return [self.root / name for name in sorted(self.modules)]

    def digest(self, path):
        """Identify the exact bytes used for imports, or None if not ours."""
        return self.digests.get(path.name) if path.parent == self.root else None

    def find_spec(self, name, path=None, target=None):
        if path is not None or name + ".py" not in self.modules:
            return None
        spec = ModuleSpec(name, self, origin=str(self.root / (name + ".py")))
        spec.has_location = True
        return spec

    def create_module(self, spec):
        return None

    def exec_module(self, module):
        self.run(module.__spec__.name + ".py", module)

    def run(self, filename, module):
        origin = str(self.root / filename)
        code = compile(self.modules[filename], origin, "exec", dont_inherit=True)
        exec(code, module.__dict__)


def main():
    _, location, expected, entry, *arguments = sys.argv
    path = Path(location)
    bundle = Bundle(path.parent.resolve() / path.name, expected)
    if entry not in bundle.modules:
        raise ValueError("missing verifier entry")
    sys.modules["bundle_loader"] = sys.modules["__main__"]
    sys.meta_path.insert(0, bundle)
    import review

    review._bundle = bundle
    module = ModuleType("__main__")
    module.__file__ = str(bundle.root / entry)
    sys.argv = [module.__file__, *arguments]
    sys.modules["__main__"] = module
    return bundle, entry, module


if __name__ == "__main__":
    try:
        _bundle, _entry, _module = main()
    except (ImportError, OSError, ValueError) as error:
        print("Verifier archive refused.", ascii(str(error))[:512], file=sys.stderr)
        sys.exit(2)
    _bundle.run(_entry, _module)
