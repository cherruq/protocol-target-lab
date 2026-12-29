//! IEEE 802.1AB LLDP Agent configuration backed by upstream lldpd 1.0.23.
use crate::{framework::Failure, shared::l2::normalized_mac};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const OBSERVER_PORT: u16 = 18090;
pub const PATH: &str = "lldp";
pub const RUNTIME_LABEL: &str = "io.protocol-target-lab.lldp-runtime-id";
pub const NETWORK_KIND: &str = "lldp-data";
pub const LLDPD_VERSION: &str = "1.0.23";
pub const CASES: [&str; 4] = [
    "RX_ADVERTISEMENT",
    "TX_NEIGHBOR_DISCOVERY",
    "MALFORMED_RESILIENCE",
    "ALL",
];
pub const IMAGE_SCHEMAS: [&str; 3] = ["response", "client", "observer"];
pub const EXECUTION_BUDGET_SECS: u64 = 60;
pub const CLEANUP_BUDGET_SECS: u64 = 10;

const FORBIDDEN_TEXT_CHARS: &[u8] = b"\"'\\;$|&<>(){}`?";

pub fn image_schemas_match(labels: &Value) -> bool {
    IMAGE_SCHEMAS
        .iter()
        .all(|s| labels[format!("io.protocol-target-lab.lldp-{s}-schema")] == "1")
        && labels["io.protocol-target-lab.lldpd-version"] == LLDPD_VERSION
}

fn deserialize_mac<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<String, D::Error> {
    normalized_mac(&String::deserialize(d)?).map_err(serde::de::Error::custom)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LldpConfig {
    pub system_name: String,
    pub system_description: String,
    pub port_description: String,
    pub tx_interval: u16,
    pub tx_hold: u8,
    pub receive_only: bool,
    #[serde(deserialize_with = "deserialize_mac")]
    pub agent_mac: String,
    #[serde(deserialize_with = "deserialize_mac")]
    pub test_peer_mac: String,
}

impl Default for LldpConfig {
    fn default() -> Self {
        Self {
            system_name: "plab-lldp-agent".into(),
            system_description: "Protocol Target Lab LLDP Agent".into(),
            port_description: "lab-data-0".into(),
            tx_interval: 5,
            tx_hold: 4,
            receive_only: false,
            agent_mac: "02:42:ac:11:88:cc".into(),
            test_peer_mac: "02:42:ac:11:88:cd".into(),
        }
    }
}

pub fn validate_system_name(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(Failure::invalid_input(
            "config.system_name: 1..64 ASCII letters, digits, '.', '_', or '-' required",
        ));
    }
    Ok(())
}

pub fn validate_safe_text(value: &str, field: &str, max_len: usize) -> Result<()> {
    if value.is_empty() || value.trim() != value || value.len() > max_len {
        return Err(Failure::invalid_input(format!(
            "{field}: 1..{max_len} printable ASCII characters without leading/trailing whitespace required"
        )));
    }
    if value
        .bytes()
        .any(|b| !(0x20..=0x7E).contains(&b) || FORBIDDEN_TEXT_CHARS.contains(&b))
    {
        return Err(Failure::invalid_input(format!(
            "{field}: contains disallowed control, quote, or shell character"
        )));
    }
    Ok(())
}

impl LldpConfig {
    pub fn validate(&self) -> Result<()> {
        validate_system_name(&self.system_name)?;
        validate_safe_text(&self.system_description, "config.system_description", 128)?;
        validate_safe_text(&self.port_description, "config.port_description", 64)?;
        if !(1..=300).contains(&self.tx_interval) {
            return Err(Failure::invalid_input(
                "config.tx_interval: integer 1..300 seconds required",
            ));
        }
        if !(2..=10).contains(&self.tx_hold) {
            return Err(Failure::invalid_input(
                "config.tx_hold: integer 2..10 multiplier required",
            ));
        }
        let agent = normalized_mac(&self.agent_mac)?;
        let peer = normalized_mac(&self.test_peer_mac)?;
        if self.agent_mac != agent || self.test_peer_mac != peer {
            return Err(Failure::invalid_input(
                "config.mac: canonical lowercase unicast MAC required",
            ));
        }
        if agent == peer {
            return Err(Failure::invalid_input(
                "config.mac: agent_mac and test_peer_mac must differ",
            ));
        }
        Ok(())
    }

    pub fn patch(&self, patch: Value) -> Result<Self> {
        let p = patch
            .as_object()
            .ok_or_else(|| Failure::invalid_input("config.patch: object required"))?;
        if p.is_empty() {
            return Err(Failure::invalid_input("config.patch: empty object"));
        }
        let mut v = serde_json::to_value(self)?;
        let obj = v
            .as_object_mut()
            .context("serializable LLDP config object")?;
        for (k, x) in p {
            if !obj.contains_key(k) || x.is_null() {
                return Err(Failure::invalid_input(format!(
                    "config.patch: unknown or null field {k}"
                )));
            }
            obj.insert(k.clone(), x.clone());
        }
        let c: Self = serde_json::from_value(v)
            .map_err(|e| Failure::invalid_input(format!("config.patch: {e}")))?;
        c.validate()?;
        Ok(c)
    }

    pub fn expected_ttl(&self) -> u16 {
        self.tx_interval.saturating_mul(u16::from(self.tx_hold))
    }

    pub fn observer_hash(&self) -> Result<String> {
        let value = serde_json::to_value(self)?;
        let bytes = serde_json::to_vec(&value)?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }
}

pub fn config_args(c: &LldpConfig) -> Result<Vec<String>> {
    c.validate()?;
    Ok(vec!["--config-json".into(), serde_json::to_string(c)?])
}

pub fn schema() -> Value {
    let mac = json!({"type": "string", "pattern": "^[0-9a-fA-F]{2}(:[0-9a-fA-F]{2}){5}$"});
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": [
            "system_name",
            "system_description",
            "port_description",
            "tx_interval",
            "tx_hold",
            "receive_only",
            "agent_mac",
            "test_peer_mac"
        ],
        "default": LldpConfig::default(),
        "properties": {
            "system_name": {
                "type": "string",
                "minLength": 1,
                "maxLength": 64,
                "pattern": "^[A-Za-z0-9._-]{1,64}$"
            },
            "system_description": {
                "type": "string",
                "minLength": 1,
                "maxLength": 128
            },
            "port_description": {
                "type": "string",
                "minLength": 1,
                "maxLength": 64
            },
            "tx_interval": {
                "type": "integer",
                "minimum": 1,
                "maximum": 300
            },
            "tx_hold": {
                "type": "integer",
                "minimum": 2,
                "maximum": 10
            },
            "receive_only": {
                "type": "boolean"
            },
            "agent_mac": mac,
            "test_peer_mac": mac
        },
        "notes": [
            "Backed by upstream lldpd 1.0.23 (IEEE 802.1AB LLDP, EtherType 0x88CC, Nearest Bridge 01:80:c2:00:00:0e)",
            "Runs on an isolated dual-bridge owned-data-l2 network with group_fwd_mask=0x4000; never touches physical LAN",
            "TTL advertised on the wire equals tx_interval * tx_hold; receive_only=true switches lldpd to rx-only mode"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_strict_validation() {
        let c = LldpConfig::default();
        c.validate().unwrap();
        assert_eq!(c.expected_ttl(), 20);
        assert_eq!(
            c.observer_hash().unwrap(),
            "8efb71e1a526cc5f3e38c33be411f5c50123a089551de1749ee415db7c4367e8"
        );

        let updated = c
            .patch(json!({
                "system_name": "edge-sw-01",
                "system_description": "-v leading dash with spaces",
                "port_description": "--port-dash 0",
                "tx_interval": 10,
                "tx_hold": 5,
                "receive_only": true,
                "agent_mac": "02:42:AC:11:88:AA"
            }))
            .unwrap();
        assert_eq!(updated.agent_mac, "02:42:ac:11:88:aa");
        assert_eq!(updated.system_description, "-v leading dash with spaces");
        assert_eq!(updated.port_description, "--port-dash 0");
        assert_eq!(updated.expected_ttl(), 50);

        for bad in [
            json!({}),
            json!({"unknown": 1}),
            json!({"system_name": null}),
            json!({"system_name": "bad name"}),
            json!({"system_description": "bad\"quote"}),
            json!({"system_description": " leading"}),
            json!({"system_description": "?"}),
            json!({"system_description": "help?token"}),
            json!({"port_description": "semi;colon"}),
            json!({"port_description": "?"}),
            json!({"tx_interval": 0}),
            json!({"tx_interval": 301}),
            json!({"tx_hold": 1}),
            json!({"tx_hold": 11}),
            json!({"agent_mac": "01:80:c2:00:00:0e"}),
            json!({"agent_mac": "00:00:00:00:00:00"}),
            json!({"test_peer_mac": c.agent_mac}),
        ] {
            assert!(c.patch(bad.clone()).is_err(), "should reject {bad}");
        }
    }

    #[test]
    fn image_labels_require_all_schemas_and_lldpd_version() {
        let mut labels = serde_json::Map::new();
        for kind in IMAGE_SCHEMAS {
            labels.insert(
                format!("io.protocol-target-lab.lldp-{kind}-schema"),
                json!("1"),
            );
        }
        labels.insert(
            "io.protocol-target-lab.lldpd-version".into(),
            json!(LLDPD_VERSION),
        );
        let value = Value::Object(labels);
        assert!(image_schemas_match(&value));

        for kind in IMAGE_SCHEMAS {
            let mut missing = value.clone();
            missing
                .as_object_mut()
                .unwrap()
                .remove(&format!("io.protocol-target-lab.lldp-{kind}-schema"));
            assert!(!image_schemas_match(&missing), "missing {kind}");
        }

        let mut wrong_ver = value.clone();
        wrong_ver["io.protocol-target-lab.lldpd-version"] = json!("0.9.0");
        assert!(!image_schemas_match(&wrong_ver));
    }
}
