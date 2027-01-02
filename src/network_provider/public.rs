//! An additional restriction on a single GET. No address or connection cache.
//! The existing redirect loop authorizes each origin before this layer runs.
mod address;

use super::redirect::{self, RedirectAuthority, RedirectPolicy, RedirectResponse};
use super::{Deadline, HttpFailure, NameResolver};
use crate::https_client::{HttpsClient, HttpsResponse};
use reqwest::Url;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

/// A fresh resolver decision for every hop. An offline provider supplies no
/// resolver and may replay only literal public addresses.
fn select(
    url: &Url,
    resolver: Option<&dyn NameResolver>,
    deadline: &Deadline,
) -> Result<SocketAddr, HttpFailure> {
    let host = url.host_str().ok_or(HttpFailure::InvalidUrl)?;
    let port = url
        .port_or_known_default()
        .filter(|p| *p != 0)
        .ok_or(HttpFailure::InvalidUrl)?;
    let bare = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    let answers = if let Ok(ip) = bare.parse::<IpAddr>() {
        vec![SocketAddr::new(ip, port)]
    } else {
        resolver
            .ok_or(HttpFailure::AuthorityDenied)?
            .resolve(
                host,
                port,
                deadline.remaining().ok_or(HttpFailure::TransportFailed)?,
            )
            .map_err(|_| HttpFailure::TransportFailed)?
    };
    if deadline.expired() || answers.is_empty() {
        return Err(HttpFailure::TransportFailed);
    }
    // Fail closed on mixed answers, including a non-public fallback, a
    // substituted port or scope metadata that could alter IPv6 routing.
    if answers.len() > 64
        || answers.iter().any(|a| {
            a.port() != port
                || !address::allowed(a.ip())
                || matches!(a, SocketAddr::V6(v) if v.scope_id()!=0 || v.flowinfo()!=0)
        })
    {
        return Err(HttpFailure::AuthorityDenied);
    }
    Ok(answers[0])
}

/// For an explicit host transport. The sender must dial exactly the selected
/// address once, retain the URL's TLS identity, and never retry or redirect.
/// A host with no such transport must keep the default provider refusal.
pub fn fetch_with(
    url: &str,
    policy: RedirectPolicy,
    max: usize,
    authority: &RedirectAuthority,
    deadline: &Deadline,
    resolver: Option<&dyn NameResolver>,
    mut send: impl FnMut(&Url, SocketAddr, usize, Duration) -> Result<HttpsResponse, HttpFailure>,
) -> Result<RedirectResponse, HttpFailure> {
    redirect::fetch(url, policy, max, authority, deadline, |url, max, _| {
        let address = select(url, resolver, deadline)?;
        let remaining = deadline.remaining().ok_or(HttpFailure::TransportFailed)?;
        send(url, address, max, remaining)
    })
}

/// Resolve and dial under the host's explicit grant and shared deadline.
/// No ordinary client pool, proxy or cached resolution participates.
pub fn fetch(
    url: &str,
    policy: RedirectPolicy,
    max: usize,
    authority: &RedirectAuthority,
    deadline: &Deadline,
    resolver: &dyn NameResolver,
) -> Result<RedirectResponse, HttpFailure> {
    fetch_with(
        url,
        policy,
        max,
        authority,
        deadline,
        Some(resolver),
        |url, address, max, remaining| {
            HttpsClient::get_pinned_hop(url.clone(), address, max, remaining)
                .map_err(super::tcp::map_https_error)
        },
    )
}
