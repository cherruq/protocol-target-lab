use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
pub const MAX_RESPONSE_LENGTH: u32 = 1024 * 1024;
pub const HTTP_METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];
pub const FIXED_PATTERN: &[u8] = b"0123456789abcdef";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ResponseMode {
    Fixed,
    Random,
}
impl ResponseMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Random => "random",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct HttpConfig {
    pub bind_ip: String,
    pub port: u16,
    pub response_length: u32,
    pub response_mode: ResponseMode,
    #[serde(default)]
    pub tls_enabled: bool,
}
impl Default for HttpConfig {
    fn default() -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: 18090,
            response_length: 64,
            response_mode: ResponseMode::Fixed,
            tls_enabled: false,
        }
    }
}
impl HttpConfig {
    pub fn patch(&self, value: serde_json::Value) -> Result<Self> {
        serde_json::from_value::<HttpConfigPatch>(value)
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
        if self.response_length > MAX_RESPONSE_LENGTH {
            return Err(Failure::invalid_input(
                "config.response_length: must be between 0 and 1048576 bytes",
            ));
        }
        Ok(())
    }
    pub fn expected_body(&self) -> Option<Vec<u8>> {
        match self.response_mode {
            ResponseMode::Fixed => Some(
                (0..self.response_length as usize)
                    .map(|i| FIXED_PATTERN[i % FIXED_PATTERN.len()])
                    .collect(),
            ),
            ResponseMode::Random => None,
        }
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
pub struct HttpConfigPatch {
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
    pub response_length: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub response_mode: Option<ResponseMode>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub tls_enabled: Option<bool>,
}
impl HttpConfigPatch {
    pub fn apply(self, mut config: HttpConfig) -> Result<HttpConfig> {
        if self.bind_ip.is_none()
            && self.port.is_none()
            && self.response_length.is_none()
            && self.response_mode.is_none()
            && self.tls_enabled.is_none()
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
        if let Some(length) = self.response_length {
            config.response_length = length;
        }
        if let Some(mode) = self.response_mode {
            config.response_mode = mode;
        }
        if let Some(enabled) = self.tls_enabled {
            config.tls_enabled = enabled;
        }
        config.validate()?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Instance, ProtocolConfig};
    #[test]
    fn stopped_targets_use_saved_config_without_discarding_applied_state() {
        let mut instance = Instance::new("http-demo".into(), HttpConfig::default());
        instance.applied_config = Some(instance.config.clone());
        instance.config = instance
            .config
            .patch(serde_json::json!({"port":18099,"tls_enabled":true}))
            .unwrap();
        assert_eq!(
            instance.target_config().connection()["base_url"],
            "https://<target-ip>:18099"
        );
        instance.status = "running".into();
        instance.enabled = true;
        assert_eq!(
            instance.target_config().connection()["base_url"],
            "http://<target-ip>:18090"
        );
    }

    #[test]
    fn legacy_http_response_body_is_rejected() {
        let raw = r#"{"bind_ip":"127.0.0.1","port":18090,"response_body":"hello"}"#;
        assert!(
            ProtocolConfig::deserialize_for("http_server", serde_json::from_str(raw).unwrap())
                .is_err()
        );
    }

    #[test]
    fn generated_shapes_are_strict_and_lengths_are_bounded() {
        for raw in [
            r#"{"bind_ip":"0.0.0.0","port":18090,"response_length":64,"response_mode":"fixed","response_body":"hello"}"#,
            r#"{"bind_ip":"0.0.0.0","port":18090,"response_length":64}"#,
            r#"{"bind_ip":"0.0.0.0","port":18090,"response_length":-1,"response_mode":"fixed"}"#,
            r#"{"bind_ip":"0.0.0.0","port":18090,"response_length":64,"response_mode":"unknown"}"#,
        ] {
            assert!(serde_json::from_str::<HttpConfig>(raw).is_err());
        }
        let mut config = HttpConfig {
            response_length: 0,
            ..HttpConfig::default()
        };
        assert!(config.validate().is_ok());
        assert!(config.expected_body().unwrap().is_empty());
        config.response_length = 17;
        assert_eq!(config.expected_body().unwrap(), b"0123456789abcdef0");
        config.response_length = MAX_RESPONSE_LENGTH;
        assert!(config.validate().is_ok());
        config.response_length += 1;
        assert!(config.validate().is_err());
        config.response_length = 64;
        config.response_mode = ResponseMode::Random;
        assert!(config.expected_body().is_none());
    }

    #[test]
    fn atomic_patch_preserves_unmentioned_fields_and_rejects_empty_null_or_unknown() {
        let original = HttpConfig {
            bind_ip: "127.0.0.1".into(),
            port: 18191,
            ..HttpConfig::default()
        };
        let edited = serde_json::from_value::<HttpConfigPatch>(serde_json::json!({"port":18192}))
            .unwrap()
            .apply(original.clone())
            .unwrap();
        assert_eq!(edited.port, 18192);
        assert_eq!(edited.bind_ip, original.bind_ip);
        assert_eq!(edited.response_length, original.response_length);

        let edited =
            serde_json::from_value::<HttpConfigPatch>(serde_json::json!({"response_length":128}))
                .unwrap()
                .apply(original.clone())
                .unwrap();
        assert_eq!(edited.port, original.port);
        assert_eq!(edited.bind_ip, original.bind_ip);
        assert_eq!(edited.response_length, 128);

        for raw in [
            r#"{"port":null}"#,
            r#"{"response_mode":null}"#,
            r#"{"unknown":1}"#,
        ] {
            assert!(serde_json::from_str::<HttpConfigPatch>(raw).is_err());
        }
        for raw in ["{}", r#"{"port":0}"#, r#"{"response_length":1048577}"#] {
            assert!(
                serde_json::from_str::<HttpConfigPatch>(raw)
                    .unwrap()
                    .apply(original.clone())
                    .is_err()
            );
        }
    }
}
