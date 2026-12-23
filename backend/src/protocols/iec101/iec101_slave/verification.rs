use super::{
    config::{CASES, Iec101Config, PATHS},
    runtime::has_required_labels,
};
use crate::{
    docker::{container_id, matches, owned, running},
    framework::Failure,
    shared::{managed::ManagedVerification, verification_client::MethodPathRequest},
    testing::TestRun,
};
use anyhow::{Result, bail};
use futures_util::future::BoxFuture;
use serde_json::Value;

pub struct Iec101Verification {
    pid: Value,
    started_at: Value,
}

impl ManagedVerification for Iec101Verification {
    type Config = Iec101Config;
    const LIMITS: (u64, u64) = (512 * 1024, 45);

    fn validate(_: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if !CASES.contains(&parsed.method.as_str()) || !PATHS.contains(&parsed.path.as_str()) {
            return Err(Failure::invalid_input(
                "config.test: choose an IEC 101 case and dual/single/double path",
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
                    "config.test: IEC 101 source and client require matching dual-channel schema labels; import matching assets and restart explicitly",
                ));
            }
            Ok(())
        })
    }

    fn prepare<'a>(
        config: &'a Self::Config,
        run: &'a TestRun,
        deployment: &'a str,
        image: &'a str,
        args: &'a mut Vec<String>,
    ) -> BoxFuture<'a, Result<Self>> {
        Box::pin(async move {
            let parsed = MethodPathRequest::parse(&run.request)?;
            let target = owned(deployment, Some(&run.instance_id)).await?;
            let [container] = target.as_slice() else {
                bail!("IEC 101 dual target changed before testing");
            };
            if container_id(container)? != run.source_container_id
                || !matches(container, &run.applied_config)
                || !running(container)
            {
                bail!("IEC 101 dual target changed before testing");
            }
            let state = Self {
                pid: container["State"]["Pid"].clone(),
                started_at: container["State"]["StartedAt"].clone(),
            };
            crate::shared::verification_client::append_args(
                args,
                image,
                &parsed,
                config.probe_ip(),
                config.single.port,
            );
            args.extend([
                "--secondary-port".into(),
                config.double.port.to_string(),
                "--config-json".into(),
                serde_json::to_string(&run.applied_config)?,
            ]);
            Ok(state)
        })
    }

    fn confirm<'a>(
        self,
        _: &'a Self::Config,
        _: &'a TestRun,
        _: &'a str,
        target: &'a [Value],
        report: &'a mut Value,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let changed = match target {
                [container] => {
                    container["State"]["Pid"] != self.pid
                        || container["State"]["StartedAt"] != self.started_at
                }
                _ => true,
            };
            if changed {
                report["passed"] = false.into();
                report["error"] = "target container changed or stopped during testing".into();
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;
    use serde_json::json;

    #[test]
    fn iec101_verification_enforces_cases_and_channel_paths() {
        let base = ProtocolConfig::from(Iec101Config::default());
        for method in CASES {
            for path in PATHS {
                assert!(
                    crate::protocols::verification::validate_request(
                        &base,
                        &json!({"method": method, "path": path})
                    )
                    .is_ok(),
                    "{method}/{path}"
                );
            }
        }
        for invalid in [
            json!({"method": "UNKNOWN", "path": "dual"}),
            json!({"method": "ALL", "path": "station"}),
            json!({"method": "ALL", "path": "dual", "host": "127.0.0.1"}),
            json!({"method": "ALL"}),
        ] {
            assert!(
                crate::protocols::verification::validate_request(&base, &invalid).is_err(),
                "{invalid}"
            );
        }
    }
}
