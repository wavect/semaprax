//! Explicit scalar source-driver bridge for one host-owned session.
//! Source sees only route indices and status/redirect counts; it never receives
//! URLs, headers, credentials, response bodies, or host error details.
use super::{redirect, HttpFailure, Session, MAX_RESPONSE};
use crate::https_client::{HttpsResponse, MAX_HTTPS_REDIRECTS};
use crate::interpreter::ArgumentValue;
use crate::resumable_effects::core::EffectHandler;
use reqwest::Url;

/// One pre-authorised host-supplied route. This type is not printable.
pub struct SessionRoute {
    url: String,
    follow: usize,
    max: usize,
}

impl SessionRoute {
    pub fn new(url: String, follow: usize, max: usize) -> Result<Self, HttpFailure> {
        redirect::initial_url(&url)?;
        if follow > MAX_HTTPS_REDIRECTS || max == 0 || max > MAX_RESPONSE {
            return Err(HttpFailure::AuthorityDenied);
        }
        Ok(Self { url, follow, max })
    }
}

/// A host-created driver handler. `send` is trusted with cookies and must not
/// log or persist them. Route indices cannot choose an unlisted destination.
pub struct SessionHandler<'a, F> {
    session: &'a mut Session,
    routes: Vec<SessionRoute>,
    send: F,
}

impl<'a, F> SessionHandler<'a, F>
where
    F: FnMut(&Url, Option<&[u8]>) -> Result<HttpsResponse, HttpFailure>,
{
    pub fn new(
        session: &'a mut Session,
        routes: Vec<SessionRoute>,
        send: F,
    ) -> Result<Self, HttpFailure> {
        if routes.is_empty() || routes.len() > 8 || session.closed {
            return Err(HttpFailure::AuthorityDenied);
        }
        for route in &routes {
            if redirect::initial_url(&route.url)?.origin() != session.origin.origin() {
                return Err(HttpFailure::AuthorityDenied);
            }
        }
        Ok(Self {
            session,
            routes,
            send,
        })
    }
}

impl<F> EffectHandler<ArgumentValue, ArgumentValue> for SessionHandler<'_, F>
where
    F: FnMut(&Url, Option<&[u8]>) -> Result<HttpsResponse, HttpFailure>,
{
    fn dispatch(&mut self, request: &ArgumentValue) -> Result<ArgumentValue, String> {
        let ArgumentValue::Int(index) = request else {
            return Err("session request refused".into());
        };
        if self.session.closed || std::time::Instant::now() >= self.session.expires {
            self.session.logout();
            return Err("session request refused".into());
        }
        if *index == -1 {
            self.session.logout();
            return Ok(ArgumentValue::Int(0));
        }
        let route = usize::try_from(*index)
            .ok()
            .and_then(|i| self.routes.get(i))
            .ok_or_else(|| "session request refused".to_owned())?;
        let answer = self
            .session
            .get(&route.url, route.follow, route.max, &mut self.send)
            .map_err(|_| "session request refused".to_owned())?;
        // Both components are bounded: status 100..599 and redirects 0..10.
        Ok(ArgumentValue::Int(
            i64::from(answer.status) * 100 + answer.redirects as i64,
        ))
    }
}
