//! Shared declaration facts for JSON and Markdown.
use std::collections::BTreeMap;

pub(super) fn by_template(program: &crate::ast::Program) -> BTreeMap<String, Vec<String>> {
    let mut facts = BTreeMap::<String, Vec<String>>::new();
    for row in crate::parser::protocol_bounds::effect_instances(program) {
        let template = row["template_id"].as_str().expect("template identity");
        let instance = row["instance_id"].as_str().expect("instance identity");
        let effects = row["effects"]
            .as_array()
            .expect("effect set")
            .iter()
            .filter_map(|effect| effect.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let entries = facts.entry(template.to_owned()).or_default();
        entries.push(format!("{instance} uses {{ {effects} }}"));
        for link in row["forwards"].as_array().into_iter().flatten() {
            let callee = link["instance_id"].as_str().expect("forwarded instance");
            entries.push(format!("{instance} forwards its callback to {callee}"));
        }
        if let Some(choices) = row.get("choices") {
            for choice in choices.as_array().expect("effect choices") {
                let field = |name: &str| choice[name].as_str().expect("choice identity");
                let effects = choice["effects"]
                    .as_array()
                    .expect("choice effect set")
                    .iter()
                    .map(|effect| effect.as_str().expect("choice effect"))
                    .collect::<Vec<_>>();
                entries.push(format!(
                    "{} binding {} chooses {} or {} with effect union {{ {} }}",
                    field("caller_id"),
                    field("binding"),
                    field("then_callback_id"),
                    field("else_callback_id"),
                    effects.join(", ")
                ));
            }
        }
    }
    facts
}
