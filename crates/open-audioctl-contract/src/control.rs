//! Closed `v1` semantic UI control primitives (`additionalProperties: false`).

use serde::{Deserialize, Serialize};

/// Semantic banner/confirmation severity mapped by UI clients to native theme colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Severity {
    /// Neutral informational notice.
    Info,
    /// Positive status (e.g. update available or completed).
    Positive,
    /// Warning requiring attention or confirmation.
    Warning,
    /// Recoverable or terminal error.
    Error,
}

/// Declarative confirmation prompt attached to disruptive or destructive operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfirmPrompt {
    /// Visual severity of the confirmation banner/dialog.
    pub severity: Severity,
    /// Localized prompt text explaining the consequence.
    pub text: String,
    /// Localized confirmation button label.
    pub confirm_label: String,
    /// Localized cancellation button label.
    pub cancel_label: String,
}

/// Navigation section declared by a device driver.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SectionDescriptor {
    /// Stable section identifier (`"noise"`, `"eq"`, `"firmware"`, etc.).
    pub id: String,
    /// Localized section title.
    pub title: String,
    /// Localized short subtitle summarizing controls inside this section.
    pub subtitle: String,
    /// Freedesktop icon theme name.
    pub icon: String,
    /// Highlight badge (e.g. update available).
    pub badge: bool,
    /// Optional action ID triggered for background cache-aware refresh (e.g. firmware check on connect).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_action_id: Option<String>,
}

/// Presentation hint for a [`ControlPayload::Choice`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ChoicePresentation {
    /// Inline dropdown/pop-up selector supporting per-option hints.
    Dropdown,
    /// Equal-width segmented buttons (e.g. ANC modes, microphone polar patterns).
    Segmented,
}

/// One selectable option in a [`ControlPayload::Choice`] or [`ControlPayload::Action`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChoiceOption {
    /// Wire value passed back to `SetControl` or `InvokeAction`.
    pub value: String,
    /// Localized primary label.
    pub label: String,
    /// Optional localized hint shown under the option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Optional Freedesktop icon theme name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Optional option-specific confirmation prompt (e.g. HFP profile switch warning).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<ConfirmPrompt>,
}

/// One frequency band inside a [`ControlPayload::Curve`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CurveBand {
    /// Stable band identifier (e.g. `"63"`, `"1000"`).
    pub id: String,
    /// Compact axis label (`"63"`, `"1k"`, `"16k"`).
    pub short_label: String,
    /// Full localized readout label (`"63 Hz"`, `"1 kHz"`).
    pub full_label: String,
    /// Current integer band gain.
    pub value: i64,
}

/// Optional companion slider attached to an EQ curve (e.g. Clear Bass / Preamp).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CurveExtraSlider {
    /// Stable identifier.
    pub id: String,
    /// Localized label.
    pub label: String,
    /// Current integer value.
    pub value: i64,
    /// Minimum allowed value.
    pub min: i64,
    /// Maximum allowed value.
    pub max: i64,
    /// Positive step increment.
    pub step: i64,
    /// Optional localized unit suffix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

/// Band or companion slider target value inside [`CurveEdit`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CurveValueItem {
    /// Band or extra slider identifier matching the active [`ControlPayload::Curve`].
    pub id: String,
    /// Desired integer value.
    pub value: i64,
}

/// Strictly typed curve write payload passed to [`crate::AudioDeviceSession::set_control`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CurveEdit {
    /// Opaque revision token copied from the latest [`ControlPayload::Curve::revision`].
    pub revision: String,
    /// Complete set of target band values (no duplicates).
    pub bands: Vec<CurveValueItem>,
    /// Complete set of target extra-slider values when the curve declares extra sliders.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_sliders: Vec<CurveValueItem>,
}

/// Closed typed value written via [`crate::AudioDeviceSession::set_control`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum ControlValue {
    /// Boolean value for [`ControlPayload::Toggle`].
    Bool(bool),
    /// Integer value for [`ControlPayload::Range`].
    Integer(i64),
    /// String option value for [`ControlPayload::Choice`].
    String(String),
    /// Full revision-checked curve edit for [`ControlPayload::Curve`].
    Curve(CurveEdit),
}

/// Structured input arguments passed to [`crate::AudioDeviceSession::invoke_action`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActionInput {
    /// Selected option value when the target action declares `options`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<String>,
    /// Absolute local file path when the target action declares `acceptsLocalFile: true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_file: Option<String>,
}

/// Semantic emphasis for an [`ControlPayload::Action`] button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ActionEmphasis {
    /// Standard action button.
    Normal,
    /// Highlighted primary action (e.g. install available update).
    Primary,
    /// Destructive action (e.g. factory reset).
    Destructive,
}

/// Lifecycle state of a [`ControlPayload::Progress`] indicator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ProgressState {
    /// No active operation.
    Idle,
    /// Operation in progress.
    Running,
    /// Finished successfully.
    Completed,
    /// Failed with an error message.
    Failed,
    /// Cancelled by user.
    Cancelled,
}

/// Kind-specific payload of a [`Control`] (closed union of 7 `v1.0` primitives).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[non_exhaustive]
pub enum ControlPayload {
    /// Boolean switch.
    Toggle {
        /// Current boolean state.
        value: bool,
    },
    /// Discrete single-choice selection.
    Choice {
        /// Currently active option value.
        value: String,
        /// Presentation layout (`dropdown` or `segmented`).
        presentation: ChoicePresentation,
        /// Available options.
        options: Vec<ChoiceOption>,
    },
    /// Integer range slider.
    Range {
        /// Current integer value.
        value: i64,
        /// Minimum allowed value.
        min: i64,
        /// Maximum allowed value.
        max: i64,
        /// Step increment (`>= 1`).
        step: i64,
        /// Optional unit string (e.g. `"dB"`, `"%"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
        /// Optional driver-formatted value readout.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        formatted_value: Option<String>,
    },
    /// Multi-band equalizer curve.
    Curve {
        /// Opaque revision token updated whenever the underlying slot or curve values change.
        revision: String,
        /// Ordered frequency bands.
        bands: Vec<CurveBand>,
        /// Minimum band value.
        min: i64,
        /// Maximum band value.
        max: i64,
        /// Step increment (`>= 1`).
        step: i64,
        /// Localized unit label (`"dB"`, `"дБ"`).
        unit: String,
        /// Optional companion sliders (e.g. Clear Bass).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        extra_sliders: Option<Vec<CurveExtraSlider>>,
        /// Localized apply button label.
        apply_label: String,
        /// Localized cancel button label.
        cancel_label: String,
    },
    /// Triggerable one-shot command button.
    Action {
        /// Localized button text.
        button_label: String,
        /// Optional Freedesktop icon theme name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        /// Visual button emphasis.
        emphasis: ActionEmphasis,
        /// Optional discrete target/argument choices selected locally before invoking.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        options: Option<Vec<ChoiceOption>>,
        /// Set `Some(true)` only when the driver explicitly accepts a local absolute file path.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        accepts_local_file: Option<bool>,
    },
    /// Read-only long-running progress block (FOTA, voice pack flash, calibration).
    Progress {
        /// Current job state.
        state: ProgressState,
        /// Optional localized multi-stage heading.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stage_title: Option<String>,
        /// Localized current step text.
        step_text: String,
        /// Completion percentage (`0..=100`).
        percent: u8,
        /// Optional secondary detail line.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        /// Whether cancellation is currently permitted.
        cancellable: bool,
        /// Action ID invoked when the user cancels (present iff `cancellable == true`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cancel_action_id: Option<String>,
        /// Localized cancel button label (present iff `cancellable == true`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cancel_label: Option<String>,
        /// Localized failure message when `state == ProgressState::Failed`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Read-only informational text row.
    Text {
        /// Localized or technical text value.
        value: String,
        /// Render in monospace when showing versions/addresses.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        monospace: Option<bool>,
        /// Optional HTTPS release-notes or reference URL opened only on explicit user click.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
}

/// Complete universal control item rendered by UI clients.
///
/// Note: unknown fields are rejected by `ControlPayload`'s `deny_unknown_fields` and by
/// `open-audioctl-conformance`'s Draft 2020-12 JSON Schema validation (`additionalProperties: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Control {
    /// Stable control identifier within the device.
    pub id: String,
    /// Localized primary label.
    pub label: String,
    /// Optional localized description/hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Whether the control is currently interactive.
    pub writable: bool,
    /// Optional localized explanation shown when `writable == false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<String>,
    /// Optional confirmation gate required before applying changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<ConfirmPrompt>,
    /// Hint that applying this control may temporarily drop the link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expects_reconnect: Option<bool>,
    /// Kind-specific payload flattened into the JSON object.
    #[serde(flatten)]
    pub payload: ControlPayload,
}

/// Logical grouping of related controls inside a section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ControlGroup {
    /// Stable group identifier.
    pub id: String,
    /// Optional localized group heading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Ordered list of controls in this group.
    pub controls: Vec<Control>,
}
