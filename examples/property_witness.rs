//! Read-only, deterministic reduction or exact replay of one property witness.
use semaprax::properties::{
    reduce_counterexample, reduce_targeted, TargetedMode, TargetedOptions, WitnessRange,
    DEFAULT_SEED,
};
use std::io::{Read, Write};
use std::path::Path;

#[path = "property_witness/junit.rs"]
mod junit;

fn number<T: std::str::FromStr>(input: &str) -> Result<T, String> {
    if input.is_empty() || !input.bytes().all(|b| b.is_ascii_digit()) {
        return Err("expected unsigned decimal integer".into());
    }
    input.parse().map_err(|_| "integer out of range".into())
}

fn receipt(path: &Path) -> Result<Vec<u8>, String> {
    const LIMIT: u64 = 65536;
    if !path.is_file() {
        return Err("expected regular receipt file".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| "unreadable receipt")?;
    if bytes.len() as u64 > LIMIT {
        return Err("oversized receipt".into());
    }
    Ok(bytes)
}

// Classify only the freshly generated report. An untrusted receipt never
// supplies the status or changes the requested analysis.
fn strict_status(obs: &serde_json::Value) -> i32 {
    match obs["outcome"].as_str() {
        Some("counterexample") => 3,
        Some("no_counterexample_observed")
            if obs["passed"].as_u64().is_some_and(|n| n > 0)
                && obs["runtime"] == 0
                && obs["ensures"].as_u64().is_some_and(|n| n > 0) =>
        {
            0
        }
        _ => 4,
    }
}

const TARGETED: &str = "semaprax.property-witness-targeted.v1";
const FIELDS: [&str; 7] = [
    "mode",
    "ranges",
    "coupled",
    "attempted",
    "total",
    "truncated",
    "receipt_sha256",
];

fn report_status(report: &serde_json::Value) -> i32 {
    match strict_status(&report["observation"]) {
        0 if report["schema"] == TARGETED && report["truncated"] == true => 4,
        status => status,
    }
}

// Render only after exact replay. The digest identifies the full bytes and
// cannot be substituted for those bytes on the verification route.
fn brief(report: &serde_json::Value) -> Vec<u8> {
    use serde_json::json;
    let id = &report["stable_id"];
    let obs = &report["observation"];
    let mut view = match obs["outcome"].as_str() {
        Some("counterexample") => {
            json!({"id":id,"status":"counterexample","clause":obs["ensures_index"],"reduced":obs["reduced"]})
        }
        Some("no_counterexample_observed") => {
            let status = if report_status(report) == 0 {
                "sampled"
            } else if obs["ensures"] == 0 {
                "no_postcondition"
            } else {
                "inconclusive"
            };
            let tested = if obs["ensures"] == 0 {
                json!(0)
            } else {
                obs["passed"].clone()
            };
            json!({"id":id,"status":status,"passed":tested,"filtered":obs["filtered"],"runtime":obs["runtime"]})
        }
        _ => json!({"id":id,"status":"deferred","reason":obs["reason"]}),
    };
    if report["schema"] == TARGETED {
        for field in FIELDS {
            view[field] = report[field].clone();
        }
    }
    let mut bytes = view.to_string().into_bytes();
    bytes.push(b'\n');
    bytes
}

fn run(args: &[String]) -> Result<i32, String> {
    run_to(args, std::io::stdout())
}

fn run_to(args: &[String], mut out: impl Write) -> Result<i32, String> {
    let [path, id, options @ ..] = args else {
        return Err("usage: property_witness FILE ID [--seed N] [--max-cases N] [--max-probes N] [--verify FILE] [--strict] [--brief|--junit] [--range NAME=MIN..MAX] [--product] [--coupled]".into());
    };
    let (mut seed, mut cases, mut probes, mut verify) = (None, None, None, None);
    let (mut strict, mut concise, mut xml) = (false, false, false);
    let (mut product, mut coupled) = (false, false);
    let mut ranges = Vec::new();
    let mut options = options.iter();
    while let Some(flag) = options.next() {
        if flag == "--product" && !product {
            product = true;
            continue;
        }
        if flag == "--coupled" && !coupled {
            coupled = true;
            continue;
        }
        if flag == "--junit" && !xml {
            xml = true;
            continue;
        }
        if flag == "--brief" && !concise {
            concise = true;
            continue;
        }
        if flag == "--strict" && !strict {
            strict = true;
            continue;
        }
        let Some(value) = options.next() else {
            return Err("missing option value".into());
        };
        match flag.as_str() {
            "--seed" if seed.is_none() => seed = Some(number(value)?),
            "--max-cases" if cases.is_none() => cases = Some(number(value)?),
            "--max-probes" if probes.is_none() => probes = Some(number(value)?),
            "--verify" if verify.is_none() => verify = Some(receipt(Path::new(value))?),
            "--range" => {
                let (parameter, span) = value.split_once('=').ok_or("expected NAME=MIN..MAX")?;
                let (min, max) = span.split_once("..").ok_or("expected NAME=MIN..MAX")?;
                if parameter.is_empty() {
                    return Err("empty parameter".into());
                }
                ranges.push(WitnessRange {
                    parameter: parameter.to_owned(),
                    min: min.parse().map_err(|_| "invalid minimum")?,
                    max: max.parse().map_err(|_| "invalid maximum")?,
                });
            }
            _ => return Err("unknown or repeated option".into()),
        }
    }
    if concise && xml {
        return Err("--brief and --junit cannot be combined".into());
    }
    let targeted = product || coupled || !ranges.is_empty();
    let mut bytes = if targeted {
        reduce_targeted(
            Path::new(path),
            id,
            TargetedOptions {
                seed: seed.unwrap_or(DEFAULT_SEED),
                max_cases: cases.unwrap_or(64),
                max_probes: probes.unwrap_or(256),
                ranges: &ranges,
                mode: if product {
                    TargetedMode::Product
                } else {
                    TargetedMode::Range
                },
                coupled,
            },
        )
    } else {
        reduce_counterexample(
            Path::new(path),
            id,
            seed.unwrap_or(DEFAULT_SEED),
            cases.unwrap_or(64),
            probes.unwrap_or(256),
        )
    }
    .map_err(|errors| format!("{errors:?}"))?
    .into_bytes();
    bytes.push(b'\n');
    if verify.is_some_and(|expected| expected != bytes) {
        return Ok(1);
    }
    let mut status = 0;
    if concise || strict || xml {
        let mut report: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| "invalid witness output")?;
        if targeted && (xml || concise) {
            report["receipt_sha256"] = semaprax::audit_capsule::sha256_digest(&bytes).into();
        }
        if strict || xml {
            status = report_status(&report);
        }
        if concise {
            bytes = brief(&report);
        }
        if xml {
            bytes = junit::render(&report)?;
        }
    }
    out.write_all(&bytes).map_err(|_| "output failed")?;
    Ok(status)
}

fn main() {
    let args: Result<Vec<_>, _> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.into_string())
        .collect();
    let result = args
        .map_err(|_| String::from("non-UTF-8 argument"))
        .and_then(|args| run(&args));
    std::process::exit(result.unwrap_or_else(|error| {
        eprintln!("{error}");
        2
    }));
}

#[cfg(test)]
#[path = "../tests/support/temp_dir.rs"]
mod temp_dir;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn junit_and_brief_are_incompatible_before_reading_input() {
        let args = ["missing.spx", "id", "--brief", "--junit"].map(str::to_owned);
        assert_eq!(
            run(&args).unwrap_err(),
            "--brief and --junit cannot be combined"
        );
    }

    #[test]
    fn strict_exit_needs_a_tested_clause_and_no_runtime_failures() {
        let root = temp_dir::TempDir::new("strict-witness");
        let path = root.join("probe.spx");
        for (decl, status) in [
            ("(x:i64) -> i64 ensures result == x { x }", 0),
            ("(x:i64) -> i64 requires x > 0 ensures result == x { x }", 0),
            ("(x:i64) -> i64 ensures result != x { x }", 3),
            ("(x:i64) -> i64 { x }", 4),
            (
                "(x:i64) -> i64 requires x != x ensures result == x { x }",
                4,
            ),
            ("(x:i64) -> i64 ensures result == result { 1 / x }", 4),
            ("(x:usize) -> usize ensures result == x { x }", 0),
        ] {
            let src=format!("module probe;\n@id(\"probe.id\") fn identity{decl}\n@id(\"app.main\") fn main()->i64 {{ 0 }}\n");
            std::fs::write(&path, src).unwrap();
            let report = reduce_counterexample(&path, "probe.id", 42, 16, 256).unwrap();
            let full: serde_json::Value = serde_json::from_str(&report).unwrap();
            let view: serde_json::Value = serde_json::from_slice(&brief(&full)).unwrap();
            assert_eq!(view["id"], "probe.id");
            assert!(view.get("source_sha256").is_none());
            assert_eq!(view["status"] == "sampled", status == 0);
            assert_eq!(view["status"] == "counterexample", status == 3);
            assert_eq!(strict_status(&full["observation"]), status, "{report}");
        }
    }

    #[test]
    fn targeted_views_replay_and_refuse_changed_searches() {
        let root = temp_dir::TempDir::new("targeted-projections");
        let path = root.join("probe.spx");
        let receipt = root.join("witness.json");
        let source = r#"module probe;
@id("probe.id") fn identity(x:i64) -> i64 ensures result == x { x }
@id("app.main") fn main()->i64 { 0 }
"#;
        std::fs::write(&path, source).unwrap();
        let base = [
            path.to_str().unwrap(),
            "probe.id",
            "--range",
            "x=1..3",
            "--max-cases",
            "2",
            "--seed",
            "42",
            "--max-probes",
            "12",
            "--coupled",
        ];
        let invoke = |options: &[&str]| {
            let mut out = Vec::new();
            let status = run_to(
                &options.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                &mut out,
            )
            .unwrap();
            (status, out)
        };
        let product = [&base[..], &["--product"]].concat();
        for (args, status, expected) in
            [(&base[..], 0, "sampled"), (&product[..], 4, "inconclusive")]
        {
            let (code, full) = invoke(args);
            assert_eq!(code, 0);
            let digest = semaprax::audit_capsule::sha256_digest(&full);
            std::fs::write(&receipt, &full).unwrap();
            let replay = [args, &["--verify", receipt.to_str().unwrap()]].concat();
            let brief_args = [&replay[..], &["--brief", "--strict"]].concat();
            let xml_args = [&replay[..], &["--junit"]].concat();
            let (code, brief) = invoke(&brief_args);
            assert_eq!(code, status);
            let view: serde_json::Value = serde_json::from_slice(&brief).unwrap();
            assert_eq!(view["receipt_sha256"], digest);
            assert_eq!(view["status"], expected);
            assert_eq!(view["attempted"], 2);
            assert_eq!(view["coupled"], true);
            assert_eq!(view["truncated"] == true, status == 4);
            let (code, xml) = invoke(&xml_args);
            assert_eq!(code, status);
            let text = std::str::from_utf8(&xml).unwrap();
            assert!(text.contains(&digest) && text.contains(expected));
            assert_eq!(text.contains("<error "), status == 4);
            for (index, change) in [(3, "x=0..2"), (5, "3"), (7, "43"), (9, "11")] {
                let mut drift = brief_args.clone();
                drift[index] = change;
                assert_eq!(invoke(&drift), (1, vec![]));
            }
            std::fs::write(&path, format!("{source}\n")).unwrap();
            assert_eq!(invoke(&xml_args), (1, vec![]));
            std::fs::write(&path, source).unwrap();
            for forged in [brief, xml] {
                std::fs::write(&receipt, forged).unwrap();
                assert_eq!(invoke(&brief_args), (1, vec![]));
                assert_eq!(invoke(&xml_args), (1, vec![]));
            }
        }
        std::fs::write(&path, source.replace("== x", "!= x")).unwrap();
        let (code, out) = invoke(&[&product[..], &["--junit"]].concat());
        assert_eq!(code, 3);
        assert!(std::str::from_utf8(&out).unwrap().contains("<failure "));
    }
}
