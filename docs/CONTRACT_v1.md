# Contract Specification `v1.0` — `open-audioctl`

This specification is normative for `open-audioctl` contract `v1.0`. Every driver, daemon implementation, and UI client targeting `v1.0` MUST conform to `spec/schema/v1/` and `spec/dbus/v1/`.

## 1. Closed Primitive Set & Versioning Policy

- `SCHEMA_VERSION_V1 = "1.0"` and `RPC_VERSION_V1 = "1.0"`.
- Every object definition in `spec/schema/v1/*.schema.json` sets `"additionalProperties": false`, including RPC parameters, responses, and nested control variants.
- **Forbidden**: vendor-specific keys (`sony`, `razer`, `vendorMeta`), arbitrary extension bags (`extra`), inline styles, HTML, scripts, or text-based capability sniffing in UI clients.
- Required string fields MUST be non-empty after `trim()`. IDs within every collection MUST be unique, and command target IDs within a device MUST not collide. If the same control appears in both `quickControls` and a section, it MUST have identical `id`, `kind`, and `writable` flag.
- **Evolution**:
  - New primitives or optional fields require a minor contract version (`1.1`, `1.2`) with its own fixed schema and two-sided conformance tests.
  - Newer consumers MUST still speak `1.0`; `Device1` serves strictly `1.0` by default to `1.0` clients.
  - Unsupported minor versions MUST be rejected during `hello` handshake rather than pushing new fields through a closed `1.0` schema.
  - Breaking changes ship as parallel `*2` D-Bus interfaces alongside `*1`.

## 2. Device Identity & Discovery

### `DeviceKind` (`#[non_exhaustive]`)
`headphones`, `earbuds`, `headset`, `microphone`, `audio_interface`, `speaker`, `dongle`.

### `DeviceVisual`
- `themeIcon` (required): Freedesktop icon name fallback.
- `assetId` *(optional)*: Opaque registered asset identifier fetched via `Manager1.GetAsset` / `get_asset` (PNG, size-bounded). Missing assets return `INVALID_ARGS` and UI falls back to `themeIcon`.

### `DiscoveredDevice` & `DeviceBinding`
- `DiscoveredDevice`: `{ endpointId, transport }` where `transport.kind` is `"bluetooth"`, `"usb_hid"`, or `"usb_control"`.
  - `bluetooth`: `address`, `name`, `alias?`, `modalias?`, `uuids?`, `companyIds?`, `connected?`, `paired?`, `blocked?`, `batteryPercent?`.
  - `usb_hid`: `address`, `vid`, `pid`, `serial?`, `sysfsPort?`, `interfaceNumber?`, `usagePages?`, `product?`, `path?`.
  - `usb_control`: `address`, `vid`, `pid`, `serial?`, `sysfsPort?`, `interfaceNumber?`, `product?`, `path?`.
- `DeviceBinding`: `{ descriptor, endpointIds, background? }`. Groups unambiguously linked endpoints (e.g. Bluetooth + USB dongle of one headset) into a single logical device. `background: true` is reserved for drivers that must keep a background link monitor active without an open UI.

## 3. Semantic Primitives (`v1.0`)

### 3.1 `Metric` (Read-Only State Indicator)
Fields: `id`, `kind` (`"battery" | "level" | "status"`), `shortLabel`, `label`, `valueText`, `percent? (0..=100)`, `state` (`"normal" | "low" | "charging" | "cached" | "unavailable"`), `charging?: boolean`, `tooltip`.

- `Metric` is strictly read-only.
- `charging` is permitted ONLY when `kind == "battery"`. It separates known charging state from reading freshness so `state: "cached"` may still carry `charging: true/false`. For live battery states (`normal`, `low`, `charging`), `charging` MUST agree with `state`.

### 3.2 `Notice` & `NoticeAction`
- `Notice`: `{ id, severity, category?, text, actions }`.
  - `severity`: `"info" | "positive" | "warning" | "error"`.
  - `category` *(optional)*: `"update_available" | "operation"`.
- `NoticeAction`: `{ actionId? | sectionId?, label, icon?, confirm? }`.
  - Exactly ONE of `actionId` (invokes `InvokeAction`) or `sectionId` (local UI navigation to a section) MUST be present.

### 3.3 `SectionDescriptor` & `ControlGroup`
- `SectionDescriptor`: `{ id, title, subtitle, icon, badge, refreshActionId? }`.
  - `refreshActionId` *(optional)* names an action triggered once on connect for cache-aware background checks.
- `ControlGroup`: `{ id, title?, controls }`.

### 3.4 `DeviceSnapshot` & `SectionSnapshot`
- `DeviceSnapshot`: `{ schemaVersion: "1.0", locale, device, connected, writable, subtitle?, subtitleSectionId?, primaryChoiceId?, outputNames?, inputNames?, metrics, quickControls, notices, sections }`.
  - `primaryChoiceId` *(optional)* names a `choice` control in `quickControls` cycled by quick shortcuts (e.g. tray middle-click).
  - `outputNames` and `inputNames` *(optional)* are populated solely by the daemon from PipeWire/PulseAudio.
- `SectionSnapshot`: `{ schemaVersion: "1.0", locale, deviceId, sectionId, notices, groups }`.
- `Snapshot`: strict disjoint union of `DeviceSnapshot` and `SectionSnapshot`, returned by `set_control` and `invoke_action`.

### 3.5 `Control` (Closed Union of 7 Kinds)
Common fields: `id`, `kind`, `label`, `hint?`, `writable`, `disabledReason?`, `confirm?`, `expectsReconnect?`.

1. **`toggle`**: `value: boolean`.
2. **`choice`**: `value: string`, `presentation: "dropdown" | "segmented"`, `options: ChoiceOption[]`.
   - `ChoiceOption`: `{ value, label, hint?, icon?, confirm? }`. Selected `value` MUST exist in `options`.
3. **`range`**: `value`, `min`, `max`, `step (>= 1)`, `unit?`, `formattedValue?`. `min <= value <= max` and `(value - min) % step == 0` (checked without integer overflow).
4. **`curve`**: `revision: string`, `bands: CurveBand[] (>= 2)`, `min`, `max`, `step (>= 1)`, `unit`, `extraSliders?: CurveExtraSlider[]`, `applyLabel`, `cancelLabel`.
   - `revision` is an opaque token that changes whenever the active EQ slot or underlying values change.
5. **`action`**: `buttonLabel`, `icon?`, `emphasis: "normal" | "primary" | "destructive"`, `options?: ChoiceOption[]`, `acceptsLocalFile?: boolean`.
   - Distinct operations (e.g. firmware flash vs voice-pack install) MUST be separate `action` controls in separate groups rather than mutating shared "selected target" state across clients.
   - A single-option action passes its option value automatically; a multi-option action requires an explicit local selection before confirmation.
   - `acceptsLocalFile: true` is declared only when the driver supports explicit absolute local file selection (checked and read by the driver only after confirmation; firmware binaries are never sent over RPC).
6. **`progress`**: `writable: false`, `state: "idle" | "running" | "completed" | "failed" | "cancelled"`, `stageTitle?`, `stepText`, `percent (0..=100)`, `detail?`, `cancellable`, `cancelActionId?`, `cancelLabel?`, `error?`.
   - `cancelActionId` and `cancelLabel` MUST both be present if and only if `cancellable == true`.
7. **`text`**: `writable: false`, `value`, `monospace?`, `url?`.
   - `url` MUST use `https://` and is opened only on explicit user click.

## 4. Typed Write & Action Inputs

- **`ControlValue`** (passed to `set_control` / `SetControl`): closed union of `boolean`, `integer`, `string`, or `CurveEdit { revision, bands: [{ id, value }], extraSliders?: [{ id, value }] }`.
  - Curve edits MUST supply the complete set of `{ id, value }` without duplicates and match the current `revision`; mismatch returns `PRECONDITION_FAILED`.
  - Invalid values MUST be rejected with `INVALID_ARGS` before hardware I/O (never silently clamped).
- **`ActionInput`** (passed as `args` / `args_json` to `invoke_action` / `InvokeAction`): `{ option?: string, localFile?: string }`, `{}` for plain buttons.

## 5. Confirmation & Error Codes

- Confirmation defaults to unconfirmed (`false` on the wire, `Confirmation::Unconfirmed` in Rust).
- Confirm-gated controls, choice options, and actions MUST check `writable`, `confirm`, `expectsReconnect`, valid arguments, and preconditions before issuing any hardware I/O.
- `CONFIRMATION_REQUIRED`, `READ_ONLY`, `INVALID_ARGS`, and `UNKNOWN_*` MUST NEVER emit hardware commands.
- Error codes (`DriverRpc v1` and `io.github.open_audioctl.Error.<CODE>`):
  `INVALID_ARGS`, `UNKNOWN_DEVICE`, `UNKNOWN_SECTION`, `UNKNOWN_CONTROL`, `CONFIRMATION_REQUIRED`, `READ_ONLY`, `PRECONDITION_FAILED`, `BUSY`, `TRANSPORT_ERROR`, `PROTOCOL_ERROR`, `TIMEOUT`, `CANCELLED`, `INTERNAL_ERROR`.
- Raw OS error strings or private file paths MUST NOT be leaked into user-facing hints.

## 6. `DriverRpc v1` Wire Protocol (NDJSON over stdio)

One UTF-8 JSON object per newline (`\n`), unknown fields forbidden, diagnostics on `stderr` only. Request IDs are positive integers (`>= 1`); `id = 0`, `null` results, duplicate in-flight IDs, or malformed frames without a positive ID are `PROTOCOL_ERROR`.

| Method | Request `params` | Success `result` |
|---|---|---|
| `hello` | `{}` | `{ driverId, contractVersion: "1.0", rpcVersion: "1.0" }` |
| `probe` | `{ candidates: DiscoveredDevice[] }` | `{ devices: DeviceBinding[] }` |
| `get_overview` | `{ deviceId, locale }` | `DeviceSnapshot` |
| `read_metrics` | `{ deviceId, locale }` | `{ metrics: Metric[] }` |
| `read_section` | `{ deviceId, sectionId, locale }` | `SectionSnapshot` |
| `set_control` | `{ deviceId, locale, confirmed, controlId, value }` | `Snapshot` (`DeviceSnapshot \| SectionSnapshot`) |
| `invoke_action` | `{ deviceId, locale, confirmed, actionId, args }` | `Snapshot` (`DeviceSnapshot \| SectionSnapshot`) |
| `get_asset` | `{ assetId }` | `{ mimeType: "image/png", data: "<base64>" }` |
| `close_session` | `{ deviceId }` | `{ closed: true }` |
| `shutdown` | `{}` | `{ bye: true }` |

Unsolicited events carry no `id`:
- `{ rpcVersion: "1.0", event: "overview_changed", deviceId }`
- `{ rpcVersion: "1.0", event: "section_changed", deviceId, sectionId }`
- `{ rpcVersion: "1.0", event: "disconnected", deviceId }`
- `{ rpcVersion: "1.0", event: "route_changed", deviceId, endpointId: string | null }`

## 7. Locale Negotiation

- Input locales follow POSIX / BCP-47 (`ru_RU.UTF-8`, `ru-RU`, `en_US`).
- Normalization strips `.encoding` and `@modifier`, converts `_` to `-`, lowercases language, uppercases region.
- Empty locale falls back to session locale; `C`, `POSIX`, and unknown locales fall back to `"en"`.
- Lookup chain: `lang-REGION` → `lang` → `"en"`. Every driver ships a complete `"en"` baseline; all additional locales are checked key-for-key against `"en"` without silent fallback.

## 8. `Manager1` Proxy Configuration

`Proxy` is a read-only D-Bus string property. It returns the effective firmware and cloud proxy with URL userinfo redacted, or an empty string when no proxy is effective.

`SetProxy(proxy_url: s)` takes a proxy URL or an empty string to clear the saved setting. Supported schemes are `http://`, `https://`, `socks5://`, and `socks5h://`, matched case-insensitively. A URL must have a host and be free of internal whitespace and ASCII control characters. Invalid values return `io.github.open_audioctl.Error.INVALID_ARGS`. The daemon persists the setting in `$XDG_CONFIG_HOME/open-audioctl/daemon.toml` with mode `0600`, updates the effective proxy for child drivers, and emits `PropertiesChanged` for `Proxy`. Driver restarts wait until active jobs finish. Diagnostics redact URL userinfo.

`open-audioctld --proxy <URL>` supplies an explicit startup proxy. Within the environment, `OPEN_AUDIOCTL_PROXY` has priority over `HTTPS_PROXY`, `https_proxy`, `ALL_PROXY`, and `all_proxy`, in that order. The daemon uses `OPEN_AUDIOCTL_PROXY` to convey the effective setting to child drivers.
