from pathlib import Path
import hashlib
import json
import os
import re
import subprocess
import sys

if len(sys.argv) != 4:
    sys.exit("usage: prepare.py REPO SCRATCH TARGET_DEBUG")
repo, scratch, debug = (Path(arg).resolve() for arg in sys.argv[1:])
packet = Path(__file__).resolve().parent
inputs = json.loads((packet / 'inputs.json').read_text())
revision = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=repo, text=True).strip()
if revision != inputs['source_revision']:
    sys.exit('source checkout has a different revision')
if subprocess.check_output(['git', 'status', '--porcelain=v1'], cwd=repo):
    sys.exit('source checkout must be clean')
for path, owner in inputs['owners'].items():
    if owner.get('original') is not None:
        actual = hashlib.sha256((repo / path).read_bytes()).hexdigest()
        if actual != owner['original']:
            sys.exit(f"source owner drift: {path}")
for path, expected in inputs['dependencies'].items():
    with (debug / path).open('rb') as binary:
        actual = hashlib.file_digest(binary, 'sha256').hexdigest()
    if actual != expected:
        sys.exit(f"dependency drift: {path}")
compiler = subprocess.check_output(['rustc', '-Vv'], text=True)
if not all(line in compiler for line in inputs['compiler_bind']):
    sys.exit("Rust compiler or target differs from the measured owner")
scratch.mkdir(parents=True, exist_ok=True)
generated = scratch / "generated"
generated.mkdir()
generator = scratch / "diagnostic-generator"
env = {**os.environ, "TMPDIR": str(scratch), "CARGO_MANIFEST_DIR": str(repo), "OUT_DIR": str(generated)}
subprocess.run(
    ["rustc", "--edition=2021", str(repo / "build.rs"), "-o", str(generator)],
    cwd=repo, env=env, check=True, timeout=30,
)
subprocess.run([str(generator)], cwd=repo, env=env, check=True, timeout=30, stdout=subprocess.DEVNULL)
for name, expected in inputs["diagnostic_tables"].items():
    if hashlib.sha256((generated / name).read_bytes()).hexdigest() != expected:
        sys.exit(f"generated diagnostic table drift: {name}")
stage = scratch / "stage"
stage.mkdir()

def links(destination, original):
    for entry in original.iterdir():
        if entry.name not in {'.git', 'target'}:
            (destination / entry.name).symlink_to(entry)

def digest(value):
    return hashlib.sha256(value.encode()).hexdigest()

def read(path):
    return (repo / path).read_text()

edits = {}

def write(path, source):
    path = Path(path)
    parent = stage
    for part in path.parts[:-1]:
        parent /= part
        if parent.is_symlink():
            original = parent.resolve()
            parent.unlink()
            parent.mkdir()
            links(parent, original)
        elif not parent.exists():
            parent.mkdir()
    target = stage / path
    target.unlink(missing_ok=True)
    target.write_text(source)
    base = repo / path
    edits[str(path)] = {
        "original": hashlib.sha256(base.read_bytes()).hexdigest() if base.is_file() else None,
        "staged": digest(source),
    }

def one(source, before, after):
    assert source.count(before) == 1, before
    return source.replace(before, after, 1)

links(stage, repo)
path = 'src/lib.rs'
s = one(read(path), '#[cfg(test)]\nmod test_allocation_observer;', '#[cfg(opt892_scope)]\nmod test_allocation_observer;')
s += '''
fn main() {
    let name = std::env::args().nth(1).expect("one exact test selector");
    std::thread::Builder::new().name(name.clone()).stack_size(2 << 20)
        .spawn(move || cleanup_plan::opt892_scope_run(&name)).unwrap().join()
        .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
    println!("original selector PASS");
}
'''
write(path, s)
path = 'src/cleanup_plan.rs'
write(path, read(path) + '\n#[cfg(opt892_scope)]\npub(crate) use replay::opt892_scope_run;\n')
prefix = 'src/cleanup_plan/replay'
path = prefix + '.rs'
s = read(path)
start = s.index('#[cfg(test)]\nthread_local! {\n    static SKELETON_MATERIALIZATIONS')
end = s.index('\n}', s.index('fn reset_skeleton_materializations', start)) + 2
s = s[:start] + s[start:end].replace('cfg(test)', 'cfg(opt892_scope)') + s[end:]
s = one(s, '#[cfg(test)]\nuse std::cell::Cell;', '#[cfg(opt892_scope)]\nuse std::cell::Cell;')
s += '''
#[cfg(opt892_scope)]
pub(crate) fn opt892_scope_run(name: &str) {
    ordinary_plan_history::completed_fork::emission::neutral::scope_run(name)
}
'''
write(path, s)
def expose(path, signature):
    s = read(path)
    pattern = r'#\[cfg\(test\)\](\s+' + re.escape(signature) + ')'
    s, count = re.subn(pattern, r'#[cfg(opt892_scope)]\1', s)
    assert count == 1, (path, signature)
    write(path, s)

path = 'src/diagnostic.rs'
write(path, one(read(path), '#[cfg_attr(test, derive(Eq, PartialEq))]', '#[cfg_attr(opt892_scope, derive(Eq, PartialEq))]'))
expose(prefix + '/allocation.rs', 'pub(super) fn with_skeleton_limit(')
expose(prefix + '/skeleton_work.rs', 'pub(super) fn new(')
history = prefix + '/ordinary_plan_history'
fork = history + '/completed_fork'
for owner, fixture, start, end in [
    (history, 'tests.rs', 'pub(super) fn program()', '\nfn budget'),
    (fork, 'tests.rs', 'pub(super) fn fixture()', '\npub(super) fn inputs'),
]:
    data = read(owner + '/' + fixture)
    a = data.index(start)
    b = data.index(end, a)
    write(owner + '/scope_fixture.rs', 'use super::*;\n' + data[a:b])
    path = owner + '.rs'
    write(path, one(read(path), '#[cfg(test)]\nmod tests;', '#[cfg(opt892_scope)]\n#[path = "' + owner.split('/')[-1] + '/scope_fixture.rs"]\nmod tests;'))

neutral = fork + '/emission/neutral'
path = neutral + '.rs'
s = read(path).replace('cfg(test)', 'cfg(opt892_scope)')
s = s.replace('cfg_attr(not(test), allow(unused_labels))', 'cfg_attr(not(opt892_scope), allow(unused_labels))')
s += '\n#[cfg(opt892_scope)]\npub(super) use tests::scope_run;\n'
s = s.replace('pub(super) use tests::scope_run;', 'pub(in crate::cleanup_plan::replay) use tests::scope_run;')
write(path, s)

path = neutral + '/tests.rs'
s = read(path)
selectors = re.findall(r'#\[test\]\nfn (\w+)\(', s)
assert len(selectors) == 5
s = s.replace('#[test]\nfn ', 'fn ')
s += '\npub(in crate::cleanup_plan::replay) fn scope_run(name: &str) {\n    match name {\n'
s += ''.join(f'        "{name}" => {name}(),\n' for name in selectors)
s += '        _ => panic!("unknown #892 selector {name}"),\n    }\n}\n'
write(path, s)
expose(fork + '/emission/retained.rs', 'pub(super) fn before_neutral(')

for path, owner in edits.items():
    if owner['staged'] != inputs['owners'][path]['staged']:
        sys.exit(f"scoped stage drift: {path}")
assert selectors == inputs['selectors']

def expand(value):
    return value.replace('<REPO>', str(repo)).replace('<SCRATCH>', str(scratch)).replace('<DEBUG>', str(debug))

args = [expand(value) for value in inputs['arguments']]
env = {name: expand(value) for name, value in inputs['environment'].items()}
(scratch / 'args.json').write_text(json.dumps(args, indent=2))
(scratch / 'env.json').write_text(json.dumps(env, indent=2))
(scratch / 'scope.json').write_text(json.dumps({"selectors": selectors, "edits": edits}, indent=2))
print(f'Staged {len(selectors)} exact owner selectors with {len(edits)} scoped files in {scratch}')
