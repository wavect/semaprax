//! Explicit in-memory, host-only session core. This module grants no network
//! authority; a trusted caller supplies each single-hop transport operation.
use super::{redirect, HttpFailure};
use crate::https_client::{is_redirect_status, HttpsResponse, MAX_HTTPS_REDIRECTS};
use reqwest::Url;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub mod bridge;

const MAX_COOKIES: usize = 16;
const MAX_COOKIE_BYTES: usize = 4096;
const MAX_RESPONSE: usize = 65_536;
const MAX_TTL: Duration = Duration::from_secs(86_400);

#[derive(Clone)]
struct Secret(Vec<u8>);
impl Drop for Secret {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

/// One isolated principal. Credentials have no Debug, display or serialization.
pub struct Session {
    origin: Url,
    expires: Instant,
    closed: bool,
    cookies: BTreeMap<String, Secret>,
}

/// Deliberately excludes headers, body, destination and credentials.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionResponse {
    pub status: u16,
    pub redirects: usize,
}

impl Session {
    /// A canonical HTTPS origin and a nonzero lifetime of at most 24 hours.
    pub fn new(origin: &str, ttl: Duration) -> Result<Self, HttpFailure> {
        Self::new_at(origin, ttl, Instant::now())
    }
    fn new_at(origin: &str, ttl: Duration, now: Instant) -> Result<Self, HttpFailure> {
        if ttl.is_zero() || ttl > MAX_TTL {
            return Err(HttpFailure::AuthorityDenied);
        }
        let parsed = redirect::initial_url(origin)?;
        if parsed.path() != "/" || parsed.query().is_some() || parsed.as_str() != origin {
            return Err(HttpFailure::InvalidUrl);
        }
        let expires = now.checked_add(ttl).ok_or(HttpFailure::AuthorityDenied)?;
        Ok(Self {
            origin: parsed,
            expires,
            closed: false,
            cookies: BTreeMap::new(),
        })
    }
    /// Destroy the principal's state; a closed session cannot be reused.
    pub fn logout(&mut self) {
        self.cookies.clear();
        self.closed = true;
    }
    /// A bounded GET. The trusted sender gets the cookie header and must make
    /// exactly one request without redirects, logging or persisting it. No
    /// authority is conferred by this method. Session cookies are committed
    /// only after the entire redirect chain and every header are validated.
    pub fn get(
        &mut self,
        url: &str,
        follow: usize,
        max: usize,
        send: impl FnMut(&Url, Option<&[u8]>) -> Result<HttpsResponse, HttpFailure>,
    ) -> Result<SessionResponse, HttpFailure> {
        self.get_at(url, follow, max, Instant::now(), send)
    }
    fn get_at(
        &mut self,
        url: &str,
        follow: usize,
        max: usize,
        now: Instant,
        mut send: impl FnMut(&Url, Option<&[u8]>) -> Result<HttpsResponse, HttpFailure>,
    ) -> Result<SessionResponse, HttpFailure> {
        if now >= self.expires {
            self.logout();
            return Err(HttpFailure::AuthorityDenied);
        }
        if self.closed || follow > MAX_HTTPS_REDIRECTS {
            return Err(HttpFailure::AuthorityDenied);
        }
        if max == 0 || max > MAX_RESPONSE {
            return Err(HttpFailure::ResponseTooLarge);
        }
        let mut current = redirect::initial_url(url)?;
        if current.origin() != self.origin.origin() {
            return Err(HttpFailure::AuthorityDenied);
        }
        let mut cookies = self.cookies.clone();
        let mut seen = BTreeSet::new();
        for count in 0..=follow {
            if !seen.insert(current.as_str().to_owned()) {
                return Err(HttpFailure::AuthorityDenied);
            }
            if Instant::now() >= self.expires {
                self.logout();
                return Err(HttpFailure::AuthorityDenied);
            }
            let header = cookie_header(&cookies)?;
            let response = send(
                &current,
                if header.0.is_empty() {
                    None
                } else {
                    Some(&header.0)
                },
            )?;
            if Instant::now() >= self.expires {
                self.logout();
                return Err(HttpFailure::AuthorityDenied);
            }
            if !(100..=599).contains(&response.status)
                || response.headers.len() > 128
                || response.body.len() > max
                || response
                    .headers
                    .iter()
                    .try_fold(response.body.len(), |n, (k, v)| {
                        n.checked_add(k.len())?.checked_add(v.len())
                    })
                    .is_none_or(|n| n > max)
            {
                return Err(HttpFailure::ResponseTooLarge);
            }
            for (_, value) in response
                .headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
            {
                let (name, value) = cookie(value)?;
                cookies.insert(name, value);
                cookie_header(&cookies)?;
            }
            if !is_redirect_status(response.status) {
                if Instant::now() >= self.expires {
                    self.logout();
                    return Err(HttpFailure::AuthorityDenied);
                }
                self.cookies = cookies;
                return Ok(SessionResponse {
                    status: response.status,
                    redirects: count,
                });
            }
            if count == follow {
                return Err(HttpFailure::AuthorityDenied);
            }
            let next = redirect::destination(&current, &response.headers)?;
            if next.origin() != self.origin.origin() {
                return Err(HttpFailure::AuthorityDenied);
            }
            current = next;
        }
        Err(HttpFailure::AuthorityDenied)
    }
}

fn cookie_header(cookies: &BTreeMap<String, Secret>) -> Result<Secret, HttpFailure> {
    if cookies.len() > MAX_COOKIES {
        return Err(HttpFailure::ResponseTooLarge);
    }
    let mut out = Secret(Vec::new());
    for (name, value) in cookies {
        if !out.0.is_empty() {
            out.0.extend_from_slice(b"; ");
        }
        out.0.extend_from_slice(name.as_bytes());
        out.0.push(b'=');
        out.0.extend_from_slice(&value.0);
        if out.0.len() > MAX_COOKIE_BYTES {
            return Err(HttpFailure::ResponseTooLarge);
        }
    }
    Ok(out)
}

fn cookie(raw: &[u8]) -> Result<(String, Secret), HttpFailure> {
    if raw.len() > MAX_COOKIE_BYTES {
        return Err(HttpFailure::ResponseTooLarge);
    }
    let text = std::str::from_utf8(raw).map_err(|_| HttpFailure::AuthorityDenied)?;
    let mut parts = text.split(';');
    let (name, value) = parts
        .next()
        .and_then(|part| part.trim().split_once('='))
        .ok_or(HttpFailure::AuthorityDenied)?;
    if name.is_empty()
        || name.len() > 128
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        || value.is_empty()
        || !value
            .bytes()
            .all(|b| (33..=126).contains(&b) && !matches!(b, b';' | b',' | b'"' | b'\\'))
    {
        return Err(HttpFailure::AuthorityDenied);
    }
    let (mut secure, mut http_only, mut root, mut same_site) = (false, false, false, false);
    for part in parts {
        match part.trim().to_ascii_lowercase().as_str() {
            "secure" if !secure => secure = true,
            "httponly" if !http_only => http_only = true,
            "path=/" if !root => root = true,
            "samesite=strict" if !same_site => same_site = true,
            _ => return Err(HttpFailure::AuthorityDenied),
        }
    }
    if !secure || !http_only || !root {
        return Err(HttpFailure::AuthorityDenied);
    }
    Ok((name.to_owned(), Secret(value.as_bytes().to_vec())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network_provider::redirect::fixture_response;
    fn reply(text: &str) -> HttpsResponse {
        fixture_response(text.as_bytes()).unwrap()
    }
    fn make(now: Instant) -> Session {
        Session::new_at("https://example.test/", Duration::from_secs(30), now).unwrap()
    }

    #[test]
    fn session_principals_are_isolated_replace_and_logout() {
        let now = Instant::now();
        let (mut one, mut two) = (make(now), make(now));
        let first = "HTTP/1.1 200 OK\r\nset-cookie: sid=ALPHA; Secure; HttpOnly; Path=/\r\n\r\n";
        let second = "HTTP/1.1 200 OK\r\nset-cookie: sid=BRAVO; Secure; HttpOnly; Path=/\r\n\r\n";
        one.get_at("https://example.test/", 0, 4096, now, |_, c| {
            assert!(c.is_none());
            Ok(reply(first))
        })
        .unwrap();
        two.get_at("https://example.test/", 0, 4096, now, |_, c| {
            assert!(c.is_none());
            Ok(reply(second))
        })
        .unwrap();
        let got = one
            .get_at("https://example.test/", 0, 4096, now, |_, c| {
                assert_eq!(c, Some(&b"sid=ALPHA"[..]));
                Ok(reply(second))
            })
            .unwrap();
        assert!(!format!("{got:?}").contains("BRAVO"));
        one.get_at("https://example.test/", 0, 4096, now, |_, c| {
            assert_eq!(c, Some(&b"sid=BRAVO"[..]));
            Ok(reply("HTTP/1.1 200 OK\r\n\r\n"))
        })
        .unwrap();
        two.logout();
        assert!(two
            .get_at("https://example.test/", 0, 4096, now, |_, _| unreachable!())
            .is_err());
        assert!(two.cookies.is_empty());
    }

    #[test]
    fn session_refuses_scope_expiry_cross_origin_and_preserves_state() {
        let now = Instant::now();
        let mut s = make(now);
        assert!(Session::new_at("https://example.test/", Duration::ZERO, now).is_err());
        assert!(s
            .get_at("https://other.test/", 0, 4096, now, |_, _| unreachable!())
            .is_err());
        for value in [
            "sid=x; Secure; HttpOnly; Path=/; Domain=example.test",
            "sid=x; Secure; Path=/",
            "sid=x; Secure; HttpOnly; Path=/foo",
        ] {
            let response = format!("HTTP/1.1 200 OK\r\nset-cookie: {value}\r\n\r\n");
            assert!(s
                .get_at("https://example.test/", 0, 4096, now, |_, _| Ok(reply(
                    &response
                )))
                .is_err());
            assert!(s.cookies.is_empty());
        }
        let cross = "HTTP/1.1 302 Found\r\nlocation: https://other.test/path\r\n\r\n";
        let mut calls = 0;
        assert!(s
            .get_at("https://example.test/", 1, 4096, now, |_, _| {
                calls += 1;
                Ok(reply(cross))
            })
            .is_err());
        assert_eq!(calls, 1);
        assert!(s
            .get_at(
                "https://example.test/",
                0,
                4096,
                now + Duration::from_secs(31),
                |_, _| unreachable!()
            )
            .is_err());
        assert!(s.closed && s.cookies.is_empty());
    }

    #[test]
    fn session_same_origin_redirect_reuses_only_its_cookie() {
        let now = Instant::now();
        let mut s = make(now);
        let mut calls = 0;
        let result = s.get_at("https://example.test/start", 1, 4096, now, |url, cookie| {
            calls += 1;
            if calls == 1 {
                assert!(cookie.is_none());
                Ok(reply("HTTP/1.1 302 Found\r\nlocation: /next\r\nset-cookie: sid=ONE; Secure; HttpOnly; Path=/\r\n\r\n"))
            } else {
                assert_eq!(url.path(), "/next"); assert_eq!(cookie, Some(&b"sid=ONE"[..]));
                Ok(reply("HTTP/1.1 200 OK\r\n\r\n"))
            }
        }).unwrap();
        assert_eq!(
            result,
            SessionResponse {
                status: 200,
                redirects: 1
            }
        );
        assert_eq!(calls, 2);
    }
}
