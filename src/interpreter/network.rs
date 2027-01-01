//! Bounded Language Network I/O v1 evaluation inside the reference
//! interpreter.
//!
//! Network operations reach the evaluator only through an explicitly injected
//! [`NetworkProvider`]; the effect-free `run`/`interpret` paths hold none and
//! fail closed with a guard before any transport runs. The evaluator owns the
//! program-visible handle table, the argument capacities, and the cumulative
//! byte budget; the provider owns transport.

pub(crate) mod command;

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::conformance::{NormalizedStatus, Retryability, StatusClass};
use crate::hir::{ResolvedHostCommandCall, ResolvedHostCommandOperation as Operation};
use crate::network_io_ops;
use crate::network_provider::{
    Deadline, HttpFailure, NetworkFailure, NetworkProvider, ProviderConnection, ProviderListener,
};

use super::{Environment, Evaluator, Flow, OwnedBytesValue, Value};

/// Invocation-scoped network authority: the injected provider plus the dense
/// handle table and byte budget the evaluator enforces in front of it.
pub(super) struct NetworkState<'a> {
    provider: &'a mut dyn NetworkProvider,
    /// The one deadline of this invocation. Without it, only HTTPS requests,
    /// which carry their own limits, can reach the provider.
    deadline: Option<Deadline>,
    /// Program handle to provider connection. Handles are dense from 1 and
    /// never reused within an invocation, so a closed handle stays unknown.
    handles: BTreeMap<u64, ProviderConnection>,
    listeners: BTreeMap<u64, ProviderListener>,
    /// The next handle to hand out; `MAX_HANDLES + 1` once the table is spent.
    next_handle: u64,
    /// Cumulative bytes sent plus received.
    transferred: u64,
    /// The newest received-chunk allocation identity; `RECEIVED_BASE` before
    /// the first receive.
    received: u32,
}

/// Received chunks take identities above every `bytes_copy` identity. They do
/// not consume the per-path copy-site count: a loop may receive any number of
/// chunks, and `transferred` bounds their cumulative payload.
const RECEIVED_BASE: u32 = 1 << 31;

fn is_received_identity(id: u32, last: u32) -> bool {
    id > RECEIVED_BASE && id <= last
}

impl<'a> NetworkState<'a> {
    pub(super) fn new(provider: &'a mut dyn NetworkProvider, deadline: Option<Deadline>) -> Self {
        Self {
            provider,
            deadline,
            handles: BTreeMap::new(),
            listeners: BTreeMap::new(),
            next_handle: 1,
            transferred: 0,
            received: RECEIVED_BASE,
        }
    }

    /// Admit only identities actually reserved for received chunks.
    pub(in crate::interpreter) fn contains_received_allocation(&self, id: u32) -> bool {
        is_received_identity(id, self.received)
    }

    /// Release every connection the provider still holds. Runs once at
    /// invocation settlement on every outcome.
    pub(super) fn settle(self) {
        self.provider.settle();
    }

    /// Milliseconds left for the invocation, checked before each dispatch.
    /// Closing is exempt: it never waits, and it must work after expiry.
    fn time_left(&self, expired: impl FnOnce() -> Flow) -> Result<u64, Flow> {
        self.deadline
            .as_ref()
            .ok_or_else(|| failure(network_io_ops::AUTHORITY_DENIED))?
            .remaining_millis()
            .ok_or_else(expired)
    }

    fn connection(&self, handle: u64) -> Result<ProviderConnection, Flow> {
        self.handles
            .get(&handle)
            .copied()
            .ok_or_else(|| failure(network_io_ops::UNKNOWN_HANDLE))
    }

    /// Charge `count` transferred bytes against the cumulative budget.
    fn charge(&mut self, count: usize) -> Result<(), Flow> {
        let next = u64::try_from(count)
            .ok()
            .and_then(|count| self.transferred.checked_add(count))
            .ok_or_else(|| failure(network_io_ops::CAPACITY_EXCEEDED))?;
        if next > network_io_ops::MAX_TOTAL_BYTES {
            return Err(failure(network_io_ops::CAPACITY_EXCEEDED));
        }
        self.transferred = next;
        Ok(())
    }

    fn connect(&mut self, host: &[u8], port: u64) -> Result<u64, Flow> {
        self.connect_with(host, port, false)
    }

    fn connect_with(&mut self, host: &[u8], port: u64, tls: bool) -> Result<u64, Flow> {
        let fail = if tls { service_failure } else { failure };
        let host_len = u64::try_from(host.len()).unwrap_or(u64::MAX);
        if host.is_empty() || host_len > network_io_ops::MAX_HOST_BYTES || host.contains(&0) {
            return Err(fail(network_io_ops::INVALID_ENDPOINT));
        }
        let host = std::str::from_utf8(host).map_err(|_| fail(network_io_ops::INVALID_ENDPOINT))?;
        let port = u16::try_from(port)
            .ok()
            .filter(|port| *port != 0 && u64::from(*port) <= network_io_ops::MAX_PORT)
            .ok_or_else(|| fail(network_io_ops::INVALID_ENDPOINT))?;
        let handle = self.next_handle;
        if handle > network_io_ops::MAX_HANDLES {
            return Err(fail(network_io_ops::CAPACITY_EXCEEDED));
        }
        self.time_left(|| fail(network_io_ops::CONNECT_FAILED))?;
        let connection = if tls {
            self.provider.connect_tls(host, port)
        } else {
            self.provider.connect(host, port)
        }
        .map_err(|error| {
            if tls {
                provider_service_failure(error)
            } else {
                provider_failure(error)
            }
        })?;
        self.next_handle = handle + 1;
        self.handles.insert(handle, connection);
        self.time_left(|| fail(network_io_ops::CONNECT_FAILED))?;
        Ok(handle)
    }

    fn listen(&mut self, host: &[u8], port: u64) -> Result<u64, Flow> {
        let host = std::str::from_utf8(host)
            .map_err(|_| service_failure(network_io_ops::INVALID_ENDPOINT))?;
        if host.is_empty()
            || host.len() as u64 > network_io_ops::MAX_HOST_BYTES
            || host.as_bytes().contains(&0)
        {
            return Err(service_failure(network_io_ops::INVALID_ENDPOINT));
        }
        let port = u16::try_from(port)
            .ok()
            .filter(|port| *port != 0)
            .ok_or_else(|| service_failure(network_io_ops::INVALID_ENDPOINT))?;
        let handle = self.next_handle;
        if handle > network_io_ops::MAX_HANDLES {
            return Err(service_failure(network_io_ops::CAPACITY_EXCEEDED));
        }
        self.time_left(|| service_failure(network_io_ops::LISTEN_FAILED))?;
        let listener = self
            .provider
            .listen(host, port)
            .map_err(provider_service_failure)?;
        self.next_handle += 1;
        self.listeners.insert(handle, listener);
        self.time_left(|| service_failure(network_io_ops::LISTEN_FAILED))?;
        Ok(handle)
    }

    fn accept(&mut self, handle: u64, tls: bool) -> Result<u64, Flow> {
        let listener = self
            .listeners
            .get(&handle)
            .copied()
            .ok_or_else(|| service_failure(network_io_ops::UNKNOWN_HANDLE))?;
        let connection_handle = self.next_handle;
        if connection_handle > network_io_ops::MAX_HANDLES {
            return Err(service_failure(network_io_ops::CAPACITY_EXCEEDED));
        }
        self.time_left(|| service_failure(network_io_ops::ACCEPT_FAILED))?;
        let accepted = if tls {
            self.provider.accept_tls(listener)
        } else {
            self.provider.accept(listener)
        }
        .map_err(provider_service_failure)?;
        self.next_handle += 1;
        self.handles.insert(connection_handle, accepted);
        self.time_left(|| service_failure(network_io_ops::ACCEPT_FAILED))?;
        Ok(connection_handle)
    }

    fn close_listener(&mut self, handle: u64) -> Result<u64, Flow> {
        let listener = self
            .listeners
            .remove(&handle)
            .ok_or_else(|| service_failure(network_io_ops::UNKNOWN_HANDLE))?;
        self.provider
            .close_listener(listener)
            .map_err(provider_service_failure)?;
        Ok(0)
    }

    fn send(&mut self, handle: u64, bytes: &[u8]) -> Result<u64, Flow> {
        let connection = self.connection(handle)?;
        let pending = u64::try_from(bytes.len())
            .ok()
            .and_then(|count| self.transferred.checked_add(count))
            .ok_or_else(|| failure(network_io_ops::CAPACITY_EXCEEDED))?;
        if pending > network_io_ops::MAX_TOTAL_BYTES {
            return Err(failure(network_io_ops::CAPACITY_EXCEEDED));
        }
        self.time_left(|| failure(network_io_ops::TRANSFER_FAILED))?;
        let written = self
            .provider
            .send(connection, bytes)
            .map_err(provider_failure)?;
        self.time_left(|| failure(network_io_ops::TRANSFER_FAILED))?;
        if written != bytes.len() {
            return Err(failure(network_io_ops::TRANSFER_FAILED));
        }
        self.charge(written)?;
        Ok(written as u64)
    }

    /// One bounded read; the result is already charged against the budget.
    fn recv(&mut self, handle: u64, max: u64) -> Result<Vec<u8>, Flow> {
        let connection = self.connection(handle)?;
        if max > network_io_ops::MAX_CHUNK_BYTES {
            return Err(failure(network_io_ops::CAPACITY_EXCEEDED));
        }
        let max = usize::try_from(max).map_err(|_| failure(network_io_ops::CAPACITY_EXCEEDED))?;
        self.time_left(|| failure(network_io_ops::TRANSFER_FAILED))?;
        let mut received = self
            .provider
            .recv(connection, max)
            .map_err(provider_failure)?;
        self.time_left(|| failure(network_io_ops::TRANSFER_FAILED))?;
        if received.len() > max {
            // A provider that over-delivers breaks the chunk contract; keep
            // the program's view within `max` and fail the transfer.
            received.truncate(max);
            return Err(failure(network_io_ops::TRANSFER_FAILED));
        }
        self.charge(received.len())?;
        Ok(received)
    }

    /// Wait on a connection, or on a listener for a peer to accept.
    fn wait(&mut self, handle: u64, timeout_ms: u64) -> Result<u64, Flow> {
        let listener = self.listeners.get(&handle).copied();
        let connection = match listener {
            Some(_) => None,
            None => Some(self.connection(handle)?),
        };
        if timeout_ms > network_io_ops::MAX_WAIT_MILLIS {
            return Err(failure(network_io_ops::CAPACITY_EXCEEDED));
        }
        let expired = || failure(network_io_ops::TRANSFER_FAILED);
        let timeout_ms = u32::try_from(timeout_ms.min(self.time_left(expired)?))
            .map_err(|_| failure(network_io_ops::CAPACITY_EXCEEDED))?;
        let state = match (listener, connection) {
            (Some(listener), _) => self.provider.wait_listener(listener, timeout_ms),
            (None, Some(connection)) => self.provider.wait(connection, timeout_ms),
            (None, None) => Err(NetworkFailure::UnknownHandle),
        }
        .map_err(provider_failure)?;
        // Even a ready response must arrive before the deadline.
        self.time_left(expired)?;
        Ok(state.code())
    }

    fn close(&mut self, handle: u64) -> Result<u64, Flow> {
        let connection = self.connection(handle)?;
        self.handles.remove(&handle);
        self.provider.close(connection).map_err(provider_failure)?;
        Ok(0)
    }

    fn https_get(&mut self, url: &[u8], max: u64) -> Result<Vec<u8>, Flow> {
        if url.is_empty() || url.len() > 2_048 || url.contains(&0) {
            return Err(http_failure(network_io_ops::HTTP_INVALID_URL));
        }
        let url =
            std::str::from_utf8(url).map_err(|_| http_failure(network_io_ops::HTTP_INVALID_URL))?;
        if max == 0 || max > network_io_ops::MAX_CHUNK_BYTES {
            return Err(http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE));
        }
        let max = usize::try_from(max)
            .map_err(|_| http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE))?;
        let mut response = self
            .provider
            .https_get(url, max)
            .map_err(provider_http_failure)?;
        if response.len() > max {
            response.truncate(max);
            return Err(http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE));
        }
        self.charge(response.len())
            .map_err(|_| http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE))?;
        Ok(response)
    }

    fn https_get_redirect(
        &mut self,
        public_only: bool,
        url: &[u8],
        follow: u64,
        observe: bool,
        max: u64,
    ) -> Result<Vec<u8>, Flow> {
        if url.is_empty() || url.len() > 2_048 || url.contains(&0) {
            return Err(http_failure(network_io_ops::HTTP_INVALID_URL));
        }
        let url =
            std::str::from_utf8(url).map_err(|_| http_failure(network_io_ops::HTTP_INVALID_URL))?;
        let too_large = || http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE);
        if max == 0 || max > network_io_ops::MAX_CHUNK_BYTES {
            return Err(too_large());
        }
        let follow = usize::try_from(follow).map_err(|_| too_large())?;
        let response = if public_only {
            self.provider
                .https_get_public(url, follow, observe, max as usize)
        } else {
            self.provider
                .https_get_redirect(url, follow, observe, max as usize)
        }
        .map_err(provider_http_failure)?;
        if response.len() > max as usize {
            return Err(too_large());
        }
        self.charge(response.len()).map_err(|_| too_large())?;
        Ok(response)
    }

    fn https_post(&mut self, url: &[u8], body: &[u8], max: u64) -> Result<Vec<u8>, Flow> {
        if url.is_empty() || url.len() > 2_048 || url.contains(&0) {
            return Err(http_failure(network_io_ops::HTTP_INVALID_URL));
        }
        let url =
            std::str::from_utf8(url).map_err(|_| http_failure(network_io_ops::HTTP_INVALID_URL))?;
        if max == 0
            || max > network_io_ops::MAX_CHUNK_BYTES
            || body.len() > network_io_ops::MAX_CHUNK_BYTES as usize
        {
            return Err(http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE));
        }
        // Charge attempted outbound bytes before dispatch; failures do not refund.
        self.charge(body.len())
            .map_err(|_| http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE))?;
        let response = self
            .provider
            .https_post(url, body, max as usize)
            .map_err(provider_http_failure)?;
        if response.len() > max as usize {
            return Err(http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE));
        }
        self.charge(response.len())
            .map_err(|_| http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE))?;
        Ok(response)
    }
}

fn failure(code: u32) -> Flow {
    failure_in(network_io_ops::STATUS_DOMAIN, code)
}

fn service_failure(code: u32) -> Flow {
    failure_in(network_io_ops::SERVICE_STATUS_DOMAIN, code)
}

fn http_failure(code: u32) -> Flow {
    failure_in(network_io_ops::HTTP_STATUS_DOMAIN, code)
}

fn failure_in(domain: &'static str, code: u32) -> Flow {
    Flow::Failure(
        NormalizedStatus::try_new(
            domain,
            code,
            StatusClass::Adapter,
            Retryability::Known(false),
        )
        .expect("compiler-owned network status table is valid"),
    )
}

fn provider_failure(error: NetworkFailure) -> Flow {
    failure(error.status_code())
}

fn provider_service_failure(error: NetworkFailure) -> Flow {
    service_failure(error.status_code())
}

fn provider_http_failure(error: HttpFailure) -> Flow {
    http_failure(match error {
        HttpFailure::InvalidUrl => network_io_ops::HTTP_INVALID_URL,
        HttpFailure::InsecureScheme => network_io_ops::HTTP_INSECURE_SCHEME,
        HttpFailure::TransportFailed => network_io_ops::HTTP_TRANSPORT_FAILED,
        HttpFailure::ResponseTooLarge => network_io_ops::HTTP_RESPONSE_TOO_LARGE,
        HttpFailure::UnsupportedVersion => network_io_ops::HTTP_UNSUPPORTED_VERSION,
        HttpFailure::AuthorityDenied => network_io_ops::HTTP_AUTHORITY_DENIED,
    })
}

impl Evaluator<'_> {
    pub(super) fn evaluate_network_operation(
        &mut self,
        call: &ResolvedHostCommandCall,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        if call.args.len() != network_io_ops::arity(call.operation) {
            return Err(Flow::Guard("invalid network operation arity"));
        }
        // Arguments evaluate left to right before any host call.
        let mut values = Vec::with_capacity(call.args.len());
        for argument in &call.args {
            values.push(self.evaluate(argument, environment, depth)?);
        }
        let Some(input) = self.command_input.as_mut() else {
            return Err(Flow::Guard(
                "network operation reached an evaluator without a network provider",
            ));
        };
        let Some(network) = input.network.as_mut() else {
            return Err(failure(network_io_ops::AUTHORITY_DENIED));
        };
        match (call.operation, values.as_slice()) {
            (Operation::NetConnect, [Value::BorrowedSlice(host), Value::Usize(port)]) => {
                network.connect(host.bytes(), *port).map(Value::Usize)
            }
            (Operation::NetTlsConnect, [Value::BorrowedSlice(host), Value::Usize(port)]) => network
                .connect_with(host.bytes(), *port, true)
                .map(Value::Usize),
            (Operation::NetListen, [Value::BorrowedSlice(host), Value::Usize(port)]) => {
                network.listen(host.bytes(), *port).map(Value::Usize)
            }
            (Operation::NetAccept, [Value::Usize(listener)]) => {
                network.accept(*listener, false).map(Value::Usize)
            }
            (Operation::NetTlsAccept, [Value::Usize(listener)]) => {
                network.accept(*listener, true).map(Value::Usize)
            }
            (Operation::NetCloseListener, [Value::Usize(listener)]) => {
                network.close_listener(*listener).map(Value::Usize)
            }
            (Operation::NetSend, [Value::Usize(handle), Value::BorrowedSlice(bytes)]) => {
                network.send(*handle, bytes.bytes()).map(Value::Usize)
            }
            (Operation::NetRecv, [Value::Usize(handle), Value::Usize(max)]) => {
                let allocation = network
                    .received
                    .checked_add(1)
                    .ok_or_else(|| failure(network_io_ops::CAPACITY_EXCEEDED))?;
                let received = network.recv(*handle, *max)?;
                network.received = allocation;
                Ok(Value::Bytes(OwnedBytesValue {
                    allocation,
                    bytes: Arc::<[u8]>::from(received).into(),
                }))
            }
            (Operation::HttpsGet, [Value::BorrowedSlice(url), Value::Usize(max)]) => {
                let next_count = self
                    .next_byte_allocation
                    .checked_add(1)
                    .ok_or_else(|| http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE))?;
                if next_count > crate::byte_data_capacity::MAX_BYTES_COPY_SITES {
                    return Err(http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE));
                }
                let response = network.https_get(url.bytes(), *max)?;
                let length = u64::try_from(response.len())
                    .map_err(|_| http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE))?;
                let next_payload = self
                    .allocated_byte_payload
                    .checked_add(length)
                    .ok_or_else(|| http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE))?;
                if next_payload > crate::byte_data_capacity::MAX_OWNED_BYTE_PAYLOAD_BYTES {
                    return Err(http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE));
                }
                self.next_byte_allocation = next_count;
                self.allocated_byte_payload = next_payload;
                Ok(Value::Bytes(OwnedBytesValue {
                    allocation: next_count,
                    bytes: Arc::<[u8]>::from(response).into(),
                }))
            }
            (
                Operation::HttpsPost,
                [Value::BorrowedSlice(url), Value::BorrowedSlice(body), Value::Usize(max)],
            ) => {
                let next_count = self
                    .next_byte_allocation
                    .checked_add(1)
                    .ok_or_else(|| http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE))?;
                if next_count > crate::byte_data_capacity::MAX_BYTES_COPY_SITES {
                    return Err(http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE));
                }
                if self
                    .allocated_byte_payload
                    .checked_add(*max)
                    .is_none_or(|next| {
                        next > crate::byte_data_capacity::MAX_OWNED_BYTE_PAYLOAD_BYTES
                    })
                {
                    return Err(http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE));
                }
                let response = network.https_post(url.bytes(), body.bytes(), *max)?;
                let length = u64::try_from(response.len())
                    .map_err(|_| http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE))?;
                let next_payload = self
                    .allocated_byte_payload
                    .checked_add(length)
                    .ok_or_else(|| http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE))?;
                if next_payload > crate::byte_data_capacity::MAX_OWNED_BYTE_PAYLOAD_BYTES {
                    return Err(http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE));
                }
                self.next_byte_allocation = next_count;
                self.allocated_byte_payload = next_payload;
                Ok(Value::Bytes(OwnedBytesValue {
                    allocation: next_count,
                    bytes: Arc::<[u8]>::from(response).into(),
                }))
            }
            (
                Operation::HttpsGetRedirect | Operation::HttpsGetPublic,
                [Value::BorrowedSlice(url), Value::Usize(follow), Value::Bool(observe), Value::Usize(max)],
            ) => {
                let too_large = || http_failure(network_io_ops::HTTP_RESPONSE_TOO_LARGE);
                let fits = |length: u64| {
                    self.allocated_byte_payload
                        .checked_add(length)
                        .filter(|next| {
                            *next <= crate::byte_data_capacity::MAX_OWNED_BYTE_PAYLOAD_BYTES
                        })
                };
                // Reserve the site and the largest payload before any request.
                let next_count = self
                    .next_byte_allocation
                    .checked_add(1)
                    .filter(|next| *next <= crate::byte_data_capacity::MAX_BYTES_COPY_SITES)
                    .ok_or_else(too_large)?;
                fits(*max).ok_or_else(too_large)?;
                let response = network.https_get_redirect(
                    call.operation == Operation::HttpsGetPublic,
                    url.bytes(),
                    *follow,
                    *observe,
                    *max,
                )?;
                let next_payload = fits(response.len() as u64).ok_or_else(too_large)?;
                self.next_byte_allocation = next_count;
                self.allocated_byte_payload = next_payload;
                Ok(Value::Bytes(OwnedBytesValue {
                    allocation: next_count,
                    bytes: Arc::<[u8]>::from(response).into(),
                }))
            }
            (Operation::NetStreamStdout, [Value::Usize(handle), Value::Usize(max)]) => {
                let received = network.recv(*handle, *max)?;
                let stdout_length = self.stdout_transcript.as_ref().map_or(0, Vec::len);
                let stderr_length = self.stderr_transcript.as_ref().map_or(0, Vec::len);
                let combined = stdout_length
                    .checked_add(stderr_length)
                    .and_then(|length| length.checked_add(received.len()))
                    .ok_or(Flow::Guard("command transcript length overflowed"))?;
                if combined > crate::command_io_ops::MAX_OUTPUT_BYTES as usize {
                    return Err(failure(network_io_ops::CAPACITY_EXCEEDED));
                }
                self.stdout_transcript
                    .as_mut()
                    .ok_or(Flow::Guard(
                        "net_stream_stdout reached an evaluator without command output",
                    ))?
                    .extend_from_slice(&received);
                Ok(Value::Usize(received.len() as u64))
            }
            (Operation::NetWait, [Value::Usize(handle), Value::Usize(timeout_ms)]) => {
                network.wait(*handle, *timeout_ms).map(Value::Usize)
            }
            (Operation::NetClose, [Value::Usize(handle)]) => {
                network.close(*handle).map(Value::Usize)
            }
            _ => Err(Flow::Guard("ill-typed network operation operand")),
        }
    }
}

#[cfg(test)]
mod received_identity_tests {
    use super::{is_received_identity, RECEIVED_BASE};

    #[test]
    fn received_ids_exclude_unallocated_gaps_and_future_ids() {
        let last = RECEIVED_BASE + 2;
        assert!(!is_received_identity(0, last));
        assert!(!is_received_identity(1, last));
        assert!(!is_received_identity(RECEIVED_BASE, last));
        assert!(is_received_identity(RECEIVED_BASE + 1, last));
        assert!(is_received_identity(last, last));
        assert!(!is_received_identity(last + 1, last));
    }
}
