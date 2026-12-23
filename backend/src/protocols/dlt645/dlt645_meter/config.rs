use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const CASES: [&str; 7] = [
    "READ_ADDRESS",
    "READ_DATA",
    "STREAM",
    "ERROR_RESPONSE",
    "WRITE_PERIOD",
    "SECURITY_FIXTURE",
    "ALL",
];
pub const PATH: &str = "meter";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum WireProfile {
    #[serde(rename = "dlt645-2007-tcp")]
    Dlt645Tcp,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "mode", rename_all = "lowercase", deny_unknown_fields)]
pub enum Security {
    Reject {},
    Fixture {
        request_di: String,
        response_di: String,
        operator: String,
        request_hex: String,
        response_hex: String,
    },
}

impl Security {
    pub fn is_fixture(&self) -> bool {
        matches!(self, Self::Fixture { .. })
    }

    fn validate(&self) -> Result<()> {
        if let Self::Fixture {
            request_di,
            response_di,
            operator,
            request_hex,
            response_hex,
        } = self
        {
            for (name, value, size) in [
                ("request_di", request_di, 8),
                ("response_di", response_di, 8),
                ("operator", operator, 8),
                ("request_hex", request_hex, 16),
                ("response_hex", response_hex, 24),
            ] {
                if value.len() != size || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(Failure::invalid_input(format!(
                        "config.security.{name}: expected exactly {size} hexadecimal characters"
                    )));
                }
            }
            if !["07000001", "07000002", "07000003"].contains(&request_di.as_str())
                || !response_di.eq_ignore_ascii_case("070000FF")
            {
                return Err(Failure::invalid_input(
                    "config.security: request DI must be 07000001/02/03 and response DI 070000FF",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Dlt645Config {
    pub wire_profile: WireProfile,
    pub bind_ip: String,
    pub port: u16,
    pub meter_address: String,
    pub energy_hundredths: u32,
    pub period_minutes: u8,
    pub programming_key_enabled: bool,
    pub max_connections: u16,
    pub security: Security,
}

impl Default for Dlt645Config {
    fn default() -> Self {
        Self {
            wire_profile: WireProfile::Dlt645Tcp,
            bind_ip: "0.0.0.0".into(),
            port: 20645,
            meter_address: "000000000001".into(),
            energy_hundredths: 12345678,
            period_minutes: 30,
            programming_key_enabled: false,
            max_connections: 16,
            security: Security::Reject {},
        }
    }
}

impl Dlt645Config {
    pub fn patch(&self, value: Value) -> Result<Self> {
        serde_json::from_value::<Dlt645ConfigPatch>(value)
            .map_err(|error| Failure::invalid_input(format!("config.patch: {error}")))?
            .apply(self.clone())
    }

    pub fn validate(&self) -> Result<()> {
        let ip: std::net::Ipv4Addr = self
            .bind_ip
            .parse()
            .map_err(|_| Failure::invalid_input("config.bind_ip: expected an IPv4 address"))?;
        if ip.is_multicast() || ip.is_broadcast() {
            return Err(Failure::invalid_input(
                "config.bind_ip: expected a unicast or wildcard address",
            ));
        }
        if self.port == 0 {
            return Err(Failure::invalid_input(
                "config.port: must be between 1 and 65535",
            ));
        }
        if self.meter_address.len() != 12
            || !self.meter_address.bytes().all(|b| b.is_ascii_digit())
            || self.meter_address == "999999999999"
        {
            return Err(Failure::invalid_input(
                "config.meter_address: expected 12 ASCII decimal digits, excluding broadcast 999999999999",
            ));
        }
        if self.energy_hundredths > 99999999 {
            return Err(Failure::invalid_input(
                "config.energy_hundredths: must be between 0 and 99999999",
            ));
        }
        if !(1..=99).contains(&self.period_minutes) {
            return Err(Failure::invalid_input(
                "config.period_minutes: must be between 1 and 99",
            ));
        }
        if !(1..=128).contains(&self.max_connections) {
            return Err(Failure::invalid_input(
                "config.max_connections: must be between 1 and 128 concurrent connections",
            ));
        }
        self.security.validate()
    }

    pub fn cases(&self) -> Vec<&'static str> {
        CASES
            .into_iter()
            .filter(|method| {
                (*method != "WRITE_PERIOD" || self.programming_key_enabled)
                    && (*method != "SECURITY_FIXTURE" || self.security.is_fixture())
            })
            .collect()
    }

    pub fn probe_ip(&self) -> &str {
        if self.bind_ip == "0.0.0.0" {
            "127.0.0.1"
        } else {
            &self.bind_ip
        }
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
pub struct Dlt645ConfigPatch {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub wire_profile: Option<WireProfile>,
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
    pub meter_address: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub energy_hundredths: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub period_minutes: Option<u8>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub programming_key_enabled: Option<bool>,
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
    pub security: Option<Security>,
}

impl Dlt645ConfigPatch {
    pub fn apply(self, mut config: Dlt645Config) -> Result<Dlt645Config> {
        if self.wire_profile.is_none()
            && self.bind_ip.is_none()
            && self.port.is_none()
            && self.meter_address.is_none()
            && self.energy_hundredths.is_none()
            && self.period_minutes.is_none()
            && self.programming_key_enabled.is_none()
            && self.max_connections.is_none()
            && self.security.is_none()
        {
            return Err(Failure::invalid_input(
                "config.patch: provide at least one configuration field",
            ));
        }
        if let Some(wire_profile) = self.wire_profile {
            config.wire_profile = wire_profile;
        }
        if let Some(bind_ip) = self.bind_ip {
            config.bind_ip = bind_ip;
        }
        if let Some(port) = self.port {
            config.port = port;
        }
        if let Some(meter_address) = self.meter_address {
            config.meter_address = meter_address;
        }
        if let Some(energy_hundredths) = self.energy_hundredths {
            config.energy_hundredths = energy_hundredths;
        }
        if let Some(period_minutes) = self.period_minutes {
            config.period_minutes = period_minutes;
        }
        if let Some(programming_key_enabled) = self.programming_key_enabled {
            config.programming_key_enabled = programming_key_enabled;
        }
        if let Some(max_connections) = self.max_connections {
            config.max_connections = max_connections;
        }
        if let Some(security) = self.security {
            config.security = security;
        }
        config.validate()?;
        Ok(config)
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "default": Dlt645Config::default(),
        "required": [
            "wire_profile",
            "bind_ip",
            "port",
            "meter_address",
            "energy_hundredths",
            "period_minutes",
            "programming_key_enabled",
            "max_connections",
            "security"
        ],
        "properties": {
            "wire_profile": {"type": "string", "enum": ["dlt645-2007-tcp"]},
            "bind_ip": {"type": "string", "format": "ipv4"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535},
            "meter_address": {
                "type": "string",
                "pattern": "^[0-9]{12}$",
                "not": {"const": "999999999999"}
            },
            "energy_hundredths": {"type": "integer", "minimum": 0, "maximum": 99999999},
            "period_minutes": {"type": "integer", "minimum": 1, "maximum": 99},
            "programming_key_enabled": {"type": "boolean"},
            "max_connections": {"type": "integer", "minimum": 1, "maximum": 128},
            "security": {
                "oneOf": [
                    {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["mode"],
                        "properties": {"mode": {"const": "reject"}}
                    },
                    {
                        "type": "object",
                        "additionalProperties": false,
                        "required": [
                            "mode",
                            "request_di",
                            "response_di",
                            "operator",
                            "request_hex",
                            "response_hex"
                        ],
                        "properties": {
                            "mode": {"const": "fixture"},
                            "request_di": {"enum": ["07000001", "07000002", "07000003"]},
                            "response_di": {"type": "string", "pattern": "^070000[fF][fF]$"},
                            "operator": {"type": "string", "pattern": "^[0-9a-fA-F]{8}$"},
                            "request_hex": {"type": "string", "pattern": "^[0-9a-fA-F]{16}$"},
                            "response_hex": {"type": "string", "pattern": "^[0-9a-fA-F]{24}$"}
                        }
                    }
                ]
            }
        },
        "notes": [
            "Finite software DL/T645-2007 meter over TCP; no physical RS485/ESAM/1997 claim",
            "Configuration contains startup values; legitimate wire writes change runtime values across connections",
            "ALL is readonly core; optional period write restores observed current value; security fixture never verifies cryptography",
            "Programming key is a simulated per-function condition, not a global readonly switch; fixed public software test credentials are zero"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn strict_configuration_and_case_gates_preserve_software_profile() {
        let config = ProtocolConfig::from(Dlt645Config::default());
        let encoded = serde_json::to_value(&config).unwrap();
        assert_eq!(
            ProtocolConfig::deserialize_for("dlt645_meter", encoded)
                .unwrap()
                .role_id(),
            "dlt645_meter"
        );
        for patch in [
            json!({}),
            json!({"meter_address": "999999999999"}),
            json!({"meter_address": "123"}),
            json!({"energy_hundredths": 100000000}),
            json!({"period_minutes": 0}),
            json!({"period_minutes": 100}),
            json!({"max_connections": 129}),
            json!({"programming_key_enabled": 1}),
            json!({"security": {"mode": "reject", "extra": 1}}),
            json!({"security": null}),
            json!({"wire_profile": "1997"}),
            json!({"unknown": 1}),
        ] {
            assert!(config.patch(patch.clone()).is_err(), "{patch}");
        }
        let defaults = Dlt645Config::default();
        assert_eq!(
            defaults.cases(),
            vec![
                "READ_ADDRESS",
                "READ_DATA",
                "STREAM",
                "ERROR_RESPONSE",
                "ALL"
            ]
        );
        let write = config
            .patch(json!({"programming_key_enabled": true}))
            .unwrap();
        let ProtocolConfig::Dlt645(write) = write else {
            panic!("expected Dlt645 config");
        };
        assert!(write.cases().contains(&"WRITE_PERIOD"));
        assert!(!write.cases().contains(&"SECURITY_FIXTURE"));
        let mut full = serde_json::to_value(defaults).unwrap();
        for key in ["wire_profile", "meter_address", "security"] {
            let value = full.as_object_mut().unwrap().remove(key).unwrap();
            assert!(serde_json::from_value::<Dlt645Config>(full.clone()).is_err());
            full[key] = value;
        }
    }

    #[test]
    fn fixture_has_exact_fields_and_limited_di_without_crypto_defaults() {
        let config = ProtocolConfig::from(Dlt645Config::default());
        let security = json!({
            "mode": "fixture",
            "request_di": "07000002",
            "response_di": "070000ff",
            "operator": "00000000",
            "request_hex": "0011223344556677",
            "response_hex": "00112233445566778899aabb"
        });
        let updated = config.patch(json!({"security": security})).unwrap();
        let ProtocolConfig::Dlt645(fixture) = updated else {
            panic!("expected Dlt645 config");
        };
        assert!(fixture.cases().contains(&"SECURITY_FIXTURE"));
        assert!(!fixture.cases().contains(&"WRITE_PERIOD"));
        for (key, value) in [
            ("request_di", json!("07000004")),
            ("response_di", json!("070000FE")),
            ("operator", json!("0")),
            ("request_hex", json!("GG11223344556677")),
            ("extra", json!(true)),
        ] {
            let mut bad = security.clone();
            bad[key] = value;
            assert!(config.patch(json!({"security": bad})).is_err());
        }
        let mut missing = security.clone();
        missing.as_object_mut().unwrap().remove("operator");
        assert!(config.patch(json!({"security": missing})).is_err());
    }
}
