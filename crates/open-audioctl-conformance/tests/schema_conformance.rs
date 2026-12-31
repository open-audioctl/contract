//! Integration tests verifying Draft 2020-12 JSON Schema conformance.

use open_audioctl_conformance::{
    validate_device_snapshot_json, validate_manifest_toml, validate_rpc_event_json,
    validate_rpc_request_json, validate_rpc_response_json, validate_section_snapshot_json,
};
use open_audioctl_contract::{
    ActionEmphasis, ChoiceOption, ChoicePresentation, ConfirmPrompt, Control, ControlGroup,
    ControlPayload, CurveBand, CurveExtraSlider, DeviceDescriptor, DeviceKind, DeviceSnapshot,
    DeviceVisual, Metric, MetricKind, MetricState, Notice, NoticeAction, NoticeCategory,
    ProgressState, RpcEvent, SectionDescriptor, SectionSnapshot, Severity,
};
use serde_json::json;

fn sample_descriptor() -> DeviceDescriptor {
    DeviceDescriptor {
        id: "dev1".to_owned(),
        driver_id: "sony".to_owned(),
        kind: DeviceKind::Headphones,
        vendor: "sony".to_owned(),
        model: "wh-1000xm6".to_owned(),
        display_name: "Sony WH-1000XM6".to_owned(),
        address: "AA:BB:CC:DD:EE:FF".to_owned(),
        visual: DeviceVisual {
            theme_icon: "audio-headphones".to_owned(),
            asset_id: None,
        },
    }
}

#[test]
fn snapshot_locales_must_be_trimmed_and_at_least_two_characters() {
    for (locale, valid) in [
        ("en", true),
        ("ru-RU", true),
        (" e ", false),
        ("en\n", false),
        ("\u{85}en", false),
        ("e", false),
    ] {
        let snapshot = DeviceSnapshot::v1(locale, sample_descriptor());
        let json = serde_json::to_value(&snapshot).expect("serialize overview");
        assert_eq!(
            open_audioctl_contract::validate::validate_device_snapshot(&snapshot).is_ok(),
            valid,
            "Rust validation for {locale:?}"
        );
        let section = SectionSnapshot::v1(locale, "dev1", "fw");
        let section_json = serde_json::to_value(&section).expect("serialize section");
        assert_eq!(
            validate_section_snapshot_json(&section_json).is_ok(),
            valid,
            "section conformance for {locale:?}"
        );
        let conformance = validate_device_snapshot_json(&json);
        if valid {
            assert_eq!(conformance.expect("valid locale"), snapshot);
        } else {
            let report = conformance.expect_err("invalid locale");
            assert!(
                report.violations.iter().any(|violation| {
                    violation.starts_with("DeviceSnapshot (/locale): schema violation:")
                }),
                "{report:?}"
            );
        }
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "single end-to-end fixture exercises all seven closed v1 control kinds together"
)]
fn roundtrips_all_seven_control_kinds_through_draft_2020_12() {
    let mut overview = DeviceSnapshot::v1("en", sample_descriptor());
    overview.writable = true;
    overview.primary_choice_id = Some("mode".to_owned());
    overview.metrics.push(Metric {
        id: "battery".to_owned(),
        kind: MetricKind::Battery,
        short_label: "Bat".to_owned(),
        label: "Battery".to_owned(),
        value_text: "80%".to_owned(),
        percent: Some(80),
        state: MetricState::Cached,
        charging: Some(true),
        tooltip: "Cached battery 80% (charging)".to_owned(),
    });
    overview.notices.push(Notice {
        id: "upd".to_owned(),
        severity: Severity::Positive,
        category: Some(NoticeCategory::UpdateAvailable),
        text: "Update available".to_owned(),
        actions: vec![NoticeAction::open_section("fw", "Open")],
    });
    overview.sections.push(SectionDescriptor {
        id: "fw".to_owned(),
        title: "Firmware".to_owned(),
        subtitle: "Updates".to_owned(),
        icon: "software-update-available".to_owned(),
        badge: true,
        refresh_action_id: Some("check_fw".to_owned()),
    });
    overview.quick_controls.push(Control {
        id: "mode".to_owned(),
        label: "Mode".to_owned(),
        hint: None,
        writable: true,
        disabled_reason: None,
        confirm: None,
        expects_reconnect: None,
        payload: ControlPayload::Choice {
            value: "anc".to_owned(),
            presentation: ChoicePresentation::Segmented,
            options: vec![
                ChoiceOption {
                    value: "anc".to_owned(),
                    label: "ANC".to_owned(),
                    hint: None,
                    icon: Some("audio-volume-muted".to_owned()),
                    confirm: None,
                },
                ChoiceOption {
                    value: "off".to_owned(),
                    label: "Off".to_owned(),
                    hint: None,
                    icon: None,
                    confirm: None,
                },
            ],
        },
    });

    let ov_json = serde_json::to_value(&overview).expect("serialize overview");
    let ov_back = validate_device_snapshot_json(&ov_json).expect("overview valid");
    assert_eq!(ov_back, overview);

    let mut sec = SectionSnapshot::v1("en", "dev1", "fw");
    sec.groups.push(ControlGroup {
        id: "all".to_owned(),
        title: Some("All Kinds".to_owned()),
        controls: vec![
            Control {
                id: "toggle1".to_owned(),
                label: "Toggle".to_owned(),
                hint: None,
                writable: true,
                disabled_reason: None,
                confirm: None,
                expects_reconnect: None,
                payload: ControlPayload::Toggle { value: true },
            },
            Control {
                id: "choice1".to_owned(),
                label: "Choice".to_owned(),
                hint: None,
                writable: true,
                disabled_reason: None,
                confirm: None,
                expects_reconnect: None,
                payload: ControlPayload::Choice {
                    value: "a".to_owned(),
                    presentation: ChoicePresentation::Dropdown,
                    options: vec![ChoiceOption {
                        value: "a".to_owned(),
                        label: "A".to_owned(),
                        hint: Some("Option A".to_owned()),
                        icon: None,
                        confirm: Some(ConfirmPrompt {
                            severity: Severity::Warning,
                            text: "Switch?".to_owned(),
                            confirm_label: "Yes".to_owned(),
                            cancel_label: "No".to_owned(),
                        }),
                    }],
                },
            },
            Control {
                id: "range1".to_owned(),
                label: "Range".to_owned(),
                hint: None,
                writable: true,
                disabled_reason: None,
                confirm: None,
                expects_reconnect: None,
                payload: ControlPayload::Range {
                    value: 10,
                    min: 0,
                    max: 20,
                    step: 2,
                    unit: Some("dB".to_owned()),
                    formatted_value: Some("+10 dB".to_owned()),
                },
            },
            Control {
                id: "curve1".to_owned(),
                label: "Curve".to_owned(),
                hint: None,
                writable: true,
                disabled_reason: None,
                confirm: None,
                expects_reconnect: None,
                payload: ControlPayload::Curve {
                    revision: "rev-1".to_owned(),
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
                            value: 2,
                        },
                    ],
                    min: -6,
                    max: 6,
                    step: 1,
                    unit: "dB".to_owned(),
                    extra_sliders: Some(vec![CurveExtraSlider {
                        id: "bass".to_owned(),
                        label: "Clear Bass".to_owned(),
                        value: 0,
                        min: -10,
                        max: 10,
                        step: 1,
                        unit: Some("dB".to_owned()),
                    }]),
                    apply_label: "Apply".to_owned(),
                    cancel_label: "Cancel".to_owned(),
                },
            },
            Control {
                id: "action1".to_owned(),
                label: "Install".to_owned(),
                hint: None,
                writable: true,
                disabled_reason: None,
                confirm: None,
                expects_reconnect: Some(true),
                payload: ControlPayload::Action {
                    button_label: "Flash".to_owned(),
                    icon: Some("system-software-update".to_owned()),
                    emphasis: ActionEmphasis::Primary,
                    options: Some(vec![ChoiceOption {
                        value: "earbuds".to_owned(),
                        label: "Earbuds".to_owned(),
                        hint: None,
                        icon: None,
                        confirm: None,
                    }]),
                    accepts_local_file: Some(true),
                },
            },
            Control {
                id: "progress1".to_owned(),
                label: "Update Progress".to_owned(),
                hint: None,
                writable: false,
                disabled_reason: None,
                confirm: None,
                expects_reconnect: None,
                payload: ControlPayload::Progress {
                    state: ProgressState::Running,
                    stage_title: Some("Earbuds".to_owned()),
                    step_text: "Downloading".to_owned(),
                    percent: 42,
                    detail: Some("42%".to_owned()),
                    cancellable: true,
                    cancel_action_id: Some("cancel_fw".to_owned()),
                    cancel_label: Some("Cancel".to_owned()),
                    error: None,
                },
            },
            Control {
                id: "text1".to_owned(),
                label: "Release Notes".to_owned(),
                hint: None,
                writable: false,
                disabled_reason: None,
                confirm: None,
                expects_reconnect: None,
                payload: ControlPayload::Text {
                    value: "v1.0.4".to_owned(),
                    monospace: Some(true),
                    url: Some("https://example.com/notes".to_owned()),
                },
            },
        ],
    });

    let sec_json = serde_json::to_value(&sec).expect("serialize section");
    let sec_back = validate_section_snapshot_json(&sec_json).expect("section valid");
    assert_eq!(sec_back, sec);

    // RpcEvent roundtrips including route_changed null/string.
    let ev = RpcEvent::route_changed("dev1", None);
    let ev_val = serde_json::to_value(&ev).expect("serialize event");
    assert_eq!(validate_rpc_event_json(&ev_val).expect("event valid"), ev);
}

#[test]
fn rejects_escape_hatches_nested_unknowns_bad_enums_duplicates_and_empty_bt_rule() {
    let bad_vendor = json!({
        "schemaVersion": "1.0",
        "locale": "en",
        "device": {
            "id": "dev1", "driverId": "sony", "kind": "headphones",
            "vendor": "sony", "model": "wh-1000xm6", "displayName": "Sony WH-1000XM6",
            "address": "AA:BB:CC:DD:EE:FF", "visual": { "themeIcon": "audio-headphones" }
        },
        "connected": true, "writable": true,
        "metrics": [], "quickControls": [], "notices": [], "sections": [],
        "vendorMeta": { "hack": true }
    });
    assert!(validate_device_snapshot_json(&bad_vendor).is_err());

    let bad_style = json!({
        "schemaVersion": "1.0", "locale": "en", "deviceId": "dev1", "sectionId": "mic",
        "notices": [],
        "groups": [{
            "id": "main",
            "controls": [{
                "id": "gain", "kind": "range", "label": "Gain", "writable": true,
                "value": 10, "min": 0, "max": 36, "step": 1, "style": "special"
            }]
        }]
    });
    assert!(validate_section_snapshot_json(&bad_style).is_err());

    let bad_nested = json!({
        "schemaVersion": "1.0", "locale": "en", "deviceId": "dev1", "sectionId": "mic",
        "notices": [],
        "groups": [{
            "id": "main",
            "controls": [{
                "id": "pat", "kind": "choice", "label": "Pattern", "writable": true,
                "value": "a", "presentation": "carousel",
                "options": [{ "value": "a", "label": "A", "extra": 1 }]
            }]
        }]
    });
    assert!(validate_section_snapshot_json(&bad_nested).is_err());

    let bad_dup_and_cancel = json!({
        "schemaVersion": "1.0", "locale": "en", "deviceId": "dev1", "sectionId": "fw",
        "notices": [],
        "groups": [{
            "id": "g1",
            "controls": [
                {
                    "id": "p", "kind": "progress", "label": "Prog", "writable": false,
                    "state": "running", "stepText": "Flashing", "percent": 50,
                    "cancellable": false, "cancelLabel": "Stop"
                },
                {
                    "id": "p", "kind": "text", "label": "Dup", "writable": false,
                    "value": "ok"
                }
            ]
        }]
    });
    assert!(validate_section_snapshot_json(&bad_dup_and_cancel).is_err());

    let empty_bt_manifest = r#"
schema_version = 1
driver_id = "badbt"
contract_version = "1.0"
exec = "/usr/lib/open-audioctl/drivers/badbt"

[[match]]
transport = "bluetooth"
"#;
    assert!(validate_manifest_toml(empty_bt_manifest).is_err());

    let bad_url = json!({
        "schemaVersion": "1.0", "locale": "en", "deviceId": "dev1", "sectionId": "fw",
        "notices": [],
        "groups": [{
            "id": "g1",
            "controls": [{
                "id": "notes", "kind": "text", "label": "Notes", "writable": false,
                "value": "Release", "url": "http://insecure.example.com/notes"
            }]
        }]
    });
    assert!(validate_section_snapshot_json(&bad_url).is_err());

    assert!(
        validate_rpc_request_json(&json!({
            "rpcVersion": "1.0", "id": 0, "method": "hello", "params": {}
        }))
        .is_err()
    );
    assert!(
        validate_rpc_response_json(&json!({
            "rpcVersion": "1.0", "id": 1, "result": null
        }))
        .is_err()
    );
}
