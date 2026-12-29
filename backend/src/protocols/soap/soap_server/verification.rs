use super::config::SoapConfig;
use crate::{
    framework::Failure,
    shared::{managed::ManagedVerification, verification_client::MethodPathRequest},
    testing::TestRun,
};
use anyhow::Result;
use futures_util::future::BoxFuture;
use serde_json::Value;

pub struct SoapVerification;

impl ManagedVerification for SoapVerification {
    type Config = SoapConfig;
    const LIMITS: (u64, u64) = (512 * 1024, 45);

    fn validate(config: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if !config.cases().contains(&parsed.method.as_str()) || parsed.path != config.service_path {
            return Err(Failure::invalid_input(
                "config.test: choose an available SOAP case matching the applied soap_version, tls_enabled, and service_path",
            ));
        }
        Ok(())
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
            if !super::runtime::has_required_labels(metadata)
                || !super::runtime::has_required_labels(resource)
            {
                return Err(Failure::conflict(
                    "config.test: SOAP source and client require matching soap/tls schema image labels; save configuration and restart explicitly",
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;
    use serde_json::json;

    #[test]
    fn soap_verification_gates_cases_by_version_tls_and_service_path() {
        let base = ProtocolConfig::from(SoapConfig::default());
        for method in ["WSDL", "SOAP11", "SOAP12", "FAULT", "ALL"] {
            assert!(
                crate::protocols::verification::validate_request(
                    &base,
                    &json!({"method": method, "path": "/soap"})
                )
                .is_ok()
            );
        }
        for request in [
            json!({"method": "TLS", "path": "/soap"}),
            json!({"method": "ALL", "path": "/other"}),
            json!({"method": "ALL", "path": "/soap", "host": "127.0.0.1"}),
        ] {
            assert!(crate::protocols::verification::validate_request(&base, &request).is_err());
        }

        let v12_tls = base
            .patch(json!({
                "soap_version": "1.2",
                "tls_enabled": true,
                "service_path": "/v1/soap"
            }))
            .unwrap();
        assert!(
            crate::protocols::verification::validate_request(
                &v12_tls,
                &json!({"method": "TLS", "path": "/v1/soap"})
            )
            .is_ok()
        );
        assert!(
            crate::protocols::verification::validate_request(
                &v12_tls,
                &json!({"method": "SOAP11", "path": "/v1/soap"})
            )
            .is_err()
        );
    }
}
