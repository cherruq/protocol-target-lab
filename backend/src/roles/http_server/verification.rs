use super::config::{HTTP_METHODS, HttpConfig};
use crate::testing::TestRequest;
use anyhow::{Result, bail};
use serde_json::Value;
pub const LIMITS: (u64, u64) = (128 * 1024, 45);

pub fn prepare(
    config: &HttpConfig,
    run: &crate::testing::TestRun,
    image: &str,
    args: &mut Vec<String>,
) {
    crate::shared::verification_client::append_args(
        args,
        image,
        &run.request,
        config.probe_ip(),
        config.port,
    );
    args.extend(super::runtime::worker_args(config));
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

pub fn validate(request: &TestRequest) -> Result<()> {
    if request.method != "ALL" && !HTTP_METHODS.contains(&request.method.as_str()) {
        bail!("method: choose a supported HTTP method or ALL");
    }
    if !PATHS.contains(&request.path.as_str()) {
        bail!("path: choose a supported HTTP test path");
    }
    if !["/ok", "/chunked", "/close"].contains(&request.path.as_str()) {
        let expected = if ["/head", "/health"].contains(&request.path.as_str()) {
            "HEAD"
        } else {
            "GET"
        };
        if request.method != "ALL" && request.method != expected {
            bail!("config.test.method: selected fixed scenario requires {expected} or ALL");
        }
    }
    Ok(())
}
pub fn check_assets(
    config: &HttpConfig,
    request: &TestRequest,
    metadata: &Value,
    resource: &Value,
) -> Result<()> {
    let extension_test =
        config.tls_enabled || !["/ok", "/chunked", "/close"].contains(&request.path.as_str());
    if extension_test
        && (metadata["Config"]["Labels"]["io.protocol-target-lab.tls-scenarios"] != "1"
            || resource["Config"]["Labels"]["io.protocol-target-lab.tls-scenarios"] != "1")
    {
        bail!(
            "config.test: source and client require TLS/scenario assets; save configuration and restart explicitly"
        );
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
        for method in HTTP_METHODS.into_iter().chain(["ALL"]) {
            for path in ["/ok", "/chunked", "/close"] {
                assert!(
                    TestRequest {
                        method: method.into(),
                        path: path.into()
                    }
                    .validate_for(&ProtocolConfig::from(HttpConfig::default()))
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
                TestRequest {
                    method: method.into(),
                    path: path.into()
                }
                .validate_for(&ProtocolConfig::from(HttpConfig::default()))
                .is_err()
            );
        }
        assert!(
            serde_json::from_value::<TestRequest>(
                json!({"method":"GET","path":"/ok","host":"example.test"})
            )
            .is_err()
        );
    }
}
