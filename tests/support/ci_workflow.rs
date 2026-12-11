/// Select a job from the workflow's two-space-indented `jobs` mapping.
pub fn job<'a>(workflow: &'a str, name: &str) -> &'a str {
    let jobs = block_body(workflow, "jobs:").expect("missing workflow jobs mapping");
    block_body(jobs, &format!("  {name}:")).unwrap_or_else(|| panic!("missing `{name}` job"))
}

/// Select a named entry in the job's `steps` list.
pub fn named_step<'a>(job: &'a str, name: &str) -> &'a str {
    let steps = block_body(job, "    steps:").expect("missing job steps");
    block_body(steps, &format!("      - name: {name}"))
        .unwrap_or_else(|| panic!("missing `{name}` step"))
}

// Keep the source text and offsets intact for exact command and ordering checks.
// The CI workflow uses block mappings and block sequence entries at fixed indents.
pub(crate) fn block_body<'a>(source: &'a str, header: &str) -> Option<&'a str> {
    let header_indent = header.len() - header.trim_start().len();
    let mut start = 0;
    for line in source.split_inclusive('\n') {
        start += line.len();
        let line = line.trim_end();
        let key = line
            .split_once(" #")
            .map_or(line, |(key, _)| key.trim_end());
        if key == header {
            let body = &source[start..];
            let mut end = 0;
            for line in body.split_inclusive('\n') {
                let content = line.trim_start();
                if !content.is_empty()
                    && !content.starts_with('#')
                    && line.len() - content.len() <= header_indent
                {
                    break;
                }
                end += line.len();
            }
            return Some(&body[..end]);
        }
    }
    None
}

#[test]
fn workflow_blocks_survive_unrelated_jobs_and_steps() {
    let target = concat!(
        "  target: # retain this job\n",
        "    steps:\n",
        "      - name: Required step\n",
        "        run: required-command\n",
        "      - uses: actions/example@v1\n",
        "        run: unrelated-command\n",
    );
    let unrelated = concat!(
        "  unrelated:\n",
        "    steps:\n",
        "      - name: Required step\n",
        "        run: wrong-command\n",
    );
    let former_neighbor = "  former-neighbor:\n    runs-on: ubuntu-latest\n";

    for jobs in [
        format!("{target}{former_neighbor}"),
        format!("{former_neighbor}{target}{unrelated}"),
        format!("{unrelated}{former_neighbor}{target}"),
    ] {
        let workflow = format!("env:\n  target:\n    decoy: true\njobs:\n{jobs}later: true");
        let expected = target.split_once('\n').unwrap().1;
        assert_eq!(job(&workflow, "target"), expected);
        assert_eq!(
            named_step(job(&workflow, "target"), "Required step"),
            "        run: required-command\n"
        );
    }
}
