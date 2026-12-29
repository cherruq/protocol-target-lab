use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::Ipv4Addr;

pub const PATH: &str = "dicom";
pub const CASES: [&str; 5] = ["C_ECHO", "C_STORE", "C_FIND", "AE_REJECT", "ALL"];
pub const MAX_AE_TITLE_LEN: usize = 16;
pub const MIN_ASSOCIATIONS: u16 = 1;
pub const MAX_ASSOCIATIONS: u16 = 64;
pub const MIN_PDU_SIZE: u32 = 4096;
pub const MAX_PDU_SIZE: u32 = 131072;
pub const MIN_DATASET_BYTES: u32 = 4096;
pub const MAX_DATASET_BYTES: u32 = 4_194_304;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResponseMode {
    Normal,
    StoreOutOfResources,
    EchoError,
}

impl ResponseMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::StoreOutOfResources => "store_out_of_resources",
            Self::EchoError => "echo_error",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub role: &'static str,
    pub ip: Ipv4Addr,
    pub port: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DicomConfig {
    pub bind_ip: String,
    pub port: u16,
    pub ae_title: String,
    pub require_called_ae: bool,
    pub tls_enabled: bool,
    pub maximum_associations: u16,
    pub maximum_pdu_size: u32,
    pub max_dataset_bytes: u32,
    pub response_mode: ResponseMode,
}

impl Default for DicomConfig {
    fn default() -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: 104,
            ae_title: "PLAB_SCP".into(),
            require_called_ae: false,
            tls_enabled: false,
            maximum_associations: 16,
            maximum_pdu_size: 16384,
            max_dataset_bytes: 262144,
            response_mode: ResponseMode::Normal,
        }
    }
}

pub fn valid_ae_title(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_AE_TITLE_LEN
        && value.trim() == value
        && value
            .bytes()
            .all(|b| (0x20..=0x7E).contains(&b) && b != b'\\')
}

impl DicomConfig {
    pub fn patch(&self, value: Value) -> Result<Self> {
        serde_json::from_value::<DicomConfigPatch>(value)
            .map_err(|error| Failure::invalid_input(format!("config.patch: {error}")))?
            .apply(self.clone())
    }

    pub fn validate(&self) -> Result<()> {
        let ip: Ipv4Addr = self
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
        if !valid_ae_title(&self.ae_title) {
            return Err(Failure::invalid_input(
                "config.ae_title: must be 1..16 printable ASCII chars without leading/trailing spaces or backslash",
            ));
        }
        if !(MIN_ASSOCIATIONS..=MAX_ASSOCIATIONS).contains(&self.maximum_associations) {
            return Err(Failure::invalid_input(
                "config.maximum_associations: must be between 1 and 64",
            ));
        }
        if !(MIN_PDU_SIZE..=MAX_PDU_SIZE).contains(&self.maximum_pdu_size) {
            return Err(Failure::invalid_input(
                "config.maximum_pdu_size: must be between 4096 and 131072 bytes",
            ));
        }
        if !(MIN_DATASET_BYTES..=MAX_DATASET_BYTES).contains(&self.max_dataset_bytes) {
            return Err(Failure::invalid_input(
                "config.max_dataset_bytes: must be between 4096 and 4194304 bytes",
            ));
        }
        Ok(())
    }

    pub fn needs_privileged_port(&self) -> bool {
        self.port < 1024
    }

    pub fn endpoint(&self) -> Result<Endpoint> {
        let ip: Ipv4Addr = self
            .bind_ip
            .parse()
            .map_err(|_| Failure::invalid_input("config.bind_ip: expected an IPv4 address"))?;
        Ok(Endpoint {
            role: "port",
            ip,
            port: self.port,
        })
    }

    pub fn cases(&self) -> Vec<&'static str> {
        CASES
            .into_iter()
            .filter(|case| *case != "AE_REJECT" || self.require_called_ae)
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
pub struct DicomConfigPatch {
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
    pub ae_title: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub require_called_ae: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub tls_enabled: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub maximum_associations: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub maximum_pdu_size: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_dataset_bytes: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub response_mode: Option<ResponseMode>,
}

impl DicomConfigPatch {
    pub fn apply(self, mut config: DicomConfig) -> Result<DicomConfig> {
        if self.bind_ip.is_none()
            && self.port.is_none()
            && self.ae_title.is_none()
            && self.require_called_ae.is_none()
            && self.tls_enabled.is_none()
            && self.maximum_associations.is_none()
            && self.maximum_pdu_size.is_none()
            && self.max_dataset_bytes.is_none()
            && self.response_mode.is_none()
        {
            return Err(Failure::invalid_input(
                "config.patch: provide at least one configuration field",
            ));
        }
        if let Some(bind_ip) = self.bind_ip {
            config.bind_ip = bind_ip;
        }
        if let Some(port) = self.port {
            config.port = port;
        }
        if let Some(ae_title) = self.ae_title {
            config.ae_title = ae_title;
        }
        if let Some(require_called_ae) = self.require_called_ae {
            config.require_called_ae = require_called_ae;
        }
        if let Some(tls_enabled) = self.tls_enabled {
            config.tls_enabled = tls_enabled;
        }
        if let Some(maximum_associations) = self.maximum_associations {
            config.maximum_associations = maximum_associations;
        }
        if let Some(maximum_pdu_size) = self.maximum_pdu_size {
            config.maximum_pdu_size = maximum_pdu_size;
        }
        if let Some(max_dataset_bytes) = self.max_dataset_bytes {
            config.max_dataset_bytes = max_dataset_bytes;
        }
        if let Some(response_mode) = self.response_mode {
            config.response_mode = response_mode;
        }
        config.validate()?;
        Ok(config)
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "default": DicomConfig::default(),
        "required": [
            "bind_ip",
            "port",
            "ae_title",
            "require_called_ae",
            "tls_enabled",
            "maximum_associations",
            "maximum_pdu_size",
            "max_dataset_bytes",
            "response_mode"
        ],
        "properties": {
            "bind_ip": {"type": "string", "format": "ipv4"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535},
            "ae_title": {
                "type": "string",
                "minLength": 1,
                "maxLength": MAX_AE_TITLE_LEN,
                "pattern": "^(?:[!-\\[\\]-~]|[!-\\[\\]-~][ -\\[\\]-~]{0,14}[!-\\[\\]-~])$"
            },
            "require_called_ae": {"type": "boolean"},
            "tls_enabled": {"type": "boolean"},
            "maximum_associations": {
                "type": "integer",
                "minimum": MIN_ASSOCIATIONS,
                "maximum": MAX_ASSOCIATIONS
            },
            "maximum_pdu_size": {
                "type": "integer",
                "minimum": MIN_PDU_SIZE,
                "maximum": MAX_PDU_SIZE
            },
            "max_dataset_bytes": {
                "type": "integer",
                "minimum": MIN_DATASET_BYTES,
                "maximum": MAX_DATASET_BYTES
            },
            "response_mode": {
                "type": "string",
                "enum": ["normal", "store_out_of_resources", "echo_error"]
            }
        },
        "notes": [
            "Unmodified pynetdicom 3.0.4 + pydicom 3.0.2 DICOM SCP supporting C-ECHO, C-STORE (in-memory sink, zero disk persistence), and C-FIND (2 synthetic non-PHI studies)",
            "Standard DICOM default port is 104; ports < 1024 grant only NET_BIND_SERVICE with --cap-drop ALL",
            "When tls_enabled is true, DICOM over TLS 1.2+ uses the repository shared lab TLS certificate (CN/SAN: protocol-target-lab.test)",
            "C-STORE datasets larger than max_dataset_bytes are rejected before decoding with DICOM status 0xA700 (Out of Resources)"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn strict_configuration_and_case_gates_work() {
        let config = ProtocolConfig::from(DicomConfig::default());
        let encoded = serde_json::to_value(&config).unwrap();
        assert_eq!(
            ProtocolConfig::deserialize_for("dicom_scp", encoded)
                .unwrap()
                .role_id(),
            "dicom_scp"
        );
        for patch in [
            json!({}),
            json!({"bind_ip": "224.0.0.1"}),
            json!({"bind_ip": "255.255.255.255"}),
            json!({"port": 0}),
            json!({"ae_title": ""}),
            json!({"ae_title": " LEADING"}),
            json!({"ae_title": "TRAILING "}),
            json!({"ae_title": "BAD\\SLASH"}),
            json!({"ae_title": "BAD\tCTRL"}),
            json!({"ae_title": "TOO_LONG_AE_TITLE"}),
            json!({"maximum_associations": 0}),
            json!({"maximum_associations": 65}),
            json!({"maximum_pdu_size": 4095}),
            json!({"maximum_pdu_size": 131073}),
            json!({"max_dataset_bytes": 4095}),
            json!({"max_dataset_bytes": 4194305}),
            json!({"response_mode": "drop"}),
            json!({"port": null}),
            json!({"unknown": 1}),
        ] {
            assert!(config.patch(patch.clone()).is_err(), "{patch}");
        }

        let defaults = DicomConfig::default();
        assert!(defaults.needs_privileged_port());
        assert_eq!(defaults.cases(), vec!["C_ECHO", "C_STORE", "C_FIND", "ALL"]);

        let strict = config
            .patch(json!({
                "port": 11112,
                "ae_title": "MY SCP 01",
                "require_called_ae": true,
                "tls_enabled": true,
                "response_mode": "echo_error"
            }))
            .unwrap();
        let ProtocolConfig::Dicom(strict) = strict else {
            panic!("expected Dicom config");
        };
        assert!(!strict.needs_privileged_port());
        assert_eq!(
            strict.cases(),
            vec!["C_ECHO", "C_STORE", "C_FIND", "AE_REJECT", "ALL"]
        );
    }
}
