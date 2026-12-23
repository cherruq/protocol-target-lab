use super::config::BfdConfig;
use crate::{
    docker,
    framework::Failure,
    shared::{managed::ManagedVerification, verification_client::MethodPathRequest},
    testing::TestRun,
};
use anyhow::{Context, Result, bail};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

pub struct BfdVerification {
    pid: Value,
    start: Value,
    boot: Value,
    nonce: Value,
}

impl ManagedVerification for BfdVerification {
    type Config = BfdConfig;
    const LIMITS: (u64, u64) = (512 * 1024, 135);

    fn validate(config: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if !config.cases().contains(&parsed.method.as_str()) || parsed.path != super::config::PATH {
            return Err(Failure::invalid_input(
                "config.test: choose the current applied BFD scenario or ALL and session path",
            ));
        }
        config.test_budget()?;
        Ok(())
    }

    fn preflight<'a>(
        config: &'a Self::Config,
        _: &'a Value,
        _: &'a Value,
        resource: &'a Value,
        image_id: &'a str,
        deployment: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let instance_id = resource["Config"]["Labels"][docker::INSTANCE]
                .as_str()
                .context("missing instance")?;
            let source_id = docker::container_id(resource)?;
            if resource["Image"] != image_id {
                return Err(Failure::conflict(
                    "config.test: BFD client image differs from running source image; restart explicitly to apply the configured image",
                ));
            }
            let state =
                super::config::snapshot(deployment, instance_id, &source_id, config).await?;
            super::config::client_preflight(config, &state).await?;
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
            if before.len() != 1 || before[0]["Image"] != image {
                bail!("BFD source image changed before client execution");
            }
            let state = super::config::snapshot(
                deployment,
                &run.instance_id,
                &run.source_container_id,
                config,
            )
            .await?;
            let interface = super::config::client_preflight(config, &state).await?;
            args.extend([
                "--user".into(),
                "0:0".into(),
                "--cap-drop".into(),
                "ALL".into(),
                "--cap-add".into(),
                "NET_RAW".into(),
                "--ipc".into(),
                "private".into(),
            ]);
            crate::shared::verification_client::append_args(
                args,
                image,
                &parsed,
                &config.bind_ip,
                super::config::PORT,
            );
            args.extend([
                "--config-json".into(),
                serde_json::to_string(&run.applied_config)?,
                "--interface".into(),
                interface,
                "--observer-host".into(),
                "127.0.0.1".into(),
                "--observer-port".into(),
                super::config::OBSERVER_PORT.to_string(),
                "--expected-boot-id".into(),
                state["boot_id"]
                    .as_str()
                    .context("BFD boot missing")?
                    .into(),
                "--expected-runtime-id".into(),
                state["runtime_id"]
                    .as_str()
                    .context("BFD runtime missing")?
                    .into(),
            ]);
            Ok(Self {
                pid: before[0]["State"]["Pid"].clone(),
                start: before[0]["State"]["StartedAt"].clone(),
                boot: state["boot_id"].clone(),
                nonce: state["runtime_id"].clone(),
            })
        })
    }

    fn confirm<'a>(
        self,
        config: &'a Self::Config,
        run: &'a TestRun,
        deployment: &'a str,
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
            let result = super::config::snapshot(
                deployment,
                &run.instance_id,
                &run.source_container_id,
                config,
            )
            .await;
            let unchanged = target.len() == 1
                && target[0]["State"]["Pid"] == pid
                && target[0]["State"]["StartedAt"] == start
                && result
                    .as_ref()
                    .is_ok_and(|state| state["boot_id"] == boot && state["runtime_id"] == nonce);
            if !unchanged {
                report["passed"] = false.into();
                report["source_verification_error"] = json!(
                    result
                        .err()
                        .map(|error| format!("{error:#}"))
                        .unwrap_or_else(|| "BFD source PID/boot changed during testing".into())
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
    fn bfd_verification_requires_the_applied_scenario_and_session_path() {
        let config = ProtocolConfig::from(BfdConfig::default());
        assert!(
            crate::protocols::verification::validate_request(
                &config,
                &json!({"method": "NORMAL", "path": super::super::config::PATH})
            )
            .is_ok()
        );
        for request in [
            json!({"method": "POLL", "path": super::super::config::PATH}),
            json!({"method": "ALL", "path": "/ok"}),
        ] {
            assert!(crate::protocols::verification::validate_request(&config, &request).is_err());
        }
    }
}
