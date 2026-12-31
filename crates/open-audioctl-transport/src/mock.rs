//! Deterministic mock transports for hardware-free driver unit and conformance tests.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::{
    AttChannel, AttConnector, BleGattTransport, BleWriteMode, BoxFuture, ByteStream, Clock,
    HidTransport, HttpClient, HttpProgressCallback, HttpRequest, HttpResponse, RfcommConnector,
    TransportError, UsbControlSetup, UsbControlTransport,
};

/// Deterministic fake [`Clock`] advancing strictly on [`Clock::sleep`] or [`Self::advance`].
#[derive(Debug)]
pub struct MockClock {
    base: Instant,
    elapsed: Mutex<Duration>,
}

impl Default for MockClock {
    fn default() -> Self {
        Self::new()
    }
}

impl MockClock {
    /// Create a mock clock anchored at the current instant with zero simulated elapsed time.
    #[must_use]
    pub fn new() -> Self {
        Self {
            base: Instant::now(),
            elapsed: Mutex::new(Duration::ZERO),
        }
    }

    /// Manually advance the simulated clock by `delta`.
    pub fn advance(&self, delta: Duration) {
        if let Ok(mut guard) = self.elapsed.lock() {
            *guard = guard.saturating_add(delta);
        }
    }

    /// Total simulated elapsed time.
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.elapsed.lock().map_or(Duration::ZERO, |g| *g)
    }
}

impl Clock for MockClock {
    fn now(&self) -> Instant {
        self.base + self.elapsed()
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()> {
        self.advance(duration);
        Box::pin(async {})
    }
}

/// Scripted in-memory [`ByteStream`] recording every written chunk and replaying queued reads.
#[derive(Debug, Default)]
pub struct MockByteStream {
    inbound: VecDeque<Result<Vec<u8>, TransportError>>,
    outbound: Vec<Vec<u8>>,
}

impl MockByteStream {
    /// Create a mock stream preloaded with inbound response chunks.
    #[must_use]
    pub fn with_inbound(chunks: impl IntoIterator<Item = Vec<u8>>) -> Self {
        Self {
            inbound: chunks.into_iter().map(Ok).collect(),
            outbound: Vec::new(),
        }
    }

    /// Push another inbound chunk to be returned by subsequent reads.
    pub fn push_inbound(&mut self, chunk: Vec<u8>) {
        self.inbound.push_back(Ok(chunk));
    }

    /// Push a scripted transport error (e.g. [`TransportError::Timeout`]) for the next read.
    pub fn push_error(&mut self, err: TransportError) {
        self.inbound.push_back(Err(err));
    }

    /// Inspect all outbound frames written by the driver.
    #[must_use]
    pub fn written(&self) -> &[Vec<u8>] {
        &self.outbound
    }
}

impl ByteStream for MockByteStream {
    fn read<'a>(&'a mut self, buf: &'a mut [u8]) -> BoxFuture<'a, Result<usize, TransportError>> {
        Box::pin(async move {
            let Some(next) = self.inbound.pop_front() else {
                return Ok(0);
            };
            let mut front = next?;
            let take = buf.len().min(front.len());
            buf[..take].copy_from_slice(&front[..take]);
            if take < front.len() {
                let rest = front.split_off(take);
                self.inbound.push_front(Ok(rest));
            }
            Ok(take)
        })
    }

    fn read_timeout<'a>(
        &'a mut self,
        buf: &'a mut [u8],
        _timeout: Duration,
    ) -> BoxFuture<'a, Result<usize, TransportError>> {
        self.read(buf)
    }

    fn write_all<'a>(&'a mut self, data: &'a [u8]) -> BoxFuture<'a, Result<(), TransportError>> {
        Box::pin(async move {
            self.outbound.push(data.to_vec());
            Ok(())
        })
    }

    fn flush(&mut self) -> BoxFuture<'_, Result<(), TransportError>> {
        Box::pin(async { Ok(()) })
    }
}

/// Scripted [`RfcommConnector`] returning pre-queued [`MockByteStream`] instances.
#[derive(Debug, Default)]
pub struct MockRfcommConnector {
    channels: BTreeMap<String, u8>,
    streams: Mutex<VecDeque<MockByteStream>>,
}

impl MockRfcommConnector {
    /// Register an SDP UUID-to-channel mapping.
    pub fn register_channel(&mut self, uuid: impl Into<String>, channel: u8) {
        self.channels
            .insert(uuid.into().to_ascii_lowercase(), channel);
    }

    /// Queue a [`MockByteStream`] returned on the next [`RfcommConnector::connect`].
    pub fn push_stream(&mut self, stream: MockByteStream) {
        if let Ok(mut guard) = self.streams.lock() {
            guard.push_back(stream);
        }
    }
}

impl RfcommConnector for MockRfcommConnector {
    fn resolve_channel<'a>(
        &'a self,
        _address: &'a str,
        service_uuid: &'a str,
    ) -> BoxFuture<'a, Result<u8, TransportError>> {
        let key = service_uuid.to_ascii_lowercase();
        let res = self.channels.get(&key).copied().ok_or_else(|| {
            TransportError::NotFound(format!("unknown service uuid {service_uuid}"))
        });
        Box::pin(async move { res })
    }

    fn connect<'a>(
        &'a self,
        _address: &'a str,
        _channel: u8,
    ) -> BoxFuture<'a, Result<Box<dyn ByteStream>, TransportError>> {
        let res = self
            .streams
            .lock()
            .ok()
            .and_then(|mut g| g.pop_front())
            .map(|s| Box::new(s) as Box<dyn ByteStream>)
            .ok_or_else(|| TransportError::Disconnected("no queued mock rfcomm stream".to_owned()));
        Box::pin(async move { res })
    }
}

/// Scripted in-memory [`HidTransport`].
#[derive(Debug, Default)]
pub struct MockHidTransport {
    reports_in: VecDeque<Vec<u8>>,
    input_reports_by_id: VecDeque<Vec<u8>>,
    reports_out: Vec<Vec<u8>>,
}

impl MockHidTransport {
    /// Queue a report response for `read_report` / `get_feature_report`.
    pub fn push_in(&mut self, report: Vec<u8>) {
        self.reports_in.push_back(report);
    }

    /// Queue a response for `get_input_report`.
    pub fn push_input_report(&mut self, report: Vec<u8>) {
        self.input_reports_by_id.push_back(report);
    }

    /// Inspect written output/feature reports.
    #[must_use]
    pub fn written(&self) -> &[Vec<u8>] {
        &self.reports_out
    }
}

impl HidTransport for MockHidTransport {
    fn write_report<'a>(
        &'a mut self,
        report: &'a [u8],
    ) -> BoxFuture<'a, Result<usize, TransportError>> {
        Box::pin(async move {
            self.reports_out.push(report.to_vec());
            Ok(report.len())
        })
    }

    fn read_report<'a>(
        &'a mut self,
        buf: &'a mut [u8],
        _timeout: Duration,
    ) -> BoxFuture<'a, Result<usize, TransportError>> {
        Box::pin(async move {
            let Some(next) = self.reports_in.pop_front() else {
                return Err(TransportError::Timeout("no queued hid report".to_owned()));
            };
            let take = buf.len().min(next.len());
            buf[..take].copy_from_slice(&next[..take]);
            Ok(take)
        })
    }

    fn send_feature_report<'a>(
        &'a mut self,
        report: &'a [u8],
    ) -> BoxFuture<'a, Result<(), TransportError>> {
        Box::pin(async move {
            self.reports_out.push(report.to_vec());
            Ok(())
        })
    }

    fn get_feature_report<'a>(
        &'a mut self,
        buf: &'a mut [u8],
    ) -> BoxFuture<'a, Result<usize, TransportError>> {
        Box::pin(async move {
            let Some(next) = self.reports_in.pop_front() else {
                return Err(TransportError::Timeout(
                    "no queued hid feature report".to_owned(),
                ));
            };
            let take = buf.len().min(next.len());
            buf[..take].copy_from_slice(&next[..take]);
            Ok(take)
        })
    }

    fn get_input_report<'a>(
        &'a mut self,
        buf: &'a mut [u8],
    ) -> BoxFuture<'a, Result<usize, TransportError>> {
        Box::pin(async move {
            let Some(next) = self.input_reports_by_id.pop_front() else {
                return Err(TransportError::Timeout(
                    "no queued hid input report".to_owned(),
                ));
            };
            let take = buf.len().min(next.len());
            buf[..take].copy_from_slice(&next[..take]);
            Ok(take)
        })
    }
}

/// Scripted in-memory [`BleGattTransport`].
#[derive(Debug, Default)]
pub struct MockBleGattTransport {
    subscribed: Vec<String>,
    reads: VecDeque<Vec<u8>>,
    notifications: VecDeque<Vec<u8>>,
    writes: Vec<(String, Vec<u8>, BleWriteMode)>,
}

impl MockBleGattTransport {
    /// Queue a notification payload.
    pub fn push_notification(&mut self, payload: Vec<u8>) {
        self.notifications.push_back(payload);
    }

    /// Queue a characteristic read payload.
    pub fn push_read(&mut self, payload: Vec<u8>) {
        self.reads.push_back(payload);
    }

    /// Inspect subscribed characteristic UUIDs.
    #[must_use]
    pub fn subscribed(&self) -> &[String] {
        &self.subscribed
    }

    /// Inspect recorded characteristic writes.
    #[must_use]
    pub fn writes(&self) -> &[(String, Vec<u8>, BleWriteMode)] {
        &self.writes
    }
}

impl BleGattTransport for MockBleGattTransport {
    fn subscribe<'a>(
        &'a mut self,
        char_uuid: &'a str,
    ) -> BoxFuture<'a, Result<(), TransportError>> {
        Box::pin(async move {
            self.subscribed.push(char_uuid.to_owned());
            Ok(())
        })
    }

    fn read_char<'a>(
        &'a mut self,
        _char_uuid: &'a str,
    ) -> BoxFuture<'a, Result<Vec<u8>, TransportError>> {
        Box::pin(async move {
            self.reads
                .pop_front()
                .ok_or_else(|| TransportError::Timeout("no queued ble read".to_owned()))
        })
    }

    fn write_char<'a>(
        &'a mut self,
        char_uuid: &'a str,
        data: &'a [u8],
        mode: BleWriteMode,
    ) -> BoxFuture<'a, Result<(), TransportError>> {
        Box::pin(async move {
            self.writes
                .push((char_uuid.to_owned(), data.to_vec(), mode));
            Ok(())
        })
    }

    fn next_notification<'a>(
        &'a mut self,
        _char_uuid: &'a str,
        _timeout: Duration,
    ) -> BoxFuture<'a, Result<Vec<u8>, TransportError>> {
        Box::pin(async move {
            self.notifications
                .pop_front()
                .ok_or_else(|| TransportError::Timeout("no queued ble notification".to_owned()))
        })
    }
}

/// Scripted in-memory [`AttChannel`].
#[derive(Debug, Default)]
pub struct MockAttChannel {
    inbound: VecDeque<Vec<u8>>,
    outbound: Vec<Vec<u8>>,
}

impl MockAttChannel {
    /// Queue an inbound ATT PDU response.
    pub fn push_inbound(&mut self, pdu: Vec<u8>) {
        self.inbound.push_back(pdu);
    }

    /// Inspect outbound ATT PDUs.
    #[must_use]
    pub fn outbound(&self) -> &[Vec<u8>] {
        &self.outbound
    }
}

impl AttChannel for MockAttChannel {
    fn send<'a>(&'a mut self, payload: &'a [u8]) -> BoxFuture<'a, Result<(), TransportError>> {
        Box::pin(async move {
            self.outbound.push(payload.to_vec());
            Ok(())
        })
    }

    fn recv(&mut self, _timeout: Duration) -> BoxFuture<'_, Result<Vec<u8>, TransportError>> {
        Box::pin(async move {
            self.inbound
                .pop_front()
                .ok_or_else(|| TransportError::Timeout("no queued att pdu".to_owned()))
        })
    }
}

/// Scripted [`AttConnector`] returning queued [`MockAttChannel`] instances.
#[derive(Debug, Default)]
pub struct MockAttConnector {
    channels: Mutex<VecDeque<MockAttChannel>>,
}

impl MockAttConnector {
    /// Queue a mock ATT channel for the next connection.
    pub fn push_channel(&mut self, channel: MockAttChannel) {
        if let Ok(mut guard) = self.channels.lock() {
            guard.push_back(channel);
        }
    }
}

impl AttConnector for MockAttConnector {
    fn connect<'a>(
        &'a self,
        _address: &'a str,
        _psm: u16,
    ) -> BoxFuture<'a, Result<Box<dyn AttChannel>, TransportError>> {
        let res = self
            .channels
            .lock()
            .ok()
            .and_then(|mut g| g.pop_front())
            .map(|c| Box::new(c) as Box<dyn AttChannel>)
            .ok_or_else(|| TransportError::Disconnected("no queued mock att channel".to_owned()));
        Box::pin(async move { res })
    }
}

/// Scripted in-memory [`UsbControlTransport`].
#[derive(Debug, Default)]
pub struct MockUsbControlTransport {
    in_responses: VecDeque<Vec<u8>>,
    out_transfers: Vec<(UsbControlSetup, Vec<u8>)>,
}

impl MockUsbControlTransport {
    /// Queue a control IN payload.
    pub fn push_in(&mut self, data: Vec<u8>) {
        self.in_responses.push_back(data);
    }

    /// Inspect recorded control OUT transfers.
    #[must_use]
    pub fn out_transfers(&self) -> &[(UsbControlSetup, Vec<u8>)] {
        &self.out_transfers
    }
}

impl UsbControlTransport for MockUsbControlTransport {
    fn control_in<'a>(
        &'a mut self,
        _setup: UsbControlSetup,
        buf: &'a mut [u8],
        _timeout: Duration,
    ) -> BoxFuture<'a, Result<usize, TransportError>> {
        Box::pin(async move {
            let Some(next) = self.in_responses.pop_front() else {
                return Err(TransportError::Timeout(
                    "no queued usb control response".to_owned(),
                ));
            };
            let take = buf.len().min(next.len());
            buf[..take].copy_from_slice(&next[..take]);
            Ok(take)
        })
    }

    fn control_out<'a>(
        &'a mut self,
        setup: UsbControlSetup,
        data: &'a [u8],
        _timeout: Duration,
    ) -> BoxFuture<'a, Result<usize, TransportError>> {
        Box::pin(async move {
            self.out_transfers.push((setup, data.to_vec()));
            Ok(data.len())
        })
    }
}

/// Static URL-to-response [`HttpClient`] for offline firmware tests.
#[derive(Debug, Default)]
pub struct MockHttpClient {
    responses: Vec<(String, HttpResponse)>,
}

impl MockHttpClient {
    /// Register an exact-URL response fixture.
    pub fn register(&mut self, url: impl Into<String>, response: HttpResponse) {
        self.responses.push((url.into(), response));
    }
}

impl HttpClient for MockHttpClient {
    fn send<'a>(
        &'a self,
        request: &'a HttpRequest,
        cancel: Option<&'a AtomicBool>,
        on_progress: Option<HttpProgressCallback>,
    ) -> BoxFuture<'a, Result<HttpResponse, TransportError>> {
        Box::pin(async move {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err(TransportError::Cancelled(
                    "http request cancelled".to_owned(),
                ));
            }
            let resp = self
                .responses
                .iter()
                .find(|(u, _)| u == &request.url)
                .map(|(_, resp)| resp.clone())
                .ok_or_else(|| TransportError::NotFound(format!("no mock for {}", request.url)))?;
            if let Some(limit) = request.max_bytes
                && (resp.body.len() as u64) > limit
            {
                return Err(TransportError::Protocol(format!(
                    "response exceeds max_bytes limit ({} > {limit})",
                    resp.body.len()
                )));
            }
            if let Some(cb) = on_progress {
                let len = resp.body.len() as u64;
                cb(len, Some(len));
            }
            Ok(resp)
        })
    }
}
