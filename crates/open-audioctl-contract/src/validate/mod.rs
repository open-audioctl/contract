//! Shared semantic validation rules enforced at runtime boundaries and by `open-audioctl-conformance`.

mod control;

use std::collections::{BTreeMap, BTreeSet};

use crate::SCHEMA_VERSION_V1;
use crate::control::{Control, ControlPayload, SectionDescriptor};
use crate::device::{
    DeviceDescriptor, DeviceSnapshot, Metric, MetricKind, MetricState, Notice, NoticeAction,
    SectionSnapshot, Snapshot,
};
use crate::driver::DeviceBinding;
use crate::manifest::is_valid_driver_id;

pub use self::control::{
    validate_action_input, validate_confirm, validate_control, validate_control_write,
    value_in_stepped_range,
};

/// Validate a [`DeviceSnapshot`] semantically.
///
/// # Errors
///
/// Returns all violated contract invariants.
pub fn validate_device_snapshot(snap: &DeviceSnapshot) -> Result<(), Vec<String>> {
    let mut violations = Vec::new();
    validate_device_snapshot_into(snap, &mut violations);
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Validate a [`SectionSnapshot`] semantically.
///
/// # Errors
///
/// Returns all violated contract invariants.
pub fn validate_section_snapshot(snap: &SectionSnapshot) -> Result<(), Vec<String>> {
    let mut violations = Vec::new();
    validate_section_snapshot_into(snap, &mut violations);
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Validate either variant of a [`Snapshot`].
///
/// # Errors
///
/// Returns all violated contract invariants.
pub fn validate_snapshot(snap: &Snapshot) -> Result<(), Vec<String>> {
    match snap {
        Snapshot::Overview(o) => validate_device_snapshot(o),
        Snapshot::Section(s) => validate_section_snapshot(s),
    }
}

/// Validate a standalone list of [`Metric`] entries (e.g. from `read_metrics`).
///
/// # Errors
///
/// Returns all violated contract invariants.
pub fn validate_metrics(metrics: &[Metric]) -> Result<(), Vec<String>> {
    let mut violations = Vec::new();
    validate_metrics_into(metrics, &mut violations);
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Validate a [`DeviceBinding`] produced by `probe_devices`.
///
/// # Errors
///
/// Returns all violated contract invariants.
pub fn validate_device_binding(binding: &DeviceBinding) -> Result<(), Vec<String>> {
    let mut violations = Vec::new();
    validate_descriptor(&binding.descriptor, &mut violations);
    if binding.endpoint_ids.is_empty() {
        violations.push("binding.endpointIds must not be empty".to_owned());
    }
    let mut seen = BTreeSet::new();
    for ep in &binding.endpoint_ids {
        require_non_empty(ep, "binding.endpointIds[]", &mut violations);
        if !seen.insert(ep.as_str()) {
            violations.push(format!("duplicate endpointId {ep:?} in binding"));
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Validate cross-snapshot invariants across an overview and all of its declared sections.
///
/// Checks that any control appearing in both `quickControls` and a section shares the same ID,
/// kind, and `writable` flag, and that command target IDs do not collide across sections.
///
/// # Errors
///
/// Returns all violated cross-snapshot invariants.
pub fn validate_device_consistency(
    overview: &DeviceSnapshot,
    sections: &[SectionSnapshot],
) -> Result<(), Vec<String>> {
    let mut violations = Vec::new();
    let quick_by_id: BTreeMap<&str, &Control> = overview
        .quick_controls
        .iter()
        .map(|c| (c.id.as_str(), c))
        .collect();
    let section_ids: BTreeSet<&str> = overview.sections.iter().map(|s| s.id.as_str()).collect();

    if let Some(sub_sec) = overview.subtitle_section_id.as_deref()
        && !section_ids.contains(sub_sec)
    {
        violations.push(format!(
            "subtitleSectionId {sub_sec:?} does not match any declared section"
        ));
    }

    let mut seen_in_sections: BTreeMap<&str, &str> = BTreeMap::new();
    for sec in sections {
        if sec.device_id != overview.device.id {
            violations.push(format!(
                "section {} deviceId {:?} != overview device.id {:?}",
                sec.section_id, sec.device_id, overview.device.id
            ));
        }
        for notice in &sec.notices {
            for act in &notice.actions {
                if let Some(target_sec) = act.section_id.as_deref()
                    && !section_ids.contains(target_sec)
                {
                    violations.push(format!(
                        "section {} notice {} references unknown sectionId {target_sec:?}",
                        sec.section_id, notice.id
                    ));
                }
            }
        }
        for group in &sec.groups {
            for ctrl in &group.controls {
                if let Some(quick) = quick_by_id.get(ctrl.id.as_str()) {
                    if control_kind_name(&quick.payload) != control_kind_name(&ctrl.payload) {
                        violations.push(format!(
                            "control {:?} has kind {} in quickControls but {} in section {}",
                            ctrl.id,
                            control_kind_name(&quick.payload),
                            control_kind_name(&ctrl.payload),
                            sec.section_id
                        ));
                    }
                    if quick.writable != ctrl.writable {
                        violations.push(format!(
                            "control {:?} has writable={} in quickControls but {} in section {}",
                            ctrl.id, quick.writable, ctrl.writable, sec.section_id
                        ));
                    }
                }
                if let Some(prev_sec) =
                    seen_in_sections.insert(ctrl.id.as_str(), sec.section_id.as_str())
                {
                    violations.push(format!(
                        "duplicate control target {:?} across sections {prev_sec:?} and {:?}",
                        ctrl.id, sec.section_id
                    ));
                }
            }
        }
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

fn validate_device_snapshot_into(snap: &DeviceSnapshot, violations: &mut Vec<String>) {
    if snap.schema_version != SCHEMA_VERSION_V1 {
        violations.push(format!(
            "schemaVersion must be {SCHEMA_VERSION_V1:?}, got {:?}",
            snap.schema_version
        ));
    }
    validate_locale(&snap.locale, violations);
    validate_descriptor(&snap.device, violations);

    if let Some(sub) = &snap.subtitle {
        require_non_empty(sub, "subtitle", violations);
    }
    if let Some(sub_sec) = &snap.subtitle_section_id {
        require_non_empty(sub_sec, "subtitleSectionId", violations);
    }
    if let Some(outs) = &snap.output_names {
        for o in outs {
            require_non_empty(o, "outputNames[]", violations);
        }
    }
    if let Some(ins) = &snap.input_names {
        for i in ins {
            require_non_empty(i, "inputNames[]", violations);
        }
    }

    validate_metrics_into(&snap.metrics, violations);

    let mut quick_ids = BTreeSet::new();
    for c in &snap.quick_controls {
        if !quick_ids.insert(c.id.as_str()) {
            violations.push(format!("duplicate quickControl id {:?}", c.id));
        }
        validate_control(c, violations);
    }

    if let Some(primary) = &snap.primary_choice_id {
        require_non_empty(primary, "primaryChoiceId", violations);
        match snap.quick_controls.iter().find(|c| c.id == *primary) {
            Some(ctrl) if matches!(ctrl.payload, ControlPayload::Choice { .. }) => {}
            Some(_) => violations.push(format!(
                "primaryChoiceId {primary:?} must reference a choice control in quickControls"
            )),
            None => violations.push(format!(
                "primaryChoiceId {primary:?} not found in quickControls"
            )),
        }
    }

    let mut section_ids = BTreeSet::new();
    for s in &snap.sections {
        if !section_ids.insert(s.id.as_str()) {
            violations.push(format!("duplicate section id {:?}", s.id));
        }
        validate_section_descriptor(s, violations);
    }

    validate_notices(&snap.notices, Some(&section_ids), "overview", violations);
}

fn validate_section_snapshot_into(snap: &SectionSnapshot, violations: &mut Vec<String>) {
    if snap.schema_version != SCHEMA_VERSION_V1 {
        violations.push(format!(
            "schemaVersion must be {SCHEMA_VERSION_V1:?}, got {:?}",
            snap.schema_version
        ));
    }
    validate_locale(&snap.locale, violations);
    require_non_empty(&snap.device_id, "deviceId", violations);
    require_non_empty(&snap.section_id, "sectionId", violations);

    validate_notices(&snap.notices, None, &snap.section_id, violations);

    let mut group_ids = BTreeSet::new();
    let mut ctrl_ids = BTreeSet::new();
    for g in &snap.groups {
        require_non_empty(&g.id, "group.id", violations);
        if !group_ids.insert(g.id.as_str()) {
            violations.push(format!("duplicate group id {:?}", g.id));
        }
        if let Some(title) = &g.title {
            require_non_empty(title, &format!("group({}).title", g.id), violations);
        }
        for c in &g.controls {
            if !ctrl_ids.insert(c.id.as_str()) {
                violations.push(format!(
                    "duplicate control id {:?} in section {:?}",
                    c.id, snap.section_id
                ));
            }
            validate_control(c, violations);
        }
    }
}

fn validate_descriptor(desc: &DeviceDescriptor, violations: &mut Vec<String>) {
    require_non_empty(&desc.id, "device.id", violations);
    if !is_valid_driver_id(&desc.driver_id) {
        violations.push(format!("invalid device.driverId {:?}", desc.driver_id));
    }
    require_non_empty(&desc.vendor, "device.vendor", violations);
    require_non_empty(&desc.model, "device.model", violations);
    require_non_empty(&desc.display_name, "device.displayName", violations);
    require_non_empty(&desc.address, "device.address", violations);
    require_non_empty(
        &desc.visual.theme_icon,
        "device.visual.themeIcon",
        violations,
    );
    if let Some(asset_id) = &desc.visual.asset_id {
        require_non_empty(asset_id, "device.visual.assetId", violations);
    }
}

fn validate_metrics_into(metrics: &[Metric], violations: &mut Vec<String>) {
    let mut ids = BTreeSet::new();
    for m in metrics {
        require_non_empty(&m.id, "metric.id", violations);
        if !ids.insert(m.id.as_str()) {
            violations.push(format!("duplicate metric id {:?}", m.id));
        }
        require_non_empty(
            &m.short_label,
            &format!("metric({}).shortLabel", m.id),
            violations,
        );
        require_non_empty(&m.label, &format!("metric({}).label", m.id), violations);
        require_non_empty(
            &m.value_text,
            &format!("metric({}).valueText", m.id),
            violations,
        );
        require_non_empty(&m.tooltip, &format!("metric({}).tooltip", m.id), violations);
        if let Some(pct) = m.percent
            && pct > 100
        {
            violations.push(format!("metric {} percent {} > 100", m.id, pct));
        }
        if let Some(charging) = m.charging {
            if m.kind != MetricKind::Battery {
                violations.push(format!(
                    "metric {}: charging is only allowed for battery metrics",
                    m.id
                ));
            } else if !matches!(m.state, MetricState::Cached | MetricState::Unavailable) {
                if m.state == MetricState::Charging && !charging {
                    violations.push(format!(
                        "metric {}: state=charging conflicts with charging=false",
                        m.id
                    ));
                }
                if charging && m.state != MetricState::Charging {
                    violations.push(format!(
                        "metric {}: charging=true requires state=charging for live readings",
                        m.id
                    ));
                }
            }
        }
    }
}

fn validate_section_descriptor(s: &SectionDescriptor, violations: &mut Vec<String>) {
    require_non_empty(&s.id, "section.id", violations);
    require_non_empty(&s.title, &format!("section({}).title", s.id), violations);
    require_non_empty(&s.icon, &format!("section({}).icon", s.id), violations);
    if let Some(refresh_id) = &s.refresh_action_id {
        require_non_empty(
            refresh_id,
            &format!("section({}).refreshActionId", s.id),
            violations,
        );
    }
}

fn validate_notices(
    notices: &[Notice],
    known_sections: Option<&BTreeSet<&str>>,
    ctx: &str,
    violations: &mut Vec<String>,
) {
    let mut ids = BTreeSet::new();
    for n in notices {
        require_non_empty(&n.id, &format!("{ctx}.notice.id"), violations);
        if !ids.insert(n.id.as_str()) {
            violations.push(format!("{ctx}: duplicate notice id {:?}", n.id));
        }
        require_non_empty(&n.text, &format!("{ctx}.notice({}).text", n.id), violations);
        for (idx, act) in n.actions.iter().enumerate() {
            validate_notice_action(
                act,
                known_sections,
                &format!("{ctx}.notice({}).actions[{idx}]", n.id),
                violations,
            );
        }
    }
}

fn validate_notice_action(
    act: &NoticeAction,
    known_sections: Option<&BTreeSet<&str>>,
    ctx: &str,
    violations: &mut Vec<String>,
) {
    require_non_empty(&act.label, &format!("{ctx}.label"), violations);
    if let Some(icon) = &act.icon {
        require_non_empty(icon, &format!("{ctx}.icon"), violations);
    }
    if let Some(confirm) = &act.confirm {
        validate_confirm(confirm, &format!("{ctx}.confirm"), violations);
    }
    match (&act.action_id, &act.section_id) {
        (Some(aid), None) => require_non_empty(aid, &format!("{ctx}.actionId"), violations),
        (None, Some(sid)) => {
            require_non_empty(sid, &format!("{ctx}.sectionId"), violations);
            if let Some(sections) = known_sections
                && !sections.contains(sid.as_str())
            {
                violations.push(format!("{ctx}: unknown sectionId {sid:?}"));
            }
        }
        (Some(_), Some(_)) => {
            violations.push(format!(
                "{ctx}: actionId and sectionId are mutually exclusive"
            ));
        }
        (None, None) => {
            violations.push(format!("{ctx}: must specify either actionId or sectionId"));
        }
    }
}

const fn control_kind_name(payload: &ControlPayload) -> &'static str {
    match payload {
        ControlPayload::Toggle { .. } => "toggle",
        ControlPayload::Choice { .. } => "choice",
        ControlPayload::Range { .. } => "range",
        ControlPayload::Curve { .. } => "curve",
        ControlPayload::Action { .. } => "action",
        ControlPayload::Progress { .. } => "progress",
        ControlPayload::Text { .. } => "text",
    }
}

fn validate_locale(locale: &str, violations: &mut Vec<String>) {
    if locale != locale.trim() || locale.chars().take(2).count() < 2 {
        violations.push("locale must contain at least two characters and be trimmed".to_owned());
    }
}

pub(super) fn require_non_empty(val: &str, ctx: &str, violations: &mut Vec<String>) {
    if val.trim().is_empty() {
        violations.push(format!("{ctx}: must not be empty"));
    }
}
