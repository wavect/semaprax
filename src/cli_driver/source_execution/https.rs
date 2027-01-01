//! Single-file GET policy lives in the invoking CLI, shared by both engines.
//! Fixture mode never creates a transport. `https_get` never follows redirects.
//! `https_get_redirect` follows only what the program asks for, and only to
//! granted hosts. The native engine refuses it.

use super::*;
use cli::execution::HttpsOptions;
use semaprax::https_client::{HttpsClient, HttpsError, MAX_HTTPS_REDIRECTS};
use semaprax::network_provider::redirect::{
    fetch, fixture_response, RedirectAuthority, RedirectPolicy,
};
use semaprax::network_provider::{
    DeadlinePolicy, FixtureNetworkProvider, HttpFailure, NameResolver, NetworkFailure,
    NetworkProvider, ProviderConnection, SystemResolver, WaitState, MAX_NETWORK_FIXTURE_BYTES,
};

/// Admit a checked program with the provider these options select. Only after
/// a fixture satisfies `network.http.recorded` is that restriction discharged,
/// so the engines, which refuse an open one, see ordinary `network.http`.
/// [`Provider::new`] reads the same options and is then a fixture or an error.
pub(super) fn select(
    mut program: semaprax::ast::Program,
    options: &HttpsOptions,
    json: bool,
) -> Result<semaprax::ast::Program, u8> {
    let granted = !options.hosts.is_empty();
    if granted && options.fixture.is_some() {
        semaprax::source_command::validate_https_provider(&program.permits, true)
            .map_err(|error| refuse_provider(error, json))?;
        let open = |effect: &String| effect != semaprax::source_command::RECORDED_HTTPS_EFFECT;
        program.permits.retain(open);
        for function in &mut program.functions {
            function.effects.retain(open);
        }
    }
    admit(&program, granted, json)?;
    Ok(program)
}

fn refuse_provider(error: Diagnostic, json: bool) -> u8 {
    report_all(&[error], json);
    2
}

/// Admit a program without a selected fixture. A restriction that is still
/// present here has no provider and is refused.
pub(super) fn admit(program: &semaprax::ast::Program, granted: bool, json: bool) -> Result<(), u8> {
    let permits = &program.permits;
    let http = permits.iter().any(|effect| effect == "network.http");
    let recorded = permits
        .iter()
        .any(|effect| effect == semaprax::source_command::RECORDED_HTTPS_EFFECT);
    // Clock and file restrictions of other runs belong to their own routes.
    if granted || http || recorded {
        semaprax::source_command::validate_https_provider(permits, false)
            .map_err(|error| refuse_provider(error, json))?;
    }
    let refusal = if granted && !http {
        Diagnostic::io("SPX-F102", "--allow-https requires the network.http permit")
    } else if http
        && permits.iter().any(|effect| {
            !matches!(
                effect.as_str(),
                "network.http" | "process.stdout.write" | "process.stderr.write"
            )
        })
    {
        Diagnostic::io(
            "SPX-F102",
            "single-file HTTPS allows network.http with stdout and stderr only",
        )
    } else if http && !granted {
        // Never suggest a GET grant for a program that needs POST.
        let resolved = hir::resolve(program).map_err(|errors| report(&errors, json))?;
        semaprax::source_command::validate_https_get(&resolved)
            .map_err(|error| report(&[error], json))?;
        Diagnostic::io("SPX-F102", "single-file HTTPS GET needs an explicit destination")
            .with_help("use run <file> --allow-https HOST[:PORT] once per host, optionally with --https-fixture FILE")
    } else {
        return Ok(());
    };
    report_all(&[refusal], json);
    Err(2)
}

enum Transport {
    Fixture(Box<FixtureNetworkProvider>),
    Live(HttpsClient),
}

pub(super) struct Provider {
    origins: Vec<reqwest::Url>,
    transport: Transport,
    resolver: SystemResolver,
    remaining: usize,
}

/// Insist on a canonical ASCII host and an optional decimal port. Reject
/// legacy numeric IP spellings, trailing dots, credentials and path syntax.
fn origin(input: &str) -> Option<reqwest::Url> {
    if input.is_empty() || input.len() > 259 || !input.is_ascii() {
        return None;
    }
    let url = reqwest::Url::parse(&format!("https://{input}/")).ok()?;
    let host = url.host_str()?;
    let port = url.port_or_known_default()?;
    if port == 0 || host.ends_with('.') || host.contains('*') {
        return None;
    }
    if !input.eq_ignore_ascii_case(&format!("{host}:{port}"))
        && !(port == 443 && input.eq_ignore_ascii_case(host))
    {
        return None;
    }
    Some(url)
}

impl Provider {
    pub(super) fn new(options: &HttpsOptions, json: bool) -> Result<Self, u8> {
        let origins = options
            .hosts
            .iter()
            .map(|item| origin(item))
            .collect::<Option<Vec<_>>>()
            .filter(|items| (1..=8).contains(&items.len()))
            .ok_or_else(|| {
                refuse_grant(
                    "use --allow-https HOST[:PORT] for one to eight exact HTTPS destinations",
                    json,
                )
            })?;
        let transport = match &options.fixture {
            Some(path) => {
                let bytes = read_bounded_file(path, MAX_NETWORK_FIXTURE_BYTES, "HTTPS fixture")?;
                let text = std::str::from_utf8(&bytes).map_err(|_| {
                    report(
                        &[Diagnostic::io("SPX-F110", "HTTPS fixture is not UTF-8")],
                        json,
                    )
                })?;
                let fixture = FixtureNetworkProvider::from_json(text)
                    .map_err(|error| report(&[error], json))?;
                Transport::Fixture(Box::new(fixture))
            }
            None => Transport::Live(HttpsClient::new().map_err(|_| {
                report(
                    &[Diagnostic::io(
                        "SPX-F102",
                        "cannot initialize HTTPS transport",
                    )],
                    json,
                )
            })?),
        };
        Ok(Self {
            origins,
            transport,
            resolver: SystemResolver::new(),
            remaining: 1_048_576,
        })
    }
}

fn failure(error: HttpsError) -> HttpFailure {
    match error {
        HttpsError::InvalidConfiguration | HttpsError::ResponseTooLarge => {
            HttpFailure::ResponseTooLarge
        }
        HttpsError::InsecureScheme => HttpFailure::InsecureScheme,
        HttpsError::InvalidUrl => HttpFailure::InvalidUrl,
        HttpsError::UnsupportedVersion => HttpFailure::UnsupportedVersion,
        HttpsError::TransportFailed => HttpFailure::TransportFailed,
    }
}

/// Fixtures carry response bytes, including the status line. Only its status
/// field can indicate a redirect. The body may itself contain an HTTP response.
fn redirect(response: &[u8]) -> bool {
    // Keep the original refusal for malformed HTTP/1.1 redirect prefixes.
    if response.starts_with(b"HTTP/1.1 3") {
        return true;
    }
    let line = response
        .split(|&byte| matches!(byte, b'\r' | b'\n'))
        .next()
        .unwrap_or_default();
    let mut fields = line
        .split(u8::is_ascii_whitespace)
        .filter(|field| !field.is_empty());
    fields
        .next()
        .is_some_and(|version| version.starts_with(b"HTTP/"))
        && matches!(fields.next(), Some([b'3', b'0'..=b'9', b'0'..=b'9']))
}

impl NetworkProvider for Provider {
    fn https_get(&mut self, url: &str, max: usize) -> Result<Vec<u8>, HttpFailure> {
        if url.len() > 2048 || url.contains('\\') || url.bytes().any(|b| b <= 32 || b == 127) {
            return Err(HttpFailure::InvalidUrl);
        }
        let parsed = reqwest::Url::parse(url).map_err(|_| HttpFailure::InvalidUrl)?;
        if parsed.scheme() != "https" {
            return Err(HttpFailure::InsecureScheme);
        }
        if !url
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
            || url[8..]
                .split(['/', '?', '#'])
                .next()
                .is_none_or(|a| a.is_empty() || a.contains('@'))
            || parsed.fragment().is_some()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
        {
            return Err(HttpFailure::InvalidUrl);
        }
        if !self
            .origins
            .iter()
            .any(|allowed| allowed.origin() == parsed.origin())
        {
            return Err(HttpFailure::AuthorityDenied);
        }
        if !(1..=65_536).contains(&max) || self.remaining == 0 {
            return Err(HttpFailure::ResponseTooLarge);
        }
        // Validate the requested bound before narrowing it. A fixture must
        // keep its next entry when it exceeds this invocation's allowance.
        let max = max.min(self.remaining);
        let response = match &mut self.transport {
            Transport::Fixture(fixture) => fixture.https_get(url, max)?,
            Transport::Live(client) => {
                let response = client.get_once(parsed, max).map_err(failure)?;
                if (300..400).contains(&response.status) {
                    return Err(HttpFailure::AuthorityDenied);
                }
                response.canonical_http1_bytes(max).map_err(failure)?
            }
        };
        if redirect(&response) {
            return Err(HttpFailure::AuthorityDenied);
        }
        self.remaining = self
            .remaining
            .checked_sub(response.len())
            .ok_or(HttpFailure::ResponseTooLarge)?;
        Ok(response)
    }

    fn https_get_public(
        &mut self,
        url: &str,
        follow: usize,
        observe: bool,
        max: usize,
    ) -> Result<Vec<u8>, HttpFailure> {
        if !(1..=65_536).contains(&max) || self.remaining == 0 {
            return Err(HttpFailure::ResponseTooLarge);
        }
        let max = max.min(self.remaining);
        let origins: Vec<_> = self.origins.iter().map(reqwest::Url::as_str).collect();
        let authority = RedirectAuthority::new(&origins, MAX_HTTPS_REDIRECTS)?;
        let policy = RedirectPolicy { follow, observe };
        let bytes = match &mut self.transport {
            Transport::Fixture(fixture) => {
                fixture.set_https_redirect_authority(authority);
                fixture.https_get_public(url, follow, observe, max)?
            }
            Transport::Live(_) => {
                let deadline = DeadlinePolicy::default().start();
                semaprax::network_provider::public::fetch(
                    url,
                    policy,
                    max,
                    &authority,
                    &deadline,
                    &self.resolver,
                )?
                .canonical_http1_bytes(max)?
            }
        };
        self.remaining = self
            .remaining
            .checked_sub(bytes.len())
            .ok_or(HttpFailure::ResponseTooLarge)?;
        Ok(bytes)
    }

    fn https_get_redirect(
        &mut self,
        url: &str,
        follow: usize,
        observe: bool,
        max: usize,
    ) -> Result<Vec<u8>, HttpFailure> {
        if !(1..=65_536).contains(&max) || self.remaining == 0 {
            return Err(HttpFailure::ResponseTooLarge);
        }
        let max = max.min(self.remaining);
        let origins: Vec<&str> = self.origins.iter().map(reqwest::Url::as_str).collect();
        let authority = RedirectAuthority::new(&origins, MAX_HTTPS_REDIRECTS)?;
        let policy = RedirectPolicy { follow, observe };
        let deadline = DeadlinePolicy::default().start();
        let transport = &mut self.transport;
        let response = fetch(
            url,
            policy,
            max,
            &authority,
            &deadline,
            |url, max, remaining| match &mut *transport {
                Transport::Fixture(fixture) => {
                    fixture_response(&fixture.https_get(url.as_str(), max)?)
                }
                Transport::Live(client) => {
                    client.get_hop(url.clone(), max, remaining).map_err(failure)
                }
            },
        )?
        .canonical_http1_bytes(max)?;
        self.remaining = self
            .remaining
            .checked_sub(response.len())
            .ok_or(HttpFailure::ResponseTooLarge)?;
        Ok(response)
    }

    fn connect(&mut self, _: &str, _: u16) -> Result<ProviderConnection, NetworkFailure> {
        Err(NetworkFailure::AuthorityDenied)
    }
    fn send(&mut self, _: ProviderConnection, _: &[u8]) -> Result<usize, NetworkFailure> {
        Err(NetworkFailure::AuthorityDenied)
    }
    fn recv(&mut self, _: ProviderConnection, _: usize) -> Result<Vec<u8>, NetworkFailure> {
        Err(NetworkFailure::AuthorityDenied)
    }
    fn wait(&mut self, _: ProviderConnection, _: u32) -> Result<WaitState, NetworkFailure> {
        Err(NetworkFailure::AuthorityDenied)
    }
    fn close(&mut self, _: ProviderConnection) -> Result<(), NetworkFailure> {
        Err(NetworkFailure::AuthorityDenied)
    }
    fn settle(&mut self) {
        self.resolver.settle();
        if let Transport::Fixture(fixture) = &mut self.transport {
            fixture.settle();
        }
    }
}

#[cfg(unix)]
fn serve(
    mut channel: std::os::unix::net::UnixStream,
    provider: &mut Provider,
) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, Read, Write};
    loop {
        let mut frame = [0u8; 8];
        if channel.read(&mut frame[..1])? == 0 {
            return Ok(());
        }
        channel.read_exact(&mut frame[1..])?;
        let length = u32::from_ne_bytes(frame[..4].try_into().unwrap()) as usize;
        let max = u32::from_ne_bytes(frame[4..].try_into().unwrap()) as usize;
        if !(1..=2048).contains(&length) || !(1..=65_536).contains(&max) {
            return Err(Error::new(ErrorKind::InvalidData, "invalid GET frame"));
        }
        let mut url = vec![0; length];
        channel.read_exact(&mut url)?;
        let result = std::str::from_utf8(&url)
            .map_err(|_| HttpFailure::InvalidUrl)
            .and_then(|url| provider.https_get(url, max));
        let (status, bytes) = match result {
            Ok(bytes) => (0, bytes),
            Err(error) => (error.status_code(), Vec::new()),
        };
        channel.write_all(&status.to_ne_bytes())?;
        channel.write_all(&(bytes.len() as u32).to_ne_bytes())?;
        channel.write_all(&bytes)?;
    }
}

#[cfg(unix)]
pub(super) fn native(path: &Path, options: &HttpsOptions) -> Result<(), u8> {
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::process::Stdio;

    let program = select(checked(path)?, options, false)?;
    let source = or_what_main_reaches(&program, codegen::emit_c_with_source_https)
        .map_err(|error| report(&in_file(&program, error), false))?;
    let mut provider = Provider::new(options, false)?;
    let scratch = compile_native(&source)?;
    let mut execute = || -> std::io::Result<_> {
        let (host, child) = UnixStream::pair()?;
        let mut process = native_child::command(scratch.path(), &[])
            .stdin(Stdio::from(OwnedFd::from(child)))
            .spawn()?;
        let served = serve(host, &mut provider);
        provider.settle();
        if served.is_err() {
            let _ = process.kill();
        }
        let status = process.wait()?;
        served?;
        Ok(status)
    };
    let status = execute().map_err(|error| {
        report(
            &[Diagnostic::io(
                "SPX-I101",
                format!("native HTTPS execution failed: {error}"),
            )],
            false,
        )
    });
    let _ = scratch.cleanup();
    let code = child_result_code(&status?);
    cli::help::mark_program_exit_status();
    if code == 0 {
        Ok(())
    } else {
        Err(code)
    }
}

#[cfg(not(unix))]
pub(super) fn native(_: &Path, _: &HttpsOptions) -> Result<(), u8> {
    Err(refuse_grant(
        "native single-file HTTPS requires a Unix host",
        false,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://example.test/data";
    const OK: &str = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok";

    fn provider(response: &str, remaining: usize) -> Provider {
        let document = serde_json::json!({
            "schema": "semaprax.network-fixture.v3",
            "connections": [],
            "https": [{"url": URL, "response": response}]
        });
        let fixture = FixtureNetworkProvider::from_json(&document.to_string()).unwrap();
        Provider {
            origins: vec![origin("example.test").unwrap()],
            transport: Transport::Fixture(Box::new(fixture)),
            remaining,
            resolver: SystemResolver::new(),
        }
    }

    #[test]
    fn exhausted_budget_stops_before_even_an_empty_fixture_entry() {
        // The fixture itself would dequeue this entry even with a zero cap.
        let mut host = provider("", 0);
        assert_eq!(
            host.https_get("https://other.test/data", 1024),
            Err(HttpFailure::AuthorityDenied)
        );
        assert_eq!(
            host.https_get(URL, 1024),
            Err(HttpFailure::ResponseTooLarge)
        );
        let Transport::Fixture(queue) = &mut host.transport else {
            unreachable!()
        };
        assert!(queue.https_get(URL, 1024).unwrap().is_empty());
    }

    #[test]
    fn an_over_budget_response_stays_queued_until_an_exact_fit() {
        let mut host = provider(OK, OK.len() - 1);
        assert_eq!(
            host.https_get(URL, 1024),
            Err(HttpFailure::ResponseTooLarge)
        );
        assert_eq!(host.remaining, OK.len() - 1);
        // Restore one byte in this fixture to inspect the pending response.
        host.remaining += 1;
        for invalid in [0, 65_537] {
            assert_eq!(
                host.https_get(URL, invalid),
                Err(HttpFailure::ResponseTooLarge)
            );
        }
        assert_eq!(host.https_get(URL, 1024).unwrap(), OK.as_bytes());
        assert_eq!(host.remaining, 0);
    }

    #[test]
    fn redirect_control_uses_the_cli_grants_and_budget() {
        let reply = "HTTP/1.1 302 Found\r\nlocation: https://other.test/?t=secret\r\n\r\n";
        let mut host = provider(reply, 1024);
        let observed = host.https_get_redirect(URL, 0, true, 4096).unwrap();
        assert_eq!(host.remaining, 1024 - observed.len());
        let text = String::from_utf8(observed).unwrap();
        assert!(text.contains("x-semaprax-destination-origin: https://other.test\r\n"));
        assert!(text.contains("x-semaprax-destination-authorized: false\r\n"));
        assert!(!text.contains("secret"));
        // Following needs a grant for the destination as well.
        let mut host = provider(reply, 1024);
        assert_eq!(
            host.https_get_redirect(URL, 1, false, 1024),
            Err(HttpFailure::AuthorityDenied)
        );
        // The plain GET still refuses every redirect.
        let mut host = provider(reply, 1024);
        assert_eq!(host.https_get(URL, 1024), Err(HttpFailure::AuthorityDenied));
    }

    #[test]
    fn only_a_redirect_status_on_the_first_line_is_denied() {
        for status in [
            "HTTP/1.0 300",
            "HTTP/1.1 302 Found",
            "HTTP/1.1 399 Other",
            "HTTP/1.1 3",
        ] {
            let mut host = provider(&format!("{status}\r\n\r\n"), 1024);
            assert_eq!(host.https_get(URL, 1024), Err(HttpFailure::AuthorityDenied));
        }
        let body = "HTTP/1.0 302 Found\r\n\r\n";
        let reply = format!(
            "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        let mut host = provider(&reply, 1024);
        assert_eq!(host.https_get(URL, 1024).unwrap(), reply.as_bytes());
    }
}
