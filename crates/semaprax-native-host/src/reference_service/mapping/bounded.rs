//! Worker-side checked admission and the single durable state owner.
use super::{
    delivery, DeliveryRefusal, Job, OutboundDeliveryStore, ProviderHttpsAdapter,
    ServiceTelemetryAdapter, WebhookSettlement,
};
use super::{
    error, handle_admitted, json, trace_admission, BoundHost, CommittedState, DecisionEngine,
    HttpExchange, JsonValue, PendingResponse,
};
use crate::reference_service::serve::Command;
use crate::reference_service::serve::RequestBudget;
use std::sync::{
    mpsc::{Receiver, RecvTimeoutError},
    RwLock,
};
use std::time::Duration;

pub(super) fn admit(
    decisions: &DecisionEngine<'_>,
    exchange: &HttpExchange,
) -> Result<(), PendingResponse> {
    match decisions.request_is_admitted(exchange.method.as_bytes(), exchange.target.as_bytes()) {
        Ok(true) => trace_admission::admit(decisions, exchange),
        Ok(false) => Err(error(400, "request_not_admitted", None)),
        Err(_) => Err(error(500, "decision_failed", None)),
    }
}

pub(super) fn health(seq: i64, digest: &str) -> PendingResponse {
    json(
        200,
        JsonValue::Object(vec![
            ("seq".to_owned(), JsonValue::Int(seq)),
            ("state".to_owned(), JsonValue::Str(digest.to_owned())),
        ]),
    )
}

/// The worker never receives a password, signing key or database grant from
/// the host. Snapshot health reads can finish while another client waits on
/// HTTPS. SQLite must refresh on the owner because other processes can write.
pub(in crate::reference_service) struct Admission<'a> {
    decisions: DecisionEngine<'a>,
    snapshot: Option<RwLock<(i64, String)>>,
}

impl<'a> Admission<'a> {
    pub(in crate::reference_service) fn new(
        host: &BoundHost<'a, '_>,
        state: &CommittedState,
    ) -> Self {
        Self {
            decisions: host.decisions.clone(),
            snapshot: host
                .database
                .is_none()
                .then(|| RwLock::new((state.state.seq, state.digest.clone()))),
        }
    }

    pub(in crate::reference_service) fn check(
        &self,
        exchange: &HttpExchange,
    ) -> Option<PendingResponse> {
        if let Err(response) = admit(&self.decisions, exchange) {
            return Some(response);
        }
        if exchange.method == "GET" && exchange.target == "/v1/health" {
            if let Some(snapshot) = &self.snapshot {
                let current = snapshot.read().expect("health snapshot");
                return Some(health(current.0, &current.1));
            }
        }
        None
    }
}

pub(super) fn before_effect(host: &BoundHost<'_, '_>) -> Result<(), PendingResponse> {
    if host
        .adapter
        .request
        .as_ref()
        .is_some_and(RequestBudget::expired)
    {
        return Err(error(503, "request_expired", None));
    }
    Ok(())
}

pub(super) struct Completion {
    pub(super) job: Job,
    pub(super) webhook_v2: Option<delivery::webhook_v2::PreparedCompletion>,
}

impl Completion {
    pub(super) fn deliver(
        self,
        store: &mut OutboundDeliveryStore<'_>,
        deployment: &str,
        origin: &str,
        format: ServiceTelemetryAdapter,
        key: &[u8; 32],
        adapter: &mut ProviderHttpsAdapter,
    ) -> Result<WebhookSettlement, DeliveryRefusal> {
        match self.webhook_v2 {
            Some(prepared) => prepared.deliver(store, key, adapter),
            None => delivery::deliver_completion_telemetry(
                store,
                deployment,
                origin,
                format,
                self.job.id,
                self.job.owner,
                &self.job.desc,
                key,
                adapter,
            ),
        }
    }
}

fn publish(admission: &Admission<'_>, committed: &CommittedState) {
    if let Some(snapshot) = &admission.snapshot {
        *snapshot.write().expect("health snapshot") =
            (committed.state.seq, committed.digest.clone());
    }
}

fn plan(
    admission: &Admission<'_>,
    host: &mut BoundHost<'_, '_>,
    committed: &mut CommittedState,
    cmd: &Command,
    delivering: Option<i64>,
) -> Option<Box<Completion>> {
    if cmd.budget.expired() {
        return None;
    }
    host.adapter.request = Some(cmd.budget.clone());
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        handle_admitted(
            host,
            committed,
            &cmd.exchange,
            &mut super::current_tick,
            delivering,
        )
    }));
    host.adapter.request = None;
    publish(admission, committed);
    match outcome {
        Ok(super::Plan::Deliver(task)) => Some(task),
        other => {
            let response = match other {
                Ok(super::Plan::Reply(response)) => response,
                _ => error(500, "internal", None),
            };
            let _ = cmd.reply.try_send(response);
            None
        }
    }
}

/// Keep all state and SQLite handles on the original thread. One additional
/// scoped thread may own the granted delivery adapter. While it waits, accept
/// ordinary state operations but never dispatch a second completion.
pub(in crate::reference_service) fn own(
    admission: &Admission<'_>,
    host: &mut BoundHost<'_, '_>,
    committed: &mut CommittedState,
    commands: Receiver<Command>,
) {
    while let Ok(cmd) = commands.recv() {
        let Some(task) = plan(admission, host, committed, &cmd, None) else {
            continue;
        };
        let id = task.job.id;
        let mut store = OutboundDeliveryStore::with_sync_mode(
            host.outbound_store.directory(),
            host.outbound_store.sync_mode(),
        );
        let mut adapter = std::mem::take(&mut host.adapter);
        adapter.request = Some(cmd.budget.clone());
        let key = *host.secrets.webhook_key();
        let deployment = host.deployment_binding.clone();
        let origin = host.telemetry_origin.clone();
        let format = host.telemetry_adapter;
        let delivered = std::thread::scope(|scope| {
            let adapter = &mut adapter;
            let outbound = std::thread::Builder::new()
                .name("reference-delivery".into())
                .spawn_scoped(scope, move || {
                    if adapter.request.as_ref().is_some_and(RequestBudget::expired) {
                        return Err(DeliveryRefusal::StoreUnavailable);
                    }
                    task.deliver(&mut store, &deployment, &origin, format, &key, adapter)
                });
            let Ok(outbound) = outbound else {
                return Err(DeliveryRefusal::StoreUnavailable);
            };
            while !outbound.is_finished() {
                match commands.recv_timeout(Duration::from_millis(2)) {
                    Ok(other) => {
                        // An active delivery always excludes a second plan.
                        if plan(admission, host, committed, &other, Some(id)).is_some() {
                            let _ = other.reply.try_send(error(503, "delivery_busy", None));
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
            // Once delivery starts a timeout cannot establish non-dispatch.
            outbound.join().unwrap_or(Ok(WebhookSettlement::Uncertain))
        });
        adapter.request = None;
        host.adapter = adapter;
        // A terminal outcome belongs to the durable marker even if the client
        // has gone away. Settle it on top of any intervening state changes.
        let response = super::finish_job(host, committed, id, delivered);
        publish(admission, committed);
        let _ = cmd.reply.try_send(response);
    }
}
