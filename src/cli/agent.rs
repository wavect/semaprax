//! `semaprax agent inspect|run|replay|client|skill`: the admitted agent
//! lifecycle verbs plus the version-matched Agent Skill bundle.
//!
//! `inspect` compiles a canonical AgentDefinition v1 and prints its
//! deterministic AgentGraph v1, or the Agent Runtime Profile v1 projection with
//! `--profile`. `run` executes one task through the definition's derived
//! profile against a caller-supplied transcript of provider responses and tool
//! results, and `replay` re-runs that transcript and requires the recomputed
//! evidence to equal a supplied capsule byte for byte. `skill` prints the
//! `semaprax.agent-skill.v1` bundle (`docs/AGENT-SKILL-BUNDLE-V1.md`): the
//! installed compiler's version-matched capability inventory and small public
//! semantic workflow. `client` authenticates one Project and prints the
//! `semaprax.browser-agent-contract.v1` data a trusted browser host consumes:
//! the Agent's definition, its compiled Proposal schema and the matching
//! structured-output schema, optionally after decoding one proposal with the
//! compiler's own decoder. Every verb is a pure function of its input documents
//! (`skill` takes none): no provider, tool, filesystem, process, network,
//! approval, or publication authority is granted, and `resume` and
//! `reconcile` stay unadmitted because the runtime claims no durable memory.

use std::path::{Path, PathBuf};

use semaprax::agent_definition;
use semaprax::agent_skill_bundle;
use semaprax::agent_transcript;
use semaprax::diagnostic::{quote_json, Diagnostic};
use semaprax::project;

const BROWSER_AGENT_CONTRACT_SCHEMA: &str = "semaprax.browser-agent-contract.v1";
/// The `max_proposal_bytes` every Proposal Schema v1 document states. The
/// decoder enforces it again; this bound only limits what is read from disk.
const MAX_PROPOSAL_INPUT_BYTES: usize = 65_536;

const USAGE: &str = "agent accepts exactly `inspect <definition.json> [--profile]`, `run <definition.json> <task.json> <transcript.json> [--evidence|--trace]`, `replay <definition.json> <task.json> <transcript.json> <evidence.json>`, `client <semaprax.toml> --agent <stable-id> [--proposal <file>]`, or `skill [--require-schema <schema>]`; `resume` and `reconcile` are not admitted";

pub(crate) enum RunOutput {
    Receipt,
    Evidence,
    Trace,
}

pub(crate) enum AgentCommand {
    Inspect {
        definition: PathBuf,
        profile: bool,
    },
    Run {
        definition: PathBuf,
        task: PathBuf,
        transcript: PathBuf,
        output: RunOutput,
    },
    Replay {
        definition: PathBuf,
        task: PathBuf,
        transcript: PathBuf,
        evidence: PathBuf,
    },
    Client {
        manifest: PathBuf,
        agent: String,
        proposal: Option<PathBuf>,
    },
    Skill {
        require_schema: Option<String>,
    },
}

fn usage() -> u8 {
    eprintln!("{USAGE}");
    2
}

fn operand(value: &str) -> Result<PathBuf, u8> {
    if value.is_empty() || value.starts_with('-') {
        return Err(usage());
    }
    Ok(PathBuf::from(value))
}

pub(crate) fn parse(args: &[String]) -> Result<AgentCommand, u8> {
    let Some((subcommand, rest)) = args.split_first() else {
        return Err(usage());
    };
    match subcommand.as_str() {
        "inspect" => {
            let mut definition = None;
            let mut profile = false;
            for argument in rest {
                match argument.as_str() {
                    "--profile" if !profile => profile = true,
                    "--profile" => {
                        eprintln!("duplicate agent inspect option --profile");
                        return Err(2);
                    }
                    option if option.starts_with('-') => {
                        eprintln!("unknown agent inspect option `{option}`");
                        return Err(2);
                    }
                    path if definition.is_none() => definition = Some(PathBuf::from(path)),
                    _ => return Err(usage()),
                }
            }
            Ok(AgentCommand::Inspect {
                definition: definition.ok_or_else(usage)?,
                profile,
            })
        }
        "run" => {
            let (paths, options): (Vec<&String>, Vec<&String>) =
                rest.iter().partition(|argument| !argument.starts_with('-'));
            if paths.len() != 3 || options.len() > 1 {
                return Err(usage());
            }
            let output = match options.first().map(|option| option.as_str()) {
                None => RunOutput::Receipt,
                Some("--evidence") => RunOutput::Evidence,
                Some("--trace") => RunOutput::Trace,
                Some(option) => {
                    eprintln!("unknown agent run option `{option}`");
                    return Err(2);
                }
            };
            Ok(AgentCommand::Run {
                definition: operand(paths[0])?,
                task: operand(paths[1])?,
                transcript: operand(paths[2])?,
                output,
            })
        }
        "replay" => match rest {
            [definition, task, transcript, evidence] => Ok(AgentCommand::Replay {
                definition: operand(definition)?,
                task: operand(task)?,
                transcript: operand(transcript)?,
                evidence: operand(evidence)?,
            }),
            _ => Err(usage()),
        },
        "client" => parse_client(rest),
        "skill" => match rest {
            [] => Ok(AgentCommand::Skill {
                require_schema: None,
            }),
            [flag, schema] if flag == "--require-schema" && !schema.is_empty() => {
                Ok(AgentCommand::Skill {
                    require_schema: Some(schema.clone()),
                })
            }
            _ => Err(usage()),
        },
        other => {
            eprintln!("unknown agent subcommand `{other}`; {USAGE}");
            Err(2)
        }
    }
}

fn parse_client(rest: &[String]) -> Result<AgentCommand, u8> {
    let mut manifest = None;
    let mut agent = None;
    let mut proposal = None;
    let mut arguments = rest.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            option @ ("--agent" | "--proposal") => {
                let value = operand(arguments.next().ok_or_else(usage)?)?;
                let slot = if option == "--agent" {
                    &mut agent
                } else {
                    &mut proposal
                };
                if slot.replace(value).is_some() {
                    eprintln!("duplicate agent client option {option}");
                    return Err(2);
                }
            }
            option if option.starts_with('-') => {
                eprintln!("unknown agent client option `{option}`");
                return Err(2);
            }
            path if manifest.is_none() => manifest = Some(operand(path)?),
            _ => return Err(usage()),
        }
    }
    Ok(AgentCommand::Client {
        manifest: manifest.ok_or_else(usage)?,
        agent: agent
            .ok_or_else(usage)?
            .into_os_string()
            .into_string()
            .map_err(|_| usage())?,
        proposal,
    })
}

/// Derive the browser contract from one authenticated Project. The output is
/// returned only after the Project authority's final source recheck.
fn client(
    manifest: &Path,
    agent_id: &str,
    proposal: Option<&Path>,
) -> Result<String, Vec<Diagnostic>> {
    project::with_authenticated_project(manifest, |snapshot| {
        let revision = snapshot.retain_revision();
        let missing = || {
            vec![Diagnostic::io(
                "SPX-G582",
                "browser Agent identity is not declared by the Project",
            )]
        };
        let definition = revision
            .agent_definitions()
            .iter()
            .find(|compiled| compiled.definition().agent_id() == agent_id)
            .ok_or_else(missing)?
            .definition();
        let mut source_path = None;
        for source in revision.sources() {
            let program =
                semaprax::parse(source.source(), source.path()).map_err(|error| vec![error])?;
            if program
                .agents
                .iter()
                .any(|declared| declared.stable_id == agent_id)
            {
                source_path = Some(source.path());
                break;
            }
        }
        let compiled =
            revision.linked_agent_proposal_schema(source_path.ok_or_else(missing)?, agent_id)?;
        if compiled.definition_digest() != definition.digest() {
            return Err(vec![Diagnostic::io(
                "SPX-G582",
                "browser Agent Proposal schema differs from the retained Project definition",
            )]);
        }
        let clients = compiled.generate_clients()?;
        if let Some(path) = proposal {
            let bytes = super::project_image::read_bounded(path, MAX_PROPOSAL_INPUT_BYTES)
                .map_err(|error| vec![error])?;
            let text = std::str::from_utf8(&bytes).map_err(|_| {
                vec![Diagnostic::io(
                    "SPX-G550",
                    "AgentProposal input is not UTF-8",
                )]
            })?;
            // The decoder admits only the exact canonical bytes. Its value is
            // data, so a successful decode adds nothing to the contract.
            compiled.decode(text)?;
        }
        // Each document is already canonical JSON with one terminal LF. Embed
        // the bytes unchanged instead of reparsing and reordering their keys.
        Ok(format!(
            "{{\"schema\":{},\"definition\":{},\"proposal\":{},\"structured\":{}}}\n",
            quote_json(BROWSER_AGENT_CONTRACT_SCHEMA),
            definition.canonical_source().trim_end_matches('\n'),
            compiled.schema().canonical_json().trim_end_matches('\n'),
            clients.structured_output_schema().trim_end_matches('\n'),
        ))
    })
}

fn read(path: &Path) -> Result<String, Vec<Diagnostic>> {
    std::fs::read_to_string(path).map_err(|error| {
        vec![Diagnostic::io(
            "SPX-I001",
            format!("cannot read {}: {error}", path.display()),
        )]
    })
}

pub(crate) fn run(command: &AgentCommand) -> Result<String, Vec<Diagnostic>> {
    match command {
        AgentCommand::Inspect {
            definition,
            profile,
        } => {
            let compiled = agent_definition::compile_agent_definition(&read(definition)?)?;
            Ok(if *profile {
                compiled.runtime_v1_profile().to_owned()
            } else {
                compiled.graph().canonical_json().to_owned()
            })
        }
        AgentCommand::Run {
            definition,
            task,
            transcript,
            output,
        } => {
            let scripted =
                agent_transcript::run(&read(definition)?, &read(task)?, &read(transcript)?)?;
            Ok(match output {
                RunOutput::Receipt => agent_transcript::run_receipt(&scripted),
                RunOutput::Evidence => scripted.run.evidence().to_owned(),
                RunOutput::Trace => scripted.run.trace().to_owned(),
            })
        }
        AgentCommand::Replay {
            definition,
            task,
            transcript,
            evidence,
        } => agent_transcript::replay(
            &read(definition)?,
            &read(task)?,
            &read(transcript)?,
            &read(evidence)?,
        ),
        AgentCommand::Client {
            manifest,
            agent,
            proposal,
        } => client(manifest, agent, proposal.as_deref()),
        AgentCommand::Skill { require_schema } => {
            if let Some(requested) = require_schema {
                agent_skill_bundle::negotiate_agent_skill_schema(requested)
                    .map_err(|error| vec![error])?;
            }
            agent_skill_bundle::generate_agent_skill_bundle()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::project::strings;
    use super::*;

    #[test]
    fn agent_grammar_is_closed() {
        let AgentCommand::Inspect {
            definition,
            profile,
        } = parse(&strings(&["inspect", "agent.json"])).unwrap()
        else {
            panic!("inspect")
        };
        assert_eq!(definition, PathBuf::from("agent.json"));
        assert!(!profile);
        let AgentCommand::Inspect { profile, .. } =
            parse(&strings(&["inspect", "--profile", "agent.json"])).unwrap()
        else {
            panic!("inspect")
        };
        assert!(profile);
        let AgentCommand::Run { output, .. } =
            parse(&strings(&["run", "a.json", "t.json", "x.json"])).unwrap()
        else {
            panic!("run")
        };
        assert!(matches!(output, RunOutput::Receipt));
        let AgentCommand::Run {
            output, transcript, ..
        } = parse(&strings(&[
            "run",
            "--evidence",
            "a.json",
            "t.json",
            "x.json",
        ]))
        .unwrap()
        else {
            panic!("run")
        };
        assert!(matches!(output, RunOutput::Evidence));
        assert_eq!(transcript, PathBuf::from("x.json"));
        assert!(matches!(
            parse(&strings(&["run", "a.json", "t.json", "x.json", "--trace"])).unwrap(),
            AgentCommand::Run {
                output: RunOutput::Trace,
                ..
            }
        ));
        assert!(matches!(
            parse(&strings(&[
                "replay", "a.json", "t.json", "x.json", "e.json"
            ]))
            .unwrap(),
            AgentCommand::Replay { .. }
        ));
        let AgentCommand::Skill { require_schema } = parse(&strings(&["skill"])).unwrap() else {
            panic!("skill")
        };
        assert_eq!(require_schema, None);
        let AgentCommand::Skill { require_schema } = parse(&strings(&[
            "skill",
            "--require-schema",
            "semaprax.agent-skill.v1",
        ]))
        .unwrap() else {
            panic!("skill")
        };
        assert_eq!(require_schema, Some("semaprax.agent-skill.v1".to_owned()));
        for malformed in [
            &[][..],
            &["inspect"][..],
            &["resume", "agent.json"][..],
            &["reconcile", "agent.json"][..],
            &["inspect", "--unknown", "agent.json"][..],
            &["inspect", "agent.json", "extra"][..],
            &["inspect", "agent.json", "--profile", "--profile"][..],
            &["skill", "extra"][..],
            &["skill", "--require-schema"][..],
            &["skill", "--require-schema", ""][..],
            &["skill", "--bogus", "semaprax.agent-skill.v1"][..],
            &["run", "a.json", "t.json"][..],
            &["run", "a.json", "t.json", "x.json", "y.json"][..],
            &["run", "a.json", "t.json", "x.json", "--evidence", "--trace"][..],
            &["run", "a.json", "t.json", "x.json", "--json"][..],
            &["replay", "a.json", "t.json", "x.json"][..],
            &["replay", "a.json", "t.json", "x.json", "--evidence"][..],
        ] {
            assert!(parse(&strings(malformed)).is_err(), "{malformed:?}");
        }
    }

    #[test]
    fn client_grammar_is_closed() {
        let AgentCommand::Client {
            manifest,
            agent,
            proposal,
        } = parse(&strings(&[
            "client",
            "--proposal",
            "p.json",
            "semaprax.toml",
            "--agent",
            "fixture.agent",
        ]))
        .unwrap()
        else {
            panic!("client")
        };
        assert_eq!(manifest, PathBuf::from("semaprax.toml"));
        assert_eq!(agent, "fixture.agent");
        assert_eq!(proposal, Some(PathBuf::from("p.json")));
        for malformed in [
            &["client"][..],
            &["client", "semaprax.toml"][..],
            &["client", "--agent", "a"][..],
            &["client", "semaprax.toml", "--agent"][..],
            &["client", "semaprax.toml", "--agent", ""][..],
            &["client", "semaprax.toml", "--agent", "--proposal"][..],
            &["client", "semaprax.toml", "--agent", "a", "--agent", "a"][..],
            &["client", "semaprax.toml", "--agent", "a", "--proposal"][..],
            &["client", "semaprax.toml", "--agent", "a", "--json"][..],
            &["client", "semaprax.toml", "extra", "--agent", "a"][..],
        ] {
            assert!(parse(&strings(malformed)).is_err(), "{malformed:?}");
        }
    }

    #[test]
    fn client_contract_is_deterministic_and_refuses_an_undeclared_agent() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/everyday-agent-v2-project/semaprax.toml");
        let output = client(&manifest, "everyday.v2.agent", None).unwrap();
        assert_eq!(
            output,
            client(&manifest, "everyday.v2.agent", None).unwrap()
        );
        assert_eq!(output.matches('\n').count(), 1);
        let value: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(value["schema"], BROWSER_AGENT_CONTRACT_SCHEMA);
        assert_eq!(value["definition"]["agent_id"], "everyday.v2.agent");
        assert_eq!(
            value["proposal"]["wire"]["max_proposal_bytes"],
            MAX_PROPOSAL_INPUT_BYTES
        );
        assert_eq!(
            value["structured"]["properties"]["agent_id"]["const"],
            "everyday.v2.agent"
        );
        let errors = client(&manifest, "everyday.v2.absent", None).unwrap_err();
        assert_eq!(errors[0].code, "SPX-G582");
        // A regular file that is not a canonical proposal reaches the decoder.
        let errors = client(&manifest, "everyday.v2.agent", Some(&manifest)).unwrap_err();
        assert_eq!(errors[0].code, "SPX-G550");
    }

    #[test]
    fn skill_run_prints_the_agent_skill_bundle_and_negotiates_its_schema() {
        let AgentCommand::Skill { require_schema } = parse(&strings(&["skill"])).unwrap() else {
            panic!("skill")
        };
        let command = AgentCommand::Skill { require_schema };
        let output = run(&command).unwrap();
        assert!(output.contains("\"schema\":\"semaprax.agent-skill.v1\""));

        let mismatched = AgentCommand::Skill {
            require_schema: Some("semaprax.agent-skill.v2".to_owned()),
        };
        assert!(run(&mismatched).is_err());
    }

    /// The drift gate for `agent_skill_bundle::PUBLIC_WORKFLOW`: every
    /// `cli_command` it names must be a real, currently catalogued top-level
    /// command. `cli::help::COMMANDS` (single-sourced there) is the only
    /// place this compiler's admitted command set can be read from; this
    /// test is why a command rename or removal that forgets to update the
    /// bundle's public-workflow table fails closed instead of shipping a
    /// stale mapping.
    #[test]
    fn public_workflow_commands_are_all_catalogued() {
        let catalogued = super::super::help::canonical_command_names();
        for entry in agent_skill_bundle::PUBLIC_WORKFLOW {
            assert!(
                catalogued.contains(entry.cli_command),
                "public workflow verb `{}` names `{}`, which is not a catalogued top-level command",
                entry.verb,
                entry.cli_command
            );
        }
    }
}
