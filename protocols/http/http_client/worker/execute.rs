use super::request::*;
use reqwest::Client;
use std::{error::Error, time::Duration};
use tokio::time::Instant;
pub const MAX_PREVIEW: usize = 64 * 1024;
pub fn transport() -> Result<Client, reqwest::Error> {
    client_builder()?.build()
}

pub fn client_builder() -> Result<reqwest::ClientBuilder, reqwest::Error> {
    let lab = reqwest::Certificate::from_pem(include_bytes!("../../../../shared/tls/lab.crt"))?;
    Ok(Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .pool_max_idle_per_host(0)
        .add_root_certificate(lab))
}

impl AttemptError {
    fn from_request(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            return Self {
                kind: "timeout".into(),
                message: "目标请求超时。".into(),
            };
        }
        let mut cause = error.source();
        while let Some(error) = cause {
            let text = error.to_string().to_ascii_lowercase();
            if [
                "invalid peer certificate",
                "certificate",
                "tls",
                "handshake",
            ]
            .iter()
            .any(|marker| text.contains(marker))
            {
                return Self {
                    kind: "tls".into(),
                    message: "TLS 握手或证书验证失败。".into(),
                };
            }
            cause = error.source();
        }
        if error.is_connect() {
            Self {
                kind: "connection".into(),
                message: "无法连接目标。".into(),
            }
        } else {
            Self {
                kind: "request".into(),
                message: "发送请求或读取响应头失败。".into(),
            }
        }
    }
}

fn redact_echo(bytes: &mut [u8], request: &Request) {
    for (_, value) in request
        .headers
        .iter()
        .filter(|(_, value)| value.is_sensitive())
    {
        let secret = value.as_bytes();
        if secret.is_empty() || secret.len() > bytes.len() {
            continue;
        }
        let mut offset = 0;
        while offset + secret.len() <= bytes.len() {
            if bytes[offset..].starts_with(secret) {
                bytes[offset..offset + secret.len()].fill(b'*');
                offset += secret.len();
            } else {
                offset += 1;
            }
        }
    }
}

pub async fn execute(client: &Client, request: &Request, form: &Form) -> Attempt {
    let start = Instant::now();
    let mut result = Attempt {
        status_code: None,
        elapsed_ms: 0,
        headers: Vec::new(),
        headers_truncated: false,
        body: String::new(),
        body_encoding: "text".into(),
        body_truncated: false,
        error: None,
    };
    let mut outgoing = client
        .request(request.method.clone(), request.url.clone())
        .headers(request.headers.clone())
        .timeout(Duration::from_millis(form.timeout_ms.into()));
    if !form.body.is_empty() {
        outgoing = outgoing.body(form.body.clone());
    }
    match outgoing.send().await {
        Ok(mut response) => {
            result.status_code = Some(response.status().as_u16());
            let mut size = 0;
            for (name, value) in response.headers() {
                let value = if secret_header(name.as_str()) {
                    "[已隐去]".to_owned()
                } else {
                    let mut bytes = value.as_bytes().to_vec();
                    redact_echo(&mut bytes, request);
                    String::from_utf8_lossy(&bytes).into_owned()
                };
                size += name.as_str().len() + value.len();
                if size > MAX_HEADERS_BYTES {
                    result.headers_truncated = true;
                    break;
                }
                result.headers.push(Header {
                    name: name.to_string(),
                    value,
                });
            }

            let declared = response.content_length();
            let mut body = Vec::new();
            loop {
                match response.chunk().await {
                    Ok(Some(chunk)) => {
                        let take = chunk.len().min(MAX_PREVIEW - body.len());
                        body.extend_from_slice(&chunk[..take]);
                        if body.len() == MAX_PREVIEW {
                            result.body_truncated = take < chunk.len()
                                || declared.is_none_or(|bytes| bytes > MAX_PREVIEW as u64);
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        result.error = Some(if error.is_timeout() {
                            AttemptError {
                                kind: "timeout".into(),
                                message: "读取响应正文超时。".into(),
                            }
                        } else {
                            AttemptError {
                                kind: "response".into(),
                                message: "读取响应正文失败。".into(),
                            }
                        });
                        result.body_truncated = true;
                        break;
                    }
                }
            }
            redact_echo(&mut body, request);
            match std::str::from_utf8(&body) {
                Ok(text) => result.body = text.into(),
                Err(error) if result.body_truncated && error.error_len().is_none() => {
                    result.body =
                        String::from_utf8_lossy(&body[..error.valid_up_to()]).into_owned();
                }
                Err(_) => {
                    use std::fmt::Write as _;
                    result.body_encoding = "hex".into();
                    result.body_truncated |= body.len() > MAX_PREVIEW / 2;
                    for byte in body.iter().take(MAX_PREVIEW / 2) {
                        let _ = write!(result.body, "{byte:02x}");
                    }
                }
            }
        }
        Err(error) => result.error = Some(AttemptError::from_request(error)),
    }
    result.elapsed_ms = start.elapsed().as_millis() as u64;
    result
}
