use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::Ipv4Addr;

pub const CASES: [&str; 5] = ["RESET_STATUS", "CLASS2", "GI", "STREAM", "ALL"];
pub const PATHS: [&str; 3] = ["dual", "single", "double"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum WireProfile {
    #[serde(rename = "iec101-unbalanced-dual")]
    Dual,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Serial {
    pub baud_rate: u32,
    pub data_bits: u8,
    pub parity: String,
    pub stop_bits: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub ioa: u32,
    pub value: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub port: u16,
    pub link_address: u16,
    pub originator_address: u8,
    pub common_address: u16,
    pub single_char_ack: bool,
    pub point: Point,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Iec101Config {
    pub wire_profile: WireProfile,
    pub bind_ip: String,
    pub serial: Serial,
    pub single: Channel,
    pub double: Channel,
}

impl Default for Iec101Config {
    fn default() -> Self {
        Self {
            wire_profile: WireProfile::Dual,
            bind_ip: "0.0.0.0".into(),
            serial: Serial {
                baud_rate: 9600,
                data_bits: 8,
                parity: "N".into(),
                stop_bits: 1,
            },
            single: Channel {
                port: 24741,
                link_address: 1,
                originator_address: 0,
                common_address: 1,
                single_char_ack: false,
                point: Point {
                    ioa: 1,
                    value: true,
                },
            },
            double: Channel {
                port: 24742,
                link_address: 4660,
                originator_address: 7,
                common_address: 513,
                single_char_ack: false,
                point: Point {
                    ioa: 1,
                    value: true,
                },
            },
        }
    }
}

impl Iec101Config {
    pub fn probe_ip(&self) -> &str {
        if self.bind_ip == "0.0.0.0" {
            "127.0.0.1"
        } else {
            &self.bind_ip
        }
    }

    pub fn validate(&self) -> Result<()> {
        let ip: Ipv4Addr = self
            .bind_ip
            .parse()
            .map_err(|_| Failure::invalid_input("config.bind_ip: expected IPv4 address"))?;
        if ip.is_multicast() || ip.is_broadcast() {
            return Err(Failure::invalid_input(
                "config.bind_ip: expected unicast/wildcard IPv4 address",
            ));
        }
        if self.serial
            != (Serial {
                baud_rate: 9600,
                data_bits: 8,
                parity: "N".into(),
                stop_bits: 1,
            })
        {
            return Err(Failure::invalid_input(
                "config.serial: this software PTY profile requires 9600/8/N/1",
            ));
        }
        for (name, c, max, ioa_max) in [
            ("single", &self.single, 254, 255),
            ("double", &self.double, 65534, 16777215),
        ] {
            if c.port == 0 {
                return Err(Failure::invalid_input(format!(
                    "config.{name}.port: must be 1..65535"
                )));
            }
            if !(1..=max).contains(&c.link_address) || !(1..=max).contains(&c.common_address) {
                return Err(Failure::invalid_input(format!(
                    "config.{name}.link_address/common_address: must be 1..{max} for this finite profile"
                )));
            }
            if !(1..=ioa_max).contains(&c.point.ioa) {
                return Err(Failure::invalid_input(format!(
                    "config.{name}.point.ioa: must be 1..{ioa_max}"
                )));
            }
        }
        if self.single.originator_address != 0 {
            return Err(Failure::invalid_input(
                "config.single.originator_address: must be 0; OA is not encoded with one-byte COT",
            ));
        }
        if self.single.port == self.double.port {
            return Err(Failure::invalid_input(
                "config.double.port: must differ from single.port",
            ));
        }
        Ok(())
    }

    pub fn patch(&self, patch: Value) -> Result<Self> {
        fn merge(target: &mut Value, patch: Value, fields: &[&str], path: &str) -> Result<()> {
            let p = patch
                .as_object()
                .ok_or_else(|| Failure::invalid_input(format!("config.{path}: expected object")))?;
            if p.is_empty() {
                return Err(Failure::invalid_input(format!(
                    "config.{path}: empty partial object"
                )));
            }
            for (k, v) in p {
                if !fields.contains(&k.as_str()) || v.is_null() {
                    return Err(Failure::invalid_input(format!(
                        "config.{path}: unknown or null field {k}"
                    )));
                }
                let nested: Option<&[&str]> = match k.as_str() {
                    "single" | "double" => Some(&[
                        "port",
                        "link_address",
                        "originator_address",
                        "common_address",
                        "single_char_ack",
                        "point",
                    ]),
                    "point" => Some(&["ioa", "value"]),
                    "serial" => Some(&["baud_rate", "data_bits", "parity", "stop_bits"]),
                    _ => None,
                };
                if let Some(keys) = nested {
                    merge(&mut target[k], v.clone(), keys, &format!("{path}.{k}"))?;
                } else {
                    target[k] = v.clone();
                }
            }
            Ok(())
        }
        let mut value = serde_json::to_value(self)?;
        merge(
            &mut value,
            patch,
            &["wire_profile", "bind_ip", "serial", "single", "double"],
            "patch",
        )?;
        let config: Self = serde_json::from_value(value)
            .map_err(|error| Failure::invalid_input(format!("config.patch: {error}")))?;
        config.validate()?;
        Ok(config)
    }
}

pub fn schema() -> Value {
    let point = |max: u32| {
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["ioa", "value"],
            "properties": {
                "ioa": {"type": "integer", "minimum": 1, "maximum": max},
                "value": {"type": "boolean"}
            }
        })
    };
    let channel = |max: u16, ioa: u32, oa: u8| {
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": [
                "port",
                "link_address",
                "originator_address",
                "common_address",
                "single_char_ack",
                "point"
            ],
            "properties": {
                "port": {"type": "integer", "minimum": 1, "maximum": 65535},
                "link_address": {"type": "integer", "minimum": 1, "maximum": max},
                "common_address": {"type": "integer", "minimum": 1, "maximum": max},
                "originator_address": {"type": "integer", "minimum": 0, "maximum": oa},
                "single_char_ack": {"type": "boolean"},
                "point": point(ioa)
            }
        })
    };
    json!({
        "type": "object",
        "additionalProperties": false,
        "implementation": "lib60870-C 2.4.1 native unbalanced dual-channel slave via PTY/TCP",
        "default": Iec101Config::default(),
        "required": ["wire_profile", "bind_ip", "serial", "single", "double"],
        "properties": {
            "wire_profile": {"const": "iec101-unbalanced-dual"},
            "bind_ip": {"type": "string", "format": "ipv4", "default": "0.0.0.0"},
            "serial": {
                "type": "object",
                "additionalProperties": false,
                "required": ["baud_rate", "data_bits", "parity", "stop_bits"],
                "properties": {
                    "baud_rate": {"const": 9600},
                    "data_bits": {"const": 8},
                    "parity": {"const": "N"},
                    "stop_bits": {"const": 1}
                }
            },
            "single": channel(254, 255, 0),
            "double": channel(65534, 16777215, 255)
        },
        "channel_widths": {
            "single": {"link": 1, "cot": 1, "ca": 1, "ioa": 1, "originator_encoded": false},
            "double": {"link": 2, "cot": 2, "ca": 2, "ioa": 3, "originator_encoded": true}
        },
        "notes": [
            "Both channels are mandatory and simultaneously available; ports must differ",
            "Actual lib60870-C IEC 101 unbalanced slave via software PTY/TCP; no physical serial timing claim",
            "Single OA is not encoded on wire; fixed serial values are software termios configuration"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn dual_config_patch_is_atomic_and_preserves_other_channel_fields() {
        let c = Iec101Config::default();
        assert!(c.validate().is_ok());

        let p = c
            .patch(json!({"single": {"port": 18641, "point": {"value": false}}}))
            .unwrap();
        assert_eq!(p.double, c.double);
        assert_eq!(p.single.link_address, c.single.link_address);
        assert!(!p.single.point.value);
        assert_eq!(p.single.point.ioa, 1);

        for invalid in [
            json!({}),
            json!({"single": {}}),
            json!({"single": {"enabled": false}}),
            json!({"single": {"point": {"ioa": 256}}}),
            json!({"single": {"point": {"value": null}}}),
            json!({"double": {"port": 24741}}),
            json!({"single": {"originator_address": 1}}),
            json!({"serial": {"baud_rate": 4800}}),
            json!({"double": {"link_address": 65535}}),
            json!({"bind_ip": "224.0.0.1"}),
            json!({"bind_ip": "255.255.255.255"}),
            json!({"bind_ip": "::1"}),
        ] {
            assert!(c.patch(invalid.clone()).is_err(), "{invalid}");
        }

        assert!(
            c.patch(json!({
                "double": {
                    "common_address": 65534,
                    "originator_address": 255,
                    "point": {"ioa": 16777215, "value": false}
                }
            }))
            .is_ok()
        );
    }

    #[test]
    fn protocol_config_roundtrips_for_iec101_slave() {
        let base = ProtocolConfig::from(Iec101Config::default());
        let encoded = serde_json::to_value(&base).unwrap();
        let decoded = ProtocolConfig::deserialize_for("iec101_slave", encoded).unwrap();
        assert_eq!(decoded.role_id(), "iec101_slave");
        assert_eq!(decoded, base);
    }
}
