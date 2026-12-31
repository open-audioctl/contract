# Driver Authoring Guide — `open-audioctl`

The contract SDK uses MITNC-1.1 (`LicenseRef-MITNC-1.1`). See [LICENSE](../LICENSE).

This guide explains how to build, structure, test, and package a standalone vendor driver (for headphones, TWS earbuds, gaming headsets, USB microphones, or audio interfaces) using `open-audioctl/driver-template`.

## 1. Repository & Workspace Layout

**One vendor = one repository** (`open-audioctl/driver-<vendor>`). Every Rust vendor repository is a two-crate workspace cleanly separating OS-agnostic protocol logic from the Linux driver process:

```text
driver-<vendor>/
├── Cargo.toml                   # Workspace: protocol/ + driver/
├── Cargo.lock                   # Committed lockfile (MSRV 1.100.1, edition 2024, resolver 3)
├── manifest.toml                # Installed to /usr/share/open-audioctl/drivers/<vendor>.toml
├── README.md                    # Supported models matrix, feature status, verified build commands
├── PROTOCOL.md                  # Clean-room wire protocol documentation (no secrets)
├── protocol/                    # Crate open-audioctl-<vendor> ([lib], OS-agnostic)
│   ├── Cargo.toml               # Depends ONLY on open-audioctl-contract, open-audioctl-transport (+ open-audioctl-airoha if shared)
│   ├── src/
│   │   ├── lib.rs
│   │   ├── models/              # One module per hardware model (capabilities, matching)
│   │   ├── protocol/            # Shared wire framing, CRC, session logic over transport traits
│   │   └── firmware/            # Optional cloud check / FOTA logic (omit directory if unused)
│   └── tests/
│       └── protocol_vectors.rs  # Byte-level encode/decode and mock-transport tests
├── driver/                      # Crate open-audioctl-driver-<vendor> ([lib] + [[bin]])
│   ├── Cargo.toml               # Links protocol crate + open-audioctl-driver-runtime + open-audioctl-transport-linux
│   ├── src/
│   │   ├── lib.rs               # AudioDeviceDriver / AudioDeviceSession / AssetProvider
│   │   ├── main.rs              # Thin Tokio entrypoint calling serve_stdio + models/mode-dry-run CLI
│   │   └── i18n.rs              # LocaleCatalog loader
│   └── tests/
│       ├── conformance.rs       # open-audioctl-conformance + real manifest.toml
│       └── rpc_stdio.rs         # End-to-end DriverRpc v1 stdio binary tests
├── i18n/
│   ├── en.json                  # Mandatory baseline translation catalog
│   └── ru.json                  # Additional Linux-locale catalogs
├── assets/                      # Optional PNG artwork with verified redistribution rights
├── udev/                        # Required only when accessing USB HID / USB control
│   └── 70-open-audioctl-driver-<vendor>.rules
└── packaging/
    └── PKGBUILD                 # Arch package open-audioctl-driver-<vendor>
```

Do not create empty placeholder directories. Shared chipset implementations (such as Airoha RACE/FOTA) live in `open-audioctl/driver-common` (`open-audioctl-airoha`) rather than leaking into `open-audioctl/contract`.

## 2. Supporting Multiple Models Cleanly

- **`protocol/src/protocol/`** implements framing, checksums, and session exchanges over `open-audioctl-transport` traits (`ByteStream`, `Clock`, `RfcommConnector`, `BleGattTransport`, `AttChannel`, `HidTransport`, `HttpClient`).
- **`protocol/src/models/`** declares per-model `ModelSpec` tables (matching rules, `DeviceKind`, limits such as EQ bands or gain range, supported sections).
- Adding a second model adds a new module in `protocol/src/models/`, a `[[match]]` entry in `manifest.toml` if needed, localized strings in `i18n/`, and fixture/vector tests — without duplicating wire framing or daemon/UI code.

## 3. Localization (`i18n/`)

- Every user-visible string (metric labels/tooltips, section titles/subtitles, group titles, control labels/hints/disabled reasons, option labels/hints, confirmation prompts, progress steps, localized errors) comes from `i18n/*.json`.
- Pre-resolve the locale once per request via `LocaleCatalog::for_locale(&locale)` (`ru-RU` → `ru` → `en`).
- Verify `catalog.validate_completeness()` in unit tests so missing keys, blank strings, or raw-key fallbacks fail CI immediately.
- For CJK/non-Latin voice language labels, include the English name alongside the native script.

## 4. USB Device Access & Narrow `udev` Rules

On Linux, `/dev/hidraw*` and `/dev/bus/usb/*/*` default to `0600 root:root`. Drivers that write to USB HID or USB control endpoints MUST ship `/usr/lib/udev/rules.d/70-open-audioctl-driver-<vendor>.rules`:

```udev
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="1532", ATTRS{idProduct}=="0a61", IMPORT{builtin}="usb_id", ENV{ID_USB_INTERFACE_NUM}=="03", TAG+="uaccess"
```

- Match exact `idVendor`, `idProduct`, and `ENV{ID_USB_INTERFACE_NUM}` (after `IMPORT{builtin}="usb_id"`) on a single USB parent.
- Use `TAG+="uaccess"` so only the active local session receives ACL access — NEVER `MODE="0666"`, NEVER run drivers as `root`.
- Read-only sysfs inspection (e.g. Soundcore dongle presence without HID writes) does not grant `hidraw` access.
- User-local installations (`~/.local/share/open-audioctl/drivers/`) rely on already-installed system `udev` rules.

## 5. Testing Requirements

1. **Protocol vectors (`protocol/tests/protocol_vectors.rs`)**: exact wire frames, bounds rejection before I/O, and replay tests using `open-audioctl-transport` mocks (no physical hardware).
2. **Conformance (`driver/tests/conformance.rs`)**: runs `open-audioctl-conformance` against the real `manifest.toml` and mock transport (Draft 2020-12 JSON Schemas, locales, confirm gates, zero writes on error).
3. **Stdio RPC (`driver/tests/rpc_stdio.rs`)**: spawns the real driver binary and verifies `hello`, `probe`, `get_overview`, `read_metrics`, `read_section`, `set_control`, `invoke_action`, `get_asset`, `close_session`, `shutdown`, and error handling.
4. **Dependency boundary check**: `cargo tree -p open-audioctl-<vendor> -e normal` MUST NOT contain `bluer`, `hidapi`, `zbus`, `reqwest`, or `open-audioctl-driver-runtime`.
5. **Hardware smoke check**: verify non-sudo ACL (`getfacl`) and live read/write on physical hardware before tagging an official release.

## 6. Packaging (`packaging/PKGBUILD`)

A driver package (`open-audioctl-driver-<vendor>`) depends on `open-audioctl` (plus only the runtime libraries/tools it genuinely invokes) and installs:
- `/usr/lib/open-audioctl/drivers/open-audioctl-driver-<vendor>` (`0755`)
- `/usr/share/open-audioctl/drivers/<vendor>.toml` (`0644`)
- `/usr/lib/udev/rules.d/70-open-audioctl-driver-<vendor>.rules` (`0644`, if USB writes are used)

Artwork assets are served through `AssetProvider` (`get_asset`) rather than bundled in UI packages.
