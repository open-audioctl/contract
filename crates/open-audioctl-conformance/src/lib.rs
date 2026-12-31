//! Strict `v1` conformance suite verifying `open-audioctl` drivers against Draft 2020-12 schemas.
//!
//! Every vendor driver imports this crate in `tests/conformance.rs` (and non-Rust drivers invoke
//! the `open-audioctl-conformance` CLI) to prove:
//! - Offline Draft 2020-12 JSON Schema compliance (`additionalProperties: false`, zero escape hatches)
//! - Real `manifest.toml` parsing via `toml` + `manifest.schema.json` + [`DriverManifest::validate`]
//! - Complete baseline `"en"` localization and Linux locale fallback (`ru_RU` → `ru` → `en`, `zz_ZZ` → `en`)
//! - Mandatory `CONFIRMATION_REQUIRED`, `READ_ONLY`, and `INVALID_ARGS` enforcement before I/O
//! - Valid `DriverRpc v1` stdio wire envelopes and non-empty PNG model artwork when `assetId` is declared

mod schema;
mod stdio;

use open_audioctl_contract::{
    ActionInput, AudioDeviceDriver, AudioDeviceSession, Confirmation, ContractErrorCode, Control,
    ControlPayload, ControlValue, CurveEdit, CurveValueItem, DeviceSnapshot, DiscoveredDevice,
    DriverManifest, EventSink, Locale, MatchedDevice, Metric, RpcEvent, RpcRequest, RpcResponse,
    SectionSnapshot, Snapshot, validate,
};
use serde_json::Value;

pub use schema::{DEVICE_SCHEMA_JSON, DRIVER_RPC_SCHEMA_JSON, MANIFEST_SCHEMA_JSON};
pub use stdio::verify_stdio_driver_conformance;

/// Conformance failure listing every violated invariant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConformanceReport {
    /// Collected contract violations.
    pub violations: Vec<String>,
}

impl ConformanceReport {
    /// Returns `true` when zero violations were found.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.violations.is_empty()
    }
}

/// Parse and strictly validate a raw `manifest.toml` string against `manifest.schema.json`
/// and [`DriverManifest::validate`].
///
/// # Errors
///
/// Returns [`ConformanceReport`] listing all TOML, JSON Schema, or semantic violations.
pub fn validate_manifest_toml(raw_toml: &str) -> Result<DriverManifest, ConformanceReport> {
    let mut violations = Vec::new();
    let toml_val: toml::Value = match toml::from_str(raw_toml) {
        Ok(v) => v,
        Err(err) => {
            return Err(ConformanceReport {
                violations: vec![format!("manifest.toml parse error: {err}")],
            });
        }
    };
    let json_val = match serde_json::to_value(&toml_val) {
        Ok(v) => v,
        Err(err) => {
            return Err(ConformanceReport {
                violations: vec![format!("manifest.toml JSON conversion error: {err}")],
            });
        }
    };
    let schemas = schema::compiled_schemas().map_err(|e| ConformanceReport {
        violations: vec![e],
    })?;
    schema::run_validator(
        &schemas.manifest,
        &json_val,
        "manifest.toml",
        &mut violations,
    );

    let parsed: DriverManifest = match toml::from_str(raw_toml) {
        Ok(m) => m,
        Err(err) => {
            violations.push(format!("DriverManifest deserialization failed: {err}"));
            return Err(ConformanceReport { violations });
        }
    };
    if let Err(errs) = parsed.validate() {
        violations.extend(errs.into_iter().map(|e| format!("manifest.toml: {e}")));
    }
    if violations.is_empty() {
        Ok(parsed)
    } else {
        Err(ConformanceReport { violations })
    }
}

/// Strictly validate a raw JSON [`DeviceSnapshot`] against `device.schema.json` and shared
/// semantic rules.
///
/// # Errors
///
/// Returns [`ConformanceReport`] containing all violations when validation fails.
pub fn validate_device_snapshot_json(value: &Value) -> Result<DeviceSnapshot, ConformanceReport> {
    let mut violations = Vec::new();
    let schemas = schema::compiled_schemas().map_err(|e| ConformanceReport {
        violations: vec![e],
    })?;
    schema::run_validator(
        &schemas.device_snapshot,
        value,
        "DeviceSnapshot",
        &mut violations,
    );
    let parsed: DeviceSnapshot = match serde_json::from_value(value.clone()) {
        Ok(s) => s,
        Err(err) => {
            violations.push(format!("DeviceSnapshot deserialization failed: {err}"));
            return Err(ConformanceReport { violations });
        }
    };
    if let Err(errs) = validate::validate_device_snapshot(&parsed) {
        violations.extend(errs);
    }
    if violations.is_empty() {
        Ok(parsed)
    } else {
        Err(ConformanceReport { violations })
    }
}

/// Strictly validate a raw JSON [`SectionSnapshot`] against `device.schema.json` and shared
/// semantic rules.
///
/// # Errors
///
/// Returns [`ConformanceReport`] containing all violations when validation fails.
pub fn validate_section_snapshot_json(value: &Value) -> Result<SectionSnapshot, ConformanceReport> {
    let mut violations = Vec::new();
    let schemas = schema::compiled_schemas().map_err(|e| ConformanceReport {
        violations: vec![e],
    })?;
    schema::run_validator(
        &schemas.section_snapshot,
        value,
        "SectionSnapshot",
        &mut violations,
    );
    let parsed: SectionSnapshot = match serde_json::from_value(value.clone()) {
        Ok(s) => s,
        Err(err) => {
            violations.push(format!("SectionSnapshot deserialization failed: {err}"));
            return Err(ConformanceReport { violations });
        }
    };
    if let Err(errs) = validate::validate_section_snapshot(&parsed) {
        violations.extend(errs);
    }
    if violations.is_empty() {
        Ok(parsed)
    } else {
        Err(ConformanceReport { violations })
    }
}

/// Strictly validate a raw JSON [`Snapshot`] (either `DeviceSnapshot` or `SectionSnapshot`).
///
/// # Errors
///
/// Returns [`ConformanceReport`] containing all violations when validation fails.
pub fn validate_snapshot_json(value: &Value) -> Result<Snapshot, ConformanceReport> {
    let mut violations = Vec::new();
    let schemas = schema::compiled_schemas().map_err(|e| ConformanceReport {
        violations: vec![e],
    })?;
    schema::run_validator(&schemas.snapshot, value, "Snapshot", &mut violations);
    let parsed: Snapshot = match serde_json::from_value(value.clone()) {
        Ok(s) => s,
        Err(err) => {
            violations.push(format!("Snapshot deserialization failed: {err}"));
            return Err(ConformanceReport { violations });
        }
    };
    if let Err(errs) = validate::validate_snapshot(&parsed) {
        violations.extend(errs);
    }
    if violations.is_empty() {
        Ok(parsed)
    } else {
        Err(ConformanceReport { violations })
    }
}

/// Strictly validate a JSON array of [`Metric`] entries against `device.schema.json`.
///
/// # Errors
///
/// Returns [`ConformanceReport`] containing all violations when validation fails.
pub fn validate_metrics_json(value: &Value) -> Result<Vec<Metric>, ConformanceReport> {
    let mut violations = Vec::new();
    let schemas = schema::compiled_schemas().map_err(|e| ConformanceReport {
        violations: vec![e],
    })?;
    let Some(items) = value.as_array() else {
        return Err(ConformanceReport {
            violations: vec!["metrics must be a JSON array".to_owned()],
        });
    };
    for (idx, item) in items.iter().enumerate() {
        schema::run_validator(
            &schemas.metric,
            item,
            &format!("metrics[{idx}]"),
            &mut violations,
        );
    }
    let parsed: Vec<Metric> = match serde_json::from_value(value.clone()) {
        Ok(m) => m,
        Err(err) => {
            violations.push(format!("Metric[] deserialization failed: {err}"));
            return Err(ConformanceReport { violations });
        }
    };
    if let Err(errs) = validate::validate_metrics(&parsed) {
        violations.extend(errs);
    }
    if violations.is_empty() {
        Ok(parsed)
    } else {
        Err(ConformanceReport { violations })
    }
}

/// Validate a raw JSON `DriverRpc v1` request against `driver-rpc.schema.json`.
///
/// # Errors
///
/// Returns [`ConformanceReport`] if schema or deserialization fails.
pub fn validate_rpc_request_json(value: &Value) -> Result<RpcRequest, ConformanceReport> {
    let mut violations = Vec::new();
    let schemas = schema::compiled_schemas().map_err(|e| ConformanceReport {
        violations: vec![e],
    })?;
    schema::run_validator(&schemas.rpc_request, value, "RpcRequest", &mut violations);
    let parsed: RpcRequest = match serde_json::from_value(value.clone()) {
        Ok(r) => r,
        Err(err) => {
            violations.push(format!("RpcRequest deserialization failed: {err}"));
            return Err(ConformanceReport { violations });
        }
    };
    if let Err(err) = parsed.parse_call() {
        violations.push(format!("RpcRequest params validation failed: {err}"));
    }
    if violations.is_empty() {
        Ok(parsed)
    } else {
        Err(ConformanceReport { violations })
    }
}

/// Validate a raw JSON `DriverRpc v1` response against `driver-rpc.schema.json`.
///
/// # Errors
///
/// Returns [`ConformanceReport`] if schema or deserialization fails.
pub fn validate_rpc_response_json(value: &Value) -> Result<RpcResponse, ConformanceReport> {
    let mut violations = Vec::new();
    let schemas = schema::compiled_schemas().map_err(|e| ConformanceReport {
        violations: vec![e],
    })?;
    schema::run_validator(&schemas.rpc_response, value, "RpcResponse", &mut violations);
    let parsed: RpcResponse = match serde_json::from_value(value.clone()) {
        Ok(r) => r,
        Err(err) => {
            violations.push(format!("RpcResponse deserialization failed: {err}"));
            return Err(ConformanceReport { violations });
        }
    };
    if violations.is_empty() {
        Ok(parsed)
    } else {
        Err(ConformanceReport { violations })
    }
}

/// Validate a raw JSON `DriverRpc v1` event against `driver-rpc.schema.json`.
///
/// # Errors
///
/// Returns [`ConformanceReport`] if schema or deserialization fails.
pub fn validate_rpc_event_json(value: &Value) -> Result<RpcEvent, ConformanceReport> {
    let mut violations = Vec::new();
    let schemas = schema::compiled_schemas().map_err(|e| ConformanceReport {
        violations: vec![e],
    })?;
    schema::run_validator(&schemas.rpc_event, value, "RpcEvent", &mut violations);
    let parsed: RpcEvent = match serde_json::from_value(value.clone()) {
        Ok(e) => e,
        Err(err) => {
            violations.push(format!("RpcEvent deserialization failed: {err}"));
            return Err(ConformanceReport { violations });
        }
    };
    if violations.is_empty() {
        Ok(parsed)
    } else {
        Err(ConformanceReport { violations })
    }
}

/// Run the full async conformance suite against a driver + raw `manifest.toml` + mock fixture candidates.
///
/// # Errors
///
/// Returns [`ConformanceReport`] listing every schema, manifest, localization, asset, or safety violation.
pub async fn verify_driver_conformance(
    driver: &dyn AudioDeviceDriver,
    manifest_toml: &str,
    candidates: &[DiscoveredDevice],
) -> Result<(), ConformanceReport> {
    let mut violations = Vec::new();

    let manifest = match validate_manifest_toml(manifest_toml) {
        Ok(m) => m,
        Err(rep) => {
            violations.extend(rep.violations);
            return Err(ConformanceReport { violations });
        }
    };
    if manifest.driver_id != driver.driver_id() {
        violations.push(format!(
            "manifest driver_id ({}) != driver.driver_id() ({})",
            manifest.driver_id,
            driver.driver_id()
        ));
    }

    let matched_candidates: Vec<DiscoveredDevice> = candidates
        .iter()
        .filter(|c| manifest.matches(c))
        .cloned()
        .collect();
    if matched_candidates.is_empty() {
        violations.push("manifest [[match]] rules matched zero conformance candidates".to_owned());
        return Err(ConformanceReport { violations });
    }

    let bindings = driver.probe_devices(&matched_candidates);
    let Some(binding) = bindings.into_iter().next() else {
        violations
            .push("driver.probe_devices returned empty list for conformance fixture".to_owned());
        return Err(ConformanceReport { violations });
    };
    if let Err(errs) = validate::validate_device_binding(&binding) {
        violations.extend(errs);
    }
    if binding.descriptor.driver_id != driver.driver_id() {
        violations.push(format!(
            "probed descriptor driver_id ({}) != driver.driver_id() ({})",
            binding.descriptor.driver_id,
            driver.driver_id()
        ));
    }

    if let Some(asset_id) = binding.descriptor.visual.asset_id.as_deref() {
        match driver.get_asset(asset_id) {
            None => violations.push(format!("missing declared asset_id {asset_id:?}")),
            Some(asset) => {
                if asset.bytes.is_empty() {
                    violations.push(format!("asset {asset_id:?} returned empty bytes"));
                }
                if asset.mime_type != "image/png" {
                    violations.push(format!(
                        "asset {asset_id:?} mime_type must be \"image/png\", got {:?}",
                        asset.mime_type
                    ));
                }
            }
        }
    }
    if driver.get_asset("__conformance_missing_asset__").is_some() {
        violations.push("get_asset returned Some for unregistered asset_id".to_owned());
    }

    let selected: Vec<DiscoveredDevice> = matched_candidates
        .into_iter()
        .filter(|c| binding.endpoint_ids.contains(&c.endpoint_id))
        .collect();
    let matched = MatchedDevice {
        binding,
        candidates: selected,
    };

    let mut session = match driver.open_session(&matched, EventSink::noop()).await {
        Ok(s) => s,
        Err(err) => {
            violations.push(format!("open_session failed: {err}"));
            return Err(ConformanceReport { violations });
        }
    };

    verify_session_locales_and_gates(&mut *session, &mut violations).await;
    session.close().await;

    if violations.is_empty() {
        Ok(())
    } else {
        Err(ConformanceReport { violations })
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "sequential conformance checks over locales, metrics, sections, and consistency"
)]
async fn verify_session_locales_and_gates(
    session: &mut dyn AudioDeviceSession,
    violations: &mut Vec<String>,
) {
    let en = Locale::parse("en");
    let ru = Locale::parse("ru_RU.UTF-8");
    let unknown = Locale::parse("zz_ZZ");

    let mut baseline_overview: Option<DeviceSnapshot> = None;
    for (tag, loc) in [("en", &en), ("ru_RU.UTF-8", &ru), ("zz_ZZ", &unknown)] {
        match session.read_overview(loc).await {
            Ok(snap) => {
                if tag == "zz_ZZ" && snap.locale != "en" {
                    violations.push(format!(
                        "unknown locale zz_ZZ must fall back to \"en\", got {:?}",
                        snap.locale
                    ));
                }
                match serde_json::to_value(&snap) {
                    Ok(json) => {
                        if let Err(rep) = validate_device_snapshot_json(&json) {
                            violations.extend(
                                rep.violations
                                    .into_iter()
                                    .map(|v| format!("overview[{tag}]: {v}")),
                            );
                        }
                    }
                    Err(err) => violations.push(format!("overview[{tag}] serialize error: {err}")),
                }
                if tag == "en" {
                    baseline_overview = Some(snap);
                }
            }
            Err(err) => violations.push(format!("read_overview({tag}) failed: {err}")),
        }
    }

    match session.read_metrics(&en).await {
        Ok(metrics) => match serde_json::to_value(&metrics) {
            Ok(val) => {
                if let Err(rep) = validate_metrics_json(&val) {
                    violations.extend(rep.violations);
                }
            }
            Err(err) => violations.push(format!("read_metrics serialize error: {err}")),
        },
        Err(err) => violations.push(format!("read_metrics(en) failed: {err}")),
    }

    // Unknown section MUST return UnknownSection.
    match session
        .read_section("__conformance_nonexistent__", &en)
        .await
    {
        Err(err) if err.code == ContractErrorCode::UnknownSection => {}
        other => violations.push(format!(
            "read_section(nonexistent) expected UnknownSection, got {other:?}"
        )),
    }

    // Unknown control MUST return UnknownControl.
    match session
        .set_control(
            "__conformance_nonexistent__",
            ControlValue::Bool(true),
            Confirmation::Unconfirmed,
            &en,
        )
        .await
    {
        Err(err) if err.code == ContractErrorCode::UnknownControl => {}
        other => violations.push(format!(
            "set_control(nonexistent) expected UnknownControl, got {other:?}"
        )),
    }

    let Some(overview) = baseline_overview else {
        return;
    };

    for ctrl in &overview.quick_controls {
        check_control_safety(session, ctrl, &en, violations).await;
    }

    let mut en_sections = Vec::new();
    for sec in &overview.sections {
        for (tag, loc) in [("en", &en), ("zz_ZZ", &unknown)] {
            match session.read_section(&sec.id, loc).await {
                Ok(sec_snap) => {
                    if tag == "zz_ZZ" && sec_snap.locale != "en" {
                        violations.push(format!(
                            "section {} with unknown locale must fall back to \"en\", got {:?}",
                            sec.id, sec_snap.locale
                        ));
                    }
                    if let Ok(json) = serde_json::to_value(&sec_snap)
                        && let Err(rep) = validate_section_snapshot_json(&json)
                    {
                        violations.extend(
                            rep.violations
                                .into_iter()
                                .map(|v| format!("section {}[{tag}]: {v}", sec.id)),
                        );
                    }
                    if tag == "en" {
                        for group in &sec_snap.groups {
                            for ctrl in &group.controls {
                                check_control_safety(session, ctrl, &en, violations).await;
                            }
                        }
                        en_sections.push(sec_snap);
                    }
                }
                Err(err) => {
                    violations.push(format!("read_section({}, {tag}) failed: {err}", sec.id));
                }
            }
        }
    }

    if let Err(errs) = validate::validate_device_consistency(&overview, &en_sections) {
        violations.extend(errs);
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive read-only and confirmation-gate checks across all control kinds"
)]
async fn check_control_safety(
    session: &mut dyn AudioDeviceSession,
    ctrl: &Control,
    en: &Locale,
    violations: &mut Vec<String>,
) {
    if !ctrl.writable {
        let res = match &ctrl.payload {
            ControlPayload::Action { .. } => session
                .invoke_action(
                    &ctrl.id,
                    ActionInput::default(),
                    Confirmation::Confirmed,
                    en,
                )
                .await
                .map(|_| ()),
            ControlPayload::Toggle { value } => session
                .set_control(
                    &ctrl.id,
                    ControlValue::Bool(!value),
                    Confirmation::Confirmed,
                    en,
                )
                .await
                .map(|_| ()),
            ControlPayload::Choice { value, .. } => session
                .set_control(
                    &ctrl.id,
                    ControlValue::String(value.clone()),
                    Confirmation::Confirmed,
                    en,
                )
                .await
                .map(|_| ()),
            ControlPayload::Range { value, .. } => session
                .set_control(
                    &ctrl.id,
                    ControlValue::Integer(*value),
                    Confirmation::Confirmed,
                    en,
                )
                .await
                .map(|_| ()),
            ControlPayload::Text { .. } | ControlPayload::Progress { .. } => session
                .set_control(
                    &ctrl.id,
                    ControlValue::String("illegal".to_owned()),
                    Confirmation::Confirmed,
                    en,
                )
                .await
                .map(|_| ()),
            _ => return,
        };
        match res {
            Err(err) if err.code == ContractErrorCode::ReadOnly => {}
            other => violations.push(format!(
                "read-only control {:?} must reject writes with READ_ONLY, got {other:?}",
                ctrl.id
            )),
        }
        return;
    }

    if ctrl.confirm.is_none() {
        return;
    }
    let res = match &ctrl.payload {
        ControlPayload::Action { options, .. } => {
            let args = ActionInput {
                option: options
                    .as_ref()
                    .and_then(|o| o.first())
                    .map(|o| o.value.clone()),
                local_file: None,
            };
            session
                .invoke_action(&ctrl.id, args, Confirmation::Unconfirmed, en)
                .await
                .map(|_| ())
        }
        ControlPayload::Toggle { value } => session
            .set_control(
                &ctrl.id,
                ControlValue::Bool(!value),
                Confirmation::Unconfirmed,
                en,
            )
            .await
            .map(|_| ()),
        ControlPayload::Choice { options, .. } => {
            let Some(opt) = options.first() else {
                return;
            };
            session
                .set_control(
                    &ctrl.id,
                    ControlValue::String(opt.value.clone()),
                    Confirmation::Unconfirmed,
                    en,
                )
                .await
                .map(|_| ())
        }
        ControlPayload::Range { value, .. } => session
            .set_control(
                &ctrl.id,
                ControlValue::Integer(*value),
                Confirmation::Unconfirmed,
                en,
            )
            .await
            .map(|_| ()),
        ControlPayload::Curve {
            revision,
            bands,
            extra_sliders,
            ..
        } => {
            let edit = CurveEdit {
                revision: revision.clone(),
                bands: bands
                    .iter()
                    .map(|b| CurveValueItem {
                        id: b.id.clone(),
                        value: b.value,
                    })
                    .collect(),
                extra_sliders: extra_sliders
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .map(|s| CurveValueItem {
                        id: s.id.clone(),
                        value: s.value,
                    })
                    .collect(),
            };
            session
                .set_control(
                    &ctrl.id,
                    ControlValue::Curve(edit),
                    Confirmation::Unconfirmed,
                    en,
                )
                .await
                .map(|_| ())
        }
        _ => return,
    };
    match res {
        Err(err) if err.code == ContractErrorCode::ConfirmationRequired => {}
        other => violations.push(format!(
            "confirm-gated control {:?} did not return ConfirmationRequired when unconfirmed: {other:?}",
            ctrl.id
        )),
    }
}
