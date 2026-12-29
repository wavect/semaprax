//! Count row decodes, independent of allocator behavior and timing.
mod fixture {
    include!("../web.rs");

    use serde::Deserialize;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static READS: AtomicUsize = AtomicUsize::new(0);

    #[derive(Deserialize)]
    struct Row {
        #[serde(deserialize_with = "count_id")]
        id: i64,
    }

    fn count_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
        READS.fetch_add(1, Ordering::Relaxed);
        i64::deserialize(d)
    }

    impl client::EntityRow for Row {
        const CSV_HEADER: &'static str = "id";
        fn id(&self) -> i64 {
            self.id
        }
    }

    impl client::WindowRow for Row {
        fn compare(&self, other: &Self, column: &str) -> Option<std::cmp::Ordering> {
            (column == "id").then(|| self.id.cmp(&other.id))
        }
    }

    pub fn observe(limit: Option<u8>, count: usize) -> (usize, Result<Vec<i64>, client::Error>) {
        let rows: Vec<_> = (1..=count)
            .map(|id| serde_json::json!({"id": id}))
            .collect();
        READS.store(0, Ordering::Relaxed);
        let result = match limit {
            Some(n) => {
                let body = serde_json::json!({"rows": rows, "next_after": null});
                client::page::<Row>("probe", n, None, None, &[])
                    .and_then(|req| req.decode(200, body.to_string().as_bytes()))
                    .map(|page| page.rows)
            }
            None => {
                let body = serde_json::json!({"page": 1, "total": count, "rows": rows});
                client::window::<Row>("probe", 1, None, &[], None)
                    .and_then(|req| req.decode(200, body.to_string().as_bytes()))
                    .map(|window| window.rows)
            }
        };
        let reads = READS.load(Ordering::Relaxed);
        (
            reads,
            result.map(|rows| rows.into_iter().map(|r| r.id).collect()),
        )
    }
}

fn main() {
    // Collect every observation before failing so an older client reports all three costs.
    let samples =
        [("page", Some(1)), ("page", Some(100)), ("window", None)].map(|(kind, limit)| {
            let cap = usize::from(limit.unwrap_or(25));
            let exact = fixture::observe(limit, cap);
            let excess = fixture::observe(limit, 4096);
            println!(
                "{kind} limit={cap} exact_reads={} overlong_reads={}",
                exact.0, excess.0
            );
            (cap, exact, excess)
        });
    for (cap, exact, excess) in samples {
        assert_eq!(exact, (cap, Ok((1..=cap as i64).collect())));
        assert_eq!(excess.1, Err(fixture::client::Error::InvalidResponse));
        assert_eq!(excess.0, cap);
    }
}
