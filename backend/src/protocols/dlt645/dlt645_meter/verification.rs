use super::config::{Dlt645Config, PATH};
use crate::{
    framework::Failure,
    shared::{managed::ManagedVerification, verification_client::MethodPathRequest},
    testing::TestRun,
};
use anyhow::Result;
use futures_util::future::BoxFuture;
use serde_json::Value;

pub struct Dlt645Verification;

impl ManagedVerification for Dlt645Verification {
    type Config = Dlt645Config;
    const LIMITS: (u64, u64) = (512 * 1024, 45);

    fn validate(config: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if !config.cases().contains(&parsed.method.as_str()) || parsed.path != PATH {
            return Err(Failure::invalid_input(
                "config.test: choose an available DL/T645 case and meter path; optional cases require applied permissions/fixture",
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
            let valid_labels = |item: &Value| {
                item["Config"]["Labels"]["io.protocol-target-lab.dlt645-response-schema"] == "1"
                    && item["Config"]["Labels"]["io.protocol-target-lab.dlt645-client-schema"]
                        == "1"
            };
            if !valid_labels(metadata) || !valid_labels(resource) {
                return Err(Failure::conflict(
                    "config.test: DL/T645 source and client require matching dlt645 schema image labels; save configuration and restart explicitly",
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
    fn dlt645_verification_gates_optional_cases_and_enforces_meter_path() {
        let base = ProtocolConfig::from(Dlt645Config::default());
        for method in [
            "READ_ADDRESS",
            "READ_DATA",
            "STREAM",
            "ERROR_RESPONSE",
            "ALL",
        ] {
            assert!(
                crate::protocols::verification::validate_request(
                    &base,
                    &json!({"method": method, "path": PATH})
                )
                .is_ok()
            );
        }
        for request in [
            json!({"method": "WRITE_PERIOD", "path": PATH}),
            json!({"method": "SECURITY_FIXTURE", "path": PATH}),
            json!({"method": "ALL", "path": "/ok"}),
            json!({"method": "ALL", "path": PATH, "host": "127.0.0.1"}),
        ] {
            assert!(crate::protocols::verification::validate_request(&base, &request).is_err());
        }

        let writable = base
            .patch(json!({"programming_key_enabled": true}))
            .unwrap();
        assert!(
            crate::protocols::verification::validate_request(
                &writable,
                &json!({"method": "WRITE_PERIOD", "path": PATH})
            )
            .is_ok()
        );

        let fixture = base
            .patch(json!({
                "security": {
                    "mode": "fixture",
                    "request_di": "07000001",
                    "response_di": "070000FF",
                    "operator": "00000000",
                    "request_hex": "0001020304050607",
                    "response_hex": "000102030405060708090a0b"
                }
            }))
            .unwrap();
        assert!(
            crate::protocols::verification::validate_request(
                &fixture,
                &json!({"method": "SECURITY_FIXTURE", "path": PATH})
            )
            .is_ok()
        );
    }
}
