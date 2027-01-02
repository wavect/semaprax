//! Typed file parts for entities with `Bytes` fields. Applications without
//! them emit none of this text.
use super::{ident, Entity, Ty};
use std::fmt::Write as _;

/// Added to `client` for readers and writers.
pub(super) const READS: &str = r#"/// A stored upload. The name is client data, never a path.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Upload {
    pub name: String,
    pub size: u32,
    pub sha256: String,
}
impl ColumnValue for Upload {
    // The server does not order uploads.
    fn compare_value(&self, _: &Self) -> Ordering { Ordering::Equal }
}
pub(super) fn download(path: &str, id: i64, field: &str) -> Result<Request<Vec<u8>>> {
    Ok(Request::read(format!("{}/uploads/{field}", detail(path, id)?), |_, bytes| Ok(bytes.to_vec())))
}
"#;

/// Added to `client` for writers.
pub(super) const WRITES: &str = r#"#[derive(Clone, Copy, Debug)]
pub struct File<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
}
pub(super) type Part<'a> = (&'static str, usize, Option<File<'a>>);

/// A ticketed create or guarded replacement with a multipart body. Send
/// content_type() exactly. Nothing here retries.
pub struct UploadRequest<T> {
    request: Guarded<T>,
    content_type: String,
}
impl<T> UploadRequest<T> {
    pub fn content_type(&self) -> (&'static str, &str) { ("Content-Type", &self.content_type) }
    pub fn header(&self) -> (&'static str, &str) { self.request.header() }
    pub fn source_header(&self) -> (&'static str, &'static str) { self.request.source_header() }
    pub fn method(&self) -> &'static str { self.request.method() }
    pub fn path(&self) -> &str { self.request.path() }
    pub fn body(&self) -> Option<&[u8]> { self.request.body() }
    pub fn expected_status(&self) -> u16 { self.request.expected_status() }
    pub fn decode(&self, status: u16, body: &[u8]) -> Result<T> { self.request.decode(status, body) }
    /// The second argument is the Content-Type value for this body.
    pub fn send_with<E>(
        self,
        send: impl FnOnce(Outgoing<'_>, &str) -> Result<Response, E>,
    ) -> Result<T, SendError<E>> {
        self.request.request.finish(send(self.request.outgoing(), &self.content_type))
    }
    pub async fn send_with_async<E>(
        self,
        send: impl AsyncFnOnce(Outgoing<'_>, &str) -> Result<Response, E>,
    ) -> Result<T, SendError<E>> {
        self.request.request.finish(send(self.request.outgoing(), &self.content_type).await)
    }
}

pub(super) fn attach<T>(mut request: Guarded<T>, parts: &[Part<'_>], complete: bool) -> Result<UploadRequest<T>> {
    let row = request.request.body.take().ok_or(Error::InvalidBody)?;
    for (_, max, file) in parts {
        let Some(file) = file else {
            if complete { return Err(Error::InvalidBody); }
            continue;
        };
        if file.bytes.len() > *max { return Err(Error::BodyTooLarge); }
        if file.name.is_empty() || file.name.len() > 255 || file.name.chars().any(|c| c == '"' || c.is_control()) {
            return Err(Error::InvalidBody);
        }
    }
    // Pick the first delimiter that occurs in none of the contents.
    let present = |mark: &[u8]| std::iter::once(row.as_slice())
        .chain(parts.iter().filter_map(|(_, _, file)| file.map(|f| f.bytes)))
        .any(|bytes| bytes.windows(mark.len()).any(|part| part == mark));
    let boundary = (0u32..).map(|n| format!("semaprax-{n:08x}"))
        .find(|mark| !present(mark.as_bytes())).ok_or(Error::InvalidBody)?;
    let mut body = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"~row\"\r\n\r\n").into_bytes();
    body.extend_from_slice(&row);
    for (field, _, file) in parts {
        let Some(file) = file else { continue };
        body.extend_from_slice(format!(
            "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n",
            file.name
        ).as_bytes());
        body.extend_from_slice(file.bytes);
    }
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    request.request.body = Some(body);
    Ok(UploadRequest { request, content_type: format!("multipart/form-data; boundary={boundary}") })
}
"#;

fn stored(entity: &Entity) -> impl Iterator<Item = (&str, u32)> {
    entity.fields.iter().filter_map(|field| match field.ty {
        Ty::Upload(max) => Some((field.name.as_str(), max)),
        _ => None,
    })
}

/// One typed byte request per upload field.
pub(super) fn downloads(out: &mut String, entity: &Entity) {
    for (name, _) in stored(entity) {
        writeln!(
            out,
            "pub fn download_{name}(id: i64) -> Result<client::Request<::std::vec::Vec<u8>>, client::Error> {{\n    client::download(PATH, id, {name:?})\n}}"
        )
        .unwrap();
    }
}

/// Replace the ordinary JSON writes. Each upload write carries its ticket or
/// row guard, and `Files` is separate from the JSON `Fields`.
pub(super) fn writes(out: &mut String, entity: &Entity) {
    out.push_str("#[derive(Clone, Copy, Debug, Default)]\npub struct Files<'a> {\n");
    for (name, _) in stored(entity) {
        writeln!(out, "    pub {}: Option<client::File<'a>>,", ident(name)).unwrap();
    }
    write!(
        out,
        "}}\nimpl<'a> Files<'a> {{\n    fn parts(&self) -> [client::Part<'a>; {}] {{\n        [",
        stored(entity).count()
    )
    .unwrap();
    for (name, max) in stored(entity) {
        write!(out, "({name:?}, {max}, self.{}), ", ident(name)).unwrap();
    }
    out.push_str("]\n    }\n}\n");
    out.push_str(BEGIN);
    for field in &entity.fields {
        if matches!(field.ty, Ty::Upload(_)) {
            continue;
        }
        let name = ident(&field.name);
        let copy = if field.ty == Ty::Str { ".clone()" } else { "" };
        writeln!(out, "            {name}: self.row().{name}{copy},").unwrap();
    }
    out.push_str(END);
}

const BEGIN: &str = r#"pub const CREATE_FOR: (&str, &str) = ("X-Semaprax-Create-For", PATH);
pub fn prepare_create() -> client::TicketRequest<Row> {
    client::TicketRequest::new(CREATE_FOR)
}
pub fn create_ticket(header: &str) -> Result<client::CreateTicket<Row>, client::Error> {
    client::CreateTicket::parse(header)
}
impl client::CreateTicket<Row> {
    pub fn status(&self) -> client::Guarded<bool> {
        self.status_for(PATH)
    }
    /// Every file is required. Retain this ticket when delivery is uncertain.
    pub fn create(&self, fields: &Fields, files: &Files<'_>) -> Result<client::UploadRequest<Row>, client::Error> {
        client::attach(self.once(PATH, fields)?, &files.parts(), true)
    }
}
pub fn delete(id: i64) -> Result<client::Request<()>, client::Error> {
    client::delete(PATH, id)
}
pub fn snapshot(id: i64, status: u16, body: &[u8], row_header: Option<&str>)
    -> Result<client::Snapshot<Row>, client::Error>
{
    client::snapshot(get(id)?, status, body, row_header)
}
pub fn snapshot_with<E>(id: i64, send: impl FnOnce(client::Outgoing<'_>) -> Result<client::Response, E>)
    -> Result<client::Snapshot<Row>, client::SendError<E>>
{
    client::snapshot_with(get(id)?, send)
}
pub async fn snapshot_with_async<E>(
    id: i64,
    send: impl ::std::ops::AsyncFnOnce(client::Outgoing<'_>) -> Result<client::Response, E>,
) -> Result<client::Snapshot<Row>, client::SendError<E>> {
    client::snapshot_with_async(get(id)?, send).await
}
impl client::Snapshot<Row> {
    pub fn fields(&self) -> Fields {
        Fields {
"#;

const END: &str = r#"        }
    }
    /// An omitted file keeps the stored one.
    pub fn replace(&self, fields: &Fields, files: &Files<'_>) -> Result<client::UploadRequest<Row>, client::Error> {
        let request = client::replace::<Row>(PATH, self.row().id, fields)?;
        client::attach(self.guard(request), &files.parts(), false)
    }
    pub fn delete(&self) -> Result<client::Guarded<()>, client::Error> {
        Ok(self.guard(delete(self.row().id)?))
    }
}
"#;
