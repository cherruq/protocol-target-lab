use super::config::{FtpConfig, PATH};
use crate::{
    framework::Failure,
    shared::{managed::ManagedVerification, verification_client::MethodPathRequest},
    testing::TestRun,
};
use anyhow::Result;
use futures_util::future::BoxFuture;
use serde_json::Value;

pub struct FtpVerification;

impl ManagedVerification for FtpVerification {
    type Config = FtpConfig;
    const LIMITS: (u64, u64) = (512 * 1024, 45);

    fn validate(config: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if !config.cases().contains(&parsed.method.as_str()) || parsed.path != PATH {
            return Err(Failure::invalid_input(
                "config.test: choose an available FTP case matching the applied allow_write setting",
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
                    "config.test: FTP source and client require matching ftp/pyftpdlib schema image labels; save configuration and restart explicitly",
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
    fn ftp_verification_gates_write_roundtrip_by_allow_write() {
        let base = ProtocolConfig::from(FtpConfig::default());
        for method in [
            "BANNER_LOGIN",
            "LIST_RETR",
            "PASV_DATA",
            "AUTH_REJECT",
            "ALL",
        ] {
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
            json!({"method": "WRITE_ROUNDTRIP", "path": PATH}),
            json!({"method": "ALL", "path": "/ftp"}),
            json!({"method": "ALL", "path": PATH, "host": "127.0.0.1"}),
        ] {
            assert!(crate::protocols::verification::validate_request(&base, &request).is_err());
        }

        let writable = base.patch(json!({"allow_write": true})).unwrap();
        assert!(
            crate::protocols::verification::validate_request(
                &writable,
                &json!({"method": "WRITE_ROUNDTRIP", "path": PATH})
            )
            .is_ok()
        );
    }
}
