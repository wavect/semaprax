//! Native C11 declaration symbols and prototype lookup for source-derived artifacts.

use std::fmt::Write as _;

/// Derive the expected monomorphic C11 symbol from the UTF-8 bytes of its stable ID.
pub(crate) fn c_function_symbol(stable_id: &str) -> String {
    let mut symbol = String::from("spx_decl_");
    for byte in stable_id.bytes() {
        write!(symbol, "{byte:02x}").expect("writing to a String cannot fail");
    }
    symbol
}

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
