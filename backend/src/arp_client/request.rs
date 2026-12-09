use super::{
    ArpClientConfig, Link, Mode, Scenario, WireProfile, deserialize_mac, deserialize_optional_mac,
    role_ip,
};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

pub const MAX_COUNT: u16 = 100;
pub const MAX_INTERVAL_MS: u32 = 60_000;
pub const MIN_TIMEOUT_MS: u32 = 10;
pub const MAX_TIMEOUT_MS: u32 = 60_000;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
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

impl Form {
    pub fn from_legacy(config: &ArpClientConfig) -> Self {
        Self {
            link: config.link.clone(),
            source_mac: config.source_mac.clone(),
            source_ip: Some(config.source_ip.clone()),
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
            bail!("count must be in 1..={MAX_COUNT}");
        }
        if self.interval_ms > MAX_INTERVAL_MS {
            bail!("interval_ms must be in 0..={MAX_INTERVAL_MS}");
        }
        if !(MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&self.timeout_ms) {
            bail!("timeout_ms must be in {MIN_TIMEOUT_MS}..={MAX_TIMEOUT_MS}");
        }
        role_ip(&self.server_ip).context("server_ip")?;
        let source_ip = match (&self.source_ip, self.mode) {
            (Some(ip), _) if self.mode != Mode::Rarp || ip != &self.server_ip => {
                role_ip(ip).context("source_ip")?;
                ip.clone()
            }
            (_, Mode::Rarp) => {
                // RARP uses a zero protocol address in its normal request. The
                // legacy worker still needs a distinct IPv4 role internally.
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
            _ => bail!("source_ip is required for this operation"),
        };
        let assigned_ip = match (&self.assigned_ip, self.mode) {
            (Some(ip), Mode::Rarp) => {
                role_ip(ip).context("assigned_ip")?;
                ip.clone()
            }
            (None, Mode::Rarp) => bail!("assigned_ip is required for RARP"),
            (None, _) => source_ip.clone(),
            (Some(_), _) => bail!("assigned_ip is only supported for RARP"),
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
    fn maps_each_operation_and_old_timers() {
        let mut legacy = ArpClientConfig {
            assigned_ip: "198.18.1.15".into(),
            retries: 4,
            interval_ms: 41,
            ..ArpClientConfig::default()
        };
        for mode in [Mode::Whois, Mode::ResponseFuzz, Mode::Rarp, Mode::Inarp] {
            legacy.mode = mode;
            let form = Form::from_legacy(&legacy);
            let worker = form.worker_config().unwrap();
            assert_eq!(worker.mode, mode);
            assert_eq!(worker.source_mac, legacy.source_mac);
            assert_eq!(worker.server_ip, legacy.server_ip);
            assert_eq!(form.count, 1);
            assert_eq!(form.interval_ms, 41);
            assert_eq!(worker.retries, 0);
            assert_eq!(
                worker.assigned_ip,
                if mode == Mode::Rarp {
                    &legacy.assigned_ip
                } else {
                    &legacy.source_ip
                }
                .as_str()
            );
        }
    }

    #[test]
    fn validates_required_fields_and_internal_rarp_address() {
        let mut form = Form::from_legacy(&ArpClientConfig::default());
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
    fn normal_whois_can_omit_peer_mac_without_changing_legacy_config() {
        let legacy = ArpClientConfig::default();
        let known = Form::from_legacy(&legacy);
        assert_eq!(known.worker_config().unwrap().server_mac, legacy.server_mac);
        let mut request = serde_json::to_value(&known).unwrap();
        request.as_object_mut().unwrap().remove("server_mac");
        let mut discovery: Form = serde_json::from_value(request).unwrap();
        let worker = discovery.worker_config().unwrap();
        assert!(worker.server_mac.is_none());
        assert!(worker.validate_legacy().is_err());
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
        let mut form = Form::from_legacy(&ArpClientConfig::default());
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
