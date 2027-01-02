"""Exercise recommendation compilation with synthetic device data."""

from pathlib import Path

import pytest

from scripts import generate_catalog as catalog


@pytest.fixture
def inputs() -> tuple[dict, dict, list[dict]]:
    """Prepare a model that supports two discovery transports."""
    manifest = {
        "schema_version": 1,
        "driver_id": "sony",
        "contract_version": "1.0",
        "exec": "/unused",
        "match": [
            {
                "transport": "bluetooth",
                "name_prefixes": ["test"],
                "modalias_prefixes": ["bluetooth:v0001p"],
                "uuids": ["00000000-0000-0000-0000-000000000001"],
            },
            {
                "transport": "usb_hid",
                "vid": "0x1234",
                "pids": ["0x00ff", "0x000a"],
                "interface_number": 0,
            },
        ],
    }
    source = {
        "schemaVersion": 1,
        "models": [
            {
                "slug": "test",
                "capabilities": ["equalizer"],
                "rules": [
                    {"match": 0, "role": "headset", "names": ["Test One"]},
                    {"match": 1, "role": "dongle"},
                ],
            }
        ],
    }
    advertised = [
        {
            "driverId": "sony",
            "slug": "test",
            "displayName": "Test One",
            "transports": ["bluetooth-bluez", "usb-hid-readonly"],
        }
    ]
    return manifest, source, advertised


def test_manifest_filters_survive_expansion(inputs: tuple) -> None:
    """Keep mandatory Bluetooth conditions and interface zero on every HID PID."""
    [model] = catalog.compile_driver("sony", *inputs)
    assert model["modelId"] == "sony/test"
    assert model["displayName"] == "Test One"
    assert model["rules"][0] == {
        "transport": "bluetooth",
        "role": "headset",
        "names": ["Test One"],
        "uuids": ["00000000-0000-0000-0000-000000000001"],
        "modaliasPrefixes": ["bluetooth:v0001p"],
    }
    assert model["rules"][1:] == [
        {
            "transport": "usb_hid",
            "role": "dongle",
            "vid": 4660,
            "pid": pid,
            "interfaceNumber": 0,
        }
        for pid in (10, 255)
    ]


def test_usb_control_and_hid_usage_page_rules() -> None:
    """Match UAC control strictly and allow descriptor-less HID discovery."""
    hid = catalog.compile_rule(
        [{
            "transport": "usb_hid",
            "vid": "0x3142",
            "pids": ["0x0066"],
            "interface_number": 1,
            "usage_page": 12,
        }],
        {"match": 0, "role": "accessory"},
    )[0]
    assert hid == {
        "transport": "usb_hid",
        "role": "accessory",
        "vid": 0x3142,
        "pid": 0x66,
        "interfaceNumber": 1,
        "usagePage": 12,
    }
    device = {
        "kind": "usb_hid",
        "vid": 0x3142,
        "pid": 0x66,
        "interfaceNumber": 1,
        "sysfsPort": "10-4",
    }
    assert catalog.matches(hid, device)
    assert catalog.matches(hid, device | {"usagePages": [12]})
    assert not catalog.matches(hid, device | {"usagePages": [0xFF00]})

    control = catalog.compile_rule(
        [{
            "transport": "usb_control",
            "vid": "0x3142",
            "pids": ["0xa008"],
            "interface_number": 0,
        }],
        {"match": 0, "role": "microphone"},
    )[0]
    microphone = {
        "kind": "usb_control",
        "vid": 0x3142,
        "pid": 0xA008,
        "interfaceNumber": 0,
        "sysfsPort": "10-3",
    }
    assert catalog.matches(control, microphone)
    assert not catalog.matches(control, microphone | {"interfaceNumber": 1})
    assert not catalog.matches(control, microphone | {"sysfsPort": ""})
    with pytest.raises(ValueError, match="role"):
        catalog.compile_rule(
            [{"transport": "usb_control", "vid": "0x3142", "pids": ["0xa008"]}],
            {"match": 0, "role": "accessory"},
        )


@pytest.mark.parametrize(
    "override",
    [
        {"names": ["Other"]},
        {"names": ["Test One", "TEST ONE"]},
        {"modaliasPrefixes": ["usb:v0001p0002"]},
        {"allowUnnamed": True},
        {"match": 2},
        {"match": 1},
        {"exec": "run"},
    ],
)
def test_refuses_to_broaden_match(inputs: tuple, override: dict) -> None:
    """Reject unsafe source values and filters inconsistent with the manifest."""
    inputs[1]["models"][0]["rules"][0].update(override)
    with pytest.raises(ValueError):
        catalog.compile_driver("sony", *inputs)


@pytest.mark.parametrize(("index", "filter_"), [(0, {"company_ids": [1]})])
def test_unrepresentable_manifest_filter(
    inputs: tuple, index: int, filter_: dict
) -> None:
    """Unsupported mandatory conditions must stop generation."""
    inputs[0]["match"][index].update(filter_)
    with pytest.raises(ValueError, match="filter"):
        catalog.compile_driver("sony", *inputs)


def test_duplicate_models_and_unknown_slugs(inputs: tuple) -> None:
    """A catalog name must come from exactly one summary of that driver."""
    manifest, source, advertised = inputs
    for summaries in ([], advertised * 2, [dict(advertised[0], driverId="other")]):
        with pytest.raises(ValueError):
            catalog.compile_driver("sony", manifest, source, summaries)


def test_unapproved_or_ambiguous_pin() -> None:
    """Prevent a release input from choosing another package or driver path."""
    pins = [
        {"driverId": d, "package": f"open-audioctl-driver-{d}", "revision": "a" * 40}
        for d in catalog.DRIVERS
    ]
    for first in (
        {"driverId": "../other"},
        {"driverId": "sony"},
        {"revision": "HEAD"},
        {"package": "open-audioctl-driver-sony"},
        {"args": ["--live"]},
    ):
        with pytest.raises(ValueError):
            catalog.validate_pins(
                {"schemaVersion": 1, "drivers": [pins[0] | first, *pins[1:]]}
            )


def test_probe_coverage_uses_bound_endpoint_and_transport(inputs: tuple) -> None:
    """A case on the same port cannot prove dongle support by model name alone."""
    [model] = catalog.compile_driver("sony", *inputs)
    hid = {
        "kind": "usb_hid",
        "vid": 4660,
        "pid": 10,
        "sysfsPort": "1-1",
        "interfaceNumber": 0,
    }
    candidates = [
        {"endpointId": "case", "transport": dict(hid, pid=99)},
        {"endpointId": "dongle", "transport": hid},
        {"endpointId": "second", "transport": dict(hid, sysfsPort="1-2")},
    ]
    expected = {
        "modelId": "sony/test",
        "driverId": "sony",
        "transport": "usb_hid",
        "role": "dongle",
    }
    case = {
        "descriptor": {"driverId": "sony", "model": "test"},
        "endpointIds": ["case"],
    }
    dongle = dict(case, endpointIds=["dongle"])
    second = dict(case, endpointIds=["second"])
    assert catalog.covered_rules(model, expected, candidates, [dongle, second]) == {1}
    assert not catalog.covered_rules(model, expected, candidates, [case])
    other = dict(dongle, descriptor={"driverId": "sony", "model": "other"})
    assert not catalog.covered_rules(model, expected, candidates, [other])


def test_positive_covers_only_the_bound_bluetooth_filter(inputs: tuple) -> None:
    """An audio profile alone cannot exercise a proprietary UUID rule."""
    manifest, source, advertised = inputs
    audio = "0000110B-0000-1000-8000-00805F9B34FB"
    manifest["match"].append({"transport": "bluetooth", "uuids": [audio]})
    rules = source["models"][0]["rules"]
    rules[0]["modaliasPrefixes"] = ["bluetooth:v0001p0002d"]
    rules[1] = {
        "match": 2,
        "role": "headset",
        "names": ["Test One"],
        "requireAudio": True,
    }
    [model] = catalog.compile_driver("sony", manifest, source, advertised)
    expected = {
        "modelId": "sony/test",
        "driverId": "sony",
        "transport": "bluetooth",
        "role": "headset",
    }
    binding = {
        "descriptor": {"driverId": "sony", "model": "test"},
        "endpointIds": ["device"],
    }
    transport = {
        "kind": "bluetooth",
        "connected": True,
        "blocked": False,
        "name": "TEST ONE",
        "modalias": "bluetooth:v0001p0002d0000",
        "uuids": [audio.lower()],
    }
    candidates = [{"endpointId": "device", "transport": transport}]
    assert catalog.covered_rules(model, expected, candidates, [binding]) == {1}
    transport["uuids"] = manifest["match"][0]["uuids"]
    assert catalog.covered_rules(model, expected, candidates, [binding]) == {0}
    transport["modalias"] = "bluetooth:v0001p0003d0000"
    assert not catalog.covered_rules(model, expected, candidates, [binding])


def test_negative_case_cannot_cover_a_rule(inputs: tuple) -> None:
    """An expected-empty vector must neither launch a driver nor satisfy coverage."""
    models = catalog.compile_driver("sony", *inputs)
    with pytest.raises(ValueError, match="without positive vectors"):
        catalog.check_vectors(
            models, {}, [{"id": "empty", "candidates": [], "expected": []}]
        )


def test_duplicate_pid_in_manifest(inputs: tuple) -> None:
    """Case differences in PID hex strings must not create duplicate rules."""
    inputs[0]["match"][1]["pids"].append("0x00FF")
    with pytest.raises(ValueError, match="duplicate"):
        catalog.compile_driver("sony", *inputs)


def test_ambiguous_json_key() -> None:
    """Even schema-valid mappings must not depend on first-vs-last key choice."""
    with pytest.raises(ValueError, match="duplicate"):
        catalog.parse_json(b'{"driverId":"other","driverId":"sony"}')


def test_check_reports_byte_drift_without_writing(tmp_path: Path) -> None:
    """Detect stale and missing files even when parsed JSON would be equivalent."""
    path = tmp_path / "daemon/catalog.json"
    with pytest.raises(ValueError, match="catalog.json"):
        catalog.publish({path: b"{}\n"}, check=True)
    assert not path.exists()
    catalog.publish({path: b"{}\n"}, check=False)
    with pytest.raises(ValueError, match="catalog.json"):
        catalog.publish({path: b"{}"}, check=True)
    assert path.read_bytes() == b"{}\n"
