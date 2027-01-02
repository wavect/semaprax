"""Exercise source custody checks, refreshes, and the bounded overlay codec."""
import base64
import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import random
import sys
import tempfile
import unittest
from unittest.mock import patch
import zlib


SPEC = importlib.util.spec_from_file_location(
    'refresh_source_custody', Path(__file__).with_name('refresh-source-custody.py'))
CUSTODY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CUSTODY)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def canonical(value):
    return (json.dumps(value, separators=(',', ':')) + '\n').encode()


class MergedProjectionTests(unittest.TestCase):
    def setUp(self):
        # Exercise the actual Rust table, keeping all mutations in memory.
        self.repo = CUSTODY.Repo(Path(__file__).resolve().parents[1], True)
        self.read = self.repo.raw
        self.changes = {}
        self.repo.raw = lambda path: self.changes[path] if path in self.changes else self.read(path)

    def unarchived_member(self):
        # Exercise a first edit even after other tests' former fixtures acquire
        # historical versions of their own.
        reader = self.read(CUSTODY.MERGED_PROJECTION).decode()
        def paths(table):
            body = reader.split('const ' + table + ':', 1)[1].split('= &[\n', 1)[1].split('\n];', 1)[0]
            return {line.split('"')[1] for line in body.splitlines()}

        return min(paths('CURRENT_PARTS') - paths('BEFORE_PROJECTION_REFRESH') - {''})

    def test_rebind_only_the_live_member_and_whole_join(self):
        source = 'src/workspace_graph/expected_projection/sort_keys.rs'
        self.changes[source] = self.read(source) + '// café\n'.encode()
        reader = CUSTODY.MERGED_PROJECTION
        with self.repo.stage_writes():
            self.assertEqual(CUSTODY.refresh_merged_projection(self.repo), [source])
            updated = self.repo.raw(reader)
            self.assertIn(digest(self.changes[source]).encode(), updated)
            self.assertEqual(updated.split(b'const BEFORE_PROJECTION_REFRESH:')[1],
                             self.read(reader).split(b'const BEFORE_PROJECTION_REFRESH:')[1])
            self.assertEqual(CUSTODY.refresh_merged_projection(self.repo), [])
        self.assertEqual(self.repo.written, [reader])

    def test_first_edit_requires_the_exact_pinned_git_blob(self):
        source = self.unarchived_member()
        prior = self.read(source)
        self.changes[source] = prior + b'// another revision\n'
        archive = 'e/' + digest(prior)
        with patch.object(CUSTODY.subprocess, 'run') as git:
            git.return_value.stdout = bytes([prior[0] ^ 1]) + prior[1:]
            with self.assertRaises(AssertionError):
                CUSTODY.refresh_merged_projection(self.repo, 'base')
            self.assertEqual(self.repo.written, [])
            git.return_value.stdout = prior
            with self.repo.stage_writes():
                self.assertEqual(CUSTODY.refresh_merged_projection(self.repo, 'base'), [source])
                self.assertEqual(self.repo.raw(archive), prior)
                self.assertEqual(CUSTODY.refresh_merged_projection(self.repo), [])
            self.assertEqual(git.call_args.args[0][-1], 'base:' + source)

    def test_foreign_archive_or_missing_predecessor_cannot_repin_the_join(self):
        archive = 'e/9cea0d3c3425766255f7e0bc0b158e42d0613f480ab4a53b72654396de266649'
        for path in [archive, self.unarchived_member()]:
            with self.subTest(path=path):
                data = self.read(path)
                self.changes = {path: bytes([data[0] ^ 1]) + data[1:]}
                with self.assertRaises(AssertionError):
                    CUSTODY.refresh_merged_projection(self.repo)
                self.assertEqual(self.repo.written, [])


class AuthorityCheckTests(unittest.TestCase):
    def test_registration_chains_read_a_shared_parent_once(self):
        source = b'mod a;\nmod b;\n'
        edges = [
            {'parent': self.source, 'text': 'mod a;', 'start': 0},
            {'parent': self.source, 'text': 'mod b;', 'start': 1},
        ]
        repo = CUSTODY.Repo(self.root, True)
        with patch.object(repo, 'raw', return_value=source) as read:
            CUSTODY.relocate(repo, {'source': {'chains': [{'edges': [edge]} for edge in edges]}})
        read.assert_called_once_with(self.source)
        self.assertEqual([edge['start'] for edge in edges], [0, source.index(b'mod b;')])

    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(prefix='semaprax-custody-check-')
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.source = 'src/example.rs'
        normalized_source = '// café\npub fn example() {}\n'.encode()
        source = normalized_source.replace(b'\n', b'\r\n')
        self.put(self.source, source)
        self.put(CUSTODY.GUARD, b'unchanged overlay guard\n')
        self.put(CUSTODY.OVERLAY_PY, b'unchanged overlay decoder\n')
        self.overlay_source = 'src/overlay.rs'
        self.overlay_bytes = b'pub fn old() {}\n'
        self.put(self.overlay_source, self.overlay_bytes)
        self.configure_overlay(23)
        self.incoming_source = 'src/incoming.rs'
        incoming = b'pub fn incoming() {}\n'
        self.put(self.incoming_source, incoming)
        self.put('e/' + digest(incoming), incoming)
        self.put(CUSTODY.INCOMING_064, canonical([{
            'path': self.incoming_source,
            'current_length': len(incoming),
            'current_sha256': digest(incoming),
            'live': {'length': len(incoming), 'sha256': digest(incoming), 'edits': []},
        }]))
        self.base = {}
        domains = {}
        for name in ('hir', 'projection'):
            original = canonical({'classes': {self.source: {}}})
            original_path = f'evidence/{name}-original.json'
            self.put(original_path, original)
            self.base[name] = (original_path, digest(original))
            manifest = canonical({
                'schema': 'semaprax.source-authority-partition.v1',
                'parser_sha256': '0' * 64,
                'sources': {self.source: {'length': len(source), 'sha256': digest(source)}},
                'classes': {self.source: {'role': 'production', 'chains': [{'edges': []}]}},
                'chunks': [{'path': self.source}],
                'closure_only': [],
            })
            self.put(f'{CUSTODY.AUTHORITY_DIR}/{name}.json', manifest)
            domains[name] = {
                'current_members': [self.source],
                'production_members': [self.source],
                'fully_authenticated_outside_production': [],
                'full_manifest_sha256': digest(manifest),
                'full_raw_sha256': digest(normalized_source),
                'full_authenticated_production_sha256': digest(normalized_source),
            }
        self.put(CUSTODY.DOMAINS, (json.dumps({'domains': domains}, indent=2) + '\n').encode())

    def configure_overlay(self, version):
        schema = 'semaprax.finite-source-overlay-page.v'
        page = canonical({'schema': schema + str(version), 'names': []})
        policy = canonical({'page': {'length': len(page), 'sha256': digest(page)},
                            'replacements': [], 'additions': []})
        self.put(CUSTODY.PAGE, page)
        self.put(CUSTODY.POLICY, policy)
        archive = 'e/' + digest(self.overlay_bytes)
        self.put(archive, self.overlay_bytes)
        row = {'source': self.overlay_source, 'current': {
            'length': len(self.overlay_bytes), 'sha256': digest(self.overlay_bytes),
            'archive': archive}}
        packet = {'rows': [row]}
        self.overlay_guard = {
            'packet_before_overlay': lambda: packet,
            'CONFIG': {'carriers': {}, 'modules': {}},
            '_OVERLAY_NS': {
                'POLICY_LENGTH': len(policy), 'POLICY_SHA256': digest(policy),
                'COMPRESSED_SCHEMAS': tuple(schema + str(v) for v in (21, 22, 23)),
                **{f'V{v}_SCHEMA': schema + str(v) for v in (11, 12, 13)},
                'parse': json.loads,
                'compose_values': lambda before, policy, wire: packet,
                'expand_compressed_page': lambda wire: wire,
                'V21_OUTPUT_CAP': 1024,
                '_v20_successor': lambda page, cap: {},
            },
        }

    def put(self, name, data):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)

    def snapshot(self):
        return {str(path.relative_to(self.root)): path.read_bytes()
                for path in self.root.rglob('*') if path.is_file()}

    def check(self):
        before = self.snapshot()
        output = io.StringIO()
        with patch.object(sys, 'argv', ['refresh-source-custody.py', '--repo', str(self.root),
                                       '--check', '--fast']), \
                patch.object(CUSTODY, 'DOMAIN_BASE', self.base), \
                patch.object(CUSTODY, 'refresh_merged_projection', return_value=[]), \
                patch.object(CUSTODY, 'refresh_ordinary_ingress', return_value=[]), \
                patch.object(CUSTODY, 'refresh_main043_successors', return_value=[]), \
                patch.object(CUSTODY, 'load_guard', return_value=self.overlay_guard), \
                patch.object(CUSTODY, 'encode_overlay_page', side_effect=AssertionError('check repacked a page')), \
                patch.object(CUSTODY, 'compact_v11_names', side_effect=AssertionError('check repacked a page')), \
                patch.object(CUSTODY, 'refresh_distinct_owner_offsets', side_effect=lambda raw, _, __: raw), \
                patch.object(CUSTODY, 'refresh_v20_ingress', return_value=[]), \
                contextlib.redirect_stdout(output):
            result = CUSTODY.main()
        self.assertEqual(self.snapshot(), before, 'a check must not rewrite any file')
        return result, output.getvalue()

    def test_shared_source_reads_are_scoped_to_one_phase_and_one_run(self):
        repo = CUSTODY.Repo(self.root, True)
        with patch.object(CUSTODY, 'DOMAIN_BASE', self.base), patch.object(repo, 'raw', wraps=repo.raw) as read:
            CUSTODY.refresh_partitions(repo, True)
            self.assertEqual(repo.written, [])
            self.assertEqual(sum(call.args == (self.source,) for call in read.call_args_list), 2)
            self.put(self.source, b'pub fn updated() {}\r')
            CUSTODY.refresh_partitions(repo, True)
        self.assertIn(CUSTODY.DOMAINS, repo.written)
        self.assertEqual(sum(call.args == (self.source,) for call in read.call_args_list), 4)

    def test_same_length_drift_between_phases_cannot_publish_partial_manifests(self):
        repo = CUSTODY.Repo(self.root, False)
        self.put(self.source, b'pub fn first() {}\r\n')
        before = self.snapshot()
        refresh = CUSTODY.refresh_authority

        def concurrent_edit(repo, fast):
            manifests = refresh(repo, fast)
            self.put(self.source, b'pub fn other() {}\r\n')
            return manifests

        with patch.object(CUSTODY, 'DOMAIN_BASE', self.base), \
                patch.object(CUSTODY, 'refresh_authority', side_effect=concurrent_edit), \
                self.assertRaisesRegex(SystemExit, 'changed before domain hashing'):
            CUSTODY.refresh_partitions(repo, True)
        before[self.source] = b'pub fn other() {}\r\n'
        self.assertEqual(repo.written, [])
        self.assertEqual(self.snapshot(), before)
        with patch.object(CUSTODY, 'DOMAIN_BASE', self.base):
            CUSTODY.refresh_partitions(repo, True)
        self.assertEqual(self.check()[0], 0)

    def test_shared_bytes_are_checked_against_both_manifest_pins(self):
        repo = CUSTODY.Repo(self.root, True)
        manifests = CUSTODY.refresh_authority(repo, True)
        projection = json.loads(manifests['projection'])
        projection['sources'][self.source]['length'] += 1
        manifests['projection'] = canonical(projection)
        with patch.object(CUSTODY, 'DOMAIN_BASE', self.base), \
                self.assertRaisesRegex(SystemExit, 'projection authority source changed'):
            CUSTODY.refresh_domains(repo, manifests)
        self.assertEqual(repo.written, [])

    def test_current_authority_and_domains_are_clean_without_writes(self):
        result, output = self.check()
        self.assertEqual(result, 0)
        self.assertFalse(output.partition('check only; overlay files that would change:')[2].strip())

    def test_source_drift_is_reported_when_the_overlay_is_unchanged(self):
        self.put(self.source, b'pub fn example() { let changed = 1; }\n')
        result, output = self.check()
        self.assertEqual(result, 1)
        for name in ('hir', 'projection'):
            self.assertIn(f'{CUSTODY.AUTHORITY_DIR}/{name}.json', output)
        self.assertIn(CUSTODY.DOMAINS, output)

    def test_incoming_source_drift_is_reported_without_writes(self):
        incoming = b'pub fn incoming() { let changed = 1; }\n'
        self.put(self.incoming_source, incoming)
        result, output = self.check()
        self.assertEqual(result, 1)
        self.assertIn(CUSTODY.INCOMING_064, output)
        self.assertIn('e/' + digest(incoming), output)
        self.assertNotIn(CUSTODY.DOMAINS, output)

    def test_compressed_overlay_and_other_families_report_drift_without_repacking(self):
        self.put(self.overlay_source, self.overlay_bytes.replace(b'old', b'new'))
        self.put(self.incoming_source, b'pub fn changed() {}\n')
        for version in (21, 22, 23):
            with self.subTest(version=version):
                self.configure_overlay(version)
                result, output = self.check()
                self.assertEqual(result, 1)
                self.assertIn(f'overlay rows with drift:\n  {self.overlay_source}', output)
                self.assertIn(CUSTODY.PAGE, output)
                self.assertIn(CUSTODY.INCOMING_064, output)

    def test_older_overlay_check_detects_pending_wire_upgrade_and_source_drift(self):
        for version, expected in ((11, 1), (12, 1), (13, 0)):
            with self.subTest(version=version):
                self.configure_overlay(version)
                result, output = self.check()
                self.assertEqual(result, expected)
                self.assertEqual(CUSTODY.PAGE in output, bool(expected))
        self.put(self.overlay_source, self.overlay_bytes.replace(b'old', b'new'))
        result, output = self.check()
        self.assertEqual(result, 1)
        self.assertIn(self.overlay_source, output)

    def test_unlabeled_overlay_mutation_refuses_before_writing(self):
        self.put(self.overlay_source, self.overlay_bytes.replace(b'old', b'new'))
        for version in (13, 23):
            with self.subTest(version=version):
                self.configure_overlay(version)
                before = self.snapshot()
                repo = CUSTODY.Repo(self.root, False)
                with patch.object(CUSTODY, 'load_guard', return_value=self.overlay_guard), \
                        self.assertRaisesRegex(SystemExit, '--label is required when overlay rows drifted'):
                    CUSTODY.refresh_overlay(repo, None)
                self.assertEqual(repo.written, [])
                self.assertEqual(self.snapshot(), before)

    def test_rejected_compressed_page_keeps_existing_sources_and_creates_no_archives(self):
        self.configure_overlay(23)
        before = self.snapshot()
        repo = CUSTODY.Repo(self.root, False)
        data = b'new archived source'
        archive = f'e/{digest(data)}'

        def refused(staged, *args):
            staged.write(archive, data)
            staged.write(self.overlay_source, data)
            self.assertEqual(staged.raw(archive), data)
            self.assertEqual(staged.raw(self.overlay_source), data)
            self.assertFalse(staged.write(self.overlay_source, data))
            raise ValueError('page exceeds its cap')

        with patch.object(CUSTODY, 'load_guard', return_value=self.overlay_guard):
            with patch.object(CUSTODY, 'refresh_overlay_v21', refused):
                with self.assertRaisesRegex(ValueError, 'page exceeds its cap'):
                    CUSTODY.refresh_overlay(repo, 'test')
            self.assertEqual(repo.written, [])
            self.assertEqual(self.snapshot(), before)

            def accepted(staged, *args):
                staged.write(self.overlay_source, data)
                staged.write(archive, data)
                return 'checked page'

            with patch.object(CUSTODY, 'refresh_overlay_v21', accepted):
                self.assertEqual(CUSTODY.refresh_overlay(repo, 'test'), 'checked page')
        self.assertEqual(repo.raw(archive), data)
        self.assertEqual(repo.raw(self.overlay_source), data)

    def test_domains_use_the_refreshed_manifest_preview_without_writes(self):
        for name in ('hir', 'projection'):
            path = f'{CUSTODY.AUTHORITY_DIR}/{name}.json'
            manifest = json.loads((self.root / path).read_bytes())
            manifest['sources'][self.source]['sha256'] = '0' * 64
            self.put(path, canonical(manifest))
        result, output = self.check()
        self.assertEqual(result, 1)
        for name in ('hir', 'projection'):
            self.assertIn(f'{CUSTODY.AUTHORITY_DIR}/{name}.json', output)
        self.assertNotIn(CUSTODY.DOMAINS, output,
                         'restoring a manifest pin must preserve already-correct domain hashes')


class AdditionFragmentTests(unittest.TestCase):
    def setUp(self):
        self.before = dict(rows=[dict(source=f'old/{i}') for i in range(519)])
        self.ov = dict(V3_ROOTS=('old/2', 'old/74', 'old/518'),
                       V8_CARRIERS=[(9, 'old/9', 'digest', 16, 'old/16')])
        self.compact = dict(replacements=[], additions=[
            dict(source='new/z'), dict(source='new/a'), dict(source='new/m')])

    def test_only_old_roots_reference_additions_in_wire_order(self):
        def replacement(position):
            return dict(old519_index=[position, 'pin', [[1, position]], [
                dict(canonical_source='new/m'),
                dict(canonical_source='old/5'),
                dict(canonical_source='new/z'),
                dict(canonical_source='new/m'),
                dict(canonical_source='new/a', extra=True),
                dict(canonical_source='new/a'),
            ]])

        slots = self.compact['replacements']
        slots.extend(replacement(i) for i in (9, 518, 2, 74, 16))
        slots.append(dict(source='old/8', fragments=[dict(canonical_source='new/a')]))
        slots.append(dict(old519_index=[17, 'pin', [], None]))
        self.compact['additions'][0]['fragments'] = [dict(canonical_source='new/a')]
        predecessor = canonical(self.before)
        expected = json.loads(canonical(self.compact))
        for slot in expected['replacements'][1:4]:
            slot['old519_index'][3] = [
                dict(canonical_source=521), dict(canonical_source='old/5'),
                dict(canonical_source=519), dict(canonical_source=521),
                dict(canonical_source='new/a', extra=True), dict(canonical_source=520),
            ]

        CUSTODY.compact_addition_fragments(self.ov, self.before, self.compact)
        self.assertEqual(canonical(self.before), predecessor)
        self.assertEqual(canonical(self.compact), canonical(expected))

    def test_retains_a_repeated_literal_path_for_v27(self):
        names = ['src/a.rs', 'src/b.rs', 'src/b.rs', 'src/a.rs']
        self.compact['additions'] = [dict(source=p) for p in names[:2]]
        fragments = [dict(canonical_source=p) for p in names]
        self.compact['replacements'] = [dict(old519_index=[2, 'pin', [], fragments])]
        CUSTODY.compact_addition_fragments(self.ov, self.before, self.compact)
        self.assertEqual([f['canonical_source'] for f in fragments],
                         [519, 'src/b.rs', 'src/b.rs', 519])

    def test_rejects_duplicate_additions_and_predecessor_sources(self):
        for source in ('new/z', 'old/518'):
            with self.subTest(source=source):
                compact = json.loads(canonical(self.compact))
                compact['additions'].append(dict(source=source))
                with self.assertRaises(AssertionError):
                    CUSTODY.compact_addition_fragments(self.ov, self.before, compact)
        self.before['rows'][10]['source'] = 'old/11'
        with self.assertRaises(AssertionError):
            CUSTODY.compact_addition_fragments(self.ov, self.before, self.compact)


class OverlayArchiveGapTests(unittest.TestCase):
    def test_reports_absent_and_foreign_archives_by_source_view_and_path(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'e').mkdir()
            held, foreign = b'held\n', b'foreign\n'

            def pin(data, **extra):
                return dict(length=len(data), sha256=digest(data), archive='e/' + digest(data), **extra)

            (root / pin(held)['archive']).write_bytes(held)
            (root / pin(foreign)['archive']).write_bytes(b'other\n')
            absent = pin(b'never archived\n', name='lost')
            rows = [
                dict(source='a.rs', current=pin(held), views=[pin(held, name='kept'), absent]),
                dict(source='b.rs', current=pin(held), views=[], fragments=[
                    dict(source='b/child.rs', current=pin(foreign), views=[dict(
                        name='unbound', length=0, sha256=digest(b''))]),
                ]),
            ]
            gaps = list(CUSTODY.overlay_archive_gaps(CUSTODY.Repo(root, True), rows))
        self.assertEqual(gaps, [
            ('a.rs', 'lost', absent['archive'], 'missing'),
            ('b/child.rs', 'current', pin(foreign)['archive'], 'length or digest'),
            ('b/child.rs', 'unbound', None, 'no archive'),
        ])

    def test_every_committed_overlay_pin_has_its_archive(self):
        repo = CUSTODY.Repo(Path(__file__).resolve().parents[1], True)
        guard = CUSTODY.load_guard(repo)
        overlay = guard['_OVERLAY_NS']
        composed = overlay['compose_values'](
            guard['packet_before_overlay'](),
            overlay['parse'](repo.raw(CUSTODY.POLICY)),
            overlay['parse'](repo.raw(CUSTODY.PAGE)))
        self.assertEqual(list(CUSTODY.overlay_archive_gaps(repo, composed['rows'])), [])


class V20IngressRefreshTests(unittest.TestCase):
    def test_inverse_uses_original_utf8_offsets_and_preserves_unedited_suffix(self):
        source = "aé文".encode() + b"\xff"
        edits = [[1, 1, "<"], [1, 1, ">"], [1, 3, "new"], [3, 6, ""]]
        self.assertEqual(CUSTODY.replay_byte_inverse(source, edits), b"a<>new\xff")
        for start, end in [(2, 3), (1, 2), (3, 7)]:
            with self.subTest(start=start, end=end), self.assertRaises(UnicodeDecodeError):
                CUSTODY.replay_byte_inverse(source, [[start, end, ""]])
        with self.assertRaises(AssertionError):
            CUSTODY.replay_byte_inverse(source, [[1, 3, ""], [1, 1, "overlap"]])

    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix='semaprax-v20-ingress-')
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.source = 'src/controller.rs'
        self.previous = 'prévious = [1, 2]\n'.encode()
        self.current = 'current = [1, 2]\n'.encode()
        self.live = 'live = [1, 3]\n// reste é\n'.encode()
        source_set = patch.object(CUSTODY, 'V20_SOURCES', (self.source,))
        source_set.start()
        self.addCleanup(source_set.stop)
        self.row = {
            'source': self.source,
            'current': {'length': len(self.current), 'sha256': digest(self.current)},
            'previous': {'length': len(self.previous), 'sha256': digest(self.previous)},
            'edits': [[0, len(self.current), self.previous.decode()]],
        }
        self.packet = {
            'v20_shared_ingress': {
                'schema': 'semaprax.v20-shared-source-ingress.v2',
                'source_kind': 'ACTUAL_CURRENT_TO_ENTIRE_PRE_V20_PHYSICAL_STAGE',
                'sources': [self.source],
                'records': [self.row],
            },
            'retained': {'sentinel': True},
        }
        self.repo = CUSTODY.Repo(self.root, False)
        self.repo.write(self.source, self.live)
        self.repo.write('e/' + digest(self.current), self.current)
        self.repo.write('e/' + digest(self.previous), self.previous)
        self.raw = (json.dumps(self.packet, separators=(',', ':'), ensure_ascii=False) + '\n').encode()
        self.repo.write(CUSTODY.V20_INGRESS, self.raw)
        self.repo.written.clear()

    def test_refresh_reconstructs_the_sealed_source_and_check_only_previews(self):
        check = CUSTODY.Repo(self.root, True)
        archive = 'e/' + digest(self.live)
        self.assertEqual(CUSTODY.refresh_v20_ingress(check), [self.source])
        self.assertEqual(check.written, [archive, CUSTODY.V20_INGRESS])
        self.assertFalse((self.root / archive).exists())
        self.assertEqual(self.repo.raw(CUSTODY.V20_INGRESS), self.raw)

        self.assertEqual(CUSTODY.refresh_v20_ingress(self.repo), [self.source])
        packet = json.loads(self.repo.raw(CUSTODY.V20_INGRESS))
        self.assertEqual(packet['retained'], self.packet['retained'])
        row = packet['v20_shared_ingress']['records'][0]
        self.assertEqual(row['previous'], self.row['previous'])
        self.assertEqual(self.repo.raw(archive), self.live)
        restored = self.live
        for start, end, prior in reversed(row['edits']):
            restored = restored[:start] + prior.encode() + restored[end:]
        self.assertEqual(restored, self.previous)
        self.assertEqual(CUSTODY.refresh_v20_ingress(self.repo), [])

    def test_corrupt_retained_archive_leaves_the_packet_unchanged(self):
        self.repo.write('e/' + digest(self.previous), b'corrupt archive\n')
        self.repo.written.clear()
        with self.assertRaisesRegex(AssertionError, 'invalid V20 source archive'):
            CUSTODY.refresh_v20_ingress(self.repo)
        self.assertEqual(self.repo.written, [])
        self.assertEqual(self.repo.raw(CUSTODY.V20_INGRESS), self.raw)


class DistinctOwnerOffsetsTests(unittest.TestCase):
    def test_refresh_relocates_both_occurrences_and_refuses_new_ones(self):
        carrier = 'tests/carrier.rs'
        source = 'src/example.rs'
        literal = b'include_str!("../src/example.rs")'
        previous = {(carrier, source): (0, len(literal) + 1)}
        guard = f' finite_distinct_owners={previous!r}\n'
        carriers = {carrier: {'base': '../'}}
        moved = b'// heading\n' + literal + b'\n' + literal
        current = {(carrier, source): (moved.index(literal), moved.rindex(literal))}
        self.assertEqual(
            CUSTODY.refresh_distinct_owner_offsets(guard, carriers, {carrier: moved}),
            f' finite_distinct_owners={current!r}\n',
        )
        with self.assertRaises(AssertionError):
            CUSTODY.refresh_distinct_owner_offsets(
                guard, carriers, {carrier: moved + b'\n' + literal})


class DeclaredHistoryRefreshTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(prefix='semaprax-declared-history-')
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.current = b'first\nold current\nlast\n'
        self.previous = b'first\nsealed predecessor\nlast\n'
        self.source = 'src/owner.rs'
        self.part = CUSTODY.DECLARED_HISTORY + '/part-0.json'
        self.put(self.source, self.current)
        self.put('e/' + digest(self.current), self.current)
        self.put('e/' + digest(self.previous), self.previous)
        self.row = dict(source=self.source, provenance='independent-original',
                        current_bytes=len(self.current), current_sha256=digest(self.current),
                        current_archive='e/' + digest(self.current),
                        before_bytes=len(self.previous), before_sha256=digest(self.previous),
                        before_archive='e/' + digest(self.previous),
                        inverse=[[6, 'old current\n', 'sealed predecessor\n']],
                        unknown_metadata={'retain': True})
        raw = canonical([self.row])
        self.put(self.part, raw)
        holder = (f'const PARTS: &[(&str, &str, usize, &str)] = &[("{self.part}",\n'
                  f'include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/{self.part}")),\n'
                  f'{len(raw)}, "{digest(raw)}")];\n')
        self.put(CUSTODY.DECLARED_HISTORY_RS, holder.encode())

    def put(self, path, value):
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(value)

    def snapshot(self):
        return {str(p.relative_to(self.root)): p.read_bytes()
                for p in self.root.rglob('*') if p.is_file()}

    def test_refresh_preserves_the_complete_sealed_predecessor_and_metadata(self):
        live = 'new é header\nfirst\nnew current\nlast\nnew tail\n'.encode()
        self.put(self.source, live)
        repo = CUSTODY.Repo(self.root, False)
        self.assertEqual(CUSTODY.refresh_declared_history(repo), [self.source])
        row = json.loads((self.root / self.part).read_bytes())[0]
        for key in ('before_bytes', 'before_sha256', 'before_archive', 'provenance', 'unknown_metadata'):
            self.assertEqual(row[key], self.row[key])
        self.assertEqual(row['current_sha256'], digest(live))
        self.assertEqual((self.root / row['current_archive']).read_bytes(), live)
        restored = live
        for start, after, before in reversed(row['inverse']):
            after, before = after.encode(), before.encode()
            self.assertEqual(restored[start:start + len(after)], after)
            restored = restored[:start] + before + restored[start + len(after):]
        self.assertEqual(restored, self.previous)
        self.assertEqual((self.root / self.row['current_archive']).read_bytes(), self.current)
        raw = (self.root / self.part).read_bytes()
        holder = (self.root / CUSTODY.DECLARED_HISTORY_RS).read_text()
        self.assertIn(digest(raw), holder)
        self.assertIn(str(len(raw)), holder)
        self.assertEqual(CUSTODY.refresh_declared_history(repo), [])

    def test_check_reports_drift_without_writing(self):
        self.put(self.source, b'changed\n')
        before = self.snapshot()
        repo = CUSTODY.Repo(self.root, True)
        self.assertEqual(CUSTODY.refresh_declared_history(repo), [self.source])
        self.assertIn(self.part, repo.written)
        self.assertIn(CUSTODY.DECLARED_HISTORY_RS, repo.written)
        self.assertEqual(self.snapshot(), before)

    def test_invalid_compiled_pin_keeps_the_entire_refresh_retryable(self):
        holder_path = self.root / CUSTODY.DECLARED_HISTORY_RS
        holder = holder_path.read_text()
        pin = digest(canonical([self.row]))
        self.put(self.source, b'new owner bytes\n')
        for label, invalid in (
            ('missing digest', holder.replace(pin, '0' * 64)),
            ('mismatched include', holder.replace(f'"/{self.part}"', '"/other.json"')),
            ('duplicate row', holder + holder),
        ):
            with self.subTest(label=label):
                holder_path.write_text(invalid)
                before = self.snapshot()
                with self.assertRaisesRegex(AssertionError, 'compiled history-table pin'):
                    CUSTODY.refresh_declared_history(CUSTODY.Repo(self.root, False))
                self.assertEqual(self.snapshot(), before)
        holder_path.write_text(holder)
        self.assertEqual(CUSTODY.refresh_declared_history(CUSTODY.Repo(self.root, False)), [self.source])

    def test_invalid_later_part_keeps_earlier_part_and_archives_unchanged(self):
        first = canonical([self.row])
        second = self.part.replace("part-0", "part-1")
        self.put(second, first)
        holder = self.root / CUSTODY.DECLARED_HISTORY_RS
        holder.write_text(holder.read_text() + holder.read_text().replace(self.part, second).replace(
            digest(first), '0' * 64))
        self.put(self.source, b'new owner bytes\n')
        before = self.snapshot()
        with self.assertRaisesRegex(AssertionError, 'compiled history-table pin'):
            CUSTODY.refresh_declared_history(CUSTODY.Repo(self.root, False))
        self.assertEqual(self.snapshot(), before)

    def test_out_of_bounds_empty_edit_cannot_rebind_declared_history(self):
        # Python clamps slices past the end. The compiled Rust reader rejects
        # this invalid edit even though it changes no bytes of the predecessor.
        old = canonical([self.row])
        self.row['inverse'].append([len(self.current) + 1, '', ''])
        new = canonical([self.row])
        self.put(self.part, new)
        holder = self.root / CUSTODY.DECLARED_HISTORY_RS
        holder.write_text(holder.read_text().replace(
            f'{len(old)}, "{digest(old)}"', f'{len(new)}, "{digest(new)}"'))
        self.put(self.source, b'changed\n')
        before = self.snapshot()
        with self.assertRaises(AssertionError):
            CUSTODY.refresh_declared_history(CUSTODY.Repo(self.root, False))
        self.assertEqual(self.snapshot(), before)

    def test_corrupt_predecessor_archive_is_refused_before_writes(self):
        self.put(self.source, b'changed\n')
        self.put(self.row['before_archive'], b'forged predecessor\n')
        before = self.snapshot()
        with self.assertRaises(AssertionError):
            CUSTODY.refresh_declared_history(CUSTODY.Repo(self.root, False))
        self.assertEqual(self.snapshot(), before)


class OverlayV24Tests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        root = Path(__file__).resolve().parents[1]
        cls.codec = CUSTODY.load_guard(CUSTODY.Repo(root, True))['_OVERLAY_NS']

    def setUp(self):
        self.digests = [bytes(range(32)), b'\xff' * 32]
        self.page = {
            'schema': self.codec['V20_SCHEMA'],
            'pins': [base64.urlsafe_b64encode(value)[:-1].decode() for value in self.digests],
            'text': 'Non-ASCII é and escaped controls \0\1',
        }
        self.raw = self.codec['canonical'](self.page)
        self.wire = self.codec['try_encode_v24'](self.page)

    def packed(self):
        return zlib.decompress(self.codec['decode_base92'](self.wire['payload'].encode()))

    def with_compressed(self, compressed, **fields):
        return self.wire | {
            'payload': self.codec['encode_base92'](compressed).decode(),
        } | fields

    def test_dense_v24_preserves_all_bytes_and_rejects_bad_streams(self):
        dense = CUSTODY.try_dense_v24
        wire = dense(self.codec, self.page, zlib.compress)
        self.assertEqual(self.codec['canonical'](self.codec['expand_compressed_page'](wire)),
                         self.raw)
        self.assertEqual(self.packed(), zlib.decompress(
            self.codec['decode_base92'](wire['payload'].encode())))
        self.assertIsNone(dense(self.codec | {'PAGE_CAP': len(canonical(wire)) - 1},
                                self.page, zlib.compress))
        self.assertIsNone(dense(self.codec, self.page | {'pins': []}, zlib.compress))
        with self.assertRaises(AssertionError):
            dense(self.codec, self.page, lambda raw: zlib.compress(raw) + b'extra')

    def test_dense_retry_only_when_the_default_split_exceeds_the_cap(self):
        from types import ModuleType

        calls = []
        codec = ModuleType("zopfli.zlib")

        def compress(data, *, numiterations, blocksplittingmax):
            calls.append(blocksplittingmax)
            return zlib.compress(data, 0 if blocksplittingmax else 9)

        codec.compress = compress
        page = self.page | {"padding": "x" * 2048}
        with patch.dict(sys.modules, {"zopfli.zlib": codec}), \
                patch("importlib.metadata.version", return_value="0.4.3"):
            for limit, attempts in ((4096, [15]), (1024, [15, 0])):
                calls.clear()
                wire = CUSTODY.encode_overlay_page(
                    self.codec | {"PAGE_CAP": limit}, page, self.codec["V23_SCHEMA"],
                    retry_v24=True,
                )
                self.assertEqual(calls, attempts)
                self.assertLessEqual(len(canonical(wire)), limit)
                self.assertEqual(self.codec["expand_compressed_page"](wire), page)

    def test_dense_v24_increases_effort_only_on_overflow(self):
        from types import ModuleType

        calls = []
        codec = ModuleType("zopfli.zlib")

        def compress(data, *, numiterations, blocksplittingmax):
            calls.append((numiterations, blocksplittingmax))
            return zlib.compress(data, 9 if numiterations >= threshold else 0)

        codec.compress = compress
        page = self.page | {"padding": "x" * 2048}
        with patch.dict(sys.modules, {"zopfli.zlib": codec}), \
                patch("importlib.metadata.version", return_value="0.4.3"):
            for threshold in (80, 160):
                calls.clear()
                wire = CUSTODY.encode_overlay_page(
                    self.codec | {"PAGE_CAP": 1024}, page, self.codec["V23_SCHEMA"],
                    retry_v24=True,
                )
                attempts = [(20, 15), (20, 0), (80, 0), (160, 0)]
                self.assertEqual(calls, [pair for pair in attempts if pair[0] <= threshold])
                self.assertEqual(wire["schema"], self.codec["V24_SCHEMA"])
                self.assertLessEqual(len(canonical(wire)), 1024)
                self.assertEqual(self.codec["expand_compressed_page"](wire), page)

    def test_complete_canonical_bytes_and_prior_compressed_versions(self):
        skeleton, separator, trailer = self.packed().partition(b'\0')
        self.assertEqual(separator, b'\0')
        self.assertEqual(trailer, b''.join(self.digests))
        for token in self.page['pins']:
            self.assertNotIn(token.encode(), skeleton)
        self.assertEqual(skeleton.count(b'\1'), len(self.digests))
        self.assertEqual(self.wire['sha256'], digest(self.raw))
        for schema in self.codec['COMPRESSED_SCHEMAS']:
            with self.subTest(schema=schema):
                subject = self.page
                if schema == self.codec['V25_SCHEMA']:
                    subject = subject | {'alias': self.digests[0].hex()}
                if schema in (self.codec['V26_SCHEMA'], self.codec['V27_SCHEMA'], self.codec['V28_SCHEMA'], self.codec['V29_SCHEMA'], self.codec['V30_SCHEMA'], self.codec['V31_SCHEMA'], self.codec['V32_SCHEMA'], self.codec['V33_SCHEMA'], self.codec['V34_SCHEMA'], self.codec['V35_SCHEMA'], self.codec['V36_SCHEMA'], self.codec['V37_SCHEMA']):
                    subject = subject | {'filename': base64.urlsafe_b64encode(self.digests[0]).decode()[:-1] + '.txt'}
                if schema in (self.codec['V27_SCHEMA'], self.codec['V28_SCHEMA'], self.codec['V29_SCHEMA'], self.codec['V30_SCHEMA'], self.codec['V31_SCHEMA'], self.codec['V32_SCHEMA'], self.codec['V33_SCHEMA'], self.codec['V34_SCHEMA'], self.codec['V35_SCHEMA'], self.codec['V36_SCHEMA'], self.codec['V37_SCHEMA']):
                    subject['sources'] = ['src/owner.rs'] * 2
                if schema in (self.codec['V28_SCHEMA'], self.codec['V29_SCHEMA'], self.codec['V30_SCHEMA'], self.codec['V31_SCHEMA'], self.codec['V32_SCHEMA'], self.codec['V33_SCHEMA'], self.codec['V34_SCHEMA'], self.codec['V35_SCHEMA'], self.codec['V36_SCHEMA'], self.codec['V37_SCHEMA']):
                    subject['numbers'] = [123]
                wire = self.codec['encode_compressed_page'](subject, schema)
                self.assertEqual(wire['schema'], schema)
                decoded = self.codec['expand_compressed_page'](wire)
                self.assertEqual(self.codec['canonical'](decoded), self.codec['canonical'](subject))

    def test_dense_v26_retries_only_after_page_overflow(self):
        from types import ModuleType

        # No hex alias, so the first eligible representation is V26.
        page = self.page | {"path": self.page["pins"][0] + ".txt",
                            "padding": "x" * self.codec["PAGE_CAP"]}
        calls = []
        codec = ModuleType("zopfli.zlib")

        def compress(data, *, numiterations, blocksplittingmax):
            calls.append((numiterations, blocksplittingmax))
            return zlib.compress(data, 9 if numiterations >= threshold else 0)

        codec.compress = compress
        with patch.dict(sys.modules, {"zopfli.zlib": codec}), \
                patch("importlib.metadata.version", return_value="0.4.3"):
            for threshold in (20, 80, 160):
                calls.clear()
                wire = CUSTODY.encode_overlay_page(
                    self.codec, page, self.codec["V23_SCHEMA"], retry_v24=True,
                )
                self.assertEqual(calls, [(n, 0) for n in (20, 80, 160) if n <= threshold])
                self.assertEqual(wire["schema"], self.codec["V26_SCHEMA"])
                self.assertLessEqual(len(canonical(wire)), self.codec["PAGE_CAP"])
                self.assertEqual(self.codec["expand_compressed_page"](wire), page)

    def test_dense_v28_retries_only_after_page_overflow(self):
        self.check_dense_retries("V28_SCHEMA")

    def test_dense_v29_retries_only_after_page_overflow(self):
        self.check_dense_retries("V29_SCHEMA")

    def test_dense_v30_retries_only_after_page_overflow(self):
        self.check_dense_retries("V30_SCHEMA")

    def check_dense_retries(self, schema):
        from types import ModuleType

        page = self.page | {"paths": ["src/owner.rs"] * 2, "numbers": [123],
                            "path": self.page["pins"][0] + ".txt",
                            "padding": "x" * self.codec["PAGE_CAP"]}
        calls = []
        codec = ModuleType("zopfli.zlib")

        def compress(data, *, numiterations, blocksplittingmax):
            calls.append((numiterations, blocksplittingmax))
            return zlib.compress(data, 9 if numiterations >= threshold else 0)

        codec.compress = compress
        with patch.dict(sys.modules, {"zopfli.zlib": codec}), \
                patch("importlib.metadata.version", return_value="0.4.3"):
            for threshold in (20, 100, 200, 800):
                calls.clear()
                wire = CUSTODY.encode_overlay_page(
                    self.codec, page, self.codec[schema],
                )
                self.assertEqual(calls, [(n, 0) for n in (20, 100, 200, 800) if n <= threshold])
                self.assertEqual(wire["schema"], self.codec[schema])
                self.assertLessEqual(len(canonical(wire)), self.codec["PAGE_CAP"])
                self.assertEqual(self.codec["expand_compressed_page"](wire), page)

            threshold = 801
            calls.clear()
            with self.assertRaisesRegex(AssertionError, "over page cap"):
                CUSTODY.encode_overlay_page(self.codec, page, self.codec[schema])
            self.assertEqual(calls, [(20, 0), (100, 0), (200, 0), (800, 0)])

    def test_dense_v27_retries_only_after_page_overflow(self):
        from types import ModuleType

        page = self.page | {"path": self.page["pins"][0] + ".txt",
                            "paths": ["src/owner.rs"] * 2,
                            "padding": "x" * self.codec["PAGE_CAP"]}
        calls = []
        codec = ModuleType("zopfli.zlib")

        def compress(data, *, numiterations, blocksplittingmax):
            path_refs = b"\x04" in data.partition(b"\0")[0]
            calls.append((path_refs, numiterations, blocksplittingmax))
            return zlib.compress(data, 9 if path_refs and numiterations >= threshold else 0)

        codec.compress = compress
        with patch.dict(sys.modules, {"zopfli.zlib": codec}), \
                patch("importlib.metadata.version", return_value="0.4.3"):
            for threshold in (20, 80, 160):
                calls.clear()
                wire = CUSTODY.encode_overlay_page(
                    self.codec, page, self.codec["V23_SCHEMA"], retry_v24=True,
                )
                earlier = [(False, n, 0) for n in (20, 80, 160)]
                retries = [(True, n, 0) for n in (20, 80, 160) if n <= threshold]
                self.assertEqual(calls, earlier + retries)
                self.assertEqual(wire["schema"], self.codec["V27_SCHEMA"])
                self.assertLessEqual(len(canonical(wire)), self.codec["PAGE_CAP"])
                self.assertEqual(self.codec["expand_compressed_page"](wire), page)

            threshold = 161
            calls.clear()
            with patch.object(CUSTODY, "partitioned_zopfli",
                              side_effect=lambda raw, *_: zlib.compress(raw, 9)) as split:
                wire = CUSTODY.encode_overlay_page(
                    self.codec, page, self.codec["V23_SCHEMA"], retry_v24=True,
                )
            split.assert_called_once()
            self.assertEqual(split.call_args.args[1:], (110_000, (40, 20)))
            self.assertEqual(calls, earlier + retries)
            self.assertEqual(wire["schema"], self.codec["V27_SCHEMA"])
            self.assertEqual(self.codec["expand_compressed_page"](wire), page)

    def test_v28_exact_digit_column_and_opaque_trailer(self):
        encode = self.codec["try_encode_v28"]
        expand = self.codec["expand_compressed_page"]
        page = self.page | {"archive": self.page["pins"][0] + ".txt",
                            "paths": ["src/owner.rs"] * 2}
        self.assertIsNone(encode(page))
        page["numbers"] = [12, 123, 1234, 10101, 100000, 1000000]
        self.assertIsNone(encode(page | {"paths": []}))
        self.assertIsNone(encode(page | {"archive": ""}))
        self.assertIsNone(encode(page | {"numbers": [123] * 256}))
        prior = self.codec["try_encode_v27"](page)
        raw = zlib.decompress(self.codec["decode_base92"](prior["payload"].encode()))
        skeleton, _, trailer = raw.partition(b"\0")
        self.assertEqual(trailer, b"".join(self.digests))
        marked = skeleton.replace(b"[12,123,1234,10101,100000,1000000]",
                                  b"[12,\x05,\x06,\x07,\x08,1000000]")
        self.assertNotEqual(marked, skeleton)
        expected = marked + b"\v123123410101100000\0" + trailer
        for compress in (None, zlib.compress):
            wire = encode(page, compress)
            self.assertEqual(wire["schema"], "semaprax.finite-source-overlay-page.v28")
            self.assertEqual(wire["sha256"], digest(self.codec["canonical"](page)))
            self.assertEqual(self.codec["canonical"](expand(wire)), self.codec["canonical"](page))
            payload = self.codec["decode_base92"](wire["payload"].encode())
            self.assertEqual(zlib.decompress(payload), expected)

        def repack(data):
            return wire | {"payload": self.codec["encode_base92"](zlib.compress(data)).decode()}

        # A partial column is legal. No field in the binary trailer is eligible.
        partial = skeleton.replace(b",123,", b",\x05,") + b"\v123\0" + trailer
        self.assertEqual(expand(repack(partial)), page)
        for changed in (
            raw,
            expected.replace(b"\v123", b"\v124", 1),
            expected.replace(b"\x040000", b"\x04ffff", 1),
            expected.replace(b"\x030000", b"\x03ffff", 1),
            expected[:-1],
            expected + bytes(wire["length"] + 1 - len(expected)),
        ):
            with self.subTest(data=changed), self.assertRaises(AssertionError):
                expand(repack(changed))
        with self.assertRaises(AssertionError):
            expand(wire | {"schema": self.codec["V27_SCHEMA"]})

    def test_v28_marker_boundaries_column_consumption_and_length(self):
        unpack = self.codec["_expand_v28_digits"]
        trailer = b"\v\0[\x05,\x08]\v123456789\0"
        packed = b"[\x05,999,\x08]\v123000001\0" + trailer
        self.assertEqual(unpack(packed, len(packed)), b"[123,999,000001]\0" + trailer)
        with self.assertRaises(AssertionError):
            unpack(packed, len(packed) - 1)
        for invalid in (
            b"[\x05]\v123", b"[\x05]\0", b"[\x05]\v\0", b"[123]\v123\0",
            b"[\x05]\v123\v\0", b"[\x05]\v12\xff\0", b"[\x05]\v12.\0",
            b"[\x05]\v12\0", b"[\x05]\v1234\0", b"[\x05,\x06]\v123456\0",
            b"\x05]\v123\0", b"[\x05\v123\0", b":\x05]\v123\0",
            b"[\x05}\v123\0", b"[\x05\x05]\v123456\0", b'["\x05"]\v123\0',
        ):
            with self.subTest(data=invalid), self.assertRaises(AssertionError):
                unpack(invalid + (trailer if b"\0" in invalid else b""), 1024)

    def test_dense_v37_retries_only_after_page_overflow(self):
        self.check_dense_retries("V37_SCHEMA")

    def test_v37_historical_labels_and_rust_table(self):
        transform = self.codec["_v35_words"]
        labels = self.codec["_V37_LABELS"]
        self.assertEqual(len(set(labels)), len(labels))
        root = Path(__file__).resolve().parents[1]
        rust = (root / "src/source_reflows_merge/main_e177_overlay_compiled_successor_v19/quoted.rs").read_bytes()
        table = rust.split(b'const LABELS: &str = "', 1)[1].split(b'";', 1)[0]
        self.assertEqual(table.replace(b'\\\n', b'').split(), labels)
        opts = dict(extended=True, labels=True)
        frame, tail = b'"' * len(labels) + b'\v', b'"\0\x10\xff'
        source = frame + b'"'.join(labels) + tail
        packed = transform(source, len(source), **opts)
        self.assertEqual(len(packed), len(frame) + 3 * len(labels) + len(tail) - 1)
        self.assertEqual(transform(packed, len(source), restore=True, **opts), source)
        with self.assertRaises(AssertionError):
            transform(packed, len(source)-1, restore=True, **opts)
        for bad in (b'\x10', b'\x10"', b'\x11\xff', b'\x11?'):
            with self.assertRaises(AssertionError):
                transform(b'"\v'+bad+tail, 1024, restore=True, **opts)

    def test_dense_v36_retries_only_after_page_overflow(self):
        self.check_dense_retries("V36_SCHEMA")

    def test_v36_word_column_bounds_and_rust_table(self):
        transform = self.codec["_v35_words"]
        words = self.codec["_V36_WORDS"]
        self.assertEqual(len(set(words)), len(words))
        root = Path(__file__).resolve().parents[1]
        rust = (root / "src/source_reflows_merge/main_e177_overlay_compiled_successor_v19/quoted.rs").read_bytes()
        table = rust.split(b'const EXTENDED: &str = "', 1)[1].split(b'";', 1)[0]
        self.assertEqual(table.replace(b'\\\n', b'').split(), words)
        frame, tail = b'"\v', b'"\0\x0c\xff'
        source = frame + b'-'.join(words) + tail
        packed = transform(source, len(source), extended=True)
        self.assertLess(len(packed), len(source))
        self.assertEqual(transform(packed, len(source), restore=True, extended=True), source)
        with self.assertRaises(AssertionError):
            transform(packed, len(source)-1, restore=True, extended=True)
        for bad in (b'\x0c', b'\x0e"', b'\x0f\xff', b'\x0d?'):
            with self.assertRaises(AssertionError):
                transform(frame+bad+tail, 1024, restore=True, extended=True)

    def test_dense_v35_retries_only_after_page_overflow(self):
        self.check_dense_retries("V35_SCHEMA")

    def test_v35_escaped_dictionary_and_opaque_trailer(self):
        transform = self.codec["_v35_words"]
        frame = b'["","]\v'
        trailer = b'\x00"\v\xff\x80'
        source = frame + b'source"\x80\xffloan"untouchedsource"' + trailer
        packed = frame + b'\x80"\xff\x80\xff\xff\xfe"untouchedsource"' + trailer
        self.assertEqual(transform(source, len(source)), packed)
        self.assertEqual(transform(packed, len(source), restore=True), source)
        for bad in (b'', frame+b'""', frame+b'\xff"""', frame+b'\xffa"""',
                    frame+b'"\v""', frame+b'\0"""', frame+b'\x80"""'):
            with self.subTest(bad=bad), self.assertRaises(AssertionError):
                transform(bad, len(bad), restore=True)

    def test_dense_v34_retries_only_after_page_overflow(self):
        self.check_dense_retries("V34_SCHEMA")

    def test_v34_stable_string_groups_and_opaque_trailer(self):
        reorder = self.codec["_v34_strings"]
        frame = b'zzz"aaa"zzz"\v'
        trailer = b'\x00"\v\xff'
        source = frame + b'first""last"' + trailer
        packed = frame + b'"first"last"' + trailer
        self.assertEqual(reorder(source, len(source)), packed)
        self.assertEqual(reorder(packed, len(source), restore=True), source)
        for bad in (b'', frame + b'a"b"', frame + b'a"b"\0"', b'\v""'):
            with self.subTest(bad=bad), self.assertRaises(AssertionError):
                reorder(bad, 1024, restore=True)
        with self.assertRaises(AssertionError):
            reorder(source, len(source) - 1)

    def test_dense_v33_retries_only_after_page_overflow(self):
        self.check_dense_retries("V33_SCHEMA")

    def test_v33_width_columns_and_opaque_trailer(self):
        pack, expand = self.codec["_pack_v33_columns"], self.codec["_expand_v33_columns"]
        frame = b"[\x06,\x05,\x08,\x05,\x07]\v"
        plain = frame + b"\x80\x01\x02\xff\x80\x01\x81\x03\x04"
        columns = frame + b"\x02\x81\x03\x80\x01\x04\xff\x80\x01"
        trailer = b"\0\x05\v\xff\0"
        self.assertEqual(pack(plain), columns)
        self.assertEqual(expand(columns + trailer, len(columns + trailer)), plain + trailer)
        with self.assertRaises(AssertionError):
            expand(columns + trailer, len(columns + trailer) - 1)
        for bad in (b"", b"[]\v\0", frame + b"\x01\0", columns[:-1],
                    columns[:-1] + b"\x80\0", columns + b"\x01\0", b"[\x05]\v\x81\x81\x81\0"):
            with self.subTest(bad=bad), self.assertRaises(AssertionError):
                expand(bad, 1024)

    def test_v32_canonical_blocks(self):
        encode, decode = self.codec["encode_base93"], self.codec["decode_base93"]
        for length in range(1, 172):
            raw = bytes(range(length))
            self.assertEqual(decode(encode(raw)), raw)
        zero = encode(b"\0")
        for bad in (b"", zero[:1], zero[:-1], b"~"+zero[1:], b" "+zero[1:],
                    zero[:-1]+b"!", zero[:-1]+b'"', zero[:-1]+b"\\",
                    zero[:1]+b"~"*13, b" "*262146):
            with self.subTest(length=len(bad)), self.assertRaises(AssertionError):
                decode(bad)

    def test_dense_v32_retries_only_after_page_overflow(self):
        self.check_dense_retries("V32_SCHEMA")

    def test_dense_v31_retries_only_after_page_overflow(self):
        self.check_dense_retries("V31_SCHEMA")

    def test_v31_quote_column_and_opaque_trailer(self):
        pack = self.codec["_pack_v31_strings"]
        expand = self.codec["_expand_v31_strings"]
        opaque = b'\0"\v\xff\1\2\3'
        raw = b'["abc","","\2.txt"]\v' + opaque
        packed = pack(raw)
        self.assertEqual(packed, b'[",","]\vabc""\2.txt"' + opaque)
        self.assertEqual(expand(packed, len(raw)), raw)
        with self.assertRaises(AssertionError):
            expand(packed, len(raw)-1)
        for malformed in (b'', b'\v', b'"\v', b'"\0\v"', b'"\v\0"', b'"\v\v"', b'""\vx"'):
            with self.subTest(data=malformed), self.assertRaises(AssertionError):
                expand(malformed, 256)
        page = self.page | {"archive": self.page["pins"][0] + ".txt",
                            "paths": ["src/owner.rs"] * 2, "numbers": [123, 150]}
        wire = self.codec["try_encode_v31"](page, zlib.compress)
        self.assertEqual(self.codec["expand_compressed_page"](wire), page)
        frame = zlib.decompress(self.codec["decode_base92"](wire["payload"].encode()))
        start = frame.index(b"\v") + 1
        for bad in (frame[:start], frame[:start]+b"\0"+frame[start+1:], frame[:-1]):
            payload = self.codec["encode_base92"](zlib.compress(bad)).decode()
            with self.assertRaises(AssertionError):
                self.codec["expand_compressed_page"](wire | {"payload": payload})

    def test_v30_ordinal_column_and_opaque_trailer(self):
        pack = self.codec["_pack_v30_ordinals"]
        expand = self.codec["_expand_v30_ordinals"]
        trailer = b"\v\x81\x00\0\2\3\4\v\xff"
        raw = b"\x02ffff:\x030007:\x040009:\x020001" + trailer
        packed = pack(raw)
        self.assertEqual(packed, b"\2:\3:\4:\2\v\xff\xff\7\0\11\0\2\0" + trailer[1:])
        self.assertEqual(expand(packed, len(raw)), raw)
        with self.assertRaises(AssertionError):
            expand(packed, len(raw)-1)
        for malformed in (b"", b"\2", b"\v", b"\2\v\0", b"\3\0\v\1\0", b"\4\4\v\0\0"):
            with self.subTest(data=malformed), self.assertRaises(AssertionError):
                expand(malformed, 256)
        page = self.page | {"archive": self.page["pins"][0] + ".txt",
                            "paths": ["src/owner.rs"] * 2, "numbers": [123, 150]}
        wire = self.codec["try_encode_v30"](page, zlib.compress)
        self.assertEqual(self.codec["expand_compressed_page"](wire), page)
        frame = zlib.decompress(self.codec["decode_base92"](wire["payload"].encode()))
        start = frame.index(b"\v") + 1
        for bad in (frame[:start+1], frame[:start]+b"\xff\xff"+frame[start+2:], frame[:-1]):
            payload = self.codec["encode_base92"](zlib.compress(bad)).decode()
            with self.assertRaises(AssertionError):
                self.codec["expand_compressed_page"](wire | {"payload": payload})

    def test_v29_delta_roundtrip_authentication_and_malformed_columns(self):
        encode = self.codec["try_encode_v29"]
        unpack = self.codec["_expand_v29_deltas"]
        page = self.page | {"archive": self.page["pins"][0] + ".txt",
                            "paths": ["src/owner.rs"] * 2,
                            "numbers": [123, 150, 150, 1000, 120]}
        for compress in (None, zlib.compress):
            wire = encode(page, compress)
            self.assertEqual(wire["schema"], self.codec["V29_SCHEMA"])
            self.assertEqual(wire["sha256"], digest(self.codec["canonical"](page)))
            self.assertEqual(self.codec["expand_compressed_page"](wire), page)
            packed = zlib.decompress(self.codec["decode_base92"](wire["payload"].encode()))
            recovered = unpack(packed, wire["length"])
            prior = self.codec["try_encode_v28"](page, compress)
            v28 = zlib.decompress(self.codec["decode_base92"](prior["payload"].encode()))
            self.assertEqual(recovered, v28)
            changed = packed[:-1] + bytes([packed[-1] ^ 1])
            payload = self.codec["encode_base92"](zlib.compress(changed)).decode()
            with self.assertRaises(AssertionError):
                self.codec["expand_compressed_page"](wire | {"payload": payload})

        skeleton = b"[\x05,\x05,\x05,\x06,\x05]"
        trailer = b"opaque\x00\x0b\x05\xff"
        # [123,150,150,1000,120]: independent first/comma and width contexts;
        # the final delta is negative, and the repeated value encodes zero.
        packed = skeleton + b"\x0b\xf6\x01\xac\x02\x00\xd0\x0f\x3b\x00" + trailer
        expected = skeleton + b"\x0b1231501501000120\x00" + trailer
        self.assertEqual(unpack(packed, 1024), expected)
        for invalid in (
            b"[123]\x0b\x00", b"[\x05]\x00", b"[\x05]\x0b\x80\x00\x00",
            b"[\x05]\x0b\x80\x80\x80\x00\x00", b"[\x05]\x0b\x01\x00",
            b"[\x05]\x0b\x00\x00", b"[\x05]\x0b\xf6\x01",
            b"[\x05]\x0b\xf6\x01\x01\x00", b":\x05]\x0b\xf6\x01\x00",
            b"[\x05}\x0b\xf6\x01\x00", b'["\x05"]\x0b\xf6\x01\x00',
        ):
            with self.subTest(data=invalid), self.assertRaises(AssertionError):
                unpack(invalid, 1024)
        with self.assertRaises(AssertionError):
            unpack(packed, len(packed) - 1)
        with self.assertRaises(AssertionError):
            unpack(packed, len(expected) - 1)

    def test_v27_paths_only_reference_prior_literals_and_fit_the_logical_bound(self):
        encode = self.codec["try_encode_v27"]
        expand = self.codec["expand_compressed_page"]
        name = self.page["pins"][1] + ".txt"
        source = "src/child-1/owner.rs"
        page = self.page | {"archive": name, "paths": [source, source, "src/Z2.rs", "src/Z2.rs", source]}
        self.assertIsNone(encode(self.page | {"archive": name}))
        self.assertIsNone(encode(self.page | {"paths": [source] * 2}))
        for compress in (None, zlib.compress):
            wire = encode(page, compress)
            self.assertEqual(expand(wire), page)
        raw = zlib.decompress(self.codec["decode_base92"](wire["payload"].encode()))
        self.assertIn(b'"src/child-1/owner.rs",\x040000,"src/Z2.rs",\x040001,\x040000', raw)
        for replacement in (b'\x040001', b'\x04ffff', b'\x04000A', b'\x04000', b'\x04'):
            changed = raw.replace(b'\x040000', replacement, 1)
            with self.assertRaises(AssertionError):
                self.codec["_expand_v27_paths"](changed, wire["length"])
        with self.assertRaises(AssertionError):
            expand(wire | {"schema": self.codec["V26_SCHEMA"]})
        unpack = self.codec["_expand_v27_paths"]
        data = b'"src/x.rs"\x040000\x00\x04'
        expected = b'"src/x.rs""src/x.rs"\x00\x04'
        self.assertEqual(unpack(data, len(expected)), expected)
        with self.assertRaises(AssertionError):
            unpack(data, len(expected) - 1)
        with self.assertRaises(AssertionError):
            unpack(b'"src/' + b'a' * 513 + b'"\x040000\x00', 2048)

    def test_v26_filename_references(self):
        encode = self.codec['try_encode_v26']
        self.assertIsNone(encode(self.page))
        name = base64.urlsafe_b64encode(self.digests[1]).decode()[:-1] + '.txt'
        page = self.page | {'path': 'archive/' + name, 'alias': self.digests[0].hex()}
        wire = encode(page, zlib.compress)
        expand = self.codec['expand_compressed_page']
        self.assertEqual(expand(wire), page)
        packed = zlib.decompress(self.codec['decode_base92'](wire['payload'].encode()))
        self.assertIn(b'\x030001.txt', packed)
        for value in (b'\x030002', b'\x03000A', b'\x03000', b'\x030000'):
            bad = packed.replace(b'\x030001', value)
            payload = self.codec['encode_base92'](zlib.compress(bad)).decode()
            with self.assertRaises(AssertionError):
                expand(wire | {'payload': payload})
        with self.assertRaises(AssertionError):
            expand(wire | {'schema': self.codec['V25_SCHEMA']})

    def test_v25_references_only_existing_digests(self):
        encode = self.codec['try_encode_v25']
        self.assertIsNone(encode(self.page))
        page = self.page | {'aliases': [d.hex() for d in reversed(self.digests)]}
        for compress in (None, zlib.compress):
            wire = encode(page, compress)
            self.assertEqual(self.codec['expand_compressed_page'](wire), page)
            packed = zlib.decompress(self.codec['decode_base92'](wire['payload'].encode()))
            self.assertIn(b'\x020001', packed)
            for value in (b'\x020002', b'\x02000A', b'\x02000', b'\x020000'):
                bad = packed.replace(b'\x020001', value)
                payload = self.codec['encode_base92'](zlib.compress(bad)).decode()
                with self.assertRaises(AssertionError):
                    self.codec['expand_compressed_page'](wire | {'payload': payload})

    def test_rejects_bad_framing_stream_extent_and_logical_digest(self):
        packed = self.packed()
        skeleton, _, trailer = packed.partition(b'\0')
        compressed = zlib.compress(packed)
        invalid = (
            ('missing separator', self.with_compressed(zlib.compress(skeleton))),
            ('short trailer', self.with_compressed(zlib.compress(packed[:-1]))),
            ('extra digest', self.with_compressed(zlib.compress(packed + bytes(32)))),
            ('wrong marker count', self.with_compressed(zlib.compress(skeleton + b'\1\0' + trailer))),
            ('wrong length', self.wire | {'length': len(self.raw) + 1}),
            ('wrong digest', self.wire | {'sha256': '0' * 64}),
            ('truncated stream', self.with_compressed(compressed[:-1])),
            ('trailing bytes', self.with_compressed(compressed + b'\0')),
            ('second stream', self.with_compressed(compressed + zlib.compress(b''))),
            ('physical cap', self.wire | {'payload': '!' * self.codec['PAGE_CAP']}),
            ('decoded cap', self.wire | {'length': self.codec['V21_OUTPUT_CAP'] + 1}),
        )
        for scenario, wire in invalid:
            with self.subTest(scenario=scenario), self.assertRaises((AssertionError, zlib.error)):
                self.codec['expand_compressed_page'](wire)

        # A hash of noncanonical V20 bytes cannot substitute for canonical JSON.
        with self.assertRaisesRegex(AssertionError, 'noncanonical JSON'):
            self.codec['expand_compressed_page'](self.with_compressed(
                zlib.compress(b' ' + packed), length=len(self.raw) + 1, sha256=digest(b' ' + self.raw)))

    def test_encoder_fallback_and_exact_decoded_limit(self):
        self.assertIsNone(self.codec['try_encode_v24']({
            'schema': self.codec['V20_SCHEMA'], 'pins': ['A' * 42 + 'B'],
        }))
        noisy = base64.b64encode(random.Random(24).randbytes(240_000)).decode()
        self.assertIsNone(self.codec['try_encode_v24'](self.page | {'text': noisy}))
        page = self.page | {'padding': ''}
        padding = self.codec['V21_OUTPUT_CAP'] - len(self.codec['canonical'](page))
        page['padding'] = 'x' * padding
        wire = self.codec['try_encode_v24'](page)
        self.assertEqual(wire['length'], self.codec['V21_OUTPUT_CAP'])
        self.assertEqual(self.codec['expand_compressed_page'](wire), page)
        with self.assertRaisesRegex(AssertionError, 'v24 output bound'):
            self.codec['try_encode_v24'](page | {'padding': page['padding'] + 'x'})


if __name__ == '__main__':
    unittest.main()
