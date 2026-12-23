use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashSet, net::Ipv4Addr};

pub const CASES: [&str; 5] = ["CONNECT", "GI", "READ", "COMMAND", "ALL"];
pub const PATH: &str = "station";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SinglePoint {
    pub ca: u16,
    pub ioa: u32,
    pub value: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MeasuredPoint {
    pub ca: u16,
    pub ioa: u32,
    pub value: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CommandPoint {
    pub ca: u16,
    pub ioa: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Points {
    pub single: SinglePoint,
    pub measured: MeasuredPoint,
    pub command: CommandPoint,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Iec104Config {
    pub bind_ip: String,
    pub port: u16,
    pub max_connections: u16,
    pub points: Points,
}

impl Default for Iec104Config {
    fn default() -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: 2404,
            max_connections: 16,
            points: Points {
                single: SinglePoint {
                    ca: 1,
                    ioa: 1,
                    value: false,
                },
                measured: MeasuredPoint {
                    ca: 1,
                    ioa: 100,
                    value: 12.5,
                },
                command: CommandPoint { ca: 2, ioa: 1 },
            },
        }
    }
}

impl Iec104Config {
    pub fn patch(&self, value: Value) -> Result<Self> {
        serde_json::from_value::<Iec104ConfigPatch>(value)
            .map_err(|error| Failure::invalid_input(format!("config.patch: {error}")))?
            .apply(self.clone())
    }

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
        if ip.is_multicast() || ip.is_broadcast() || self.port == 0 {
            return Err(Failure::invalid_input(
                "config.bind_ip/config.port: expected unicast/wildcard IPv4 and port 1..65535",
            ));
        }
        if !(1..=64).contains(&self.max_connections) {
            return Err(Failure::invalid_input(
                "config.max_connections: expected 1..64",
            ));
        }
        let p = &self.points;
        let addresses = [
            (p.single.ca, p.single.ioa),
            (p.measured.ca, p.measured.ioa),
            (p.command.ca, p.command.ioa),
        ];
        for (ca, ioa) in addresses {
            if !(1..=65534).contains(&ca) || !(1..=16777215).contains(&ioa) {
                return Err(Failure::invalid_input(
                    "config.points: expected CA 1..65534 and IOA 1..16777215",
                ));
            }
        }
        if addresses.iter().collect::<HashSet<_>>().len() != 3 {
            return Err(Failure::invalid_input(
                "config.points: each (ca, ioa) address must be unique",
            ));
        }
        if !p.measured.value.is_finite() || p.measured.value.abs() > f32::MAX as f64 {
            return Err(Failure::invalid_input(
                "config.points.measured.value: expected finite float32 range",
            ));
        }
        Ok(())
    }
}

fn present<'de, D, T>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Iec104ConfigPatch {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub bind_ip: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub port: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_connections: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub points: Option<Points>,
}

impl Iec104ConfigPatch {
    pub fn apply(self, mut config: Iec104Config) -> Result<Iec104Config> {
        if self.bind_ip.is_none()
            && self.port.is_none()
            && self.max_connections.is_none()
            && self.points.is_none()
        {
            return Err(Failure::invalid_input(
                "config.patch: provide at least one configuration field",
            ));
        }
        if let Some(ip) = self.bind_ip {
            config.bind_ip = ip;
        }
        if let Some(port) = self.port {
            config.port = port;
        }
        if let Some(max_connections) = self.max_connections {
            config.max_connections = max_connections;
        }
        if let Some(points) = self.points {
            config.points = points;
        }
        config.validate()?;
        Ok(config)
    }
}

pub fn schema() -> Value {
    let mut single = json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "ca": {"type": "integer", "minimum": 1, "maximum": 65534},
            "ioa": {"type": "integer", "minimum": 1, "maximum": 16777215},
            "value": {"type": "boolean"}
        },
        "required": ["ca", "ioa", "value"]
    });
    let mut measured = single.clone();
    measured["properties"]["value"] = json!({
        "type": "number",
        "minimum": -(f32::MAX as f64),
        "maximum": f32::MAX as f64
    });
    single["description"] = json!("M_SP_NA_1, initial simulated boolean");
    measured["description"] =
        json!("M_ME_NC_1, initial simulated value rounded to IEEE754 float32");
    let command = json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "ca": {"type": "integer", "minimum": 1, "maximum": 65534},
            "ioa": {"type": "integer", "minimum": 1, "maximum": 16777215}
        },
        "required": ["ca", "ioa"],
        "description": "C_SC_NA_1 DIRECT; updates the configured single point in memory"
    });
    json!({
        "type": "object",
        "additionalProperties": false,
        "implementation": "c104 2.2.1 + incremental TCP framing fix",
        "default": Iec104Config::default(),
        "supported_features": ["STARTDT", "STOPDT", "TESTFR", "GI", "READ", "C_SC_NA_1 DIRECT"],
        "properties": {
            "bind_ip": {"type": "string", "format": "ipv4", "default": "0.0.0.0"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 2404},
            "max_connections": {"type": "integer", "minimum": 1, "maximum": 64, "default": 16},
            "points": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "single": single,
                    "measured": measured,
                    "command": command
                },
                "required": ["single", "measured", "command"]
            }
        },
        "required": ["bind_ip", "port", "max_connections", "points"],
        "notes": [
            "Each (CA, IOA) pair must be unique; allowed stations come from the three points",
            "Values are startup settings, not live telemetry",
            "Direct commands update only the simulated single point; no physical action",
            "COMMAND tests change and restore the current single point value; no invented command ACT_TERM",
            "Plain TCP only; no TLS, authentication or reset service"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn float32_json_extremes_roundtrip_through_full_and_partial_configuration() {
        for value in [f32::MAX as f64, -(f32::MAX as f64), 0.1, 1e-50] {
            let mut config = Iec104Config::default();
            config.points.measured.value = value;
            let raw = serde_json::to_string(&config).unwrap();
            let decoded: Iec104Config = serde_json::from_str(&raw).unwrap();
            assert_eq!(
                decoded.points.measured.value, value,
                "JSON must preserve the binary64 startup setting"
            );
            decoded.validate().unwrap();
            let patch: Value = serde_json::from_str(&format!(
                "{{\"points\":{}}}",
                serde_json::to_string(&config.points).unwrap()
            ))
            .unwrap();
            let base: ProtocolConfig = Iec104Config::default().into();
            let result = base.patch(patch).unwrap();
            assert_eq!(result, ProtocolConfig::Iec104(config));
        }
        let mut config = Iec104Config::default();
        config.points.measured.value = f64::from_bits((f32::MAX as f64).to_bits() + 1);
        let decoded: Iec104Config =
            serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert!(
            decoded.validate().is_err(),
            "one binary64 ULP above float32 MAX is outside the configuration range"
        );
    }

    #[test]
    fn addresses_float32_and_strict_point_shapes() {
        let mut c = Iec104Config::default();
        assert!(c.validate().is_ok());
        c.points.single.ca = 65534;
        c.points.single.ioa = 16777215;
        assert!(c.validate().is_ok());
        c.points.single.ca = 65535;
        assert!(c.validate().is_err());
        c = Iec104Config::default();
        c.points.command.ca = 1;
        assert!(c.validate().is_err());
        c = Iec104Config::default();
        c.points.measured.value = f32::MAX as f64;
        assert!(c.validate().is_ok());
        c.points.measured.value = (f32::MAX as f64) * 2.0;
        assert!(c.validate().is_err());
        for bind_ip in ["224.0.0.1", "255.255.255.255", "::1", "not-an-ip"] {
            assert!(
                Iec104Config {
                    bind_ip: bind_ip.into(),
                    ..Iec104Config::default()
                }
                .validate()
                .is_err()
            );
        }
        for max_connections in [0, 65] {
            assert!(
                Iec104Config {
                    max_connections,
                    ..Iec104Config::default()
                }
                .validate()
                .is_err()
            );
        }
        let original = serde_json::to_value(Iec104Config::default()).unwrap();
        for (role, key, value) in [
            ("single", "value", json!(1)),
            ("command", "value", json!(false)),
            ("measured", "ioa", Value::Null),
        ] {
            let mut v = original.clone();
            v["points"][role][key] = value;
            assert!(serde_json::from_value::<Iec104Config>(v).is_err());
        }
    }

    #[test]
    fn patches_are_atomic_and_roundtrip_through_protocol_config() {
        let base = ProtocolConfig::from(Iec104Config::default());
        let encoded = serde_json::to_value(&base).unwrap();
        let decoded = ProtocolConfig::deserialize_for("iec104_server", encoded).unwrap();
        assert_eq!(decoded.role_id(), "iec104_server");

        let patched = base
            .patch(json!({"bind_ip": "127.0.0.1", "port": 2405, "max_connections": 1}))
            .unwrap();
        let ProtocolConfig::Iec104(config) = patched else {
            panic!("IEC 104 variant lost");
        };
        assert_eq!(config.bind_ip, "127.0.0.1");
        assert_eq!(config.port, 2405);
        assert_eq!(config.max_connections, 1);

        for invalid in [
            json!({}),
            json!({"port": null}),
            json!({"points": null}),
            json!({"unknown_field": 1}),
            json!({"max_connections": 0}),
            json!({"max_connections": 65}),
            json!({"bind_ip": "224.0.0.1"}),
        ] {
            assert!(base.patch(invalid.clone()).is_err(), "{invalid}");
        }
    }
}
