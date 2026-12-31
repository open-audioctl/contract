//! OS- and runtime-agnostic transport traits for `open-audioctl` device drivers.
//!
//! Vendor driver libraries depend on these traits instead of Linux-specific crates (`bluer`,
//! `hidapi`, `nusb`, `reqwest`) so the protocol implementation can be reused on any OS and
//! verified deterministically with [`mock`] transports.

use std::fmt;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

pub mod hid;
pub mod proxy;

#[cfg(any(test, feature = "test-util"))]
pub mod mock;

/// Boxed `Send` future alias used by dyn-compatible async transport traits.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Error returned by transport operations.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TransportError {
    /// Target device or endpoint was not found.
    NotFound(String),
    /// Missing OS permissions (e.g. missing `udev` `uaccess` rule on `/dev/hidraw*`).
    PermissionDenied(String),
    /// Transport connection dropped or closed by peer.
    Disconnected(String),
    /// Operation exceeded its timeout.
    Timeout(String),
    /// Operation was cancelled by caller.
    Cancelled(String),
    /// Underlying I/O or OS error.
    Io(String),
    /// Transport-level framing or HTTP protocol error.
    Protocol(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(m) => write!(f, "transport not found: {m}"),
            Self::PermissionDenied(m) => write!(f, "transport permission denied: {m}"),
            Self::Disconnected(m) => write!(f, "transport disconnected: {m}"),
            Self::Timeout(m) => write!(f, "transport timeout: {m}"),
            Self::Cancelled(m) => write!(f, "transport cancelled: {m}"),
            Self::Io(m) => write!(f, "transport i/o error: {m}"),
            Self::Protocol(m) => write!(f, "transport protocol error: {m}"),
        }
    }
}

impl std::error::Error for TransportError {}

/// Monotonic clock and async sleep abstraction so protocol crates stay runtime-agnostic.
pub trait Clock: Send + Sync {
    /// Return the current monotonic instant.
    fn now(&self) -> Instant;

    /// Asynchronously sleep for `duration`.
    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()>;
}

/// Bidirectional byte stream (Bluetooth Classic RFCOMM, SPP, or serial link).
pub trait ByteStream: Send {
    /// Read up to `buf.len()` bytes; `Ok(0)` indicates EOF.
    fn read<'a>(&'a mut self, buf: &'a mut [u8]) -> BoxFuture<'a, Result<usize, TransportError>>;

    /// Read up to `buf.len()` bytes within `timeout`, distinguishing `Ok(0)` EOF from
    /// [`TransportError::Timeout`].
    fn read_timeout<'a>(
        &'a mut self,
        buf: &'a mut [u8],
        timeout: Duration,
    ) -> BoxFuture<'a, Result<usize, TransportError>>;

    /// Write all bytes in `data`.
    fn write_all<'a>(&'a mut self, data: &'a [u8]) -> BoxFuture<'a, Result<(), TransportError>>;

    /// Flush buffered outbound bytes.
    fn flush(&mut self) -> BoxFuture<'_, Result<(), TransportError>>;
}

impl ByteStream for Box<dyn ByteStream> {
    fn read<'a>(&'a mut self, buf: &'a mut [u8]) -> BoxFuture<'a, Result<usize, TransportError>> {
        self.as_mut().read(buf)
    }

    fn read_timeout<'a>(
        &'a mut self,
        buf: &'a mut [u8],
        timeout: Duration,
    ) -> BoxFuture<'a, Result<usize, TransportError>> {
        self.as_mut().read_timeout(buf, timeout)
    }

    fn write_all<'a>(&'a mut self, data: &'a [u8]) -> BoxFuture<'a, Result<(), TransportError>> {
        self.as_mut().write_all(data)
    }

    fn flush(&mut self) -> BoxFuture<'_, Result<(), TransportError>> {
        self.as_mut().flush()
    }
}

/// Read exactly `buf.len()` bytes from `stream` before `deadline` according to `clock`.
///
/// # Errors
///
/// Returns [`TransportError::Disconnected`] on premature EOF, [`TransportError::Timeout`] if
/// `deadline` expires, or any underlying transport I/O error.
pub async fn read_exact_until<S: ByteStream + ?Sized>(
    stream: &mut S,
    clock: &dyn Clock,
    buf: &mut [u8],
    deadline: Instant,
) -> Result<(), TransportError> {
    let mut offset = 0;
    while offset < buf.len() {
        let now = clock.now();
        let Some(remaining) = deadline.checked_duration_since(now) else {
            return Err(TransportError::Timeout("read deadline exceeded".to_owned()));
        };
        if remaining.is_zero() {
            return Err(TransportError::Timeout("read deadline exceeded".to_owned()));
        }
        let n = stream.read_timeout(&mut buf[offset..], remaining).await?;
        if n == 0 {
            return Err(TransportError::Disconnected(
                "unexpected eof on byte stream".to_owned(),
            ));
        }
        offset += n;
    }
    Ok(())
}

/// Connector opening Bluetooth Classic RFCOMM / SPP channels.
pub trait RfcommConnector: Send + Sync {
    /// Resolve the RFCOMM channel number advertised for `service_uuid` on `address` via SDP.
    fn resolve_channel<'a>(
        &'a self,
        address: &'a str,
        service_uuid: &'a str,
    ) -> BoxFuture<'a, Result<u8, TransportError>>;

    /// Connect to `address` on RFCOMM `channel`.
    fn connect<'a>(
        &'a self,
        address: &'a str,
        channel: u8,
    ) -> BoxFuture<'a, Result<Box<dyn ByteStream>, TransportError>>;
}

/// Write acknowledgment mode for BLE GATT characteristics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BleWriteMode {
    /// Write with GATT response.
    WithResponse,
    /// Write without response (command).
    WithoutResponse,
}

/// Bluetooth Low Energy GATT transport.
pub trait BleGattTransport: Send {
    /// Subscribe to notifications/indications on `char_uuid` before issuing the first write.
    fn subscribe<'a>(&'a mut self, char_uuid: &'a str)
    -> BoxFuture<'a, Result<(), TransportError>>;

    /// Read characteristic bytes by UUID string.
    fn read_char<'a>(
        &'a mut self,
        char_uuid: &'a str,
    ) -> BoxFuture<'a, Result<Vec<u8>, TransportError>>;

    /// Write bytes to a characteristic by UUID string.
    fn write_char<'a>(
        &'a mut self,
        char_uuid: &'a str,
        data: &'a [u8],
        mode: BleWriteMode,
    ) -> BoxFuture<'a, Result<(), TransportError>>;

    /// Wait for the next notification payload on `char_uuid` within `timeout`.
    fn next_notification<'a>(
        &'a mut self,
        char_uuid: &'a str,
        timeout: Duration,
    ) -> BoxFuture<'a, Result<Vec<u8>, TransportError>>;
}

/// Packet-oriented Bluetooth ATT channel (e.g., ATT over BR/EDR L2CAP SEQPACKET).
pub trait AttChannel: Send {
    /// Send one ATT PDU packet.
    fn send<'a>(&'a mut self, payload: &'a [u8]) -> BoxFuture<'a, Result<(), TransportError>>;

    /// Receive the next ATT PDU packet within `timeout`.
    fn recv(&mut self, timeout: Duration) -> BoxFuture<'_, Result<Vec<u8>, TransportError>>;
}

/// Connector opening packet-oriented ATT channels.
pub trait AttConnector: Send + Sync {
    /// Connect an ATT channel to `address` on L2CAP `psm` (e.g. `31`).
    fn connect<'a>(
        &'a self,
        address: &'a str,
        psm: u16,
    ) -> BoxFuture<'a, Result<Box<dyn AttChannel>, TransportError>>;
}

/// USB HID transport (wireless dongles, gaming headsets, HID-controlled USB microphones).
pub trait HidTransport: Send {
    /// Send an output report (byte 0 is report ID).
    fn write_report<'a>(
        &'a mut self,
        report: &'a [u8],
    ) -> BoxFuture<'a, Result<usize, TransportError>>;

    /// Read an input report within `timeout`.
    fn read_report<'a>(
        &'a mut self,
        buf: &'a mut [u8],
        timeout: Duration,
    ) -> BoxFuture<'a, Result<usize, TransportError>>;

    /// Send a HID feature report.
    fn send_feature_report<'a>(
        &'a mut self,
        report: &'a [u8],
    ) -> BoxFuture<'a, Result<(), TransportError>>;

    /// Read a HID feature report (`buf[0]` holds report ID on input).
    fn get_feature_report<'a>(
        &'a mut self,
        buf: &'a mut [u8],
    ) -> BoxFuture<'a, Result<usize, TransportError>>;

    /// Read a HID input report by report ID (`buf[0]` holds report ID on input).
    fn get_input_report<'a>(
        &'a mut self,
        buf: &'a mut [u8],
    ) -> BoxFuture<'a, Result<usize, TransportError>>;
}

impl HidTransport for Box<dyn HidTransport> {
    fn write_report<'a>(
        &'a mut self,
        report: &'a [u8],
    ) -> BoxFuture<'a, Result<usize, TransportError>> {
        self.as_mut().write_report(report)
    }

    fn read_report<'a>(
        &'a mut self,
        buf: &'a mut [u8],
        timeout: Duration,
    ) -> BoxFuture<'a, Result<usize, TransportError>> {
        self.as_mut().read_report(buf, timeout)
    }

    fn send_feature_report<'a>(
        &'a mut self,
        report: &'a [u8],
    ) -> BoxFuture<'a, Result<(), TransportError>> {
        self.as_mut().send_feature_report(report)
    }

    fn get_feature_report<'a>(
        &'a mut self,
        buf: &'a mut [u8],
    ) -> BoxFuture<'a, Result<usize, TransportError>> {
        self.as_mut().get_feature_report(buf)
    }

    fn get_input_report<'a>(
        &'a mut self,
        buf: &'a mut [u8],
    ) -> BoxFuture<'a, Result<usize, TransportError>> {
        self.as_mut().get_input_report(buf)
    }
}

/// USB control transfer setup packet parameters (for UAC2 microphones, DACs, DFU).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsbControlSetup {
    /// USB `bmRequestType`.
    pub request_type: u8,
    /// USB `bRequest`.
    pub request: u8,
    /// USB `wValue`.
    pub value: u16,
    /// USB `wIndex`.
    pub index: u16,
}

/// Raw USB control transfer transport (UAC2 mixers, microphones, DFU bootloaders).
pub trait UsbControlTransport: Send {
    /// Perform a control IN transfer into `buf`, returning byte count read.
    fn control_in<'a>(
        &'a mut self,
        setup: UsbControlSetup,
        buf: &'a mut [u8],
        timeout: Duration,
    ) -> BoxFuture<'a, Result<usize, TransportError>>;

    /// Perform a control OUT transfer carrying `data`.
    fn control_out<'a>(
        &'a mut self,
        setup: UsbControlSetup,
        data: &'a [u8],
        timeout: Duration,
    ) -> BoxFuture<'a, Result<usize, TransportError>>;
}

/// HTTP method supported by [`HttpClient`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum HttpMethod {
    /// HTTP `GET`.
    #[default]
    Get,
    /// HTTP `HEAD` (e.g. redirect inspection without body download).
    Head,
}

/// HTTP redirect handling policy for [`HttpRequest`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum HttpRedirectPolicy {
    /// Follow up to a bounded number of redirects.
    #[default]
    Follow,
    /// Do not follow redirects automatically; return the `3xx` response directly.
    None,
}

/// Progress callback invoked during streaming HTTP downloads (`(downloaded_bytes, total_bytes)`).
pub type HttpProgressCallback = Arc<dyn Fn(u64, Option<u64>) + Send + Sync>;

/// HTTP request descriptor for cloud firmware and voice-pack downloads.
///
/// [`fmt::Debug`] redacts sensitive header values and URL/proxy credentials.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// HTTP method (`GET` or `HEAD`).
    pub method: HttpMethod,
    /// Target HTTPS URL.
    pub url: String,
    /// Request headers (`(name, value)` pairs).
    pub headers: Vec<(String, String)>,
    /// Optional proxy URL (`http://`, `socks5://`, `socks5h://`).
    pub proxy: Option<String>,
    /// Optional timeout override.
    pub timeout: Option<Duration>,
    /// Redirect policy.
    pub redirect: HttpRedirectPolicy,
    /// Optional maximum response body length in bytes.
    pub max_bytes: Option<u64>,
}

impl HttpRequest {
    /// Create a default `GET` request for `url`.
    #[must_use]
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: HttpMethod::Get,
            url: url.into(),
            headers: Vec::new(),
            proxy: None,
            timeout: None,
            redirect: HttpRedirectPolicy::Follow,
            max_bytes: None,
        }
    }

    /// Create a `HEAD` request with redirects disabled for redirect-target inspection.
    #[must_use]
    pub fn head_no_redirect(url: impl Into<String>) -> Self {
        Self {
            method: HttpMethod::Head,
            url: url.into(),
            headers: Vec::new(),
            proxy: None,
            timeout: None,
            redirect: HttpRedirectPolicy::None,
            max_bytes: None,
        }
    }
}

impl fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redacted_headers: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(k, v)| {
                let sensitive = k.eq_ignore_ascii_case("authorization")
                    || k.eq_ignore_ascii_case("proxy-authorization")
                    || k.eq_ignore_ascii_case("cookie")
                    || k.eq_ignore_ascii_case("x-api-key");
                (
                    k.as_str(),
                    if sensitive { "[redacted]" } else { v.as_str() },
                )
            })
            .collect();
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &redact_url_userinfo(&self.url))
            .field("headers", &redacted_headers)
            .field("proxy", &self.proxy.as_deref().map(redact_url_userinfo))
            .field("timeout", &self.timeout)
            .field("redirect", &self.redirect)
            .field("max_bytes", &self.max_bytes)
            .finish()
    }
}

/// Strip userinfo (`user:pass@`) from a URL string for safe diagnostics.
#[must_use]
pub fn redact_url_userinfo(raw: &str) -> String {
    proxy::redact_authority_userinfo(raw).unwrap_or_else(|| raw.to_owned())
}

/// HTTP response payload.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// HTTP status code (`200`, `206`, `302`, `401`, …).
    pub status: u16,
    /// Response headers (`(lowercase_name, value)`).
    pub headers: Vec<(String, String)>,
    /// Raw response body bytes.
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// Case-insensitive header lookup.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

impl fmt::Debug for HttpResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpResponse")
            .field("status", &self.status)
            .field("headers_count", &self.headers.len())
            .field("body_len", &self.body.len())
            .finish()
    }
}

/// HTTP client trait for vendor cloud firmware and language catalog fetches.
pub trait HttpClient: Send + Sync {
    /// Execute an HTTP request with optional streaming cancellation and progress reporting.
    fn send<'a>(
        &'a self,
        request: &'a HttpRequest,
        cancel: Option<&'a AtomicBool>,
        on_progress: Option<HttpProgressCallback>,
    ) -> BoxFuture<'a, Result<HttpResponse, TransportError>>;

    /// Convenience helper executing a request without cancellation or progress callbacks.
    fn get<'a>(
        &'a self,
        request: &'a HttpRequest,
    ) -> BoxFuture<'a, Result<HttpResponse, TransportError>> {
        self.send(request, None, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxed_transports_satisfy_generic_transport_bounds() {
        fn accepts_stream<T: ByteStream>() {}
        fn accepts_hid<T: HidTransport>() {}

        accepts_stream::<Box<dyn ByteStream>>();
        accepts_hid::<Box<dyn HidTransport>>();
    }

    #[test]
    fn http_request_debug_redacts_secrets_and_userinfo() {
        let mut req = HttpRequest::get("https://user:secret@example.com/fw.bin");
        req.proxy = Some("http://proxyuser:proxypass@127.0.0.1:8080".to_owned());
        req.headers
            .push(("Authorization".to_owned(), "Digest response=abc".to_owned()));
        req.headers
            .push(("User-Agent".to_owned(), "open-audioctl/1.0".to_owned()));
        let dbg = format!("{req:?}");
        assert!(!dbg.contains("secret"));
        assert!(!dbg.contains("proxypass"));
        assert!(!dbg.contains("Digest response=abc"));
        assert!(dbg.contains("open-audioctl/1.0"));
    }
}
