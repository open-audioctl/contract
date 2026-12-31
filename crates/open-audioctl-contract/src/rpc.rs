//! Framed `DriverRpc v1` envelopes exchanged between `open-audioctld` and driver processes.

use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::RPC_VERSION_V1;
use crate::control::{ActionInput, ControlValue};
use crate::device::{DeviceSnapshot, Metric, SectionSnapshot, Snapshot};
use crate::driver::{
    Confirmation, ContractError, ContractErrorCode, DeviceBinding, DiscoveredDevice,
};

/// Supported `DriverRpc v1` request methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RpcMethod {
    /// Initial capability and contract version handshake.
    Hello,
    /// Probe a batch of matched discovery candidates and bind them into logical devices.
    Probe,
    /// Read localized [`DeviceSnapshot`].
    GetOverview,
    /// Read lightweight localized [`Metric`] list.
    ReadMetrics,
    /// Read localized [`SectionSnapshot`].
    ReadSection,
    /// Apply a typed control write (requires `confirmed: true` when confirm-gated).
    SetControl,
    /// Invoke a declarative action or notice action.
    InvokeAction,
    /// Fetch binary model artwork bytes by `assetId`.
    GetAsset,
    /// Close an idle transport session for a device.
    CloseSession,
    /// Graceful process termination.
    Shutdown,
}

/// Empty parameter object (`{}`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EmptyParams {}

/// Parameters for `probe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProbeParams {
    /// Discovery candidates pre-filtered by this driver's manifest rules.
    pub candidates: Vec<DiscoveredDevice>,
}

/// Parameters for `get_overview` and `read_metrics`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceLocaleParams {
    /// Target logical device identifier.
    pub device_id: String,
    /// Requested POSIX/BCP-47 locale tag.
    pub locale: String,
}

/// Parameters for `read_section`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadSectionParams {
    /// Target logical device identifier.
    pub device_id: String,
    /// Target section identifier.
    pub section_id: String,
    /// Requested POSIX/BCP-47 locale tag.
    pub locale: String,
}

/// Parameters for `set_control`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetControlParams {
    /// Target logical device identifier.
    pub device_id: String,
    /// Requested POSIX/BCP-47 locale tag.
    pub locale: String,
    /// Explicit confirmation flag.
    pub confirmed: Confirmation,
    /// Target control identifier.
    pub control_id: String,
    /// Strictly typed value to write.
    pub value: ControlValue,
}

/// Parameters for `invoke_action`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InvokeActionParams {
    /// Target logical device identifier.
    pub device_id: String,
    /// Requested POSIX/BCP-47 locale tag.
    pub locale: String,
    /// Explicit confirmation flag.
    pub confirmed: Confirmation,
    /// Target action identifier.
    pub action_id: String,
    /// Action input arguments (`{}` for plain buttons).
    pub args: ActionInput,
}

/// Parameters for `get_asset`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetAssetParams {
    /// Declared asset identifier.
    pub asset_id: String,
}

/// Parameters for `close_session`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CloseSessionParams {
    /// Target logical device identifier.
    pub device_id: String,
}

/// Strictly typed `DriverRpc v1` request payload discriminated by method.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RpcCall {
    /// `hello({})`
    Hello(EmptyParams),
    /// `probe({candidates})`
    Probe(ProbeParams),
    /// `get_overview({deviceId, locale})`
    GetOverview(DeviceLocaleParams),
    /// `read_metrics({deviceId, locale})`
    ReadMetrics(DeviceLocaleParams),
    /// `read_section({deviceId, sectionId, locale})`
    ReadSection(ReadSectionParams),
    /// `set_control({deviceId, locale, confirmed, controlId, value})`
    SetControl(SetControlParams),
    /// `invoke_action({deviceId, locale, confirmed, actionId, args})`
    InvokeAction(InvokeActionParams),
    /// `get_asset({assetId})`
    GetAsset(GetAssetParams),
    /// `close_session({deviceId})`
    CloseSession(CloseSessionParams),
    /// `shutdown({})`
    Shutdown(EmptyParams),
}

impl RpcCall {
    /// Corresponding [`RpcMethod`] discriminant.
    #[must_use]
    pub const fn method(&self) -> RpcMethod {
        match self {
            Self::Hello(_) => RpcMethod::Hello,
            Self::Probe(_) => RpcMethod::Probe,
            Self::GetOverview(_) => RpcMethod::GetOverview,
            Self::ReadMetrics(_) => RpcMethod::ReadMetrics,
            Self::ReadSection(_) => RpcMethod::ReadSection,
            Self::SetControl(_) => RpcMethod::SetControl,
            Self::InvokeAction(_) => RpcMethod::InvokeAction,
            Self::GetAsset(_) => RpcMethod::GetAsset,
            Self::CloseSession(_) => RpcMethod::CloseSession,
            Self::Shutdown(_) => RpcMethod::Shutdown,
        }
    }

    /// Parse `params` strictly according to `method`.
    ///
    /// # Errors
    ///
    /// Returns [`ContractErrorCode::InvalidArgs`] when parameters do not match the method schema.
    pub fn from_method_and_params(method: RpcMethod, params: Value) -> Result<Self, ContractError> {
        let parse_err = |err: serde_json::Error| {
            ContractError::invalid_args(format!("invalid params for {method:?}: {err}"))
        };
        match method {
            RpcMethod::Hello => serde_json::from_value(params)
                .map(Self::Hello)
                .map_err(parse_err),
            RpcMethod::Probe => serde_json::from_value(params)
                .map(Self::Probe)
                .map_err(parse_err),
            RpcMethod::GetOverview => serde_json::from_value(params)
                .map(Self::GetOverview)
                .map_err(parse_err),
            RpcMethod::ReadMetrics => serde_json::from_value(params)
                .map(Self::ReadMetrics)
                .map_err(parse_err),
            RpcMethod::ReadSection => serde_json::from_value(params)
                .map(Self::ReadSection)
                .map_err(parse_err),
            RpcMethod::SetControl => serde_json::from_value(params)
                .map(Self::SetControl)
                .map_err(parse_err),
            RpcMethod::InvokeAction => serde_json::from_value(params)
                .map(Self::InvokeAction)
                .map_err(parse_err),
            RpcMethod::GetAsset => serde_json::from_value(params)
                .map(Self::GetAsset)
                .map_err(parse_err),
            RpcMethod::CloseSession => serde_json::from_value(params)
                .map(Self::CloseSession)
                .map_err(parse_err),
            RpcMethod::Shutdown => serde_json::from_value(params)
                .map(Self::Shutdown)
                .map_err(parse_err),
        }
    }

    /// Serialize parameters to a JSON value.
    ///
    /// # Errors
    ///
    /// Returns [`serde_json::Error`] if serialization fails.
    pub fn params_to_value(&self) -> Result<Value, serde_json::Error> {
        match self {
            Self::Hello(p) | Self::Shutdown(p) => serde_json::to_value(p),
            Self::Probe(p) => serde_json::to_value(p),
            Self::GetOverview(p) | Self::ReadMetrics(p) => serde_json::to_value(p),
            Self::ReadSection(p) => serde_json::to_value(p),
            Self::SetControl(p) => serde_json::to_value(p),
            Self::InvokeAction(p) => serde_json::to_value(p),
            Self::GetAsset(p) => serde_json::to_value(p),
            Self::CloseSession(p) => serde_json::to_value(p),
        }
    }
}

/// Outer wire request envelope before method-specific parameter validation.
///
/// Parsing the outer envelope first lets the runtime distinguish malformed frames without a
/// positive `id` (fatal `PROTOCOL_ERROR`) from recognized requests with invalid `params`
/// (recoverable `INVALID_ARGS` reply).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RpcRequest {
    /// Protocol version (`"1.0"`).
    pub rpc_version: String,
    /// Monotonic request correlation ID (`>= 1`).
    pub id: NonZeroU64,
    /// Target RPC method.
    pub method: RpcMethod,
    /// Method parameters JSON object.
    pub params: Value,
}

impl RpcRequest {
    /// Construct a `v1.0` RPC request from a typed [`RpcCall`].
    ///
    /// # Errors
    ///
    /// Returns [`serde_json::Error`] if parameter serialization fails.
    pub fn from_call(id: NonZeroU64, call: &RpcCall) -> Result<Self, serde_json::Error> {
        Ok(Self {
            rpc_version: RPC_VERSION_V1.to_owned(),
            id,
            method: call.method(),
            params: call.params_to_value()?,
        })
    }

    /// Construct a `v1.0` RPC request from raw method and parameter value.
    #[must_use]
    pub fn v1(id: NonZeroU64, method: RpcMethod, params: Value) -> Self {
        Self {
            rpc_version: RPC_VERSION_V1.to_owned(),
            id,
            method,
            params,
        }
    }

    /// Validate `rpc_version` and decode `params` into a strictly typed [`RpcCall`].
    ///
    /// # Errors
    ///
    /// Returns [`ContractErrorCode::ProtocolError`] for unsupported `rpcVersion` or
    /// [`ContractErrorCode::InvalidArgs`] for invalid method parameters.
    pub fn parse_call(&self) -> Result<RpcCall, ContractError> {
        if self.rpc_version != RPC_VERSION_V1 {
            return Err(ContractError::new(
                ContractErrorCode::ProtocolError,
                format!("unsupported rpcVersion {:?}", self.rpc_version),
            ));
        }
        RpcCall::from_method_and_params(self.method, self.params.clone())
    }
}

/// Result payload of `hello`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HelloResult {
    /// Driver identifier matching the installed manifest.
    pub driver_id: String,
    /// Supported contract schema version (`"1.0"`).
    pub contract_version: String,
    /// Supported `DriverRpc` version (`"1.0"`).
    pub rpc_version: String,
}

/// Result payload of `probe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProbeResult {
    /// Bound logical devices.
    pub devices: Vec<DeviceBinding>,
}

/// Result payload of `read_metrics`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadMetricsResult {
    /// Lightweight localized device metrics.
    pub metrics: Vec<Metric>,
}

/// Result payload of `get_asset`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetAssetResult {
    /// MIME type (`"image/png"`).
    pub mime_type: String,
    /// Standard base64-encoded asset payload.
    pub data: String,
}

/// Result payload of `close_session`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CloseSessionResult {
    /// Always `true`.
    pub closed: bool,
}

/// Result payload of `shutdown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShutdownResult {
    /// Always `true`.
    pub bye: bool,
}

/// Strictly typed result decoded against the pending request's [`RpcMethod`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RpcResult {
    /// `hello` result.
    Hello(HelloResult),
    /// `probe` result.
    Probe(ProbeResult),
    /// `get_overview` result.
    Overview(Box<DeviceSnapshot>),
    /// `read_metrics` result.
    Metrics(ReadMetricsResult),
    /// `read_section` result.
    Section(SectionSnapshot),
    /// `set_control` / `invoke_action` result.
    Snapshot(Snapshot),
    /// `get_asset` result.
    Asset(GetAssetResult),
    /// `close_session` result.
    CloseSession(CloseSessionResult),
    /// `shutdown` result.
    Shutdown(ShutdownResult),
}

/// Structured error returned by a driver process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RpcError {
    /// Standardized contract error code.
    pub code: ContractErrorCode,
    /// Human-readable error message.
    pub message: String,
}

/// Response returned from a driver process to `open-audioctld`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RpcResponse {
    /// Protocol version (`"1.0"`).
    pub rpc_version: String,
    /// Correlated request ID (`>= 1`).
    pub id: NonZeroU64,
    /// Success result payload (mutually exclusive with `error`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Failure payload (mutually exclusive with `result`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl RpcResponse {
    /// Build a successful `v1.0` RPC response.
    #[must_use]
    pub fn ok(id: NonZeroU64, result: Value) -> Self {
        Self {
            rpc_version: RPC_VERSION_V1.to_owned(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Build a failed `v1.0` RPC response.
    #[must_use]
    pub fn err(id: NonZeroU64, code: ContractErrorCode, message: impl Into<String>) -> Self {
        Self {
            rpc_version: RPC_VERSION_V1.to_owned(),
            id,
            result: None,
            error: Some(RpcError {
                code,
                message: message.into(),
            }),
        }
    }

    /// Validate response envelope invariants and decode the payload specifically for `method`.
    ///
    /// # Errors
    ///
    /// Returns [`ContractError`] if the envelope is malformed, carries an RPC error, or the
    /// result JSON does not match the expected type for `method`.
    pub fn into_result_for(self, method: RpcMethod) -> Result<RpcResult, ContractError> {
        if self.rpc_version != RPC_VERSION_V1 {
            return Err(ContractError::new(
                ContractErrorCode::ProtocolError,
                format!("unsupported response rpcVersion {:?}", self.rpc_version),
            ));
        }
        match (self.result, self.error) {
            (Some(val), None) => {
                if val.is_null() {
                    return Err(ContractError::new(
                        ContractErrorCode::ProtocolError,
                        "null result is forbidden in DriverRpc v1",
                    ));
                }
                let bad = |err: serde_json::Error| {
                    ContractError::new(
                        ContractErrorCode::ProtocolError,
                        format!("response result mismatch for {method:?}: {err}"),
                    )
                };
                match method {
                    RpcMethod::Hello => serde_json::from_value(val)
                        .map(RpcResult::Hello)
                        .map_err(bad),
                    RpcMethod::Probe => serde_json::from_value(val)
                        .map(RpcResult::Probe)
                        .map_err(bad),
                    RpcMethod::GetOverview => serde_json::from_value(val)
                        .map(|s| RpcResult::Overview(Box::new(s)))
                        .map_err(bad),
                    RpcMethod::ReadMetrics => serde_json::from_value(val)
                        .map(RpcResult::Metrics)
                        .map_err(bad),
                    RpcMethod::ReadSection => serde_json::from_value(val)
                        .map(RpcResult::Section)
                        .map_err(bad),
                    RpcMethod::SetControl | RpcMethod::InvokeAction => serde_json::from_value(val)
                        .map(RpcResult::Snapshot)
                        .map_err(bad),
                    RpcMethod::GetAsset => serde_json::from_value(val)
                        .map(RpcResult::Asset)
                        .map_err(bad),
                    RpcMethod::CloseSession => {
                        let r: CloseSessionResult = serde_json::from_value(val).map_err(bad)?;
                        if !r.closed {
                            return Err(ContractError::new(
                                ContractErrorCode::ProtocolError,
                                "close_session result must have closed=true",
                            ));
                        }
                        Ok(RpcResult::CloseSession(r))
                    }
                    RpcMethod::Shutdown => {
                        let r: ShutdownResult = serde_json::from_value(val).map_err(bad)?;
                        if !r.bye {
                            return Err(ContractError::new(
                                ContractErrorCode::ProtocolError,
                                "shutdown result must have bye=true",
                            ));
                        }
                        Ok(RpcResult::Shutdown(r))
                    }
                }
            }
            (None, Some(err)) => Err(ContractError::new(err.code, err.message)),
            _ => Err(ContractError::new(
                ContractErrorCode::ProtocolError,
                "response must contain strictly one of result or error",
            )),
        }
    }
}

/// Unsolicited event pushed by a driver process (never carries an `id`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "event",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[non_exhaustive]
pub enum RpcEvent {
    /// Overview snapshot invalidated.
    OverviewChanged {
        /// Protocol version (`"1.0"`).
        rpc_version: String,
        /// Affected device ID.
        device_id: String,
    },
    /// Section snapshot invalidated.
    SectionChanged {
        /// Protocol version (`"1.0"`).
        rpc_version: String,
        /// Affected device ID.
        device_id: String,
        /// Affected section ID.
        section_id: String,
    },
    /// Device disconnected.
    Disconnected {
        /// Protocol version (`"1.0"`).
        rpc_version: String,
        /// Affected device ID.
        device_id: String,
    },
    /// Preferred audio endpoint changed within this device's confirmed endpoint bindings.
    RouteChanged {
        /// Protocol version (`"1.0"`).
        rpc_version: String,
        /// Affected device ID.
        device_id: String,
        /// Confirmed endpoint ID to route to, or `None` (`null`) when link is lost.
        endpoint_id: Option<String>,
    },
}

impl RpcEvent {
    /// Construct a `v1.0` `overview_changed` event.
    #[must_use]
    pub fn overview_changed(device_id: impl Into<String>) -> Self {
        Self::OverviewChanged {
            rpc_version: RPC_VERSION_V1.to_owned(),
            device_id: device_id.into(),
        }
    }

    /// Construct a `v1.0` `section_changed` event.
    #[must_use]
    pub fn section_changed(device_id: impl Into<String>, section_id: impl Into<String>) -> Self {
        Self::SectionChanged {
            rpc_version: RPC_VERSION_V1.to_owned(),
            device_id: device_id.into(),
            section_id: section_id.into(),
        }
    }

    /// Construct a `v1.0` `disconnected` event.
    #[must_use]
    pub fn disconnected(device_id: impl Into<String>) -> Self {
        Self::Disconnected {
            rpc_version: RPC_VERSION_V1.to_owned(),
            device_id: device_id.into(),
        }
    }

    /// Construct a `v1.0` `route_changed` event.
    #[must_use]
    pub fn route_changed(device_id: impl Into<String>, endpoint_id: Option<String>) -> Self {
        Self::RouteChanged {
            rpc_version: RPC_VERSION_V1.to_owned(),
            device_id: device_id.into(),
            endpoint_id,
        }
    }

    /// Return the wire protocol version of this event.
    #[must_use]
    pub fn rpc_version(&self) -> &str {
        match self {
            Self::OverviewChanged { rpc_version, .. }
            | Self::SectionChanged { rpc_version, .. }
            | Self::Disconnected { rpc_version, .. }
            | Self::RouteChanged { rpc_version, .. } => rpc_version,
        }
    }

    /// Return the target device ID of this event.
    #[must_use]
    pub fn device_id(&self) -> &str {
        match self {
            Self::OverviewChanged { device_id, .. }
            | Self::SectionChanged { device_id, .. }
            | Self::Disconnected { device_id, .. }
            | Self::RouteChanged { device_id, .. } => device_id,
        }
    }
}
