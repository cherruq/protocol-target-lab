use super::{
    config::{CASES, MqttConfig, TEST_TOPIC},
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

pub struct MqttVerification;

impl ManagedVerification for MqttVerification {
    type Config = MqttConfig;
    const LIMITS: (u64, u64) = (512 * 1024, 45);

    fn validate(config: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if !CASES.contains(&parsed.method.as_str()) || parsed.path != TEST_TOPIC {
            return Err(Failure::invalid_input(
                "config.test: choose an available MQTT version/QoS case and plab/test topic prefix",
            ));
        }
        if config.max_connections < 2 {
            return Err(Failure::invalid_input(
                "config.test: independent MQTT delivery test requires max_connections >= 2 (subscriber and publisher)",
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
                    "config.test: MQTT source and client require matching full-v1 packet-size and Mosquitto 2.0.18 labels; save configuration and restart explicitly",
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
    fn mqtt_verification_enforces_cases_topic_and_min_connections() {
        let base = ProtocolConfig::from(MqttConfig::default());
        for method in CASES {
            assert!(
                crate::protocols::verification::validate_request(
                    &base,
                    &json!({"method": method, "path": TEST_TOPIC})
                )
                .is_ok(),
                "{method}"
            );
        }
        for invalid in [
            json!({"method": "MQTT311_QOS3", "path": TEST_TOPIC}),
            json!({"method": "ALL", "path": "plab/other"}),
            json!({"method": "ALL", "path": TEST_TOPIC, "host": "127.0.0.1"}),
            json!({"method": "ALL"}),
        ] {
            assert!(
                crate::protocols::verification::validate_request(&base, &invalid).is_err(),
                "{invalid}"
            );
        }

        let single_conn = ProtocolConfig::from(MqttConfig {
            max_connections: 1,
            ..MqttConfig::default()
        });
        assert!(
            crate::protocols::verification::validate_request(
                &single_conn,
                &json!({"method": "ALL", "path": TEST_TOPIC})
            )
            .is_err()
        );
    }
}
