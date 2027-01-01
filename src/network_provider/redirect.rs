//! Caller-selected redirect policy for HTTPS GET, shared by every provider.
//!
//! One loop owns policy, destination authorization, loop detection and the
//! aggregate deadline. A provider supplies only a single-request sender that
//! never follows a redirect itself. Each hop is a fresh GET without cookies,
//! authentication or `Referer`, so nothing from one origin reaches the next.
//! Full destination URLs stay inside the loop: results carry an origin only,
//! and failures carry a closed code only.

use std::time::Duration;

use reqwest::Url;

use super::deadline::Deadline;
use super::HttpFailure;
use crate::https_client::{
    has_url_userinfo, is_redirect_status, HttpVersion, HttpsError, HttpsResponse,
    MAX_HTTPS_POST_URL_BYTES, MAX_HTTPS_REDIRECTS,
};

const MAX_RESPONSE_BYTES: usize = crate::network_io_ops::MAX_CHUNK_BYTES as usize;

/// What to do with redirects: follow at most `follow`, then either return the
/// next one unfollowed (`observe`) or refuse it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RedirectPolicy {
    pub follow: usize,
    pub observe: bool,
}

impl RedirectPolicy {
    /// Any redirect fails the request.
    pub const REFUSE: Self = Self {
        follow: 0,
        observe: false,
    };
    /// Return the first redirect without contacting its destination.
    pub const OBSERVE: Self = Self {
        follow: 0,
        observe: true,
    };
}

/// Host-selected exact HTTPS origins and redirect ceiling.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RedirectAuthority {
    origins: Vec<Url>,
    ceiling: usize,
}

impl RedirectAuthority {
    /// At most eight origins and [`MAX_HTTPS_REDIRECTS`] redirects.
    pub fn new(origins: &[&str], ceiling: usize) -> Result<Self, HttpFailure> {
        if ceiling > MAX_HTTPS_REDIRECTS {
            return Err(HttpFailure::AuthorityDenied);
        }
        Ok(Self {
            origins: super::tcp::parse_https_post_origins(origins)?,
            ceiling,
        })
    }

    fn allows(&self, url: &Url) -> bool {
        self.origins
            .iter()
            .any(|origin| origin.origin() == url.origin())
    }
}

/// A complete response with redirect metadata. It never holds a full URL.
#[derive(Clone, Eq, PartialEq)]
pub struct RedirectResponse {
    /// Between 100 and 599.
    pub status: u16,
    pub version: HttpVersion,
    /// Redirects followed, not counting an observed one.
    pub redirect_count: usize,
    /// `https://host[:port]` of the observed destination, or of the server
    /// that produced this response when no redirect was observed.
    pub destination_origin: String,
    /// Whether the host's authority admits that origin.
    pub destination_authorized: bool,
    /// Empty for an observed redirect. URL-bearing and reserved fields are
    /// removed from every other response.
    pub headers: Vec<(String, Vec<u8>)>,
    /// Empty for an observed redirect, whose body commonly repeats the URL.
    pub body: Vec<u8>,
}

impl std::fmt::Debug for RedirectResponse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RedirectResponse")
            .field("status", &self.status)
            .field("redirect_count", &self.redirect_count)
            .field("destination_origin", &self.destination_origin)
            .field("destination_authorized", &self.destination_authorized)
            .field("header_count", &self.headers.len())
            .field("body_len", &self.body.len())
            .finish_non_exhaustive()
    }
}

impl RedirectResponse {
    fn new(
        response: HttpsResponse,
        redirect_count: usize,
        destination: &Url,
        authorized: bool,
    ) -> Self {
        let observed = is_redirect_status(response.status);
        let (mut headers, body) = if observed {
            (Vec::new(), Vec::new())
        } else {
            (response.headers, response.body)
        };
        headers.retain(|(name, _)| {
            let name = name.to_ascii_lowercase();
            !matches!(name.as_str(), "location" | "content-location" | "refresh")
                && !name.starts_with("x-semaprax-")
        });
        Self {
            status: response.status,
            version: response.version,
            redirect_count,
            destination_origin: destination.origin().ascii_serialization(),
            destination_authorized: authorized,
            headers,
            body,
        }
    }

    /// Whether this is a redirect that was returned instead of followed.
    #[must_use]
    pub fn is_observed_redirect(&self) -> bool {
        is_redirect_status(self.status)
    }

    /// The v1 canonical projection plus three reserved metadata fields, all
    /// within `max_bytes`.
    pub fn canonical_http1_bytes(&self, max_bytes: usize) -> Result<Vec<u8>, HttpFailure> {
        let mut output = HttpsResponse {
            status: self.status,
            version: self.version,
            final_url: String::new(),
            headers: self.headers.clone(),
            body: self.body.clone(),
        }
        .canonical_http1_bytes(max_bytes)
        .map_err(|_: HttpsError| HttpFailure::ResponseTooLarge)?;
        // Spliced after projection, so a peer's `Connection` field cannot
        // nominate the metadata for removal.
        let metadata = format!(
            "x-semaprax-redirect-count: {}\r\nx-semaprax-destination-origin: {}\r\nx-semaprax-destination-authorized: {}\r\n",
            self.redirect_count, self.destination_origin, self.destination_authorized
        );
        let status_end = output
            .windows(2)
            .position(|pair| pair == b"\r\n")
            .map_or(output.len(), |index| index + 2);
        output.splice(status_end..status_end, metadata.into_bytes());
        if output.len() > max_bytes {
            return Err(HttpFailure::ResponseTooLarge);
        }
        Ok(output)
    }
}

/// Run one GET under `policy`. `send` performs exactly one request to the
/// given URL within the remaining time and must not follow redirects.
pub fn fetch(
    url: &str,
    policy: RedirectPolicy,
    max: usize,
    authority: &RedirectAuthority,
    deadline: &Deadline,
    mut send: impl FnMut(&Url, usize, Duration) -> Result<HttpsResponse, HttpFailure>,
) -> Result<RedirectResponse, HttpFailure> {
    if max == 0 || max > MAX_RESPONSE_BYTES || policy.follow > authority.ceiling {
        return Err(HttpFailure::ResponseTooLarge);
    }
    let mut target = initial_url(url)?;
    if !authority.allows(&target) {
        return Err(HttpFailure::AuthorityDenied);
    }
    let mut visited = vec![target.clone()];
    loop {
        let remaining = deadline.remaining().ok_or(HttpFailure::TransportFailed)?;
        let response = send(&target, max, remaining)?;
        // A late response is discarded and never leads to another request.
        if deadline.expired() || !(100..=599).contains(&response.status) {
            return Err(HttpFailure::TransportFailed);
        }
        let followed = visited.len() - 1;
        if !is_redirect_status(response.status) {
            return Ok(RedirectResponse::new(response, followed, &target, true));
        }
        let at_limit = followed >= policy.follow;
        if at_limit && !policy.observe {
            return Err(HttpFailure::AuthorityDenied);
        }
        let next = destination(&target, &response.headers)?;
        let authorized = authority.allows(&next);
        if at_limit {
            return Ok(RedirectResponse::new(response, followed, &next, authorized));
        }
        if !authorized || visited.contains(&next) {
            return Err(HttpFailure::AuthorityDenied);
        }
        visited.push(next.clone());
        target = next;
    }
}

/// Visible ASCII only, and no backslash, which URL parsing would rewrite.
fn admitted_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_HTTPS_POST_URL_BYTES
        && text
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b'\\')
}

fn admit(url: Url) -> Result<Url, HttpFailure> {
    if url.scheme() != "https" {
        return Err(HttpFailure::InsecureScheme);
    }
    if url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.as_str().len() > MAX_HTTPS_POST_URL_BYTES
    {
        return Err(HttpFailure::InvalidUrl);
    }
    Ok(url)
}

pub(super) fn initial_url(text: &str) -> Result<Url, HttpFailure> {
    if !admitted_text(text) {
        return Err(HttpFailure::InvalidUrl);
    }
    let url = admit(Url::parse(text).map_err(|_| HttpFailure::InvalidUrl)?)?;
    let explicit_authority = text
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"));
    if !explicit_authority || has_url_userinfo(text) || url.fragment().is_some() {
        return Err(HttpFailure::InvalidUrl);
    }
    Ok(url)
}

/// Resolve exactly one `Location` against the URL that returned it.
pub(super) fn destination(base: &Url, headers: &[(String, Vec<u8>)]) -> Result<Url, HttpFailure> {
    let mut locations = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("location"));
    let (Some((_, value)), None) = (locations.next(), locations.next()) else {
        return Err(HttpFailure::InvalidUrl);
    };
    let text = std::str::from_utf8(value).map_err(|_| HttpFailure::InvalidUrl)?;
    if !admitted_text(text) {
        return Err(HttpFailure::InvalidUrl);
    }
    let mut url = base.join(text).map_err(|_| HttpFailure::InvalidUrl)?;
    // A fragment is never sent, so it must not hide a loop either.
    url.set_fragment(None);
    admit(url)
}

/// Decode one fixture response into the shape a live sender returns.
pub fn fixture_response(bytes: &[u8]) -> Result<HttpsResponse, HttpFailure> {
    let malformed = HttpFailure::TransportFailed;
    let end = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or(malformed)?;
    let head = std::str::from_utf8(&bytes[..end]).map_err(|_| malformed)?;
    let mut lines = head.split("\r\n");
    let mut status_line = lines.next().unwrap_or_default().splitn(3, ' ');
    let version = match status_line.next() {
        Some("HTTP/1.0") => HttpVersion::Http10,
        Some("HTTP/1.1") => HttpVersion::Http11,
        _ => return Err(HttpFailure::UnsupportedVersion),
    };
    let status = status_line
        .next()
        .filter(|code| code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|code| code.parse().ok())
        .ok_or(malformed)?;
    let mut headers = lines
        .map(|line| {
            let (name, value) = line.split_once(':').ok_or(malformed)?;
            Ok((
                name.to_ascii_lowercase(),
                value.trim_matches([' ', '\t']).as_bytes().to_vec(),
            ))
        })
        .collect::<Result<Vec<_>, HttpFailure>>()?;
    headers.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(HttpsResponse {
        status,
        version,
        final_url: String::new(),
        headers,
        body: bytes[end + 4..].to_vec(),
    })
}

#[cfg(test)]
#[path = "redirect/tests.rs"]
mod tests;
