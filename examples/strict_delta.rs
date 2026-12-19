//! Explicit local NDJSON host for one pinned postcondition and two retained views.
use semaprax::{
    agent_runtime::AgentCancellation,
    assurance_manifest::law_set::installed_workflow::{held::HeldCheck, Request, SourceGoal, View},
    project::with_selected_law_diagnostics,
    proof_export::installed::{HostProfile, InstalledProofTool, Limits, ToolKind},
};
use serde::Deserialize;
use std::{
    io::{self, BufRead, Read, Write},
    path::Path,
};

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Capture {
        revision: String,
    },
    Full {
        current: String,
        max_bytes: usize,
    },
    Update {
        base: String,
        current: String,
        max_bytes: usize,
    },
    Resume {
        revision: String,
        checkpoint: String,
    },
    Witness {
        current: String,
        law: String,
        token: String,
        offset: usize,
        limit: usize,
        max_bytes: usize,
    },
    Delta {
        base: String,
        current: String,
        offset: usize,
        limit: usize,
        max_bytes: usize,
    },
    Expand {
        current: String,
        law: String,
        max_bytes: usize,
    },
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let opt_in = args.first().is_some_and(|s| s == "--allow-witness-values");
    let [manifest, exe, version, law, path, declaration, index] = &args[usize::from(opt_in)..]
    else {
        return Err(
            "expected manifest, absolute Z3, version, law, source, declaration and ensures index"
                .into(),
        );
    };
    let manifest = Path::new(manifest);
    let cwd = manifest
        .parent()
        .filter(|p| p.is_absolute())
        .ok_or("absolute manifest required")?;
    let index = index.parse().map_err(|_| "invalid index")?;
    let (mut prior, mut current): (Option<HeldCheck>, Option<HeldCheck>) = (None, None);
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let mut line = String::new();
        let size = input
            .by_ref()
            .take(8193)
            .read_line(&mut line)
            .map_err(|_| "invalid frame")?;
        if size == 0 {
            break;
        }
        if size > 8192 || !line.ends_with('\n') {
            return Err("invalid length".into());
        }
        let request: Command = serde_json::from_str(&line).map_err(|_| "invalid command")?;
        let answer = with_selected_law_diagnostics(manifest, |revision, laws, policy| {
            let stale = || {
                vec![semaprax::diagnostic::Diagnostic::io(
                    "SPX-LW104",
                    "refresh retained views",
                )]
            };
            let live = || {
                let now = current.as_ref().ok_or_else(stale)?;
                now.snapshot().require_current(revision, laws, policy)?;
                Ok::<_, Vec<semaprax::diagnostic::Diagnostic>>(now)
            };
            let resume = match &request {
                Command::Resume { checkpoint, .. } => Some(checkpoint.clone()),
                _ => None,
            };
            match request {
                Command::Full {
                    current: token,
                    max_bytes,
                } => live()?.snapshot().full_verdicts(&token, max_bytes),
                Command::Update {
                    base,
                    current: token,
                    max_bytes,
                } => live()?.snapshot().update_from(
                    prior.as_ref().ok_or_else(stale)?.snapshot(),
                    &base,
                    &token,
                    max_bytes,
                ),
                Command::Witness {
                    current: handle,
                    law,
                    token,
                    offset,
                    limit,
                    max_bytes,
                } => live()?.witness_page(&handle, &law, &token, offset, limit, max_bytes),
                Command::Resume {
                    revision: expected, ..
                }
                | Command::Capture { revision: expected } => {
                    if expected != revision.project_revision() {
                        return Err(stale());
                    }
                    let tool = InstalledProofTool::open(
                        Path::new(exe),
                        cwd,
                        ToolKind::Z3,
                        version,
                        HostProfile::TrustedLocal,
                        Limits::default(),
                        AgentCancellation::new(),
                    )
                    .map_err(|e| vec![e])?;
                    let new = HeldCheck::capture(
                        revision,
                        laws,
                        policy,
                        &tool,
                        &Request {
                            law_id: law,
                            source_goal: Some(SourceGoal {
                                path,
                                declaration,
                                ensures_index: index,
                            }),
                            view: View::Detail,
                            max_bytes: 65536,
                            show_witness_values: opt_in,
                            expected_candidate_revision: Some(&expected),
                        },
                        resume.as_deref(),
                    )?;
                    let reply = new.receipt(revision, laws, 65536)?;
                    prior = current.replace(new);
                    Ok(reply)
                }
                Command::Delta {
                    base,
                    current: token,
                    offset,
                    limit,
                    max_bytes,
                } => {
                    let now = live()?.snapshot();
                    now.changes_from(
                        prior.as_ref().ok_or_else(stale)?.snapshot(),
                        &base,
                        &token,
                        offset,
                        limit,
                        max_bytes,
                    )
                }
                Command::Expand {
                    current: token,
                    law,
                    max_bytes,
                } => {
                    let now = live()?.snapshot();
                    now.expand(revision, laws, &token, &law, max_bytes)
                }
            }
        })
        .map_err(|e| format!("refused: {e:?}"))?;
        output
            .write_all(answer.as_bytes())
            .and_then(|_| output.flush())
            .map_err(|_| "write failed")?;
    }
    Ok(())
}
