//! Language-neutral `DriverRpc v1` stdio wire-vector conformance runner.

use std::io::{self, BufRead, BufReader, Write};
use std::num::NonZeroU64;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use open_audioctl_contract::{
    ActionInput, ContractErrorCode, ControlPayload, ControlValue, DeviceSnapshot, DiscoveredDevice,
    RpcEvent, RpcMethod, RpcResponse, RpcResult,
};
use serde_json::{Value, json};

use crate::{
    ConformanceReport, validate_device_snapshot_json, validate_manifest_toml,
    validate_metrics_json, validate_rpc_event_json, validate_rpc_request_json,
    validate_rpc_response_json, validate_section_snapshot_json,
};

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(10);
const EXIT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

fn read_stdout_frame(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut frame = Vec::new();
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            if frame.is_empty() {
                return Ok(None);
            }
            break;
        }
        let newline = chunk.iter().position(|&byte| byte == b'\n');
        let len = newline.unwrap_or(chunk.len());
        if len > MAX_LINE_BYTES - frame.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "driver stdout frame exceeds 4 MiB (4194304 bytes)",
            ));
        }
        frame.extend_from_slice(&chunk[..len]);
        reader.consume(len + usize::from(newline.is_some()));
        if newline.is_some() {
            break;
        }
    }
    String::from_utf8(frame)
        .map(Some)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

fn kill_and_reap(child: &mut Child, violations: &mut Vec<String>) {
    if let Err(err) = child.kill() {
        violations.push(format!("failed to kill driver: {err}"));
        return;
    }
    if let Err(err) = child.wait() {
        violations.push(format!("failed to reap driver: {err}"));
    }
}

fn wait_for_exit(child: &mut Child, violations: &mut Vec<String>) {
    let deadline = Instant::now() + EXIT_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    violations.push(format!("driver exited with non-zero status: {status}"));
                }
                return;
            }
            Ok(None) if Instant::now() >= deadline => {
                violations.push("timed out waiting for driver exit".to_owned());
            }
            Ok(None) => {
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            Err(err) => violations.push(format!("failed waiting for driver exit: {err}")),
        }
        kill_and_reap(child, violations);
        return;
    }
}

/// Verify an out-of-process driver executable speaking `DriverRpc v1` over stdio.
///
/// Works for drivers written in any language (Rust, Go, Python, C++) without linking Rust traits.
///
/// # Errors
///
/// Returns [`ConformanceReport`] with every protocol, schema, localization, or safety violation.
#[expect(
    clippy::too_many_lines,
    reason = "sequential stdio conformance script keeps step ordering explicit"
)]
pub fn verify_stdio_driver_conformance(
    manifest_toml: &str,
    exec_override: Option<&Path>,
    extra_args: &[String],
    candidates: &[DiscoveredDevice],
) -> Result<(), ConformanceReport> {
    let mut violations = Vec::new();
    let manifest = validate_manifest_toml(manifest_toml)?;

    let exec_path = exec_override.map_or_else(
        || manifest.exec.clone(),
        |p| p.to_string_lossy().into_owned(),
    );
    let mut args = manifest.args.clone();
    args.extend_from_slice(extra_args);

    let mut child = match Command::new(&exec_path)
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(c) => c,
        Err(err) => {
            return Err(ConformanceReport {
                violations: vec![format!("failed to spawn driver {exec_path:?}: {err}")],
            });
        }
    };

    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        violations.push("spawned driver missing stdio pipes".to_owned());
        kill_and_reap(&mut child, &mut violations);
        return Err(ConformanceReport { violations });
    };
    let (sender, responses) = mpsc::sync_channel(1);
    // Dropping the receiver releases a blocked sender. Do not join the reader:
    // a descendant may still hold the pipe open after the driver exits.
    if let Err(err) = thread::Builder::new().spawn(move || {
        let mut reader = BufReader::new(stdout);
        while let Some(frame) = read_stdout_frame(&mut reader).transpose() {
            let failed = frame.is_err();
            if sender.send(frame).is_err() || failed {
                break;
            }
        }
    }) {
        violations.push(format!("failed to start driver stdout reader: {err}"));
        kill_and_reap(&mut child, &mut violations);
        return Err(ConformanceReport { violations });
    }
    let mut stream_failed = false;
    let mut abort_driver = false;
    let mut next_id: u64 = 1;

    let mut call =
        |req: Value, validate_req: bool, violations: &mut Vec<String>| -> Option<RpcResponse> {
            if stream_failed {
                return None;
            }
            if validate_req && let Err(rep) = validate_rpc_request_json(&req) {
                violations.extend(rep.violations);
            }
            let encoded = match serde_json::to_string(&req) {
                Ok(s) => s,
                Err(err) => {
                    violations.push(format!("serialize request failed: {err}"));
                    return None;
                }
            };
            if let Err(err) = writeln!(stdin, "{encoded}").and_then(|()| stdin.flush()) {
                stream_failed = true;
                violations.push(format!("write request to driver stdin failed: {err}"));
                return None;
            }
            let deadline = Instant::now() + RESPONSE_TIMEOUT;
            loop {
                match responses.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(Ok(line)) if Instant::now() < deadline => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let val: Value = match serde_json::from_str(trimmed) {
                            Ok(v) => v,
                            Err(err) => {
                                violations.push(format!("driver emitted invalid JSON: {err}"));
                                return None;
                            }
                        };
                        if val.get("event").is_some() {
                            if let Err(rep) = validate_rpc_event_json(&val) {
                                violations.extend(rep.violations);
                            }
                            if serde_json::from_value::<RpcEvent>(val).is_err() {
                                violations.push("failed to decode emitted RpcEvent".to_owned());
                            }
                            continue;
                        }
                        if val["id"] != req["id"] {
                            violations.push(format!(
                                "mismatched response id: expected {}, got {}",
                                req["id"], val["id"]
                            ));
                            stream_failed = true;
                            return None;
                        }
                        if let Err(rep) = validate_rpc_response_json(&val) {
                            violations.extend(rep.violations);
                        }
                        match serde_json::from_value::<RpcResponse>(val) {
                            Ok(resp) => return Some(resp),
                            Err(err) => {
                                violations.push(format!("failed to decode RpcResponse: {err}"));
                                return None;
                            }
                        }
                    }
                    Ok(Ok(_)) | Err(RecvTimeoutError::Timeout) => {
                        violations.push(format!("timed out waiting for response id {}", req["id"]));
                        abort_driver = true;
                    }
                    Ok(Err(err)) => {
                        violations.push(format!("read from driver stdout failed: {err}"));
                        abort_driver = true;
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        violations
                            .push("driver closed stdout unexpectedly before replying".to_owned());
                    }
                }
                stream_failed = true;
                return None;
            }
        };

    // 1. Unsupported rpcVersion must be rejected cleanly with PROTOCOL_ERROR (keeps session alive or returns error).
    let bad_ver_id = next_id;
    next_id += 1;
    if let Some(resp) = call(
        json!({"rpcVersion": "1.9", "id": bad_ver_id, "method": "hello", "params": {}}),
        false,
        &mut violations,
    ) {
        match resp.error {
            Some(err) if err.code == ContractErrorCode::ProtocolError => {}
            other => violations.push(format!(
                "unsupported rpcVersion 1.9 expected PROTOCOL_ERROR, got {other:?}"
            )),
        }
    }

    // 2. Valid hello handshake.
    let hello_id = next_id;
    next_id += 1;
    if let Some(resp) = call(
        json!({"rpcVersion": "1.0", "id": hello_id, "method": "hello", "params": {}}),
        true,
        &mut violations,
    ) {
        match resp.into_result_for(RpcMethod::Hello) {
            Ok(RpcResult::Hello(h)) => {
                if h.driver_id != manifest.driver_id {
                    violations.push(format!(
                        "hello driverId {:?} != manifest driver_id {:?}",
                        h.driver_id, manifest.driver_id
                    ));
                }
                if h.contract_version != "1.0" || h.rpc_version != "1.0" {
                    violations.push(format!("unexpected hello versions: {h:?}"));
                }
            }
            other => violations.push(format!("hello failed: {other:?}")),
        }
    }

    // 3. Invalid params with recognized ID -> INVALID_ARGS, process MUST stay alive.
    let bad_params_id = next_id;
    next_id += 1;
    if let Some(resp) = call(
        json!({"rpcVersion": "1.0", "id": bad_params_id, "method": "hello", "params": {"unexpected": true}}),
        false,
        &mut violations,
    ) {
        match resp.error {
            Some(err) if err.code == ContractErrorCode::InvalidArgs => {}
            other => violations.push(format!(
                "invalid params with valid id expected INVALID_ARGS, got {other:?}"
            )),
        }
    }

    // 4. Probe candidates.
    let probe_id = next_id;
    next_id += 1;
    let mut probed_devices = Vec::new();
    if let Some(resp) = call(
        json!({"rpcVersion": "1.0", "id": probe_id, "method": "probe", "params": {"candidates": candidates}}),
        true,
        &mut violations,
    ) {
        match resp.into_result_for(RpcMethod::Probe) {
            Ok(RpcResult::Probe(p)) => {
                if p.devices.is_empty() {
                    violations.push("probe returned zero matched devices for fixture".to_owned());
                }
                probed_devices = p.devices;
            }
            other => violations.push(format!("probe failed: {other:?}")),
        }
    }

    // 5. Missing asset -> INVALID_ARGS.
    let missing_asset_id = next_id;
    next_id += 1;
    if let Some(resp) = call(
        json!({"rpcVersion": "1.0", "id": missing_asset_id, "method": "get_asset", "params": {"assetId": "__nonexistent_asset__"}}),
        true,
        &mut violations,
    ) {
        match resp.error {
            Some(err) if err.code == ContractErrorCode::InvalidArgs => {}
            other => violations.push(format!(
                "missing get_asset expected INVALID_ARGS, got {other:?}"
            )),
        }
    }

    // 6. Inspect first matched device across locales, metrics, sections, confirm gates, assets.
    if let Some(binding) = probed_devices.first() {
        let dev_id = &binding.descriptor.id;

        if let Some(asset_id) = binding.descriptor.visual.asset_id.as_deref() {
            let aid = next_id;
            next_id += 1;
            if let Some(resp) = call(
                json!({"rpcVersion": "1.0", "id": aid, "method": "get_asset", "params": {"assetId": asset_id}}),
                true,
                &mut violations,
            ) {
                match resp.into_result_for(RpcMethod::GetAsset) {
                    Ok(RpcResult::Asset(a)) => {
                        if a.mime_type != "image/png" {
                            violations.push(format!("asset {asset_id:?} mimeType != image/png"));
                        }
                        if base64::engine::general_purpose::STANDARD
                            .decode(&a.data)
                            .is_err_and(|_| true)
                        {
                            violations.push(format!("asset {asset_id:?} invalid base64"));
                        }
                    }
                    other => violations.push(format!("get_asset({asset_id}) failed: {other:?}")),
                }
            }
        }

        let mut en_overview: Option<DeviceSnapshot> = None;
        for loc in ["en", "ru_RU.UTF-8", "zz_ZZ"] {
            let id = next_id;
            next_id += 1;
            if let Some(resp) = call(
                json!({"rpcVersion": "1.0", "id": id, "method": "get_overview", "params": {"deviceId": dev_id, "locale": loc}}),
                true,
                &mut violations,
            ) {
                if let Some(res_val) = resp.result.as_ref() {
                    match validate_device_snapshot_json(res_val) {
                        Ok(snap) => {
                            if loc == "zz_ZZ" && snap.locale != "en" {
                                violations.push(format!(
                                    "stdio overview zz_ZZ must fall back to en, got {:?}",
                                    snap.locale
                                ));
                            }
                            if loc == "en" {
                                en_overview = Some(snap);
                            }
                        }
                        Err(rep) => violations.extend(rep.violations),
                    }
                } else {
                    violations.push(format!(
                        "get_overview({loc}) returned error: {:?}",
                        resp.error
                    ));
                }
            }
        }

        // read_metrics
        let metrics_id = next_id;
        next_id += 1;
        if let Some(resp) = call(
            json!({"rpcVersion": "1.0", "id": metrics_id, "method": "read_metrics", "params": {"deviceId": dev_id, "locale": "en"}}),
            true,
            &mut violations,
        ) {
            if let Some(res_val) = resp.result.as_ref() {
                if let Some(arr) = res_val.get("metrics") {
                    if let Err(rep) = validate_metrics_json(arr) {
                        violations.extend(rep.violations);
                    }
                } else {
                    violations.push("read_metrics result missing metrics array".to_owned());
                }
            } else {
                violations.push(format!("read_metrics failed: {:?}", resp.error));
            }
        }

        // Sections + confirm gates.
        if let Some(overview) = en_overview {
            for sec in &overview.sections {
                let sec_id = next_id;
                next_id += 1;
                if let Some(resp) = call(
                    json!({"rpcVersion": "1.0", "id": sec_id, "method": "read_section", "params": {"deviceId": dev_id, "sectionId": sec.id, "locale": "en"}}),
                    true,
                    &mut violations,
                ) {
                    if let Some(res_val) = resp.result.as_ref() {
                        match validate_section_snapshot_json(res_val) {
                            Ok(sec_snap) => {
                                for grp in &sec_snap.groups {
                                    for ctrl in &grp.controls {
                                        if ctrl.writable && ctrl.confirm.is_some() {
                                            let cid = next_id;
                                            next_id += 1;
                                            let req = match &ctrl.payload {
                                                ControlPayload::Action { options, .. } => {
                                                    let args = ActionInput {
                                                        option: options
                                                            .as_ref()
                                                            .and_then(|o| o.first())
                                                            .map(|o| o.value.clone()),
                                                        local_file: None,
                                                    };
                                                    json!({
                                                        "rpcVersion": "1.0",
                                                        "id": cid,
                                                        "method": "invoke_action",
                                                        "params": {
                                                            "deviceId": dev_id,
                                                            "locale": "en",
                                                            "confirmed": false,
                                                            "actionId": ctrl.id,
                                                            "args": args
                                                        }
                                                    })
                                                }
                                                ControlPayload::Toggle { value } => json!({
                                                    "rpcVersion": "1.0",
                                                    "id": cid,
                                                    "method": "set_control",
                                                    "params": {
                                                        "deviceId": dev_id,
                                                        "locale": "en",
                                                        "confirmed": false,
                                                        "controlId": ctrl.id,
                                                        "value": ControlValue::Bool(!value)
                                                    }
                                                }),
                                                ControlPayload::Range { value, .. } => json!({
                                                    "rpcVersion": "1.0",
                                                    "id": cid,
                                                    "method": "set_control",
                                                    "params": {
                                                        "deviceId": dev_id,
                                                        "locale": "en",
                                                        "confirmed": false,
                                                        "controlId": ctrl.id,
                                                        "value": ControlValue::Integer(*value)
                                                    }
                                                }),
                                                ControlPayload::Choice { options, .. } => {
                                                    let Some(opt) = options.first() else {
                                                        continue;
                                                    };
                                                    json!({
                                                        "rpcVersion": "1.0",
                                                        "id": cid,
                                                        "method": "set_control",
                                                        "params": {
                                                            "deviceId": dev_id,
                                                            "locale": "en",
                                                            "confirmed": false,
                                                            "controlId": ctrl.id,
                                                            "value": ControlValue::String(opt.value.clone())
                                                        }
                                                    })
                                                }
                                                _ => continue,
                                            };
                                            if let Some(gate_resp) =
                                                call(req, true, &mut violations)
                                            {
                                                match gate_resp.error {
                                                    Some(err)
                                                        if err.code
                                                            == ContractErrorCode::ConfirmationRequired => {}
                                                    other => violations.push(format!(
                                                        "stdio confirm-gated control {:?} did not reject unconfirmed: {other:?}",
                                                        ctrl.id
                                                    )),
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Err(rep) => violations.extend(rep.violations),
                        }
                    } else {
                        violations
                            .push(format!("read_section({}) failed: {:?}", sec.id, resp.error));
                    }
                }
            }
        }

        // close_session
        let close_id = next_id;
        next_id += 1;
        if let Some(resp) = call(
            json!({"rpcVersion": "1.0", "id": close_id, "method": "close_session", "params": {"deviceId": dev_id}}),
            true,
            &mut violations,
        ) && let Err(err) = resp.into_result_for(RpcMethod::CloseSession)
        {
            violations.push(format!("close_session failed: {err}"));
        }
    }

    // 7. shutdown
    let shut_id = NonZeroU64::new(next_id).map_or(1, NonZeroU64::get);
    if let Some(resp) = call(
        json!({"rpcVersion": "1.0", "id": shut_id, "method": "shutdown", "params": {}}),
        true,
        &mut violations,
    ) && let Err(err) = resp.into_result_for(RpcMethod::Shutdown)
    {
        violations.push(format!("shutdown failed: {err}"));
    }

    drop(stdin);
    drop(responses);
    if abort_driver {
        kill_and_reap(&mut child, &mut violations);
    } else {
        wait_for_exit(&mut child, &mut violations);
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(ConformanceReport { violations })
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn run_driver(script: &str) -> ConformanceReport {
        let manifest = r#"
            schema_version = 1
            driver_id = "example"
            contract_version = "1.0"
            exec = "/usr/lib/open-audioctl/drivers/example"

            [[match]]
            transport = "bluetooth"
            name_prefixes = ["Example"]
        "#;
        verify_stdio_driver_conformance(
            manifest,
            Some(Path::new("/bin/sh")),
            &["-c".to_owned(), script.to_owned()],
            &[],
        )
        .expect_err("fixture violates stdio conformance")
    }

    #[test]
    fn rejects_response_with_another_request_id() {
        let report = run_driver(
            r#"read -r request
               printf '%s\n' '{"rpcVersion":"1.0","id":42,"error":{"code":"PROTOCOL_ERROR","message":"unsupported version"}}'"#,
        );
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.contains("mismatched response id")),
            "{report:?}"
        );
    }

    #[test]
    fn rejects_oversized_stdout_frame_without_newline() {
        let report = run_driver("read -r request; exec head -c 4194305 /dev/zero");
        assert!(
            report.violations.iter().any(|violation| {
                violation.contains("driver stdout frame exceeds 4 MiB (4194304 bytes)")
            }),
            "{report:?}"
        );
    }

    #[test]
    fn times_out_waiting_for_driver_response() {
        let report = run_driver("exec sleep 12");
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.contains("timed out waiting for response")),
            "{report:?}"
        );
    }

    #[test]
    fn times_out_waiting_for_driver_exit() {
        let report = run_driver("exec 1>&-; exec sleep 7");
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.contains("timed out waiting for driver exit")),
            "{report:?}"
        );
    }
}
