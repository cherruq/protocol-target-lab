use super::{
    config::{CASES, Iec104Config, PATH},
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

pub struct Iec104Verification;

impl ManagedVerification for Iec104Verification {
    type Config = Iec104Config;
    const LIMITS: (u64, u64) = (512 * 1024, 45);

    fn validate(_: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if !CASES.contains(&parsed.method.as_str()) || parsed.path != PATH {
            return Err(Failure::invalid_input(
                "config.test: choose an available IEC 104 case and station path",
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
            if !has_required_labels(metadata) || !has_required_labels(resource) {
                return Err(Failure::conflict(
                    "config.test: IEC 104 source and client require matching incremental-v1 framing and c104 2.2.1 labels; save configuration and restart explicitly",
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
    fn iec104_verification_enforces_cases_and_station_path() {
        let base = ProtocolConfig::from(Iec104Config::default());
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
        for invalid in [
            json!({"method": "UNKNOWN", "path": PATH}),
            json!({"method": "ALL", "path": "other"}),
            json!({"method": "ALL", "path": PATH, "host": "127.0.0.1"}),
            json!({"method": "ALL"}),
        ] {
            assert!(
                crate::protocols::verification::validate_request(&base, &invalid).is_err(),
                "{invalid}"
            );
        }
    }
}
