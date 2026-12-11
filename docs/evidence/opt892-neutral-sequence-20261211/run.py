from pathlib import Path
import hashlib
import json
import os
import subprocess
import sys

if len(sys.argv) not in {2, 3}:
    sys.exit('usage: run.py SCOPE [RECEIPT]')
scope = Path(sys.argv[1]).resolve()
expected_path = (Path(sys.argv[2]) if len(sys.argv) == 3 else Path(__file__).resolve().parent / 'receipt.json')
runners = json.loads((scope / "scope.json").read_text())["selectors"]
environment = {**os.environ, "TMPDIR": str(scope)}
out = scope / 'runtime'
out.mkdir(exist_ok=True)
binary = scope / 'runner'
with binary.open('rb') as image:
    receipt = {'binary_sha256': hashlib.file_digest(image, 'sha256').hexdigest(), 'selectors': []}
for selector in runners:
    log = out / (selector + '.log')
    with log.open('wb') as stream:
        result = subprocess.run([binary, selector], env=environment, stdout=stream, stderr=subprocess.STDOUT, timeout=90)
    body = log.read_bytes()
    receipt['selectors'].append({'selector': selector, 'status': result.returncode, 'sha256': hashlib.sha256(body).hexdigest(), 'passed': result.returncode == 0 and b'original selector PASS' in body})
    print(selector, result.returncode, flush=True)
    print(body.decode(errors='replace')[-3500:], flush=True)
(out / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
if not all(row['passed'] for row in receipt['selectors']):
    sys.exit(1)

expected = json.loads(expected_path.read_text())
if receipt['selectors'] != expected['selectors']:
    sys.exit('selector receipts differ from the recorded fixture results')
print(f"all {len(expected['selectors'])} selector receipts match the recorded fixture results")
