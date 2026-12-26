//! Local, exploratory M3 route comparison. Prints every sample as CSV.
mod generated {
    include!("../generated.rs");
}

use semaprax::project::{with_authenticated_project, ProjectRevision};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const WARMUP: usize = 9;
const SAMPLES: usize = 90;
const BATCH_WARMUP: usize = 3;
const BATCH_SAMPLES: usize = 15;
const BATCH_OPERATIONS: usize = 64;
const NONTRIVIAL_BATCH_WARMUP: usize = 1;
const NONTRIVIAL_BATCH_SAMPLES: usize = 5;
const NONTRIVIAL_BATCH_OPERATIONS: usize = 16;
const NONTRIVIAL_BODY_BYTES: usize = 4096;

#[derive(Clone, Copy, Default)]
struct AllocationMetrics {
    allocation_calls: u64,
    deallocation_calls: u64,
    reallocation_calls: u64,
    allocated_bytes: u64,
    deallocated_bytes: u64,
}

/// Copies that this fixture performs itself, rather than allocator activity or
/// copies hidden inside reqwest/HTTP decoding.
#[derive(Clone, Copy, Default)]
struct CopyMetrics {
    foreign_response_body_copied_bytes: u64,
    host_callback_captured_bytes: u64,
}

impl CopyMetrics {
    fn add(&mut self, other: Self) {
        self.foreign_response_body_copied_bytes = self
            .foreign_response_body_copied_bytes
            .checked_add(other.foreign_response_body_copied_bytes)
            .expect("nontrivial batch foreign copy total fits u64");
        self.host_callback_captured_bytes = self
            .host_callback_captured_bytes
            .checked_add(other.host_callback_captured_bytes)
            .expect("nontrivial batch callback copy total fits u64");
    }
}

#[derive(Clone, Default)]
struct CopyLedger(Rc<Cell<CopyMetrics>>);

impl CopyLedger {
    fn record_foreign_response_body(&self, bytes: usize, in_host_callback: bool) {
        let bytes = u64::try_from(bytes).expect("fixture response length fits u64");
        let mut metrics = self.0.get();
        metrics.foreign_response_body_copied_bytes = metrics
            .foreign_response_body_copied_bytes
            .checked_add(bytes)
            .expect("fixture response copy total fits u64");
        if in_host_callback {
            metrics.host_callback_captured_bytes = metrics
                .host_callback_captured_bytes
                .checked_add(bytes)
                .expect("fixture callback copy total fits u64");
        }
        self.0.set(metrics);
    }

    fn metrics(&self) -> CopyMetrics {
        self.0.get()
    }
}

impl AllocationMetrics {
    fn allocation(&mut self, bytes: usize) {
        self.allocation_calls += 1;
        self.allocated_bytes = self.allocated_bytes.saturating_add(bytes as u64);
    }

    fn deallocation(&mut self, bytes: usize) {
        self.deallocation_calls += 1;
        self.deallocated_bytes = self.deallocated_bytes.saturating_add(bytes as u64);
    }
}

thread_local! {
    static ALLOCATION_METRICS: Cell<Option<AllocationMetrics>> = const { Cell::new(None) };
}

struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn note_allocation(layout: Layout) {
    let _ = ALLOCATION_METRICS.try_with(|slot| {
        if let Some(mut metrics) = slot.get() {
            metrics.allocation(layout.size());
            slot.set(Some(metrics));
        }
    });
}

fn note_deallocation(layout: Layout) {
    let _ = ALLOCATION_METRICS.try_with(|slot| {
        if let Some(mut metrics) = slot.get() {
            metrics.deallocation(layout.size());
            slot.set(Some(metrics));
        }
    });
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_allocation(layout);
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note_allocation(layout);
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        note_deallocation(layout);
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let _ = ALLOCATION_METRICS.try_with(|slot| {
            if let Some(mut metrics) = slot.get() {
                metrics.reallocation_calls += 1;
                metrics.deallocation(layout.size());
                metrics.allocation(size);
                slot.set(Some(metrics));
            }
        });
        unsafe { System.realloc(pointer, layout, size) }
    }
}

fn measure_allocations<T>(operation: impl FnOnce() -> T) -> (T, AllocationMetrics) {
    ALLOCATION_METRICS.with(|slot| {
        assert!(slot.replace(Some(AllocationMetrics::default())).is_none());
    });
    let output = operation();
    let metrics = ALLOCATION_METRICS.with(|slot| slot.replace(None).unwrap());
    (output, metrics)
}

#[derive(Clone, Copy)]
enum Route {
    Direct,
    Handwritten,
    Generated,
}

impl Route {
    fn label(self) -> &'static str {
        match self {
            Self::Direct => "direct_rust",
            Self::Handwritten => "handwritten_adapter",
            Self::Generated => "generated_semaprax",
        }
    }
}

fn local_server(expected_requests: usize) -> (String, thread::JoinHandle<()>) {
    local_server_with_body(expected_requests, b"43".to_vec())
}

fn local_server_with_body(
    expected_requests: usize,
    body: Vec<u8>,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        for _ in 0..expected_requests {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut header = [0u8; 2048];
            let mut used = 0;
            while !header[..used].windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                let read = stream.read(&mut header[used..]).unwrap();
                assert!(read > 0 && used + read < header.len());
                used += read;
            }
            assert!(header[..used].starts_with(b"GET /value/42 HTTP/1.1\r\n"));
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    (endpoint, server)
}

fn nontrivial_body() -> Vec<u8> {
    let mut body = vec![b'0'; NONTRIVIAL_BODY_BYTES - 2];
    body.extend_from_slice(b"43");
    body
}

async fn fetch(
    client: reqwest::Client,
    endpoint: String,
    request: i64,
    copies: CopyLedger,
    in_host_callback: bool,
) -> Result<i64, String> {
    let url = reqwest::Url::parse(&format!("{endpoint}/value/{request}"))
        .map_err(|error| error.to_string())?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    assert_eq!(response.status().as_u16(), 200);
    // This is the exact application-owned copy from reqwest's foreign body
    // into a Vec. It deliberately does not make a claim about copies internal
    // to reqwest, HTTP decoding, or UTF-8 validation.
    let body = response.bytes().await.map_err(|error| error.to_string())?;
    let captured = body.to_vec();
    copies.record_foreign_response_body(captured.len(), in_host_callback);
    std::str::from_utf8(&captured)
        .map_err(|error| error.to_string())?
        .parse::<i64>()
        .map_err(|error| error.to_string())
}

fn execute(
    route: Route,
    runtime: &tokio::runtime::Runtime,
    client: &reqwest::Client,
    endpoint: &str,
    revision: &Arc<ProjectRevision>,
) -> (i64, Option<(u128, u128)>, CopyMetrics) {
    let client = client.clone();
    let endpoint = endpoint.to_owned();
    let seed = 41_i64;
    let copies = CopyLedger::default();
    match route {
        Route::Direct => {
            let answer = runtime
                .block_on(fetch(client, endpoint, seed + 1, copies.clone(), false))
                .unwrap();
            (seed + answer, None, copies.metrics())
        }
        Route::Handwritten => {
            assert!((0..=1000).contains(&seed));
            let answer = runtime
                .block_on(fetch(client, endpoint, seed + 1, copies.clone(), false))
                .unwrap();
            let result = seed + answer;
            assert!(result >= 0);
            (result, None, copies.metrics())
        }
        Route::Generated => {
            let prepare_start = Instant::now();
            let callback_copies = copies.clone();
            let registered = generated::register(Arc::clone(revision), move |request| {
                fetch(client, endpoint, request, callback_copies.clone(), true)
            })
            .expect("held Project and generated module agree");
            let pending = registered.call_typed(seed, 10_000).unwrap();
            let prepare_ns = prepare_start.elapsed().as_nanos();
            let await_start = Instant::now();
            let result = runtime.block_on(pending).unwrap();
            let await_ns = await_start.elapsed().as_nanos();
            (result, Some((prepare_ns, await_ns)), copies.metrics())
        }
    }
}

fn run_batch_measurement(
    runtime: &tokio::runtime::Runtime,
    client: &reqwest::Client,
    revision: &Arc<ProjectRevision>,
) {
    let routes = [Route::Direct, Route::Handwritten, Route::Generated];
    let (endpoint, server) =
        local_server((BATCH_WARMUP + BATCH_SAMPLES) * routes.len() * BATCH_OPERATIONS);
    println!("route,iteration,operations,elapsed_ns,body_bytes,allocation_calls,deallocation_calls,reallocation_calls,allocated_bytes,deallocated_bytes");
    for iteration in 0..(BATCH_WARMUP + BATCH_SAMPLES) {
        for shift in 0..routes.len() {
            let route = routes[(iteration + shift) % routes.len()];
            let start = Instant::now();
            let ((completed, _), allocations) = measure_allocations(|| {
                let mut completed = 0usize;
                for _ in 0..BATCH_OPERATIONS {
                    assert_eq!(execute(route, runtime, client, &endpoint, revision).0, 84);
                    completed += 1;
                }
                (completed, ())
            });
            if iteration >= BATCH_WARMUP {
                println!(
                    "{},{},{},{},2,{},{},{},{},{}",
                    route.label(),
                    iteration - BATCH_WARMUP,
                    completed,
                    start.elapsed().as_nanos(),
                    allocations.allocation_calls,
                    allocations.deallocation_calls,
                    allocations.reallocation_calls,
                    allocations.allocated_bytes,
                    allocations.deallocated_bytes,
                );
            }
        }
    }
    server.join().unwrap();
}

/// Compare the same direct, handwritten, and generated paths under a fixed
/// 4 KiB response body. This remains local loopback evidence: it records raw
/// per-batch latency and allocator requests instead of applying a threshold.
fn run_nontrivial_batch_measurement(
    runtime: &tokio::runtime::Runtime,
    client: &reqwest::Client,
    revision: &Arc<ProjectRevision>,
) {
    let routes = [Route::Direct, Route::Handwritten, Route::Generated];
    let requests = (NONTRIVIAL_BATCH_WARMUP + NONTRIVIAL_BATCH_SAMPLES)
        * routes.len()
        * NONTRIVIAL_BATCH_OPERATIONS;
    let (endpoint, server) = local_server_with_body(requests, nontrivial_body());
    println!(
        "route,iteration,operations,elapsed_ns,body_bytes,foreign_response_body_copied_bytes,host_callback_captured_bytes,allocation_calls,deallocation_calls,reallocation_calls,allocated_bytes,deallocated_bytes"
    );
    for iteration in 0..(NONTRIVIAL_BATCH_WARMUP + NONTRIVIAL_BATCH_SAMPLES) {
        for shift in 0..routes.len() {
            let route = routes[(iteration + shift) % routes.len()];
            let start = Instant::now();
            let ((completed, copies), allocations) = measure_allocations(|| {
                let mut completed = 0usize;
                let mut copies = CopyMetrics::default();
                for _ in 0..NONTRIVIAL_BATCH_OPERATIONS {
                    let (result, _, operation_copies) =
                        execute(route, runtime, client, &endpoint, revision);
                    assert_eq!(result, 84);
                    copies.add(operation_copies);
                    completed += 1;
                }
                (completed, copies)
            });
            let expected_body_bytes =
                u64::try_from(NONTRIVIAL_BATCH_OPERATIONS * NONTRIVIAL_BODY_BYTES).unwrap();
            assert_eq!(
                copies.foreign_response_body_copied_bytes,
                expected_body_bytes
            );
            assert_eq!(
                copies.host_callback_captured_bytes,
                if matches!(route, Route::Generated) {
                    expected_body_bytes
                } else {
                    0
                }
            );
            if iteration >= NONTRIVIAL_BATCH_WARMUP {
                println!(
                    "{},{},{},{},{},{},{},{},{},{},{},{}",
                    route.label(),
                    iteration - NONTRIVIAL_BATCH_WARMUP,
                    completed,
                    start.elapsed().as_nanos(),
                    NONTRIVIAL_BODY_BYTES,
                    copies.foreign_response_body_copied_bytes,
                    copies.host_callback_captured_bytes,
                    allocations.allocation_calls,
                    allocations.deallocation_calls,
                    allocations.reallocation_calls,
                    allocations.allocated_bytes,
                    allocations.deallocated_bytes,
                );
            }
        }
    }
    server.join().unwrap();
}

fn main() {
    #[expect(
        deprecated,
        reason = "match the native host's pinned ring TLS provider"
    )]
    let provider = rustls::crypto::ring::default_provider();
    provider.install_default().ok();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let revision = with_authenticated_project(&root.join("project/semaprax.toml"), |snapshot| {
        snapshot.check()?;
        Ok(snapshot.retain_revision())
    })
    .expect("admitted held Project");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let client = reqwest::Client::builder()
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let mode = std::env::args().nth(1);
    if mode.as_deref() == Some("batch") {
        run_batch_measurement(&runtime, &client, &revision);
        return;
    }
    if mode.as_deref() == Some("nontrivial-batch") {
        run_nontrivial_batch_measurement(&runtime, &client, &revision);
        return;
    }
    if mode.as_deref() == Some("probe") {
        let (endpoint, server) = local_server(33);
        println!("iteration,total_ns,prepare_ns,await_ns");
        for iteration in 0..33 {
            let start = Instant::now();
            let (result, phases, copies) =
                execute(Route::Generated, &runtime, &client, &endpoint, &revision);
            assert_eq!(result, 84);
            assert_eq!(copies.foreign_response_body_copied_bytes, 2);
            assert_eq!(copies.host_callback_captured_bytes, 2);
            if iteration >= 3 {
                let (prepare_ns, await_ns) = phases.unwrap();
                println!(
                    "{},{},{},{}",
                    iteration - 3,
                    start.elapsed().as_nanos(),
                    prepare_ns,
                    await_ns
                );
            }
        }
        server.join().unwrap();
        return;
    }
    let (endpoint, server) = local_server((WARMUP + SAMPLES) * 3);
    println!("route,iteration,elapsed_ns,body_bytes,foreign_response_body_copied_bytes,host_callback_captured_bytes,allocation_calls,deallocation_calls,reallocation_calls,allocated_bytes,deallocated_bytes");
    for iteration in 0..(WARMUP + SAMPLES) {
        let routes = [Route::Direct, Route::Handwritten, Route::Generated];
        for shift in 0..3 {
            let route = routes[(iteration + shift) % 3];
            let start = Instant::now();
            let ((result, _, copies), allocations) =
                measure_allocations(|| execute(route, &runtime, &client, &endpoint, &revision));
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(result, 84);
            assert_eq!(copies.foreign_response_body_copied_bytes, 2);
            assert_eq!(
                copies.host_callback_captured_bytes,
                if matches!(route, Route::Generated) {
                    2
                } else {
                    0
                }
            );
            if iteration >= WARMUP {
                println!(
                    "{},{},{},2,{},{},{},{},{},{},{}",
                    route.label(),
                    iteration - WARMUP,
                    elapsed,
                    copies.foreign_response_body_copied_bytes,
                    copies.host_callback_captured_bytes,
                    allocations.allocation_calls,
                    allocations.deallocation_calls,
                    allocations.reallocation_calls,
                    allocations.allocated_bytes,
                    allocations.deallocated_bytes,
                );
            }
        }
    }
    server.join().unwrap();
}
