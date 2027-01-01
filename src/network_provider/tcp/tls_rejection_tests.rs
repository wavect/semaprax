//! Loopback TLS rejection evidence for the real-socket provider.
//!
//! The sibling success case proves an authenticated peer transfers bytes.
//! These cases prove the two rejections that matter for an explicitly granted
//! client: a certificate no installed root vouches for, and a certificate that
//! does not name the host the program asked for. Both bind `127.0.0.1:0` and
//! talk only to their own listener thread.

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

use super::super::{NetworkFailure, NetworkProvider as _};
use super::TcpNetworkProvider;

/// A self-signed `CN=localhost` certificate that chains to nothing the client
/// trusts.
const SELF_SIGNED_CERT: &str = "MIIDHzCCAgegAwIBAgIUFIcDxjb6bqmjBssaRaZHxICzAbUwDQYJKoZIhvcNAQELBQAwFDESMBAGA1UEAwwJbG9jYWxob3N0MB4XDTI2MDkwNTE0NDkwNVoXDTM2MDkwMjE0NDkwNVowFDESMBAGA1UEAwwJbG9jYWxob3N0MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAomKQfiLXU09Rj6V2AlzcOsqnmbj+bHggdPg9wgBqHnRXmzvzCz8KpWk28KpKgpJ9lWi7g5UF8MNDy/0eWUNjnJwG2T/H7cUpj7F3OHF+hoJSH/N+I13CS1hvgrrpYjDDhMcW/D+3E6P7ayQsHnY9R4Y7Y2jOrZIXLke+3MbIQ5E4ry+tSbPW+BY+zh+kBRVEGPnXXB8mTJ5GZvbW+h0WMbWRDgZfI6iSsjPASmBpj7bgh8nOiMY5ryntTPsbf9rWdCrVMKL0jOlgJGLlUgjsS+bi1LpjCJh1lbbTRTrdemLujucQSsj+CKrvsL0SWsE8cv2IXsfK10aT3FYuoh4KuwIDAQABo2kwZzAdBgNVHQ4EFgQUxrBtA/xM4knpIdRnrOKM+ziffPMwHwYDVR0jBBgwFoAUxrBtA/xM4knpIdRnrOKM+ziffPMwDwYDVR0TAQH/BAUwAwEB/zAUBgNVHREEDTALgglsb2NhbGhvc3QwDQYJKoZIhvcNAQELBQADggEBAD2B86rFdIc2rpj+xIP4/brBhosRUT7P8BjkEN0rVFBZQW8VnasartEWFN+f6Z1QgVjF6/CMINj+ereFT15aKVnG6AQD7xOaXf1ipp/8Ni9OBV5NP6iL5qyrkcHjEjeziEBgltvrK8qLDtDJweQEoD1QHQDHcdLSwt2DExR2U/ADu0FykKlJ51qpWlvL4hPzAKgHUiXhDZBxIX5kFF2L2jXRJFeY8j/SgAHPC8pdaeUorjVSxML92BPGf8BCf3ktnQSGnJX8Mvs4KdzEejJNPA/2vosddP+z1Al2nCQdCjtzsgsrku0Tg8g5CUuNy14gy85z9whd0I1/uk4VPdccZAA=";
const SELF_SIGNED_KEY: &str = "MIIEvAIBADANBgkqhkiG9w0BAQEFAASCBKYwggSiAgEAAoIBAQCiYpB+ItdTT1GPpXYCXNw6yqeZuP5seCB0+D3CAGoedFebO/MLPwqlaTbwqkqCkn2VaLuDlQXww0PL/R5ZQ2OcnAbZP8ftxSmPsXc4cX6GglIf834jXcJLWG+CuuliMMOExxb8P7cTo/trJCwedj1HhjtjaM6tkhcuR77cxshDkTivL61Js9b4Fj7OH6QFFUQY+ddcHyZMnkZm9tb6HRYxtZEOBl8jqJKyM8BKYGmPtuCHyc6IxjmvKe1M+xt/2tZ0KtUwovSM6WAkYuVSCOxL5uLUumMImHWVttNFOt16Yu6O5xBKyP4Iqu+wvRJawTxy/Yhex8rXRpPcVi6iHgq7AgMBAAECggEADTb4NfZKj6e6JiEmTrWVNojyGrsd+WB37mJFTwRkSRYutZ4AqWmintNxJSS2lj8ATqhh734GfbwQ8wjQ73K3KIeKByP+9oU/sfHp7INP80z9DJyZfJyksyep63mf2d3ItjAoLrRWBxh73WbphZEZwOMA8kC/5mAn2BxT6/jr/ejc+LqvAXLgGd0JDAtCupgri7XK8lCXSwk36yMSvGdPFAR2QxpdQ4xl65KYI/uHG/rODWyayKKkDHJB3q0BGp3n8uo33R1YPHrgJIxrdlLB1FOt1a69+xeGi6aeikH9TJ0dD/FvfI+7f4J5MO/cCpPkgqv+DXuuW3lVi8ZbN9woAQKBgQDXAROPJHwJvCD5NPUL/wWFgSqOZ3kvNtl/l7YUbP4IxFzzd3QTVQsl+72Wkjhd+GaEM8TX3rSZDtjLJElfNpIhztGb6mc5oSrHab5EVY1CKxFwXSJjm9XTcfvtV74oKwfPOAGu0/8ReZqqRPdOLpXJbmmGXSynmwRF+LS0EDGJmQKBgQDBWQGibVHW3N0Rc1PeZgzjyGKtbjTdLtUEzvs65XidAu+slcX9kj9GL6cjAPC6lzjW0C4KowZEQQnKTmFcsD5XrbFISEmNpjgaSu+i5xCFb6xiJVN4S/vmFUYvW4qudwxSbLpmbJYUyYdn0TnhHI6Qp6BC1NnNIcceijo7KunzcwKBgGe/VTjVWiU4apDWRQis3nU1htuAgrGNvhYblvj0PwDsAA5brd9GQkLp3uoxVJHDs3RHpsyj4nGZAHPF5sHTC2DU88BQs87TPllLZUyEG826Cog16Mo4AE4vymkU1eV8HiCX3fgGxCYij8dp0Awh3pV8ed8kRs/5tW4uPMRGrCDBAoGATXFjMDXtU8x/V6AD9c6WVx5KOAEud3FsrVJiWoLTPsCQU2ZiOWC8q1Ym8eRMh9BOWexkpKoLtob+buPaJ5AISIIvwi4CGBR94Donpe47Ndc3CtC8kDCPIudeh1V5RMw2SUV3m9LeglD+RV0Oe9Y+XD5n+Jzc6EchRGBFVrGnp3UCgYAcWyNY04NlMX8jVkRMhXHChicIMKuUFER4VCdF48fdafra4nfsst5GHSufRyzfW74mEJTeSJFp5im5cAvbEClrsDM8scScXKbtirBmE7eQYK8pOFTvl2svJX0XsL5G5xbouw5tMvH27Nfx16PL84B4oo4r5cOCDTLW+rI7PFvPsQ=";
#[path = "../../../tests/support/tls_loopback.rs"]
mod loopback;
pub(super) use loopback::trusted_loopback_tls_configs;
use loopback::{client_trusting_the_test_root, crypto, decode64, LEAF, LEAF_KEY};

/// A loopback TLS server presenting `cert`/`key`, which runs one handshake and
/// then goes away. A rejected handshake is an expected outcome, so nothing
/// here asserts the server side succeeded.
fn serve_once(cert: &str, key: &str) -> (u16, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("loopback bind");
    let port = listener.local_addr().expect("local address").port();
    let certificate = rustls::pki_types::CertificateDer::from(decode64(cert));
    let private = rustls::pki_types::PrivatePkcs8KeyDer::from(decode64(key));
    let config = rustls::ServerConfig::builder_with_provider(crypto())
        .with_safe_default_protocol_versions()
        .expect("ring has safe protocol versions")
        .with_no_client_auth()
        .with_single_cert(vec![certificate], private.into())
        .expect("the test key matches its certificate");
    let worker = std::thread::spawn(move || {
        if let Ok((socket, _)) = listener.accept() {
            if let Ok(connection) = rustls::ServerConnection::new(Arc::new(config)) {
                let mut stream = rustls::StreamOwned::new(connection, socket);
                let mut scratch = [0u8; 1];
                let _ = stream.read(&mut scratch);
                let _ = stream.write(&scratch);
            }
        }
    });
    (port, worker)
}

#[test]
fn an_untrusted_root_is_rejected_and_issues_no_handle() {
    let (port, server) = serve_once(SELF_SIGNED_CERT, SELF_SIGNED_KEY);
    let mut provider =
        TcpNetworkProvider::with_tls_config(Arc::new(client_trusting_the_test_root()));
    assert_eq!(
        provider.connect_tls("localhost", port),
        Err(NetworkFailure::TlsFailed),
        "a certificate no installed root vouches for must not authenticate"
    );
    // A rejected handshake publishes nothing: the program never received a
    // handle, so the very first token is still unknown.
    assert_eq!(
        provider.recv(super::super::ProviderConnection::new(0), 1),
        Err(NetworkFailure::UnknownHandle)
    );
    provider.settle();
    // Unblock the server if it is still waiting for a client that gave up.
    let _ = TcpStream::connect(("127.0.0.1", port));
    let _ = server.join();
}

#[test]
fn a_certificate_that_does_not_name_the_host_is_rejected() {
    // The leaf is issued by the trusted test root and names `localhost`. The
    // program asks for `127.0.0.1`, which the certificate does not cover.
    let (port, server) = serve_once(LEAF, LEAF_KEY);
    let mut provider =
        TcpNetworkProvider::with_tls_config(Arc::new(client_trusting_the_test_root()));
    assert_eq!(
        provider.connect_tls("127.0.0.1", port),
        Err(NetworkFailure::TlsFailed),
        "a trusted chain is not enough; the name must match too"
    );
    assert_eq!(
        provider.recv(super::super::ProviderConnection::new(0), 1),
        Err(NetworkFailure::UnknownHandle)
    );
    provider.settle();
    let _ = TcpStream::connect(("127.0.0.1", port));
    let _ = server.join();
}
