use super::config::TelnetConfig;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub fn service_args(
    config: &TelnetConfig,
    immutable_image: String,
    args: &mut Vec<String>,
) -> Result<()> {
    args.extend([
        immutable_image,
        "--config-json".into(),
        serde_json::to_string(config)?,
    ]);
    Ok(())
}

pub fn matches_resource(_: &TelnetConfig, value: &Value) -> bool {
    value["HostConfig"]["NetworkMode"] == "host"
        && value["Config"]["Labels"]["io.protocol-target-lab.telnet-response-schema"] == "1"
        && value["Config"]["Labels"]["io.protocol-target-lab.telnet-client-schema"] == "1"
        && value["Config"]["Labels"]["io.protocol-target-lab.telnetlib3-version"] == "4.0.3"
}

/// A minimal read-only Telnet client for readiness. Refuse optional features;
/// the disposable client separately exercises native option callbacks.
struct Reader {
    total: usize,
}

impl Reader {
    async fn byte(&mut self, socket: &mut tokio::net::TcpStream) -> Result<u8> {
        self.total += 1;
        if self.total > 8192 {
            bail!("Telnet readiness exceeded the wire byte budget");
        }
        Ok(socket.read_u8().await?)
    }

    async fn line(&mut self, socket: &mut tokio::net::TcpStream) -> Result<Vec<u8>> {
        let mut data = vec![];
        loop {
            let byte = self.byte(socket).await?;
            if byte == 255 {
                let command = self.byte(socket).await?;
                match command {
                    255 => data.push(255),
                    251..=254 => {
                        let option = self.byte(socket).await?;
                        if command == 251 {
                            socket.write_all(&[255, 254, option]).await?;
                        }
                        if command == 253 {
                            socket.write_all(&[255, 252, option]).await?;
                        }
                    }
                    250 => loop {
                        if self.byte(socket).await? == 255 {
                            let next = self.byte(socket).await?;
                            if next == 240 {
                                break;
                            }
                            if next != 255 {
                                bail!("Telnet malformed subnegotiation");
                            }
                        }
                    },
                    240 => bail!("Telnet unexpected subnegotiation terminator"),
                    _ => {}
                }
            } else {
                data.push(byte);
            }
            if data.len() > 1024 {
                bail!("Telnet readiness line exceeded 1024 bytes");
            }
            if data.ends_with(b"\r\n") {
                data.truncate(data.len() - 2);
                return Ok(data);
            }
        }
    }
}

pub async fn probe(config: &TelnetConfig) -> Result<()> {
    tokio::time::timeout(std::time::Duration::from_secs(4), async {
        let mut socket = tokio::net::TcpStream::connect((config.probe_ip(), config.port)).await?;
        let mut reader = Reader { total: 0 };
        let welcome = reader.line(&mut socket).await?;
        if welcome != format!("PLAB TELNET {}", config.banner).as_bytes() {
            bail!("Telnet welcome does not match applied banner");
        }
        let token = format!(
            "plab-h-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..12]
        );
        socket
            .write_all(format!("ECHO {token}\r\n").as_bytes())
            .await?;
        if reader.line(&mut socket).await? != token.as_bytes() {
            bail!("Telnet experiment ECHO did not return the requested data");
        }
        socket.write_all(b"CLOSE\r\n").await?;
        socket.shutdown().await?;
        let mut closing = vec![];
        socket.take(257).read_to_end(&mut closing).await?;
        if closing.len() > 256 {
            bail!("Telnet unexpected data while closing readiness connection");
        }
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("Telnet readiness timed out")?
}

async fn check_port(config: &TelnetConfig) -> Result<()> {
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

pub async fn preflight(config: &TelnetConfig, own: Option<&TelnetConfig>) -> Result<()> {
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
    let own = own.context("owned Telnet endpoint missing")?;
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
    use serde_json::json;

    #[test]
    fn resource_matching_requires_host_network_and_telnet_schema_labels() {
        let config = TelnetConfig::default();
        let valid = json!({
            "HostConfig": {"NetworkMode": "host"},
            "Config": {
                "Labels": {
                    "io.protocol-target-lab.telnet-response-schema": "1",
                    "io.protocol-target-lab.telnet-client-schema": "1",
                    "io.protocol-target-lab.telnetlib3-version": "4.0.3"
                }
            }
        });
        assert!(matches_resource(&config, &valid));

        let mut bridge = valid.clone();
        bridge["HostConfig"]["NetworkMode"] = json!("bridge");
        assert!(!matches_resource(&config, &bridge));

        let mut wrong_version = valid.clone();
        wrong_version["Config"]["Labels"]["io.protocol-target-lab.telnetlib3-version"] =
            json!("4.0.2");
        assert!(!matches_resource(&config, &wrong_version));
    }
}
