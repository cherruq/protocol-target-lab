use super::{
    config::{CASES, OBSERVER_HOST, OBSERVER_PORT, PATH, VxlanConfig},
    runtime::{client_preflight, snapshot},
};
use crate::{
    docker,
    framework::Failure,
    shared::{managed::ManagedVerification, verification_client::MethodPathRequest},
    testing::TestRun,
};
use anyhow::{Context, Result, bail};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

pub struct VxlanVerification {
    pid: Value,
    start: Value,
    boot: Value,
    nonce: Value,
}

impl ManagedVerification for VxlanVerification {
    type Config = VxlanConfig;
    const LIMITS: (u64, u64) = (512 * 1024, 45);

    fn validate(_: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if !CASES.contains(&parsed.method.as_str()) || parsed.path != PATH {
            return Err(Failure::invalid_input(
                "config.test: choose VXLAN ARP/RESERVED_BITS/REQUEST_THA/INVALID_REQUEST/ALL and arp path",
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
        deployment: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let valid_labels = |item: &Value| {
                ["response", "control", "observer", "client"]
                    .iter()
                    .all(|k| {
                        item["Config"]["Labels"][format!("io.protocol-target-lab.vxlan-{k}-schema")]
                            == "1"
                    })
            };
            if !valid_labels(metadata) || !valid_labels(resource) {
                return Err(Failure::conflict(
                    "config.test: VXLAN source and client require matching vxlan schema image labels; save configuration and restart explicitly",
                ));
            }
            if resource["Image"] != image_id {
                return Err(Failure::conflict(
                    "config.test: VXLAN client image differs from running source image; restart explicitly to apply configured image",
                ));
            }
            let instance_id = resource["Config"]["Labels"][docker::INSTANCE]
                .as_str()
                .context("missing instance")?;
            let source_id = docker::container_id(resource)?;
            snapshot(deployment, instance_id, &source_id, config)
                .await
                .map_err(|error| Failure::conflict(format!("config.test: {error:#}")))?;
            client_preflight(config).await?;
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
                bail!("VXLAN source image changed before client execution");
            }
            let state = snapshot(
                deployment,
                &run.instance_id,
                &run.source_container_id,
                config,
            )
            .await?;
            client_preflight(config).await?;
            args.extend([
                "--user".into(),
                "0:0".into(),
                "--cap-drop".into(),
                "ALL".into(),
                "--cap-add".into(),
                "NET_BIND_SERVICE".into(),
                "--ipc".into(),
                "private".into(),
            ]);
            crate::shared::verification_client::append_args(
                args,
                image,
                &parsed,
                &config.bind_ip,
                config.port,
            );
            args.extend([
                "--config-json".into(),
                serde_json::to_string(&run.applied_config)?,
                "--observer-host".into(),
                OBSERVER_HOST.into(),
                "--observer-port".into(),
                OBSERVER_PORT.to_string(),
                "--expected-boot-id".into(),
                state["boot_id"]
                    .as_str()
                    .context("VXLAN boot missing")?
                    .into(),
                "--expected-runtime-id".into(),
                state["runtime_id"]
                    .as_str()
                    .context("VXLAN runtime missing")?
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
            let result = snapshot(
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
                        .unwrap_or_else(|| "VXLAN source PID/boot changed during testing".into())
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
    fn vxlan_verification_validates_cases_and_arp_path() {
        let base = ProtocolConfig::from(VxlanConfig::default());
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
            json!({"method": "ALL", "path": "session"}),
            json!({"method": "ARP", "path": "/arp"}),
            json!({"method": "ALL", "path": PATH, "observer_host": "127.0.0.1"}),
        ] {
            assert!(
                crate::protocols::verification::validate_request(&base, &request).is_err(),
                "{request}"
            );
        }
    }
}
