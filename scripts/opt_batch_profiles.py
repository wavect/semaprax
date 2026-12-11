"""Committed qualification profiles, image ownership and selector checks."""

SELECTIONS = {
    'historical': ('ci-opt-batch-selection.json', 50, 153, ('lib', 'hir_module_boundaries')),
    'next': ('ci-opt-next-batch-selection.json', 65, 176, ('lib', 'owned_data', 'cli', 'project')),
    'language-followup': ('ci-opt-language-followup-selection.json', 2, 7, ('lib', 'project')),
    'closure': ('ci-opt-closure-selection.json', 22, 114, ('lib',)),
    'final-source-closure': ('ci-opt-final-source-closure-selection.json', 15, 52, ('lib', 'project')),
    'composed-closure': ('ci-opt-composed-closure-selection.json', 25, 130, ('lib',)),
    'observed-census': ('ci-opt-observed-census-selection.json', 3, 5, ('lib',)),
    'private-partition': ('ci-opt-private-partition-selection.json', 9, 52, ('lib', 'quickstart_v1')),
    'fused-source': ('ci-opt-fused-source-selection.json', 8, 39, ('lib', 'owned_data', 'quickstart_v1')),
    'query-closure': ('ci-opt-query-closure-selection.json', 47, 193, ('lib', 'project', 'hir_module_boundaries', 'public_generic_wasm_adapter_v1')),
}


def selection_rows(selected, profile, specification):
    _, expected_filters, expected_tests, image_names = specification
    rows = selected['commands']
    if (selected.get('schema') != 'semaprax.hosted-opt-batch-selection.v1'
            or selected.get('filters') != expected_filters
            or selected.get('expected_tests') != expected_tests
            or len(rows) != expected_filters
            or sum(r['expected_tests'] for r in rows) != expected_tests
            or {r['binary'] for r in rows} != set(image_names)):
        raise RuntimeError('selection differs from its committed filter/test/image profile')
    if profile == 'historical' and sum(
            r['binary'] == 'hir_module_boundaries' for r in rows) != 1:
        raise RuntimeError('historical boundary selector must remain unique')
    for row in rows:
        if (not isinstance(row['filter'], str) or not row['filter'].strip()
                or row['filter'].startswith('-') or '\n' in row['filter']
                or type(row['exact']) is not bool
                or type(row['expected_tests']) is not int or row['expected_tests'] <= 0):
            raise RuntimeError('empty or invalid test selector')
    return rows
