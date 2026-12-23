use super::config::Dlt645Config;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub fn service_args(
    config: &Dlt645Config,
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

pub fn matches_resource(_: &Dlt645Config, value: &Value) -> bool {
    value["HostConfig"]["NetworkMode"] == "host"
        && value["Config"]["Labels"]["io.protocol-target-lab.dlt645-response-schema"] == "1"
        && value["Config"]["Labels"]["io.protocol-target-lab.dlt645-client-schema"] == "1"
}

fn request(address: &[u8; 6], control: u8, data: &[u8]) -> Vec<u8> {
    let mut raw = vec![0x68];
    raw.extend_from_slice(address);
    raw.extend_from_slice(&[0x68, control, data.len() as u8]);
    raw.extend(data.iter().map(|v| v.wrapping_add(0x33)));
    let cs = raw.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    raw.extend_from_slice(&[cs, 0x16]);
    raw
}

fn valid_bcd(data: &[u8]) -> bool {
    data.iter().all(|b| b >> 4 <= 9 && b & 15 <= 9)
}

fn decode(raw: &[u8]) -> Result<([u8; 6], u8, Vec<u8>)> {
    if raw.len() < 12
        || raw[0] != 0x68
        || raw[7] != 0x68
        || raw.len() != 12 + raw[9] as usize
        || raw[raw.len() - 1] != 0x16
        || raw[..raw.len() - 2]
            .iter()
            .fold(0u8, |sum, byte| sum.wrapping_add(*byte))
            != raw[raw.len() - 2]
    {
        bail!("DL/T645 reply has invalid length, header, checksum or terminator");
    }
    let address: [u8; 6] = raw[1..7].try_into()?;
    if !valid_bcd(&address) || address == [0x99; 6] {
        bail!("DL/T645 reply has invalid meter address");
    }
    Ok((
        address,
        raw[8],
        raw[10..raw.len() - 2]
            .iter()
            .map(|b| b.wrapping_sub(0x33))
            .collect(),
    ))
}

async fn frame(stream: &mut tokio::net::TcpStream) -> Result<Vec<u8>> {
    let mut first = [0u8; 1];
    let mut count = 0;
    loop {
        stream.read_exact(&mut first).await?;
        if first[0] == 0x68 {
            break;
        }
        count += 1;
        if first[0] != 0xfe || count > 4096 {
            bail!("DL/T645 reply has unexpected prefix");
        }
    }
    let mut raw = vec![0; 10];
    raw[0] = 0x68;
    stream.read_exact(&mut raw[1..]).await?;
    let size = 12 + raw[9] as usize;
    raw.resize(size, 0);
    stream.read_exact(&mut raw[10..]).await?;
    Ok(raw)
}

pub async fn probe(config: &Dlt645Config) -> Result<()> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    tokio::time::timeout_at(deadline, probe_inner(config))
        .await
        .map_err(|_| anyhow::anyhow!("DL/T645 readiness exceeded absolute 3-second deadline"))??;
    if tokio::time::Instant::now() >= deadline {
        bail!("DL/T645 readiness exceeded absolute 3-second deadline");
    }
    Ok(())
}

async fn probe_inner(config: &Dlt645Config) -> Result<()> {
    let mut stream = tokio::net::TcpStream::connect((config.probe_ip(), config.port)).await?;
    stream.write_all(&request(&[0xaa; 6], 0x13, &[])).await?;
    let (addr, control, data) = decode(&frame(&mut stream).await?)?;
    if control != 0x93 || data.as_slice() != addr {
        bail!("DL/T645 READ_ADDRESS did not return matching actual current address");
    }
    let di = 0x00010000u32.to_le_bytes();
    stream.write_all(&request(&addr, 0x11, &di)).await?;
    let (reply_addr, control, data) = decode(&frame(&mut stream).await?)?;
    if reply_addr != addr
        || control != 0x91
        || data.len() != 8
        || data[..4] != di
        || !valid_bcd(&data[4..])
    {
        bail!("DL/T645 READ_DATA did not return current-address energy DI/BCD payload");
    }
    stream.shutdown().await?;
    let mut trailing = [0u8; 1];
    if stream.read(&mut trailing).await? != 0 {
        bail!("DL/T645 sent unexpected data after readiness requests");
    }
    Ok(())
}

async fn check_port(config: &Dlt645Config) -> Result<()> {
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

pub async fn preflight(config: &Dlt645Config, own: Option<&Dlt645Config>) -> Result<()> {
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
    let own = own.context("owned DL/T645 endpoint missing")?;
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
    fn fixed_reference_frames_validate_real_checksum_and_modulo() {
        let bytes = |s: &str| {
            (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            request(&[0xaa; 6], 0x13, &[]),
            bytes("68aaaaaaaaaaaa681300df16")
        );
        assert_eq!(
            request(&[1, 0, 0, 0, 0, 0], 0x11, &0x00010000u32.to_le_bytes()),
            bytes("6801000000000068110433333433b316")
        );
        let mut raw = bytes("6801000000000068910833333433ab8967451716");
        let (addr, control, data) = decode(&raw).unwrap();
        assert_eq!(addr, [1, 0, 0, 0, 0, 0]);
        assert_eq!(control, 0x91);
        assert_eq!(data, [0, 0, 1, 0, 0x78, 0x56, 0x34, 0x12]);
        raw[18] ^= 1;
        assert!(decode(&raw).is_err());
        let wrapped = request(&[1, 0, 0, 0, 0, 0], 0x91, &[0xe3, 0xff]);
        assert_eq!(decode(&wrapped).unwrap().2, [0xe3, 0xff]);
        assert_eq!(wrapped[10], 0x16);
    }
}
