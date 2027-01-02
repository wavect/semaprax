//! Deterministic-provider requirements of one invocation.
//!
//! A module may permit three markers beside the capability each one restricts:
//! `clock.pinned` beside `clock.read`, `fs.isolated` beside an `fs.*`
//! capability, and `network.http.recorded` beside `network.http`. A marker
//! grants nothing. It narrows which provider the host may select, and the
//! interpreter checks the selected provider here, before any program code or
//! provider hook runs. Grants, budgets and capacities stay with the ordinary
//! admission that follows: the markers leave the permit inventory only after
//! this module has read them.
//!
//! The answer comes from the provider itself
//! ([`FileProvider::is_isolated_fixture`],
//! [`NetworkProvider::is_recorded_fixture`]). Both default to `false`, so an
//! unknown, live or absent provider is refused with `SPX-E164`.

use crate::diagnostic::Diagnostic;
use crate::filesystem_provider::FileProvider;
use crate::network_provider::NetworkProvider;

use crate::source_verify::provider_mode::{restricted, CODE as DIAGNOSTIC_CODE};
pub(crate) use crate::source_verify::provider_mode::{CLOCK_PINNED, FS_ISOLATED, HTTP_RECORDED};

pub(crate) fn is_marker(effect: &str) -> bool {
    restricted(effect).is_some()
}

fn has(permits: &[String], effect: &str) -> bool {
    permits.iter().any(|permit| permit == effect)
}

fn refusal(marker: &str, detail: &str) -> Diagnostic {
    Diagnostic::io(
        DIAGNOSTIC_CODE,
        format!("the module requires `{marker}` and {detail}"),
    )
    .with_help(
        "a provider-mode marker restricts an invocation and grants nothing: keep the capability \
         it restricts, and select a pinned time, an in-memory file fixture or a recorded HTTPS \
         fixture for this run; no live provider is tried instead",
    )
}

/// The capability a marker restricts must be permitted beside it. The front
/// end reports the same condition with a span; this is the fail-closed check of
/// a resolved program that reached the interpreter another way.
fn paired(permits: &[String]) -> Result<(), Diagnostic> {
    if has(permits, CLOCK_PINNED) && !has(permits, crate::clock_ops::EFFECT) {
        return Err(refusal(
            CLOCK_PINNED,
            "does not permit `clock.read`, the capability it restricts",
        ));
    }
    if has(permits, FS_ISOLATED)
        && !permits
            .iter()
            .any(|permit| matches!(permit.as_str(), "fs.read" | "fs.write"))
    {
        return Err(refusal(
            FS_ISOLATED,
            "permits no `fs.*` capability for it to restrict",
        ));
    }
    if has(permits, HTTP_RECORDED) && !has(permits, crate::network_io_ops::NETWORK_HTTP_EFFECT) {
        return Err(refusal(
            HTTP_RECORDED,
            "does not permit `network.http`, the capability it restricts",
        ));
    }
    Ok(())
}

/// `permits` without the markers, in their original order, for the exact
/// capability inventories of the command profiles. Call it only together with
/// the `require_*` checks of the same invocation.
pub(crate) fn base_permits(permits: &[String]) -> Result<Vec<String>, Diagnostic> {
    paired(permits)?;
    Ok(permits
        .iter()
        .filter(|permit| !is_marker(permit))
        .cloned()
        .collect())
}

/// Refuse a filesystem provider that is absent or not an isolated fixture.
pub(crate) fn require_files(
    permits: &[String],
    files: Option<&dyn FileProvider>,
) -> Result<(), Diagnostic> {
    if !has(permits, FS_ISOLATED) {
        return Ok(());
    }
    match files {
        Some(files) if files.is_isolated_fixture() => Ok(()),
        Some(_) => Err(refusal(
            FS_ISOLATED,
            "the selected filesystem provider is not an isolated in-memory fixture",
        )),
        None => Err(refusal(FS_ISOLATED, "no filesystem fixture is selected")),
    }
}

/// Refuse a network provider that is absent or not a recorded fixture.
pub(crate) fn require_network(
    permits: &[String],
    network: Option<&dyn NetworkProvider>,
) -> Result<(), Diagnostic> {
    if !has(permits, HTTP_RECORDED) {
        return Ok(());
    }
    match network {
        Some(network) if network.is_recorded_fixture() => Ok(()),
        Some(_) => Err(refusal(
            HTTP_RECORDED,
            "the selected network provider is not a recorded HTTPS fixture",
        )),
        None => Err(refusal(HTTP_RECORDED, "no HTTPS fixture is selected")),
    }
}

/// Refuse a time that the host did not pin. `None` is a host without a clock.
pub(crate) fn require_clock(
    permits: &[String],
    unattested_clock: Option<i64>,
) -> Result<(), Diagnostic> {
    if !has(permits, CLOCK_PINNED) {
        return Ok(());
    }
    match unattested_clock {
        Some(_) => Err(refusal(
            CLOCK_PINNED,
            "this entry point cannot attest that the supplied time is pinned",
        )),
        None => Err(refusal(CLOCK_PINNED, "the host supplies no pinned time")),
    }
}

/// [`require_files`] for the executor of a route prepared by [`prepared_base`].
pub(crate) fn hosted_files(
    permits: &[String],
    files: Option<&dyn FileProvider>,
) -> Result<(), Vec<Diagnostic>> {
    require_files(permits, files).map_err(|error| vec![error])
}

/// Every requirement of one invocation, then its capability inventory.
pub(crate) fn admit(
    permits: &[String],
    files: Option<&dyn FileProvider>,
    network: Option<&dyn NetworkProvider>,
    unattested_clock: Option<i64>,
) -> Result<Vec<String>, Diagnostic> {
    let base = base_permits(permits)?;
    require_clock(permits, unattested_clock)?;
    require_files(permits, files)?;
    require_network(permits, network)?;
    Ok(base)
}

/// The inventory of a route that learns its filesystem provider later and has
/// no attested clock. Its executor must still call [`require_files`].
pub(crate) fn prepared_base(
    permits: &[String],
    clock_ms: Option<i64>,
) -> Result<Vec<String>, Vec<Diagnostic>> {
    let base = base_permits(permits).map_err(|error| vec![error])?;
    require_clock(permits, clock_ms).map_err(|error| vec![error])?;
    require_network(permits, None).map_err(|error| vec![error])?;
    Ok(base)
}
