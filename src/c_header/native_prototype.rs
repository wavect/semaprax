//! Exact native C11 prototype lookup for source-derived artifacts.

/// Accept only one matching prototype line and borrow it from the projection.
pub(crate) fn find_native_prototype<'a>(
    native_text: &'a str,
    symbol: &str,
    label: &str,
) -> Result<&'a str, String> {
    let prefix = format!("static __attribute__((unused)) spx_status_token {symbol}(");
    let mut matches = native_text
        .lines()
        .filter(|line| line.starts_with(&prefix))
        .map(str::trim_end)
        .filter(|line| line.ends_with(';'));
    let signature = matches
        .next()
        .ok_or_else(|| format!("native projection has no prototype line for `{label}`"))?;
    if matches.next().is_some() {
        return Err(format!(
            "native projection has multiple prototype lines for `{label}`"
        ));
    }
    Ok(signature)
}
