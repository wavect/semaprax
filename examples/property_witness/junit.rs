//! Bounded JUnit view over one freshly computed property witness.
use serde_json::Value;
use std::fmt::Write;

const MAX_XML: usize = 65536;

fn escape(value: &str) -> Result<String, String> {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            c if ('\u{20}'..='\u{d7ff}').contains(&c)
                || ('\u{e000}'..='\u{fffd}').contains(&c)
                || ('\u{10000}'..='\u{10ffff}').contains(&c) =>
            {
                out.push(c)
            }
            _ => return Err("witness contains a character forbidden by XML 1.0".into()),
        }
        if out.len() > MAX_XML {
            return Err("JUnit output exceeds byte limit".into());
        }
    }
    Ok(out)
}

pub(super) fn render(report: &Value) -> Result<Vec<u8>, String> {
    let string = |key: &str| {
        report[key]
            .as_str()
            .ok_or_else(|| format!("invalid witness {key}"))
    };
    let schema = string("schema")?;
    if !matches!(schema, "semaprax.property-witness.v1" | super::TARGETED)
        || string("authority")? != "none"
    {
        return Err("invalid witness schema or authority".into());
    }
    let id = string("stable_id")?;
    let source = string("source_sha256")?;
    let revision = string("revision")?;
    let seed = string("seed")?;
    let cases = report["max_cases"]
        .as_u64()
        .ok_or("invalid witness case limit")?
        .to_string();
    let probes = report["max_probes"]
        .as_u64()
        .ok_or("invalid witness probe limit")?
        .to_string();
    let steps = report["steps"]
        .as_u64()
        .ok_or("invalid witness step count")?
        .to_string();
    let observation = report
        .get("observation")
        .filter(|v| v.is_object())
        .ok_or("invalid observation")?;
    let status = super::report_status(report);
    let (label, failures, errors, skipped, element) = match status {
        0 => ("sampled", 0, 0, 0, "system-out"),
        3 => ("counterexample", 1, 0, 0, "failure"),
        4 => ("inconclusive", 0, 1, 0, "error"),
        _ => return Err("invalid strict status".into()),
    };
    let mut out = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites><testsuite name=\"SEMAPRAX sampled property\" tests=\"1\" failures=\"{failures}\" errors=\"{errors}\" skipped=\"{skipped}\"><properties>");
    for (name, value) in [
        ("schema", schema),
        ("authority", "none"),
        ("source_sha256", source),
        ("revision", revision),
        ("stable_id", id),
        ("seed", seed),
        ("max_cases", cases.as_str()),
        ("max_probes", probes.as_str()),
        ("steps", steps.as_str()),
        ("outcome", label),
    ] {
        write!(
            out,
            "<property name=\"{name}\" value=\"{}\"/>",
            escape(value)?
        )
        .map_err(|_| "xml format")?;
    }
    if schema == super::TARGETED {
        for name in super::FIELDS {
            let field = report.get(name).ok_or("missing targeted property")?;
            let value = match field {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            write!(
                out,
                "<property name=\"{name}\" value=\"{}\"/>",
                escape(&value)?
            )
            .map_err(|_| "xml format")?;
        }
    }
    let message = if status == 0 {
        String::new()
    } else {
        format!(" message=\"{label}\"")
    };
    writeln!(out, "</properties><testcase classname=\"semaprax.property.sampled\" name=\"{}\"><{element}{message}>{}</{element}></testcase></testsuite></testsuites>", escape(id)?, escape(&observation.to_string())?).map_err(|_| "xml format")?;
    if out.len() > MAX_XML {
        return Err("JUnit output exceeds byte limit".into());
    }
    Ok(out.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn sample(observation: Value) -> Value {
        json!({"schema":"semaprax.property-witness.v1","authority":"none","stable_id":"test<&\"", "source_sha256":"sha256:a", "revision":"sha256:b", "seed":"42", "max_cases":16,"max_probes":256,"steps":3,"observation":observation})
    }
    #[test]
    fn junit_maps_sample_failure_and_inconclusive() {
        let pass = render(&sample(
            json!({"outcome":"no_counterexample_observed","passed":1,"runtime":0,"ensures":1}),
        ))
        .unwrap();
        let text = std::str::from_utf8(&pass).unwrap();
        assert!(text.contains("skipped=\"0\""));
        assert!(text.contains("test&lt;&amp;&quot;"));
        assert!(text.contains("<system-out>"));
        let failure = render(&sample(
            json!({"outcome":"counterexample","reduced":{"result":"1"}}),
        ))
        .unwrap();
        assert!(std::str::from_utf8(&failure)
            .unwrap()
            .contains("<failure message=\"counterexample\">"));
        let deferred = render(&sample(json!({"outcome":"deferred","reason":"budget"}))).unwrap();
        assert!(std::str::from_utf8(&deferred)
            .unwrap()
            .contains("<error message=\"inconclusive\">"));
    }
    #[test]
    fn junit_rejects_forbidden_control_and_limits() {
        assert!(escape("x\u{0}y").is_err());
        assert_eq!(escape("a\n\t&").unwrap(), "a&#10;&#9;&amp;");
        let huge = sample(json!({"outcome":"deferred","reason":"x".repeat(MAX_XML)}));
        assert!(render(&huge).is_err());
    }
}
