//! Core object-safe Rust traits implemented by every `open-audioctl` vendor driver.

use std::fmt;
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::control::{ActionInput, ControlValue};
use crate::device::{
    DeviceDescriptor, DeviceKind, DeviceSnapshot, Metric, SectionSnapshot, Snapshot,
};
use crate::locale::Locale;
use crate::rpc::RpcEvent;

/// Offline model information advertised by a driver in its model catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DriverModelSummary {
    /// Driver identifier from the driver's manifest.
    pub driver_id: String,
    /// Device vendor name.
    pub vendor: String,
    /// Stable model identifier within this driver.
    pub slug: String,
    /// Human-readable model name.
    pub display_name: String,
    /// Device category.
    pub kind: DeviceKind,
    /// Transport identifiers supported by this model.
    pub transports: Vec<String>,
    /// Whether this model supports offline mode command generation.
    pub supports_mode_dry_run: bool,
    /// Mode identifiers accepted by the offline mode command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<String>,
    /// Optional explanation of model capabilities or limitations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Boxed `Send` future alias used by dyn-compatible async driver traits.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Explicit confirmation state for disruptive or destructive writes and actions.
///
/// Serializes on the wire as a JSON boolean (`true` = [`Self::Confirmed`], `false` = [`Self::Unconfirmed`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Confirmation {
    /// Caller has not explicitly confirmed a gated operation (default).
    #[default]
    Unconfirmed,
    /// Caller has obtained explicit confirmation for a gated operation.
    Confirmed,
}

impl Confirmation {
    /// Returns `true` when explicitly confirmed.
    #[must_use]
    pub const fn is_confirmed(self) -> bool {
        matches!(self, Self::Confirmed)
    }
}

impl Serialize for Confirmation {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(self.is_confirmed())
    }
}

impl<'de> Deserialize<'de> for Confirmation {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? {
            Ok(Self::Confirmed)
        } else {
            Ok(Self::Unconfirmed)
        }
    }
}

/// Standardized contract error codes mirrored across Rust, `DriverRpc v1`, and D-Bus `v1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[non_exhaustive]
pub enum ContractErrorCode {
    /// Caller passed invalid arguments or value type.
    InvalidArgs,
    /// Referenced device does not exist or is detached.
    UnknownDevice,
    /// Referenced section ID is not declared by this device.
    UnknownSection,
    /// Referenced control or action ID is unknown.
    UnknownControl,
    /// Confirm-gated write/action attempted with `confirmed = false`.
    ConfirmationRequired,
    /// Target control is currently read-only.
    ReadOnly,
    /// Hardware precondition not met (e.g. low battery, missing partner earbud, stale curve revision).
    PreconditionFailed,
    /// Device queue or hardware channel is busy.
    Busy,
    /// Underlying RFCOMM, BLE, HID, USB, or HTTP transport failure.
    TransportError,
    /// Malformed or unexpected wire protocol response from hardware.
    ProtocolError,
    /// Operation timed out waiting for device response.
    Timeout,
    /// Operation cancelled by caller.
    Cancelled,
    /// Unexpected internal driver failure.
    InternalError,
}

impl ContractErrorCode {
    /// Wire `SCREAMING_SNAKE_CASE` identifier used in D-Bus error suffixes and RPC responses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidArgs => "INVALID_ARGS",
            Self::UnknownDevice => "UNKNOWN_DEVICE",
            Self::UnknownSection => "UNKNOWN_SECTION",
            Self::UnknownControl => "UNKNOWN_CONTROL",
            Self::ConfirmationRequired => "CONFIRMATION_REQUIRED",
            Self::ReadOnly => "READ_ONLY",
            Self::PreconditionFailed => "PRECONDITION_FAILED",
            Self::Busy => "BUSY",
            Self::TransportError => "TRANSPORT_ERROR",
            Self::ProtocolError => "PROTOCOL_ERROR",
            Self::Timeout => "TIMEOUT",
            Self::Cancelled => "CANCELLED",
            Self::InternalError => "INTERNAL_ERROR",
        }
    }
}

/// Typed error returned by [`AudioDeviceDriver`] and [`AudioDeviceSession`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractError {
    /// Machine-readable error code.
    pub code: ContractErrorCode,
    /// Concise error message (lowercase start, no trailing punctuation).
    pub message: String,
}

impl ContractError {
    /// Create a new [`ContractError`].
    #[must_use]
    pub fn new(code: ContractErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Shorthand for [`ContractErrorCode::ConfirmationRequired`].
    #[must_use]
    pub fn confirmation_required(target: &str) -> Self {
        Self::new(
            ContractErrorCode::ConfirmationRequired,
            format!("confirmation required before modifying {target}"),
        )
    }

    /// Shorthand for [`ContractErrorCode::InvalidArgs`].
    #[must_use]
    pub fn invalid_args(message: impl Into<String>) -> Self {
        Self::new(ContractErrorCode::InvalidArgs, message)
    }

    /// Shorthand for [`ContractErrorCode::ReadOnly`].
    #[must_use]
    pub fn read_only(target: &str) -> Self {
        Self::new(
            ContractErrorCode::ReadOnly,
            format!("control {target} is read-only"),
        )
    }
}

impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for ContractError {}

/// Transport details of a host-discovered audio peripheral passed to [`AudioDeviceDriver::probe`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[non_exhaustive]
pub enum DiscoveredTransport {
    /// Bluetooth Classic or BLE peripheral.
    Bluetooth {
        /// Bluetooth MAC address (`AA:BB:CC:DD:EE:FF`).
        address: String,
        /// Advertised/paired Bluetooth name.
        name: String,
        /// Optional `BlueZ` alias.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alias: Option<String>,
        /// Optional `BlueZ` modalias (e.g. `bluetooth:v054Cp...`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modalias: Option<String>,
        /// Exposed service UUIDs.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        uuids: Vec<String>,
        /// Optional manufacturer company IDs.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        company_ids: Vec<u16>,
        /// Whether `BlueZ` reports the device connected.
        #[serde(default)]
        connected: bool,
        /// Whether `BlueZ` reports the device paired.
        #[serde(default)]
        paired: bool,
        /// Whether `BlueZ` reports the device blocked.
        #[serde(default)]
        blocked: bool,
        /// Optional `BlueZ` `Battery1.Percentage` (`0..=100`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        battery_percent: Option<u8>,
    },
    /// USB HID endpoint (`/dev/hidraw*`).
    UsbHid {
        /// Stable address string (`usb:1532:0a61`).
        address: String,
        /// USB Vendor ID.
        vid: u16,
        /// USB Product ID.
        pid: u16,
        /// Optional USB serial string.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        serial: Option<String>,
        /// Optional physical sysfs USB port topology path.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sysfs_port: Option<String>,
        /// Optional USB interface number (`bInterfaceNumber`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interface_number: Option<u8>,
        /// Parsed HID usage pages from the report descriptor.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        usage_pages: Vec<u16>,
        /// Optional USB product string.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        product: Option<String>,
        /// Optional OS device node path (e.g. `/dev/hidraw3`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    /// Raw USB / UAC2 control endpoint.
    UsbControl {
        /// Stable address string (`usb:1234:5678`).
        address: String,
        /// USB Vendor ID.
        vid: u16,
        /// USB Product ID.
        pid: u16,
        /// Optional USB serial string.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        serial: Option<String>,
        /// Optional physical sysfs USB port topology path.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sysfs_port: Option<String>,
        /// Optional USB interface number (`bInterfaceNumber`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interface_number: Option<u8>,
        /// Optional USB product string.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        product: Option<String>,
        /// Optional OS device path.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
}

/// Host discovery candidate passed to drivers during probing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiscoveredDevice {
    /// Stable daemon-generated endpoint identifier (`bt:...` or `usb:...`).
    pub endpoint_id: String,
    /// Transport-specific metadata.
    pub transport: DiscoveredTransport,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T"
)]
const fn is_false(b: &bool) -> bool {
    !*b
}

/// Result of binding one or more discovered endpoints to a single logical device instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceBinding {
    /// Canonical descriptor for the bound logical device.
    pub descriptor: DeviceDescriptor,
    /// Endpoint IDs claimed by this logical device (e.g. BT + USB dongle for one headset).
    pub endpoint_ids: Vec<String>,
    /// Set `true` only when the driver must keep a background session alive without an open UI
    /// (e.g. wireless dongle link monitoring and route recovery).
    #[serde(default, skip_serializing_if = "is_false")]
    pub background: bool,
}

/// Verified binding paired with the exact matched [`DiscoveredDevice`] candidates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchedDevice {
    /// Device binding produced by [`AudioDeviceDriver::probe_devices`].
    pub binding: DeviceBinding,
    /// Matched candidates whose `endpoint_id` appears in `binding.endpoint_ids`.
    pub candidates: Vec<DiscoveredDevice>,
}

/// Typed `Send + Sync` callback delivering unsolicited [`RpcEvent`] notifications from a session.
#[derive(Clone)]
pub struct EventSink(Arc<dyn Fn(RpcEvent) + Send + Sync>);

impl EventSink {
    /// Construct an event sink backed by a callback closure.
    #[must_use]
    pub fn new(callback: impl Fn(RpcEvent) + Send + Sync + 'static) -> Self {
        Self(Arc::new(callback))
    }

    /// Construct a no-op event sink that discards events.
    #[must_use]
    pub fn noop() -> Self {
        Self(Arc::new(|_| {}))
    }

    /// Emit one unsolicited event to the daemon/caller.
    pub fn emit(&self, event: RpcEvent) {
        (self.0)(event);
    }
}

impl Default for EventSink {
    fn default() -> Self {
        Self::noop()
    }
}

impl fmt::Debug for EventSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EventSink(..)")
    }
}

/// Binary artwork payload returned by [`AssetProvider::get_asset`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetData {
    /// MIME type (`"image/png"`).
    pub mime_type: String,
    /// Raw asset bytes.
    pub bytes: Vec<u8>,
}

/// Optional asset lookup interface implemented by drivers bundling model artwork.
pub trait AssetProvider: Send + Sync {
    /// Resolve an `asset_id` advertised in [`DeviceDescriptor::visual`].
    fn get_asset(&self, asset_id: &str) -> Option<AssetData>;
}

/// Active per-device session owned by a vendor driver.
pub trait AudioDeviceSession: Send {
    /// Static device identity.
    fn descriptor(&self) -> &DeviceDescriptor;

    /// Read the localized top-level overview snapshot.
    fn read_overview<'a>(
        &'a mut self,
        locale: &'a Locale,
    ) -> BoxFuture<'a, Result<DeviceSnapshot, ContractError>>;

    /// Read lightweight localized metrics (e.g. battery polling) without scanning every section or cloud check.
    fn read_metrics<'a>(
        &'a mut self,
        locale: &'a Locale,
    ) -> BoxFuture<'a, Result<Vec<Metric>, ContractError>>;

    /// Read a localized section by `section_id`.
    fn read_section<'a>(
        &'a mut self,
        section_id: &'a str,
        locale: &'a Locale,
    ) -> BoxFuture<'a, Result<SectionSnapshot, ContractError>>;

    /// Write a strictly typed control value and return the updated overview or section snapshot.
    fn set_control<'a>(
        &'a mut self,
        control_id: &'a str,
        value: ControlValue,
        confirmation: Confirmation,
        locale: &'a Locale,
    ) -> BoxFuture<'a, Result<Snapshot, ContractError>>;

    /// Invoke a declarative `action` control or `NoticeAction` with structured [`ActionInput`].
    fn invoke_action<'a>(
        &'a mut self,
        action_id: &'a str,
        args: ActionInput,
        confirmation: Confirmation,
        locale: &'a Locale,
    ) -> BoxFuture<'a, Result<Snapshot, ContractError>>;

    /// Refresh the live session's matched endpoint set after a hotplug change.
    fn update_endpoints<'a>(
        &'a mut self,
        _device: &'a MatchedDevice,
    ) -> BoxFuture<'a, Result<(), ContractError>> {
        Box::pin(async { Ok(()) })
    }

    /// Release any underlying hardware connection cleanly.
    fn close(&mut self) -> BoxFuture<'_, ()>;
}

/// Entrypoint trait implemented by every vendor driver crate.
pub trait AudioDeviceDriver: AssetProvider + Send + Sync {
    /// Canonical lowercase driver identifier (`"sony"`, `"technics"`, `"razer"`, `"soundcore"`).
    fn driver_id(&self) -> &'static str;

    /// Check whether one `candidate` is supported by this driver without performing any I/O.
    fn probe(&self, candidate: &DiscoveredDevice) -> Option<DeviceDescriptor>;

    /// Bind a batch of matched discovery candidates into logical devices without performing any I/O.
    ///
    /// Drivers with multi-transport devices (e.g. Bluetooth + USB dongle) override this method
    /// to group unambiguously linked endpoints into a single [`DeviceBinding`].
    fn probe_devices(&self, candidates: &[DiscoveredDevice]) -> Vec<DeviceBinding> {
        candidates
            .iter()
            .filter_map(|candidate| {
                self.probe(candidate).map(|descriptor| DeviceBinding {
                    descriptor,
                    endpoint_ids: vec![candidate.endpoint_id.clone()],
                    background: false,
                })
            })
            .collect()
    }

    /// Open a live session for a previously bound device with a typed [`EventSink`].
    fn open_session<'a>(
        &'a self,
        device: &'a MatchedDevice,
        events: EventSink,
    ) -> BoxFuture<'a, Result<Box<dyn AudioDeviceSession>, ContractError>>;
}
