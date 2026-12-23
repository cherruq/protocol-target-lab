use super::{
    config::{CASES, PATH, RtcpConfig},
    runtime::{
        OBSERVER_HOST, OBSERVER_PORT, observer_client, observer_get, runtime_id,
        validate_observer_status,
    },
};
use crate::{
    docker,
    framework::Failure,
    model::ProtocolConfig,
    shared::{managed::ManagedVerification, verification_client::MethodPathRequest},
    testing::TestRun,
};
use anyhow::{Result, bail};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

pub struct RtcpVerification {
    pid: Value,
    start: Value,
    boot: String,
    nonce: String,
}

impl ManagedVerification for RtcpVerification {
    type Config = RtcpConfig;
    const LIMITS: (u64, u64) = (512 * 1024, 45);

    fn validate(_: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if !CASES.contains(&parsed.method.as_str()) || parsed.path != PATH {
            return Err(Failure::invalid_input(
                "config.test: choose an available RTCP case and session path",
            ));
        }
        Ok(())
    }

    fn preflight<'a>(
        config: &'a Self::Config,
        _: &'a Value,
        metadata: &'a Value,
        resource: &'a Value,
        image_id: &'a str,
        _: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let valid_labels = |item: &Value| {
                item["Config"]["Labels"]["io.protocol-target-lab.rtcp-response-schema"] == "1"
                    && item["Config"]["Labels"]["io.protocol-target-lab.rtcp-client-schema"] == "1"
                    && item["Config"]["Labels"]["io.protocol-target-lab.rtcp-observer-schema"]
                        == "1"
            };
            if !valid_labels(metadata) || !valid_labels(resource) {
                return Err(Failure::conflict(
                    "config.test: RTCP source and client require matching rtcp schema image labels; save configuration and restart explicitly",
                ));
            }
            if resource["Image"] != image_id {
                return Err(Failure::conflict(
                    "config.test: RTCP client image differs from running source image; restart explicitly to apply the configured image",
                ));
            }
            let nonce = runtime_id(resource).map_err(|_| {
                Failure::conflict(
                    "config.test: RTCP source lacks verified runtime identity; restart explicitly",
                )
            })?;
            let client = observer_client()?;
            let status = observer_get(&client, "/v1/status").await.map_err(|error| {
                Failure::conflict(format!(
                    "config.test: RTCP private observer is unavailable: {error:#}"
                ))
            })?;
            validate_observer_status(&status, config, &nonce)
                .map_err(|error| Failure::conflict(format!("config.test: {error:#}")))?;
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
            let before = docker::owned(deployment, Some(&run.instance_id)).await?;
            let protocol_config = ProtocolConfig::Rtcp(config.clone());
            if before.len() != 1
                || docker::container_id(&before[0])? != run.source_container_id
                || !docker::running(&before[0])
                || !docker::matches(&before[0], &protocol_config)
                || before[0]["Image"] != image
            {
                bail!("RTCP target changed before testing");
            }
            let nonce = runtime_id(&before[0])?;
            let client = observer_client()?;
            let status = observer_get(&client, "/v1/status").await?;
            let (boot, _) = validate_observer_status(&status, config, &nonce)?;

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
                "--observer-host".into(),
                OBSERVER_HOST.into(),
                "--observer-port".into(),
                OBSERVER_PORT.to_string(),
                "--expected-runtime-id".into(),
                nonce.clone(),
            ]);
            Ok(Self {
                pid: before[0]["State"]["Pid"].clone(),
                start: before[0]["State"]["StartedAt"].clone(),
                boot,
                nonce,
            })
        })
    }

    fn confirm<'a>(
        self,
        config: &'a Self::Config,
        _: &'a TestRun,
        _: &'a str,
        target: &'a [Value],
        report: &'a mut Value,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let Self {
                pid,
                start,
                boot,
                nonce,
            } = self;
            let observer = async {
                let client = observer_client()?;
                let status = observer_get(&client, "/v1/status").await?;
                let (current_boot, _) = validate_observer_status(&status, config, &nonce)?;
                Ok::<String, anyhow::Error>(current_boot)
            }
            .await;
            let unchanged = target.len() == 1
                && target[0]["State"]["Pid"] == pid
                && target[0]["State"]["StartedAt"] == start
                && observer
                    .as_ref()
                    .is_ok_and(|current_boot| current_boot == &boot);
            if !unchanged {
                report["passed"] = false.into();
                report["source_verification_error"] = json!(
                    observer
                        .err()
                        .map(|error| format!("{error:#}"))
                        .unwrap_or_else(|| "RTCP source PID/boot changed during testing".into())
                );
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn rtcp_verification_validates_cases_and_session_path() {
        let base = ProtocolConfig::from(RtcpConfig::default());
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
            json!({"method": "ALL", "path": "stream"}),
            json!({"method": "ALL", "path": PATH, "observer_host": "127.0.0.1"}),
        ] {
            assert!(
                crate::protocols::verification::validate_request(&base, &request).is_err(),
                "{request}"
            );
        }
    }
}
