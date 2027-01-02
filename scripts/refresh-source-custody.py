#!/usr/bin/env python3
"""Refresh the current-source custody pins after an intentional edit.

Run from a checkout whose edited sources are final:

    python3 scripts/refresh-source-custody.py --label <short-change-label>

Ordinary V24 packing, `--check` and the Python readers use the standard library.
Dense V24/V28 and legacy V22/V23 packing fallbacks require zopfli==0.4.3.

The script never edits the sources you changed.  It rebinds only the custody
records that authenticate *current* bytes, in this order:

Before each overlay pass, the merged projection reader authenticates its sealed
join and rebinds live members with registered predecessors. For a first
edit to a member, pass --projection-base HEAD before committing to archive
the prior bytes. They must match the existing member pin and sealed join.

1. finite overlay v2 page (`docs/evidence/finite-source-overlay-v2-20261018`):
   every composed MAIN_E177 row whose physical file no longer matches its
   current pin gets the new `[length, sha256]` pin, and its previous pin is
   appended as a named view (`whole-pre-overlay-v2-current` on the first
   drift of an original row, the supplied label afterwards).  A drifted
   original row that is not yet a replacement is admitted as an `old519_index`
   replacement in predecessor order.  The new bytes are archived under
   `e/<sha256>`.  The V11/V12 name and digest encoding preserves the entire logical page,
   including every existing row, view and unknown field;
2. the policy's page pin, the POLICY/REPLACEMENTS constants in
   `overlay_page.py` and `src/source_reflows_merge/main_e177_overlay_v2.rs`;
3. the pin chain overlay_page.py -> guard_payload.py -> check-source.py (x2)
   and verify-or-refresh.py;
4. `docs/evidence/a3-e47-final-custody-20261016/{hir,projection}.json`:
   sources, chunks and closure come from the canonical-byte generator; current registration chains and production/test roles are regenerated,
   while other existing class metadata is retained;
5. declared-history current pins and exact current-to-predecessor inverses,
   after the overlay reader pins settle; sealed predecessor archives stay fixed;
6. V20 and incoming 064 ingress pins and inverses after the overlay sources settle;
7. `docs/evidence/source-boundary-domains-20261016/current-domains.json`
   (members and the three full-manifest/raw/production digests).

Every rewritten record is re-validated with the repository's own decoder
(overlay compose + physical/archive check) or with a port of the Rust check
(edge text at offset, domain digests) before anything is written.

`--check` reports drift in every custody family without writing and exits
nonzero when a refresh is needed. A brand-new file that must become an
overlay *addition* (new compiled child of the source-inventory carrier) is
reported, not admitted: add it by hand as in d70e4af22 (policy/page additions,
both ADDITIONS constants and a `main_e177_overlay_compiled.rs` arm), then rerun.
"""
from contextlib import contextmanager
from functools import cache
from pathlib import Path
from runpy import run_path
import argparse, base64, copy, hashlib, json, re, subprocess, sys

OVERLAY_DIR = 'docs/evidence/finite-source-overlay-v2-20261018'
POLICY = OVERLAY_DIR + '/policy.json'
PAGE = OVERLAY_DIR + '/page.json'
OVERLAY_PY = OVERLAY_DIR + '/overlay_page.py'
OVERLAY_RS = 'src/source_reflows_merge/main_e177_overlay_v2.rs'
OVERLAY_COMPILED_RS = 'src/source_reflows_merge/main_e177_overlay_compiled.rs'
GUARD = 'docs/evidence/main-e177-final-source-binding-20261017/guard_payload.py'
GUARD_HOLDERS = (
    'docs/evidence/accepted-final6-source-binding-20261017/check-source.py',
    'docs/evidence/accepted-strict-guard-generation-20261017/check-source.py',
    'docs/evidence/main043-independent-custody-20261016/verify-or-refresh.py',
)
AUTHORITY_DIR = 'docs/evidence/a3-e47-final-custody-20261016'
AUTHORITY_GENERATOR = 'docs/evidence/canonical-byte-source-20261022/current-source-authority.py'
DOMAINS = 'docs/evidence/source-boundary-domains-20261016/current-domains.json'
DOMAIN_BASE = {
    'hir': ('docs/evidence/source-boundary-domains-20261016/hir-complete-a82e-manifest.json',
            'ed7cdfdf39c3cfe6a90ba84764ca643716b9ac4883757dbbd0efc3d6b9a53abd'),
    'projection': ('docs/evidence/source-boundary-domains-20261016/projection-complete-a82e-manifest.json',
                   'f943a9f16b7f4bb1f2b4f0574d8e07db57e275661211f523c9f79217922937ee'),
}
PRE_OVERLAY = 'whole-pre-overlay-v2-current'
INGRESS = 'docs/evidence/ordinary-ingress-successor-20261026/current-inputs.json'
INGRESS_RS = 'src/source_reflows_merge/ordinary_plan_inputs.rs'
V20_INGRESS = 'src/source_reflows_merge/main_e177_overlay_digests_v13/controller_transport.json'
INCOMING_064 = 'src/source_reflows_merge/main_e177_overlay_incoming064.json'
V20_SOURCES = (
    OVERLAY_PY, OVERLAY_RS, OVERLAY_DIR + '/overlay_page_codecs.py',
    'src/source_reflows_merge/main_e177_overlay_fragments_v3.rs',
)
sha = lambda b: hashlib.sha256(b).hexdigest()

# Keep the standalone CLI and file-path readers on the same inverse.
_INVERSE = run_path(str(Path(__file__).with_name('source_byte_inverse.py')))


def line_inverse(current_lines, previous_lines):
    """Build ascending byte-offset replacements from two sequences of UTF-8 lines."""
    from difflib import SequenceMatcher
    from itertools import accumulate

    offsets = list(accumulate(map(len, current_lines), initial=0))
    edits = []
    matcher = SequenceMatcher(None, current_lines, previous_lines, autojunk=False)
    for tag, start, end, prior_start, prior_end in matcher.get_opcodes():
        if tag != 'equal':
            after = b''.join(current_lines[start:end]).decode()
            before = b''.join(previous_lines[prior_start:prior_end]).decode()
            edits.append([offsets[start], after, before])
    return edits


def replay_text_inverse(current, edits):
    """Apply the Rust reader's exact range and text checks against each successive buffer."""
    current.decode()
    restored = bytearray(current)
    for start, after, before in reversed(edits):
        assert type(start) is int and 0 <= start <= len(restored)
        # Even an empty edit must start on a UTF-8 boundary. A matching
        # complete UTF-8 string then guarantees its end is a boundary too.
        assert start == len(restored) or restored[start] & 0xc0 != 0x80
        expected = after.encode()
        end = start + len(expected)
        assert end <= len(restored) and restored.startswith(expected, start)
        restored[start:end] = before.encode()
    return bytes(restored)


MERGED_PROJECTION = 'src/source_reflows_merge/final_ready_inputs/merged_projection.rs'


def refresh_merged_projection(repo, projection_base=None):
    """Update live pins only after reconstructing the complete sealed join."""
    text = repo.raw(MERGED_PROJECTION).decode()

    def table(name):
        marker = f'const {name}:'
        assert text.count(marker) == 1
        return text.split(marker)[1].split('= &[\n', 1)[1].split('\n];', 1)[0]

    previous = {}
    for line in table('BEFORE_PROJECTION_REFRESH').splitlines():
        source, size, digest = json.loads('[' + line.strip()[1:-2] + ']')
        assert source not in previous and re.fullmatch('[a-f0-9]{64}', digest)
        data = repo.raw(f'e/{digest}')
        assert (len(data), sha(data)) == (size, digest), source
        previous[source] = data

    additions = {}
    current = table('CURRENT_PARTS')
    rows, changed = [], []
    live, sealed = hashlib.sha256(), hashlib.sha256()
    live_size = sealed_size = 0
    for line in current.splitlines():
        prefix, size, digest = line.rsplit(', ', 2)
        assert size.isdecimal() and re.fullmatch(r'"[a-f0-9]{64}"\),', digest)
        source = prefix.split('"')[1]
        assert not source or (source.startswith(('src/', 'tests/')) and '..' not in Path(source).parts)
        data = repo.raw(source) if source else b'\n'
        expression = ('include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/' + source + '"))'
                      if source else '"\\n"')
        assert prefix == f'    ("{source}", {expression}', source
        assert len(data) <= 2_097_152
        row = f'{prefix}, {len(data)}, "{sha(data)}"),'
        if projection_base and source and source not in previous and row != line:
            prior = subprocess.run(
                ['git', '-C', str(repo.root), 'show', f'{projection_base}:{source}'],
                check=True, capture_output=True).stdout
            assert (len(prior), sha(prior)) == (int(size), json.loads(digest[:-2])), source
            archive = f'e/{sha(prior)}'
            if (repo.root / archive).exists():
                assert repo.raw(archive) == prior, archive
            additions[source] = (archive, prior)
        else:
            prior = previous.pop(source, data)
        live.update(data)
        sealed.update(prior)
        live_size += len(data)
        sealed_size += len(prior)
        if row != line:
            changed.append(source)
        rows.append(row)
    assert not previous, 'archived source missing from live join'
    # The complete historical join is independent of every live pin. A new
    # member needs an explicit archive before its current pin can move.
    assert (sealed_size, sealed.hexdigest()) == (
        2368748, '3ba1791efe281653e478dffbb9f94226da071df6dfcbadec174218a2ecd00eab'
    ), f'merged projection needs an authenticated predecessor for {changed}'
    if additions:
        marker = 'const BEFORE_PROJECTION_REFRESH: &[(&str, usize, &str)] = &[\n'
        entries = ''.join(f'    ({json.dumps(path)}, {len(data)}, "{sha(data)}"),\n'
                          for path, (_, data) in additions.items())
        text = replace_once(text, marker, marker + entries, MERGED_PROJECTION)
    text = replace_once(text, current, '\n'.join(rows), MERGED_PROJECTION)
    for name, value in [('CURRENT_LENGTH', str(live_size)), ('CURRENT_SHA', json.dumps(live.hexdigest()))]:
        text, count = re.subn(rf'(?m)^(const {name}: [^=]+ = )[^;]+;', rf'\g<1>{value};', text)
        assert count == 1
    for archive, prior in additions.values():
        repo.write(archive, prior)
    repo.write(MERGED_PROJECTION, text)
    return changed


def refresh_ordinary_ingress(repo):
    """Rebind drifted rows of the physical->latest ordinary-plan successor.

    Each row keeps its sealed `previous_*` pin; only the current pin, its
    `e/` archive and the exact current->previous inverse are recomputed.
    """
    raw = repo.raw(INGRESS)
    packet = json.loads(raw)
    assert (json.dumps(packet, separators=(',', ':')) + '\n').encode() == raw
    changed = []
    for row in packet['rows']:
        live = repo.raw(row['path'])
        if len(live) == row['current_length'] and sha(live) == row['current_sha256']:
            continue
        previous = repo.raw(row['previous_archive'])
        assert len(previous) == row['previous_length'] and sha(previous) == row['previous_sha256']
        # This packet historically uses Unicode line boundaries, including NEL.
        current_lines = [line.encode() for line in live.decode().splitlines(keepends=True)]
        previous_lines = [line.encode() for line in previous.decode().splitlines(keepends=True)]
        inverse = line_inverse(current_lines, previous_lines)
        assert len(inverse) <= 512
        assert replay_text_inverse(live, inverse) == previous
        edits = [dict(after=after, before=before, start_byte=start)
                 for start, after, before in reversed(inverse)]
        row.update(current_length=len(live), current_sha256=sha(live),
                   current_archive=f'e/{sha(live)}', inverse=edits)
        repo.write(f'e/{sha(live)}', live)
        changed.append(row['path'])
    if not changed:
        return []
    new = (json.dumps(packet, separators=(',', ':')) + '\n').encode()
    repo.write(INGRESS, new)
    rs = repo.raw(INGRESS_RS).decode()
    rs = replace_once(rs, f'const LENGTH: usize = {len(raw)};', f'const LENGTH: usize = {len(new)};', INGRESS_RS)
    rs = replace_once(rs, f'const SHA: &str = "{sha(raw)}";', f'const SHA: &str = "{sha(new)}";', INGRESS_RS)
    repo.write(INGRESS_RS, rs)
    return changed


MAIN043_SUCCESSORS = 'docs/evidence/source-coverage-254-20261024/latest-to-successors.json'
MAIN043_SUCCESSORS_RS = 'src/source_reflows_merge/runtime_json.rs'


def v20_inverse(live, previous):
    """Produce the V20 byte-slice edits with UTF-8 boundaries."""
    from difflib import SequenceMatcher
    from itertools import accumulate

    a = live.decode().splitlines(keepends=True)
    b = previous.decode().splitlines(keepends=True)
    offsets = list(accumulate((len(line.encode()) for line in a), initial=0))
    # Keep matching tokens within changed lines. Some lines embed complete
    # source tables, so replacing entire lines can duplicate large snapshots.
    tokens = re.compile(r'\w+|[^\w\s]|\s+')
    edits = []
    for tag, i, j, k, l in SequenceMatcher(None, a, b, autojunk=False).get_opcodes():
        if tag == 'equal':
            continue
        now, prior = ''.join(a[i:j]), ''.join(b[k:l])
        first, last = tokens.findall(now), tokens.findall(prior)
        cuts = list(accumulate((len(token.encode()) for token in first), initial=offsets[i]))
        for change, x, y, u, v in SequenceMatcher(None, first, last, autojunk=False).get_opcodes():
            if change != 'equal':
                edits.append([cuts[x], cuts[y], ''.join(last[u:v])])
    return edits


def replay_byte_inverse(data, edits):
    if not edits:
        return data
    try:
        return _INVERSE['replay'](data, ((start, end, prior, None) for start, end, prior in edits))
    except _INVERSE['InverseError'] as error:
        raise AssertionError(str(error)) from error


def refresh_v20_ingress(repo):
    """Rebind the V20 live sources while preserving the sealed predecessor set."""
    def encode(value):
        return (json.dumps(value, separators=(',', ':'), ensure_ascii=False) + '\n').encode()

    def pin(data):
        return dict(length=len(data), sha256=sha(data))

    def acquire(record):
        data = repo.raw(f"e/{record['sha256']}")
        assert pin(data) == record, 'invalid V20 source archive'
        return data

    raw = repo.raw(V20_INGRESS)
    packet = json.loads(raw)
    assert encode(packet) == raw
    ingress = packet['v20_shared_ingress']
    assert ingress['schema'] == 'semaprax.v20-shared-source-ingress.v2'
    assert ingress['source_kind'] == 'ACTUAL_CURRENT_TO_ENTIRE_PRE_V20_PHYSICAL_STAGE'
    assert tuple(ingress['sources']) == tuple(row['source'] for row in ingress['records']) == V20_SOURCES
    archives = {}
    changed = []
    for row in ingress['records']:
        current, previous = acquire(row['current']), acquire(row['previous'])
        assert replay_byte_inverse(current, row['edits']) == previous, 'invalid retained V20 inverse'
        live = repo.raw(row['source'])
        if live == current:
            continue
        inverse = v20_inverse(live, previous)
        assert replay_byte_inverse(live, inverse) == previous
        descriptor = pin(live)
        archive = f"e/{descriptor['sha256']}"
        if (repo.root / archive).exists():
            assert repo.raw(archive) == live
        row.update(current=descriptor, edits=inverse)
        archives[archive] = live
        changed.append(row['source'])
    if changed:
        for archive, data in archives.items():
            repo.write(archive, data)
        repo.write(V20_INGRESS, encode(packet))
    return changed


def refresh_incoming_064(repo):
    """Keep the live reader bound to its original, complete inverse inputs."""
    def encode(rows):
        return (json.dumps(rows, separators=(',', ':'), ensure_ascii=False) + '\n').encode()

    raw = repo.raw(INCOMING_064)
    rows = json.loads(raw)
    assert encode(rows) == raw
    changed = []
    for row in rows:
        current = repo.raw(row['path'])
        live = row['live']
        if live['length'] == len(current) and live['sha256'] == sha(current):
            continue
        epoch = repo.raw(f"e/{row['current_sha256']}")
        assert len(epoch) == row['current_length'] and sha(epoch) == row['current_sha256']
        prior = repo.raw(f"e/{live['sha256']}")
        assert len(prior) == live['length'] and sha(prior) == live['sha256']
        assert replay_byte_inverse(prior, live['edits']) == epoch
        edits = v20_inverse(current, epoch)
        assert replay_byte_inverse(current, edits) == epoch
        digest = sha(current)
        repo.write(f'e/{digest}', current)
        live.update(length=len(current), sha256=digest, edits=edits)
        changed.append(row['path'])
    if changed:
        payload = encode(rows)
        assert len(payload) <= 2 * 1024 * 1024
        repo.write(INCOMING_064, payload)
    return changed


def unique_inverse(live, target):
    """String pairs the Rust reader applies with `replacen(after, before, 1)`
    after asserting `matches(after).count() == 1` and a non-empty `after`."""
    import difflib
    a, b = live.splitlines(keepends=True), target.splitlines(keepends=True)
    hunks = [op for op in difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes() if op[0] != 'equal']
    current, pairs = list(a), []
    for _, i1, i2, j1, j2 in reversed(hunks):  # descending: earlier lines keep their indexes
        lo, hi = i1, i2
        while True:
            after = ''.join(current[lo:hi])
            text = ''.join(current)
            if after and text.count(after) == 1:
                break
            assert lo > 0 or hi < len(current), 'no unique context'
            lo, hi = max(lo - 1, 0), min(hi + 1, len(current))
        before = ''.join(current[lo:i1]) + ''.join(b[j1:j2]) + ''.join(current[i2:hi])
        pairs.append([after, before])
        current[lo:hi] = before.splitlines(keepends=True)
    return pairs


def apply_unique(text, pairs):
    for after, before in pairs:
        assert after and text.count(after) == 1
        text = text.replace(after, before, 1)
    return text


def refresh_main043_successors(repo):
    """Rebind drifted physical rows of the main043 RAW latest->checkpoint edge.

    The sealed checkpoint pin, archive and every sealed inverse pair stay; a
    physical->previous-current prefix is prepended so the reader still
    reconstructs the identical checkpoint from the complete new bytes.
    """
    raw = repo.raw(MAIN043_SUCCESSORS)
    packet = json.loads(raw)
    assert (json.dumps(packet, indent=2) + '\n').encode() == raw
    changed = []
    for row in packet['rows']:
        live = repo.raw(row['source'])
        if len(live) == row['length'] and sha(live) == row['sha256']:
            continue
        previous = repo.raw(f"e/{row['sha256']}")
        assert len(previous) == row['length'] and sha(previous) == row['sha256']
        checkpoint = repo.raw(row['archive'])
        assert row['archive'] == f"e/{row['checkpoint_sha256']}"
        assert len(checkpoint) == row['checkpoint_length'] and sha(checkpoint) == row['checkpoint_sha256']
        assert apply_unique(previous.decode(), row['inverse']).encode() == checkpoint
        prefix = unique_inverse(live.decode(), previous.decode())
        inverse = prefix + row['inverse']
        assert apply_unique(live.decode(), inverse).encode() == checkpoint
        row.update(length=len(live), sha256=sha(live), inverse=inverse)
        repo.write(f'e/{sha(live)}', live)
        changed.append(row['source'])
    if not changed:
        return []
    new = (json.dumps(packet, indent=2) + '\n').encode()
    repo.write(MAIN043_SUCCESSORS, new)
    rs = repo.raw(MAIN043_SUCCESSORS_RS).decode()
    rs = replace_once(rs, f'        {len(raw)},\n        "{sha(raw)}",',
                      f'        {len(new)},\n        "{sha(new)}",', MAIN043_SUCCESSORS_RS)
    repo.write(MAIN043_SUCCESSORS_RS, rs)
    return changed


DECLARED_HISTORY = 'docs/evidence/declared-history-inputs-20261105'
DECLARED_HISTORY_RS = 'src/source_reflows/declared_history_inputs.rs'


def refresh_declared_history(repo):
    """Rebind complete current-to-history inverses after the overlay pins settle.

    Authenticate both sealed archives and replay the original inverse first.
    Preserve every historical byte, provenance field and unrelated table row.
    """
    with repo.stage_writes():
        return _rebind_declared_history(repo)


def _rebind_declared_history(repo):
    changed = []
    parts = sorted((repo.root / DECLARED_HISTORY).glob('part-*.json'))
    if not parts:
        return changed
    holder = repo.raw(DECLARED_HISTORY_RS).decode()
    for path in parts:
        relative = str(path.relative_to(repo.root))
        raw = repo.raw(relative)
        rows = json.loads(raw)
        assert (json.dumps(rows, separators=(',', ':')) + '\n').encode() == raw
        source = re.escape(relative)
        pattern = (rf'("{source}",\s*include_str!\(concat!\(\s*env!\("CARGO_MANIFEST_DIR"\),'
                   rf'\s*"/{source}"\s*\)\),\s*){len(raw)},\s*"{sha(raw)}"')
        matches = list(re.finditer(pattern, holder))
        assert len(matches) == 1, f'{relative}: exactly one compiled history-table pin'
        pin = matches[0]
        dirty = False
        for row in rows:
            live = repo.raw(row['source'])
            if len(live) == row['current_bytes'] and sha(live) == row['current_sha256']:
                continue
            current = repo.raw(row['current_archive'])
            previous = repo.raw(row['before_archive'])
            assert len(current) == row['current_bytes'] and sha(current) == row['current_sha256']
            assert len(previous) == row['before_bytes'] and sha(previous) == row['before_sha256']
            assert replay_text_inverse(current, row['inverse']) == previous, (
                'complete declared predecessor must remain identical')
            # Declared history preserves the byte-line segmentation of its original writer.
            inverse = line_inverse(live.splitlines(keepends=True), previous.splitlines(keepends=True))
            assert replay_text_inverse(live, inverse) == previous, (
                'refreshed inverse must restore the complete sealed predecessor')
            archive = f'e/{sha(live)}'
            repo.write(archive, live)
            row.update(current_bytes=len(live), current_sha256=sha(live),
                       current_archive=archive, inverse=inverse)
            changed.append(row['source'])
            dirty = True
        if dirty:
            new = (json.dumps(rows, separators=(',', ':')) + '\n').encode()
            assert len(new) <= 2_097_152, 'unchanged declared-history table cap'
            repo.write(relative, new)
            holder = (holder[:pin.end(1)] + str(len(new)) + ',\n        "' + sha(new) + '"'
                      + holder[pin.end():])
    if changed:
        repo.write(DECLARED_HISTORY_RS, holder)
    return changed


class Repo:
    def __init__(self, root, dry):
        self.root, self.dry, self.written = root, dry, []
        self._pending = None

    def raw(self, path):
        if self._pending is not None and path in self._pending:
            return self._pending[path]
        return (self.root / path).read_bytes()

    def write(self, path, data):
        if isinstance(data, str):
            data = data.encode()
        target = self.root / path
        staged = self._pending is not None and path in self._pending
        if (staged or target.exists()) and self.raw(path) == data:
            return False
        if self._pending is not None:
            self._pending[path] = data
            return True
        self.written.append(path)
        if not self.dry:
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
        return True

    @contextmanager
    def stage_writes(self):
        """Keep pending writes visible to this operation and publish them after validation."""
        assert self._pending is None
        pending = {}
        self._pending = pending
        try:
            yield
        finally:
            self._pending = None
        for path, data in pending.items():
            self.write(path, data)


def replace_once(text, old, new, what):
    assert text.count(old) == 1, f'{what}: expected exactly one {old[:80]!r}'
    return text.replace(old, new, 1)


# ---------------------------------------------------------------- overlay ---
def load_guard(repo):
    path = repo.root / GUARD
    ns = {'__file__': str(path)}
    raw = path.read_bytes()
    ns['_AUTHENTICATED_PROGRAM'] = raw
    exec(compile(raw, str(path), 'exec'), ns)
    ns['_overlay']()  # authenticates overlay_page.py against the guard's pin
    return ns


def compact_v11_names(ov, page, codec='v11'):
    """Choose the smallest sorted name dictionary without changing any V10 byte."""
    counts = {}
    def count(name):
        assert type(name) is str, 'v11 encoding name'
        counts[name] = counts.get(name, 0) + 1
        return name
    ov['v11_names_slots'](page, count)
    candidates = sorted(name for name, frequency in counts.items() if frequency > 1)
    # Large dictionaries retain the original complete sorted dictionary.
    if len(candidates) > 256:
        selected = tuple(candidates)
    else:
        choices = {0: (0, ())}
        for name in candidates:
            size = len(ov['canonical'](name))
            following = {}
            for number, (cost, selected) in choices.items():
                options = (
                    (number, cost + counts[name] * size, selected),
                    (number + 1, cost + size + 1 + counts[name] * len(str(number)), selected + (name,)),
                )
                for new_number, new_cost, new_selected in options:
                    if new_number not in following or new_cost < following[new_number][0]:
                        following[new_number] = (new_cost, new_selected)
            choices = following
        # Dictionary entries have a comma each except for the final entry.
        number, (_, selected) = min(choices.items(), key=lambda item: (item[1][0] - bool(item[0]), item[0]))
    names = list(selected)
    indices = {name: index for index, name in enumerate(names)}
    encoded = ov['v11_names_slots'](page, lambda name: indices.get(name, name))
    if codec == 'v13':
        result = ov['encode_v13_names'](encoded, names)
        inverse = ov['expand_v13_packed'](result)
    elif codec == 'v12':
        result = ov['encode_v12_names'](encoded, names)
        inverse = ov['expand_v12_packed'](result)
    else:
        assert codec == 'v11', 'known wire encoding'
        result = dict(schema=ov['V11_SCHEMA'], names=names, page=encoded)
        inverse = ov['expand_v11_names'](result)
    assert len(ov['canonical'](result)) <= ov['PAGE_CAP'], f"unchanged wire cap: {len(ov['canonical'](result))}/{ov['PAGE_CAP']}"
    assert ov['canonical'](inverse) == ov['canonical'](page), 'ENTIRE V10 page inverse'
    return result


def refresh_distinct_owner_offsets(text, carriers, updates):
    import ast
    table = re.search(r"^ finite_distinct_owners=(\{[^\n]*\})$", text, re.M)
    assert table is not None, 'missing exact distinct-owner offsets'
    previous = ast.literal_eval(table[1])
    current = dict(previous)
    for (carrier, source), offsets in previous.items():
        if carrier not in updates:
            continue
        literal = 'include_str!("' + carriers[carrier]['base'] + source + '")'
        data = updates[carrier].decode()
        hits = tuple(match.start() for match in re.finditer(re.escape(literal), data))
        assert len(hits) == len(offsets), (carrier, source, 'distinct owner count changed')
        current[carrier, source] = hits
    if current == previous:
        return text
    return text[:table.start(1)] + repr(current) + text[table.end(1):]


def refresh_strict_module_pins(repo, guard, updates):
    config = copy.deepcopy(guard['CONFIG'])
    for source, data in updates.items():
        for table in ('modules', 'carriers'):
            if source in config[table]:
                config[table][source].update(length=len(data), sha256=sha(data))
    raw = refresh_distinct_owner_offsets(repo.raw(GUARD).decode(), config['carriers'], updates)
    if config != guard['CONFIG']:
        candidate = guard['_encode_configuration'](config)
        assert guard['_decode_configuration'](copy.deepcopy(candidate)) == config
        path = str(guard['_CONFIG_PATH'].relative_to(repo.root))
        old_config = repo.raw(path)
        new_config = (json.dumps(candidate, ensure_ascii=False, separators=(',', ':')) + '\n').encode()
        assert len(new_config) <= guard['_OVERLAY_NS']['PAGE_CAP']
        repo.write(f'e/{sha(old_config)}', old_config)
        repo.write(path, new_config)
        raw = replace_once(raw, f'_CONFIG_LENGTH={len(old_config)}', f'_CONFIG_LENGTH={len(new_config)}', GUARD)
        raw = replace_once(raw, f"_CONFIG_SHA256='{sha(old_config)}'", f"_CONFIG_SHA256='{sha(new_config)}'", GUARD)
    return repo.write(GUARD, raw)


def partitioned_zopfli(raw, split, iterations):
    """Write two DEFLATE parts with one sliding window and one zlib wrapper."""
    import ctypes as c
    import struct
    import zlib
    from zopfli import zopfli as extension

    # The pinned Zopfli build exports the C options and streaming encoder.
    native = c.CDLL(extension.__file__)
    runtime = c.CDLL('ucrtbase' if sys.platform == 'win32' else None)
    runtime.free.argtypes = [c.c_void_p]
    runtime.free.restype = None

    class Options(c.Structure):
        _fields_ = [(field, c.c_int) for field in (
            'verbose', 'verbose_more', 'numiterations', 'blocksplitting',
            'blocksplittinglast', 'blocksplittingmax',
        )]

    native.ZopfliInitOptions.argtypes = [c.POINTER(Options)]
    native.ZopfliInitOptions.restype = None
    deflate = native.ZopfliDeflatePart
    deflate.argtypes = [
        c.POINTER(Options), c.c_int, c.c_int, c.c_char_p, c.c_size_t, c.c_size_t,
        c.POINTER(c.c_ubyte), c.POINTER(c.c_void_p), c.POINTER(c.c_size_t),
    ]
    deflate.restype = None
    options = Options()
    native.ZopfliInitOptions(c.byref(options))
    options.blocksplittingmax = 0
    output, size, bit = c.c_void_p(), c.c_size_t(), c.c_ubyte()
    try:
        parts = ((0, split), (split, len(raw)))
        for (start, end), count in zip(parts, iterations, strict=True):
            options.numiterations = count
            deflate(
                c.byref(options), 2, end == len(raw), raw, start, end,
                c.byref(bit), c.byref(output), c.byref(size),
            )
        data = b'\x78\xda' + c.string_at(output, size.value) + struct.pack('>I', zlib.adler32(raw))
    finally:
        runtime.free(output)
    assert zlib.decompress(data) == raw
    return data


def try_dense_v24(overlay, page, compress):
    """Retry V24's exact digest trailer with a denser single DEFLATE stream."""
    assert page.get('schema') == overlay['V20_SCHEMA']
    raw = overlay['canonical'](page)
    assert len(raw) <= overlay['V21_OUTPUT_CAP']
    trailer = bytearray()

    def digest_slot(match):
        trailer.extend(base64.urlsafe_b64decode(match[1] + b'='))
        return bytes([1])

    skeleton = overlay['_V24_DIGEST_LITERAL'].sub(digest_slot, raw)
    if not trailer:
        return None
    packed = compress(skeleton + bytes([0]) + trailer)
    wire = dict(schema=overlay['V24_SCHEMA'], length=len(raw), sha256=sha(raw),
                payload=overlay['encode_base92'](packed).decode('ascii'))
    if len(overlay['canonical'](wire)) > overlay['PAGE_CAP']:
        return None
    assert overlay['expand_compressed_page'](wire) == page
    return wire


def encode_overlay_page(overlay, page, schema, *, retry_v24=False):
    dense_v28 = 'V28_SCHEMA' in overlay and schema == overlay['V28_SCHEMA']
    dense_v29 = 'V29_SCHEMA' in overlay and schema == overlay['V29_SCHEMA']
    dense_v30 = 'V30_SCHEMA' in overlay and schema == overlay['V30_SCHEMA']
    dense_v37 = 'V37_SCHEMA' in overlay and schema == overlay['V37_SCHEMA']
    dense_v36 = 'V36_SCHEMA' in overlay and schema == overlay['V36_SCHEMA']
    dense_v35 = 'V35_SCHEMA' in overlay and schema == overlay['V35_SCHEMA']
    dense_v34 = 'V34_SCHEMA' in overlay and schema == overlay['V34_SCHEMA']
    dense_v33 = 'V33_SCHEMA' in overlay and schema == overlay['V33_SCHEMA']
    dense_v32 = 'V32_SCHEMA' in overlay and schema == overlay['V32_SCHEMA']
    dense_v31 = 'V31_SCHEMA' in overlay and schema == overlay['V31_SCHEMA']
    if not (dense_v28 or dense_v29 or dense_v30 or dense_v31 or dense_v32 or dense_v33 or dense_v34 or dense_v35 or dense_v36 or dense_v37) and schema not in (overlay['V22_SCHEMA'], overlay['V23_SCHEMA']):
        return overlay['encode_compressed_page'](page, schema)
    from importlib.metadata import PackageNotFoundError, version

    required = ('Dense V24/V28/V29/V30/V31/V32/V33/V34/V35/V36/V37 and V22/V23 repacking requires zopfli==0.4.3; run with '
                'uv run --no-project --with zopfli==0.4.3 python')
    try:
        installed = version('zopfli')
        from zopfli.zlib import compress
    except (PackageNotFoundError, ImportError) as error:
        raise RuntimeError(required) from error
    if installed != '0.4.3':
        raise RuntimeError(required)

    assert page.get('schema') == overlay['V20_SCHEMA']
    raw = overlay['canonical'](page)
    assert len(raw) <= overlay['V21_OUTPUT_CAP']
    def dense_references(encoder='try_encode_v28'):
        # Both initial packing and byte-for-byte replay must choose the
        # first dense stream that fits the existing one-page limit.
        # Reserve the expensive final pass for a page that would otherwise
        # overflow. Existing streams must replay at their original setting.
        for iterations in (20, 100, 200, 800):
            compact = overlay[encoder](
                page, lambda data, count=iterations: compress(
                    data, numiterations=count, blocksplittingmax=0))
            if compact is not None:
                return compact
        return None

    if dense_v37:
        compact = dense_references('try_encode_v37')
        assert compact is not None, 'v37 missing fields or over page cap'
        return compact

    if dense_v36:
        compact = dense_references('try_encode_v36')
        assert compact is not None, 'v36 missing fields or over page cap'
        return compact

    if dense_v35:
        compact = dense_references('try_encode_v35')
        assert compact is not None, 'v35 missing fields or over page cap'
        return compact

    if dense_v34:
        compact = dense_references('try_encode_v34')
        assert compact is not None, 'v34 missing fields or over page cap'
        return compact

    if dense_v33:
        compact = dense_references('try_encode_v33')
        assert compact is not None, 'v33 missing fields or over page cap'
        return compact

    if dense_v32:
        compact = dense_references('try_encode_v32')
        assert compact is not None, 'v32 missing fields or over page cap'
        return compact

    if dense_v31:
        compact = dense_references('try_encode_v31')
        assert compact is not None, 'v31 missing fields or over page cap'
        return compact

    if dense_v30:
        compact = dense_references('try_encode_v30')
        assert compact is not None, 'v30 missing fields or over page cap'
        return compact

    if dense_v29:
        compact = dense_references('try_encode_v29')
        assert compact is not None, 'v29 missing fields or over page cap'
        return compact

    if dense_v28:
        # A committed V28 page must re-encode byte for byte with the same
        # compressor used below. The codec's zlib default is for small inputs.
        compact = dense_references()
        assert compact is not None, 'v28 missing fields or over page cap'
        return compact
    if retry_v24:
        # If V24 would need dense packing, first factor references to
        # existing binary digests. Preserve V24 on pages with no aliases.
        if 'try_encode_v25' in overlay:
            compact = overlay['try_encode_v25'](
                page, lambda data: compress(data, numiterations=20, blocksplittingmax=0))
            if compact is not None:
                return compact
        if 'try_encode_v26' in overlay:
            # Preserve the first successful representation. Retry only when
            # this page actually uses filename references and exceeds the cap.
            for iterations in (20, 80, 160):
                compact = overlay['try_encode_v26'](
                    page, lambda data, count=iterations: compress(
                        data, numiterations=count, blocksplittingmax=0))
                if compact is not None:
                    return compact
        if 'try_encode_v27' in overlay:
            # As for V26, preserve the first complete encoding that fits.
            # Repeated module paths can add enough data to need a denser
            # representation even after factoring out the filenames.
            for iterations in (20, 80, 160):
                compact = overlay['try_encode_v27'](
                    page, lambda data, count=iterations: compress(
                        data, numiterations=count, blocksplittingmax=0))
                if compact is not None:
                    return compact
            # This is the same V27 frame and decoder. A boundary inside
            # the large source inventories can improve the DEFLATE tables
            # even after more iterations on one stream failed to fit.
            if len(raw) > overlay['PAGE_CAP']:
                compact = overlay['try_encode_v27'](
                    page, lambda data: partitioned_zopfli(
                        data, 110_000, (40, 20)) if len(data) > 110_000 else
                    compress(data, numiterations=20, blocksplittingmax=0))
                if compact is not None:
                    return compact
        if 'try_encode_v28' in overlay:
            # First exhaust the available V27 encodings. The new reader can
            # recover the V27 frame before expanding any path or digest.
            compact = dense_references()
            if compact is not None:
                return compact
        # Retain the original bytes whenever the default split budget fits.
        # A growing inventory can benefit from more DEFLATE block boundaries
        # before the binary trailer. The wire and decoded caps stay fixed.
        # Spend additional search effort only after both established V24
        # encodings overflow. Keep the same framing and byte-for-byte checks.
        for iterations, split_limit in ((20, 15), (20, 0), (80, 0), (160, 0)):
            dense = try_dense_v24(
                overlay, page,
                lambda data, limit=split_limit, count=iterations: compress(
                    data, numiterations=count, blocksplittingmax=limit),
            )
            if dense is not None:
                return dense
    # Retain the established encoding whenever it fits the one-page cap.
    digest = sha(raw)
    encode = base64.b85encode if schema == overlay['V22_SCHEMA'] else overlay['encode_base92']
    # If bounded block splitting cannot fit, let the compressor choose
    # additional block boundaries before reporting that the page is full.
    for iterations, split_limit in ((20, 15), (80, 15), (160, 0)):
        compressed = compress(raw, numiterations=iterations, blocksplittingmax=split_limit)
        payload = encode(compressed).decode('ascii')
        wire = dict(schema=schema, length=len(raw), sha256=digest, payload=payload)
        if len(overlay['canonical'](wire)) <= overlay['PAGE_CAP']:
            assert overlay['expand_compressed_page'](wire) == page
            return wire
    # A forced block boundary improves compression of the large V23 inventory
    # while preserving the same canonical JSON, DEFLATE codec and page cap.
    if schema == overlay['V23_SCHEMA'] and len(raw) > 127_500:
        for split, iterations in ((127_500, (180, 180)), (125_025, (220, 500))):
            packed = partitioned_zopfli(raw, split, iterations)
            wire = dict(schema=schema, length=len(raw), sha256=digest,
                        payload=encode(packed).decode('ascii'))
            if len(overlay['canonical'](wire)) <= overlay['PAGE_CAP']:
                assert overlay['expand_compressed_page'](wire) == page
                return wire
    raise AssertionError(f'{schema} compressed page exceeds its one-page cap')


def overlay_row_drift(repo, rows):
    for row in rows:
        source, pin = row['source'], row['current']
        path = repo.root / source
        if path.is_file():
            data = repo.raw(source)
            if len(data) != pin['length'] or sha(data) != pin['sha256']:
                yield source, data, pin


def overlay_archive_gaps(repo, rows):
    """Yield each overlay pin whose retained archive is absent or holds other bytes.

    A refresh archives every pinned source under `e/<sha256>`. A pin whose
    archive never reached the repository fails the Rust view gate with a bare
    `missing`, long after the refresh that lost it, so report it here by name.
    """
    verdicts = {}

    def verdict(pin):
        archive = pin.get('archive')
        if not isinstance(archive, str):
            return 'no archive'
        key = (archive, pin['length'], pin['sha256'])
        if key not in verdicts:
            path = repo.root / archive
            if not path.is_file() or path.is_symlink():
                verdicts[key] = 'missing'
            else:
                data = repo.raw(archive)
                held = len(data) == pin['length'] and sha(data) == pin['sha256']
                verdicts[key] = None if held else 'length or digest'
        return verdicts[key]

    def walk(row):
        pins = [('current', row['current'])] if 'current' in row else []
        for name, pin in pins + [(view.get('name'), view) for view in row.get('views', ())]:
            reason = verdict(pin)
            if reason:
                yield row['source'], name, pin.get('archive'), reason
        for child in row.get('fragments', ()):
            yield from walk(child)

    for row in rows:
        yield from walk(row)


def compact_addition_fragments(ov, before, compact):
    """Use V7 addition positions in the three authenticated root lists."""
    prior = [row['source'] for row in before['rows']]
    assert len(prior) == 519 and len(set(prior)) == len(prior)
    additions = {row['source']: index for index, row in enumerate(compact['additions'], 519)}
    assert len(additions) == len(compact['additions']) and additions.keys().isdisjoint(prior)

    references = []
    seen = set()
    retained = None
    for row in compact['replacements']:
        if 'old519_index' not in row:
            continue
        index, _, _, fragments = row['old519_index']
        assert type(index) is int and 0 <= index < len(prior)
        if prior[index] not in ov['V3_ROOTS'] or fragments is None:
            continue
        for fragment in fragments:
            if fragment.keys() != {'canonical_source'}:
                continue
            path = fragment['canonical_source']
            if path not in additions:
                continue
            # V27 and its successors require a repeated literal source path.
            # Keep the first repeated eligible spelling in traversal order.
            if retained is None and path in seen and re.fullmatch(r'src/[A-Za-z0-9_./-]{1,512}', path):
                retained = path
            seen.add(path)
            references.append(fragment)
    for fragment in references:
        path = fragment['canonical_source']
        if path != retained:
            fragment['canonical_source'] = additions[path]


def refresh_overlay_v21(repo, guard, before, policy, wire, original, label, admit, attach_fragments=None):
    """Refresh the V21 transport while keeping both historical input sets."""
    ov = guard['_OVERLAY_NS']
    logical = ov['expand_compressed_page'](wire)
    successor = ov['_v20_successor'](logical, ov['V21_OUTPUT_CAP'])
    rows = {row['source']: copy.deepcopy(row) for row in original['rows']}
    base = {row['source']: row for row in before['rows']}
    if admit:
        lookup = OVERLAY_COMPILED_RS.replace('compiled.rs', 'lookup.rs')
        header = 'pub(crate) fn compiled(source: &str) -> Option<&\'static str> {\n    match source {\n'
        arms = ''.join(f'        {json.dumps(s)} => Some(include_str!("../../{s}")),\n'
                       for s, _ in admit)
        repo.write(lookup, replace_once(repo.raw(lookup).decode(), header, header + arms, lookup))
    changed = []
    for source, previous in admit:
        current = repo.raw(source)
        assert source not in rows and current != previous
        current_sha = sha(current)
        repo.write(f'e/{current_sha}', current)
        views = []
        if previous is not None:
            previous_sha = sha(previous)
            repo.write(f'e/{previous_sha}', previous)
            views.append(dict(name=label, length=len(previous), sha256=previous_sha, archive=f'e/{previous_sha}'))
        rows[source] = dict(
            source=source, compiled=True,
            current=dict(length=len(current), sha256=current_sha, archive=f'e/{current_sha}'),
            views=views,
        )
        changed.append(source)
    for parent, children in (attach_fragments or {}).items():
        assert parent in ov['V3_ROOTS']
        fragments = rows[parent].setdefault('fragments', [])
        assert not {child['source'] for child in fragments}.intersection(children)
        fragments.extend(rows[child] for child in children)
    for source, current, old in overlay_row_drift(repo, rows.values()):
        if not label:
            raise SystemExit('--label is required when overlay rows drifted')
        row = rows[source]
        digest = sha(current)
        name = PRE_OVERLAY if source in base and old == base[source]['current'] else label
        view = dict(name=name, **old)
        if view not in row['views']:
            row['views'].append(view)
        row['current'] = dict(old, length=len(current), sha256=digest, archive=f'e/{digest}')
        repo.write(f'e/{digest}', current)
        changed.append(source)
    strict_carriers = {source: repo.raw(source) for source in guard['CONFIG']['carriers']}
    if not changed:
        if refresh_strict_module_pins(repo, guard, strict_carriers):
            return [], repo.raw(OVERLAY_PY)
        return []
    for row in rows.values():
        if 'fragments' in row:
            row['fragments'] = [copy.deepcopy(rows[child['source']]) for child in row['fragments']]
    owner = successor['registration']['owner']
    declaration = successor['registration']['text'].encode()
    owner_raw = repo.raw(owner)
    assert owner_raw.count(declaration) == 1
    start = owner_raw.index(declaration)
    assert owner_raw[start - 2:start] == b'\n\n'
    successor['current'] = rows[successor['source']]['current']
    successor['registration'].update(current=rows[owner]['current'], start=start)

    edges = ov['edges'](before)
    combined = list(rows.values())
    policy['new_fragment_edges'] = [dict(parent=parent, child=child)
                                    for parent, child in ov['edges'](dict(rows=combined))
                                    if (parent, child) not in edges]
    policy['replacements'] = []
    policy['additions'] = []
    compact = dict(schema=ov['V8_SCHEMA'], index=1, total_pages=1,
                   predecessor=policy['predecessor'], replacements=[], additions=[])
    carriers = {binding[1] for binding in ov['V8_CARRIERS']}

    def packed(row):
        result = copy.deepcopy(row)
        if row['source'] in (*ov['V3_ROOTS'], *carriers) and 'fragments' in row:
            result['fragments'] = [dict(canonical_source=child['source']) for child in row['fragments']]
        return result

    for index, prior in enumerate(before['rows']):
        source = prior['source']
        row = rows[source]
        if row == prior and source != successor['source']:
            continue
        policy['replacements'].append(source)
        current = packed(row)
        fragments = current.get('fragments') if row.get('fragments') != prior.get('fragments') else None
        if fragments is not None and source not in ov['V3_ROOTS'] and source not in carriers:
            compact['replacements'].append(current)
        else:
            count = len(prior['views'])
            assert row['views'][:count] == prior['views']
            compact['replacements'].append(dict(old519_index=[index, row['current'], row['views'][count:], fragments]))
    for source, row in rows.items():
        if source not in base:
            policy['additions'].append(dict(source=source, compiled=row['compiled']))
            compact['additions'].append(packed(row))

    compact_addition_fragments(ov, before, compact)
    v9 = ov['transform_v9_pin_slots'](compact, True)
    v9['schema'] = ov['V9_SCHEMA']
    v10 = ov['encode_v10_with_prefixes'](v9, logical['page']['archive_prefixes'])
    v11 = ov['transform_v11_digest_slots'](v10, True)
    v11['schema'] = ov['V11_SCHEMA']
    cap = ov['V21_OUTPUT_CAP']
    # V12 is an intermediate source representation. V20 and the compressed
    # page below still enforce their own decoded and physical transport caps.
    v12 = ov['encode_v12_view_labels'](v11, ov['SOURCE_CAP'])
    v20 = ov['encode_v20'](ov['encode_v20_compact_inner'](v12, cap), successor, cap)
    # Older checkouts only expose V23. For current pages, group digest bytes
    # before compression so ordinary source updates have room under the cap.
    encode_v24 = ov.get('try_encode_v24')
    # A changed dense page advances to differential columns. An unchanged
    # page returned above without rewriting its historical representation.
    if 'V37_SCHEMA' in ov and wire['schema'] in (ov['V36_SCHEMA'], ov['V37_SCHEMA']):
        encoded = encode_overlay_page(ov, v20, ov['V37_SCHEMA'])
    elif 'V36_SCHEMA' in ov and wire['schema'] in (ov['V35_SCHEMA'], ov['V36_SCHEMA']):
        encoded = encode_overlay_page(ov, v20, ov['V36_SCHEMA'])
    elif 'V35_SCHEMA' in ov and wire['schema'] in (ov['V34_SCHEMA'], ov['V35_SCHEMA']):
        encoded = encode_overlay_page(ov, v20, ov['V35_SCHEMA'])
    elif 'V34_SCHEMA' in ov and wire['schema'] in (ov['V33_SCHEMA'], ov['V34_SCHEMA']):
        encoded = encode_overlay_page(ov, v20, ov['V34_SCHEMA'])
    elif 'V33_SCHEMA' in ov and wire['schema'] in (ov['V32_SCHEMA'], ov['V33_SCHEMA']):
        encoded = encode_overlay_page(ov, v20, ov['V33_SCHEMA'])
    elif 'V32_SCHEMA' in ov and wire['schema'] in (ov['V31_SCHEMA'], ov['V32_SCHEMA']):
        encoded = encode_overlay_page(ov, v20, ov['V32_SCHEMA'])
    elif 'V31_SCHEMA' in ov and wire['schema'] in (ov['V30_SCHEMA'], ov['V31_SCHEMA']):
        encoded = encode_overlay_page(ov, v20, ov['V31_SCHEMA'])
    elif 'V30_SCHEMA' in ov and wire['schema'] in (ov['V29_SCHEMA'], ov['V30_SCHEMA']):
        encoded = encode_overlay_page(ov, v20, ov['V30_SCHEMA'])
    elif 'V29_SCHEMA' in ov and wire['schema'] in (ov['V28_SCHEMA'], ov['V29_SCHEMA']):
        encoded = encode_overlay_page(ov, v20, ov['V29_SCHEMA'])
    else:
        encoded = encode_v24(v20) if encode_v24 is not None else None
    if encoded is None and 'try_encode_v25' in ov:
        encoded = ov['try_encode_v25'](v20)
    if encoded is None:
        encoded = encode_overlay_page(ov, v20, ov['V23_SCHEMA'],
                                      retry_v24=encode_v24 is not None)
    page = ov['canonical'](encoded)
    policy['page'] = dict(path=PAGE, length=len(page), sha256=sha(page))
    policy_bytes = ov['canonical'](policy)
    assert len(policy_bytes) <= ov['PAGE_CAP']
    assert ov['compose_values'](before, policy, ov['parse'](page))['rows'] == combined

    # Keep the existing compact source spellings whenever the source scope
    # stays fixed. For a new path reuse the reader's existing prefix aliases.
    old_py = repo.raw(OVERLAY_PY)
    py = old_py.decode()
    rs = repo.raw(OVERLAY_RS).decode()
    for name, values in (('REPLACEMENTS', policy['replacements']),
                         ('ADDITIONS', [binding['source'] for binding in policy['additions']])):
        if ov[name] == values:
            continue
        aliases = [(key, value) for key, value in ov.items()
                   if key.startswith('_') and isinstance(value, str) and value.endswith('/')]
        def spelling(path):
            return min([repr(path), *(key + '+' + repr(path[len(prefix):])
                                      for key, prefix in aliases if path.startswith(prefix))], key=len)
        py = re.sub(rf'^{name}=\[.*\]$', lambda _: name + '=[' + ','.join(map(spelling, values)) + ']',
                    py, count=1, flags=re.M)
        rs = re.sub(rf'^pub\(super\) const {name}: &\[&str\] = &\[(?s:.*?)\];$',
                    lambda _: f'pub(super) const {name}: &[&str] = &'
                    + json.dumps(values, separators=(',', ':')) + ';', rs, count=1, flags=re.M)
    py = re.sub(r'^POLICY_LENGTH\s*=\s*\d+$', f'POLICY_LENGTH={len(policy_bytes)}', py, count=1, flags=re.M)
    py = re.sub(r"^POLICY_SHA256\s*=\s*'[0-9a-f]{64}'$", f"POLICY_SHA256='{sha(policy_bytes)}'", py, count=1, flags=re.M)
    rs = re.sub(r'^const POLICY_LENGTH: usize = \d+;', f'const POLICY_LENGTH: usize = {len(policy_bytes)};', rs, count=1, flags=re.M)
    rs = re.sub(r'^const POLICY_SHA256: &str = "[0-9a-f]{64}";', f'const POLICY_SHA256: &str = "{sha(policy_bytes)}";', rs, count=1, flags=re.M)
    assert len(py.encode()) <= 65536
    assert sha(policy_bytes) in py and sha(policy_bytes) in rs

    strict_sources = {source: repo.raw(source) for source in (*changed, successor['source'], owner)
                      if source in guard['CONFIG']['modules']}
    strict_sources.update(strict_carriers)
    strict_sources[OVERLAY_RS] = rs.encode()
    refresh_strict_module_pins(repo, guard, strict_sources)

    for path, data in ((PAGE, page), (POLICY, policy_bytes), (OVERLAY_PY, py), (OVERLAY_RS, rs)):
        repo.write(path, data)
    return changed, old_py


def refresh_overlay(repo, label, admit=()):
    guard = load_guard(repo)
    ov = guard['_OVERLAY_NS']
    before = guard['packet_before_overlay']()
    policy_raw, page_raw = repo.raw(POLICY), repo.raw(PAGE)
    assert len(policy_raw) == ov['POLICY_LENGTH'] and sha(policy_raw) == ov['POLICY_SHA256'], \
        'overlay_page.py POLICY pin is already stale; fix it before refreshing'
    policy, wire = ov['parse'](policy_raw), ov['parse'](page_raw)
    assert policy['page']['length'] == len(page_raw) and policy['page']['sha256'] == sha(page_raw)
    wire_schema = wire['schema']
    compressed = wire_schema in ov['COMPRESSED_SCHEMAS']
    assert compressed or wire_schema in (ov['V11_SCHEMA'], ov['V12_SCHEMA'], ov['V13_SCHEMA']), 'known packed wire'
    composed = ov['compose_values'](before, policy, wire)
    gaps = list(overlay_archive_gaps(repo, composed['rows']))
    if gaps:
        raise SystemExit('overlay pins without their retained archive:\n' + '\n'.join(
            f'  {source}: {name}: {archive}: {reason}' for source, name, archive, reason in gaps))
    if repo.dry:
        drifted = [source for source, _, _ in overlay_row_drift(repo, composed['rows'])]
        sources = {row['source'] for row in composed['rows']}
        for source, previous in admit:
            assert source not in sources, f'{source}: already an overlay row'
            assert repo.raw(source) != previous, f'{source}: nothing superseded'
            drifted.append(source)
            sources.add(source)
        if drifted or (not compressed and wire_schema != ov['V13_SCHEMA']):
            # A refresh would replace this page. Its new bytes and archives
            # depend on a historical label and the write-time encoder.
            repo.written.append(PAGE)
        elif compressed:
            carriers = {source: repo.raw(source) for source in guard['CONFIG']['carriers']}
            refresh_strict_module_pins(repo, guard, carriers)
        return drifted, None
    if admit and not label:
        raise SystemExit('--label is required with --admit')
    if compressed:
        with repo.stage_writes():
            return refresh_overlay_v21(repo, guard, before, policy, wire, composed, label, admit)
    old_rows = before['rows']
    position = {r['source']: i for i, r in enumerate(old_rows)}
    replaced = {s: i for i, s in enumerate(policy['replacements'])}
    added = {b['source']: i for i, b in enumerate(policy['additions'])}
    names = wire['names']
    # The caller's label names the complete superseded source directly.
    view_name = label

    def name_slot(name):
        return names.index(name) if name in names else name

    # Register all admitted children before capturing the compiled carrier's
    # current bytes. An intermediate carrier would consume a historical view
    # for a state that was never published.
    if admit:
        for source, _ in admit:
            assert source not in position and source not in added, f'{source}: already an overlay row'
        compiled_rs = repo.raw(OVERLAY_COMPILED_RS).decode()
        head = 'pub(super) fn compiled(source: &str) -> Option<&\'static str> {\n    match source {\n'
        arms = ''.join(f'        {json.dumps(s)} => Some(include_str!("../../{s}")),\n' for s, _ in admit)
        repo.write(OVERLAY_COMPILED_RS, replace_once(compiled_rs, head, head + arms, OVERLAY_COMPILED_RS))

    drift = list(overlay_row_drift(repo, composed['rows']))
    if drift and not label:
        raise SystemExit('--label is required when overlay rows drifted')
    if not drift and not admit and wire_schema == ov['V13_SCHEMA']:
        return []
    if wire_schema in (ov['V12_SCHEMA'], ov['V13_SCHEMA']):
        unpacked = ov['expand_v13_packed'](wire) if wire_schema == ov['V13_SCHEMA'] else ov['expand_v12_packed'](wire)
        wire['page'] = ov['v11_names_slots'](unpacked, name_slot)
    inner = wire['page']
    # Admit an existing compiled file whose current bytes no MAIN_E177 row
    # covers as a new overlay addition: its live bytes become the current pin
    # and the superseded bytes a named view, as d70e4af22 did for new files.
    for source, previous in admit:
        assert source not in position and source not in added, f'{source}: already an overlay row'
        data = repo.raw(source)
        assert data != previous, f'{source}: nothing superseded'
        for blob in (data, previous):
            repo.write(f'e/{sha(blob)}', blob)
        policy['additions'].append(dict(compiled=True, source=source))
        inner['additions'].append(dict(compiled=True, current=[len(data), sha(data)], source=source,
                                       views=[[view_name, len(previous), sha(previous)]]))
        drift.append((source, data, None))
    for source, data, old in drift:
        new_pin = [len(data), sha(data)]
        blob = f'e/{new_pin[1]}'
        repo.write(blob, data)
        if old is None:
            continue  # admitted above
        if source in replaced:
            slot = inner['replacements'][replaced[source]]
            if 'old519_index' in slot:
                ref = slot['old519_index']
                current_slot, views = ref[1], ref[2]
                ref[1] = new_pin
            else:
                current_slot, views = slot['current'], slot['views']
                slot['current'] = new_pin
            prior = old_rows[position[source]]['current']
            first = old == prior
            views.append([name_slot(PRE_OVERLAY if first else view_name)] + copy.deepcopy(current_slot))
        elif source in added:
            slot = inner['additions'][added[source]]
            views = slot['views']
            views.append([name_slot(view_name)] + copy.deepcopy(slot['current']))
            slot['current'] = new_pin
        elif source in position:
            index = position[source]
            order = [position[s] for s in policy['replacements']]
            at = sum(1 for i in order if i < index)
            policy['replacements'].insert(at, source)
            inner['replacements'].insert(
                at, {'old519_index': [index, new_pin, [[name_slot(PRE_OVERLAY), index]], None]})
            replaced = {s: i for i, s in enumerate(policy['replacements'])}
        else:
            raise SystemExit(f'{source}: drifted row is neither predecessor nor addition')
    # Intern repeated new view labels through the existing V11 encoder. Keep
    # every row and view; the encoder proves the entire V10 page round-trip
    # and enforces the unchanged page cap on the resulting wire.
    expanded = ov['v11_names_slots'](
        wire['page'], lambda value: names[value] if type(value) is int else value)
    wire = compact_v11_names(ov, expanded, codec='v13')
    page_bytes = ov['canonical'](wire)
    assert len(page_bytes) <= ov['PAGE_CAP'], 'overlay page exceeds its one-page cap'
    policy['page'] = dict(path=PAGE, length=len(page_bytes), sha256=sha(page_bytes))
    policy_bytes = ov['canonical'](policy)
    # Full decode with the repository's own composer, then authenticate every
    # row's current pin against the physical file and its e/ archive.
    check = ov['compose_values'](before, ov['parse'](policy_bytes), ov['parse'](page_bytes))
    for row in check['rows']:
        path = repo.root / row['source']
        if path.is_file():
            data = path.read_bytes()
            assert [len(data), sha(data)] == [row['current']['length'], row['current']['sha256']], row['source']

    # Policy pins and replacement lists mirrored in Python and Rust.
    py = repo.raw(OVERLAY_PY).decode()
    py = re.sub(r"^POLICY_LENGTH\s*=\s*\d+$", f'POLICY_LENGTH={len(policy_bytes)}', py, count=1, flags=re.M)
    py = re.sub(r"^POLICY_SHA256\s*=\s*'[0-9a-f]{64}'$", f"POLICY_SHA256='{sha(policy_bytes)}'", py, count=1, flags=re.M)
    py = re.sub(r"^REPLACEMENTS\s*=\s*\(.*\)$", lambda _: 'REPLACEMENTS=(' + ','.join(repr(s) for s in policy['replacements']) + ',)', py, count=1, flags=re.M)
    additions = [b['source'] for b in policy['additions']]
    py = re.sub(r"^ADDITIONS\s*=\s*\(.*\)$", lambda _: 'ADDITIONS=(' + ','.join(repr(s) for s in additions) + ',)', py, count=1, flags=re.M)
    rs = repo.raw(OVERLAY_RS).decode()
    rs = re.sub(r'^const POLICY_LENGTH: usize = \d+;', f'const POLICY_LENGTH: usize = {len(policy_bytes)};', rs, count=1, flags=re.M)
    rs = re.sub(r'^const POLICY_SHA256: &str = "[0-9a-f]{64}";', f'const POLICY_SHA256: &str = "{sha(policy_bytes)}";', rs, count=1, flags=re.M)
    rs = re.sub(r'^const REPLACEMENTS: &\[&str\] = &\[.*\];$',
                lambda _: 'const REPLACEMENTS: &[&str] = &' + json.dumps(policy['replacements'], separators=(',', ':')) + ';',
                rs, count=1, flags=re.M)
    rs = re.sub(r'^const ADDITIONS: &\[&str\] = &\[.*\];$',
                lambda _: 'const ADDITIONS: &[&str] = &' + json.dumps(additions, separators=(',', ':')) + ';',
                rs, count=1, flags=re.M)
    for text in (py, rs):
        assert str(len(policy_bytes)) in text and sha(policy_bytes) in text
    assert len(py.encode()) <= 65536, "unchanged Python decoder source cap"
    repo.write(PAGE, page_bytes)
    repo.write(POLICY, policy_bytes)
    old_py = repo.raw(OVERLAY_PY)
    repo.write(OVERLAY_PY, py)
    repo.write(OVERLAY_RS, rs)
    return [d[0] for d in drift], old_py


def rebind(repo, holder, target, old_raw):
    """Replace one exact (length, sha256) pin of `target` inside `holder`."""
    new_raw = repo.raw(target) if not repo.dry else None
    if new_raw is None or new_raw == old_raw:
        return
    text = repo.raw(holder).decode()
    old_sha, new_sha = sha(old_raw), sha(new_raw)
    assert text.count(old_sha) == 1, f'{holder}: pin of {target}'
    text = text.replace(old_sha, new_sha)
    if len(old_raw) != len(new_raw):
        name = Path(target).name
        lines = text.split('\n')
        hits = [i for i, l in enumerate(lines) if (name in l or new_sha in l) and re.search(rf'\b{len(old_raw)}\b', l)]
        assert len(hits) == 1, f'{holder}: length pin of {target}'
        lines[hits[0]] = re.sub(rf'\b{len(old_raw)}\b', str(len(new_raw)), lines[hits[0]], count=1)
        text = '\n'.join(lines)
    repo.write(holder, text)


# -------------------------------------------------------------- authority ---
def registration_edges(classes):
    for row in classes.values():
        for chain in row['chains']:
            yield from chain['edges']


def relocate(repo, classes, read_source=None):
    if read_source is None:
        read_source = cache(repo.raw)
    for edge in registration_edges(classes):
        parent = edge['parent']
        text = read_source(parent)
        needle = edge['text'].encode()
        if text[edge['start']:edge['start'] + len(needle)] == needle:
            continue
        hits = [m.start() for m in re.finditer(re.escape(needle), text)]
        assert hits, f'edge text vanished from {parent}: {edge["text"][:80]!r}'
        # The edge moved with its parent bytes: take the nearest occurrence.
        edge['start'] = min(hits, key=lambda h: abs(h - edge['start']))


def refresh_authority(repo, fast):
    out = repo.root / 'target/refresh-source-custody/authority'
    manifests = {}
    # Use the same physical bytes for both manifests and their registration edges.
    read_source = cache(repo.raw)
    if not fast:
        out.mkdir(parents=True, exist_ok=True)
        subprocess.run([sys.executable, '-X', 'utf8', str(repo.root / AUTHORITY_GENERATOR), '--repo', str(repo.root),
                        '--out', str(out)], check=True)
    for name in ('hir', 'projection'):
        path = f'{AUTHORITY_DIR}/{name}.json'
        raw = repo.raw(path)
        manifest = json.loads(raw)
        assert (json.dumps(manifest, separators=(',', ':')) + '\n').encode() == raw
        if fast:
            for p, pin in manifest['sources'].items():
                data = read_source(p)
                pin['length'], pin['sha256'] = len(data), sha(data)
        else:
            generated = json.loads((out / f'{name}.json').read_bytes())
            assert generated['parser_sha256'] == manifest['parser_sha256']
            # Registration can change its exact text or cfg boundary after a
            # merge. Authenticate the current complete graph rather than
            # retaining vanished edges or an obsolete production/test role.
            # Preserve any other class metadata from the previous manifest.
            classes = {}
            for source, current in generated['classes'].items():
                prior = copy.deepcopy(manifest['classes'].get(source, {}))
                prior.update(chains=current['chains'], role=current['role'])
                classes[source] = prior
            manifest = dict(schema=manifest['schema'], parser_sha256=manifest['parser_sha256'],
                            sources=generated['sources'], classes=classes,
                            chunks=generated['chunks'], closure_only=generated['closure_only'])
        relocate(repo, manifest['classes'], read_source)
        current = (json.dumps(manifest, separators=(',', ':')) + '\n').encode()
        manifests[name] = current
        repo.write(path, current)
    return manifests


def compiled_edge(text):
    """Port of tests/support/new_boundary_module.rs::compiled_edge."""
    text = text.strip()
    if text.startswith('include_str!'):
        return False
    if text.startswith('include!'):
        return True
    for m in re.finditer('mod', text):
        at = m.start()
        if at and (text[at - 1].isalnum() or text[at - 1] == '_'):
            continue
        tail = text[at + 3:]
        if not tail[:1].isspace():
            continue
        tail = tail.strip()
        if not (tail.endswith(';') or tail.endswith('{')):
            continue
        name = tail[:-1].strip()
        name = name[2:] if name.startswith('r#') else name
        if name and all(c.isalnum() or c == '_' for c in name):
            return True
    raise SystemExit(f'unrecognized actual registration edge: {text}')


def refresh_domains(repo, manifests=None):
    # Read again after the authority phase. Hash physical bytes before
    # applying the domain format's UTF-8 universal-newline normalization.
    @cache
    def source(path):
        data = repo.raw(path)
        normalized = data.decode('utf-8').replace('\r\n', '\n').replace('\r', '\n')
        return len(data), sha(data), normalized.encode('utf-8')

    raw = repo.raw(DOMAINS)
    domains = json.loads(raw)
    is_compiled = cache(compiled_edge)
    for name, (base_path, base_sha) in DOMAIN_BASE.items():
        base_raw = repo.raw(base_path)
        assert sha(base_raw) == base_sha
        roots = set(json.loads(base_raw)['classes'])
        manifest_raw = (manifests[name] if manifests is not None
                        else repo.raw(f'{AUTHORITY_DIR}/{name}.json'))
        full = json.loads(manifest_raw)
        classes = full['classes']
        edges = {}
        for edge in registration_edges(classes):
            if is_compiled(edge['text']):
                edges.setdefault(edge['parent'], set()).add(edge['child'])
        members, pending = set(roots), list(roots)
        while pending:
            for child in edges.get(pending.pop(), ()):
                assert child in classes, f'actual registered descendant omitted: {child}'
                if child not in members:
                    members.add(child)
                    pending.append(child)
        sources = {}
        for path, pin in full['sources'].items():
            length, digest, data = source(path)
            if (length, digest) != (pin['length'], pin['sha256']):
                raise SystemExit(f'{name} authority source changed before domain hashing: {path}')
            sources[path] = data
        raw_digest = hashlib.sha256()
        production_digest = hashlib.sha256()
        for chunk in full['chunks']:
            if 'path' in chunk:
                path = chunk['path']
                data = sources[path]
                production = classes[path]['role'] == 'production'
            else:
                data = chunk['literal'].encode()
                production = True
            raw_digest.update(data)
            if production:
                production_digest.update(data)
        for p in full['closure_only']:
            if classes[p]['role'] == 'production':
                production_digest.update(sources[p])
        scope = domains['domains'][name]
        scope['current_members'] = sorted(members)
        scope['production_members'] = sorted(p for p in members if classes[p]['role'] == 'production')
        scope['fully_authenticated_outside_production'] = sorted(
            p for p, v in classes.items() if v['role'] == 'production' and p not in members)
        scope['full_manifest_sha256'] = sha(manifest_raw)
        scope['full_raw_sha256'] = raw_digest.hexdigest()
        scope['full_authenticated_production_sha256'] = production_digest.hexdigest()
    repo.write(DOMAINS, json.dumps(domains, indent=2) + '\n')


def refresh_partitions(repo, fast):
    """Validate both domains before publishing either authority manifest."""
    with repo.stage_writes():
        refresh_domains(repo, refresh_authority(repo, fast))


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument('--repo', type=Path, default=Path(__file__).resolve().parents[1])
    a.add_argument('--label', help='view-name suffix for superseded pins, e.g. prelude-inverse-d70e')
    a.add_argument('--check', action='store_true',
                   help='report every custody family without writing; exit nonzero on drift')
    a.add_argument('--fast', action='store_true',
                   help='skip the ~5 minute authority generator; valid only when no include!/mod/include_str! '
                        'registration or audit-inventory list changed')
    a.add_argument('--projection-base', metavar='REV',
                   help='archive first-edited merged projection members from this pinned Git revision')
    a.add_argument('--admit', action='append', default=[], metavar='PATH@REV',
                   help='admit an existing compiled file with no MAIN_E177 overlay row as an addition; '
                        'REV (a git revision) supplies the superseded bytes kept as view whole-before-<label>')
    args = a.parse_args()
    repo = Repo(args.repo.resolve(), args.check)
    if args.admit and not args.check and not args.label:
        a.error('--label is required with --admit')
    projection_base = None
    if args.projection_base:
        projection_base = subprocess.run(
            ['git', '-C', str(repo.root), 'rev-parse', '--verify', '--end-of-options',
             args.projection_base + '^{commit}'], check=True, capture_output=True,
            text=True).stdout.strip()
    admit = []
    for spec in args.admit:
        path, rev = spec.rsplit('@', 1)
        previous = subprocess.run(['git', '-C', str(repo.root), 'show', f'{rev}:{path}'],
                                  check=True, capture_output=True).stdout
        admit.append((path, previous))
    # Each family can rewrite a file another family pins (an admission edits
    # main_e177_overlay_compiled.rs, itself an overlay row; a packet pin edit
    # changes runtime_json.rs or ordinary_plan_inputs.rs), so repeat until a
    # whole pass writes nothing.
    for attempt in range(6):
        before = len(repo.written)
        projection = refresh_merged_projection(repo, projection_base)
        if projection:
            print('merged projection members with drift:', *projection, sep='\n  ')
        ingress = refresh_ordinary_ingress(repo)
        if ingress:
            print('ordinary ingress rows refreshed:', *ingress, sep='\n  ')
        main043 = refresh_main043_successors(repo)
        if main043:
            print('main043 RAW successor rows refreshed:', *main043, sep='\n  ')
        old_guard = repo.raw(GUARD)
        old_overlay_py = repo.raw(OVERLAY_PY)
        result = refresh_overlay(repo, args.label, admit if attempt == 0 else ())
        if result:
            drifted, _ = result
            if args.check:
                if drifted:
                    print('overlay rows with drift:', *drifted, sep='\n  ')
            else:
                print('overlay rows refreshed:', *drifted, sep='\n  ')
                rebind(repo, GUARD, OVERLAY_PY, old_overlay_py)
                for holder in GUARD_HOLDERS:
                    if GUARD.encode() in repo.raw(holder):
                        rebind(repo, holder, GUARD, old_guard)
        if args.check or len(repo.written) == before:
            break
    else:
        raise SystemExit('custody refresh did not reach a fixed point')
    declared = refresh_declared_history(repo)
    if declared:
        print('declared history rows refreshed:', *declared, sep='\n  ')
    v20 = refresh_v20_ingress(repo)
    if v20:
        print('V20 ingress rows refreshed:', *v20, sep='\n  ')
    incoming_064 = refresh_incoming_064(repo)
    if incoming_064:
        print('incoming 064 rows refreshed:', *incoming_064, sep='\n  ')
    refresh_partitions(repo, args.check or args.fast)
    if args.check:
        print('check only; overlay files that would change:', *repo.written, sep='\n  ')
        return int(bool(repo.written))
    print('written:', *repo.written, sep='\n  ')


if __name__ == '__main__':
    raise SystemExit(main())
