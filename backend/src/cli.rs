use reqwest::{Client, Method, Url};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    time::Duration,
};

pub const HELP: &str = r#"Protocol Target Lab CLI (JSON output for management requests)

  plabctl [--url http://127.0.0.1:18000] [--timeout 120] [--json] COMMAND
  health | protocols | environment | assets list
  describe ROLE_ID | schema ROLE_ID
  invoke ROLE_ID --input FILE|-
  logs ROLE_ID [--follow]

Local administration: start | stop-all | status | assets import DIRECTORY | --version
"#;

const LIMIT: usize = 8 * 1024 * 1024;
type Result<T> = std::result::Result<T, Failure>;

#[derive(Debug)]
struct Failure {
    exit: i32,
    code: &'static str,
    message: String,
    data: Value,
}
impl Failure {
    fn new(exit: i32, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            exit,
            code,
            message: message.into(),
            data: Value::Null,
        }
    }
    fn usage(message: impl Into<String>) -> Self {
        Self::new(2, "invalid_arguments", message)
    }
    fn transport(error: impl std::fmt::Display) -> Self {
        Self::new(3, "transport_error", error.to_string())
    }
    fn reply(message: impl Into<String>) -> Self {
        Self::new(3, "invalid_reply", message)
    }
    fn with_data(mut self, data: Value) -> Self {
        self.data = data;
        self
    }
}
#[derive(Debug)]
enum Command {
    Get(&'static str, &'static str),
    Describe(String),
    Schema(String),
    Invoke(String, String),
    Logs(String, bool),
}

impl Command {
    fn name(&self) -> &'static str {
        match self {
            Self::Get(name, _) => name,
            Self::Describe(_) => "describe",
            Self::Schema(_) => "schema",
            Self::Invoke(..) => "invoke",
            Self::Logs(..) => "logs",
        }
    }
}

struct Options {
    url: Url,
    timeout: u64,
    command: Command,
}

const VALUE_OPTIONS: &[&str] = &["--url", "--timeout", "--input"];
fn wants_help(args: &[String]) -> bool {
    if args.len() == 1 && args[0] == "help" {
        return true;
    }
    let mut tokens = args.iter();
    while let Some(token) = tokens.next() {
        if VALUE_OPTIONS.contains(&token.as_str()) {
            tokens.next();
        } else if matches!(token.as_str(), "--help" | "-h") {
            return true;
        }
    }
    false
}
fn valid_local_command(args: &[String]) -> bool {
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] | ["serve" | "stop-all" | "doctor" | "--version" | "-V" | "start" | "status"] => true,
        ["assets", "import", directory] => !directory.starts_with('-'),
        _ => false,
    }
}
fn is_api_command(args: &[String]) -> bool {
    if args
        .iter()
        .any(|a| matches!(a.as_str(), "--url" | "--timeout" | "--json"))
    {
        return true;
    }
    match args.first().map(String::as_str) {
        None | Some("serve" | "stop-all" | "doctor" | "--version" | "-V") => false,
        Some("start" | "status") if args.len() == 1 => false,
        Some("assets") if args.get(1).map(String::as_str) == Some("import") => false,
        _ => true,
    }
}

fn parse(args: &[String]) -> Result<Options> {
    let mut positional = Vec::new();
    let mut values = BTreeMap::new();
    let mut follow = false;
    let mut json_output = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            option if VALUE_OPTIONS.contains(&option) => {
                let value = iter
                    .next()
                    .ok_or_else(|| Failure::usage(format!("{option} requires a value")))?;
                if values.insert(option, value.as_str()).is_some() {
                    return Err(Failure::usage(format!("duplicate {option}")));
                }
            }
            "--json" if !json_output => json_output = true,
            "--follow" if !follow => follow = true,
            option if option.starts_with('-') => {
                return Err(Failure::usage(format!(
                    "unknown or duplicate option {option}"
                )));
            }
            item => positional.push(item),
        }
    }
    let url = values
        .remove("--url")
        .map(str::to_owned)
        .or_else(|| std::env::var("PLAB_URL").ok())
        .unwrap_or_else(|| "http://127.0.0.1:18000".into());
    let url = Url::parse(&url).map_err(|_| Failure::usage("--url must be an absolute HTTP URL"))?;
    if url.scheme() != "http"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Failure::usage(
            "--url must be http://HOST:PORT without credentials, path, query or fragment",
        ));
    }
    let timeout = values
        .remove("--timeout")
        .unwrap_or("120")
        .parse()
        .ok()
        .filter(|timeout| (1..=3600).contains(timeout))
        .ok_or_else(|| Failure::usage("--timeout must be an integer in 1..3600"))?;
    let role = |id: &str| {
        crate::protocols::published_module(id)
            .map(|module| module.entry.role_id.to_owned())
            .ok_or_else(|| Failure::usage(format!("unknown protocol role: {id}")))
    };
    let command = match positional.as_slice() {
        ["health"] => Command::Get("health", "/healthz"),
        ["protocols"] => Command::Get("protocols", "/api/protocols"),
        ["environment"] => Command::Get("environment", "/api/environment"),
        ["assets"] | ["assets", "list"] => Command::Get("assets.list", "/api/assets"),
        ["describe", id] => Command::Describe(role(id)?),
        ["schema", id] => Command::Schema(role(id)?),
        ["invoke", id] => Command::Invoke(
            role(id)?,
            values
                .remove("--input")
                .ok_or_else(|| Failure::usage("invoke requires --input FILE"))?
                .into(),
        ),
        ["logs", id]
            if crate::protocols::published_module(id).is_some_and(|m| m.logs.is_some()) =>
        {
            Command::Logs(role(id)?, follow)
        }
        _ => return Err(Failure::usage("unknown command; use plabctl --help")),
    };
    if !values.is_empty() || (follow && !matches!(command, Command::Logs(..))) {
        return Err(Failure::usage("options do not apply to this command"));
    }
    Ok(Options {
        url,
        timeout,
        command,
    })
}

fn emit(value: &Value) -> Result<()> {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, value).map_err(Failure::transport)?;
    out.write_all(b"\n")
        .and_then(|_| out.flush())
        .map_err(Failure::transport)
}
struct Api {
    base: Url,
    client: Client,
    timeout: Duration,
}

impl Api {
    async fn response(
        &self,
        method: Method,
        path: &str,
        data: Option<Vec<u8>>,
    ) -> Result<reqwest::Response> {
        let mut request = self
            .client
            .request(method, self.base.join(path).map_err(Failure::transport)?);
        if let Some(data) = data {
            request = request
                .header("Content-Type", "application/json")
                .body(data);
        }
        tokio::time::timeout(self.timeout, request.send())
            .await
            .map_err(|_| {
                Failure::transport(format!(
                    "API request timed out after {} seconds",
                    self.timeout.as_secs()
                ))
            })?
            .map_err(Failure::transport)
    }
    async fn request(&self, method: Method, path: &str, data: Option<Vec<u8>>) -> Result<Value> {
        tokio::time::timeout(self.timeout, self.request_json(method, path, data))
            .await
            .map_err(|_| {
                Failure::transport(format!(
                    "API response timed out after {} seconds",
                    self.timeout.as_secs()
                ))
            })?
    }
    async fn request_json(
        &self,
        method: Method,
        path: &str,
        data: Option<Vec<u8>>,
    ) -> Result<Value> {
        let mut response = self.response(method, path, data).await?;
        let status = response.status();
        let mut bytes = vec![];
        while let Some(chunk) = response.chunk().await.map_err(Failure::transport)? {
            if bytes.len() + chunk.len() > LIMIT {
                return Err(Failure::reply("API response exceeded 8 MiB"));
            }
            bytes.extend_from_slice(&chunk);
        }
        if !status.is_success() {
            let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let message = value["message"]
                .as_str()
                .or_else(|| value["error"]["message"].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("API returned HTTP {}", status.as_u16()));
            return Err(Failure::new(4, "api_rejected", message)
                .with_data(json!({"http_status":status.as_u16(),"response":value})));
        }
        serde_json::from_slice(&bytes).map_err(|_| Failure::reply("API did not return valid JSON"))
    }
    async fn get(&self, path: &str) -> Result<Value> {
        self.request(Method::GET, path, None).await
    }
    async fn logs(&self, role_id: &str) -> Result<Value> {
        let path = format!("/api/roles/{role_id}/logs");
        let mut response = self.response(Method::GET, &path, None).await?;
        if !response.status().is_success() {
            return Err(Failure::new(
                4,
                "api_rejected",
                format!("logs API returned HTTP {}", response.status().as_u16()),
            ));
        }
        let mut buffer = vec![];
        let mut previous = None;
        while let Some(chunk) = response.chunk().await.map_err(Failure::transport)? {
            buffer.extend_from_slice(&chunk);
            if buffer.len() > LIMIT {
                return Err(Failure::reply("log event exceeded 8 MiB"));
            }
            // Accept both standard LF and CRLF event boundaries; keepalive
            // frames carry no data. Bytes remain buffered across network chunks.
            while let Some((end, delimiter)) = buffer
                .windows(2)
                .position(|w| w == b"\n\n")
                .map(|p| (p, 2))
                .into_iter()
                .chain(
                    buffer
                        .windows(4)
                        .position(|w| w == b"\r\n\r\n")
                        .map(|p| (p, 4)),
                )
                .min_by_key(|(position, _)| *position)
            {
                let frame = String::from_utf8(buffer.drain(..end + delimiter).collect())
                    .map_err(|_| Failure::reply("invalid UTF-8 log event"))?;
                let data = frame
                    .lines()
                    .filter_map(|line| line.strip_prefix("data:").map(str::trim_start))
                    .collect::<Vec<_>>()
                    .join("\n");
                if data.is_empty() {
                    continue;
                }
                let value: Value = serde_json::from_str(&data)
                    .map_err(|_| Failure::reply("invalid JSON log event"))?;
                if !value["lines"].is_array() {
                    return Err(Failure::reply("invalid log snapshot"));
                }
                if previous.as_ref() != Some(&value) {
                    emit(
                        &json!({"schema_version":1,"ok":true,"command":"logs","context":{"role_id":role_id},"data":value}),
                    )?;
                    previous = Some(value);
                }
            }
        }
        Err(Failure::new(
            3,
            "stream_closed",
            "log stream ended; reconnect explicitly",
        ))
    }
}

async fn invoke(api: &Api, role: &str, input: Vec<u8>) -> Result<Value> {
    let reply = api
        .request(
            Method::POST,
            &format!("/api/roles/{role}/invoke"),
            Some(input),
        )
        .await
        .map_err(|mut error| {
            let response = &error.data["response"];
            if response["kind"] == "error"
                && matches!(
                    response["category"].as_str(),
                    Some("before_dispatch" | "invocation")
                )
                && response["code"].is_string()
                && response["message"].is_string()
            {
                if response["category"] == "invocation" {
                    error.code = "invocation";
                }
            } else {
                error.message.push_str(". Invocation outcome unconfirmed.");
                error.code = "invocation";
            }
            error
        })?;
    match reply["kind"].as_str() {
        Some("result" | "accepted") if reply.get("data").is_some() => Ok(reply),
        Some("rejected") => {
            let message = reply["data"]["message"]
                .as_str()
                .unwrap_or("role declined the operation");
            Err(Failure::new(4, "module_rejected", message).with_data(reply))
        }
        _ => Err(Failure::reply("invalid role reply; outcome unconfirmed")),
    }
}

fn read_input(path: &str, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let result = if path == "-" {
        std::io::stdin()
            .lock()
            .take((limit + 1) as u64)
            .read_to_end(&mut bytes)
    } else {
        std::fs::File::open(path)
            .and_then(|file| file.take((limit + 1) as u64).read_to_end(&mut bytes))
    };
    result.map_err(|error| Failure::usage(format!("cannot read {path}: {error}")))?;
    if bytes.len() > limit {
        return Err(Failure::usage("input exceeded 2 MiB"));
    }
    // Forward the original JSON. Round-tripping through Value silently
    // collapsed duplicate envelope fields before the gateway saw them.
    serde_json::from_slice::<serde::de::IgnoredAny>(&bytes)
        .map_err(|error| Failure::usage(format!("invalid JSON in {path}: {error}")))?;
    Ok(bytes)
}

async fn execute(api: &Api, command: Command) -> Result<Value> {
    match command {
        Command::Get(_, path) => api.get(path).await,
        Command::Describe(role) => api.get(&format!("/api/protocols/{role}/description")).await,
        Command::Schema(role) => api.get(&format!("/api/protocols/{role}/schema")).await,
        Command::Invoke(role, path) => {
            let bytes = read_input(&path, crate::limits::MAX_SUBMISSION_BYTES)?;
            invoke(api, &role, bytes).await
        }
        Command::Logs(role, true) => api.logs(&role).await,
        Command::Logs(role, false) => {
            Ok(
                invoke(api, &role, br#"{"operation":"logs","input":null}"#.to_vec()).await?["data"]
                    .clone(),
            )
        }
    }
}

pub async fn dispatch(args: &[String]) -> Option<i32> {
    if wants_help(args) {
        println!("{HELP}");
        return Some(0);
    }
    if !is_api_command(args) {
        if valid_local_command(args) {
            return None;
        }
        let _ = emit(
            &json!({"schema_version":1,"ok":false,"error":{"code":"invalid_arguments","message":"unexpected arguments for local administration; use plabctl --help"}}),
        );
        return Some(2);
    }
    let options = match parse(args) {
        Ok(o) => o,
        Err(e) => {
            let _ = emit(
                &json!({"schema_version":1,"ok":false,"error":{"code":e.code,"message":e.message}}),
            );
            return Some(e.exit);
        }
    };
    let name = options.command.name();
    let client = match Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(3))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            let _ = emit(
                &json!({"schema_version":1,"ok":false,"error":{"code":"transport_error","message":e.to_string()}}),
            );
            return Some(3);
        }
    };
    let timeout = Duration::from_secs(options.timeout);
    let follow_logs = matches!(options.command, Command::Logs(_, true));
    let api = Api {
        base: options.url,
        client,
        timeout,
    };
    let result = if follow_logs {
        tokio::select! {
            result = execute(&api, options.command) => result,
            _ = tokio::signal::ctrl_c() => Err(Failure::new(6, "interrupted", "CLI interrupted; accepted manager work was not cancelled")),
        }
    } else {
        tokio::select! {
            result = tokio::time::timeout(timeout, execute(&api, options.command)) => result.unwrap_or_else(|_| Err(Failure::new(5, "timeout", "CLI deadline exceeded; invocation outcome is unconfirmed."))),
            _ = tokio::signal::ctrl_c() => Err(Failure::new(6, "interrupted", "CLI interrupted; accepted manager work was not cancelled")),
        }
    };
    let context = json!({});
    match result {
        Ok(data) => match emit(
            &json!({"schema_version":1,"ok":true,"command":name,"context":context,"data":data}),
        ) {
            Ok(()) => Some(0),
            Err(_) => Some(3),
        },
        Err(e) => {
            let _ = emit(
                &json!({"schema_version":1,"ok":false,"command":name,"context":context,"error":{"code":e.code,"message":e.message},"data":e.data}),
            );
            Some(e.exit)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(input: &str) -> Vec<String> {
        input.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn invoke_requires_input_and_rejects_old_business_commands() {
        let parsed = parse(&args(
            "--url http://127.0.0.1:6800 invoke http_client --input request.json",
        ))
        .unwrap();
        assert_eq!(parsed.url.port(), Some(6800));
        assert!(
            matches!(parsed.command, Command::Invoke(role, file) if role == "http_client" && file == "request.json")
        );
        for invalid in [
            "invoke http_client",
            "invoke http_client --input request.json --method GET",
            "request http_client --target-url http://127.0.0.1:8080",
            "config get http_server",
            "describe dns-server",
            "logs http_client --follow",
            "protocols --follow",
        ] {
            assert!(parse(&args(invalid)).is_err(), "{invalid}");
        }
    }

    #[test]
    fn local_commands_still_dispatch_to_local_administration() {
        for local in [
            "serve",
            "stop-all",
            "doctor",
            "assets import bundle",
            "--version",
        ] {
            assert!(!is_api_command(&args(local)));
            assert!(valid_local_command(&args(local)));
        }
        assert!(!wants_help(&args("invoke http_client --input --help")));
        assert!(wants_help(&args("invoke --help")));
    }

    #[test]
    fn invoke_accepts_stdin_dash_and_timeout_option() {
        let parsed = parse(&args("--timeout 45 invoke http_client --input -")).unwrap();
        assert_eq!(parsed.timeout, 45);
        assert!(matches!(
            parsed.command,
            Command::Invoke(role, file) if role == "http_client" && file == "-"
        ));
    }

    #[tokio::test]
    async fn api_request_honors_configured_timeout() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let app = axum::Router::new().route(
                "/slow",
                axum::routing::get(|| async {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    axum::Json(json!({"ok":true}))
                }),
            );
            let _ = axum::serve(listener, app).await;
        });
        let base = Url::parse(&format!("http://{addr}")).unwrap();
        let client = Client::builder().no_proxy().build().unwrap();
        let short = Api {
            base: base.clone(),
            client: client.clone(),
            timeout: Duration::from_millis(80),
        };
        assert_eq!(
            short.get("/slow").await.unwrap_err().code,
            "transport_error"
        );
        let long = Api {
            base,
            client,
            timeout: Duration::from_secs(2),
        };
        assert_eq!(long.get("/slow").await.unwrap(), json!({"ok":true}));
        server.abort();
    }
}
