use std::fmt::Write as _;

const INDEX_MAX_BYTES: usize = 256;
const INDEX_MAX_CODES: usize = 12;
const INDEX_FOOTER: &str =
    "Fix: semaprax help diagnostic <code>\nAll: semaprax help language mistakes-index\n";

/// The complete code inventory fits one exact topic; verbose attempts and
/// fixes remain in the pinned full card and in per-code help. Never silently
/// truncate a growing index to make the language-topic budget pass.
pub(super) fn language_summary(index: &str) -> String {
    let catalog: serde_json::Value =
        serde_json::from_str(index).expect("checked diagnostic-help index must parse");
    let entries = catalog["entries"].as_array().expect("diagnostic entries");
    let mut codes = entries
        .iter()
        .map(|entry| entry["code"].as_str().expect("diagnostic code"))
        .collect::<Vec<_>>();
    codes.sort_unstable();
    codes.dedup();
    let mut output = String::from(
        "## Habits from other languages: diagnostic index\n\nComplete code inventory:\n",
    );
    for code in codes {
        writeln!(output, "  {code}").expect("writing to a string cannot fail");
    }
    output.push_str("Exact attempts/fixes: semaprax help diagnostic <SPX-code>\nComplete table: semaprax help language all\n");
    assert!(
        output.len() <= 5_000,
        "diagnostic topic inventory exceeds its bound"
    );
    output
}

pub(super) fn response(query: &str, entries: &[serde_json::Value]) -> Result<String, String> {
    if query == "codes" {
        return Ok(shortlist(entries));
    }

    let entry = entries
        .iter()
        .find(|entry| entry["code"].as_str() == Some(query));
    let Some(entry) = entry else {
        return Err(format!("diagnostic help has no exact match for `{query}`"));
    };
    let mut output = format!("{query}\n");
    for (index, row) in entry["rows"]
        .as_array()
        .expect("generated diagnostic-help entry must contain rows")
        .iter()
        .enumerate()
    {
        if index > 0 {
            output.push('\n');
        }
        writeln!(
            output,
            "wrote: {}",
            row["wrote"]
                .as_str()
                .expect("generated diagnostic-help row must describe the attempt")
        )
        .expect("writing to a string cannot fail");
        writeln!(
            output,
            "fix: {}",
            row["fix"]
                .as_str()
                .expect("generated diagnostic-help row must describe the fix")
        )
        .expect("writing to a string cannot fail");
    }
    Ok(output)
}

/// The curated card, or for any other installed code what the compiler
/// sources say about it.
pub(super) fn answer(query: &str, entries: &[serde_json::Value]) -> Result<String, String> {
    response(query, entries).or_else(|missing| {
        semaprax::installed_diagnostics::installed_diagnostic_advice(query).ok_or(missing)
    })
}

fn shortlist(entries: &[serde_json::Value]) -> String {
    // Ordinary diagnostic advice precedes advice for the explicit fused
    // source profile. Within each group, prioritize indexed failed forms and
    // then exact code; this describes coverage, not measured frequency.
    let mut ranked: Vec<_> = entries.iter().collect();
    ranked.sort_by_key(|entry| {
        (
            entry["code"].as_str() == Some("SPX-F130"),
            std::cmp::Reverse(entry["rows"].as_array().unwrap().len()),
            entry["code"].as_str().unwrap(),
        )
    });
    let mut output = String::from("Common diagnostic codes:\n ");
    for entry in ranked.into_iter().take(INDEX_MAX_CODES) {
        let code = entry["code"]
            .as_str()
            .expect("generated diagnostic-help entry must have a code");
        if output.len() + 1 + code.len() + 1 + INDEX_FOOTER.len() <= INDEX_MAX_BYTES {
            output.push(' ');
            output.push_str(code);
        }
    }
    output.push('\n');
    output.push_str(INDEX_FOOTER);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_topic_keeps_every_pinned_code_without_expanding_the_full_table() {
        let index = super::super::DIAGNOSTIC_INDEX;
        let output = language_summary(index);
        let catalog: serde_json::Value = serde_json::from_str(index).unwrap();
        for entry in catalog["entries"].as_array().unwrap() {
            let code = entry["code"].as_str().unwrap();
            assert!(output.lines().any(|line| line.trim() == code), "{code}");
        }
        assert!(output.contains("Complete table: semaprax help language all"));
        assert!(!output.contains("| You wrote"));
        assert!(output.len() <= 5_000);
    }

    fn entry(code: &str, count: usize) -> serde_json::Value {
        serde_json::json!({
            "code": code,
            "rows": (0..count).map(|_| serde_json::json!({
                "wrote": "invalid form", "fix": "use the admitted form"
            })).collect::<Vec<_>>()
        })
    }

    #[test]
    fn catalogue_growth_preserves_bounded_navigation_and_exact_new_codes() {
        let mut entries: Vec<_> = (0..80)
            .map(|index| entry(&format!("SPX-X{index:03}"), 1))
            .collect();
        for code in ["SPX-T274", "SPX-T275", "SPX-T309", "SPX-T204", "SPX-T205"] {
            entries.push(entry(code, 1));
            assert_eq!(
                response(code, &entries).unwrap(),
                format!("{code}\nwrote: invalid form\nfix: use the admitted form\n")
            );
        }
        entries.push(entry("SPX-P106", 9));
        entries.push(entry("SPX-T203", 3));
        let output = response("codes", &entries).unwrap();
        assert!(output.starts_with("Common diagnostic codes:\n  SPX-P106 SPX-T203 "));
        assert!(output.ends_with(INDEX_FOOTER));
        assert!(!output.contains("SPX-X079"));
        assert_eq!(
            response("SPX-X079", &entries).unwrap(),
            "SPX-X079\nwrote: invalid form\nfix: use the admitted form\n"
        );
        assert!(output.len() <= INDEX_MAX_BYTES);
        assert!(semaprax::agent_economics::lexical_tokens(&output) <= 100);
        assert_eq!(output.lines().count(), 4);
        assert_eq!(
            output.lines().nth(1).unwrap().split_whitespace().count(),
            12
        );
        entries.reverse();
        assert_eq!(response("codes", &entries).unwrap(), output);
        assert_eq!(
            response("spx-t274", &entries).unwrap_err(),
            "diagnostic help has no exact match for `spx-t274`"
        );
        assert_eq!(
            response("SPX-T27", &entries).unwrap_err(),
            "diagnostic help has no exact match for `SPX-T27`"
        );
    }

    #[test]
    fn shortlist_preserves_whole_codes_and_navigation_at_the_byte_bound() {
        let code_bytes =
            INDEX_MAX_BYTES - "Common diagnostic codes:\n  ".len() - 1 - INDEX_FOOTER.len();
        let fitting_code = format!("SPX-{}", "X".repeat(code_bytes - 4));
        let fitting = response("codes", &[entry(&fitting_code, 1)]).unwrap();
        assert_eq!(fitting.len(), INDEX_MAX_BYTES);
        assert!(fitting.contains(&fitting_code));
        let overflow_code = format!("{fitting_code}X");
        let overflow = response("codes", &[entry(&overflow_code, 1)]).unwrap();
        assert!(!overflow.contains(&fitting_code));
        assert!(overflow.ends_with(INDEX_FOOTER));
        let long_code = format!("SPX-{}", "X".repeat(INDEX_MAX_BYTES));
        let entries = vec![entry(&long_code, 9), entry("SPX-T208", 1)];
        let output = response("codes", &entries).unwrap();
        assert_eq!(
            output,
            format!("Common diagnostic codes:\n  SPX-T208\n{INDEX_FOOTER}")
        );
        assert!(output.len() <= INDEX_MAX_BYTES);
        assert!(response(&long_code, &entries)
            .unwrap()
            .starts_with(&long_code));
    }

    #[test]
    fn ordinary_common_codes_survive_explicit_fused_profile_advice_growth() {
        let catalog: serde_json::Value =
            serde_json::from_str(super::super::DIAGNOSTIC_INDEX).unwrap();
        let mut entries = catalog["entries"].as_array().unwrap().clone();
        let original_fused = response("SPX-F130", &entries).unwrap();
        assert!(original_fused.contains("fused-construction-v1"));
        assert!(original_fused.contains("refusal has no ordinary fallback"));
        assert!(original_fused.len() <= 1_024);
        let expected = concat!(
            "Common diagnostic codes:\n",
            "  SPX-P106 SPX-H006 SPX-T203 SPX-T252 SPX-G170 SPX-P003 SPX-T205 SPX-T266 SPX-B103 SPX-B104 SPX-E101 SPX-E102\n",
            "Fix: semaprax help diagnostic <code>\n",
            "All: semaprax help language mistakes-index\n",
        );
        assert_eq!(response("codes", &entries).unwrap(), expected);
        let profile = entries
            .iter_mut()
            .find(|entry| entry["code"] == "SPX-F130")
            .unwrap();
        let row = profile["rows"][0].clone();
        profile["rows"] = serde_json::Value::Array(vec![row; 9]);
        assert_eq!(response("codes", &entries).unwrap(), expected);
        entries.reverse();
        assert_eq!(response("codes", &entries).unwrap(), expected);
        let complete = language_summary(super::super::DIAGNOSTIC_INDEX);
        assert!(complete.lines().any(|line| line.trim() == "SPX-F130"));
        let original_entries = catalog["entries"].as_array().unwrap();
        assert_eq!(
            response("SPX-F130", original_entries).unwrap(),
            original_fused
        );
    }
}
