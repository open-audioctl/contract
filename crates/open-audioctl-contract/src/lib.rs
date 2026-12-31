//! Pure, OS-agnostic `v1` contracts for the `open-audioctl` ecosystem.
//!
//! This crate defines:
//! - POSIX / BCP-47 [`Locale`] parsing and Linux fallback chains (`ru-RU` → `ru` → `en`)
//! - Strictly typed [`DeviceDescriptor`], [`DeviceSnapshot`], [`SectionSnapshot`], [`Snapshot`],
//!   [`Metric`], [`Notice`], and the closed [`Control`] primitive set (`additionalProperties: false`)
//! - Driver discovery [`DriverManifest`] (`manifest.toml`) and match-rule evaluation
//! - Daemon-to-driver [`RpcRequest`] / [`RpcCall`] / [`RpcResponse`] / [`RpcEvent`] envelopes (`DriverRpc v1`)
//! - Core object-safe driver traits ([`AudioDeviceDriver`], [`AudioDeviceSession`], [`AssetProvider`])
//! - Shared semantic validation helpers ([`validate`])

pub mod control;
pub mod device;
pub mod driver;
pub mod locale;
pub mod manifest;
pub mod rpc;
pub mod validate;

/// Current wire schema version emitted by `v1` snapshots.
pub const SCHEMA_VERSION_V1: &str = "1.0";

/// Current `DriverRpc` protocol version.
pub const RPC_VERSION_V1: &str = "1.0";

/// Reserved driver identifier for the built-in daemon system audio provider (`system.audio`).
pub const SYSTEM_DRIVER_ID: &str = "system";

/// D-Bus bus name for the `open-audioctl` session daemon.
pub const DBUS_SERVICE_NAME: &str = "io.github.open_audioctl.Daemon";

/// D-Bus root object path.
pub const DBUS_ROOT_PATH: &str = "/io/github/open_audioctl";

/// D-Bus manager interface (`v1`).
pub const DBUS_MANAGER_INTERFACE_V1: &str = "io.github.open_audioctl.Manager1";

/// D-Bus device interface (`v1`).
pub const DBUS_DEVICE_INTERFACE_V1: &str = "io.github.open_audioctl.Device1";

pub use control::{
    ActionEmphasis, ActionInput, ChoiceOption, ChoicePresentation, ConfirmPrompt, Control,
    ControlGroup, ControlPayload, ControlValue, CurveBand, CurveEdit, CurveExtraSlider,
    CurveValueItem, ProgressState, SectionDescriptor, Severity,
};
pub use device::{
    DeviceDescriptor, DeviceKind, DeviceSnapshot, DeviceVisual, Metric, MetricKind, MetricState,
    Notice, NoticeAction, NoticeCategory, SectionSnapshot, Snapshot,
};
pub use driver::{
    AssetData, AssetProvider, AudioDeviceDriver, AudioDeviceSession, BoxFuture, Confirmation,
    ContractError, ContractErrorCode, DeviceBinding, DiscoveredDevice, DiscoveredTransport,
    DriverModelSummary, EventSink, MatchedDevice,
};
pub use locale::{BASELINE_LOCALE, Locale, LocaleCatalog, ResolvedCatalog};
pub use manifest::{DriverManifest, MatchRule, is_valid_driver_id, parse_hex_u16};
pub use rpc::{
    CloseSessionParams, CloseSessionResult, DeviceLocaleParams, EmptyParams, GetAssetParams,
    GetAssetResult, HelloResult, InvokeActionParams, ProbeParams, ProbeResult, ReadMetricsResult,
    ReadSectionParams, RpcCall, RpcError, RpcEvent, RpcMethod, RpcRequest, RpcResponse, RpcResult,
    SetControlParams, ShutdownResult,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn public_wire_types_are_send_and_sync() {
        assert_send_sync::<Locale>();
        assert_send_sync::<DeviceDescriptor>();
        assert_send_sync::<DeviceSnapshot>();
        assert_send_sync::<SectionSnapshot>();
        assert_send_sync::<Snapshot>();
        assert_send_sync::<Control>();
        assert_send_sync::<ControlValue>();
        assert_send_sync::<ActionInput>();
        assert_send_sync::<DriverManifest>();
        assert_send_sync::<DeviceBinding>();
        assert_send_sync::<MatchedDevice>();
        assert_send_sync::<EventSink>();
        assert_send_sync::<RpcRequest>();
        assert_send_sync::<RpcResponse>();
        assert_send_sync::<RpcEvent>();
        assert_send_sync::<ContractError>();
    }

    #[test]
    fn snapshots_require_two_locale_characters_after_trimming() {
        let descriptor = DeviceDescriptor {
            id: "mic-1".to_owned(),
            driver_id: "example".to_owned(),
            kind: DeviceKind::Microphone,
            vendor: "example".to_owned(),
            model: "mic".to_owned(),
            display_name: "Example microphone".to_owned(),
            address: "usb:1234:5678".to_owned(),
            visual: DeviceVisual {
                theme_icon: "audio-input-microphone".to_owned(),
                asset_id: None,
            },
        };
        let mut device = DeviceSnapshot::v1("en", descriptor);
        let mut section = SectionSnapshot::v1("en", "mic-1", "sound");
        assert_eq!(validate::validate_device_snapshot(&device), Ok(()));
        assert_eq!(validate::validate_section_snapshot(&section), Ok(()));

        for locale in ["e", " e ", "é"] {
            device.locale = locale.to_owned();
            section.locale = locale.to_owned();
            assert!(
                validate::validate_device_snapshot(&device)
                    .unwrap_err()
                    .iter()
                    .any(|v| v.starts_with("locale"))
            );
            assert!(
                validate::validate_section_snapshot(&section)
                    .unwrap_err()
                    .iter()
                    .any(|v| v.starts_with("locale"))
            );
        }
    }

    #[test]
    fn confirmation_serializes_as_json_boolean() {
        assert_eq!(
            serde_json::to_string(&Confirmation::Confirmed).unwrap(),
            "true"
        );
        assert_eq!(
            serde_json::to_string(&Confirmation::Unconfirmed).unwrap(),
            "false"
        );
        assert_eq!(
            serde_json::from_str::<Confirmation>("true").unwrap(),
            Confirmation::Confirmed
        );
        assert_eq!(
            serde_json::from_str::<Confirmation>("false").unwrap(),
            Confirmation::Unconfirmed
        );
    }

    #[test]
    fn rpc_event_route_changed_roundtrips_with_null_and_string() {
        let lost = RpcEvent::route_changed("dev1", None);
        let json = serde_json::to_string(&lost).unwrap();
        assert!(json.contains("\"endpointId\":null"));
        assert_eq!(serde_json::from_str::<RpcEvent>(&json).unwrap(), lost);

        let active = RpcEvent::route_changed("dev1", Some("usb:1532:0a61".to_owned()));
        let json2 = serde_json::to_string(&active).unwrap();
        assert_eq!(serde_json::from_str::<RpcEvent>(&json2).unwrap(), active);
    }
}
