use super::config::{CASES, PATH, TelnetConfig};
use crate::{
    framework::Failure,
    shared::{managed::ManagedVerification, verification_client::MethodPathRequest},
    testing::TestRun,
};
use anyhow::Result;
use futures_util::future::BoxFuture;
use serde_json::Value;

pub struct TelnetVerification;

impl ManagedVerification for TelnetVerification {
    type Config = TelnetConfig;
    const LIMITS: (u64, u64) = (512 * 1024, 45);

    fn validate(_: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if !CASES.contains(&parsed.method.as_str()) || parsed.path != PATH {
            return Err(Failure::invalid_input(
                "config.test: choose an available Telnet case and session path",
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
                item["Config"]["Labels"]["io.protocol-target-lab.telnet-response-schema"] == "1"
                    && item["Config"]["Labels"]["io.protocol-target-lab.telnet-client-schema"]
                        == "1"
                    && item["Config"]["Labels"]["io.protocol-target-lab.telnetlib3-version"]
                        == "4.0.3"
            };
            if !valid_labels(metadata) || !valid_labels(resource) {
                return Err(Failure::conflict(
                    "config.test: Telnet source and client require matching telnet schema and telnetlib3 image labels; save configuration and restart explicitly",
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
    fn telnet_verification_enforces_cases_and_session_path() {
        let base = ProtocolConfig::from(TelnetConfig::default());
        for method in CASES {
            assert!(
                crate::protocols::verification::validate_request(
                    &base,
                    &json!({"method": method, "path": PATH})
                )
                .is_ok(),
                "{method}"
            );
        }
        for request in [
            json!({"method": "UNKNOWN", "path": PATH}),
            json!({"method": "ALL", "path": "/ok"}),
            json!({"method": "ALL", "path": PATH, "host": "127.0.0.1"}),
            json!({"method": "ALL"}),
        ] {
            assert!(
                crate::protocols::verification::validate_request(&base, &request).is_err(),
                "{request}"
            );
        }
    }
}
