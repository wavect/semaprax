"""PATH shim used only by bench.py: run the explicit real clang at a chosen level.

The SEMAPRAX native driver invokes `clang ... -O2 ...` from PATH. This shim
requires exactly one `-O2`, substitutes the requested level (`-O0` or `-O2`),
keeps every other flag (including `-Werror`), records a copy of the emitted C
source, and execs the caller-named compiler. It never edits the C source.
"""
import os
import shutil
import sys

real, level = os.environ["RATTLE_REAL_CLANG"], os.environ["RATTLE_OPT"]
args = sys.argv[1:]
if level not in ("-O0", "-O2") or args.count("-O2") != 1 or not os.path.isabs(real):
    sys.stderr.write("rattle clang shim: expected one -O2 from the SEMAPRAX driver and an absolute clang\n")
    sys.exit(97)
args = [level if arg == "-O2" else arg for arg in args]
sources = [arg for arg in args if arg.endswith(".c")]
keep = os.environ.get("RATTLE_KEEP_C")
if keep and len(sources) == 1:
    shutil.copyfile(sources[0], keep)
os.execv(real, [real, *args])
