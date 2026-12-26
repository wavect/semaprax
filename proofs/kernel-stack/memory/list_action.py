"""Write a standalone Lean proof using both models' private definitions.

The order and names are fixed. No receipt, external program or path argument
participates. The checker source is included verbatim, including its proofs.
"""

from pathlib import Path
import sys


HERE = Path(__file__).resolve().parent


def combined():
    model = (HERE / "ListUncons.lean").read_bytes()
    checker = (HERE / "ListExport.lean").read_bytes()
    header = b"import ListCell\n"
    if not model.startswith(header) or not checker.startswith(b"import Frame\n" + header):
        raise ValueError("review the two models' imports before joining them")
    # Keep one import block so both sets of private declarations are in scope.
    parts = [checker, model[len(header):]]
    for stem in ("ListActionLog", "ListActionBytes", "ListAction", "ListActionRoots"):
        parts.append((HERE / (stem + ".lean.inc")).read_bytes())
    return b"\n".join(parts)


if __name__ == "__main__":
    sys.stdout.buffer.write(combined())
