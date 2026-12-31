# Contributing to `open-audioctl`

The contract repository uses MITNC-1.1 (`LicenseRef-MITNC-1.1`). See [LICENSE](../LICENSE).

Thank you for helping build open, vendor-neutral control for audio hardware.

## 1. Where Changes Belong

- **Contract `v1`, JSON Schemas, D-Bus XML, transport traits, conformance verifier** → `open-audioctl/contract`
- **Shared driver runtime, Linux transport adapters, shared Airoha RACE/FOTA library** → `open-audioctl/driver-common`
- **Starter template & example USB microphone driver** → `open-audioctl/driver-template`
- **Vendor device support, protocol libraries, & translations** → `open-audioctl/driver-<vendor>`
- **Linux daemon (`open-audioctld`), CLI (`open-audioctl`), `system.audio`** → `open-audioctl/daemon`
- **KDE Plasma 6 widget or other desktop clients** → `open-audioctl/ui-*`

Do not add vendor conditionals or device-specific strings to `daemon` or `ui-*`. If a hardware capability cannot be expressed cleanly in `v1.0`, propose a typed, vendor-neutral primitive for `v1.x` in `open-audioctl/contract`.

## 2. Clean-Room Protocol, Asset Rights, & Security Policy

- **No decompiled vendor source code**: `PROTOCOL.md` and driver code must be independently written clean-room implementations documented from packet captures, behavioral probes, or public specifications.
- **Asset redistribution rights**: Only include product images with verified redistribution rights. Unverified local images stay outside repositories (under `$XDG_DATA_HOME/open-audioctl/assets/<vendor>/` or theme icons).
- **No raw secrets or personal data**: Never commit API passwords, private signing keys, vendor SDM credentials, raw captures, APKs, `reverse/` artifacts, or personal device MAC addresses. Cloud credentials (when required) are loaded from local user configuration outside the repository.
- **Memory safety & lint hygiene**: All official Rust workspaces enforce edition 2024, MSRV 1.100.1, resolver 3, `unsafe_code = "forbid"`, and `clippy::pedantic = "warn"` with `-D warnings` in CI. Production paths avoid `unwrap`/`expect`/`panic`.
- **Firmware flashing safety**: Every flash/commit operation MUST require `confirmed: true`, re-verify device identity, battery level, model, image type, and integrity before erasing flash, enforce `is_cancellable`, and never auto-retry on an indeterminate write outcome.

## 3. AI-Assisted Contributions

AI coding tools are welcome during development. Authors must review, test, and take responsibility for every change they submit.

We reject commits and pull requests that contain AI or LLM `Co-Authored-By:` trailers or similar attribution to a model, tool, or service. The contributor list credits people. Git history is reserved for project work and stays free of advertising for AI models and services.

## 4. Pull Request Checklist

- [ ] I reviewed and tested every change and take responsibility for it. My commits and pull request contain no AI or LLM `Co-Authored-By:` trailers or similar model, tool, or service attribution.

### For Contract PRs (`open-audioctl/contract`)
- [ ] Preserves backwards compatibility within `v1.x` (`additionalProperties: false` intact).
- [ ] Updates `spec/schema/v1/`, `spec/dbus/v1/`, Rust types in `crates/open-audioctl-contract`, and docs together.
- [ ] Updates Draft 2020-12 schema and behavioral checks in `crates/open-audioctl-conformance`.
- [ ] `cargo fmt --all -- --check`, `cargo test --locked --workspace --all-features`, and `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` pass.

### For Driver PRs (`open-audioctl/driver-<vendor>`)
- [ ] Protocol crate `open-audioctl-<vendor>` has zero Linux/daemon/runtime dependencies (`cargo tree -p open-audioctl-<vendor> -e normal`).
- [ ] All user-facing strings live in `i18n/en.json` and match key-for-key in all additional locales (`validate_completeness`).
- [ ] Byte-level tests cover wire frames and reject invalid/unconfirmed writes before transport I/O.
- [ ] `tests/conformance.rs` and `tests/rpc_stdio.rs` pass against the real `manifest.toml`.
- [ ] USB drivers ship a narrow `TAG+="uaccess"` `udev` rule matching VID/PID/interface.
- [ ] `README.md` honestly records per-feature verification status (`verified` / `experimental` / `read-only`).
