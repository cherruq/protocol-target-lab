use reqwest::{
    Method, Url,
    header::{HeaderMap, HeaderName, HeaderValue},
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
pub const MAX_BODY: usize = 256 * 1024;
pub const MAX_URL: usize = 8 * 1024;
pub const MAX_HEADERS: usize = 64;
pub const MAX_HEADERS_BYTES: usize = 16 * 1024;
pub const MAX_COUNT: u16 = 100;
pub const MAX_INTERVAL: u32 = 60_000;
pub const MAX_TIMEOUT: u32 = 120_000;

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

#[cfg_attr(not(test), allow(dead_code))]
pub struct Request {
    pub method: Method,
    pub url: Url,
    pub headers: HeaderMap,
}

pub fn secret_header(name: &str) -> bool {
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
    pub fn validate(&self) -> Result<Request, InputError> {
        let invalid = |field, message| InputError { field, message };
        let method = Method::from_bytes(self.method.as_bytes())
            .ok()
            .filter(|method| HTTP_METHODS.contains(&method.as_str()))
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

#[derive(Clone, Deserialize, Serialize)]
pub struct AttemptError {
    pub kind: Cow<'static, str>,
    pub message: Cow<'static, str>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Attempt {
    pub status_code: Option<u16>,
    pub elapsed_ms: u64,
    pub headers: Vec<Header>,
    pub headers_truncated: bool,
    pub body: String,
    pub body_encoding: Cow<'static, str>,
    pub body_truncated: bool,
    pub error: Option<AttemptError>,
}

pub const HTTP_METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];
