"""Write a standalone Lean proof using the models' private definitions.

The order and names are fixed. No receipt, external program or path argument
participates. The checker source is included verbatim, including its proofs.
"""

from pathlib import Path
import sys


HERE = Path(__file__).resolve().parent


def combined():
    names = ("ListUncons.lean", "ListConsStores.lean", "ListGrowth.lean")
    models = [(HERE / name).read_bytes() for name in names]
    checker = (HERE / "ListExport.lean").read_bytes()
    header = b"import ListCell\n"
    if not all(m.startswith(header) for m in models) or not checker.startswith(b"import Frame\n" + header):
        raise ValueError("review the models' imports before joining them")
    # Keep one import block so all sets of private declarations are in scope.
    parts = [checker, *(m[len(header):] for m in models)]
    for stem in ("ListActionLog", "ListActionBytes", "ListAction", "ListActionRoots",
                 "ListConsAction", "ListConsRoots", "ListGrowLog",
                 "ListGrowAction", "ListGrowRoots"):
        parts.append((HERE / (stem + ".lean.inc")).read_bytes())
    return b"\n".join(parts)


if __name__ == "__main__":
    sys.stdout.buffer.write(combined())
