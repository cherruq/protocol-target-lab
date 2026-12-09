pub mod workspace;
use reqwest::{
    Client, Method, Url,
    header::{HeaderMap, HeaderName, HeaderValue},
};
use serde::{Deserialize, Serialize};
use std::{error::Error, time::Duration};
use tokio::time::Instant;

pub const MAX_BODY: usize = 256 * 1024;
const MAX_URL: usize = 8 * 1024;
const MAX_HEADERS: usize = 64;
const MAX_HEADERS_BYTES: usize = 16 * 1024;
const MAX_PREVIEW: usize = 64 * 1024;
const MAX_COUNT: u16 = 100;
const MAX_INTERVAL: u32 = 60_000;
const MAX_TIMEOUT: u32 = 120_000;
pub const MAX_SUBMISSION_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    pub method: String,
    pub url: String,
    pub headers: Vec<Header>,
    pub body: String,
    pub timeout_ms: u32,
    pub count: u16,
    pub interval_ms: u32,
}

#[derive(Debug)]
pub struct InputError {
    pub field: &'static str,
    pub message: &'static str,
}

pub struct Request {
    method: Method,
    url: Url,
    headers: HeaderMap,
}

pub fn limits() -> serde_json::Value {
    serde_json::json!({
        "methods": crate::model::HTTP_METHODS, "url_bytes": MAX_URL, "body_bytes": MAX_BODY,
        "header_count": MAX_HEADERS, "header_bytes": MAX_HEADERS_BYTES,
        "max_count": MAX_COUNT, "max_interval_ms": MAX_INTERVAL, "max_timeout_ms": MAX_TIMEOUT,
        "submission_bytes": MAX_SUBMISSION_BYTES
    })
}

pub fn schema() -> serde_json::Value {
    serde_json::json!({
        "type":"object", "additionalProperties":false, "limits":limits(),
        "required":["method","url","headers","body","timeout_ms","count","interval_ms"],
        "properties":{
            "method":{"type":"string","enum":crate::model::HTTP_METHODS},
            "url":{"type":"string","format":"uri","maxUtf8Bytes":MAX_URL},
            "headers":{"type":"array","maxItems":MAX_HEADERS,"totalUtf8Bytes":MAX_HEADERS_BYTES,
                "items":{"type":"object","additionalProperties":false,"required":["name","value"],
                    "properties":{"name":{"type":"string"},"value":{"type":"string"}}}},
            "body":{"type":"string","maxUtf8Bytes":MAX_BODY},
            "timeout_ms":{"type":"integer","minimum":1,"maximum":MAX_TIMEOUT},
            "count":{"type":"integer","minimum":1,"maximum":MAX_COUNT},
            "interval_ms":{"type":"integer","minimum":0,"maximum":MAX_INTERVAL}
        }
    })
}

fn secret_header(name: &str) -> bool {
    [
        "authorization",
        "proxy-authorization",
        "cookie",
        "set-cookie",
    ]
    .iter()
    .any(|header| name.eq_ignore_ascii_case(header))
}

impl Form {
    fn remembered(&self) -> Self {
        let mut form = self.clone();
        for header in &mut form.headers {
            if secret_header(&header.name) {
                header.value.clear();
            }
        }
        form
    }

    pub fn validate(&self) -> Result<Request, InputError> {
        let invalid = |field, message| InputError { field, message };
        let method = Method::from_bytes(self.method.as_bytes())
            .ok()
            .filter(|method| crate::model::HTTP_METHODS.contains(&method.as_str()))
            .ok_or_else(|| invalid("method", "请选择支持的 HTTP 方法。"))?;
        let invalid_url = || {
            invalid(
                "url",
                "请输入完整的 HTTP/HTTPS URL，最多 8 KiB。凭据请使用请求头。",
            )
        };
        let (scheme, address) = self.url.split_once("://").ok_or_else(invalid_url)?;
        let authority = address.split(['/', '?']).next().unwrap_or_default();
        // The URL parser can infer a missing authority and strip raw whitespace.
        if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
            || self.url.len() > MAX_URL
            || self.url != self.url.trim()
            || self.url.bytes().any(|byte| byte <= b' ' || byte == 0x7f)
            || self.url.contains(['\\', '#'])
            || authority.is_empty()
            || authority.contains('@')
        {
            return Err(invalid_url());
        }
        let url = Url::parse(&self.url)
            .ok()
            .filter(|url| url.host_str().is_some())
            .ok_or_else(invalid_url)?;
        if self.body.len() > MAX_BODY {
            return Err(invalid("body", "请求正文不能超过 256 KiB。"));
        }
        if self.headers.len() > MAX_HEADERS
            || self
                .headers
                .iter()
                .map(|h| h.name.len() + h.value.len())
                .sum::<usize>()
                > MAX_HEADERS_BYTES
        {
            return Err(invalid(
                "headers",
                "请求头最多 64 项，名称和值合计不能超过 16 KiB。",
            ));
        }
        if !(1..=MAX_TIMEOUT).contains(&self.timeout_ms) {
            return Err(invalid("timeout_ms", "超时必须在 1 至 120000 毫秒之间。"));
        }
        if !(1..=MAX_COUNT).contains(&self.count) {
            return Err(invalid("count", "发送次数必须在 1 至 100 之间。"));
        }
        if self.interval_ms > MAX_INTERVAL {
            return Err(invalid("interval_ms", "间隔不能超过 60000 毫秒。"));
        }
        let mut headers = HeaderMap::new();
        for header in &self.headers {
            let name = HeaderName::from_bytes(header.name.as_bytes())
                .map_err(|_| invalid("headers", "请求头名称无效。"))?;
            if matches!(
                name.as_str(),
                "content-length" | "transfer-encoding" | "connection" | "trailer" | "upgrade"
            ) {
                return Err(invalid("headers", "请求分帧和连接控制由 HTTP 客户端处理。"));
            }
            let mut value = HeaderValue::from_str(&header.value)
                .map_err(|_| invalid("headers", "请求头的值无效。"))?;
            value.set_sensitive(secret_header(name.as_str()));
            headers.append(name, value);
        }
        Ok(Request {
            method,
            url,
            headers,
        })
    }
}

pub fn transport() -> Result<Client, reqwest::Error> {
    client_builder()?.build()
}

fn client_builder() -> Result<reqwest::ClientBuilder, reqwest::Error> {
    let lab = reqwest::Certificate::from_pem(include_bytes!("../../workers/tls/lab.crt"))?;
    Ok(Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .pool_max_idle_per_host(0)
        .add_root_certificate(lab))
}

#[derive(Clone, Serialize)]
pub struct AttemptError {
    pub kind: &'static str,
    pub message: &'static str,
}

impl AttemptError {
    fn from_request(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            return Self {
                kind: "timeout",
                message: "目标请求超时。",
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
                    kind: "tls",
                    message: "TLS 握手或证书验证失败。",
                };
            }
            cause = error.source();
        }
        if error.is_connect() {
            Self {
                kind: "connection",
                message: "无法连接目标。",
            }
        } else {
            Self {
                kind: "request",
                message: "发送请求或读取响应头失败。",
            }
        }
    }
}

#[derive(Clone, Serialize)]
pub struct Attempt {
    pub status_code: Option<u16>,
    pub elapsed_ms: u64,
    pub headers: Vec<Header>,
    pub headers_truncated: bool,
    pub body: String,
    pub body_encoding: &'static str,
    pub body_truncated: bool,
    pub error: Option<AttemptError>,
}

pub async fn execute(client: &Client, request: &Request, form: &Form) -> Attempt {
    let start = Instant::now();
    let mut result = Attempt {
        status_code: None,
        elapsed_ms: 0,
        headers: Vec::new(),
        headers_truncated: false,
        body: String::new(),
        body_encoding: "text",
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
                    "[已隐去]".into()
                } else {
                    String::from_utf8_lossy(value.as_bytes())
                };
                size += name.as_str().len() + value.len();
                if size > MAX_HEADERS_BYTES {
                    result.headers_truncated = true;
                    break;
                }
                result.headers.push(Header {
                    name: name.to_string(),
                    value: value.into_owned(),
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
                                kind: "timeout",
                                message: "读取响应正文超时。",
                            }
                        } else {
                            AttemptError {
                                kind: "response",
                                message: "读取响应正文失败。",
                            }
                        });
                        result.body_truncated = true;
                        break;
                    }
                }
            }
            match std::str::from_utf8(&body) {
                Ok(text) => result.body = text.into(),
                Err(error) if result.body_truncated && error.error_len().is_none() => {
                    result.body =
                        String::from_utf8_lossy(&body[..error.valid_up_to()]).into_owned();
                }
                Err(_) => {
                    use std::fmt::Write as _;
                    result.body_encoding = "hex";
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

const FORM_FILE: &str = "http-client-last-request.json";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedForm {
    version: u8,
    form: Form,
}

fn read_form(path: &std::path::Path) -> std::io::Result<Option<Form>> {
    use std::io::{Error, ErrorKind, Read};
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take((MAX_SUBMISSION_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_SUBMISSION_BYTES {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "saved HTTP form exceeded size limit",
        ));
    }
    let saved: SavedForm = serde_json::from_slice(&bytes).map_err(Error::other)?;
    if saved.version != 1 || saved.form.validate().is_err() {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid saved HTTP form",
        ));
    }
    Ok(Some(saved.form.remembered()))
}

// A directory sync error happens after the replacement is already visible.
fn save_form(
    path: &std::path::Path,
    form: Form,
    sync_directory: impl FnOnce(&std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<bool> {
    use std::{
        fs::{File, OpenOptions},
        io::Write,
        os::unix::fs::OpenOptionsExt,
    };
    let parent = path
        .parent()
        .expect("HTTP form belongs to manager data directory");
    let directory = File::open(parent)?;
    let temporary = parent.join(format!(".http-client-{}.tmp", uuid::Uuid::new_v4()));
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temporary)?;
    let written = (|| {
        serde_json::to_writer(&mut output, &SavedForm { version: 1, form })?;
        output.write_all(b"\n")?;
        output.sync_all()?;
        std::fs::rename(&temporary, path)
    })();
    if let Err(error) = written {
        let _ = std::fs::remove_file(temporary);
        return Err(error);
    }
    Ok(sync_directory(&directory).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    pub(super) fn form(url: String) -> Form {
        Form {
            method: "GET".into(),
            url,
            headers: vec![],
            body: String::new(),
            timeout_ms: 1000,
            count: 1,
            interval_ms: 0,
        }
    }

    #[test]
    fn requires_an_explicit_http_authority() {
        for invalid in [
            "http:localhost/path",
            "http:/localhost/path",
            "http:/localhost/path://name",
            "http:///localhost/path",
            "http://local\thost/path",
            "http://localhost/a b",
            "http://localhost\\path",
            "http://@localhost/path",
            "http://localhost/path#",
        ] {
            assert_eq!(
                form(invalid.into()).validate().err().unwrap().field,
                "url",
                "{invalid}"
            );
        }
        for valid in ["HTTP://localhost", "https://[::1]:8443/a%20b?user=a@b"] {
            assert!(form(valid.into()).validate().is_ok(), "{valid}");
        }
    }

    #[test]
    fn input_size_is_decoded_utf8_and_envelope_fits() {
        let mut good = form(format!("http://localhost/{}", "u".repeat(MAX_URL - 17)));
        good.body = "\u{1}".repeat(MAX_BODY);
        good.headers = vec![Header {
            name: "X-Data".into(),
            value: "\t".repeat(MAX_HEADERS_BYTES - 6),
        }];
        let bytes = serde_json::to_vec(&good).unwrap();
        assert!(bytes.len() > 512 * 1024 && bytes.len() < MAX_SUBMISSION_BYTES);
        let good = serde_json::from_slice::<Form>(&bytes).unwrap();
        assert!(good.validate().is_ok());
        for (field, bad) in [
            (
                "url",
                Form {
                    url: format!("{}x", good.url),
                    ..good.clone()
                },
            ),
            (
                "headers",
                Form {
                    headers: vec![Header {
                        name: "Content-Length".into(),
                        value: "0".into(),
                    }],
                    ..good.clone()
                },
            ),
            (
                "body",
                Form {
                    body: format!("{}x", good.body),
                    ..good.clone()
                },
            ),
            (
                "timeout_ms",
                Form {
                    timeout_ms: 0,
                    ..good.clone()
                },
            ),
            (
                "count",
                Form {
                    count: MAX_COUNT + 1,
                    ..good.clone()
                },
            ),
            (
                "interval_ms",
                Form {
                    interval_ms: MAX_INTERVAL + 1,
                    ..good.clone()
                },
            ),
        ] {
            assert_eq!(bad.validate().err().unwrap().field, field);
        }
    }

    #[tokio::test]
    async fn encoded_body_limit_overrides_the_management_default() {
        use axum::{Json, Router, extract::DefaultBodyLimit, routing::post};
        let route = post(|Json(form): Json<Form>| async move {
            assert!(form.validate().is_ok());
        })
        .layer(DefaultBodyLimit::max(MAX_SUBMISSION_BYTES));
        let app = Router::new()
            .route("/", route)
            .layer(DefaultBodyLimit::max(512 * 1024));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = transport().unwrap();
        let mut input = form(url.clone());
        input.body = "\u{1}".repeat(MAX_BODY);
        assert!(
            client
                .post(&url)
                .json(&input)
                .send()
                .await
                .unwrap()
                .status()
                .is_success()
        );
        input.body = "\u{1}".repeat(MAX_BODY * 2);
        assert_eq!(
            client.post(url).json(&input).send().await.unwrap().status(),
            413
        );
        server.abort();
    }

    #[tokio::test]
    async fn verifies_lab_tls_and_rejects_unmatched_names() {
        use std::process::Stdio;
        use tokio::io::{AsyncBufReadExt, BufReader};
        let fixture = r#"
import http.server, ssl, sys

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'tls-ok')

server = http.server.HTTPServer(('127.0.0.1', 0), Handler)
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
ctx.load_cert_chain(sys.argv[1], sys.argv[2])
server.socket = ctx.wrap_socket(server.socket, server_side=True)
print(server.server_port, flush=True)
server.serve_forever()
"#;
        let mut server = tokio::process::Command::new("python3")
            .args([
                "-c",
                fixture,
                concat!(env!("CARGO_MANIFEST_DIR"), "/workers/tls/lab.crt"),
                concat!(env!("CARGO_MANIFEST_DIR"), "/workers/tls/lab.key"),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut line = String::new();
        tokio::time::timeout(
            Duration::from_secs(5),
            BufReader::new(server.stdout.take().unwrap()).read_line(&mut line),
        )
        .await
        .unwrap()
        .unwrap();
        let port: u16 = line.trim().parse().unwrap();
        let good = form(format!("https://127.0.0.1:{port}/"));
        assert_eq!(
            execute(&transport().unwrap(), &good.validate().unwrap(), &good)
                .await
                .body,
            "tls-ok"
        );
        let bad = form(format!("https://unmatched.invalid:{port}/"));
        let local = client_builder()
            .unwrap()
            .resolve("unmatched.invalid", ([127, 0, 0, 1], port).into())
            .build()
            .unwrap();
        assert_eq!(
            execute(&local, &bad.validate().unwrap(), &bad)
                .await
                .error
                .unwrap()
                .kind,
            "tls"
        );
        server.kill().await.unwrap();
    }

    #[tokio::test]
    async fn sends_exact_form_and_returns_redirect_without_following() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let target = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut got = Vec::new();
            loop {
                let mut chunk = [0; 4096];
                let size = stream.read(&mut chunk).await.unwrap();
                assert!(size > 0);
                got.extend_from_slice(&chunk[..size]);
                if got.ends_with(b"hello=world") {
                    break;
                }
            }
            let got = String::from_utf8(got).unwrap();
            assert!(got.starts_with("POST /hello?q=exact HTTP/1.1\r\n"));
            assert!(got.to_ascii_lowercase().contains("x-tag: test"));
            stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: /again\r\nContent-Length: 2\r\nSet-Cookie: secret\r\n\r\nOK").await.unwrap();
            assert!(
                tokio::time::timeout(Duration::from_millis(100), listener.accept())
                    .await
                    .is_err()
            );
        });
        let mut input = form(format!("http://{addr}/hello?q=exact"));
        input.method = "POST".into();
        input.body = "hello=world".into();
        input.headers.push(Header {
            name: "X-Tag".into(),
            value: "test".into(),
        });
        let response = execute(&transport().unwrap(), &input.validate().unwrap(), &input).await;
        assert_eq!(response.status_code, Some(302));
        assert_eq!(response.body, "OK");
        assert_eq!(
            response
                .headers
                .iter()
                .find(|h| h.name == "set-cookie")
                .unwrap()
                .value,
            "[已隐去]"
        );
        target.await.unwrap();
    }

    #[tokio::test]
    async fn captures_binary_http_error_with_bound_and_reports_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let target = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(stream.read_u8().await.unwrap());
            }
            stream
                .write_all(b"HTTP/1.1 500 Error\r\nContent-Length: 100000\r\n\r\n")
                .await
                .unwrap();
            let _ = stream.write_all(&vec![0xff; 100000]).await;
            drop(stream);
            let (_slow, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_millis(250)).await;
        });
        let client = transport().unwrap();
        let mut input = form(format!("http://{addr}"));
        let detail = execute(&client, &input.validate().unwrap(), &input).await;
        assert_eq!(detail.status_code, Some(500));
        assert_eq!(detail.body_encoding, "hex");
        assert_eq!(detail.body.len(), MAX_PREVIEW);
        assert!(detail.body_truncated);
        input.timeout_ms = 50;
        let slow = execute(&client, &input.validate().unwrap(), &input).await;
        assert_eq!(slow.error.unwrap().kind, "timeout");
        target.await.unwrap();
    }
}
