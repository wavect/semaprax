//! `semaprax test <file|project> --against <file|project>`: every test case of the
//! first version in both, on its declared inputs, comparing their effect calls.
use super::*;
use semaprax::declared_inputs::effects::{compare, Exception, Verdict};
use semaprax::declared_inputs::{self, CommandSteps, DeclaredTest, WitnessCase};
use semaprax::diagnostic::terminal_field;
use semaprax::hir::ResolvedProgram;
use serde_json::{json, Value};
use std::path::PathBuf;

const USAGE: &str = "usage: semaprax test <before.spx|project> --against <after.spx|project> [--allow <case-id>:<position>:<operation>:<changed|added|removed>]... [--max-steps N] [--json]";
/// The most `--allow` options of one run.
const MAX_EXCEPTIONS: usize = 256;

struct Options {
    before: PathBuf,
    after: PathBuf,
    exceptions: Vec<Exception>,
    steps: CommandSteps,
    json: bool,
}

fn refuse(message: &str) -> u8 {
    eprintln!("{message}\n{USAGE}");
    2
}

fn parse(args: &[String]) -> Result<Options, u8> {
    let (mut before, mut after, mut steps, mut json) = (None, None, None, false);
    let mut exceptions = Vec::new();
    let mut rest = args.iter();
    while let Some(argument) = rest.next() {
        let mut value = || {
            rest.next()
                .ok_or_else(|| refuse(&format!("test option `{argument}` requires a value")))
        };
        let repeated = match argument.as_str() {
            "--against" => after.replace(PathBuf::from(value()?)).is_some(),
            "--max-steps" => steps.replace(max_steps(value()?)?).is_some(),
            "--allow" => {
                if exceptions.len() == MAX_EXCEPTIONS {
                    return Err(refuse("too many `--allow` options"));
                }
                let text = value()?;
                let exception = Exception::parse(text).ok_or_else(|| {
                    refuse(&format!(
                        "cannot read the exception {}",
                        terminal_field(text)
                    ))
                })?;
                let repeated = exceptions.contains(&exception);
                exceptions.push(exception);
                repeated
            }
            "--json" => std::mem::replace(&mut json, true),
            option if option.starts_with('-') => {
                return Err(refuse(&format!(
                    "test option {} does not go with `--against`",
                    terminal_field(option)
                )))
            }
            path => before.replace(PathBuf::from(path)).is_some(),
        };
        if repeated {
            return Err(refuse(&format!(
                "{} is given twice",
                terminal_field(argument)
            )));
        }
    }
    let (Some(before), Some(after)) = (before, after) else {
        return Err(refuse("name two source files or two Projects"));
    };
    let (before, after) = (manifest_or_source(before), manifest_or_source(after));
    if !before.is_file() || !after.is_file() || is_manifest(&before) != is_manifest(&after) {
        return Err(refuse(
            "`--against` compares two source files, or two Projects",
        ));
    }
    Ok(Options {
        before,
        after,
        exceptions,
        steps: CommandSteps::named(steps),
        json,
    })
}

fn max_steps(text: &str) -> Result<usize, u8> {
    text.parse()
        .ok()
        .filter(|number: &usize| number.to_string() == *text)
        .filter(|number| (1..=interpreter::MAX_STEPS_LIMIT).contains(number))
        .ok_or_else(|| {
            refuse(&format!(
                "test option `--max-steps` requires an integer between 1 and {}",
                interpreter::MAX_STEPS_LIMIT
            ))
        })
}

const WITNESS_USAGE: &str = "usage: semaprax test <before.spx> --against <after.spx> --as-test <case-id>[#<run>] [--name test_<name>] [--max-steps N]";

/// `--as-test <case>`: one difference as a test, printed to append to a file.
pub(super) fn print_witness(args: &[String]) -> Result<(), u8> {
    let refuse = |message: &str| {
        eprintln!("{message}\n{WITNESS_USAGE}");
        2
    };
    let (mut before, mut after, mut case, mut name, mut steps) = (None, None, None, None, None);
    let mut rest = args.iter();
    while let Some(argument) = rest.next() {
        let place = match argument.as_str() {
            "--against" => &mut after,
            "--as-test" => &mut case,
            "--name" => &mut name,
            "--max-steps" => &mut steps,
            option if option.starts_with('-') => {
                return Err(refuse(&format!(
                    "test option {} does not go with `--as-test`",
                    terminal_field(option)
                )))
            }
            path => {
                if before.replace(path).is_some() {
                    return Err(refuse("name one first version"));
                }
                continue;
            }
        };
        let value = rest
            .next()
            .ok_or_else(|| refuse(&format!("test option `{argument}` requires a value")))?;
        if place.replace(value.as_str()).is_some() {
            return Err(refuse(&format!("test option `{argument}` is given twice")));
        }
    }
    let (Some(before), Some(after), Some(case)) = (before, after, case) else {
        return Err(refuse("name two source files and a case"));
    };
    let (before, after) = (Path::new(before), Path::new(after));
    if [before, after]
        .iter()
        .any(|path| !path.is_file() || is_manifest(path))
    {
        return Err(refuse("`--as-test` compares two source files"));
    }
    let steps = CommandSteps::named(steps.map(max_steps).transpose()?);
    let (old, stable_id, run) = {
        let (program, old) = source_execution::checked_with_text(before, false)?;
        let tests =
            declared_inputs::tests(&program, false).map_err(|errors| report(&errors, false))?;
        let mut matching = labeled_runs(&tests)
            .filter(|(test, run, label)| label == case || (*run == 1 && test.stable_id() == case));
        let selected = matching.next();
        if matching.next().is_some() {
            return Err(refuse(&ambiguous(case)));
        }
        let (id, run) = match selected {
            Some((test, run, _)) => (test.stable_id(), run),
            // Preserve explicit run 1 for a single run and the missing-run
            // diagnostic, only after ruling out a literal identity.
            None => case
                .rsplit_once('#')
                .and_then(|(id, run)| Some((id, run.parse::<usize>().ok()?)))
                .unwrap_or((case, 1)),
        };
        (old, id.to_owned(), run)
    };
    let (_, new) = source_execution::checked_with_text(after, false)?;
    let wanted = WitnessCase {
        stable_id: &stable_id,
        run,
        name,
    };
    let text = declared_inputs::case_from_difference((&old, before), (&new, after), wanted, steps)
        .map_err(|errors| report(&errors, false))?;
    print!("{text}");
    Ok(())
}

pub(super) fn manifest_or_source(path: PathBuf) -> PathBuf {
    if path.as_os_str() == "." {
        // The CLI shorthand names the current Project. Preserve every other
        // spelling for the manifest authority's alias checks.
        PathBuf::from("semaprax.toml")
    } else if path.is_dir() {
        path.join("semaprax.toml")
    } else {
        path
    }
}

pub(super) fn is_manifest(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "toml")
}

fn load(path: &Path, json: bool) -> Result<(ResolvedProgram, Vec<DeclaredTest>), u8> {
    if is_manifest(path) {
        // The `main` of the test module is one of its tests.
        return project::with_authenticated_project(path, |snapshot| {
            let tests = snapshot.tests_on_declared_answers()?;
            Ok((snapshot.test_program().clone(), tests))
        })
        .map_err(|errors| report(&errors, json));
    }
    let (program, _) = source_execution::checked_with_text(path, json)?;
    let tests = declared_inputs::tests(&program, false).map_err(|errors| report(&errors, json))?;
    let resolved = match declared_tests::tested_part(&program, &tests) {
        Some(part) => part,
        None => hir::resolve(&program).map_err(|errors| report(&errors, json))?,
    };
    Ok((resolved, tests))
}

/// The status of a case, its JSON members and its lines for a person.
fn describe(verdict: Verdict) -> (&'static str, Value, String) {
    match verdict {
        Verdict::Agrees { calls, allowed } => (
            "agrees",
            json!({ "calls": calls, "allowed": allowed }),
            if allowed == 0 {
                format!(" {calls} calls")
            } else {
                format!(" {calls} calls, {allowed} allowed differences")
            },
        ),
        Verdict::Differs(found) => {
            let allow: Vec<String> = found.exceptions.iter().map(Exception::text).collect();
            let options: Vec<String> = allow
                .iter()
                .map(|item| format!("--allow '{item}'"))
                .collect();
            let text = format!(
                "\n  before, call {}: {}\n  after, call {}: {}\n  if intended: {}",
                found.before_position,
                found.before,
                found.after_position,
                found.after,
                terminal_field(&options.join(" "))
            );
            let witness = json!({
                "before": {
                    "position": found.before_position,
                    "operation": found.before_operation,
                    "call": found.before,
                },
                "after": {
                    "position": found.after_position,
                    "operation": found.after_operation,
                    "call": found.after,
                },
                "allow": allow,
            });
            ("differs", witness, text)
        }
        Verdict::Incomplete(reason) => {
            let text = format!(" {}", terminal_field(&reason));
            ("incomplete", json!({ "reason": reason }), text)
        }
    }
}

/// The first version supplies both the selectors and the order of its runs.
fn labeled_runs(cases: &[DeclaredTest]) -> impl Iterator<Item = (&DeclaredTest, usize, String)> {
    let mut run = 0;
    cases.iter().enumerate().map(move |(index, case)| {
        let id = case.stable_id();
        run = if index > 0 && cases[index - 1].stable_id() == id {
            run + 1
        } else {
            1
        };
        let label = if case.given().is_empty() {
            id.to_owned()
        } else {
            format!("{id}#{run}")
        };
        (case, run, label)
    })
}

fn ambiguous(label: &str) -> String {
    format!(
        "ambiguous test selector `{}` names more than one run in the first version",
        terminal_field(label)
    )
}

fn check_selectors(cases: &[DeclaredTest], exceptions: &[Exception]) -> Result<(), u8> {
    if exceptions.is_empty() {
        return Ok(());
    }
    // At most MAX_EXCEPTIONS keys. Check even runs that will agree, before
    // an exception can silently switch to a different case with the same label.
    let mut selected: std::collections::BTreeMap<_, _> = exceptions
        .iter()
        .map(|exception| (exception.case.as_str(), false))
        .collect();
    for (_, _, label) in labeled_runs(cases) {
        if let Some(seen) = selected.get_mut(label.as_str()) {
            if std::mem::replace(seen, true) {
                return Err(refuse(&ambiguous(&label)));
            }
        }
    }
    Ok(())
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let options = parse(args)?;
    let (before, cases) = load(&options.before, options.json)?;
    let (after, others) = load(&options.after, options.json)?;
    if cases.is_empty() {
        eprintln!("the first version has no `fn test_<name>()` without parameters");
        return Err(1);
    }
    check_selectors(&cases, &options.exceptions)?;
    let mut used = vec![false; options.exceptions.len()];
    let mut rows = Vec::new();
    let mut lines = String::new();
    let mut agreeing = 0;
    let mut differing = None;
    let pairs = |case: &DeclaredTest, other: &DeclaredTest| {
        case.stable_id() == other.stable_id() && case.same_inputs(other)
    };
    for (case, run, label) in labeled_runs(&cases) {
        let id = case.stable_id();
        if run == 1 && case.combinations() > declared_inputs::MAX_RUNS {
            let reason = format!(
                "ran {} of {} combinations of its answers",
                declared_inputs::MAX_RUNS,
                case.combinations()
            );
            lines.push_str(&format!("incomplete {}: {reason}\n", terminal_field(id)));
            rows.push(json!({ "stable_id": id, "status": "incomplete", "reason": reason }));
        }
        let verdict = match others.iter().find(|other| pairs(case, other)) {
            None if others.iter().all(|other| other.stable_id() != id) => {
                Verdict::Incomplete("the second version has no such test".to_owned())
            }
            None => Verdict::Incomplete("the second version declares other inputs".to_owned()),
            Some(other) => compare(
                &label,
                (&before, case),
                (&after, other),
                options.steps,
                &options.exceptions,
                &mut used,
            )
            .map_err(|errors| report(&errors, options.json))?,
        };
        let (status, mut row, text) = describe(verdict);
        if status == "differs" && differing.is_none() {
            differing = Some(label.clone());
        }
        if status == "agrees" {
            agreeing += 1;
        } else {
            // Its later calls were not judged, so its exceptions may be needed.
            for (used, exception) in used.iter_mut().zip(&options.exceptions) {
                *used |= exception.case == label;
            }
        }
        row["stable_id"] = json!(id);
        row["status"] = json!(status);
        let mut given = String::new();
        if !case.given().is_empty() {
            row["run"] = json!(run);
            row["given"] = json!(case.given());
            let answers = case.given().iter();
            let answers: Vec<_> = answers
                .map(|item| declared_inputs::shortened(item))
                .collect();
            given = format!("  given: {}\n", answers.join(" "));
        }
        rows.push(row);
        lines.push_str(&format!(
            "{status} {}:{text}\n{given}",
            terminal_field(&label)
        ));
    }
    let unused: Vec<String> = options
        .exceptions
        .iter()
        .zip(&used)
        .filter(|(_, used)| !**used)
        .map(|(exception, _)| exception.text())
        .collect();
    let mut new: Vec<&str> = others
        .iter()
        .filter(|other| !cases.iter().any(|case| pairs(case, other)))
        .map(DeclaredTest::stable_id)
        .collect();
    new.dedup();
    let total = rows.len();
    let passed = agreeing == total && unused.is_empty();
    if options.json {
        let count = |status: &str| rows.iter().filter(|row| row["status"] == status).count();
        let counts = json!({
            "agrees": count("agrees"),
            "differs": count("differs"),
            "incomplete": count("incomplete"),
        });
        println!(
            "{}",
            json!({
                "schema": "semaprax.effect-comparison.v1",
                "passed": passed,
                "counts": counts,
                "cases": rows,
                "only_after": new,
                "unused_exceptions": unused,
            })
        );
    } else {
        print!("{lines}");
        for id in &new {
            println!(
                "not compared {}: inputs only in the second version",
                terminal_field(id)
            );
        }
        for exception in &unused {
            println!("unused exception {}", terminal_field(exception));
        }
        println!("{agreeing} of {total} cases agree");
        if let Some(label) = differing.filter(|_| !is_manifest(&options.before)) {
            println!(
                "keep a difference as a test: add --as-test '{}'",
                terminal_field(&label)
            );
        }
    }
    if passed {
        Ok(())
    } else {
        Err(1)
    }
}
