//! Offline Draft 2020-12 JSON Schema registry and precompiled validators.

use std::sync::LazyLock;

use jsonschema::{Draft, Registry, Resource, Validator};
use serde_json::{Value, json};

/// Embedded `device.schema.json` (`v1.0`).
pub const DEVICE_SCHEMA_JSON: &str = include_str!("../schemas/v1/device.schema.json");
/// Embedded `manifest.schema.json` (`v1.0`).
pub const MANIFEST_SCHEMA_JSON: &str = include_str!("../schemas/v1/manifest.schema.json");
/// Embedded `driver-rpc.schema.json` (`v1.0`).
pub const DRIVER_RPC_SCHEMA_JSON: &str = include_str!("../schemas/v1/driver-rpc.schema.json");

const DEVICE_SCHEMA_ID: &str = "https://open-audioctl.github.io/contract/v1/device.schema.json";
const MANIFEST_SCHEMA_ID: &str = "https://open-audioctl.github.io/contract/v1/manifest.schema.json";
const DRIVER_RPC_SCHEMA_ID: &str =
    "https://open-audioctl.github.io/contract/v1/driver-rpc.schema.json";

/// Compiled, reusable Draft 2020-12 validators for all `open-audioctl` v1 wire surfaces.
pub(crate) struct CompiledSchemas {
    pub(crate) device_snapshot: Validator,
    pub(crate) section_snapshot: Validator,
    pub(crate) snapshot: Validator,
    pub(crate) metric: Validator,
    pub(crate) manifest: Validator,
    pub(crate) rpc_request: Validator,
    pub(crate) rpc_response: Validator,
    pub(crate) rpc_event: Validator,
}

static SCHEMAS: LazyLock<Result<CompiledSchemas, String>> = LazyLock::new(build_compiled_schemas);

pub(crate) fn compiled_schemas() -> Result<&'static CompiledSchemas, String> {
    SCHEMAS.as_ref().map_err(Clone::clone)
}

fn build_compiled_schemas() -> Result<CompiledSchemas, String> {
    let device_val: Value = serde_json::from_str(DEVICE_SCHEMA_JSON)
        .map_err(|e| format!("parse device.schema.json: {e}"))?;
    let manifest_val: Value = serde_json::from_str(MANIFEST_SCHEMA_JSON)
        .map_err(|e| format!("parse manifest.schema.json: {e}"))?;
    let rpc_val: Value = serde_json::from_str(DRIVER_RPC_SCHEMA_JSON)
        .map_err(|e| format!("parse driver-rpc.schema.json: {e}"))?;

    // Meta-validate every embedded schema against Draft 2020-12 offline.
    for (name, doc) in [
        ("device.schema.json", &device_val),
        ("manifest.schema.json", &manifest_val),
        ("driver-rpc.schema.json", &rpc_val),
    ] {
        jsonschema::meta::validate(doc)
            .map_err(|e| format!("meta-validation failed for {name}: {e}"))?;
    }

    let registry = Registry::new()
        .add(DEVICE_SCHEMA_ID, Resource::from_contents(device_val))
        .map_err(|e| format!("register device.schema.json: {e}"))?
        .add(MANIFEST_SCHEMA_ID, Resource::from_contents(manifest_val))
        .map_err(|e| format!("register manifest.schema.json: {e}"))?
        .add(DRIVER_RPC_SCHEMA_ID, Resource::from_contents(rpc_val))
        .map_err(|e| format!("register driver-rpc.schema.json: {e}"))?
        .prepare()
        .map_err(|e| format!("prepare local schema registry: {e}"))?;

    let build_ref = |reference: &str| -> Result<Validator, String> {
        let wrapper = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$ref": reference,
        });
        jsonschema::options()
            .with_draft(Draft::Draft202012)
            .with_registry(&registry)
            .build(&wrapper)
            .map_err(|e| format!("compile validator for {reference}: {e}"))
    };

    Ok(CompiledSchemas {
        device_snapshot: build_ref(&format!("{DEVICE_SCHEMA_ID}#/$defs/DeviceSnapshot"))?,
        section_snapshot: build_ref(&format!("{DEVICE_SCHEMA_ID}#/$defs/SectionSnapshot"))?,
        snapshot: build_ref(&format!("{DEVICE_SCHEMA_ID}#/$defs/Snapshot"))?,
        metric: build_ref(&format!("{DEVICE_SCHEMA_ID}#/$defs/Metric"))?,
        manifest: build_ref(MANIFEST_SCHEMA_ID)?,
        rpc_request: build_ref(&format!("{DRIVER_RPC_SCHEMA_ID}#/$defs/RpcRequest"))?,
        rpc_response: build_ref(&format!("{DRIVER_RPC_SCHEMA_ID}#/$defs/RpcResponse"))?,
        rpc_event: build_ref(&format!("{DRIVER_RPC_SCHEMA_ID}#/$defs/RpcEvent"))?,
    })
}

pub(crate) fn run_validator(
    validator: &Validator,
    value: &Value,
    ctx: &str,
    out: &mut Vec<String>,
) {
    for err in validator.iter_errors(value) {
        let path = err.instance_path().as_str();
        if path.is_empty() {
            out.push(format!("{ctx}: schema violation: {err}"));
        } else {
            out.push(format!("{ctx} ({path}): schema violation: {err}"));
        }
    }
}
