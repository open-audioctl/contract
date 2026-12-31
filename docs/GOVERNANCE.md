# Organization Governance & Driver Onboarding — `open-audioctl`

This document defines repository structure under the `open-audioctl` organization and how community-authored drivers join the catalog.

The contract repository uses MITNC-1.1 (`LicenseRef-MITNC-1.1`). See [LICENSE](../LICENSE).

## 1. Repository Naming Convention

| Repository | Role | Package / Artifacts |
|---|---|---|
| `.github` | Organization profile and reusable CI workflow (`driver-conformance.yml`) | — |
| `contract` | Versioned specs (`v1.0`), `open-audioctl-contract`, `open-audioctl-transport`, `open-audioctl-conformance` | SDK crates |
| `driver-common` | `open-audioctl-driver-runtime`, `open-audioctl-transport-linux`, `open-audioctl-airoha` | Shared Rust crates (no standalone system package) |
| `driver-template` | Starter template and reference USB microphone example | `open-audioctl-example`, `open-audioctl-driver-example` |
| `driver-<vendor>` | Standalone vendor workspace (`protocol/` + `driver/`) | `open-audioctl-<vendor>`, `open-audioctl-driver-<vendor>` |
| `daemon` | Linux daemon (`open-audioctld`), CLI (`open-audioctl`), `system.audio` | Single package `open-audioctl` |
| `ui-plasma` | Native KDE Plasma 6 widget (`io.github.open_audioctl.plasma`) | `open-audioctl-plasma` |

Current vendor repositories: `driver-sony`, `driver-technics`, `driver-razer`, `driver-soundcore`.
`driver-google` (`open-audioctl-google`, `open-audioctl-driver-google`) is reserved strictly as a naming convention; no Google protocol driver is currently claimed.

## 2. Driver Maturity Tiers & Intake Process

### External / Community (No Organization Approval Required)
- Any external implementation (Rust, Go, Python, C++, …) works directly with `open-audioctld` without organization permission once installed with a valid `manifest.toml` under `$XDG_DATA_HOME/open-audioctl/drivers/` or `/usr/share/open-audioctl/drivers/`.
- External drivers can verify themselves offline against `open-audioctl-conformance` via stdio wire vectors without linking Rust SDK crates.

### Adding Models or Submitting a New Vendor Driver
- **Existing vendor**: open a pull request directly in `open-audioctl/driver-<vendor>` adding the model under `protocol/src/models/`, manifest match rules, localization, and vector tests.
- **New vendor**: open an intake request documenting:
  1. Source repository URL and maintainer/owner.
  2. Target vendor, hardware model(s), and honest per-feature support status.
  3. License and code/image redistribution rights (clean-room protocol, zero secrets, zero unnecessary permissions).
  4. Target contract version (`1.0`) and conformance + byte-level vector CI results.

### Incubator
After reviewing license, clean-room sources, absence of secrets/excessive permissions, and passing CI (`driver-conformance.yml` + byte vectors), the repository may be transferred into the organization as an incubator repository with full original authorship preserved.

### Official
An incubator driver is promoted to official status only after:
1. An active maintainer is assigned to own the repository and contract updates.
2. Declared features are verified on real physical hardware (including non-sudo ACL checks for USB).
3. A working standalone package (`PKGBUILD` / release archive) builds cleanly offline from its exported source archive.

Publication and official status are never declared automatically.

## 3. Contract Evolution Process

1. **Patch (`1.0.x`)**: schema/docs/conformance fixes with zero wire changes.
2. **Minor (`1.x.0`)**: additive primitives or optional fields with a new fixed schema and two-sided conformance tests. `Device1` serves strictly `1.0` to `1.0` clients; unsupported minor versions fail during `hello` handshake.
3. **Major (`2.0.0`)**: incompatible changes published as parallel `*2` D-Bus interfaces alongside `*1`.
