use super::config::HttpConfig;
use crate::docker::{command, container_id, matches, owned, running};
use crate::model::ProtocolConfig;
use anyhow::{Context, Result, bail};
use serde_json::Value;
pub fn service_args(config: &HttpConfig, immutable_image: String, args: &mut Vec<String>) {
    args.extend([
        immutable_image,
        "--bind-ip".into(),
        config.bind_ip.clone(),
        "--port".into(),
        config.port.to_string(),
    ]);
    args.extend(worker_args(config));
}
pub fn worker_args(config: &HttpConfig) -> Vec<String> {
    let mut args = vec![
        "--response-length".into(),
        config.response_length.to_string(),
        "--response-mode".into(),
        config.response_mode.as_str().into(),
    ];
    if config.tls_enabled {
        args.push("--tls".into());
    }
    args
}

pub async fn probe(
    config: &HttpConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    if config.tls_enabled {
        return probe_tls(config, deployment, instance, source_id).await;
    }
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(std::time::Duration::from_secs(2))
        .build()?;
    let response = client
        .get(format!("http://{}:{}/ok", config.probe_ip(), config.port))
        .send()
        .await?;
    if response.status() != 200 {
        bail!("HTTP /ok did not return 200");
    }
    let body = response.bytes().await?;
    if body.len() != config.response_length as usize {
        bail!("HTTP /ok response length did not match configuration");
    }
    if let Some(expected) = config.expected_body()
        && body.as_ref() != expected
    {
        bail!("HTTP /ok fixed response content did not match configuration");
    }
    Ok(())
}

async fn probe_tls(
    config: &HttpConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    let before = owned(deployment, Some(instance)).await?;
    if before.len() != 1
        || container_id(&before[0])? != source_id
        || !running(&before[0])
        || !matches(&before[0], &ProtocolConfig::Http(config.clone()))
    {
        bail!("HTTP readiness source changed");
    }
    let mut args = vec![
        "exec".into(),
        source_id.into(),
        "python3".into(),
        "/opt/protocol-target-lab/client.py".into(),
        "--host".into(),
        config.probe_ip().into(),
        "--port".into(),
        config.port.to_string(),
    ];
    args.extend(worker_args(config));
    args.push("--health".into());
    let output = tokio::time::timeout(std::time::Duration::from_secs(3), command(&args))
        .await
        .context("HTTP readiness timed out")??;
    let report: Value = serde_json::from_str(output.trim()).context("HTTP health output")?;
    if report["passed"] != true {
        bail!("HTTP readiness did not verify actual response");
    }
    let after = owned(deployment, Some(instance)).await?;
    if after.len() != 1
        || container_id(&after[0])? != source_id
        || !running(&after[0])
        || !matches(&after[0], &ProtocolConfig::Http(config.clone()))
        || before[0]["State"]["Pid"] != after[0]["State"]["Pid"]
        || before[0]["State"]["StartedAt"] != after[0]["State"]["StartedAt"]
    {
        bail!("HTTP readiness source changed during observation");
    }
    Ok(())
}
pub async fn check_port(config: &HttpConfig) -> Result<()> {
    let socket =
        std::net::TcpListener::bind((config.bind_ip.as_str(), config.port)).with_context(|| {
            format!(
                "config.bind_ip/config.port: {}:{} is unavailable",
                config.bind_ip, config.port
            )
        })?;
    drop(socket);
    Ok(())
}

// The common configuration fingerprint is sufficient for this service.
pub fn matches_resource(_: &HttpConfig, _: &Value) -> bool {
    true
}

pub async fn check_candidate(config: &HttpConfig, own: Option<&ProtocolConfig>) -> Result<()> {
    let previous = match own {
        Some(ProtocolConfig::Http(value)) => Some(value),
        _ => None,
    };
    preflight(config, previous).await
}

pub async fn preflight(config: &HttpConfig, own: Option<&HttpConfig>) -> Result<()> {
    let address_check = std::net::TcpListener::bind((config.bind_ip.as_str(), 0))
        .context("config.bind_ip: address is not available on this host")?;
    drop(address_check);
    let overlap = own.is_some_and(|current| {
        current.port == config.port
            && (current.bind_ip == config.bind_ip
                || current.bind_ip == "0.0.0.0"
                || config.bind_ip == "0.0.0.0")
    });
    if !overlap {
        return check_port(config).await;
    }
    let own = own.context("owned HTTP endpoint missing")?;
    for line in std::fs::read_to_string("/proc/net/tcp")?.lines().skip(1) {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 4 || fields[3] != "0A" {
            continue;
        }
        let Some((address, port)) = fields[1].split_once(':') else {
            continue;
        };
        let port = u16::from_str_radix(port, 16)?;
        if port != config.port {
            continue;
        }
        let ip =
            std::net::Ipv4Addr::from(u32::from_str_radix(address, 16)?.to_le_bytes()).to_string();
        if ip == own.bind_ip && port == own.port {
            continue;
        }
        if config.bind_ip == "0.0.0.0" || ip == "0.0.0.0" || ip == config.bind_ip {
            bail!("config.port: another listener conflicts with requested endpoint");
        }
    }
    let tcp6 = match std::fs::read_to_string("/proc/net/tcp6") {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).context("cannot inspect IPv6 listeners"),
    };
    for line in tcp6.lines().skip(1) {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 4 || fields[3] != "0A" {
            continue;
        }
        if let Some((address, port)) = fields[1].split_once(':')
            && address == "00000000000000000000000000000000"
            && u16::from_str_radix(port, 16)? == config.port
        {
            bail!("config.port: wildcard IPv6 listener may conflict");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_worker_arguments_use_only_current_response_fields() {
        let config = HttpConfig {
            response_length: 128,
            response_mode: super::super::config::ResponseMode::Random,
            tls_enabled: true,
            ..HttpConfig::default()
        };
        assert_eq!(
            worker_args(&config),
            [
                "--response-length",
                "128",
                "--response-mode",
                "random",
                "--tls"
            ]
        );
    }
}
