"""Compile pinned driver recommendations and check them against offline DriverRpc."""

import argparse
import json
import re
import subprocess
import tempfile
import tomllib
from pathlib import Path
from typing import Any

from jsonschema import Draft202012Validator, ValidationError

Record = dict[str, Any]
CONTRACT = Path(__file__).resolve().parents[1]
SPEC = CONTRACT / "spec/recommendations/v1"
SCHEMAS = CONTRACT / "spec/schema/v1"
DRIVERS = ("razer", "sony", "soundcore", "technics", "fifine")
AUDIO = {f"0000{code}-0000-1000-8000-00805f9b34fb" for code in ("110b", "111e", "1108")}


def unique_object(items: list[tuple[str, Any]]) -> Record:
    """Reject repeated JSON keys instead of silently choosing one."""
    result = dict(items)
    if len(result) != len(items):
        raise ValueError("duplicate JSON key")
    return result


def parse_json(data: bytes) -> Any:
    """Read a UTF-8 input or driver response."""
    return json.loads(data.decode(), object_pairs_hook=unique_object)


MANIFEST = Draft202012Validator(
    parse_json((SCHEMAS / "manifest.schema.json").read_bytes())
)
SOURCE = Draft202012Validator(parse_json((SPEC / "source.schema.json").read_bytes()))
DEVICE = parse_json((SCHEMAS / "device.schema.json").read_bytes())
CANDIDATE = Draft202012Validator(
    {"$defs": DEVICE["$defs"], "$ref": "#/$defs/DiscoveredDevice"}
)
BINDING = Draft202012Validator(
    {"$defs": DEVICE["$defs"], "$ref": "#/$defs/DeviceBinding"}
)


def validate_pins(data: Record) -> list[Record]:
    """Only the approved repository and package pairs can enter a release."""
    pins = data.get("drivers") if isinstance(data, dict) else None
    if (
        not isinstance(pins, list)
        or len(pins) != len(DRIVERS)
        or set(data) != {"schemaVersion", "drivers"}
        or type(data["schemaVersion"]) is not int
        or data["schemaVersion"] != 1
    ):
        raise ValueError("expected a v1 release list with the approved drivers")
    for driver, pin in zip(DRIVERS, pins, strict=True):
        revision = pin.get("revision") if isinstance(pin, dict) else None
        if not isinstance(revision, str) or not re.fullmatch("[0-9a-f]{40}", revision):
            raise ValueError(f"invalid revision for {driver}")
        if pin != {
            "driverId": driver,
            "revision": revision,
            "package": f"open-audioctl-driver-{driver}",
        }:
            raise ValueError(f"invalid driver or package mapping for {driver}")
    return pins


def checkout(root: Path, pin: Record) -> tuple[Path, Record, Record]:
    """Load immutable inputs from a clean driver repository at the release SHA."""
    driver = pin["driverId"]
    repo = root / f"driver-{driver}"
    binary = repo / "target/debug" / f"open-audioctl-driver-{driver}"
    if binary.resolve(strict=True) != binary or not binary.is_file():
        raise ValueError(f"unexpected executable path for {driver}")

    def git(*args: str) -> bytes:
        return subprocess.check_output(["git", "-C", repo, *args], timeout=10)

    if git("rev-parse", "--show-toplevel", "HEAD").decode().splitlines() != [
        str(repo),
        pin["revision"],
    ]:
        raise ValueError(f"expected {repo} at {pin['revision']}")
    if git(
        "status",
        "--porcelain",
        "--",
        "driver",
        "protocol",
        "Cargo.toml",
        "Cargo.lock",
        ".cargo",
        "build.rs",
        "manifest.toml",
        "recommendations.json",
    ):
        raise ValueError(f"dirty {driver} inputs")

    def pinned(name: str) -> bytes:
        path = repo / name
        data = git("show", f"{pin['revision']}:{name}")
        if path.is_symlink() or path.read_bytes() != data:
            raise ValueError(f"expected pinned {path}")
        return data

    return (
        binary,
        tomllib.loads(pinned("manifest.toml").decode()),
        parse_json(pinned("recommendations.json")),
    )


def strings(values: list[str], prefixes: list[str] | None = None) -> list[str]:
    """Canonicalize ASCII alternatives while retaining their original spelling."""
    allowed = tuple(prefix.lower() for prefix in prefixes or [])
    if len(set(map(str.lower, values))) != len(values):
        raise ValueError("duplicate case-insensitive alternative")
    for value in values:
        if not value.isascii() or not value.isprintable() or value != value.strip():
            raise ValueError("unsafe discovery filter")
        if allowed and not value.lower().startswith(allowed):
            raise ValueError(f"{value!r} outside manifest prefixes")
    return sorted(values, key=str.lower)


def compile_rule(matches: list[Record], source: Record) -> list[Record]:
    """Expand a referenced manifest match without dropping mandatory conditions."""
    index = source["match"]
    if type(index) is not int or index >= len(matches):
        raise ValueError(f"invalid match index {index}")
    match = matches[index]
    transport = match["transport"]
    rule = {"transport": transport, "role": source["role"]}
    if transport in {"usb_hid", "usb_control"}:
        allowed_roles = (
            {"dongle", "microphone", "accessory"}
            if transport == "usb_hid"
            else {"microphone"}
        )
        if set(source) != {"match", "role"} or source["role"] not in allowed_roles:
            raise ValueError("unsupported USB role or filter")
        rule["vid"] = int(match["vid"], 16)
        if "interface_number" in match:
            rule["interfaceNumber"] = match["interface_number"]
        if "usage_page" in match:
            if transport != "usb_hid":
                raise ValueError("usage page is only valid for USB HID")
            rule["usagePage"] = match["usage_page"]
        return [dict(rule, pid=int(pid, 16)) for pid in strings(match["pids"])]

    if (
        transport != "bluetooth"
        or match.get("company_ids")
        or source["role"] != "headset"
    ):
        raise ValueError("unsupported Bluetooth transport, role or filter")
    if not source.get("names"):
        raise ValueError("Bluetooth requires exact names")
    names = match.get("name_prefixes", [])
    rule["names"] = strings(source["names"], names)
    uuids = strings(match.get("uuids", []))
    if uuids:
        rule["uuids"] = uuids
    if source.get("allowUnnamed"):
        if names or not uuids or AUDIO.intersection(map(str.lower, uuids)):
            raise ValueError(
                "allowUnnamed requires a dedicated UUID and no name prefilter"
            )
        rule["allowUnnamed"] = True
    if source.get("requireAudio"):
        rule["requireAudio"] = True
    prefixes = match.get("modalias_prefixes", [])
    modalias = strings(source.get("modaliasPrefixes", prefixes), prefixes)
    if modalias:
        rule["modaliasPrefixes"] = modalias
    return [rule]


def compile_driver(
    driver: str, manifest: Record, source: Record, advertised: list[Record]
) -> list[Record]:
    """Join schema-validated rules with model names from this driver only."""
    try:
        MANIFEST.validate(manifest)
        SOURCE.validate(source)
    except ValidationError as error:
        raise ValueError(f"{driver} {error.json_path}: {error.message}") from error
    if manifest["driver_id"] != driver or not isinstance(advertised, list):
        raise ValueError(f"invalid {driver} manifest or models response")
    summaries = {}
    for entry in advertised:
        if not isinstance(entry, dict) or entry.get("driverId") != driver:
            raise ValueError(f"unexpected model in {driver} response")
        slug, name, transports = (
            entry.get("slug"),
            entry.get("displayName"),
            entry.get("transports"),
        )
        if (
            not isinstance(slug, str)
            or not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,63}", slug)
            or slug in summaries
        ):
            raise ValueError(f"invalid or duplicate {driver} model")
        if (
            not isinstance(name, str)
            or not name.strip()
            or not name.isprintable()
            or "<" in name
            or ">" in name
        ):
            raise ValueError(f"unsafe {driver} display name")
        if not isinstance(transports, list) or not all(
            isinstance(t, str) for t in transports
        ):
            raise ValueError(f"invalid transports for {driver}/{slug}")
        summaries[slug] = entry

    models = []
    seen = set()
    for item in sorted(source["models"], key=lambda m: m["slug"]):
        slug = item["slug"]
        if slug not in summaries or slug in seen:
            raise ValueError(f"unknown or duplicate model {driver}/{slug}")
        seen.add(slug)
        rules = []
        for ref in sorted(item["rules"], key=lambda r: r["match"]):
            rules.extend(compile_rule(manifest["match"], ref))
        transports = tuple(t.replace("-", "_") for t in summaries[slug]["transports"])
        for rule in rules:
            kind = rule["transport"]
            if not any(t == kind or t.startswith(kind + "_") for t in transports):
                raise ValueError(f"{driver}/{slug} does not advertise {kind}")
        models.append(
            {
                "modelId": f"{driver}/{slug}",
                "driverId": driver,
                "displayName": summaries[slug]["displayName"],
                "capabilities": sorted(item["capabilities"]),
                "rules": rules,
            }
        )
    return models


def probe(binary: Path, driver: str, candidates: list[Record]) -> list[Record]:
    """Use a fresh offline process for each positive vector, ending on stdin EOF."""
    requests = [
        {"rpcVersion": "1.0", "id": 1, "method": "hello", "params": {}},
        {
            "rpcVersion": "1.0",
            "id": 2,
            "method": "probe",
            "params": {"candidates": candidates},
        },
    ]
    frames = b"".join(json.dumps(request).encode() + b"\n" for request in requests)
    with tempfile.TemporaryDirectory() as empty:
        output = subprocess.check_output(
            [binary, "--fixture-dir", empty], input=frames, timeout=10
        )
    hello, response = map(parse_json, output.splitlines())
    identity = {"driverId": driver, "contractVersion": "1.0", "rpcVersion": "1.0"}
    if hello != {"rpcVersion": "1.0", "id": 1, "result": identity}:
        raise ValueError(f"invalid {driver} hello")
    result = response.get("result") if isinstance(response, dict) else None
    devices = result.get("devices") if isinstance(result, dict) else None
    if not isinstance(devices, list) or response != {
        "rpcVersion": "1.0",
        "id": 2,
        "result": {"devices": devices},
    }:
        raise ValueError(f"invalid {driver} probe response")
    for binding in devices:
        BINDING.validate(binding)
    return devices


def matches(rule: Record, device: Record) -> bool:
    """Check evidence on a single bound endpoint, before client deduplication."""
    if rule["transport"] != device["kind"]:
        return False
    if device["kind"] in {"usb_hid", "usb_control"}:
        if not device.get("sysfsPort", "").strip() or not all(
            rule[key] == device.get(key)
            for key in ("vid", "pid", "interfaceNumber")
            if key in rule
        ):
            return False
        usage_pages = device.get("usagePages", [])
        return not (
            device["kind"] == "usb_hid"
            and "usagePage" in rule
            and usage_pages
            and rule["usagePage"] not in usage_pages
        )
    if not device.get("connected") or device.get("blocked") is not False:
        return False
    name = device["name"].strip()
    if name:
        if not name.isascii() or name.lower() not in map(str.lower, rule["names"]):
            return False
    elif not rule.get("allowUnnamed"):
        return False
    if "modaliasPrefixes" in rule:
        modalias = device.get("modalias", "").lower()
        if not re.fullmatch(
            r"(usb|bluetooth):v[0-9a-f]{4}p[0-9a-f]{4}d[0-9a-f]{4}", modalias
        ):
            return False
        if not modalias.startswith(tuple(map(str.lower, rule["modaliasPrefixes"]))):
            return False
    uuids = set(map(str.lower, device.get("uuids", [])))
    return (
        "uuids" not in rule or not uuids.isdisjoint(map(str.lower, rule["uuids"]))
    ) and (not rule.get("requireAudio") or not uuids.isdisjoint(AUDIO))


def covered_rules(
    model: Record, expected: Record, candidates: list[Record], devices: list[Record]
) -> set[int]:
    """Count only endpoints claimed by the expected model in the actual probe."""
    bound = {
        endpoint
        for binding in devices
        if binding["descriptor"]["driverId"] == model["driverId"]
        and f"{model['driverId']}/{binding['descriptor']['model']}" == model["modelId"]
        for endpoint in binding["endpointIds"]
    }
    return {
        index
        for index, rule in enumerate(model["rules"])
        if expected
        == {
            "driverId": model["driverId"],
            "modelId": model["modelId"],
            "transport": rule["transport"],
            "role": rule["role"],
        }
        and any(
            c["endpointId"] in bound and matches(rule, c["transport"])
            for c in candidates
        )
    }


def check_vectors(
    models: list[Record], binaries: dict[str, Path], vectors: list[Record]
) -> None:
    """Require a successful probe for every positive and coverage of every rule."""
    by_id = {model["modelId"]: model for model in models}
    missing = {(m["modelId"], i) for m in models for i in range(len(m["rules"]))}
    seen = set()
    for vector in vectors:
        key = vector["id"]
        if (
            not isinstance(key, str)
            or not key
            or key in seen
            or set(vector) != {"id", "candidates", "expected"}
            or not isinstance(vector["candidates"], list)
            or not isinstance(vector["expected"], list)
        ):
            raise ValueError(f"invalid or duplicate vector {key}")
        seen.add(key)
        candidates = vector["candidates"]
        for candidate in candidates:
            CANDIDATE.validate(candidate)
        if len({c["endpointId"] for c in candidates}) != len(candidates):
            raise ValueError(f"{key}: duplicate endpoint")
        drivers = set()
        for expected in vector["expected"]:
            model_id = expected["modelId"]
            model = by_id[model_id]
            driver = model["driverId"]
            if driver in drivers:
                raise ValueError(f"{key}: duplicate expected package")
            drivers.add(driver)
            devices = probe(binaries[driver], driver, candidates)
            covered = covered_rules(model, expected, candidates, devices)
            if not covered:
                raise ValueError(f"{key}: no matching probe binding for {model_id}")
            missing.difference_update((model_id, i) for i in covered)
    if missing:
        raise ValueError(f"rules without positive vectors: {sorted(missing)}")


def generate(root: Path) -> dict[Path, bytes]:
    """Prepare every consumer snapshot only after validating all release inputs."""
    sources = (SPEC / "drivers.json").read_bytes()
    vectors = (SPEC / "vectors.json").read_bytes()
    models = []
    binaries = {}
    rules = set()
    for pin in validate_pins(parse_json(sources)):
        driver = pin["driverId"]
        binary, manifest, source = checkout(root, pin)
        binaries[driver] = binary
        advertised = parse_json(
            subprocess.check_output([binary, "models", "--json"], timeout=10)
        )
        for model in compile_driver(driver, manifest, source, advertised):
            for rule in model["rules"]:
                key = json.dumps(rule, sort_keys=True).lower()
                if key in rules:
                    raise ValueError(f"duplicate rule for {model['modelId']}")
                rules.add(key)
            models.append(model)
    check_vectors(models, binaries, parse_json(vectors))
    data = json.dumps(
        {"schemaVersion": 1, "models": models}, sort_keys=True, separators=(",", ":")
    ).encode()
    module = b".pragma library\nconst DATA = " + data + b";\n"
    scripts = CONTRACT / "scripts"
    shared = {"Recommendations.js": (scripts / "Recommendations.js").read_bytes()}
    for path in sorted((scripts / "client").iterdir()):
        if path.suffix in {".js", ".qml"} and not path.is_symlink():
            shared[path.name] = path.read_bytes()
    outputs = {
        root / "daemon/daemon/src/recommendations/catalog.json": data + b"\n",
        root / "daemon/tests/fixtures/recommendations.json": vectors,
    }
    for directory in (root / "ui-plasma/plasmoid/contents/ui", root / "ui-omarchy"):
        outputs[directory / "Catalog.js"] = module
        for name, source in shared.items():
            outputs[directory / name] = source
    for repo in ("daemon", "ui-plasma", "ui-omarchy"):
        outputs[root / repo / "catalog-sources.json"] = sources
    return outputs


def publish(outputs: dict[Path, bytes], check: bool) -> None:
    """Compare exact bytes, creating consumer directories only in write mode."""
    stale = []
    for path, data in outputs.items():
        if path.resolve() != path.absolute():
            raise ValueError(f"unexpected output symlink: {path}")
        if path.is_file() and path.read_bytes() == data:
            continue
        if check:
            stale.append(str(path))
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
    if stale:
        raise ValueError("missing or stale snapshots: " + ", ".join(stale))


def main() -> None:
    """Check or regenerate the three sibling consumers."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root",
        type=Path,
        required=True,
        help="directory containing driver-* and consumer trees",
    )
    parser.add_argument("--check", action="store_true", help="compare without writing")
    args = parser.parse_args()
    try:
        publish(generate(args.root.resolve()), args.check)
    except ValidationError as error:
        parser.error(f"invalid device at {error.json_path}: {error.message}")
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
