<p align="center">
  <img src="docs/assets/logo.svg" alt="open-audioctl/contract" width="640">
</p>

[![CI](https://github.com/open-audioctl/contract/actions/workflows/ci.yml/badge.svg)](https://github.com/open-audioctl/contract/actions/workflows/ci.yml)
[![License: MITNC-1.1](https://img.shields.io/badge/License-MITNC--1.1-blue.svg)](LICENSE)
[![Contract](https://img.shields.io/badge/Contract-v1.0-0ea5e9.svg)](https://github.com/open-audioctl/contract)
[![MSRV](https://img.shields.io/badge/MSRV-1.100.1-orange.svg)](rust-toolchain.toml)

This repository defines how open-audioctl drivers, the Linux daemon, and clients work together. It provides Rust types and transport traits, JSON schemas, D-Bus interfaces, and a conformance checker for driver authors.

## Quick Start

### From crates.io

```sh
cargo add open-audioctl-contract open-audioctl-transport
cargo install open-audioctl-conformance
```

### From source

From the repository root, run the workspace checks with the pinned Rust toolchain.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features
bash -n scripts/export-sdk.sh
```

To write a driver, start with the driver authoring guide. For wire formats, schema rules, and versioning, see the v1.0 specification. [Driver authoring guide](docs/DRIVER_AUTHORING.md) · [Contract v1.0](docs/CONTRACT_v1.md)

Drivers describe the controls and provide labels and artwork for each supported device. Clients use those descriptions to present a consistent interface across brands. Users can install drivers separately, and other projects can reuse the protocol libraries through the platform-independent transport traits.

## Repository Contents

| Path | Purpose |
|---|---|
| `docs/ARCHITECTURE.md` | System topology, pluggable out-of-process drivers, D-Bus `v1`, `DriverRpc v1`, localization |
| `docs/CONTRACT_v1.md` | Authoritative `v1.0` contract specification: primitives, `DriverRpc v1`, schema rules, versioning |
| `docs/DRIVER_AUTHORING.md` | Guide to authoring a multi-model headphone or USB microphone driver (`udev`, i18n, conformance) |
| `docs/CONTRIBUTING.md` | Pull request checklist, clean-room protocol policy, security rules, conformance CI |
| `docs/GOVERNANCE.md` | Organization repo layout and driver maturity tiers (External / Incubator / Official) |
| `spec/schema/v1/` | JSON schemas for manifests, device data, and driver messages |
| `spec/dbus/v1/` | D-Bus interface definitions |
| `crates/open-audioctl-contract` | Pure Rust domain, UI primitive, localization, manifest, validation, and `DriverRpc v1` crate |
| `crates/open-audioctl-transport` | Platform-independent transport traits and test helpers |
| `crates/open-audioctl-conformance` | Driver conformance checker |
| `scripts/export-sdk.sh` | Exports pinned local SDK sources (`contract` and `driver-common`) for offline/reproducible builds |

## Organization Repository Map

- `open-audioctl/.github` — Organization profile (`profile/README.md`) and reusable CI workflow (`driver-conformance.yml`)
- `open-audioctl/contract` — This repository (`v1.0` specs, contract/transport/conformance crates)
- `open-audioctl/driver-common` — Shared driver runtime (`open-audioctl-driver-runtime`), Linux adapters (`open-audioctl-transport-linux`), and Airoha RACE/FOTA library (`open-audioctl-airoha`)
- `open-audioctl/driver-template` — Standalone copy-ready starter repository with a working USB microphone example (`open-audioctl-example`, `open-audioctl-driver-example`)
- `open-audioctl/driver-sony`, `driver-technics`, `driver-razer`, `driver-soundcore` — Standalone vendor driver packages (`open-audioctl-driver-<vendor>`)
- `open-audioctl/daemon` — Single Arch package `open-audioctl` providing `open-audioctld` (`open-audioctld.service`) and `open-audioctl` CLI
- `open-audioctl/ui-plasma` — Native KDE Plasma 6 widget (`open-audioctl-plasma`)

## License

Licensed under [MITNC-1.1](LICENSE) (`LicenseRef-MITNC-1.1`).
