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
"#;

const SESSION_ACTIONS: &str = r#"macro_rules! __spx_routed_action {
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

// A separate type without an Outgoing value. Session bindings, CSRF tokens
// and snapshot guards only attach to Outgoing, Request and Guarded.
const VERIFIED: &str = r#"/// A request for a caller that an operator-configured verifier accepts.
/// It carries no session, cookie or CSRF token. Send it without browser
/// credentials. The caller's transport alone adds its credential.
pub struct Verified<T> {
    request: Request<T>,
    row: Option<String>,
}
impl<T> Verified<T> {
    fn new(request: Request<T>) -> Self {
        Self { request, row: None }
    }
    pub fn source_header(&self) -> (&'static str, &'static str) {
        self.request.source_header()
    }
    /// Send this header when present. Only a guarded action has one.
    pub fn row_header(&self) -> Option<(&'static str, &str)> {
        self.row.as_deref().map(|digest| ("X-Semaprax-If-Row", digest))
    }
    pub fn method(&self) -> &'static str {
        self.request.method()
    }
    pub fn path(&self) -> &str {
        self.request.path()
    }
    pub fn body(&self) -> Option<&[u8]> {
        self.request.body()
    }
    pub fn expected_status(&self) -> u16 {
        self.request.expected_status()
    }
    pub fn decode(&self, status: u16, body: &[u8]) -> Result<T> {
        self.request.decode(status, body)
    }
}
"#;

const VERIFIED_VIEWS: &str = r#"pub(super) fn verified_view<V: de::DeserializeOwned>(before: &str, id: i64, after: &str) -> Result<Verified<V>> {
    view(before, id, after).map(Verified::new)
}
"#;

const VERIFIED_ACTIONS: &str = r#"pub(super) fn verified_action<R: EntityRow>(
    before: &str,
    id: i64,
    after: &str,
    input: &impl Serialize,
) -> Result<Verified<R>> {
    routed_action(before, id, after, input).map(Verified::new)
}
impl<T> Verified<T> {
    pub(super) fn guard(mut self, digest: &str) -> Result<Self> {
        if digest.len() != 64 || !digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(InvalidResponse);
        }
        self.row = Some(digest.to_owned());
        Ok(self)
    }
}
"#;

/// Added to `client`. Only the kinds of route in use are emitted.
pub(super) fn support(out: &mut String, model: &Model, read_only: bool) {
    let uses = |action: bool, external: bool| {
        !(action && read_only)
            && model
                .entities
                .iter()
                .flat_map(|e| &e.routes)
                .any(|route| route.action.is_some() == action && route.verified() == external)
    };
    let (session_views, verified_views) = (uses(false, false), uses(false, true));
    let (session_actions, verified_actions) = (uses(true, false), uses(true, true));
    let views = session_views || verified_views;
    let actions = session_actions || verified_actions;
    for (used, text) in [
        (views || actions, PATH),
        (views, VIEWS),
        (actions, ACTIONS),
        (session_actions, SESSION_ACTIONS),
        (verified_views || verified_actions, VERIFIED),
        (verified_views, VERIFIED_VIEWS),
        (verified_actions, VERIFIED_ACTIONS),
    ] {
        if used {
            out.push_str(text);
        }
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
    let (request, build) = if route.verified() {
        ("Verified", "verified_view")
    } else {
        ("Request", "view")
    };
    writeln!(
        out,
        "pub fn view(id: i64) -> Result<client::{request}<View>, client::Error> {{\n    client::{build}::<View>({before:?}, id, {after:?})\n}}"
    )
    .unwrap();
}

/// The request builders inside one action module. A snapshot comes from a
/// session read, so a verified action takes the digest of a verified read.
pub(super) fn requests(out: &mut String, route: &Route) {
    let (before, after) = split(route);
    if route.verified() {
        writeln!(
            out,
            "pub fn request(id: i64, input: &Input) -> Result<client::Verified<Row>, client::Error> {{\n    client::verified_action({before:?}, id, {after:?}, input)\n}}\n/// `row` is the X-Semaprax-Row response header of the verified GET for the same ID.\npub fn guarded(id: i64, row: &str, input: &Input) -> Result<client::Verified<Row>, client::Error> {{\n    request(id, input)?.guard(row)\n}}"
        )
        .unwrap();
        return;
    }
    writeln!(out, "client::__spx_routed_action!({before:?}, {after:?});").unwrap();
}
