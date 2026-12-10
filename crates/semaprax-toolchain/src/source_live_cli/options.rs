use std::path::{Path, PathBuf};

pub(super) fn is_absolute_like(path: &Path) -> bool {
    path.is_absolute() || path.to_string_lossy().starts_with('/')
}

use semaprax::agent_lifecycle::iterative::source_live::{SourceIoLimits, SourceLivePricing};
use serde_json::{Map, Value};

use super::{checkpoint::bounded_read, CliError};

const MAX_CONFIG_BYTES: usize = 8192;
const MAX_TOKEN_BYTES: usize = 240;

#[cfg(test)]
#[path = "options_tests.rs"]
mod tests;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SessionConfig {
    pub manifest: PathBuf,
    pub source_path: String,
    pub agent_id: String,
    pub step_id: String,
    pub task_path: PathBuf,
    pub task_budget: i64,
    pub read_path: PathBuf,
    pub deadline_millis: i64,
    pub ceiling: i64,
    pub reservation_units: i64,
    pub max_iterations: usize,
    pub max_stages: usize,
    pub max_steps_per_stage: usize,
    pub max_total_steps: usize,
    pub response_limit: usize,
    pub pricing: Option<SourceLivePricing>,
    pub io_limits: Option<SourceIoLimits>,
}

impl SessionConfig {
    pub(super) fn load(path: &Path) -> Result<Self, CliError> {
        if !is_absolute_like(path) {
            return Err(CliError::usage("configuration path must be absolute"));
        }
        let bytes = bounded_read(path, MAX_CONFIG_BYTES)?;
        let value: Value = serde_json::from_slice(&bytes)
            .map_err(|_| CliError::refused("configuration JSON is malformed"))?;
        let canonical = serde_json::to_vec(&value)
            .map_err(|_| CliError::refused("configuration cannot be encoded"))?;
        if bytes.as_slice() != canonical.as_slice()
            && bytes.strip_suffix(b"\n") != Some(canonical.as_slice())
        {
            // Re-encoding collapses duplicate keys and alternate spellings.
            // Exact replay therefore rejects them before any host boundary.
            return Err(CliError::refused("configuration must be canonical JSON"));
        }
        let map = value
            .as_object()
            .ok_or(CliError::refused("configuration must be an object"))?;
        const V1_KEYS: [&str; 16] = [
            "schema",
            "manifest",
            "source_path",
            "agent_id",
            "step_id",
            "task_path",
            "task_budget",
            "read_path",
            "deadline_millis",
            "ceiling",
            "reservation_units",
            "max_iterations",
            "max_stages",
            "max_steps_per_stage",
            "max_total_steps",
            "response_limit",
        ];
        const V2_KEYS: [&str; 17] = [
            "schema",
            "manifest",
            "source_path",
            "agent_id",
            "step_id",
            "task_path",
            "task_budget",
            "read_path",
            "deadline_millis",
            "ceiling",
            "reservation_units",
            "max_iterations",
            "max_stages",
            "max_steps_per_stage",
            "max_total_steps",
            "response_limit",
            "pricing",
        ];
        const V3_KEYS: [&str; 18] = [
            "schema",
            "manifest",
            "source_path",
            "agent_id",
            "step_id",
            "task_path",
            "task_budget",
            "read_path",
            "deadline_millis",
            "ceiling",
            "reservation_units",
            "max_iterations",
            "max_stages",
            "max_steps_per_stage",
            "max_total_steps",
            "response_limit",
            "pricing",
            "io_limits",
        ];
        let schema = text(map, "schema")?;
        let (pricing, io_limits) = match schema {
            "semaprax.source-live-cli.config.v1"
                if map.len() == V1_KEYS.len()
                    && V1_KEYS.iter().all(|key| map.contains_key(*key)) =>
            {
                (None, None)
            }
            "semaprax.source-live-cli.config.v2"
                if map.len() == V2_KEYS.len()
                    && V2_KEYS.iter().all(|key| map.contains_key(*key)) =>
            {
                (Some(pricing(map)?), None)
            }
            "semaprax.source-live-cli.config.v3"
                if map.len() == V3_KEYS.len()
                    && V3_KEYS.iter().all(|key| map.contains_key(*key)) =>
            {
                (Some(pricing(map)?), Some(io_limits(map)?))
            }
            "semaprax.source-live-cli.config.v1"
            | "semaprax.source-live-cli.config.v2"
            | "semaprax.source-live-cli.config.v3" => {
                return Err(CliError::refused(
                    "configuration has missing or unknown keys",
                ));
            }
            _ => return Err(CliError::refused("configuration schema is unsupported")),
        };
        if matches!(
            schema,
            "semaprax.source-live-cli.config.v2" | "semaprax.source-live-cli.config.v3"
        ) && pricing.is_none()
        {
            return Err(CliError::refused(
                "configuration has missing or unknown keys",
            ));
        }
        let manifest = absolute(map, "manifest")?;
        let task_path = absolute(map, "task_path")?;
        let read_path = absolute(map, "read_path")?;
        let source_path = token(map, "source_path")?;
        if is_absolute_like(Path::new(&source_path))
            || Path::new(&source_path)
                .components()
                .any(|component| !matches!(component, std::path::Component::Normal(_)))
            || !source_path.ends_with(".spx")
        {
            return Err(CliError::refused(
                "source_path must be a relative Project .spx path",
            ));
        }
        let agent_id = token(map, "agent_id")?;
        let step_id = token(map, "step_id")?;
        let task_budget = nonnegative_i64(map, "task_budget")?;
        let deadline_millis = positive_i64(map, "deadline_millis")?;
        let ceiling = nonnegative_i64(map, "ceiling")?;
        let reservation_units = positive_i64(map, "reservation_units")?;
        let max_iterations = positive_usize(map, "max_iterations")?;
        let max_stages = positive_usize(map, "max_stages")?;
        let max_steps_per_stage = positive_usize(map, "max_steps_per_stage")?;
        let max_total_steps = positive_usize(map, "max_total_steps")?;
        let response_limit = positive_usize(map, "response_limit")?;
        if max_iterations > 4096
            || max_stages > 12_289
            || max_steps_per_stage > 1_000_000
            || max_total_steps > 1_000_000_000
            || response_limit > 65_536
        {
            return Err(CliError::refused(
                "configuration exceeds source journal limits",
            ));
        }
        Ok(Self {
            manifest,
            source_path,
            agent_id,
            step_id,
            task_path,
            task_budget,
            read_path,
            deadline_millis,
            ceiling,
            reservation_units,
            max_iterations,
            max_stages,
            max_steps_per_stage,
            max_total_steps,
            response_limit,
            pricing,
            io_limits,
        })
    }
}

fn io_limits(map: &Map<String, Value>) -> Result<SourceIoLimits, CliError> {
    const KEYS: [&str; 3] = [
        "max_request_bytes",
        "max_total_request_bytes",
        "max_total_response_bytes",
    ];
    let value = map
        .get("io_limits")
        .and_then(Value::as_object)
        .ok_or(CliError::refused("io limits must be an object"))?;
    if value.len() != KEYS.len() || !KEYS.iter().all(|key| value.contains_key(*key)) {
        return Err(CliError::refused("io limits have missing or unknown keys"));
    }
    let max_request_bytes = nonnegative_usize(value, "max_request_bytes")?;
    if max_request_bytes > 65_536 {
        return Err(CliError::refused(
            "io request limit exceeds source journal limits",
        ));
    }
    Ok(SourceIoLimits {
        max_request_bytes,
        max_total_request_bytes: nonnegative_u64(value, "max_total_request_bytes")?,
        max_total_response_bytes: nonnegative_u64(value, "max_total_response_bytes")?,
    })
}

fn pricing(map: &Map<String, Value>) -> Result<SourceLivePricing, CliError> {
    const KEYS: [&str; 4] = [
        "currency",
        "minor_unit_exponent",
        "price_per_work_unit_minor",
        "money_ceiling_minor",
    ];
    let value = map
        .get("pricing")
        .and_then(Value::as_object)
        .ok_or(CliError::refused("pricing must be an object"))?;
    if value.len() != KEYS.len() || !KEYS.iter().all(|key| value.contains_key(*key)) {
        return Err(CliError::refused("pricing has missing or unknown keys"));
    }
    let currency = text(value, "currency")?;
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(CliError::refused("pricing currency is invalid"));
    }
    let minor_unit_exponent = value
        .get("minor_unit_exponent")
        .and_then(Value::as_u64)
        .and_then(|number| u8::try_from(number).ok())
        .filter(|number| *number <= 9)
        .ok_or(CliError::refused("pricing minor unit exponent is invalid"))?;
    Ok(SourceLivePricing {
        currency: currency.to_owned(),
        minor_unit_exponent,
        price_per_work_unit_minor: positive_i64(value, "price_per_work_unit_minor")?,
        money_ceiling_minor: nonnegative_i64(value, "money_ceiling_minor")?,
    })
}

pub(super) fn text<'a>(map: &'a Map<String, Value>, key: &str) -> Result<&'a str, CliError> {
    map.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::refused("configuration field has the wrong type"))
}

pub(super) fn token(map: &Map<String, Value>, key: &str) -> Result<String, CliError> {
    let value = text(map, key)?;
    if value.is_empty()
        || value.len() > MAX_TOKEN_BYTES
        || value.bytes().any(|byte| byte.is_ascii_control())
    {
        return Err(CliError::refused("configuration identifier is invalid"));
    }
    Ok(value.to_owned())
}

pub(super) fn absolute(map: &Map<String, Value>, key: &str) -> Result<PathBuf, CliError> {
    let path = PathBuf::from(text(map, key)?);
    if !is_absolute_like(&path) {
        return Err(CliError::refused("configuration path must be absolute"));
    }
    Ok(path)
}

pub(super) fn signed_i64(map: &Map<String, Value>, key: &str) -> Result<i64, CliError> {
    map.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| CliError::refused("configuration integer is invalid"))
}

pub(super) fn positive_i64(map: &Map<String, Value>, key: &str) -> Result<i64, CliError> {
    let value = signed_i64(map, key)?;
    (value > 0)
        .then_some(value)
        .ok_or_else(|| CliError::refused("configuration integer must be positive"))
}

pub(super) fn nonnegative_i64(map: &Map<String, Value>, key: &str) -> Result<i64, CliError> {
    let value = signed_i64(map, key)?;
    (value >= 0)
        .then_some(value)
        .ok_or_else(|| CliError::refused("configuration integer must be nonnegative"))
}

pub(super) fn positive_usize(map: &Map<String, Value>, key: &str) -> Result<usize, CliError> {
    let value = nonnegative_usize(map, key)?;
    (value > 0)
        .then_some(value)
        .ok_or_else(|| CliError::refused("configuration capacity must be positive"))
}

fn nonnegative_usize(map: &Map<String, Value>, key: &str) -> Result<usize, CliError> {
    map.get(key)
        .and_then(Value::as_u64)
        .and_then(|number| usize::try_from(number).ok())
        .ok_or_else(|| CliError::refused("configuration capacity is invalid"))
}

fn nonnegative_u64(map: &Map<String, Value>, key: &str) -> Result<u64, CliError> {
    map.get(key)
        .and_then(Value::as_u64)
        .ok_or(CliError::refused("configuration capacity is invalid"))
}

pub(super) enum Command {
    Run {
        config: PathBuf,
        checkpoint: PathBuf,
        executable: PathBuf,
        scratch: PathBuf,
    },
    Resume {
        config: PathBuf,
        checkpoint: PathBuf,
        executable: PathBuf,
        scratch: PathBuf,
    },
    Migrate {
        previous_config: PathBuf,
        previous_checkpoint: PathBuf,
        destination_config: PathBuf,
        destination_checkpoint: PathBuf,
        function: String,
        steps: usize,
        executable: PathBuf,
        scratch: PathBuf,
    },
}

impl Command {
    pub(super) fn parse(arguments: &[String]) -> Result<Self, CliError> {
        let Some((verb, rest)) = arguments.split_first() else {
            return Err(CliError::usage("expected run, resume, or migrate"));
        };
        let (positionals, flags) = match verb.as_str() {
            "run" | "resume" if rest.len() == 6 => (&rest[..2], &rest[2..]),
            "migrate" if rest.len() == 10 => (&rest[..6], &rest[6..]),
            _ => return Err(CliError::usage("source-live operand count is invalid")),
        };
        if flags[0] != "--opencode" || flags[2] != "--scratch" {
            return Err(CliError::usage(
                "expected --opencode ABS --scratch EMPTY_ABS",
            ));
        }
        let executable = absolute_operand(&flags[1])?;
        let scratch = absolute_operand(&flags[3])?;
        match verb.as_str() {
            "run" => Ok(Self::Run {
                config: absolute_operand(&positionals[0])?,
                checkpoint: absolute_operand(&positionals[1])?,
                executable,
                scratch,
            }),
            "resume" => Ok(Self::Resume {
                config: absolute_operand(&positionals[0])?,
                checkpoint: absolute_operand(&positionals[1])?,
                executable,
                scratch,
            }),
            "migrate" => {
                let steps = positionals[5]
                    .parse::<usize>()
                    .ok()
                    .filter(|steps| *steps > 0 && *steps <= 1_000_000)
                    .ok_or(CliError::usage("migration steps must be in 1..=1000000"))?;
                let function = positionals[4].clone();
                if function.is_empty()
                    || function.len() > MAX_TOKEN_BYTES
                    || function.bytes().any(|byte| byte.is_ascii_control())
                {
                    return Err(CliError::usage("migration function identity is invalid"));
                }
                Ok(Self::Migrate {
                    previous_config: absolute_operand(&positionals[0])?,
                    previous_checkpoint: absolute_operand(&positionals[1])?,
                    destination_config: absolute_operand(&positionals[2])?,
                    destination_checkpoint: absolute_operand(&positionals[3])?,
                    function,
                    steps,
                    executable,
                    scratch,
                })
            }
            _ => unreachable!(),
        }
    }
}

fn absolute_operand(value: &str) -> Result<PathBuf, CliError> {
    let path = PathBuf::from(value);
    if !is_absolute_like(&path) {
        return Err(CliError::usage(
            "source-live operands must be absolute paths",
        ));
    }
    Ok(path)
}
