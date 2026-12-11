"""Archived OPT738 samples and the shared Cargo library-image boundary."""
import json
from pathlib import Path
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
with patch.object(sys, 'path', [str(ROOT / 'scripts'), *sys.path]):
    DRIVER = runpy.run_path(str(ROOT / 'scripts/measure_helper_phases.py'))


class HelperPhaseMeasurement(unittest.TestCase):
    def archived_samples(self):
        path = ROOT / 'docs/evidence/opt738-helper-index-phases/raw-samples.jsonl'
        return [json.loads(line) for line in path.read_text().splitlines()]

    def test_warmups_are_fixed_by_the_iteration_in_each_arm(self):
        records = self.archived_samples()
        header, samples = DRIVER['paired_samples'](records, 2, 10)
        self.assertEqual(len(samples), 72)
        self.assertEqual((header['warmup'], header['samples']), (2, 10))

        group = [row for row in samples if row['phase'] == 'construction' and not row['indexed']]
        group[0]['warmup'], group[-1]['warmup'] = group[-1]['warmup'], group[0]['warmup']
        self.assertEqual(sum(not row['warmup'] for row in group), 10)
        with self.assertRaisesRegex(RuntimeError, 'classification differs from iteration'):
            DRIVER['paired_samples'](records, 2, 10)

    def test_warmup_flag_and_workload_counts_must_match_the_driver(self):
        records = self.archived_samples()
        records[1]['warmup'] = 1
        with self.assertRaisesRegex(RuntimeError, 'classification differs from iteration'):
            DRIVER['paired_samples'](records, 2, 10)
        records[1]['warmup'] = True
        records[0]['warmup'] = 3
        with self.assertRaisesRegex(RuntimeError, 'counts differ from the driver'):
            DRIVER['paired_samples'](records, 2, 10)

    def test_only_a_successful_unique_root_library_artifact_is_selected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            log = root / 'build.jsonl'
            binary = root / 'target/release/deps/semaprax-test'
            artifact = {
                'reason': 'compiler-artifact',
                'manifest_path': str(root / 'Cargo.toml'),
                'target': {'name': 'semaprax', 'kind': ['lib'],
                           'src_path': str(root / 'src/lib.rs')},
                'profile': {'test': True},
                'executable': str(binary),
            }
            dependency = {**artifact, 'manifest_path': str(root / 'dependency/Cargo.toml')}
            wrong_kind = {**artifact, 'target': {**artifact['target'], 'kind': ['bin']}}
            wrong_source = {**artifact, 'target': {**artifact['target'],
                                                   'src_path': str(root / 'src/other.rs')}}
            finished = {'reason': 'build-finished', 'success': True}

            def library_image(*messages):
                log.write_text(''.join(json.dumps(message) + '\n' for message in messages))
                return DRIVER['emitted_library_test'](log, root)

            self.assertEqual(library_image(dependency, wrong_kind, wrong_source, artifact, finished),
                             binary)
            for messages in ((artifact,), (artifact, artifact, finished),
                             (artifact, finished, finished), (dependency, finished),
                             (wrong_kind, finished), (wrong_source, finished),
                             (artifact, {**finished, 'success': False}),
                             (artifact, {**finished, 'success': 1})):
                with self.subTest(messages=messages):
                    with self.assertRaisesRegex(RuntimeError, 'one successful build'):
                        library_image(*messages)


if __name__ == '__main__':
    unittest.main()
