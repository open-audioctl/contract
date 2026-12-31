//! Standalone CLI runner verifying any `DriverRpc v1` stdio driver executable against `v1.0` schemas.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use open_audioctl_conformance::verify_stdio_driver_conformance;
use open_audioctl_contract::DiscoveredDevice;

fn usage() -> &'static str {
    "Usage: open-audioctl-conformance --manifest <manifest.toml> --candidates <candidates.json> [--exec <binary>] [--arg <arg>...]"
}

fn main() -> ExitCode {
    let mut manifest_path: Option<PathBuf> = None;
    let mut candidates_path: Option<PathBuf> = None;
    let mut exec_override: Option<PathBuf> = None;
    let mut extra_args: Vec<String> = Vec::new();

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--manifest" => manifest_path = args.next().map(PathBuf::from),
            "--candidates" => candidates_path = args.next().map(PathBuf::from),
            "--exec" => exec_override = args.next().map(PathBuf::from),
            "--arg" => {
                if let Some(a) = args.next() {
                    extra_args.push(a);
                } else {
                    eprintln!("{}", usage());
                    return ExitCode::from(2);
                }
            }
            "--help" | "-h" => {
                println!("{}", usage());
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown argument: {other}\n{}", usage());
                return ExitCode::from(2);
            }
        }
    }

    let (Some(mpath), Some(cpath)) = (manifest_path, candidates_path) else {
        eprintln!("{}", usage());
        return ExitCode::from(2);
    };

    let manifest_toml = match fs::read_to_string(&mpath) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("failed to read {}: {err}", mpath.display());
            return ExitCode::FAILURE;
        }
    };
    let candidates_raw = match fs::read_to_string(&cpath) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("failed to read {}: {err}", cpath.display());
            return ExitCode::FAILURE;
        }
    };
    let candidates: Vec<DiscoveredDevice> = match serde_json::from_str(&candidates_raw) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("failed to parse candidates JSON: {err}");
            return ExitCode::FAILURE;
        }
    };

    match verify_stdio_driver_conformance(
        &manifest_toml,
        exec_override.as_deref(),
        &extra_args,
        &candidates,
    ) {
        Ok(()) => {
            println!("open-audioctl-conformance: PASS");
            ExitCode::SUCCESS
        }
        Err(report) => {
            eprintln!(
                "open-audioctl-conformance: FAIL ({} violations)",
                report.violations.len()
            );
            for v in report.violations {
                eprintln!("  - {v}");
            }
            ExitCode::FAILURE
        }
    }
}
