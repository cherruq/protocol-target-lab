use super::{
    config::{DnsConfig, canonical_name, fixture_paths},
    runtime::has_required_labels,
};
use crate::{
    framework::Failure,
    shared::{managed::ManagedVerification, verification_client::MethodPathRequest},
    testing::TestRun,
};
use anyhow::Result;
use futures_util::future::BoxFuture;
use serde_json::Value;

pub struct DnsVerification;

impl ManagedVerification for DnsVerification {
    type Config = DnsConfig;
    // Three DNS transports at the legal 32 x 253-byte AAAA boundary need
    // up to 768 KiB even after supplementary wire previews are omitted.
    const LIMITS: (u64, u64) = (768 * 1024, 45);

    fn validate(config: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        validate(config, &parsed)
    }

    fn preflight<'a>(
        _: &'a Self::Config,
        _: &'a Value,
        metadata: &'a Value,
        resource: &'a Value,
        _: &'a str,
        _: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if !has_required_labels(metadata) || !has_required_labels(resource) {
                return Err(Failure::conflict(
                    "config.test: source and client require matching DNS TLS/scenario assets; save configuration and restart explicitly",
                ));
            }
            Ok(())
        })
    }

    fn prepare<'a>(
        config: &'a Self::Config,
        run: &'a TestRun,
        _: &'a str,
        image: &'a str,
        args: &'a mut Vec<String>,
    ) -> BoxFuture<'a, Result<Self>> {
        Box::pin(async move {
            let parsed = MethodPathRequest::parse(&run.request)?;
            crate::shared::verification_client::append_args(
                args,
                image,
                &parsed,
                config.probe_ip(),
                config.port,
            );
            args.extend([
                "--tls-port".into(),
                config.tls_port.to_string(),
                "--config-json".into(),
                serde_json::to_string(&run.applied_config)?,
            ]);
            Ok(Self)
        })
    }

    fn confirm<'a>(
        self,
        _: &'a Self::Config,
        _: &'a TestRun,
        _: &'a str,
        _: &'a [Value],
        _: &'a mut Value,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

pub fn validate(config: &DnsConfig, request: &MethodPathRequest) -> Result<()> {
    if request.method != "ALL" && !config.transports().contains(&request.method.as_str()) {
        return Err(Failure::invalid_input(
            "config.test.method: choose an enabled DNS transport or ALL",
        ));
    }
    if request.path != "ALL"
        && !(if config.response_profile == "legacy-fixtures" {
            fixture_paths(config).contains(&request.path)
        } else {
            config.names().contains(&canonical_name(&request.path))
        })
    {
        return Err(Failure::invalid_input(
            "config.test.path: choose ALL or a configured DNS name/fixture",
        ));
    }
    if config.response_profile == "legacy-fixtures"
        && request.path != "ALL"
        && request.method != "ALL"
        && ((request.path.starts_with("stream/") && request.method == "UDP")
            || (!request.path.starts_with("stream/") && request.method != "UDP"))
    {
        return Err(Failure::invalid_input(
            "config.test: fixture does not support selected transport",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;
    use serde_json::json;

    #[test]
    fn dns_verification_validates_transports_names_and_fixture_compatibility() {
        let standard = ProtocolConfig::from(DnsConfig::default());
        for request in [
            json!({"method": "ALL", "path": "ALL"}),
            json!({"method": "UDP", "path": "device.test"}),
            json!({"method": "TCP", "path": "DEVICE.TEST."}),
        ] {
            assert!(
                crate::protocols::verification::validate_request(&standard, &request).is_ok(),
                "{request}"
            );
        }
        for invalid in [
            json!({"method": "TLS", "path": "ALL"}),
            json!({"method": "ALL", "path": "other.test"}),
            json!({"method": "ALL", "path": "ALL", "host": "127.0.0.1"}),
            json!({"method": "ALL"}),
        ] {
            assert!(
                crate::protocols::verification::validate_request(&standard, &invalid).is_err(),
                "{invalid}"
            );
        }

        let fixtures = ProtocolConfig::from(DnsConfig {
            tls_enabled: true,
            response_profile: "legacy-fixtures".into(),
            fixture_set: "final".into(),
            ..DnsConfig::default()
        });
        assert!(
            crate::protocols::verification::validate_request(
                &fixtures,
                &json!({"method": "UDP", "path": "udp/compressed-a"})
            )
            .is_ok()
        );
        assert!(
            crate::protocols::verification::validate_request(
                &fixtures,
                &json!({"method": "TLS", "path": "stream/normal-10"})
            )
            .is_ok()
        );
        assert!(
            crate::protocols::verification::validate_request(
                &fixtures,
                &json!({"method": "UDP", "path": "stream/normal-10"})
            )
            .is_err()
        );
        assert!(
            crate::protocols::verification::validate_request(
                &fixtures,
                &json!({"method": "TCP", "path": "udp/compressed-a"})
            )
            .is_err()
        );
    }
}
