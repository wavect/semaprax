//! Appends of several fragments that share one reservation.

use super::{reserve_sink, CappedString};

impl CappedString {
    pub(crate) fn push_fragments(&mut self, parts: &[&str]) {
        let length = parts.iter().map(|part| part.len()).sum();
        if reserve_sink(self.budget.as_ref(), length) {
            self.bytes.reserve(length);
            self.bytes.extend(parts.iter().copied());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::with_limit_usage_refusal;
    use super::CappedString;

    #[test]
    fn string_fragments_share_one_reservation() {
        let append = |limit| {
            with_limit_usage_refusal(limit, || {
                let mut output = CappedString::new();
                output.push_str(">");
                output.push_fragments(&["a", "", "é"]);
                output.into_string()
            })
        };

        let (output, refused, used, receipt) = append(4);
        assert_eq!(
            (output.as_str(), refused, used, receipt),
            (">aé", false, 4, None)
        );

        let (output, refused, used, receipt) = append(3);
        assert_eq!((output.as_str(), refused, used), (">", true, 1));
        let receipt = receipt.unwrap();
        assert_eq!((receipt.requested, receipt.remaining), (3, 2));
    }
}
