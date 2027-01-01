// Copy the template beside this file in a scratch crate. See README.md.
// Observe the Vec directly, without installing a process-wide allocator.
#![forbid(unsafe_code)]

const SOURCE_DIGEST: &str = "unused";

#[allow(dead_code)]
mod client {
    include!("rust_client_support.rs.in");

    #[derive(serde::Serialize)]
    struct Input<'a> {
        label: &'a str,
    }

    #[derive(serde::Deserialize)]
    struct Row {
        id: i64,
    }

    impl EntityRow for Row {
        const CSV_HEADER: &'static str = "id,label\r\n";
        fn id(&self) -> i64 {
            self.id
        }
    }

    pub fn measure(case: &str, label: &str) {
        let input = Input { label };
        let baseline = serde_json::to_vec(&input).unwrap();
        let size = baseline.len();
        let before = baseline.capacity();
        assert!(size > 1 << 20);
        drop(baseline);

        // Neither encoder shrinks its Vec, so the final capacity is its peak.
        let mut writer = BodyBuffer::default();
        serde_json::to_writer(&mut writer, &input).unwrap();
        let after = writer.bytes.capacity();
        assert!(writer.oversized && after <= 1 << 20);
        assert!(matches!(
            action::<Row>("item", 1, "rename", &input),
            Err(Error::BodyTooLarge)
        ));
        println!(
            "{case} input={} json={size} before={before} after={after}",
            label.len()
        );
    }
}

fn main() {
    client::measure("plain", &"x".repeat(4 << 20));
    client::measure("escaped", &"\0".repeat(1 << 20));
    // A non-power-of-two first allocation must not double beyond the cap.
    client::measure(
        "mixed",
        &("x".repeat(700_000) + "\n" + &"y".repeat(700_000)),
    );
}
