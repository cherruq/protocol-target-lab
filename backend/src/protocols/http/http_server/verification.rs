use super::config::{HTTP_METHODS, HttpConfig};
use crate::{
    framework::Failure,
    shared::{managed::ManagedVerification, verification_client::MethodPathRequest},
    testing::TestRun,
};
use anyhow::Result;
use futures_util::future::BoxFuture;
use serde_json::Value;

pub struct HttpVerification;

impl ManagedVerification for HttpVerification {
    type Config = HttpConfig;
    const LIMITS: (u64, u64) = (128 * 1024, 45);

    fn validate(_: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        validate(&parsed)
    }

    fn preflight<'a>(
        config: &'a Self::Config,
        request: &'a Value,
        metadata: &'a Value,
        resource: &'a Value,
        _: &'a str,
        _: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let parsed = MethodPathRequest::parse(request)?;
            check_assets(config, &parsed, metadata, resource)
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
            args.extend(super::runtime::worker_args(config));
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

pub const PATHS: [&str; 27] = [
    "/ok",
    "/chunked",
    "/close",
    "/head",
    "/health",
    "/chunk-extension",
    "/split-length",
    "/flood",
    "/no-content",
    "/not-modified",
    "/informational",
    "/truncated",
    "/chunk-truncated",
    "/invalid-status",
    "/status-099",
    "/invalid-chunk",
    "/conflicting-length",
    "/negative-length",
    "/informational-error",
    "/only-informational",
    "/not-found",
    "/server-error",
    "/stall",
    "/auth/basic",
    "/auth/cookie",
    "/auth/header",
    "/auth/query",
];

pub fn validate(request: &MethodPathRequest) -> Result<()> {
    if request.method != "ALL" && !HTTP_METHODS.contains(&request.method.as_str()) {
        return Err(Failure::invalid_input(
            "method: choose a supported HTTP method or ALL",
        ));
    }
    if !PATHS.contains(&request.path.as_str()) {
        return Err(Failure::invalid_input(
            "path: choose a supported HTTP test path",
        ));
    }
    if !["/ok", "/chunked", "/close"].contains(&request.path.as_str()) {
        let expected = if ["/head", "/health"].contains(&request.path.as_str()) {
            "HEAD"
        } else {
            "GET"
        };
        if request.method != "ALL" && request.method != expected {
            return Err(Failure::invalid_input(format!(
                "config.test.method: selected fixed scenario requires {expected} or ALL"
            )));
        }
    }
    Ok(())
}
pub fn check_assets(
    config: &HttpConfig,
    request: &MethodPathRequest,
    metadata: &Value,
    resource: &Value,
) -> Result<()> {
    let extension_test =
        config.tls_enabled || !["/ok", "/chunked", "/close"].contains(&request.path.as_str());
    if extension_test
        && (metadata["Config"]["Labels"]["io.protocol-target-lab.tls-scenarios"] != "1"
            || resource["Config"]["Labels"]["io.protocol-target-lab.tls-scenarios"] != "1")
    {
        return Err(Failure::conflict(
            "config.test: source and client require TLS/scenario assets; save configuration and restart explicitly",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;
    use serde_json::json;
    #[test]
    fn test_requests_cannot_override_target_or_run_arbitrary_cases() {
        let config = ProtocolConfig::from(HttpConfig::default());
        for method in HTTP_METHODS.into_iter().chain(["ALL"]) {
            for path in ["/ok", "/chunked", "/close"] {
                assert!(
                    crate::protocols::verification::validate_request(
                        &config,
                        &json!({"method": method, "path": path})
                    )
                    .is_ok()
                );
            }
        }
        for (method, path) in [
            ("TRACE", "/ok"),
            ("GET", "http://example.test/ok"),
            ("ALL", "/unknown"),
        ] {
            assert!(
                crate::protocols::verification::validate_request(
                    &config,
                    &json!({"method": method, "path": path})
                )
                .is_err()
            );
        }
        assert!(
            crate::protocols::verification::validate_request(
                &config,
                &json!({"method":"GET","path":"/ok","host":"example.test"})
            )
            .is_err()
        );
    }
}
