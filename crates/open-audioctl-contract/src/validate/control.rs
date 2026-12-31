//! Semantic validation for [`Control`], [`ControlValue`], and [`ActionInput`].

use std::collections::{BTreeMap, BTreeSet};

use crate::control::{
    ActionInput, ChoiceOption, ConfirmPrompt, Control, ControlPayload, ControlValue,
};
use crate::driver::{ContractError, ContractErrorCode};

use super::require_non_empty;

/// Check `min <= value <= max` and `(value - min) % step == 0` using overflow-free `i128` math.
#[must_use]
pub fn value_in_stepped_range(value: i64, min: i64, max: i64, step: i64) -> bool {
    if step < 1 || min > max || value < min || value > max {
        return false;
    }
    let delta = i128::from(value) - i128::from(min);
    let step128 = i128::from(step);
    delta % step128 == 0
}

/// Validate a [`ConfirmPrompt`].
pub fn validate_confirm(confirm: &ConfirmPrompt, ctx: &str, violations: &mut Vec<String>) {
    require_non_empty(&confirm.text, &format!("{ctx}.text"), violations);
    require_non_empty(
        &confirm.confirm_label,
        &format!("{ctx}.confirmLabel"),
        violations,
    );
    require_non_empty(
        &confirm.cancel_label,
        &format!("{ctx}.cancelLabel"),
        violations,
    );
}

/// Validate a single [`Control`] and its kind-specific payload.
pub fn validate_control(control: &Control, violations: &mut Vec<String>) {
    require_non_empty(&control.id, "control.id", violations);
    require_non_empty(
        &control.label,
        &format!("control({}).label", control.id),
        violations,
    );
    if let Some(hint) = &control.hint {
        require_non_empty(hint, &format!("control({}).hint", control.id), violations);
    }
    if let Some(reason) = &control.disabled_reason {
        require_non_empty(
            reason,
            &format!("control({}).disabledReason", control.id),
            violations,
        );
    }
    if let Some(confirm) = &control.confirm {
        validate_confirm(
            confirm,
            &format!("control({}).confirm", control.id),
            violations,
        );
    }
    validate_control_payload(control, violations);
}

/// Validate a [`ControlValue`] against the declared [`Control`] schema without clamping.
///
/// # Errors
///
/// Returns [`ContractErrorCode::ReadOnly`], [`ContractErrorCode::PreconditionFailed`] (stale curve
/// revision), or [`ContractErrorCode::InvalidArgs`] on type/range/step/option mismatch.
#[expect(
    clippy::too_many_lines,
    reason = "exhaustive validation across all ControlPayload x ControlValue variants"
)]
pub fn validate_control_write(
    control: &Control,
    value: &ControlValue,
) -> Result<(), ContractError> {
    if !control.writable {
        return Err(ContractError::read_only(&control.id));
    }
    match (&control.payload, value) {
        (ControlPayload::Toggle { .. }, ControlValue::Bool(_)) => Ok(()),
        (ControlPayload::Choice { options, .. }, ControlValue::String(selected)) => {
            if options.iter().any(|o| o.value == *selected) {
                Ok(())
            } else {
                Err(ContractError::invalid_args(format!(
                    "unsupported option {selected:?} for control {:?}",
                    control.id
                )))
            }
        }
        (ControlPayload::Range { min, max, step, .. }, ControlValue::Integer(v)) => {
            if !value_in_stepped_range(*v, *min, *max, *step) {
                return Err(ContractError::invalid_args(format!(
                    "value {v} out of bounds [{min}..={max}] step {step} for control {:?}",
                    control.id
                )));
            }
            Ok(())
        }
        (
            ControlPayload::Curve {
                revision,
                bands,
                min,
                max,
                step,
                extra_sliders,
                ..
            },
            ControlValue::Curve(edit),
        ) => {
            if edit.revision != *revision {
                return Err(ContractError::new(
                    ContractErrorCode::PreconditionFailed,
                    format!(
                        "stale curve revision for control {:?}: expected {revision:?}, got {:?}",
                        control.id, edit.revision
                    ),
                ));
            }
            if edit.bands.len() < 2 {
                return Err(ContractError::invalid_args(format!(
                    "curve {:?} requires at least two bands",
                    control.id
                )));
            }
            if edit.bands.len() != bands.len() {
                return Err(ContractError::invalid_args(format!(
                    "curve {:?} expects {} bands, got {}",
                    control.id,
                    bands.len(),
                    edit.bands.len()
                )));
            }
            let expected_bands: BTreeSet<&str> = bands.iter().map(|b| b.id.as_str()).collect();
            let mut seen_bands = BTreeSet::new();
            for item in &edit.bands {
                if !expected_bands.contains(item.id.as_str()) {
                    return Err(ContractError::invalid_args(format!(
                        "unknown band {:?} in curve {:?}",
                        item.id, control.id
                    )));
                }
                if !seen_bands.insert(item.id.as_str()) {
                    return Err(ContractError::invalid_args(format!(
                        "duplicate band {:?} in curve {:?}",
                        item.id, control.id
                    )));
                }
                if !value_in_stepped_range(item.value, *min, *max, *step) {
                    return Err(ContractError::invalid_args(format!(
                        "band {:?} value {} out of bounds [{min}..={max}] step {step}",
                        item.id, item.value
                    )));
                }
            }
            let declared_extras = extra_sliders.as_deref().unwrap_or(&[]);
            if edit.extra_sliders.len() != declared_extras.len() {
                return Err(ContractError::invalid_args(format!(
                    "curve {:?} expects {} extraSliders, got {}",
                    control.id,
                    declared_extras.len(),
                    edit.extra_sliders.len()
                )));
            }
            let extra_map: BTreeMap<&str, (i64, i64, i64)> = declared_extras
                .iter()
                .map(|s| (s.id.as_str(), (s.min, s.max, s.step)))
                .collect();
            let mut seen_extras = BTreeSet::new();
            for item in &edit.extra_sliders {
                let Some(&(emin, emax, estep)) = extra_map.get(item.id.as_str()) else {
                    return Err(ContractError::invalid_args(format!(
                        "unknown extraSlider {:?} in curve {:?}",
                        item.id, control.id
                    )));
                };
                if !seen_extras.insert(item.id.as_str()) {
                    return Err(ContractError::invalid_args(format!(
                        "duplicate extraSlider {:?} in curve {:?}",
                        item.id, control.id
                    )));
                }
                if !value_in_stepped_range(item.value, emin, emax, estep) {
                    return Err(ContractError::invalid_args(format!(
                        "extraSlider {:?} value {} out of bounds [{emin}..={emax}] step {estep}",
                        item.id, item.value
                    )));
                }
            }
            Ok(())
        }
        (ControlPayload::Action { .. }, _) => Err(ContractError::invalid_args(format!(
            "control {:?} is an action; use invoke_action",
            control.id
        ))),
        (ControlPayload::Progress { .. } | ControlPayload::Text { .. }, _) => {
            Err(ContractError::read_only(&control.id))
        }
        _ => Err(ContractError::invalid_args(format!(
            "incompatible value type for control {:?}",
            control.id
        ))),
    }
}

/// Validate [`ActionInput`] against a declared [`ControlPayload::Action`].
///
/// # Errors
///
/// Returns [`ContractErrorCode::ReadOnly`] or [`ContractErrorCode::InvalidArgs`] if options or
/// local file path violate the action's contract.
pub fn validate_action_input(control: &Control, args: &ActionInput) -> Result<(), ContractError> {
    if !control.writable {
        return Err(ContractError::read_only(&control.id));
    }
    let ControlPayload::Action {
        options,
        accepts_local_file,
        ..
    } = &control.payload
    else {
        return Err(ContractError::invalid_args(format!(
            "control {:?} is not an action",
            control.id
        )));
    };
    if let Some(path) = &args.local_file {
        if *accepts_local_file != Some(true) {
            return Err(ContractError::invalid_args(format!(
                "action {:?} does not accept localFile",
                control.id
            )));
        }
        if !path.starts_with('/') || path.trim().is_empty() {
            return Err(ContractError::invalid_args(
                "localFile must be an absolute path",
            ));
        }
    }
    match options {
        Some(opts) => {
            if let Some(selected) = &args.option {
                if !opts.iter().any(|o| o.value == *selected) {
                    return Err(ContractError::invalid_args(format!(
                        "unsupported option {selected:?} for action {:?}",
                        control.id
                    )));
                }
            } else if args.local_file.is_none() && opts.len() > 1 {
                return Err(ContractError::invalid_args(format!(
                    "action {:?} requires an explicit option selection",
                    control.id
                )));
            }
        }
        None => {
            if args.option.is_some() {
                return Err(ContractError::invalid_args(format!(
                    "action {:?} does not accept option",
                    control.id
                )));
            }
        }
    }
    Ok(())
}

fn validate_options(options: &[ChoiceOption], ctx: &str, violations: &mut Vec<String>) {
    if options.is_empty() {
        violations.push(format!("{ctx}: options must not be empty"));
        return;
    }
    let mut values = BTreeSet::new();
    for o in options {
        require_non_empty(&o.value, &format!("{ctx}.option.value"), violations);
        if !values.insert(o.value.as_str()) {
            violations.push(format!("{ctx}: duplicate option value {:?}", o.value));
        }
        require_non_empty(
            &o.label,
            &format!("{ctx}.option({}).label", o.value),
            violations,
        );
        if let Some(hint) = &o.hint {
            require_non_empty(hint, &format!("{ctx}.option({}).hint", o.value), violations);
        }
        if let Some(icon) = &o.icon {
            require_non_empty(icon, &format!("{ctx}.option({}).icon", o.value), violations);
        }
        if let Some(confirm) = &o.confirm {
            validate_confirm(
                confirm,
                &format!("{ctx}.option({}).confirm", o.value),
                violations,
            );
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive validation across all seven closed v1 ControlPayload kinds"
)]
fn validate_control_payload(control: &Control, violations: &mut Vec<String>) {
    let id = &control.id;
    match &control.payload {
        ControlPayload::Toggle { .. } => {}
        ControlPayload::Choice { value, options, .. } => {
            validate_options(options, &format!("control({id})"), violations);
            if !options.iter().any(|o| o.value == *value) {
                violations.push(format!(
                    "control({id}): selected choice value {value:?} is not present in options"
                ));
            }
        }
        ControlPayload::Range {
            value,
            min,
            max,
            step,
            formatted_value,
            ..
        } => {
            if *step < 1 || min > max {
                violations.push(format!("control({id}): invalid range bounds/step"));
            } else if !value_in_stepped_range(*value, *min, *max, *step) {
                violations.push(format!(
                    "control({id}): value {value} not in [{min}..={max}] step {step}"
                ));
            }
            if let Some(fmt) = formatted_value {
                require_non_empty(fmt, &format!("control({id}).formattedValue"), violations);
            }
        }
        ControlPayload::Curve {
            revision,
            bands,
            min,
            max,
            step,
            unit,
            extra_sliders,
            apply_label,
            cancel_label,
        } => {
            require_non_empty(revision, &format!("control({id}).revision"), violations);
            if bands.len() < 2 || *step < 1 || min > max {
                violations.push(format!("control({id}): invalid curve bands/bounds/step"));
            }
            let mut band_ids = BTreeSet::new();
            for band in bands {
                require_non_empty(&band.id, &format!("control({id}).band.id"), violations);
                if !band_ids.insert(band.id.as_str()) {
                    violations.push(format!("control({id}): duplicate band id {:?}", band.id));
                }
                require_non_empty(
                    &band.short_label,
                    &format!("control({id}).band({}).shortLabel", band.id),
                    violations,
                );
                require_non_empty(
                    &band.full_label,
                    &format!("control({id}).band({}).fullLabel", band.id),
                    violations,
                );
                if *step >= 1
                    && min <= max
                    && !value_in_stepped_range(band.value, *min, *max, *step)
                {
                    violations.push(format!(
                        "control({id}): band {:?} value {} not in [{min}..={max}] step {step}",
                        band.id, band.value
                    ));
                }
            }
            if let Some(sliders) = extra_sliders {
                let mut slider_ids = BTreeSet::new();
                for slider in sliders {
                    require_non_empty(
                        &slider.id,
                        &format!("control({id}).extraSlider.id"),
                        violations,
                    );
                    if !slider_ids.insert(slider.id.as_str()) {
                        violations.push(format!(
                            "control({id}): duplicate extraSlider id {:?}",
                            slider.id
                        ));
                    }
                    require_non_empty(
                        &slider.label,
                        &format!("control({id}).extraSlider({}).label", slider.id),
                        violations,
                    );
                    if !value_in_stepped_range(slider.value, slider.min, slider.max, slider.step) {
                        violations.push(format!(
                            "control({id}): extraSlider {:?} value {} not in [{}..={}] step {}",
                            slider.id, slider.value, slider.min, slider.max, slider.step
                        ));
                    }
                }
            }
            require_non_empty(unit, &format!("control({id}).unit"), violations);
            require_non_empty(
                apply_label,
                &format!("control({id}).applyLabel"),
                violations,
            );
            require_non_empty(
                cancel_label,
                &format!("control({id}).cancelLabel"),
                violations,
            );
        }
        ControlPayload::Action {
            button_label,
            icon,
            options,
            ..
        } => {
            require_non_empty(
                button_label,
                &format!("control({id}).buttonLabel"),
                violations,
            );
            if let Some(ic) = icon {
                require_non_empty(ic, &format!("control({id}).icon"), violations);
            }
            if let Some(opts) = options {
                validate_options(opts, &format!("control({id})"), violations);
            }
        }
        ControlPayload::Progress {
            stage_title,
            step_text,
            percent,
            detail,
            cancellable,
            cancel_action_id,
            cancel_label,
            error,
            ..
        } => {
            if control.writable {
                violations.push(format!("control({id}): progress must have writable=false"));
            }
            if *percent > 100 {
                violations.push(format!("control({id}): progress percent {percent} > 100"));
            }
            require_non_empty(step_text, &format!("control({id}).stepText"), violations);
            if let Some(t) = stage_title {
                require_non_empty(t, &format!("control({id}).stageTitle"), violations);
            }
            if let Some(d) = detail {
                require_non_empty(d, &format!("control({id}).detail"), violations);
            }
            if let Some(e) = error {
                require_non_empty(e, &format!("control({id}).error"), violations);
            }
            if *cancellable {
                match cancel_action_id {
                    Some(aid) => {
                        require_non_empty(
                            aid,
                            &format!("control({id}).cancelActionId"),
                            violations,
                        );
                    }
                    None => violations.push(format!(
                        "control({id}): cancellable progress requires cancelActionId"
                    )),
                }
                match cancel_label {
                    Some(lbl) => {
                        require_non_empty(lbl, &format!("control({id}).cancelLabel"), violations);
                    }
                    None => violations.push(format!(
                        "control({id}): cancellable progress requires cancelLabel"
                    )),
                }
            } else {
                if cancel_action_id.is_some() {
                    violations.push(format!(
                        "control({id}): non-cancellable progress must omit cancelActionId"
                    ));
                }
                if cancel_label.is_some() {
                    violations.push(format!(
                        "control({id}): non-cancellable progress must omit cancelLabel"
                    ));
                }
            }
        }
        ControlPayload::Text { url, .. } => {
            if control.writable {
                violations.push(format!("control({id}): text must have writable=false"));
            }
            if let Some(u) = url {
                let rest = u.strip_prefix("https://");
                if rest.is_none_or(|r| r.is_empty() || r.chars().any(char::is_whitespace)) {
                    violations.push(format!(
                        "control({id}): text.url must be a valid https:// URL without whitespace"
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{CurveBand, CurveEdit, CurveValueItem};

    #[test]
    fn stepped_range_handles_i64_extremes_without_overflow() {
        assert!(value_in_stepped_range(i64::MIN, i64::MIN, i64::MAX, 1));
        assert!(value_in_stepped_range(i64::MAX, i64::MIN, i64::MAX, 1));
        assert!(!value_in_stepped_range(5, 0, 10, 2));
        assert!(value_in_stepped_range(6, 0, 10, 2));
    }

    #[test]
    fn curve_write_checks_revision_and_rejects_duplicates() {
        let ctrl = Control {
            id: "eq".to_owned(),
            label: "EQ".to_owned(),
            hint: None,
            writable: true,
            disabled_reason: None,
            confirm: None,
            expects_reconnect: None,
            payload: ControlPayload::Curve {
                revision: "slot-custom1-v1".to_owned(),
                bands: vec![
                    CurveBand {
                        id: "63".to_owned(),
                        short_label: "63".to_owned(),
                        full_label: "63 Hz".to_owned(),
                        value: 0,
                    },
                    CurveBand {
                        id: "1000".to_owned(),
                        short_label: "1k".to_owned(),
                        full_label: "1 kHz".to_owned(),
                        value: 0,
                    },
                ],
                min: -6,
                max: 6,
                step: 1,
                unit: "dB".to_owned(),
                extra_sliders: None,
                apply_label: "Apply".to_owned(),
                cancel_label: "Cancel".to_owned(),
            },
        };

        let stale = ControlValue::Curve(CurveEdit {
            revision: "old".to_owned(),
            bands: vec![
                CurveValueItem {
                    id: "63".to_owned(),
                    value: 1,
                },
                CurveValueItem {
                    id: "1000".to_owned(),
                    value: 2,
                },
            ],
            extra_sliders: Vec::new(),
        });
        assert_eq!(
            validate_control_write(&ctrl, &stale).unwrap_err().code,
            ContractErrorCode::PreconditionFailed
        );

        let dup = ControlValue::Curve(CurveEdit {
            revision: "slot-custom1-v1".to_owned(),
            bands: vec![
                CurveValueItem {
                    id: "63".to_owned(),
                    value: 1,
                },
                CurveValueItem {
                    id: "63".to_owned(),
                    value: 2,
                },
            ],
            extra_sliders: Vec::new(),
        });
        assert_eq!(
            validate_control_write(&ctrl, &dup).unwrap_err().code,
            ContractErrorCode::InvalidArgs
        );

        let mut single_band_ctrl = ctrl;
        let ControlPayload::Curve { bands, .. } = &mut single_band_ctrl.payload else {
            panic!("expected a curve control");
        };
        bands.truncate(1);
        let single_band_edit = ControlValue::Curve(CurveEdit {
            revision: "slot-custom1-v1".to_owned(),
            bands: vec![CurveValueItem {
                id: "63".to_owned(),
                value: 1,
            }],
            extra_sliders: Vec::new(),
        });
        assert_eq!(
            validate_control_write(&single_band_ctrl, &single_band_edit)
                .unwrap_err()
                .code,
            ContractErrorCode::InvalidArgs
        );
    }
}
