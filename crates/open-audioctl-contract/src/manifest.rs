//! Driver discovery manifest (`manifest.toml`) schema types, validation, and rule matching.

use serde::{Deserialize, Serialize};

use crate::driver::{DiscoveredDevice, DiscoveredTransport};
use crate::{SCHEMA_VERSION_V1, SYSTEM_DRIVER_ID};

/// Discovery rule matching connected hardware before spawning a driver process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "transport", rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum MatchRule {
    /// Match a Bluetooth Classic or BLE device by UUIDs, name prefixes, modalias prefixes, or company IDs.
    ///
    /// Values within each non-empty field are combined with OR; non-empty fields are combined with AND.
    Bluetooth {
        /// Case-insensitive service UUIDs.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        uuids: Vec<String>,
        /// Case-insensitive advertised name or alias prefixes.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        name_prefixes: Vec<String>,
        /// Case-insensitive `BlueZ` modalias prefixes (e.g. `"bluetooth:v054Cp"`).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        modalias_prefixes: Vec<String>,
        /// Bluetooth SIG manufacturer company IDs.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        company_ids: Vec<u16>,
    },
    /// Match a USB HID device (`/dev/hidraw*`).
    UsbHid {
        /// Hex vendor ID (`"0x1532"`).
        vid: String,
        /// Hex product IDs (`["0x0a61"]`).
        pids: Vec<String>,
        /// Optional USB interface number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interface_number: Option<u8>,
        /// Optional HID usage page.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage_page: Option<u16>,
    },
    /// Match a raw USB / UAC2 control device.
    UsbControl {
        /// Hex vendor ID (`"0x1234"`).
        vid: String,
        /// Hex product IDs.
        pids: Vec<String>,
        /// Optional USB interface number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interface_number: Option<u8>,
    },
}

impl MatchRule {
    /// Return `true` if `candidate` matches this rule.
    #[must_use]
    pub fn matches(&self, candidate: &DiscoveredDevice) -> bool {
        match (self, &candidate.transport) {
            (
                Self::Bluetooth {
                    uuids,
                    name_prefixes,
                    modalias_prefixes,
                    company_ids,
                },
                DiscoveredTransport::Bluetooth {
                    name,
                    alias,
                    modalias,
                    uuids: dev_uuids,
                    company_ids: dev_cids,
                    ..
                },
            ) => matches_bluetooth(
                uuids,
                name_prefixes,
                modalias_prefixes,
                company_ids,
                name,
                alias.as_deref(),
                modalias.as_deref(),
                dev_uuids,
                dev_cids,
            ),
            (
                Self::UsbHid {
                    vid,
                    pids,
                    interface_number,
                    usage_page,
                },
                DiscoveredTransport::UsbHid {
                    vid: actual_vendor,
                    pid: actual_product,
                    interface_number: actual_iface,
                    usage_pages,
                    ..
                },
            ) => {
                matches_usb_ids(
                    vid,
                    pids,
                    *interface_number,
                    *actual_vendor,
                    *actual_product,
                    *actual_iface,
                ) && usage_page.is_none_or(|req| usage_pages.contains(&req))
            }
            (
                Self::UsbControl {
                    vid,
                    pids,
                    interface_number,
                },
                DiscoveredTransport::UsbControl {
                    vid: actual_vendor,
                    pid: actual_product,
                    interface_number: actual_iface,
                    ..
                },
            ) => matches_usb_ids(
                vid,
                pids,
                *interface_number,
                *actual_vendor,
                *actual_product,
                *actual_iface,
            ),
            _ => false,
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "borrows split Bluetooth rule and candidate fields directly without allocation"
)]
fn matches_bluetooth(
    uuids: &[String],
    name_prefixes: &[String],
    modalias_prefixes: &[String],
    company_ids: &[u16],
    name: &str,
    alias: Option<&str>,
    modalias: Option<&str>,
    dev_uuids: &[String],
    dev_cids: &[u16],
) -> bool {
    if uuids.is_empty()
        && name_prefixes.is_empty()
        && modalias_prefixes.is_empty()
        && company_ids.is_empty()
    {
        return false;
    }
    if !uuids.is_empty()
        && !uuids
            .iter()
            .any(|u| dev_uuids.iter().any(|du| du.eq_ignore_ascii_case(u)))
    {
        return false;
    }
    if !name_prefixes.is_empty() {
        let name_low = name.to_ascii_lowercase();
        let alias_low = alias.map(str::to_ascii_lowercase);
        let matched = name_prefixes.iter().any(|p| {
            let pl = p.to_ascii_lowercase();
            name_low.starts_with(&pl) || alias_low.as_deref().is_some_and(|a| a.starts_with(&pl))
        });
        if !matched {
            return false;
        }
    }
    if !modalias_prefixes.is_empty() {
        let Some(m) = modalias else {
            return false;
        };
        let m_low = m.to_ascii_lowercase();
        if !modalias_prefixes
            .iter()
            .any(|p| m_low.starts_with(&p.to_ascii_lowercase()))
        {
            return false;
        }
    }
    company_ids.is_empty() || company_ids.iter().any(|c| dev_cids.contains(c))
}

fn matches_usb_ids(
    vid: &str,
    pids: &[String],
    interface_number: Option<u8>,
    actual_vendor: u16,
    actual_product: u16,
    actual_iface: Option<u8>,
) -> bool {
    parse_hex_u16(vid) == Some(actual_vendor)
        && pids
            .iter()
            .any(|p| parse_hex_u16(p) == Some(actual_product))
        && interface_number.is_none_or(|req| actual_iface == Some(req))
}

/// Declarative driver manifest installed in `/usr/share/open-audioctl/drivers/<vendor>.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DriverManifest {
    /// Manifest schema version (must be `1`).
    pub schema_version: u32,
    /// Canonical lowercase vendor/driver slug (`"sony"`, `"technics"`, `"razer"`, `"soundcore"`).
    pub driver_id: String,
    /// Target `open-audioctl` contract version (`"1.0"`).
    pub contract_version: String,
    /// Executable path of the out-of-process driver binary.
    pub exec: String,
    /// Optional command-line arguments passed when spawning `exec`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Optional human-readable driver name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Whether this driver requires a system `udev` rule for unprivileged USB access.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_udev: Option<bool>,
    /// Hardware match rules evaluated by `open-audioctld` before spawning `exec` (combined with OR).
    #[serde(rename = "match")]
    pub match_rules: Vec<MatchRule>,
}

impl DriverManifest {
    /// Return `true` if any `[[match]]` rule matches `candidate`.
    #[must_use]
    pub fn matches(&self, candidate: &DiscoveredDevice) -> bool {
        self.match_rules.iter().any(|rule| rule.matches(candidate))
    }

    /// Validate manifest invariants against `manifest.schema.json`.
    ///
    /// # Errors
    ///
    /// Returns a list of human-readable validation violations if any invariant fails.
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        if self.schema_version != 1 {
            errors.push(format!(
                "unsupported manifest schema_version {}, expected 1",
                self.schema_version
            ));
        }
        if !is_valid_driver_id(&self.driver_id) {
            errors.push(format!("invalid driver_id: {:?}", self.driver_id));
        } else if self.driver_id == SYSTEM_DRIVER_ID {
            errors.push(format!(
                "driver_id {SYSTEM_DRIVER_ID:?} is reserved for the built-in system audio provider"
            ));
        }
        if self.contract_version != SCHEMA_VERSION_V1 {
            errors.push(format!(
                "unsupported contract_version {:?}, expected {SCHEMA_VERSION_V1:?}",
                self.contract_version
            ));
        }
        if self.exec.trim().is_empty() {
            errors.push("exec must be non-empty".to_owned());
        }
        if let Some(name) = &self.display_name
            && name.trim().is_empty()
        {
            errors.push("display_name must not be blank".to_owned());
        }
        if self.match_rules.is_empty() {
            errors.push("match must contain at least one rule".to_owned());
        }
        for (idx, rule) in self.match_rules.iter().enumerate() {
            match rule {
                MatchRule::Bluetooth {
                    uuids,
                    name_prefixes,
                    modalias_prefixes,
                    company_ids,
                } => {
                    if uuids.is_empty()
                        && name_prefixes.is_empty()
                        && modalias_prefixes.is_empty()
                        && company_ids.is_empty()
                    {
                        errors.push(format!(
                            "match[{idx}] bluetooth rule must specify uuids, name_prefixes, modalias_prefixes, or company_ids"
                        ));
                    }
                    for u in uuids {
                        if u.trim().len() < 4 {
                            errors.push(format!("match[{idx}] invalid bluetooth uuid: {u:?}"));
                        }
                    }
                    for p in name_prefixes {
                        if p.trim().is_empty() {
                            errors.push(format!("match[{idx}] blank name_prefix"));
                        }
                    }
                    for m in modalias_prefixes {
                        if m.trim().is_empty() {
                            errors.push(format!("match[{idx}] blank modalias_prefix"));
                        }
                    }
                }
                MatchRule::UsbHid { vid, pids, .. } | MatchRule::UsbControl { vid, pids, .. } => {
                    if parse_hex_u16(vid).is_none() {
                        errors.push(format!("match[{idx}] invalid hex vid: {vid:?}"));
                    }
                    if pids.is_empty() {
                        errors.push(format!("match[{idx}] pids must be non-empty"));
                    }
                    for pid in pids {
                        if parse_hex_u16(pid).is_none() {
                            errors.push(format!("match[{idx}] invalid hex pid: {pid:?}"));
                        }
                    }
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// Validate a driver identifier slug (`^[a-z][a-z0-9_-]{1,31}$`).
#[must_use]
pub fn is_valid_driver_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    (2..=32).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Parse a `0xXXXX` 16-bit hex literal.
#[must_use]
pub fn parse_hex_u16(raw: &str) -> Option<u16> {
    let hex = raw.strip_prefix("0x")?;
    if hex.len() != 4 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(hex, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_literal_requires_four_hex_digits() {
        assert_eq!(parse_hex_u16("0x+123"), None);
        assert_eq!(parse_hex_u16("0xAb12"), Some(0xAB12));
    }

    #[test]
    fn rejects_reserved_system_driver_id_and_empty_bt_rule() {
        let m = DriverManifest {
            schema_version: 1,
            driver_id: "system".to_owned(),
            contract_version: "1.0".to_owned(),
            exec: "/usr/lib/open-audioctl/drivers/x".to_owned(),
            args: Vec::new(),
            display_name: None,
            requires_udev: None,
            match_rules: vec![MatchRule::Bluetooth {
                uuids: Vec::new(),
                name_prefixes: Vec::new(),
                modalias_prefixes: Vec::new(),
                company_ids: Vec::new(),
            }],
        };
        let errs = m.validate().expect_err("must reject");
        assert!(errs.iter().any(|e| e.contains("reserved")));
        assert!(errs.iter().any(|e| e.contains("bluetooth rule")));
    }

    #[test]
    fn bluetooth_rule_ands_across_fields_and_ors_within_field() {
        let rule = MatchRule::Bluetooth {
            uuids: vec!["956c7b26-d49a-4ba8-b03f-b17d393cb6e2".to_owned()],
            name_prefixes: vec!["WH-1000XM6".to_owned(), "LE_WH-1000XM6".to_owned()],
            modalias_prefixes: vec!["bluetooth:v054Cp".to_owned()],
            company_ids: Vec::new(),
        };
        let good = DiscoveredDevice {
            endpoint_id: "bt:AA:BB:CC:DD:EE:FF".to_owned(),
            transport: DiscoveredTransport::Bluetooth {
                address: "AA:BB:CC:DD:EE:FF".to_owned(),
                name: "WH-1000XM6".to_owned(),
                alias: None,
                modalias: Some("bluetooth:v054Cp0F12d0100".to_owned()),
                uuids: vec!["956C7B26-D49A-4BA8-B03F-B17D393CB6E2".to_owned()],
                company_ids: Vec::new(),
                connected: true,
                paired: true,
                blocked: false,
                battery_percent: Some(80),
            },
        };
        assert!(rule.matches(&good));

        let renamed = DiscoveredDevice {
            endpoint_id: "bt:11:22:33:44:55:66".to_owned(),
            transport: DiscoveredTransport::Bluetooth {
                address: "11:22:33:44:55:66".to_owned(),
                name: "WH-1000XM6".to_owned(),
                alias: None,
                modalias: Some("bluetooth:v004Cp0001d0100".to_owned()),
                uuids: vec!["956c7b26-d49a-4ba8-b03f-b17d393cb6e2".to_owned()],
                company_ids: Vec::new(),
                connected: true,
                paired: true,
                blocked: false,
                battery_percent: None,
            },
        };
        assert!(!rule.matches(&renamed));
    }
}
