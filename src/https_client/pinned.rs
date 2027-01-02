//! One HTTPS GET bound to one address its caller already authorized.
//!
//! This module neither resolves names nor classifies addresses. The caller
//! owns DNS, address policy and host grants.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{HttpsClient, HttpsClientConfig, HttpsError, HttpsResponse, MAX_HTTPS_BODY_BYTES};

/// Fallback behind the single pinned override. Any other lookup fails instead
/// of reaching the system resolver.
struct DenyResolver;

impl reqwest::dns::Resolve for DenyResolver {
    fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let denied: Result<reqwest::dns::Addrs, Box<dyn std::error::Error + Send + Sync>> =
            Err("name resolution is not authorized".into());
        Box::pin(std::future::ready(denied))
    }
}

impl HttpsClient {
    /// One GET that dials only `address` while TLS and `Host` keep the name in
    /// `url`. The client is private to this call, so no connection is reused.
    /// `remaining` starts before client setup. An address that disagrees with
    /// the URL's port or IP literal is `InvalidConfiguration`, before dispatch.
    pub(crate) fn get_pinned_hop(
        url: reqwest::Url,
        address: SocketAddr,
        max: usize,
        remaining: Duration,
    ) -> Result<HttpsResponse, HttpsError> {
        let started = Instant::now();
        if max == 0 || max > MAX_HTTPS_BODY_BYTES || remaining.is_zero() {
            return Err(HttpsError::InvalidConfiguration);
        }
        if url.scheme() != "https" {
            return Err(HttpsError::InsecureScheme);
        }
        // Userinfo would become an Authorization header.
        if !url.username().is_empty() || url.password().is_some() {
            return Err(HttpsError::InvalidUrl);
        }
        let host = url.host_str().ok_or(HttpsError::InvalidUrl)?;
        let port = url.port_or_known_default().ok_or(HttpsError::InvalidUrl)?;
        // Whole-address equality also refuses an IPv6 scope or flow label,
        // which the transport would drop when it dials a literal.
        if port == 0 || SocketAddr::new(address.ip(), port) != address {
            return Err(HttpsError::InvalidConfiguration);
        }
        let literal = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'))
            .unwrap_or(host)
            .parse::<IpAddr>();
        // The transport dials a literal without consulting any resolver.
        if literal.is_ok_and(|ip| ip != address.ip()) {
            return Err(HttpsError::InvalidConfiguration);
        }

        let config = HttpsClientConfig {
            timeout: remaining,
            max_redirects: 0,
            max_idle_per_host: 0,
        };
        let transport = Self::transport_builder(
            config,
            Self::default_tls()?,
            true,
            reqwest::redirect::Policy::none(),
            true,
        )
        .dns_resolver(Arc::new(DenyResolver))
        .resolve(host, address)
        .build()
        .map_err(|_| HttpsError::TransportFailed)?;
        let client = Self {
            client: transport.clone(),
            post_client: transport,
        };

        let left = remaining
            .checked_sub(started.elapsed())
            .filter(|left| !left.is_zero())
            .ok_or(HttpsError::TransportFailed)?;
        let response = client.get_hop(url, max, left)?;
        // Never publish a response that completed after the deadline.
        if started.elapsed() >= remaining {
            return Err(HttpsError::TransportFailed);
        }
        Ok(response)
    }
}
