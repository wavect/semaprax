#![allow(
    clippy::result_large_err,
    reason = "the CLI preserves structured Diagnostic values across command boundaries"
)]
use semaprax::diagnostic::{terminal_field, Diagnostic, Severity};
use semaprax::{
    abi_report, agent_economics, agent_transport, c_header, capability_manifest, codegen, cxx_shim,
    freestanding_object, graph, hir, hosted_interpreter, hygienic, impact, interpreter, openapi,
    package_report, parse, patch, patch_evidence, plugin_manifest, project, properties,
    protocol_check, quality_route, region_report, repair, semantic_workspace,
    semantic_workspace_change, semantic_workspace_operations, semantic_workspace_structural_change,
    simd_report, target_evidence, ui_schema, verify, wasm, workspace, workspace_analysis,
    workspace_graph, workspace_patch_evidence,
};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
#[path = "cli_driver/check_batch.rs"]
mod check_batch;
#[path = "cli/mod.rs"]
mod cli;
#[path = "cli_driver/context_dispatch.rs"]
mod context_dispatch;
#[path = "cli_driver/declared_tests.rs"]
mod declared_tests;
#[path = "cli_driver/doc_examples.rs"]
mod doc_examples;
#[path = "cli_driver/edit_scope.rs"]
mod edit_scope;
#[path = "cli_driver/effect_comparison.rs"]
mod effect_comparison;
#[path = "cli_driver/eval_session.rs"]
mod eval_session;
#[path = "cli_driver/graph_batch.rs"]
mod graph_batch;
#[path = "cli_driver/help_dispatch.rs"]
mod help_dispatch;
#[path = "cli_driver/hot_reload.rs"]
mod hot_reload;
#[path = "cli_driver/lint.rs"]
mod lint;
#[path = "cli_driver/native_child.rs"]
mod native_child;
#[cfg(test)]
#[path = "cli/native_output_tests.rs"]
mod native_output_tests;
#[path = "native_scratch.rs"]
mod native_scratch;
#[path = "cli_driver/native_test.rs"]
mod native_test;
#[path = "cli_driver/options.rs"]
mod options;
#[path = "cli_driver/persistence_dispatch.rs"]
mod persistence_dispatch;
#[path = "cli_driver/project_overlay.rs"]
mod project_overlay;
#[path = "cli_driver/project_scaffold_options.rs"]
mod project_scaffold_options;
#[path = "cli_driver/report_options.rs"]
mod report_options;
#[path = "cli_driver/sarif.rs"]
mod sarif;
#[path = "cli_driver/source_execution.rs"]
mod source_execution;
#[path = "cli_driver/supply_chain.rs"]
mod supply_chain;
use help_dispatch::{print_help, print_scoped_help};
use options::*;
use report_options::*;
use source_execution::*;
#[cfg(test)]
#[path = "cli/native_scratch_tests.rs"]
mod native_scratch_tests;
/// Explicit private-host hooks supplied only by the unpublished toolchain.
/// Creates a project; returns the destination as spelled and its template.
pub type NewProjectHook = fn(&[String]) -> Result<(PathBuf, &'static str), (String, u8)>;
/// An embedding host's explicit override for cryptographically verifying
/// bounded offline release material. When absent, the release command uses
/// the pure built-in Sigstore verifier; structural parsing alone is never
/// reported as cryptographic success.
pub type OfflineReleaseVerifier =
    &'static (dyn semaprax::release_provenance::OfflineBundleVerificationCapability + Sync);
/// The unpublished source-live host's explicit bridge for one checked
/// source-Agent handoff. The control adapter supplies its retained supervisor
/// and compiler-derived plan; the host still owns every provider, checkpoint,
/// policy, and journal input in `arguments`.
pub type SourceAgentDevHook = fn(
    &mut project::HotReloadSession,
    project::HotReloadPlan,
    &[String],
) -> Result<(), (String, u8)>;
#[allow(clippy::type_complexity)]
pub struct PrivateHost {
    pub supervise_command: Option<SupervisedCommandHook>,
    pub new_project: NewProjectHook,
    pub source_live: fn(&[String]) -> Result<String, (String, u8)>,
    pub source_agent_dev: Option<SourceAgentDevHook>,
    pub native_authority_check: fn(&[String]) -> Result<String, (String, u8)>,
    /// Harness provider host; prints its own stdout/stderr and returns the exit code.
    pub harness: fn(&[String]) -> u8,
    pub build_rust: fn(&mut project::ProjectSnapshot, &Path) -> Result<(), Vec<Diagnostic>>,
    pub offline_release_verifier: Option<OfflineReleaseVerifier>,
    #[cfg(windows)]
    pub build_owned_npm: fn(&mut project::ProjectSnapshot, &Path) -> Result<(), Vec<Diagnostic>>,
}

// Windows reserves a smaller main-thread stack than the admitted compiler
// depth requires. One explicit worker keeps the CLI's stack budget identical
// across targets without changing the library entry points. A program with
// effects is evaluated on this worker, so it has the evaluation stack.

pub fn main_with_host(host: Option<&'static PrivateHost>) -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let recovery_hint = cli::help::usage_recovery_hint(&args, host.is_some());
    let worker = match std::thread::Builder::new()
        .name("semaprax-cli".to_owned())
        .stack_size(interpreter::evaluation_stack_bytes())
        .spawn(move || run(args, host))
    {
        Ok(worker) => worker,
        Err(error) => {
            eprintln!("fatal: unable to start the bounded compiler worker: {error}");
            return ExitCode::from(2);
        }
    };
    let outcome = match worker.join() {
        Ok(outcome) => outcome,
        Err(payload) => std::panic::resume_unwind(payload),
    };
    cli::help::finish(outcome, recovery_hint)
}

fn require_private_host<'a>(
    host: Option<&'a PrivateHost>,
    operation: &str,
) -> Result<&'a PrivateHost, u8> {
    host.ok_or_else(|| {
        eprintln!("{operation} is unavailable in the standalone crates.io package; use the unpublished semaprax-full toolchain CLI");
        2
    })
}

fn run(args: Vec<String>, host: Option<&PrivateHost>) -> Result<(), u8> {
    let Some(command) = args.first().map(String::as_str) else {
        print_help(host.is_some());
        return Err(2);
    };
    if let Some(outcome) = cli::help::dispatch(&args, host.is_some()) {
        return outcome;
    }
    if args.len() == 2 && matches!(args[1].as_str(), "--help" | "-h") {
        return print_scoped_help(command, host.is_some());
    }
    if cli::help::requests_help(&args[1..]) {
        eprintln!("help flags are admitted only as the sole operand of a command");
        return Err(2);
    }
    let Some(command_id) = cli::help::parse(command, true) else {
        eprint!("{}", cli::help::unknown_diagnostic(command, host.is_some()));
        print_help(host.is_some());
        return Err(2);
    };
    use cli::help::CommandId;
    match command_id {
        CommandId::Dev => hot_reload::run(&args[1..], host.and_then(|host| host.source_agent_dev)),
        CommandId::Lsp => cli::lsp::run(&args[1..]),
        CommandId::EditorBuffer => cli::editor_buffer::run(&args[1..]),
        CommandId::SourcePacket => cli::source_packet::run(&args[1..]),
        CommandId::SourceLive => {
            let host = require_private_host(host, "source-live")?;
            let output = (host.source_live)(&args[1..]).map_err(|(error, code)| {
                eprintln!("source-live: {error}");
                code
            })?;
            print!("{output}");
            Ok(())
        }
        CommandId::Harness => match (require_private_host(host, "harness")?.harness)(&args[1..]) {
            0 => Ok(()),
            code => Err(code),
        },
        CommandId::NativeAuthorityCheck => {
            let host = require_private_host(host, "native-authority-check")?;
            let output = (host.native_authority_check)(&args[1..]).map_err(|(error, code)| {
                eprint!("{error}");
                code
            })?;
            print!("{output}");
            Ok(())
        }
        CommandId::Check if check_batch::selected(&args[1..]) => check_batch::run(&args[1..]),
        CommandId::Check if readable_check::selected(&args) => readable_check::run(&args),
        CommandId::Check if sarif::selected(&args) => sarif::run(&args),
        CommandId::Check if matrix::selected(&args) => matrix::run(&args, host.is_some()),
        CommandId::Check if contract_verdict::selected(&args) => contract_verdict::run(&args),
        CommandId::Check if diagnostic_pages::selected(&args) => diagnostic_pages::run(&args),
        CommandId::Check if doc_examples::selected(&args) => doc_examples::run(&args),
        CommandId::Check if lint::selected(&args) => lint::run(&args),
        CommandId::Check if project_overlay::selected(&args) => project_overlay::run(&args),
        CommandId::Check => {
            let options = cli::project::parse_check_options(&args[1..])?;
            let json = options.json;
            let path = match options.input {
                cli::project::CheckInput::Source(path) => path,
                cli::project::CheckInput::Project(manifest_path) => {
                    return diagnostic_pages::check_project(&manifest_path, json, false);
                }
            };
            let (program, source) = load_checked(&path, json)?;
            let analysis = semaprax::verify::analyze(&program);
            let failed = analysis
                .diagnostics
                .iter()
                .any(|item| item.severity == Severity::Error);
            report_fixable(&source, &path, &analysis.diagnostics, json).map_err(lost_report)?;
            if failed {
                Err(1)
            } else {
                declared_tests::examples::checked(&source, &program, &path)
                    .map_err(|errors| report(&errors, json))?;
                // `verified` alone would read as if no clause were known false.
                if let Some(resolved) = &analysis.resolved {
                    let refuted = lint::file_refutations(&program.path, &source, resolved);
                    publish_diagnostics(&refuted, json).map_err(lost_report)?;
                }
                let verified = if json {
                    format!(
                        "{{\"status\":\"verified\",\"path\":{},\"revision\":{}}}",
                        semaprax::diagnostic::quote_json(&path.display().to_string()),
                        semaprax::diagnostic::quote_json(&graph::revision(&program))
                    )
                } else {
                    let name = path.to_string_lossy();
                    let name = terminal_field(&name);
                    format!("verified {name} ({})", graph::revision(&program))
                };
                publish_line(verified).map_err(lost_report)
            }
        }
        CommandId::ProjectCandidateGitPublish => {
            if args.len() != 5
                || args[1..]
                    .iter()
                    .any(|argument| argument.is_empty() || argument.starts_with('-'))
            {
                eprintln!("project-candidate-git-publish requires exactly <manifest> <capsule.json> <approved-candidate-digest> <host-policy.json>");
                return Err(2);
            }
            let output = cli::candidate_git::publish(
                Path::new(&args[1]),
                Path::new(&args[2]),
                &args[3],
                Path::new(&args[4]),
            )
            .map_err(|errors| report(&errors, false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::SemanticCacheInit
        | CommandId::SemanticCachePersist
        | CommandId::SemanticCacheLoad
        | CommandId::SemanticCacheEvict
        | CommandId::SemanticCacheLifecycle => {
            persistence_dispatch::semantic_cache_store(command, &args)
        }
        CommandId::SemanticCacheColdOpen
        | CommandId::SemanticCacheWarmOpen
        | CommandId::SemanticCacheRefresh => {
            persistence_dispatch::semantic_cache_open(command, &args)
        }
        CommandId::RetentionMetadataInventory => {
            persistence_dispatch::retention_metadata_inventory(command, &args)
        }
        CommandId::RetentionMetadataPlan => {
            persistence_dispatch::retention_metadata_plan(command, &args)
        }
        CommandId::RetentionMetadataPersist | CommandId::RetentionMetadataLoad => {
            persistence_dispatch::retention_metadata_persist_or_load(command, &args)
        }
        CommandId::ProjectDraftPersist | CommandId::ProjectDraftLoad => {
            persistence_dispatch::project_draft_persist_or_load(command, &args)
        }
        CommandId::ProjectCandidatePersist | CommandId::ProjectCandidateLoad => {
            persistence_dispatch::project_candidate_persist_or_load(command, &args)
        }
        CommandId::ProjectImage
        | CommandId::ProjectImageStore
        | CommandId::ProjectImageLoad
        | CommandId::ProjectImageVerify
        | CommandId::ProjectSymbol
        | CommandId::ProjectCandidatePreview
        | CommandId::ProjectCandidateExport
        | CommandId::ProjectCandidateRestore => {
            let arity = match command {
                "project-image" => 2,
                "project-image-load" => 4,
                _ => 3,
            };
            if args.len() != arity
                || args[1..]
                    .iter()
                    .any(|argument| argument.is_empty() || argument.starts_with('-'))
            {
                let operands = match command {
                    "project-image" => "<manifest>",
                    "project-image-store" => "<manifest> <store-root>",
                    "project-image-load" => "<store-root> <receipt.json> <expected-image-digest>",
                    "project-image-verify" => "<manifest> <image.json>",
                    "project-candidate-preview" | "project-candidate-export" => {
                        "<manifest> <change.json>"
                    }
                    "project-candidate-restore" => "<manifest> <capsule.json>",
                    _ => "<manifest> <stable-id>",
                };
                eprintln!("{command} requires exactly {operands}");
                return Err(2);
            }
            let manifest = Path::new(&args[1]);
            let output = match command {
                "project-image" => cli::project_image::derive(manifest),
                "project-image-store" => cli::project_image::persist(manifest, Path::new(&args[2])),
                "project-image-load" => {
                    cli::project_image::load(manifest, Path::new(&args[2]), &args[3])
                }
                "project-image-verify" => cli::project_image::verify(manifest, Path::new(&args[2])),
                "project-candidate-preview" => {
                    cli::project_candidate::preview(manifest, Path::new(&args[2]))
                }
                "project-candidate-export" => {
                    cli::project_candidate::export(manifest, Path::new(&args[2]))
                }
                "project-candidate-restore" => {
                    cli::project_candidate::restore(manifest, Path::new(&args[2]))
                }
                _ => cli::project_image::symbol(manifest, &args[2]),
            }
            .map_err(|errors| report(&errors, false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::Compact => {
            let options = cli::compact::parse(&args[1..])?;
            let output = cli::compact::output(&options).map_err(|errors| report(&errors, false))?;
            std::io::stdout()
                .lock()
                .write_all(&output)
                .map_err(|error| {
                    eprintln!("cannot write compact projection: {error}");
                    1
                })
        }
        CommandId::Explore => {
            let options = cli::explore::parse(&args[1..])?;
            cli::explore::run(options).map_err(|e| report(&e, false))
        }
        CommandId::Graph if matches!(&args[1..], [flag] if flag == "--batch-json") => {
            graph_batch::run()
        }
        CommandId::Graph => {
            if let [flag, project] = &args[1..] {
                if flag == "--examples" && !project.is_empty() && !project.starts_with('-') {
                    return declared_tests::examples::graph(Path::new(project));
                }
                if flag == "--joined" && !project.is_empty() && !project.starts_with('-') {
                    let output =
                        cli::graph::joined(project).map_err(|errors| report(&errors, false))?;
                    return publish_line(output).map_err(lost_report);
                }
            }
            let path = cli::graph::parse(&args[1..])?;
            if let Some(output) =
                cli::graph::project_output(&path).map_err(|errors| report(&errors, false))?
            {
                return publish_line(output).map_err(lost_report);
            }
            let program = checked(&path)?;
            let output = graph::to_json(&program).map_err(|errors| report(&errors, false))?;
            publish_line(output).map_err(lost_report)
        }
        CommandId::Doc if args.get(1).is_some_and(|s| s == "--diff") => cli::doc::diff(&args[2..]),
        CommandId::Doc | CommandId::JsonCodec => {
            cli::json_codec::dispatch(command_id, &args[1..], |errors| report(errors, false))
        }
        CommandId::Verify if args.get(1).is_some_and(|s| s == "--fault-targets") => {
            cli::verify::fault_targets::run(&args[2..])
        }
        CommandId::Verify if args.get(1).is_some_and(|s| s == "--contract-source") => {
            cli::verify::contracts::source(&args[2..])
        }
        CommandId::Verify if cli::verify::contracts::setup::accepts(&args) => {
            cli::verify::contracts::setup::run(&args[1..])
        }
        CommandId::Verify if args.get(1).is_some_and(|s| s == "--contracts") => {
            cli::verify::contracts::run(&args[2..])
        }
        CommandId::Verify => {
            let options = cli::verify::parse(&args[1..])?;
            let receipt = cli::verify::run(&options, cli::project_image::verify)
                .map_err(|errors| report(&errors, false))?;
            print!("{receipt}");
            Ok(())
        }
        CommandId::Query => {
            let command = cli::query::parse_command(&args[1..])?;
            cli::query::run_command(command, |errors| report(errors, false))
        }
        CommandId::Change => {
            let preview = cli::change::parse(&args[1..])?;
            cli::change::run(preview, |errors| report(errors, false))
        }
        CommandId::Package => {
            match args.get(1).map(String::as_str) {
                Some("catalog" | "search" | "install" | "update" | "impact" | "command") => {
                    return cli::package::sources(&args[1..])
                }
                Some("quality") => return lint::quality::run(&args[2..]),
                Some("subject") => return supply_chain::package_subject(&args[2..]),
                Some("inspect") => return cli::package::inspect(&args[2..]),
                Some("audit") => return cli::package::audit(&args[2..]),
                Some("instances") => return supply_chain::package_instances(&args[2..]),
                _ => {}
            }
            let rewritten = cli::package::long_form(&args[1..])?;
            run(rewritten, host)
        }
        CommandId::Release => {
            let directory = cli::release::parse(&args[1..])?;
            let capability = host.and_then(|host| host.offline_release_verifier);
            let receipt = cli::release::run(&directory, capability)
                .map_err(|error| report(&[error], false))?;
            print!("{receipt}");
            Ok(())
        }
        CommandId::Audit => {
            let command = cli::audit::parse(&args[1..])?;
            let output = cli::audit::run(&command).map_err(|error| report(&[error], false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::Workflow => {
            let command = cli::typed_workflow::parse(&args[1..])?;
            let output =
                cli::typed_workflow::run(&command).map_err(|error| report(&[error], false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::Registry => {
            let command = cli::registry::parse(&args[1..])?;
            let output = cli::registry::run(&command).map_err(|error| report(&[error], false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::Add => {
            let options = cli::add::parse(&args[1..])?;
            cli::add::run(&options, |errors| report(errors, false))
        }
        CommandId::Fetch => {
            let options = cli::fetch::parse(&args[1..])?;
            let receipt = cli::fetch::run(&options).map_err(|errors| report(&errors, false))?;
            print!("{receipt}");
            Ok(())
        }
        CommandId::Agent => {
            let command = cli::agent::parse(&args[1..])?;
            let output = cli::agent::run(&command).map_err(|errors| report(&errors, false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::Skills => {
            let request = cli::skills::parse(&args[1..])?;
            cli::skills::run(request, |errors| report(errors, false))
        }
        CommandId::Explain => {
            let options = cli::explain::parse(&args[1..])?;
            cli::explain::run(options, |errors| report(errors, false))
        }
        CommandId::Certificate => cli::certificate::run(cli::certificate::parse(&args[1..])?),
        CommandId::Fix => {
            let command = cli::fix::parse(&args[1..])?;
            cli::fix::run(command, |errors| report(errors, false))
        }
        CommandId::Context => context_dispatch::run(&args),
        CommandId::ServeWorkspace | CommandId::ServeWorkspaceMcp => {
            if args.len() != 3
                || args[1..]
                    .iter()
                    .any(|argument| argument.is_empty() || argument.starts_with('-'))
            {
                eprintln!("{command} requires exactly <manifest> <host-policy.json>");
                return Err(2);
            }
            if command == "serve-workspace-mcp" {
                cli::workspace_session::run_mcp(Path::new(&args[1]), Path::new(&args[2]))
            } else {
                cli::workspace_session::run(Path::new(&args[1]), Path::new(&args[2]))
            }
            .map_err(|errors| report(&errors, false))
        }
        CommandId::Service => {
            let options = if command == "mcp" {
                cli::service::parse_mcp(&args[1..])?
            } else {
                cli::service::parse(&args[1..])?
            };
            cli::service::run(options, |errors| report(errors, false))
        }
        CommandId::PatchReceipt => {
            let command = cli::patch_receipt::parse(&args[1..])?;
            cli::patch_receipt::run(command, |errors| report(errors, false))
        }
        CommandId::ServeImage
        | CommandId::ServeCandidates
        | CommandId::ServeTestCandidates
        | CommandId::ServeDiagnostics
        | CommandId::ServeDiagnosticsTested => {
            if args.len() != 2 || args[1].is_empty() || args[1].starts_with('-') {
                eprintln!("{command} requires exactly <manifest>");
                return Err(2);
            }
            semaprax::image_transport::serve(
                std::io::stdin().lock(),
                std::io::stdout().lock(),
                Path::new(&args[1]),
                if command == "serve-diagnostics-tested" {
                    semaprax::image_transport::ImageHostCapability::DiagnosticTests
                } else if command == "serve-diagnostics" {
                    semaprax::image_transport::ImageHostCapability::CandidateDiagnostics
                } else if command == "serve-test-candidates" {
                    semaprax::image_transport::ImageHostCapability::TestEnabled
                } else if command == "serve-candidates" {
                    semaprax::image_transport::ImageHostCapability::CandidateOnly
                } else {
                    semaprax::image_transport::ImageHostCapability::ReadOnly
                },
            )
            .map_err(|error| {
                eprintln!("{error}");
                1
            })
        }
        CommandId::Serve => {
            let path = required_path(&args, 1)?;
            let limits = serve_options(&args)?;
            let outcome = agent_transport::serve(
                &mut std::io::stdin().lock(),
                &mut std::io::stdout().lock(),
                &path,
                limits,
            )
            .map_err(|errors| report(&errors, false))?;
            if outcome.stopped_by_shutdown {
                println!("agent transport session stopped by shutdown");
            }
            Ok(())
        }
        CommandId::ContextBenchmark => {
            if args.len() != 2 {
                eprintln!("context-benchmark requires exactly one manifest path");
                return Err(2);
            }
            let path = required_path(&args, 1)?;
            let output = agent_economics::benchmark_manifest(&path)
                .map_err(|error| report(&[error], false))?;
            println!("{output}");
            Ok(())
        }
        CommandId::QualityPlan => {
            let profile = args.get(1).ok_or_else(|| {
                eprintln!("quality-plan requires quick, changed, or full");
                2
            })?;
            let plan =
                quality_route::plan(Path::new("."), profile, &args[2..]).map_err(|error| {
                    eprintln!("quality-plan: {error}");
                    2
                })?;
            print!("{plan}");
            Ok(())
        }
        CommandId::Doctor => {
            if args.get(1).map(String::as_str) == Some("verify-release") {
                let verifier = host.and_then(|host| host.offline_release_verifier);
                return cli::release::doctor_release_command(&args[1..], verifier, report);
            }
            let outcome = semaprax::doctor::run(&args[1..]).map_err(|error| {
                eprintln!("doctor: {error}");
                2
            })?;
            let (output, exit_code) = (outcome.output, outcome.exit_code);
            print!("{output}");
            if exit_code == 0 {
                Ok(())
            } else {
                Err(exit_code)
            }
        }
        CommandId::New => {
            let (destination, template) = match host {
                // The full toolchain publishes through its held-parent staged
                // authority; the standalone compiler through the bounded
                // create-new route in the compiler library.
                Some(host) => (host.new_project)(&args[1..]).map_err(|(error, code)| {
                    eprintln!("new: {error}");
                    code
                })?,
                None => {
                    let options = cli::new_project::parse(&args[1..]).map_err(|error| {
                        eprintln!("new: {error}");
                        2
                    })?;
                    let destination = project::create_project(
                        &options.destination,
                        &options.name,
                        options.template,
                    )
                    .map_err(|error| {
                        eprintln!("new: {error}");
                        1
                    })?;
                    (destination, options.template)
                }
            };
            println!("created {template} project {}", destination.display());
            Ok(())
        }
        CommandId::ProjectScaffold => {
            let (name, template, layout) = project_scaffold_options::parse(&args[1..])?;
            let artifact = project::derive_project_scaffold_v1_with_layout(name, template, layout)
                .map_err(|errors| report(&errors, false))?;
            let bytes = artifact.canonical_bytes();
            let stdout = std::io::stdout();
            let mut stdout = stdout.lock();
            stdout
                .write_all(&bytes)
                .and_then(|()| stdout.flush())
                .map_err(|error| {
                    eprintln!("project-scaffold: cannot write descriptor: {error}");
                    1
                })?;
            Ok(())
        }
        CommandId::Build => {
            let options = cli::build::parse_with_capabilities(&args[1..], host.is_some())?;
            if options.target == "rust" {
                require_private_host(host, "build --target rust")?;
            }
            match &options.input {
                cli::build::BuildInput::Source(input) => build_source(&options, input)?,
                cli::build::BuildInput::Project(manifest_path) => {
                    let build = |snapshot: &mut project::ProjectSnapshot| {
                        snapshot.check()?;
                        snapshot.manifest().admit_build_target(&options.target)?;
                        let mut output = options.output.clone().unwrap_or_else(|| {
                            let suffix = match options.target.as_str() {
                                "web" | "wasm" => "web".to_owned(),
                                "npm" => "npm".to_owned(),
                                "oci" => "oci".to_owned(),
                                "rust" => "rust".to_owned(),
                                _ => format!("out{}", std::env::consts::EXE_SUFFIX),
                            };
                            snapshot
                                .root()
                                .join(format!("{}-{suffix}", snapshot.manifest().name()))
                        });
                        if options.target == "native" {
                            output = with_native_executable_suffix(output);
                        }
                        if options.target == "rust" {
                            output = cli::build::absolute_rust_output(&output)
                                .map_err(|error| vec![error])?;
                            if snapshot.manifest().schema() != project::PROJECT_SCHEMA
                                && !snapshot.manifest().is_v8()
                                && !snapshot.manifest().is_v9()
                                && !snapshot.manifest().is_v10()
                                && !snapshot.manifest().is_v11()
                            {
                                return Err(vec![Diagnostic::io(
                                    "SPX-J114",
                                    "the rust target requires Project v1 scalar exports or the exact Project v8 owned-data-api.v1, Project v9 flat-owned-record-api.v1, Project v10 owned-utf8-api.v1, or Project v11 nested-owned-record-api.v1 profile",
                                )]);
                            }
                        }
                        // The private Windows publisher owns every filesystem effect,
                        // including parent admission. Do not pass through the legacy
                        // pathname-based parent creation/cleanup helper on this route.
                        #[cfg(windows)]
                        if matches!(options.target.as_str(), "web" | "wasm" | "npm")
                            && (snapshot.manifest().is_v8()
                                || snapshot.manifest().is_v9()
                                || snapshot.manifest().is_v10()
                                || snapshot.manifest().is_v11())
                        {
                            let host = host.ok_or_else(|| {
                                vec![Diagnostic::io(
                                    "SPX-W120",
                                    "Project v8-v11 npm publication requires semaprax-full with safe handle-relative Windows authority",
                                )]
                            })?;
                            (host.build_owned_npm)(snapshot, &output)?;
                            return Ok((output, snapshot.manifest().project_profile()));
                        }
                        let mut output_parent = options
                            .output
                            .as_ref()
                            .map(|_| cli::build::ProjectOutputParent::prepare(&output))
                            .transpose()
                            .map_err(|error| vec![error])?;
                        if options.target == "rust" {
                            output = cli::build::bind_rust_output_parent(&output)
                                .map_err(|error| vec![error])?;
                        }
                        match options.target.as_str() {
                            "web" | "wasm" => snapshot.build_web(&output)?,
                            "npm" => snapshot.build_npm(&output)?,
                            "oci" => snapshot.build_oci(&output)?,
                            "native" => snapshot.build_native(&output)?,
                            "rust" => (host.expect("private target admitted above").build_rust)(
                                snapshot, &output,
                            )?,
                            _ => unreachable!("validated project target"),
                        }
                        if let Some(parent) = &mut output_parent {
                            parent.retain().map_err(|error| vec![error])?;
                        }
                        Ok((output, snapshot.manifest().project_profile()))
                    };
                    let joins = matches!(options.target.as_str(), "native" | "web" | "wasm");
                    let hints = |errors| {
                        let mut errors =
                            cli::manifest_hint::hint_missing_manifest(errors, manifest_path);
                        // A place without its file says nothing in a Project.
                        for error in errors.iter_mut().filter(|error| error.path.is_none()) {
                            error.span = None;
                        }
                        if joins {
                            errors
                        } else {
                            project_program::explain_refusal(manifest_path, errors)
                        }
                    };
                    // Package descriptors bind the ordinary Project graph. Its
                    // digest covers the builder bill, including transport costs.
                    let output = if options.target == "native" {
                        project::with_authenticated_project_reporting(manifest_path, build, hints)
                    } else {
                        project::with_authenticated_project(manifest_path, build)
                            .map_err(|errors| hints(errors).into())
                    };
                    let output = match output {
                        Ok(output) => output,
                        Err(failure)
                            if joins
                                && failure.reported().is_some_and(project_program::may_join) =>
                        {
                            let build = if options.target == "native" {
                                project_program::build_native_after_refusal
                            } else {
                                project_program::build_web_after_refusal
                            };
                            return build(manifest_path, failure.into_legacy_unfunded(), &options);
                        }
                        Err(failure) => return Err(report_workspace(&failure, options.json)),
                    };
                    cli::project_runtime::report_build_success(
                        &options.target,
                        output.1,
                        &output.0,
                        options.json,
                    );
                }
            }
            Ok(())
        }
        CommandId::Run => {
            let options = cli::execution::parse_run(&args[1..])?;
            if let Some(policy) = &options.command_policy {
                return run_with_policy(&options, policy, host);
            }
            run_selected_input(&options)
        }
        CommandId::NetworkRun => {
            let options = cli::execution::parse_network_run(&args[1..])?;
            run_network_project(&options)
        }
        CommandId::Test => {
            if let Some(mode) = declared_tests::mode(&args[1..]) {
                return mode(&args[1..]);
            }
            let options = cli::execution::parse_test(&args[1..])?;
            match &options.input {
                cli::execution::ExecutionInput::Source(path) => {
                    declared_tests::run_source(path, &options)
                }
                cli::execution::ExecutionInput::Project(path) if options.native_test.is_some() => {
                    native_test::execute(path, &options)
                }
                cli::execution::ExecutionInput::Project(path) => {
                    cli::project_runtime::execute_held("test", path, &options)
                }
            }
        }
        CommandId::Fmt => {
            let (options, mode) = cli::fmt::invocation(&args[1..])?;
            cli::fmt::run(options, mode, |errors| report(errors, mode.json()))
        }
        CommandId::Patch => {
            if args.len() != 3 {
                eprintln!("patch requires exactly <file> <patch.spatch>");
                return Err(2);
            }
            let source_path = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let revision =
                patch::apply(&source_path, &patch_path).map_err(|errors| report(&errors, false))?;
            println!("applied semantic patch; graph is now {revision}");
            Ok(())
        }
        CommandId::WorkspaceInit => {
            if args.len() != 3 {
                eprintln!("workspace-init requires exactly <root> <path-set.json>");
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let path_set = required_path(&args, 2)?;
            let revision =
                workspace::initialize(&root, &path_set).map_err(|errors| report(&errors, false))?;
            println!("initialized semantic workspace; workspace is {revision}");
            Ok(())
        }
        CommandId::SemanticWorkspaceInit => {
            if args.len() != 3 {
                eprintln!("semantic-workspace-init requires exactly <root> <path-set.json>");
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let path_set = required_path(&args, 2)?;
            let revision = semantic_workspace::initialize(&root, &path_set)
                .map_err(|errors| report(&errors, false))?;
            println!("initialized semantic graph workspace; workspace is {revision}");
            Ok(())
        }
        CommandId::SemanticWorkspaceChangePreview => {
            if args.len() != 3 {
                eprintln!(
                    "semantic-workspace-change-preview requires exactly <root> <proposal.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let output = semantic_workspace_change::reporting::preview(&root, &proposal)
                .map_err(|failure| report_workspace(&failure, false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::SemanticWorkspaceChangeEvidence => {
            if args.len() != 3 {
                eprintln!(
                    "semantic-workspace-change-evidence requires exactly <root> <proposal.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let output = semantic_workspace_change::reporting::evidence(&root, &proposal)
                .map_err(|failure| report_workspace(&failure, false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::VerifySemanticWorkspaceChangeEvidence => {
            if args.len() != 4 {
                eprintln!(
                    "verify-semantic-workspace-change-evidence requires exactly <root> <proposal.json> <evidence.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let evidence = required_path(&args, 3)?;
            let receipt = semantic_workspace_change::reporting::verify(&root, &proposal, &evidence)
                .map_err(|failure| report_workspace(&failure, false))?;
            print!("{receipt}");
            Ok(())
        }
        CommandId::ApplySemanticWorkspaceChangeEvidence => {
            if args.len() != 4 {
                eprintln!(
                    "apply-semantic-workspace-change-evidence requires exactly <root> <proposal.json> <evidence.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let evidence = required_path(&args, 3)?;
            let receipt = semantic_workspace_change::reporting::apply(&root, &proposal, &evidence)
                .map_err(|failure| report_workspace(&failure, false))?;
            print!("{receipt}");
            Ok(())
        }
        CommandId::SemanticWorkspaceStructuralChangePreview => {
            if args.len() != 3 {
                eprintln!(
                    "semantic-workspace-structural-change-preview requires exactly <root> <proposal.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let output = semantic_workspace_structural_change::reporting::preview(&root, &proposal)
                .map_err(|failure| report_workspace(&failure, false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::SemanticWorkspaceStructuralChangeEvidence => {
            if args.len() != 3 {
                eprintln!(
                    "semantic-workspace-structural-change-evidence requires exactly <root> <proposal.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let output =
                semantic_workspace_structural_change::reporting::evidence(&root, &proposal)
                    .map_err(|failure| report_workspace(&failure, false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::VerifySemanticWorkspaceStructuralChangeEvidence => {
            if args.len() != 4 {
                eprintln!(
                    "verify-semantic-workspace-structural-change-evidence requires exactly <root> <proposal.json> <evidence.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let evidence = required_path(&args, 3)?;
            let receipt = semantic_workspace_structural_change::reporting::verify(
                &root, &proposal, &evidence,
            )
            .map_err(|failure| report_workspace(&failure, false))?;
            print!("{receipt}");
            Ok(())
        }
        CommandId::ApplySemanticWorkspaceStructuralChangeEvidence => {
            if args.len() != 4 {
                eprintln!(
                    "apply-semantic-workspace-structural-change-evidence requires exactly <root> <proposal.json> <evidence.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let evidence = required_path(&args, 3)?;
            let receipt =
                semantic_workspace_structural_change::reporting::apply(&root, &proposal, &evidence)
                    .map_err(|failure| report_workspace(&failure, false))?;
            print!("{receipt}");
            Ok(())
        }
        CommandId::SemanticWorkspaceOperationsDerive => {
            if args.len() != 3 {
                eprintln!(
                    "semantic-workspace-operations-derive requires exactly <root> <proposal.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let output = semantic_workspace_operations::reporting::derivation(&root, &proposal)
                .map_err(|failure| report_workspace(&failure, false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::SemanticWorkspaceOperationsChangeProposal => {
            if args.len() != 3 {
                eprintln!(
                    "semantic-workspace-operations-change-proposal requires exactly <root> <proposal.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let output =
                semantic_workspace_operations::reporting::derived_change_proposal(&root, &proposal)
                    .map_err(|failure| report_workspace(&failure, false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::SemanticWorkspaceOperationsEvidence => {
            if args.len() != 3 {
                eprintln!(
                    "semantic-workspace-operations-evidence requires exactly <root> <proposal.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let output = semantic_workspace_operations::reporting::evidence(&root, &proposal)
                .map_err(|failure| report_workspace(&failure, false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::VerifySemanticWorkspaceOperationsEvidence => {
            if args.len() != 4 {
                eprintln!(
                    "verify-semantic-workspace-operations-evidence requires exactly <root> <proposal.json> <evidence.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let evidence = required_path(&args, 3)?;
            let output =
                semantic_workspace_operations::reporting::verify(&root, &proposal, &evidence)
                    .map_err(|failure| report_workspace(&failure, false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::ApplySemanticWorkspaceOperationsEvidence => {
            if args.len() != 4 {
                eprintln!(
                    "apply-semantic-workspace-operations-evidence requires exactly <root> <proposal.json> <evidence.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let proposal = required_path(&args, 2)?;
            let evidence = required_path(&args, 3)?;
            let output =
                semantic_workspace_operations::reporting::apply(&root, &proposal, &evidence)
                    .map_err(|failure| report_workspace(&failure, false))?;
            print!("{output}");
            Ok(())
        }
        CommandId::WorkspaceSnapshot => {
            if args.len() != 2 {
                eprintln!("workspace-snapshot requires exactly <root>");
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let snapshot = workspace::snapshot(&root).map_err(|errors| report(&errors, false))?;
            println!("{}", snapshot.to_json());
            Ok(())
        }
        CommandId::WorkspaceGraph => {
            if args.len() != 3 {
                eprintln!("workspace-graph requires exactly <root> <entry-module>");
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let entry_module = &args[2];
            let graph = workspace_graph::snapshot(&root, entry_module)
                .map_err(|errors| report(&errors, false))?;
            println!("{}", graph.to_json());
            Ok(())
        }
        CommandId::WorkspaceContext => {
            if args.len() < 5 {
                eprintln!("workspace-context requires <root> <entry-module> <declaration|capability> <target> [--direction forward|reverse|both] [--depth N] [--max-bytes N] [--max-nodes N]");
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let entry_module = &args[2];
            let target_kind = workspace_analysis_target_kind("workspace-context", &args[3])?;
            let options = workspace_context_options(&args)?;
            let output =
                workspace_analysis::context(&root, entry_module, target_kind, &args[4], options)
                    .map_err(|errors| report(&errors, false))?;
            println!("{output}");
            Ok(())
        }
        CommandId::WorkspaceImpact => {
            if args.len() < 5 {
                eprintln!("workspace-impact requires <root> <entry-module> <declaration|capability> <target> [--depth N] [--max-bytes N] [--max-nodes N]");
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let entry_module = &args[2];
            let target_kind = workspace_analysis_target_kind("workspace-impact", &args[3])?;
            let options = workspace_impact_options(&args)?;
            let output =
                workspace_analysis::impact(&root, entry_module, target_kind, &args[4], options)
                    .map_err(|errors| report(&errors, false))?;
            println!("{output}");
            Ok(())
        }
        CommandId::WorkspaceReview => {
            if args.len() != 5 {
                eprintln!("workspace-review requires exactly <root> <entry-module> <declaration|capability> <target>");
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let entry_module = &args[2];
            let target_kind = workspace_analysis_target_kind("workspace-review", &args[3])?;
            let output = workspace_analysis::review(&root, entry_module, target_kind, &args[4])
                .map_err(|errors| report(&errors, false))?;
            println!("{output}");
            Ok(())
        }
        CommandId::WorkspacePreview => {
            if args.len() != 3 {
                eprintln!("workspace-preview requires exactly <root> <patch.wspatch>");
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let preview =
                workspace::preview(&root, &patch_path).map_err(|errors| report(&errors, false))?;
            println!("{preview}");
            Ok(())
        }
        CommandId::WorkspaceApply => {
            if args.len() != 3 {
                eprintln!("workspace-apply requires exactly <root> <patch.wspatch>");
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let revision =
                workspace::apply(&root, &patch_path).map_err(|errors| report(&errors, false))?;
            println!("applied semantic workspace transaction; workspace is now {revision}");
            Ok(())
        }
        CommandId::WorkspacePatchEvidence => {
            if args.len() != 3 {
                eprintln!("workspace-patch-evidence requires exactly <root> <patch.wspatch>");
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let evidence = workspace_patch_evidence::generate(&root, &patch_path)
                .map_err(|errors| report(&errors, false))?;
            print!("{evidence}");
            Ok(())
        }
        CommandId::VerifyWorkspacePatchEvidence => {
            if args.len() != 4 {
                eprintln!(
                    "verify-workspace-patch-evidence requires exactly <root> <patch.wspatch> <evidence.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let evidence_path = required_path(&args, 3)?;
            let receipt = workspace_patch_evidence::verify(&root, &patch_path, &evidence_path)
                .map_err(|errors| report(&errors, false))?;
            print!("{receipt}");
            Ok(())
        }
        CommandId::WorkspaceApplyWithEvidence => {
            if args.len() != 4 {
                eprintln!(
                    "workspace-apply-with-evidence requires exactly <root> <patch.wspatch> <evidence.json>"
                );
                return Err(2);
            }
            let root = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let evidence_path = required_path(&args, 3)?;
            let revision = workspace_patch_evidence::apply(&root, &patch_path, &evidence_path)
                .map_err(|errors| report(&errors, false))?;
            println!(
                "applied semantic workspace transaction with exact evidence replay; workspace is now {revision}"
            );
            Ok(())
        }
        CommandId::Impact => {
            let source_path = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let options = impact_options(&args)?;
            let report = impact::preview(&source_path, &patch_path, &options)
                .map_err(|errors| report(&errors, false))?;
            println!("{report}");
            Ok(())
        }
        CommandId::Review => {
            let output = cli::review::run(&args[1..]).map_err(|error| match error {
                cli::review::ReviewError::Usage => 2,
                cli::review::ReviewError::Diagnostics(errors) => report(&errors, false),
            })?;
            print!("{output}");
            Ok(())
        }
        CommandId::Properties => run_properties(&args),
        CommandId::HygienicGen if inline_views_selected(&args) => run_inline_views(&args),
        CommandId::HygienicGen => {
            let path = required_path(&args, 1)?;
            let options = hygienic_options(&args)?;
            let report =
                hygienic::generate(&path, &options).map_err(|errors| report(&errors, false))?;
            println!("{report}");
            Ok(())
        }
        CommandId::Openapi => {
            let path = required_path(&args, 1)?;
            let (functions, options) = openapi_options(&args)?;
            let report = openapi::generate(&path, &functions, &options)
                .map_err(|errors| report(&errors, false))?;
            println!("{report}");
            Ok(())
        }
        CommandId::OpenapiCompat => {
            if args.len() < 3 {
                eprintln!(
                    "openapi-compat requires exactly <base.json> <candidate.json> [--max-bytes N]"
                );
                return Err(2);
            }
            let base = required_path(&args, 1)?;
            let candidate = required_path(&args, 2)?;
            let options = openapi_compat_options(&args)?;
            let report = openapi::compatibility(&base, &candidate, &options)
                .map_err(|errors| report(&errors, false))?;
            println!("{report}");
            Ok(())
        }
        CommandId::AbiReport => {
            let path = required_path(&args, 1)?;
            let options = abi_report_options(&args)?;
            let report =
                abi_report::generate(&path, &options).map_err(|errors| report(&errors, false))?;
            println!("{report}");
            Ok(())
        }
        CommandId::CHeader => {
            let path = required_path(&args, 1)?;
            let (options, emit_header) = c_header_options(&args)?;
            if emit_header {
                let header = c_header::header_text(&path, &options)
                    .map_err(|errors| report(&errors, false))?;
                print!("{header}");
            } else {
                let envelope =
                    c_header::generate(&path, &options).map_err(|errors| report(&errors, false))?;
                println!("{envelope}");
            }
            Ok(())
        }
        CommandId::FreestandingObject => {
            let path = required_path(&args, 1)?;
            let options = freestanding_object_options(&args)?;
            let envelope = freestanding_object::generate(&path, &options)
                .map_err(|errors| report(&errors, false))?;
            println!("{envelope}");
            Ok(())
        }
        CommandId::CapabilityManifest => {
            let path = required_path(&args, 1)?;
            let options = capability_manifest_options(&args)?;
            let envelope = capability_manifest::generate(&path, &options)
                .map_err(|errors| report(&errors, false))?;
            println!("{envelope}");
            Ok(())
        }
        CommandId::PackageReport => {
            let path = required_path(&args, 1)?;
            let options = package_report_options(&args)?;
            let envelope = package_report::generate(&path, &options)
                .map_err(|errors| report(&errors, false))?;
            println!("{envelope}");
            Ok(())
        }
        CommandId::PackageLock => supply_chain::package_lock(&args[1..]),
        CommandId::Lock => supply_chain::project_lock(&args[1..]),
        CommandId::Resolve => supply_chain::resolve(&args[1..]),
        CommandId::PackageResolve => supply_chain::package_resolve(&args[1..]),
        CommandId::RegionReport => {
            let path = required_path(&args, 1)?;
            let options = region_report_options(&args)?;
            let envelope = region_report::generate(&path, &options)
                .map_err(|errors| report(&errors, false))?;
            println!("{envelope}");
            Ok(())
        }
        CommandId::AssurancePolicy | CommandId::AssuranceDiff | CommandId::AssuranceManifest => {
            run_assurance(command_id, &args)
        }
        CommandId::ProjectAssuranceManifest => run_project_assurance(&args),
        CommandId::ProjectProofCheck => cli::project_proof::run(&args[1..]),
        CommandId::SimdReport => {
            let path = required_path(&args, 1)?;
            let options = simd_report_options(&args)?;
            let envelope =
                simd_report::generate(&path, &options).map_err(|errors| report(&errors, false))?;
            println!("{envelope}");
            Ok(())
        }
        CommandId::ProtocolCheck => {
            let path = required_path(&args, 1)?;
            let options = protocol_check_options(&args)?;
            let envelope = protocol_check::generate(&path, &options)
                .map_err(|errors| report(&errors, false))?;
            println!("{envelope}");
            Ok(())
        }
        CommandId::Interpret if eval_session::selected(&args) => eval_session::run(&args),
        CommandId::Interpret | CommandId::InterpretStrings => run_interpret(&args),
        CommandId::PluginManifest => {
            let path = required_path(&args, 1)?;
            let options = plugin_manifest_options(&args)?;
            let envelope = plugin_manifest::generate(&path, &options)
                .map_err(|errors| report(&errors, false))?;
            println!("{envelope}");
            Ok(())
        }
        CommandId::Webapp => webapp_command(&args[1..]),
        CommandId::UiSchema => {
            let path = required_path(&args, 1)?;
            let options = ui_schema_options(&args)?;
            let envelope =
                ui_schema::generate(&path, &options).map_err(|errors| report(&errors, false))?;
            println!("{envelope}");
            Ok(())
        }
        CommandId::CxxShim => {
            let path = required_path(&args, 1)?;
            let (options, emit_fragment) = cxx_shim_options(&args)?;
            if emit_fragment {
                let fragment = cxx_shim::fragment_text(&path, &options)
                    .map_err(|errors| report(&errors, false))?;
                print!("{fragment}");
            } else {
                let envelope =
                    cxx_shim::generate(&path, &options).map_err(|errors| report(&errors, false))?;
                println!("{envelope}");
            }
            Ok(())
        }
        CommandId::CxxPackage => {
            let path = required_path(&args, 1)?;
            let options = cxx_package_options(&args)?;
            let envelope = cxx_shim::generate_package(&path, &options)
                .map_err(|errors| report(&errors, false))?;
            println!("{envelope}");
            Ok(())
        }
        CommandId::TargetEvidence => {
            if args.len() != 3 {
                eprintln!("target-evidence requires exactly <file> <patch.spatch>");
                return Err(2);
            }
            let source_path = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let report = target_evidence::preview(&source_path, &patch_path)
                .map_err(|errors| report(&errors, false))?;
            println!("{report}");
            Ok(())
        }
        CommandId::PatchEvidence => {
            if args.len() != 3 {
                eprintln!("patch-evidence requires exactly <file> <patch.spatch>");
                return Err(2);
            }
            let source_path = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let evidence = patch_evidence::generate(&source_path, &patch_path)
                .map_err(|errors| report(&errors, false))?;
            print!("{evidence}");
            Ok(())
        }
        CommandId::PatchEvidenceV2 => {
            if args.len() != 3 {
                eprintln!("patch-evidence-v2 requires exactly <file> <patch.spatch>");
                return Err(2);
            }
            let source_path = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let evidence = patch_evidence::generate_v2(&source_path, &patch_path)
                .map_err(|errors| report(&errors, false))?;
            print!("{evidence}");
            Ok(())
        }
        CommandId::VerifyPatchEvidence => {
            if args.len() != 4 {
                eprintln!(
                    "verify-patch-evidence requires exactly <file> <patch.spatch> <evidence.json>"
                );
                return Err(2);
            }
            let source_path = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let evidence_path = required_path(&args, 3)?;
            let receipt = patch_evidence::verify(&source_path, &patch_path, &evidence_path)
                .map_err(|errors| report(&errors, false))?;
            print!("{receipt}");
            Ok(())
        }
        CommandId::VerifyPatchEvidenceV2 => {
            if args.len() != 4 {
                eprintln!(
                    "verify-patch-evidence-v2 requires exactly <file> <patch.spatch> <evidence.json>"
                );
                return Err(2);
            }
            let source_path = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let evidence_path = required_path(&args, 3)?;
            let receipt = patch_evidence::verify_v2(&source_path, &patch_path, &evidence_path)
                .map_err(|errors| report(&errors, false))?;
            print!("{receipt}");
            Ok(())
        }
        CommandId::PatchWithEvidence => {
            if args.len() != 4 {
                eprintln!(
                    "patch-with-evidence requires exactly <file> <patch.spatch> <evidence.json>"
                );
                return Err(2);
            }
            let source_path = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let evidence_path = required_path(&args, 3)?;
            let revision = patch_evidence::apply(&source_path, &patch_path, &evidence_path)
                .map_err(|errors| report(&errors, false))?;
            println!("applied semantic patch with exact evidence replay; graph is now {revision}");
            Ok(())
        }
        CommandId::PatchWithEvidenceV2 => {
            if args.len() != 4 {
                eprintln!(
                    "patch-with-evidence-v2 requires exactly <file> <patch.spatch> <evidence.json>"
                );
                return Err(2);
            }
            let source_path = required_path(&args, 1)?;
            let patch_path = required_path(&args, 2)?;
            let evidence_path = required_path(&args, 3)?;
            let revision = patch_evidence::apply_v2(&source_path, &patch_path, &evidence_path)
                .map_err(|errors| report(&errors, false))?;
            println!("applied semantic patch with exact evidence replay; graph is now {revision}");
            Ok(())
        }
        CommandId::Repairs => {
            if args.len() != 4 || args[2] != "assign-function-id" {
                eprintln!("repairs requires <file> assign-function-id <automatic-function-id>");
                return Err(2);
            }
            let source_path = required_path(&args, 1)?;
            let query = repair::DiagnosticRepairQuery::assign_function_id(args[3].clone())
                .map_err(|error| {
                    eprintln!("{error}");
                    2
                })?;
            let report =
                repair::query(&source_path, &query).map_err(|errors| report(&errors, false))?;
            println!("{report}");
            Ok(())
        }
        CommandId::Repair => {
            if args.len() != 5 || args[3] != "--persistent-id" {
                eprintln!("repair requires <file> <repair-id> --persistent-id <persistent-id>");
                return Err(2);
            }
            let source_path = required_path(&args, 1)?;
            let persistent_id =
                repair::PersistentDeclarationId::new(args[4].clone()).map_err(|error| {
                    eprintln!("{error}");
                    2
                })?;
            let preview = repair::instantiate(&source_path, &args[2], &persistent_id)
                .map_err(|errors| report(&errors, false))?;
            println!("{preview}");
            Ok(())
        }
        CommandId::Version => {
            let output = cli::version::render(cli::version::Invocation::Command, &args[1..])
                .map_err(|error| {
                    eprintln!("{error}");
                    2
                })?;
            print!("{output}");
            Ok(())
        }
        CommandId::VersionFlag => {
            let output = cli::version::render(cli::version::Invocation::Flag, &args[1..]).map_err(
                |error| {
                    eprintln!("{error}");
                    2
                },
            )?;
            print!("{output}");
            Ok(())
        }
        CommandId::Help => {
            if args.len() == 1 {
                print_help(host.is_some());
                Ok(())
            } else {
                eprintln!("unknown command `{command}`\n");
                print_help(host.is_some());
                Err(2)
            }
        }
    }
}
