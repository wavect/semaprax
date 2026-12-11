"""Install the exact candidate into a prepared #892 scope on the external SSD."""
from pathlib import Path
import hashlib
import json
import os
import subprocess
import sys

scope, repo = (Path(arg).resolve() for arg in sys.argv[1:])
packet = Path(__file__).resolve().parent
target = Path('src/cleanup_plan/replay/ordinary_plan_history/completed_fork/emission/neutral.rs')
physical = repo / target

def sha(data):
    return hashlib.sha256(data).hexdigest()

def alias(source):
    source = source.replace('cfg(test)', 'cfg(opt892_scope)')
    source = source.replace('cfg_attr(not(test), allow(unused_labels))',
                            'cfg_attr(not(opt892_scope), allow(unused_labels))')
    return source + '\n#[cfg(opt892_scope)]\npub(in crate::cleanup_plan::replay) use tests::scope_run;\n'

expected = json.loads((packet / 'successor.json').read_text())
assert subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=repo, text=True).strip() == expected['recorded_commit']
assert not subprocess.check_output(['git', 'status', '--porcelain=v1'], cwd=repo)
old = physical.read_bytes()
patch = packet / 'successor.patch'
assert sha(patch.read_bytes()) == expected['patch_sha256']
assert sha((packet / 'receipt.json').read_bytes()) == expected['predecessor_receipt_sha256']
subprocess.run(['git', 'apply', '--check', str(patch)], cwd=repo, check=True)
assert sha(old) == expected['before']
staged = scope / 'stage' / target
assert not staged.is_symlink() and staged.read_text() == alias(old.decode())

# Keep the five original selector bodies exact. The additional scratch
# selector reuses the complete original byte-cut body for the flat-tail input.
test_file = scope / 'stage' / target.with_suffix('') / 'tests.rs'
s = test_file.read_text()
a = s.index('fn neutral_many_exact_short_and_positive_floor_keep_complete_drop()')
b = s.index('\npub(in crate::cleanup_plan::replay) fn scope_run', a)
original = s[a:b].strip()
extra_name = 'neutral_flat_tail_exact_short_and_positive_floor_keep_complete_drop'
extra = (original
    .replace('neutral_many_exact_short_and_positive_floor_keep_complete_drop', extra_name)
    .replace('run_many(&program, 8, usize::MAX, true, false)', 'run_many(&program, 3, usize::MAX, true, true)')
    .replace('NEUTRAL_MANY_BYTE_FRONTIER', 'NEUTRAL_FLAT_TAIL_BYTE_FRONTIER'))
assert extra.count('run_many(&program, 3, usize::MAX, true, true)') == 1
entry = '        _ => panic!("unknown #892 selector {name}"),'
assert s.count(entry) == 1
test_file.write_text(s[:b] + '\n' + extra + '\n'
                     + s[b:].replace(entry, f'        "{extra_name}" => {extra_name}(),\n{entry}'))

# Generate both tables from the checked patch on the physical candidate,
# restoring the clean source checkout before any source inverse can run.
env = {**os.environ, 'TMPDIR':str(scope), 'CARGO_MANIFEST_DIR':str(repo), 'OUT_DIR':str(scope / 'generated')}
try:
    subprocess.run(['git', 'apply', str(patch)], cwd=repo, check=True)
    successor = physical.read_bytes()
    assert sha(successor) == expected['candidate']
    staged.write_text(alias(successor.decode()))
    subprocess.run([str(scope / 'diagnostic-generator')], env=env, cwd=repo,
                   stdout=subprocess.DEVNULL, check=True, timeout=30)
finally:
    physical.write_bytes(old)
assert not subprocess.check_output(['git', 'status', '--porcelain=v1'], cwd=repo)
for name, digest in expected['generated_tables'].items():
    assert sha((scope / 'generated' / name).read_bytes()) == digest, name

bind = scope / 'scope.json'
manifest = json.loads(bind.read_text())
manifest['edits'][str(target)]['staged'] = sha(staged.read_bytes())
manifest['edits'][str(test_file.relative_to(scope / 'stage'))]['staged'] = sha(test_file.read_bytes())
manifest['selectors'].append(extra_name)
bind.write_text(json.dumps(manifest, indent=2)+'\n')

assert manifest['selectors'] == [row['selector'] for row in expected['selectors']]
assert {name: row['staged'] for name, row in manifest['edits'].items()} == expected['scope_files']
for name, digest in expected['scope_files'].items():
    assert sha((scope / 'stage' / name).read_bytes()) == digest, name
