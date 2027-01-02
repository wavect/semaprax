//! Summarize the checked Rust surface without rendering or parsing Rust source.
use super::{
    account, has_reference_filter, ident, routes, rust_type, stored_filters, Entity, Field, Model,
    Ty,
};
use crate::webapp::api_contract::exposed_enums;
use std::fmt::Write as _;

const READS: &str = " + Computed entries wrapped in client::Computed<T>.
Column variants = Row field names. Filters implement Default.
client::Request<T> builders (? propagates client::Error) and decoded T
  list(), filtered(&Filters) -> Vec<Row>   get(id:i64)? -> Row
  labels() -> Vec<client::Label>   csv(&Filters) -> String
  page(limit:u8, after:Option<i64>, &Filters)? -> client::Page<Row>
  window(page:u32, &Filters, Option<client::Sort<Column>>)? -> client::Window<Row>
  client::Sort::{Asc, Desc}   request.send_with(send) or request.send_with_async(send).await
";

const WRITES: &str = "\
Read-write modules only
  create(&Fields)?, replace(id, &Fields)? -> Row   delete(id)? -> ()
  prepare_create().send_with(send) or .send_with_async(send).await -> (client::CsrfToken, client::CreateTicket<Row>). Return (Response, Vec<String>) with every ticket header.
  Send CREATE_FOR on GET /api/session/csrf. Use create_ticket(&str)? then ticket.create(&Fields)? -> client::Guarded<Row>
  ticket.status() -> client::Guarded<bool> reads whether this ticket committed so far. Forward the same cookies and session pin.
  snapshot(id, status, body, row_header)? or snapshot_with(id, send)? or snapshot_with_async(id, send).await?
  client::Snapshot<Row> has row(), fields(), replace(&Fields)? and delete()? for guarded writes.
";

const PROJECTED: &str = "\
Projected modules
  Rows carry only the Published fields. No Fields, create, replace, delete or tickets.
";

// A line continuation here would strip the indentation.
const PROJECTED_ACTIONS: &str = "  With actions: snapshot(id, status, body, row_header)? or snapshot_with(id, send)? or snapshot_with_async(id, send).await?
  The resulting client::Snapshot<Row> has row() and guards listed actions only.
";

const VERIFIED: &str = "\
Paths listed with (verified:<name>)
  Builders return client::Verified<T>. Supply one Authorization: Bearer credential for that operator-configured verifier in your transport. Send no cookie, session pin or CSRF token.
  Forward source_header() and row_header() if present with method(), path() and body(). Then decode(status, body)? -> T.
";

const VERIFIED_ACTIONS: &str = "  actions::<verb>::request(id, &Input)? or guarded(id, row:&str, &Input)? -> client::Verified<Row>. row is X-Semaprax-Row from the verified GET for the same ID.
";

fn fields(out: &mut String, group: &str, members: &[Field]) {
    write!(out, "  {group} {{").unwrap();
    for (i, field) in members.iter().enumerate() {
        if i != 0 {
            out.push_str(", ");
        }
        write!(out, "{}:{}", ident(&field.name), rust_type(&field.ty, "")).unwrap();
    }
    out.push_str("}\n");
}

fn uploads(out: &mut String, entity: &Entity, read_only: bool) {
    let names: Vec<_> = entity
        .fields
        .iter()
        .filter(|f| matches!(f.ty, Ty::Upload(_)))
        .map(|f| f.name.as_str())
        .collect();
    for name in &names {
        writeln!(out, "  download_{name}(id:i64)? -> Vec<u8>").unwrap();
    }
    if read_only {
        return;
    }
    let files: Vec<_> = names
        .iter()
        .map(|name| format!("{}:Option<client::File>", ident(name)))
        .collect();
    writeln!(out, "  Files {{{}}} holds the uploads listed above. The writable Fields struct omits them.\n  ticket.create(&Fields, &Files)? and snapshot.replace(&Fields, &Files)? -> client::UploadRequest<Row>. Send its content_type(). No unguarded create or replace.", files.join(", ")).unwrap();
}

pub(in crate::webapp) fn reference(model: &Model, module: &str, digest: &str) -> String {
    render(model, module, digest, false, false)
}

pub(in crate::webapp) fn reader_reference(model: &Model, module: &str, digest: &str) -> String {
    render(model, module, digest, true, false)
}

pub(in crate::webapp) fn session_reference(
    model: &Model,
    module: &str,
    digest: &str,
    reads_only: bool,
) -> String {
    render(model, module, digest, reads_only, true)
}

fn render(model: &Model, module: &str, digest: &str, reads_only: bool, sessions: bool) -> String {
    let extra = if sessions { " --sessions" } else { "" };
    let flag = if reads_only { " --read-only" } else { "" };
    let projected = model.entities.iter().any(Entity::projected);
    let stored = match (reads_only, projected) {
        (true, false) => "Stored",
        (true, true) => "Stored (or Published)",
        (false, false) => "Fields (or Stored)",
        (false, true) => "Fields (or Stored or Published)",
    };
    let mut out = format!("Rust API {module} {digest}\nReference only. Generate code with --rust-client{flag}{extra}. The server checks access.\nRow = id:i64 + {stored}{READS}");
    if sessions {
        out.push_str("  client::sessions::discover_with(send) or discover_with_async(send).await -> Discovery   GET /api/session. Return (Response, Vec<(String,String)>) with every pin and deadline header. Discovery::account() -> &Account {id:i64, login:String}. Discovery::for_account(id, login)? -> Binding. Check both against the expected account.\n");
        out.push_str("  client::sessions::review(pin:&str)? -> client::sessions::Summary {active:u64, issued_at:u64, expires_at:u64} (Unix ms)\n");
        out.push_str("  client::sessions::Binding::from_headers(status, headers)? reads X-Semaprax-Session and X-Semaprax-Session-Remaining-Ms from signed-in GET /api/session. Binding::pin() -> &str. remaining_at_check() -> std::time::Duration.\n");
        out.push_str("  Binding::bind(out, elapsed)? binds an outgoing request only while elapsed is less than the checked remaining duration. Expired bindings and conflicting pins give Error::InvalidSession.\n");
        if !reads_only {
            out.push_str("  client::sessions::sign_in(login:&str, password:&str)? -> Account   POST /api/session. Supply CSRF and keep the resulting cookie. Discover the signed-in session before use. Do not retry.\n");
            out.push_str("  client::sessions::end_current(pin:&str)? -> ()   DELETE /api/session ends this session only. The exact committed 503 gives Error::CurrentSessionEnded. Restart to repair mirrors. Do not retry.\n");
            out.push_str("  client::sessions::end_all(pin:&str)? -> ()   Error::SessionsEnded means committed with mirror failure\n");
            out.push_str("  client::sessions::end_others(pin:&str)? -> ()   DELETE /api/session/others keeps this session; Error::OtherSessionsEnded means committed with mirror failure\n");
            out.push_str("  client::sessions::change_password(pin:&str, current_password:&str, new_password:&str)? -> ()   Requires --self-service-password on the server. Success ends all account sessions.\n");
            out.push_str("  Only the exact committed 503 response to POST /api/session/password gives Error::PasswordChanged. Restart to repair mirrors. Do not retry.\n");
        }
        out.push_str("  Use X-Semaprax-Session from GET /api/session. Forward outgoing.with_session(pin)?.headers() once. Conflicting pins give Error::InvalidSession. Transport supplies cookies and CSRF.\n");
    }
    if model.entities.iter().any(has_reference_filter) {
        out.push_str("  client::ReferenceId::new(id:i64)? for positive reference filters\n");
    }
    if model.entities.iter().any(|e| !e.incoming.is_empty()) {
        out.push_str("  links(id:i64, limit:u8)? -> Vec<client::LinkGroup> for listed groups\n");
    }
    if model.entities.iter().any(|e| !e.window_labels.is_empty()) {
        out.push_str("  labeled_window(page:u32, &Filters, Option<client::Sort<Column>>)? -> client::LabeledWindow<Row>\n  .window and .label(row_index:usize, Column) -> Option<&str> for listed columns\n");
    }
    if !reads_only {
        out.push_str("  client::csrf() -> client::CsrfToken   GET /api/session/csrf. Keep the seed cookie and send token.header() on mutations.\n");
    }
    if !reads_only
        && model
            .entities
            .iter()
            .any(|e| !account(model, e) && !e.projected())
    {
        out.push_str(WRITES);
    }
    if projected {
        out.push_str(PROJECTED);
        if !reads_only
            && model
                .entities
                .iter()
                .any(|e| e.projected() && !e.action_inputs.is_empty())
        {
            out.push_str(PROJECTED_ACTIONS);
        }
    }
    // A verified action has its own builders, so describe these only if used.
    if !reads_only
        && model.entities.iter().any(|e| {
            !account(model, e)
                && e.action_inputs
                    .iter()
                    .any(|(verb, _)| !routes::action(e, verb).is_some_and(|r| r.verified()))
        })
    {
        out.push_str("  actions::<verb>::request(id, &Input)? -> Row for listed actions\n");
        out.push_str(
            "  actions::<verb>::guarded(&client::Snapshot<Row>, &Input)? -> client::Guarded<Row>\n",
        );
        if routes::declared(model) {
            out.push_str("  Both builders POST to the path listed with the action. Only guarded sends X-Semaprax-If-Row.\n");
        }
    }
    let verified = |action: bool| {
        model
            .entities
            .iter()
            .flat_map(|e| &e.routes)
            .any(|route| route.verified() && route.action.is_some() == action)
    };
    let verified_actions = !reads_only && verified(true);
    if verified_actions || verified(false) {
        out.push_str(VERIFIED);
    }
    if verified_actions {
        out.push_str(VERIFIED_ACTIONS);
    }
    for (name, cases) in exposed_enums(model, !reads_only) {
        let cases = cases.iter().map(|case| ident(case)).collect::<Vec<_>>();
        writeln!(out, "enum enums::{} {{{}}}", ident(name), cases.join(", ")).unwrap();
    }
    for e in &model.entities {
        let read_only = reads_only || account(model, e);
        let mode = match (e.projected(), read_only) {
            (true, false) if !e.action_inputs.is_empty() => "projected, actions only",
            (true, _) => "projected, read-only",
            (false, true) => "read-only",
            (false, false) => "read-write",
        };
        let name = ident(&e.path);
        write!(out, "mod {name} [{mode}]").unwrap();
        if name != e.path {
            write!(out, " --entity {}", e.path).unwrap();
        }
        out.push('\n');
        fields(
            &mut out,
            if e.projected() {
                "Published"
            } else if read_only {
                "Stored"
            } else {
                "Fields"
            },
            &e.fields,
        );
        if !e.computed_fields.is_empty() {
            fields(&mut out, "Computed", &e.computed_fields);
        }
        out.push_str("  Filters {search:Option<String>");
        for (_, name, ty) in stored_filters(e, "") {
            write!(out, ", {name}:Option<{ty}>").unwrap();
        }
        out.push_str("}\n");
        if e.has_uploads() {
            uploads(&mut out, e, read_only);
        }
        if !e.incoming.is_empty() {
            let groups = e
                .incoming
                .iter()
                .map(|link| format!("{}.{}", link.entity, link.field))
                .collect::<Vec<_>>();
            writeln!(out, "  links groups: {}", groups.join(", ")).unwrap();
        }
        if !e.window_labels.is_empty() {
            let columns = e
                .window_labels
                .iter()
                .map(|item| ident(&item.field))
                .collect::<Vec<_>>();
            writeln!(out, "  labeled_window columns: {}", columns.join(", ")).unwrap();
        }
        if let Some(route) = routes::view(e) {
            let members = route
                .view_fields
                .iter()
                .map(|name| {
                    let ty = if routes::is_flag(name) {
                        "bool"
                    } else {
                        "String"
                    };
                    format!("{}:{ty}", ident(name))
                })
                .collect::<Vec<_>>();
            writeln!(
                out,
                "  view(id:i64)? -> View {{{}}}   {} {} ({})",
                members.join(", "),
                route.method,
                route.path,
                route.access
            )
            .unwrap();
        }
        if !read_only {
            for (verb, inputs) in &e.action_inputs {
                fields(
                    &mut out,
                    &format!("actions::{}::Input", ident(verb)),
                    inputs,
                );
                if let Some(route) = routes::action(e, verb) {
                    writeln!(
                        out,
                        "  actions::{}   {} {} ({})",
                        ident(verb),
                        route.method,
                        route.path,
                        route.access
                    )
                    .unwrap();
                }
            }
        }
    }
    out
}
