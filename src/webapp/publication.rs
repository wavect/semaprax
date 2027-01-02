//! Separate the complete executable storage model from the client inventory.
//! All client projections consume the latter, including selected Rust clients.
use super::model::{Entity, Field, Model, Presentation};
use super::{api_contract, emit, translate::js_string};

pub(super) fn split(model: &mut Model, module: &str, digest: &str) {
    let Some(helpers) = model.public_helpers.take() else {
        return;
    };
    let (mut server, counts) = emit::schema(model, module, module);
    server.push_str(&format!(
        "export const sourceDigest = {};\n",
        js_string(digest)
    ));
    model.server_module = Some((server, counts));
    model.helpers = helpers;
    for entity in model.entities.iter_mut().filter(|e| e.projected()) {
        *entity = published(std::mem::take(entity));
    }
    model.enums = api_contract::exposed_enums(model, true)
        .into_iter()
        .map(|(name, cases)| (name.to_owned(), cases.to_vec()))
        .collect();
}

// Construct from an allowlist. New storage features stay private by default.
fn published(entity: Entity) -> Entity {
    let view = entity
        .routes
        .iter()
        .find(|r| r.access == "projected")
        .expect("projected entity has a bound view");
    let fields = view
        .view_fields
        .iter()
        .map(|name| Field {
            name: name.clone(),
            ty: Presentation::View
                .field_type(name)
                .expect("checked view field"),
            reference: None,
        })
        .collect();
    let actions = entity
        .action_inputs
        .iter()
        .map(|(name, inputs)| {
            let inputs = inputs
                .iter()
                .map(|input| emit::descriptor(&input.name, &input.ty, None))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{ name: {}, inputs: [{inputs}] }}", js_string(name))
        })
        .collect();
    Entity {
        name: entity.name,
        path: entity.path,
        fields,
        view: Some("(row) => row".into()),
        actions,
        action_inputs: entity.action_inputs,
        routes: entity.routes,
        summary: entity
            .summary
            .into_iter()
            .filter(|item| item.starts_with("view GET ") || item.starts_with("action POST "))
            .collect(),
        // Policy bodies and creation hints may name private fields. The
        // server has already authorized each row and checks actions again.
        can_read: Some("{ row: true, test: () => true }".into()),
        can_write: entity
            .can_write
            .map(|_| "{ row: true, test: () => false }".into()),
        ..Entity::default()
    }
}
