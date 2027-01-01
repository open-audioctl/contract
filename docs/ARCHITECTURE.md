# Architecture — `open-audioctl`

This document defines the architectural boundaries, process model, IPC contracts, and dependency direction of the `open-audioctl` ecosystem (`v1.0`).

## 1. Dependency Inversion

Every repository depends **inward** on `open-audioctl/contract` (`v1.0`).

- **Vendor protocol libraries (`open-audioctl-<vendor>`)** depend ONLY on `open-audioctl-contract` and `open-audioctl-transport` (plus `open-audioctl-airoha` when sharing Airoha RACE/FOTA framing). Linux I/O crates (`bluer`, `hidapi`, `zbus`, `reqwest`), CLI, and process runtimes MUST NOT enter the protocol library dependency tree.
- **Vendor driver packages (`open-audioctl-driver-<vendor>`)** link their protocol library with `open-audioctl-driver-runtime` and `open-audioctl-transport-linux` (from `driver-common`), ship a manifest (`<vendor>.toml`), and (for USB devices) a narrow `udev` rule.
- **Daemon (`open-audioctld`) and CLI (`open-audioctl`)** ship together in a single `open-audioctl` package. The daemon discovers hardware (BlueZ, udev/sysfs), evaluates manifests, supervises out-of-process driver binaries via `DriverRpc v1`, provides built-in `system.audio` (PipeWire/PulseAudio), and exposes D-Bus `v1`. It has zero compile-time dependencies on any vendor crate.
- **UI clients (`ui-plasma`, CLI, future clients)** depend ONLY on D-Bus `v1` (plus OS volume/mixer APIs). UI clients contain zero vendor conditionals, zero hardcoded device models, zero codec dictionaries, and zero bundled device photos. Optional vendor-neutral snapshot presentation conventions, including RGB groups and companion devices, are defined in [DRIVER_AUTHORING](DRIVER_AUTHORING.md#vendor-neutral-snapshots-and-rgb-controls); literal device-specific IDs never acquire client-side semantics.

```text
┌─────────────────────────────┐    D-Bus v1     ┌─────────────────────────────────┐
│  UI Clients (Plasma, CLI…)  │ ◄─────────────► │     open-audioctld (Daemon)     │
│  Renders closed v1 primitives│  Manager1 /    │  Discovery, Registry, PipeWire  │
│  + OS volume/mixer          │  Device1        │  system.audio, Process supervis.│
└─────────────────────────────┘                 └───────────────┬─────────────────┘
                                                                │ DriverRpc v1
                                                                │ (NDJSON over stdio)
                              ┌─────────────────────────────────┼─────────────────────────────────┐
                              ▼                                 ▼                                 ▼
                  ┌───────────────────────┐         ┌───────────────────────┐         ┌───────────────────────┐
                  │ driver-sony (process) │         │ driver-razer (process)│         │ driver-example (mic)  │
                  │ protocol/ + driver/   │         │ protocol/ + driver/   │         │ protocol/ + driver/   │
                  │ i18n/ + assets/       │         │ i18n/ + assets/       │         │ i18n/ + assets/       │
                  └───────────────────────┘         └───────────────────────┘         └───────────────────────┘
```

## 2. Pluggable Out-of-Process Driver Packages

Users install or remove vendor driver packages (`open-audioctl-driver-sony`, `open-audioctl-driver-technics`, `open-audioctl-driver-razer`, `open-audioctl-driver-soundcore`, or third-party packages) without rebuilding or restarting `open-audioctld` or `ui-plasma`.

### Discovery Paths

`open-audioctld` watches manifest directories in precedence order (higher priority overrides the same `driver_id`; two manifests with the same `driver_id` inside the same directory are a conflict):

1. `$XDG_DATA_HOME/open-audioctl/drivers/*.toml` (default `~/.local/share/open-audioctl/drivers/`)
2. `/usr/local/share/open-audioctl/drivers/*.toml`
3. `/usr/share/open-audioctl/drivers/*.toml`

Only absolute `exec` paths inside `lib/open-audioctl/drivers` of the selected prefix, with safe permissions and without path traversal, are spawned directly (never via a shell or `sudo`). Installing an external binary requires trusting its author; the process boundary provides fault isolation, not a security sandbox.

### On-Demand Process Activation & Session Lifecycle

1. On startup, BlueZ/udev hotplug, resume, and `Manager1.Refresh`, `open-audioctld` matches discovered endpoints against manifest `[[match]]` rules.
2. Drivers with no matching hardware are never spawned.
3. Matched drivers are spawned once per `driver_id` (`hello` → `probe`), managing independent per-device sessions.
4. Sessions open lazily on first client request unless `DeviceBinding.background == true` (used only when maintaining an active hardware link, such as a wireless dongle).
5. Normal RPC timeouts are 5 s (`hello`/`probe`) and 30 s (read/write); a full per-device queue returns `BUSY`. Long-running operations (such as firmware flashing) return their initial `Progress` snapshot immediately and run asynchronously while holding the session open across client disconnects, temporary device reboots, or package upgrades until reaching a terminal state.
6. A crash, EOF, or protocol error in one driver affects only that driver's devices; all other drivers and `system.audio` remain healthy.

## 3. Session D-Bus Object Model (`v1`)

- Service name: `io.github.open_audioctl.Daemon`
- Root object path: `/io/github/open_audioctl` (`org.freedesktop.DBus.ObjectManager` + `io.github.open_audioctl.Manager1`)
- Device object paths: `/io/github/open_audioctl/devices/d<hex-utf8-device-id>` (`io.github.open_audioctl.Device1`)

### `Manager1`
- Properties: `ApiVersion: s` (`"1.0"`), `InstalledDrivers: as`, `DevicePaths: ao`
- Methods: `Refresh()`, `GetAsset(asset_id: s) -> (mime_type: s, data: ay)`
- Signals: `DriversReloaded(driver_ids: as)`

The read-only `Manager1.Proxy` property exposes the effective firmware and cloud proxy with URL userinfo redacted. `Manager1.SetProxy` updates the running daemon and persists the setting. The daemon passes the proxy to driver processes through `OPEN_AUDIOCTL_PROXY`, which takes precedence over standard proxy environment variables. `open-audioctld --proxy <URL>` supplies a startup override. Proxy changes restart idle drivers and defer restarts for drivers with active jobs.

### Optional `Recommendations1`

On the root object, `GetRecommendations() → s` returns a [versioned snapshot](../spec/recommendations/v1/snapshot.schema.json) of the last completed discovery pass. Subscribe to `RecommendationsChanged()` before reading the initial snapshot. Revision zero means discovery is pending. Revisions advance on content changes and restart with the bus owner. A `deviceKey` is an optional zero-based index into the current `Manager1.DevicePaths` list. Verify the live overview before using this hint. The daemon reports hardware support and registry diagnostics. Only a client can initiate package installation with user consent.

### `Device1`
- Properties: `Id`, `DriverId`, `Kind`, `Vendor`, `Model`, `DisplayName`, `Address`, `Connected`, `Writable`, `ThemeIcon`, `AssetId`, `Revision: t`
- Methods:
  - `GetOverview(locale: s) -> s`
  - `ReadMetrics(locale: s) -> s`
  - `ReadSection(section_id: s, locale: s) -> s`
  - `SetControl(control_id: s, value_json: s, confirmed: b, locale: s) -> s`
  - `InvokeAction(action_id: s, args_json: s, confirmed: b, locale: s) -> s`
  - `CloseSession()`
- Signals: `OverviewChanged()`, `SectionChanged(section_id: s)` (plus `PropertiesChanged` on `Revision`)

## 4. Built-in System Audio Provider (`system.audio`)

OS-level audio properties (active Bluetooth A2DP/HFP/BAP profile, LDAC quality, sample format/rate, PipeWire/PulseAudio sink/source mapping `outputNames`/`inputNames`, route restoration on `route_changed`, and playback resume across `expectsReconnect`) are provided by the daemon under the reserved `driverId = "system"`. Third-party drivers MUST NOT claim `driver_id = "system"` or use the `"system."` prefix for section or control IDs.

## 5. Localization Flow

1. Clients pass their POSIX/BCP-47 locale per request (`ru_RU.UTF-8`, `en_US`, …). An empty locale uses the daemon's session locale (`LC_MESSAGES` / `LANG`), and `C`/`POSIX`/unknown locales fall back to `"en"`.
2. Snapshots are localized strictly per request; one client's locale never leaks into another client's snapshot.
3. UI clients translate only their own shell chrome via platform i18n (e.g. KDE i18n).
