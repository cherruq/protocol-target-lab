use super::config::{
    ArpClientConfig, Link, Mode, Scenario, WireProfile, deserialize_mac, deserialize_optional_mac,
};
use crate::{framework::Failure, shared::l2::role_ipv4};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const MAX_COUNT: u16 = 100;
pub const MAX_INTERVAL_MS: u32 = 60_000;
pub const MIN_TIMEOUT_MS: u32 = 10;
pub const MAX_TIMEOUT_MS: u32 = 60_000;

pub fn limits() -> Value {
    json!({
        "max_count": MAX_COUNT,
        "max_interval_ms": MAX_INTERVAL_MS,
        "min_timeout_ms": MIN_TIMEOUT_MS,
        "max_timeout_ms": MAX_TIMEOUT_MS,
    })
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Form {
    pub link: Link,
    #[serde(deserialize_with = "deserialize_mac")]
    pub source_mac: String,
    pub source_ip: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_mac")]
    pub server_mac: Option<String>,
    pub server_ip: String,
    pub assigned_ip: Option<String>,
    pub mode: Mode,
    pub request_scenario: Scenario,
    pub timeout_ms: u32,
    pub count: u16,
    pub interval_ms: u32,
}

impl Default for Form {
    fn default() -> Self {
        let base = ArpClientConfig::default();
        Self {
            link: base.link,
            source_mac: base.source_mac,
            source_ip: Some(base.source_ip),
            server_mac: None,
            server_ip: base.server_ip,
            assigned_ip: None,
            mode: base.mode,
            request_scenario: base.request_scenario,
            timeout_ms: base.timeout_ms,
            count: 1,
            interval_ms: base.interval_ms,
        }
    }
}

impl Form {
    pub fn from_config(config: &ArpClientConfig) -> Self {
        Self {
            link: config.link.clone(),
            source_mac: config.source_mac.clone(),
            source_ip: (config.mode != Mode::Rarp).then(|| config.source_ip.clone()),
            server_mac: config.server_mac.clone(),
            server_ip: config.server_ip.clone(),
            assigned_ip: (config.mode == Mode::Rarp).then(|| config.assigned_ip.clone()),
            mode: config.mode,
            request_scenario: config.request_scenario.clone(),
            timeout_ms: config.timeout_ms,
            count: 1,
            interval_ms: config.interval_ms,
        }
    }

    pub fn worker_config(&self) -> Result<ArpClientConfig> {
        if !(1..=MAX_COUNT).contains(&self.count) {
            return Err(Failure::invalid_input(format!(
                "count must be in 1..={MAX_COUNT}"
            )));
        }
        if self.interval_ms > MAX_INTERVAL_MS {
            return Err(Failure::invalid_input(format!(
                "interval_ms must be in 0..={MAX_INTERVAL_MS}"
            )));
        }
        if !(MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&self.timeout_ms) {
            return Err(Failure::invalid_input(format!(
                "timeout_ms must be in {MIN_TIMEOUT_MS}..={MAX_TIMEOUT_MS}"
            )));
        }
        role_ipv4(&self.server_ip).context("server_ip")?;
        let source_ip = match (&self.source_ip, self.mode) {
            (Some(ip), _) if self.mode != Mode::Rarp || ip != &self.server_ip => {
                role_ipv4(ip).context("source_ip")?;
                ip.clone()
            }
            (_, Mode::Rarp) => {
                // RARP uses a zero protocol address in its normal request. The
                // worker still needs a distinct IPv4 role internally.
                let mut fallback = ArpClientConfig::default().source_ip;
                if fallback == self.server_ip {
                    fallback = self
                        .assigned_ip
                        .as_deref()
                        .filter(|ip| *ip != self.server_ip)
                        .unwrap_or("198.18.1.11")
                        .to_owned();
                }
                fallback
            }
            _ => {
                return Err(Failure::invalid_input(
                    "source_ip is required for this operation",
                ));
            }
        };
        let assigned_ip = match (&self.assigned_ip, self.mode) {
            (Some(ip), Mode::Rarp) => {
                role_ipv4(ip).context("assigned_ip")?;
                ip.clone()
            }
            (None, Mode::Rarp) => {
                return Err(Failure::invalid_input("assigned_ip is required for RARP"));
            }
            (None, _) => source_ip.clone(),
            (Some(_), _) => {
                return Err(Failure::invalid_input(
                    "assigned_ip is only supported for RARP",
                ));
            }
        };
        let config = ArpClientConfig {
            wire_profile: WireProfile::EthernetIpv4,
            link: self.link.clone(),
            source_mac: self.source_mac.clone(),
            source_ip,
            server_mac: self.server_mac.clone(),
            server_ip: self.server_ip.clone(),
            assigned_ip,
            mode: self.mode,
            request_scenario: self.request_scenario.clone(),
            interval_ms: self.interval_ms.max(MIN_TIMEOUT_MS),
            timeout_ms: self.timeout_ms,
            retries: 0,
        };
        config.validate()?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_each_operation_and_timers() {
        let mut base = ArpClientConfig {
            assigned_ip: "198.18.1.15".into(),
            retries: 4,
            interval_ms: 41,
            ..ArpClientConfig::default()
        };
        for mode in [Mode::Whois, Mode::ResponseFuzz, Mode::Rarp, Mode::Inarp] {
            base.mode = mode;
            let form = Form::from_config(&base);
            let worker = form.worker_config().unwrap();
            assert_eq!(worker.mode, mode);
            assert_eq!(worker.source_mac, base.source_mac);
            assert_eq!(worker.server_ip, base.server_ip);
            assert_eq!(form.count, 1);
            assert_eq!(form.interval_ms, 41);
            assert_eq!(worker.retries, 0);
            assert_eq!(
                worker.assigned_ip,
                if mode == Mode::Rarp {
                    &base.assigned_ip
                } else {
                    &base.source_ip
                }
                .as_str()
            );
        }
    }

    #[test]
    fn validates_required_fields_and_internal_rarp_address() {
        let mut form = Form::from_config(&ArpClientConfig::default());
        form.source_ip = None;
        assert!(form.worker_config().is_err());
        form.mode = Mode::Rarp;
        assert!(form.worker_config().is_err());
        form.server_ip = "198.18.1.10".into();
        form.assigned_ip = Some(form.server_ip.clone());
        form.link = Link::HostInterface {
            interface: "ens3".into(),
        };
        let worker = form.worker_config().unwrap();
        assert_ne!(worker.source_ip, worker.server_ip);
        assert_eq!(worker.link.interface(), "ens3");
        form.request_scenario = Scenario::WrongTargetMac {};
        assert!(form.worker_config().is_err());
        form.request_scenario = Scenario::Normal {};
        form.link = Link::HostInterface {
            interface: "../ens3".into(),
        };
        assert!(form.worker_config().is_err());
    }

    #[test]
    fn normal_whois_can_omit_peer_mac() {
        let base = ArpClientConfig::default();
        let known = Form::from_config(&base);
        assert_eq!(known.worker_config().unwrap().server_mac, base.server_mac);
        let mut request = serde_json::to_value(&known).unwrap();
        request.as_object_mut().unwrap().remove("server_mac");
        let mut discovery: Form = serde_json::from_value(request).unwrap();
        let worker = discovery.worker_config().unwrap();
        assert!(worker.server_mac.is_none());
        assert!(worker.validate_for_verification().is_err());
        assert!(worker.test_budget("ALL").is_err());

        discovery.request_scenario = Scenario::WrongTargetIp {};
        assert!(discovery.worker_config().is_err());
        discovery.request_scenario = Scenario::Normal {};
        for mode in [Mode::ResponseFuzz, Mode::Inarp, Mode::Rarp] {
            discovery.mode = mode;
            discovery.assigned_ip = (mode == Mode::Rarp).then(|| "198.18.1.11".into());
            assert!(discovery.worker_config().is_err());
        }
    }

    #[test]
    fn checks_inclusive_timing_and_count_bounds() {
        let mut form = Form::from_config(&ArpClientConfig::default());
        form.count = MAX_COUNT;
        form.interval_ms = 0;
        form.timeout_ms = MIN_TIMEOUT_MS;
        assert!(form.worker_config().is_ok());
        form.count += 1;
        assert!(form.worker_config().is_err());
        form.count = 1;
        form.interval_ms = MAX_INTERVAL_MS + 1;
        assert!(form.worker_config().is_err());
        form.interval_ms = MAX_INTERVAL_MS;
        form.timeout_ms = MAX_TIMEOUT_MS;
        assert!(form.worker_config().is_ok());
        form.timeout_ms += 1;
        assert!(form.worker_config().is_err());
        form.timeout_ms = MIN_TIMEOUT_MS - 1;
        assert!(form.worker_config().is_err());
    }
}
