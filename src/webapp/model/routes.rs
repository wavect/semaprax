//! Application-defined HTTP paths over existing views and actions. A route
//! only names a checked handler. It adds no body, binding or authority.
use super::{shape_type, views, Entity, Function, Kind, Presentation, Program, Route, Translator};
use crate::ast::{ExprKind, Span};
use crate::diagnostic::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};

const RECORD: &str = "WebRoute";
const PREFIX: &str = "route_";
const VERIFIED: &str = "verified:";
const FIELDS: [&str; 4] = ["handler", "method", "path", "access"];

const HELP: &str = "use `record WebRoute { handler: string, method: string, path: string, access: string }` and a pure zero-argument route_<name> function with its own @id, returning a direct WebRoute literal of string constants: handler is the explicit @id of an <entity>_view (GET) or <entity>_action_<verb> (POST), path is like /catalog/{id}, access is public or projected (GET only), signed-in, or verified:<name> for a verifier the operator configures; once any route is declared, every action needs exactly one";

/// One checked `route_<name>` literal, before its handler is resolved.
pub(super) struct Declaration<'p> {
    function: &'p Function,
    handler: &'p str,
    method: &'p str,
    path: &'p str,
    access: &'p str,
}

fn refuse(name: &str, span: Span, reason: &str) -> Diagnostic {
    Diagnostic::error(
        "SPX-WA109",
        format!("invalid web route `{name}`: {reason}"),
        span,
    )
    .with_help(HELP)
}

/// Take `WebRoute` out of the stored entities and read every declaration.
/// A record of that name stays an ordinary entity unless a `route_<name>`
/// function returns it.
pub(super) fn separate<'p>(
    program: &'p Program,
    entities: &mut Vec<Entity>,
    enums: &BTreeMap<String, Vec<String>>,
) -> Result<Vec<Declaration<'p>>, Vec<Diagnostic>> {
    let Some(position) = entities.iter().position(|e| e.name == RECORD) else {
        return Ok(Vec::new());
    };
    let (routes, others): (Vec<&Function>, Vec<&Function>) = program
        .functions
        .iter()
        .filter(|f| shape_type(&f.return_type, RECORD))
        .partition(|f| f.name.starts_with(PREFIX));
    let Some(first) = routes.first() else {
        return Ok(Vec::new());
    };
    let record = &entities[position];
    let declared: BTreeSet<&str> = record.fields.iter().map(|f| f.name.as_str()).collect();
    if record.fields.len() != FIELDS.len()
        || declared != BTreeSet::from(FIELDS)
        || record.fields.iter().any(|f| f.ty != super::Ty::Str)
        || program
            .types
            .iter()
            .any(|d| d.name == RECORD && !d.invariants().is_empty())
    {
        return Err(vec![refuse(
            &first.name,
            first.name_span,
            "WebRoute must have exactly the string fields handler, method, path and access, without invariants",
        )]);
    }
    if views::isolated(program, entities, enums, record).is_err() {
        return Err(vec![refuse(
            &first.name,
            first.name_span,
            "another declaration uses the WebRoute record as an entity",
        )]);
    }
    let mut errors: Vec<Diagnostic> = others
        .iter()
        .map(|f| {
            refuse(
                &f.name,
                f.name_span,
                "only a route_<name> function may return WebRoute",
            )
        })
        .collect();
    let mut declarations = Vec::new();
    for function in routes {
        match declaration(function) {
            Ok(route) => declarations.push(route),
            Err(mut more) => errors.append(&mut more),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    entities.remove(position);
    Ok(declarations)
}

fn declaration(function: &Function) -> Result<Declaration<'_>, Vec<Diagnostic>> {
    let invalid = |reason: &str| vec![refuse(&function.name, function.name_span, reason)];
    if !super::actions::verb_name(&function.name[PREFIX.len()..]) {
        return Err(invalid("the name after route_ must be snake_case"));
    }
    if !function.explicit_id {
        return Err(invalid("the route needs its own explicit @id"));
    }
    if !function.params.is_empty()
        || !function.type_parameters.is_empty()
        || !function.effects.is_empty()
        || !function.requires.is_empty()
        || !function.ensures.is_empty()
        || function.yields.is_some()
        || function.follows.is_some()
    {
        return Err(invalid(
            "expected a pure function without parameters, contracts or protocols",
        ));
    }
    let fields = Translator::constructor(function, "web route")?;
    let constant = |name: &str| {
        let mut values = fields.iter().filter(|field| field.name == name);
        match (values.next().map(|field| &field.value.kind), values.next()) {
            (Some(ExprKind::String(text)), None) => Ok(text.as_str()),
            _ => Err(invalid(&format!("`{name}` must be one string constant"))),
        }
    };
    let route = Declaration {
        function,
        handler: constant("handler")?,
        method: constant("method")?,
        path: constant("path")?,
        access: constant("access")?,
    };
    if !matches!(route.method, "GET" | "POST") {
        return Err(invalid("method must be GET or POST"));
    }
    match (route.access, route.method) {
        ("signed-in", _) | ("public" | "projected", "GET") => {}
        ("public" | "projected", _) => {
            return Err(invalid("a POST route must be signed-in or verified:<name>"))
        }
        (access, _) => match access.strip_prefix(VERIFIED) {
            Some(name) if verifier_name(name) => {}
            Some(_) => {
                return Err(invalid(
                    "a verifier name must start with a lowercase letter and use at most 32 lowercase letters, digits or underscores",
                ))
            }
            None => {
                return Err(invalid(
                    "access must be public, projected, signed-in or verified:<name>",
                ))
            }
        },
    }
    path(route.path).map_err(invalid)?;
    Ok(route)
}

/// The name only selects a verifier that the operator configures. It is not
/// an issuer, a credential or a grant.
fn verifier_name(name: &str) -> bool {
    name.len() <= 32
        && name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Literal segments start with a letter and row IDs with a digit, so two
/// different templates can never match the same request path.
fn path(path: &str) -> Result<(), &'static str> {
    const SHAPE: &str = "path must have at least two segments, start with a literal segment and use only {id} or lowercase letters, digits and hyphens";
    let segments: Vec<&str> = path.strip_prefix('/').ok_or(SHAPE)?.split('/').collect();
    let literal = |segment: &str| {
        segment
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_lowercase)
            && segment
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if segments.len() < 2
        || !literal(segments[0])
        || !segments.iter().all(|&s| s == "{id}" || literal(s))
    {
        return Err(SHAPE);
    }
    if matches!(segments[0], "api" | "assets") {
        return Err("paths under /api and /assets belong to the server");
    }
    if segments.iter().filter(|s| **s == "{id}").count() != 1 {
        return Err("path must contain {id} exactly once");
    }
    Ok(())
}

/// Whether this function is a route declaration rather than an entity
/// function, even if an entity named `Route` would own its prefix.
pub(super) fn declares(routes: &[Declaration], function: &Function) -> bool {
    routes.iter().any(|r| std::ptr::eq(r.function, function))
}

/// Select the correct helper closure before translating any entity functions.
/// Binding below still validates the identities, methods and handler types.
pub(super) fn projects(routes: &[Declaration], function: &Function) -> bool {
    routes
        .iter()
        .any(|r| r.access == "projected" && r.handler == function.stable_id.as_str())
}

fn check_publication(entity: &Entity, entities: &[Entity]) -> Result<(), &'static str> {
    if entity.can_read.is_none() || (!entity.actions.is_empty() && entity.can_write.is_none()) {
        return Err(
            "a projected view requires a read policy and its actions require a write policy",
        );
    }
    if entity.has_uploads()
        || entity.live.is_some()
        || entity.dashboard.is_some()
        || !entity.form.is_empty()
        || !entity.table.is_empty()
        || !entity.defaults.is_empty()
        || !entity.controls.is_empty()
        || !entity.hints.is_empty()
        || !entity.rule_messages.is_empty()
        || !entity.computed.is_empty()
        || !entity.rollups.is_empty()
    {
        return Err("a projected entity supports a single view without forms, tables, computed fields, summaries, uploads or live updates");
    }
    if entity.fields.iter().any(|f| f.reference.is_some())
        || entities.iter().any(|e| {
            !e.constraints.is_empty()
                || e.fields
                    .iter()
                    .any(|f| f.reference.as_ref() == Some(&entity.path))
        })
    {
        return Err("remove references to or from the projected entity and pairwise constraints in this application");
    }
    Ok(())
}

/// The custom path of an action, for the plain-text listing. A verified
/// action also names its access, since the listing's default is sign-in.
pub(super) fn action_path(routes: &[Declaration], function: &Function) -> Option<String> {
    routes
        .iter()
        .find(|r| {
            r.method == "POST" && function.explicit_id && r.handler == function.stable_id.as_str()
        })
        .map(|r| {
            let path = r.path.replace("{id}", "<id>");
            if r.access.starts_with(VERIFIED) {
                format!("{path} {}", r.access)
            } else {
                path
            }
        })
}

/// Resolve every handler, then attach the routes in declaration order.
/// `reads_account[i]` says whether entity `i`'s effective read policy,
/// including an inherited default, takes the signed-in account.
pub(super) fn bind(
    routes: &[Declaration],
    classified: &[(&Function, usize, String, Kind)],
    entities: &mut [Entity],
    account: Option<usize>,
    reads_account: &[bool],
) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    if routes.is_empty() {
        return errors;
    }
    let mut paths = BTreeMap::new();
    let mut routed = BTreeSet::new();
    for route in routes {
        let name = route.function.name.as_str();
        let mut invalid =
            |reason: &str| errors.push(refuse(name, route.function.name_span, reason));
        if let Some(previous) = paths.insert((route.method, route.path), name) {
            invalid(&format!("`{previous}` has the same method and path"));
            continue;
        }
        let mut handlers = classified
            .iter()
            .filter(|(f, ..)| f.explicit_id && f.stable_id == route.handler);
        let (Some((handler, index, _, kind)), None) = (handlers.next(), handlers.next()) else {
            invalid("handler must be the explicit @id of one entity view or action");
            continue;
        };
        let action = match (kind, route.method) {
            (Kind::Presentation(Presentation::View), "GET") => None,
            (Kind::Action { verb, .. }, "POST") => Some(verb.clone()),
            (Kind::Presentation(Presentation::View), _) => {
                invalid("a view handler needs method GET");
                continue;
            }
            (Kind::Action { .. }, _) => {
                invalid("an action handler needs method POST");
                continue;
            }
            _ => {
                invalid("handler must be the explicit @id of one entity view or action");
                continue;
            }
        };
        if account == Some(*index) {
            invalid("account entities cannot have custom routes");
            continue;
        }
        if route.access != "public" && account.is_none() {
            invalid("signed-in, projected and verified access need an `<entity>_account` function");
            continue;
        }
        if route.access.starts_with(VERIFIED)
            && classified
                .iter()
                .any(|(f, owner, ..)| owner == index && projects(routes, f))
        {
            invalid("a projected entity does not support verified access");
            continue;
        }
        if route.access == "public" && reads_account[*index] {
            invalid("public access needs a read policy that does not take `me` or `my_<field>`");
            continue;
        }
        if route.access == "projected" {
            if let Err(reason) = check_publication(&entities[*index], entities) {
                invalid(reason);
                continue;
            }
        }
        if !routed.insert(handler.name.as_str()) {
            invalid("another route already serves this handler");
            continue;
        }
        let entity = &mut entities[*index];
        if action.is_none() {
            entity.summary.push(format!(
                "view GET {} {}",
                route.path.replace("{id}", "<id>"),
                route.access
            ));
        }
        let view_fields = if action.is_none() {
            match Translator::constructor(handler, "view") {
                Ok(fields) => fields.iter().map(|field| field.name.clone()).collect(),
                Err(more) => {
                    errors.extend(more);
                    continue;
                }
            }
        } else {
            Vec::new()
        };
        entity.routes.push(Route {
            view_fields,
            id: route.function.stable_id.clone(),
            handler: route.handler.to_owned(),
            method: route.method.to_owned(),
            path: route.path.to_owned(),
            access: route.access.to_owned(),
            action,
        });
    }
    // Report a missing route only when the declared ones are sound, so one
    // misspelled handler does not also produce a misleading second error.
    if errors.is_empty() {
        for (function, _, _, kind) in classified {
            if matches!(kind, Kind::Action { .. }) && !routed.contains(function.name.as_str()) {
                errors.push(refuse(
                    &function.name,
                    function.name_span,
                    "this action has no route, and declaring routes removes the automatic action URLs",
                ));
            }
        }
    }
    errors
}
