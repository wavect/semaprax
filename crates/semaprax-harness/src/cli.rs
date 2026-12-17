//! `semaprax harness <verb>` dispatcher. Each verb is owned by one module;
//! this table only routes, it holds no verb logic.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Explicit process environment handed to every verb. Verbs read no ambient
/// environment except through this value.
#[derive(Clone, Debug, Default)]
pub struct Environment {
    /// `$SEMAPRAX_HARNESS_HOME` or `$HOME/.config/semaprax/harness`.
    pub harness_home: Option<PathBuf>,
    /// Compiler executable used as a service (`--compiler`, `$SEMAPRAX_COMPILER`,
    /// or the full toolchain's own executable).
    pub compiler: Option<PathBuf>,
    /// Current working directory.
    pub cwd: PathBuf,
    /// Selected variables the host may forward deliberately (never wholesale).
    pub vars: BTreeMap<String, String>,
}

/// Resolve a user-supplied path against the explicit working directory.
pub(crate) fn abs(env: &Environment, p: &str) -> PathBuf {
    let p = Path::new(p);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        env.cwd.join(p)
    }
}

/// Marker variables the host sets for nested invocations.
pub const FORWARDED_MARKERS: [&str; 3] = [
    "SEMAPRAX_HARNESS_BRIDGE_DEPTH",
    "SEMAPRAX_HARNESS_COMMAND_VIEW_LINEAGE",
    "SEMAPRAX_HARNESS_EXTERNAL_VIEW_OWNER",
];

/// Credential variable names declared by the machine-local endpoint catalog
/// (empty when absent or unreadable).
pub fn credential_env_names(home: Option<&std::path::Path>) -> Vec<String> {
    let Some(home) = home else { return Vec::new() };
    crate::endpoint::Catalog::load(home)
        .map(|c| {
            c.endpoints
                .values()
                .filter_map(|e| e.credential_env.clone())
                .collect()
        })
        .unwrap_or_default()
}

impl Environment {
    pub fn from_process() -> Self {
        Self::from_lookup(|key| std::env::var_os(key))
    }

    /// Selects the forwarded variables from `lookup` instead of the process
    /// environment, so a caller can supply variables without mutating state
    /// that every thread and child process shares. A value that is not valid
    /// Unicode is not forwarded.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<OsString>) -> Self {
        let text = |key: &str| lookup(key).and_then(|v| v.into_string().ok());
        let home = lookup("SEMAPRAX_HARNESS_HOME")
            .map(PathBuf::from)
            .or_else(|| lookup("HOME").map(|h| PathBuf::from(h).join(".config/semaprax/harness")));
        let compiler = lookup("SEMAPRAX_COMPILER").map(PathBuf::from);
        let mut vars = BTreeMap::new();
        for key in ["HOME", "PATH", "TMPDIR"] {
            if let Some(v) = text(key) {
                vars.insert(key.to_string(), v);
            }
        }
        // Host-set recursion/ownership markers cross real process boundaries.
        for key in FORWARDED_MARKERS {
            if let Some(v) = text(key) {
                vars.insert(key.to_string(), v);
            }
        }
        // Only variables named by the adopted endpoint catalog's `credential_env`
        // fields are forwarded, never the whole environment.
        for key in credential_env_names(home.as_deref()) {
            if let Some(v) = text(&key) {
                vars.insert(key, v);
            }
        }
        Self {
            harness_home: home,
            compiler,
            cwd: std::env::current_dir().unwrap_or_default(),
            vars,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Outcome {
    pub fn ok(stdout: impl Into<String>) -> Self {
        Self {
            code: 0,
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }
    pub fn refused(diagnostic: &crate::diag::HarnessDiagnostic) -> Self {
        Self {
            code: 1,
            stdout: String::new(),
            stderr: format!("{diagnostic}\n"),
        }
    }
    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            code: 2,
            stdout: String::new(),
            stderr: format!("{}\n{USAGE}", message.into()),
        }
    }
}

pub const USAGE: &str = "usage: semaprax harness <verb> [args]\n\
verbs: status explain resolve adopt trust revoke inspect run apply context exec recover decide endpoints skills updates bridge report conformance bench setup evolve\n";

pub type Verb = fn(&[String], &Environment) -> Outcome;

/// Closed verb table: verb name -> owning module entry point.
pub const VERBS: &[(&str, Verb)] = &[
    ("status", crate::profile::cli_status),
    ("explain", crate::profile::cli_explain),
    ("resolve", crate::profile::cli_resolve),
    ("adopt", crate::profile::cli_adopt),
    ("trust", crate::profile::cli_trust),
    ("revoke", crate::profile::cli_revoke),
    ("inspect", crate::profile::cli_inspect),
    ("run", crate::workflow::cli_run),
    ("apply", crate::workflow::cli_apply),
    ("context", crate::context::cli_context),
    ("exec", crate::command_view::cli_exec),
    ("recover", crate::command_view::cli_recover),
    ("decide", crate::decision::cli_decide),
    ("endpoints", crate::endpoint::cli_endpoints),
    ("skills", crate::skills::cli_skills),
    ("updates", crate::updates::cli_updates),
    ("bridge", crate::bridge::cli_bridge),
    ("report", crate::observe::cli_report),
    ("conformance", crate::conformance::cli_conformance),
    ("bench", crate::bench::cli_bench),
    ("setup", crate::profile::cli_setup),
    ("evolve", crate::evolution::cli::cli_evolve),
];

pub fn run(args: &[String], env: &Environment) -> Outcome {
    let Some((verb, rest)) = args.split_first() else {
        return Outcome::usage("missing verb");
    };
    if verb == "--help" || verb == "-h" || verb == "help" {
        return Outcome::ok(USAGE);
    }
    match VERBS.iter().find(|(name, _)| name == verb) {
        Some((_, entry)) => entry(rest, env),
        None => Outcome::usage(format!("unknown harness verb `{verb}`")),
    }
}

/// Placeholder used by a verb whose owning work item has not landed yet.
pub fn unimplemented_verb(verb: &str) -> Outcome {
    Outcome {
        code: 2,
        stdout: String::new(),
        stderr: format!("harness verb `{verb}` is not implemented yet\n"),
    }
}
