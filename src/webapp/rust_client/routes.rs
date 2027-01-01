//! Declared HTTP paths for views and actions. Applications without routes
//! emit none of this text.
use super::{ident, Entity, Model};
use crate::webapp::model::Route;
use std::fmt::Write as _;

/// Whether the application declares paths. Its actions then have no
/// automatic URL, so the client must not contain one either.
pub(super) fn declared(model: &Model) -> bool {
    model.entities.iter().any(|e| !e.routes.is_empty())
}

pub(super) fn view(entity: &Entity) -> Option<&Route> {
    entity.routes.iter().find(|route| route.action.is_none())
}

pub(super) fn action<'a>(entity: &'a Entity, verb: &str) -> Option<&'a Route> {
    entity
        .routes
        .iter()
        .find(|route| route.action.as_deref() == Some(verb))
}

/// The checked view record admits text and one flag.
pub(super) fn is_flag(field: &str) -> bool {
    field == "highlight"
}

const PATH: &str = r#"fn route_path(before: &str, id: i64, after: &str) -> Result<String> {
    if id <= 0 {
        return Err(Error::InvalidId);
    }
    Ok(format!("{before}{id}{after}"))
}
"#;

const VIEWS: &str = r#"pub(super) fn view<V: de::DeserializeOwned>(before: &str, id: i64, after: &str) -> Result<Request<V>> {
    Ok(Request::read(route_path(before, id, after)?, |_, bytes| {
        let Object(value) = decode_json::<Object<V>>(bytes)?;
        Ok(value)
    }))
}
"#;

const ACTIONS: &str = r#"pub(super) fn routed_action<R: EntityRow>(
    before: &str,
    id: i64,
    after: &str,
    input: &impl Serialize,
) -> Result<Request<R>> {
    let mut request = Request::read(route_path(before, id, after)?, row);
    request.method = "POST";
    request.id = Some(id);
    request.body = Some(encode(input)?);
    Ok(request)
}
macro_rules! __spx_routed_action {
    ($before:literal, $after:literal) => {
        pub fn request(id: i64, input: &Input) -> Result<client::Request<Row>, client::Error> {
            client::routed_action($before, id, $after, input)
        }
        pub fn guarded(snapshot: &client::Snapshot<Row>, input: &Input) -> Result<client::Guarded<Row>, client::Error> {
            Ok(snapshot.guard(request(snapshot.row().id, input)?))
        }
    }
}
pub(super) use __spx_routed_action;
"#;

/// Added to `client`. Only the kinds of route in use are emitted.
pub(super) fn support(out: &mut String, model: &Model, read_only: bool) {
    let views = model.entities.iter().any(|e| view(e).is_some());
    let actions = !read_only
        && model
            .entities
            .iter()
            .flat_map(|e| &e.routes)
            .any(|route| route.action.is_some());
    if views || actions {
        out.push_str(PATH);
    }
    if views {
        out.push_str(VIEWS);
    }
    if actions {
        out.push_str(ACTIONS);
    }
}

/// The checked template has exactly one `{id}` segment.
fn split(route: &Route) -> (&str, &str) {
    route
        .path
        .split_once("{id}")
        .expect("a checked route path contains {id}")
}

/// A doc line. The method, path and access are all from checked alphabets.
pub(super) fn describe(out: &mut String, route: &Route) {
    writeln!(
        out,
        "/// `{} {}`, {} access.",
        route.method, route.path, route.access
    )
    .unwrap();
}

/// The typed result and request of an entity's routed view.
pub(super) fn views(out: &mut String, entity: &Entity) {
    let Some(route) = view(entity) else {
        return;
    };
    out.push_str(
        "#[derive(Clone, Debug, PartialEq, ::serde::Deserialize)]\n#[serde(deny_unknown_fields)]\npub struct View {\n",
    );
    for field in &route.view_fields {
        let ty = if is_flag(field) {
            "bool"
        } else {
            "::std::string::String"
        };
        writeln!(out, "    pub {}: {ty},", ident(field)).unwrap();
    }
    out.push_str("}\n");
    describe(out, route);
    let (before, after) = split(route);
    writeln!(
        out,
        "pub fn view(id: i64) -> Result<client::Request<View>, client::Error> {{\n    client::view::<View>({before:?}, id, {after:?})\n}}"
    )
    .unwrap();
}

/// The request builders inside one action module.
pub(super) fn requests(out: &mut String, route: &Route) {
    let (before, after) = split(route);
    writeln!(out, "client::__spx_routed_action!({before:?}, {after:?});").unwrap();
}
