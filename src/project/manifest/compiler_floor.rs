//! Compare a manifest's minimum compiler version using SemVer precedence.

use std::cmp::Ordering;

use crate::diagnostic::Diagnostic;

pub(super) fn check(required: &str) -> Result<(), Vec<Diagnostic>> {
    check_minimum_compiler(required, "Project").map_err(|error| vec![error])
}

pub(crate) fn check_minimum_compiler(required: &str, owner: &str) -> Result<(), Diagnostic> {
    if !super::valid_semver(required) {
        return Err(Diagnostic::io(
            "SPX-J100",
            "[package] minimum-compiler must be canonical SemVer within 128 bytes",
        ));
    }
    let installed = env!("CARGO_PKG_VERSION");
    if !super::valid_semver(installed) {
        return Err(Diagnostic::io(
            "SPX-J100",
            "installed compiler version is not canonical SemVer",
        ));
    }
    if precedence(required, installed) == Ordering::Greater {
        return Err(Diagnostic::io(
            "SPX-J147",
            format!("{owner} requires SEMAPRAX {required} or newer, running {installed}"),
        ));
    }
    Ok(())
}

// Both operands have passed the manifest SemVer grammar. Decimal identifiers
// compare by length and then bytes, without imposing a machine integer limit.
fn numeric(left: &str, right: &str) -> Ordering {
    left.len().cmp(&right.len()).then_with(|| left.cmp(right))
}

fn precedence(left: &str, right: &str) -> Ordering {
    let left = left.split('+').next().unwrap();
    let right = right.split('+').next().unwrap();
    let (left_core, left_pre) = left
        .split_once('-')
        .map_or((left, None), |(a, b)| (a, Some(b)));
    let (right_core, right_pre) = right
        .split_once('-')
        .map_or((right, None), |(a, b)| (a, Some(b)));
    for (a, b) in left_core.split('.').zip(right_core.split('.')) {
        let order = numeric(a, b);
        if order != Ordering::Equal {
            return order;
        }
    }
    match (left_pre, right_pre) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => {
            let mut a = a.split('.');
            let mut b = b.split('.');
            loop {
                match (a.next(), b.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(a), Some(b)) => {
                        let an = a.bytes().all(|c| c.is_ascii_digit());
                        let bn = b.bytes().all(|c| c.is_ascii_digit());
                        let order = match (an, bn) {
                            (true, true) => numeric(a, b),
                            (true, false) => Ordering::Less,
                            (false, true) => Ordering::Greater,
                            (false, false) => a.cmp(b),
                        };
                        if order != Ordering::Equal {
                            return order;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_precedence_and_unbounded_numbers() {
        let versions = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
        ];
        for pair in versions.windows(2) {
            assert_eq!(precedence(pair[0], pair[1]), Ordering::Less);
            assert_eq!(precedence(pair[1], pair[0]), Ordering::Greater);
        }
        assert_eq!(precedence("1.2.3+a.01", "1.2.3+b"), Ordering::Equal);
        assert_eq!(
            precedence("99999999999999999999.0.0", "100000000000000000000.0.0"),
            Ordering::Less
        );
        assert_eq!(
            precedence("1.0.0-99999999999999999999", "1.0.0-100000000000000000000"),
            Ordering::Less
        );
    }

    #[test]
    fn invalid_and_newer_requirements_fail_closed() {
        for bad in ["1.2", "01.2.3", "1.0.0-01", "1.0.0+", "v1.0.0"] {
            assert_eq!(check(bad).unwrap_err()[0].code, "SPX-J100");
        }
        assert!(check(env!("CARGO_PKG_VERSION")).is_ok());
        let newer = "999999999999999999999999999999.0.0";
        let error = check(newer).unwrap_err();
        assert_eq!(error[0].code, "SPX-J147");
        assert!(error[0].message.contains(newer));
        assert!(error[0].message.contains(env!("CARGO_PKG_VERSION")));
    }
}
