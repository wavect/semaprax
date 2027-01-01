//! The human and JSON views share one lock verification and one byte budget.
use semaprax::diagnostic::terminal_field;
use serde_json::Value;
use std::fmt::Write as _;
use std::io::Write as _;

const MAX: usize = 1_048_576;
const USAGE: &str =
    "expected package inspect PROJECT [--provider PACKAGE] [--json] [--max-bytes 1..1048576]";

fn rows(value: &Value) -> &[Value] {
    value.as_array().expect("package inspection array")
}
fn text(value: &Value) -> &str {
    value.as_str().expect("package inspection text")
}

fn human(report: &Value) -> String {
    let mut out = format!(
        "{}  {}\n",
        text(&report["project"]),
        text(&report["lock_digest"])
    );
    for package in rows(&report["packages"]) {
        let kind = if package["direct"] == true {
            "direct"
        } else {
            "transitive"
        };
        writeln!(
            out,
            "{}@{}  {kind}",
            text(&package["name"]),
            text(&package["version"])
        )
        .unwrap();
        for key in ["targets", "capabilities"] {
            let names = rows(&package[key])
                .iter()
                .map(text)
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(
                out,
                "  {key}  {}",
                if names.is_empty() { "none" } else { &names }
            )
            .unwrap();
        }
        let interface = &package["interface"];
        if interface["status"] == "declared" {
            let effects: Vec<_> = rows(&interface["effects"]).iter().map(text).collect();
            let count = |key: &str| rows(&interface[key]).len();
            writeln!(
                out,
                "  exports {} public, effects {{{}}}; source readable",
                count("functions") + count("types") + count("protocols"),
                effects.join(", ")
            )
            .unwrap();
        }
        for dep in rows(&package["requires"]) {
            writeln!(
                out,
                "  requires {} {}",
                text(dep),
                text(&package["ranges"][text(dep)])
            )
            .unwrap();
        }
        for alias in rows(&package["aliases"]) {
            writeln!(
                out,
                "  {} imports {} as {}",
                text(&alias["module"]),
                text(&alias["id"]),
                text(&alias["alias"])
            )
            .unwrap();
        }
    }
    for entry in rows(&report["exports"]) {
        writeln!(
            out,
            "{}  {}",
            text(&entry["id"]),
            terminal_field(text(&entry["signature"]))
        )
        .unwrap();
        for key in ["effects", "requires", "ensures"] {
            for clause in rows(&entry[key]) {
                writeln!(out, "  {key} {}", terminal_field(text(clause))).unwrap();
            }
        }
    }
    for id in rows(&report["private"]) {
        writeln!(out, "private {}", text(id)).unwrap();
    }
    out
}

fn render(args: &[String]) -> Result<String, String> {
    let Some((project, mut rest)) = args
        .split_first()
        .filter(|(p, _)| !p.is_empty() && !p.starts_with('-'))
    else {
        return Err(USAGE.into());
    };
    let (mut provider, mut json, mut limit) = (None, false, None);
    while !rest.is_empty() {
        match rest {
            [flag, tail @ ..] if flag == "--json" && !json => {
                json = true;
                rest = tail;
            }
            [flag, p, tail @ ..]
                if flag == "--provider"
                    && provider.is_none()
                    && !p.is_empty()
                    && !p.starts_with('-') =>
            {
                provider = Some(p.as_str());
                rest = tail;
            }
            [flag, n, tail @ ..]
                if flag == "--max-bytes"
                    && limit.is_none()
                    && n.bytes().all(|b| b.is_ascii_digit()) =>
            {
                limit = Some(
                    n.parse::<usize>()
                        .ok()
                        .filter(|v| (1..=MAX).contains(v))
                        .ok_or(USAGE)?,
                );
                rest = tail;
            }
            _ => return Err(USAGE.into()),
        }
    }
    let path = super::super::project::resolve_positional(project.into());
    let report = semaprax::project::inspect_packages(&path, provider).map_err(|errors| {
        errors.first().map_or_else(
            || "cannot inspect project".into(),
            |e| format!("{} {}", e.code, e.message),
        )
    })?;
    let output = if json {
        format!("{report}\n")
    } else {
        human(&report)
    };
    if output.len() > limit.unwrap_or(65536) {
        return Err("report exceeds --max-bytes, select a larger budget or omit --provider".into());
    }
    Ok(output)
}

pub(crate) fn inspect(args: &[String]) -> Result<(), u8> {
    let out = render(args).map_err(|message| {
        eprintln!("SPX-J126: {}", terminal_field(&message));
        1u8
    })?;
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(out.as_bytes())
        .and_then(|()| stdout.flush())
        .map_err(|_| {
            eprintln!("cannot write package inspection");
            1u8
        })
}
