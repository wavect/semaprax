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
        facts
            .entry(template.to_owned())
            .or_default()
            .push(format!("{instance} uses {{ {effects} }}"));
    }
    facts
}
