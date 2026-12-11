from pathlib import Path
import json
import os
import signal
import subprocess
import sys
import time

root = Path(sys.argv[-1]).resolve()
env = {**os.environ, **json.loads((root / 'env.json').read_text())}
args = json.loads((root / 'args.json').read_text())
timeout = 270
peak = 0
start = time.monotonic()
with (root / 'link.log').open('w') as log:
    p = subprocess.Popen(args, cwd=env['CARGO_MANIFEST_DIR'], env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
    aborted = None
    while p.poll() is None:
        raw = subprocess.run(['ps', '-o', 'rss=', '-p', str(p.pid)], capture_output=True, text=True).stdout.strip()
        pressure = subprocess.run(['sysctl', '-n', 'kern.memorystatus_vm_pressure_level'], capture_output=True, text=True).stdout.strip()
        if raw.isdigit():
            peak = max(peak, int(raw))
        if (pressure.isdigit() and int(pressure) > 1) or peak > 7 * 1024 * 1024 or time.monotonic() - start > timeout:
            aborted = {'pressure': pressure, 'rss': peak}
            os.killpg(p.pid, signal.SIGTERM)
            try:
                p.wait(timeout=3)
            except subprocess.TimeoutExpired:
                os.killpg(p.pid, signal.SIGKILL)
                p.wait()
            break
        time.sleep(2)
receipt = {'mode': 'link', 'status': p.returncode, 'peak_rss_kib': peak, 'elapsed_seconds': round(time.monotonic() - start, 2), 'aborted': aborted}
(root / 'link-receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
print(receipt)
if p.returncode:
    print((root / 'link.log').read_text()[-9000:])
    sys.exit(1)
