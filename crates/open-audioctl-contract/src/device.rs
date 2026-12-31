//! Device identity, read-only metrics, contextual notices, and `v1` snapshots.

use serde::{Deserialize, Serialize};

use crate::SCHEMA_VERSION_V1;
use crate::control::{ConfirmPrompt, Control, ControlGroup, SectionDescriptor, Severity};

/// Hardware category of an audio peripheral.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum DeviceKind {
    /// Over-ear or on-ear headphones.
    Headphones,
    /// True wireless or neckband earbuds.
    Earbuds,
    /// Combined headphones and microphone headset.
    Headset,
    /// Standalone USB, XLR, or wireless microphone.
    Microphone,
    /// Audio interface, DAC, or preamp.
    AudioInterface,
    /// Wireless or desktop speaker.
    Speaker,
    /// Wireless audio receiver/transmitter dongle.
    Dongle,
}

/// Theme icon fallback and optional driver-supplied artwork reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceVisual {
    /// Freedesktop icon theme name (e.g. `"audio-headphones"`, `"audio-input-microphone"`).
    pub theme_icon: String,
    /// Optional opaque asset ID fetched via `Manager1.GetAsset`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<String>,
}

/// Stable identity of one managed audio device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceDescriptor {
    /// Stable daemon-scoped device ID.
    pub id: String,
    /// Owning driver identifier (`"sony"`, `"technics"`, `"razer"`, `"system"`, …).
    pub driver_id: String,
    /// Hardware form-factor category.
    pub kind: DeviceKind,
    /// Lowercase vendor slug.
    pub vendor: String,
    /// Canonical lowercase model slug.
    pub model: String,
    /// Human-readable device display name.
    pub display_name: String,
    /// Transport address (Bluetooth MAC, `usb:VID:PID`, serial, etc.).
    pub address: String,
    /// Visual representation hint.
    pub visual: DeviceVisual,
}

/// Visualization kind for a read-only [`Metric`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum MetricKind {
    /// Battery charge indicator.
    Battery,
    /// Numeric level gauge (e.g. signal/input level).
    Level,
    /// Short status indicator.
    Status,
}

/// Semantic health/freshness state of a [`Metric`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum MetricState {
    /// Normal live reading.
    Normal,
    /// Low/warning reading (e.g. battery <= 20%).
    Low,
    /// Actively charging (UI draws charging overlay on battery icon).
    Charging,
    /// Cached last-known reading (not currently live).
    Cached,
    /// Reading unavailable.
    Unavailable,
}

/// Strictly read-only hardware state indicator (battery, TWS cells, link status).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Metric {
    /// Stable metric identifier (`"battery"`, `"battery_left"`, `"battery_case"`).
    pub id: String,
    /// Visualization category.
    pub kind: MetricKind,
    /// Compact badge label (`"L"`, `"R"`, `"Case"`, localized).
    pub short_label: String,
    /// Full localized label for accessibility/tooltips.
    pub label: String,
    /// Formatted value text (`"90%"`, `"—"`).
    pub value_text: String,
    /// Optional numeric percentage (`0..=100`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
    /// Semantic metric state.
    pub state: MetricState,
    /// Optional charging flag valid only for [`MetricKind::Battery`]; may remain set when `state == Cached`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charging: Option<bool>,
    /// Full localized tooltip text.
    pub tooltip: String,
}

/// Optional semantic category for a [`Notice`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum NoticeCategory {
    /// Firmware or voice-pack update availability banner.
    UpdateAvailable,
    /// Ongoing or completed background operation banner.
    Operation,
}

/// Action button attached to a [`Notice`].
///
/// Exactly one of `action_id` (invokes `Device1.InvokeAction`) or `section_id`
/// (local UI navigation to a section) MUST be set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NoticeAction {
    /// Action identifier passed to `Device1.InvokeAction` (mutually exclusive with `section_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
    /// Local section navigation target (mutually exclusive with `action_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_id: Option<String>,
    /// Localized button label.
    pub label: String,
    /// Optional Freedesktop icon theme name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Optional confirmation gate before invoking an action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<ConfirmPrompt>,
}

impl NoticeAction {
    /// Build a notice button that invokes a driver action.
    #[must_use]
    pub fn invoke(action_id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            action_id: Some(action_id.into()),
            section_id: None,
            label: label.into(),
            icon: None,
            confirm: None,
        }
    }

    /// Build a notice button that navigates locally to a section.
    #[must_use]
    pub fn open_section(section_id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            action_id: None,
            section_id: Some(section_id.into()),
            label: label.into(),
            icon: None,
            confirm: None,
        }
    }
}

/// Contextual banner shown in overview or inside a section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Notice {
    /// Stable notice identifier.
    pub id: String,
    /// Visual severity.
    pub severity: Severity,
    /// Optional semantic notice category (`update_available`, `operation`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<NoticeCategory>,
    /// Localized banner text.
    pub text: String,
    /// Optional inline action buttons.
    pub actions: Vec<NoticeAction>,
}

/// Top-level overview snapshot returned by `Device1.GetOverview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceSnapshot {
    /// Contract schema version (`"1.0"`).
    pub schema_version: String,
    /// Resolved locale tag used to render all strings in this snapshot.
    pub locale: String,
    /// Device identity and artwork reference.
    pub device: DeviceDescriptor,
    /// Whether the device is currently reachable.
    pub connected: bool,
    /// Whether live writes are currently accepted.
    pub writable: bool,
    /// Optional localized subtitle (e.g. `"LDAC · HQ · 96 kHz"` or `"USB · 48 kHz"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// Optional section opened when clicking the subtitle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle_section_id: Option<String>,
    /// Optional ID of a `quickControls` choice control cycled by tray middle-click.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_choice_id: Option<String>,
    /// Active PipeWire/PulseAudio output sink names associated with this device (populated only by daemon).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_names: Option<Vec<String>>,
    /// Active PipeWire/PulseAudio input source names associated with this device (populated only by daemon).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_names: Option<Vec<String>>,
    /// Read-only metrics strip (single battery or TWS L/R/Case).
    pub metrics: Vec<Metric>,
    /// Quick-access controls shown directly on the main panel.
    pub quick_controls: Vec<Control>,
    /// Active notices/banners.
    pub notices: Vec<Notice>,
    /// Available settings sections.
    pub sections: Vec<SectionDescriptor>,
}

impl DeviceSnapshot {
    /// Create a new `v1.0` snapshot with the schema version pre-filled.
    #[must_use]
    pub fn v1(locale: impl Into<String>, device: DeviceDescriptor) -> Self {
        Self {
            schema_version: SCHEMA_VERSION_V1.to_owned(),
            locale: locale.into(),
            device,
            connected: true,
            writable: false,
            subtitle: None,
            subtitle_section_id: None,
            primary_choice_id: None,
            output_names: None,
            input_names: None,
            metrics: Vec::new(),
            quick_controls: Vec::new(),
            notices: Vec::new(),
            sections: Vec::new(),
        }
    }
}

/// Detailed section snapshot returned by `Device1.ReadSection`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SectionSnapshot {
    /// Contract schema version (`"1.0"`).
    pub schema_version: String,
    /// Resolved locale tag used to render all strings in this section.
    pub locale: String,
    /// Target device identifier.
    pub device_id: String,
    /// Section identifier.
    pub section_id: String,
    /// Section-level notices.
    pub notices: Vec<Notice>,
    /// Ordered control groups.
    pub groups: Vec<ControlGroup>,
}

impl SectionSnapshot {
    /// Create a new `v1.0` section snapshot with the schema version pre-filled.
    #[must_use]
    pub fn v1(
        locale: impl Into<String>,
        device_id: impl Into<String>,
        section_id: impl Into<String>,
    ) -> Self {
        Self {
            schema_version: SCHEMA_VERSION_V1.to_owned(),
            locale: locale.into(),
            device_id: device_id.into(),
            section_id: section_id.into(),
            notices: Vec::new(),
            groups: Vec::new(),
        }
    }
}

/// Strict sum of [`DeviceSnapshot`] and [`SectionSnapshot`] returned by write/action operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Snapshot {
    /// Updated top-level overview snapshot.
    Overview(Box<DeviceSnapshot>),
    /// Updated section snapshot.
    Section(SectionSnapshot),
}

impl Snapshot {
    /// Wrap a [`DeviceSnapshot`] as an overview [`Snapshot`].
    #[must_use]
    pub fn overview(snapshot: DeviceSnapshot) -> Self {
        Self::Overview(Box::new(snapshot))
    }

    /// Wrap a [`SectionSnapshot`] as a section [`Snapshot`].
    #[must_use]
    pub const fn section(snapshot: SectionSnapshot) -> Self {
        Self::Section(snapshot)
    }
}
