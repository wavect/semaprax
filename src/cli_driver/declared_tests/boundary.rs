//! `semaprax test <file.spx> --boundary-answers`: the tests of one file on
//! boundary answers in place of the ones they declare.
use super::*;
use semaprax::declared_inputs::boundary::{self, Ending};

fn usage(message: &str) -> u8 {
    eprintln!(
        "{message}\nusage: semaprax test <file.spx> --boundary-answers [--max-steps N] [--json]"
    );
    2
}

pub(super) fn run_boundary(args: &[String]) -> Result<(), u8> {
    let (mut path, mut steps, mut json, mut flag) = (None, None, false, false);
    let mut rest = args.iter();
    while let Some(argument) = rest.next() {
        let repeated = match argument.as_str() {
            "--boundary-answers" => std::mem::replace(&mut flag, true),
            "--json" => std::mem::replace(&mut json, true),
            "--max-steps" => {
                let number = rest
                    .next()
                    .and_then(|text| text.parse().ok())
                    .filter(|number: &usize| (1..=interpreter::MAX_STEPS_LIMIT).contains(number))
                    .ok_or_else(|| {
                        usage(&format!(
                            "test option `--max-steps` requires an integer between 1 and {}",
                            interpreter::MAX_STEPS_LIMIT
                        ))
                    })?;
                steps.replace(number).is_some()
            }
            option if option.starts_with('-') => {
                return Err(usage(&format!(
                    "test option {} does not go with `--boundary-answers`",
                    terminal_field(option)
                )))
            }
            source => path.replace(Path::new(source)).is_some(),
        };
        if repeated {
            return Err(usage(&format!(
                "{} is given twice",
                terminal_field(argument)
            )));
        }
    }
    let path = path
        .filter(|path| path.is_file())
        .ok_or_else(|| usage("name one source file"))?;
    let (program, text) = source_execution::checked_with_text(path, json)?;
    let tests = declared_inputs::tests(&program, false).map_err(|errors| report(&errors, json))?;
    let resolved = hir::resolve(&program).map_err(|errors| report(&errors, json))?;
    let steps = steps.unwrap_or(interpreter::DEFAULT_MAX_STEPS);
    let runs = boundary::run(&resolved, &tests, steps).map_err(|errors| report(&errors, json))?;
    if runs.is_empty() {
        eprintln!("no test of this file declares an input with `@given_…`");
        return Err(1);
    }
    let count = |ending: Ending| runs.iter().filter(|run| run.ending == ending).count();
    let [returned, refused, failed] =
        [Ending::Returned, Ending::Refused, Ending::Failed].map(count);
    if json {
        let rows: Vec<_> = runs
            .iter()
            .map(|run| {
                serde_json::json!({
                    "stable_id": run.stable_id,
                    "input": run.input.text(),
                    "answer": run.boundary.text(),
                    "bytes": run.bytes,
                    "ending": run.ending.text(),
                    "outcome": run.outcome.kind(),
                    "detail": run.text(),
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::json!({
                "schema": "semaprax.boundary-answers.v1",
                "passed": failed == 0,
                "returned": returned,
                "refused": refused,
                "failed": failed,
                "runs": rows,
            })
        );
    } else {
        for run in &runs {
            println!(
                "boundary {} {}, {} {} ({} bytes): {}",
                run.ending.text(),
                terminal_field(&run.stable_id),
                terminal_field(&run.input.text()),
                run.boundary.text(),
                run.bytes,
                terminal_field(&run.text())
            );
            if run.ending == Ending::Failed {
                print!(
                    "{}",
                    contract_detail::single_file(path, &text, run.detail.as_ref())
                );
            }
        }
        println!("boundary answers: {returned} returned, {refused} refused, {failed} failed");
    }
    if failed == 0 {
        Ok(())
    } else {
        Err(1)
    }
}
