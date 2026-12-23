pub mod config;
pub mod link;
pub mod request;
pub mod source;
pub mod workspace;

use crate::{
    api::ApiError,
    framework::registry::{Entry, Kind, Manifest, ProtocolRoleModule},
    limits::MAX_SUBMISSION_BYTES,
    manager::Shared,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/arp/arp_client/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/arp/arp_client/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "arp_client",
        protocol: "arp",
        role: Kind::Client,
        name: "ARP Client",
    },
    page: "arp_client",
    service: None,
    init: Some(|settings, deployment| Box::new(initialize(settings, deployment))),
    stop_all: Some(|deployment| Box::pin(async move { source::cleanup(&deployment).await })),
    logs: None,
    details: Some(details),
    schema: Some(config::schema),
    invoke: invoke_arp_client,
    describe,
};

pub fn initialize(
    settings: &crate::storage::Settings,
    deployment: &str,
) -> Arc<workspace::Workspace> {
    let ws = workspace::Workspace::for_deployment(
        &settings.data,
        deployment.into(),
        settings.image_for(MODULE.entry.role_id).into(),
    );
    ws.spawn_startup_reaper();
    ws
}

pub(crate) fn form_file() -> &'static str {
    &MANIFEST.state_files["last_form"]
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedForm {
    version: u8,
    form: request::Form,
}

pub(crate) fn read_form(path: &std::path::Path) -> std::io::Result<Option<request::Form>> {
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
            "saved ARP form exceeded size limit",
        ));
    }
    let saved: SavedForm = serde_json::from_slice(&bytes).map_err(Error::other)?;
    if saved.version != 1 || saved.form.worker_config().is_err() {
        return Err(Error::new(ErrorKind::InvalidData, "invalid saved ARP form"));
    }
    Ok(Some(saved.form))
}

pub(crate) fn save_form(
    path: &std::path::Path,
    form: request::Form,
    sync_directory: impl FnOnce(&std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<bool> {
    crate::storage::write_private_json(path, &SavedForm { version: 1, form }, sync_directory)
}

fn ws(manager: &crate::manager::Manager) -> &Arc<workspace::Workspace> {
    manager.role_state::<Arc<workspace::Workspace>>()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerificationStartInput {
    method: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    form: Option<request::Form>,
}

pub(crate) fn invoke_arp_client(
    manager: Shared,
    entry: crate::protocols::Entry,
    operation: String,
    input: Value,
) -> futures_util::future::BoxFuture<'static, Value> {
    Box::pin(async move {
        match operation.as_str() {
            "status" if input.is_null() => {
                let image_errors = manager.cached_image_errors().await;
                let mut data = ws(&manager).snapshot(&manager.session_id).await;
                data["role_id"] = json!(entry.role_id);
                let d = manager.data.lock().await;
                let info = details(
                    &manager,
                    &d,
                    image_errors.get(entry.role_id).map(String::as_str),
                );
                data["status"] = info["status"].clone();
                data["error"] = info["error"].clone();
                json!({"kind": "result", "data": data})
            }
            "interfaces" if input.is_null() => {
                match crate::shared::l2::ethernet_interface_choices().await {
                    Ok(choices) => json!({"kind": "result", "data": choices}),
                    Err(error) => json!({"kind": "rejected", "data": {
                        "code": "interfaces_unavailable",
                        "message": format!("{error:#}")
                    }}),
                }
            }
            "send" => {
                if crate::manager::Manager::writable(&*manager.data.lock().await).is_err() {
                    return json!({"kind": "rejected", "data": {
                        "code": "configuration_unavailable",
                        "message": "当前部署配置不可用。"
                    }});
                }
                let form: request::Form = match serde_json::from_value(input) {
                    Ok(form) => form,
                    Err(error) => {
                        return json!({"kind": "rejected", "data": {
                            "code": "invalid_input",
                            "message": format!("请求参数无效：{error}")
                        }});
                    }
                };
                match ws(&manager).submit(form).await {
                    Ok(durability_unconfirmed) => json!({"kind": "accepted", "data": {
                        "task_type": "send",
                        "durability_unconfirmed": durability_unconfirmed
                    }}),
                    Err(error) => json!({"kind": "rejected", "data": {
                        "code": error.code,
                        "message": error.message
                    }}),
                }
            }
            "stop" if input.is_null() => {
                if ws(&manager).stop_current().await {
                    json!({"kind": "result", "data": {"task_type": "send", "stopping": true}})
                } else {
                    json!({"kind": "rejected", "data": {
                        "code": "idle",
                        "message": "没有正在执行的 ARP Client 请求。"
                    }})
                }
            }
            "verification.status" if input.is_null() => {
                let data = ws(&manager).verification_status(&manager.session_id).await;
                json!({"kind": "result", "data": data})
            }
            "verification.start" => {
                if crate::manager::Manager::writable(&*manager.data.lock().await).is_err() {
                    return json!({"kind": "rejected", "data": {
                        "code": "configuration_unavailable",
                        "message": "当前部署配置不可用。"
                    }});
                }
                let req: VerificationStartInput = match serde_json::from_value(input) {
                    Ok(req) => req,
                    Err(error) => {
                        return json!({"kind": "rejected", "data": {
                            "code": "invalid_input",
                            "message": format!("验证参数无效：{error}")
                        }});
                    }
                };
                if let Some(path) = req.path.as_deref()
                    && path != config::PATH
                {
                    return json!({"kind": "rejected", "data": {
                        "code": "invalid_input",
                        "message": "config.test: choose inverse-peer path"
                    }});
                }
                match ws(&manager)
                    .begin_verification(req.method, req.form, manager.session_id.clone())
                    .await
                {
                    Ok(test_id) => json!({"kind": "accepted", "data": {
                        "task_type": "verification",
                        "test_id": test_id
                    }}),
                    Err(error) => json!({"kind": "rejected", "data": {
                        "code": error.code,
                        "message": error.message
                    }}),
                }
            }
            "verification.stop" if input.is_null() => {
                if ws(&manager).cancel_verification().await {
                    json!({"kind": "result", "data": {"task_type": "verification", "stopping": true}})
                } else {
                    json!({"kind": "rejected", "data": {
                        "code": "idle",
                        "message": "没有正在执行的 ARP 验证任务。"
                    }})
                }
            }
            _ => json!({"kind": "rejected", "data": {
                "code": "invalid_operation",
                "message": "unsupported operation or invalid input"
            }}),
        }
    })
}

fn details(
    manager: &crate::manager::Manager,
    data: &crate::manager::Data,
    image_error: Option<&str>,
) -> Value {
    let error = data
        .config_error
        .as_deref()
        .or(data.docker_error.as_deref())
        .or(image_error);
    let status = ws(manager).protocol_status();
    json!({
        "implementation": "独立 Ethernet/IPv4 ARP/RARP/InARP 请求容器",
        "status": if status == "ready" && error.is_some() {
            "environment-unavailable"
        } else {
            status
        },
        "available": error.is_none(),
        "error": error
    })
}

pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(async move {
        let id = entry.role_id.to_owned();
        let state = ws(&manager).snapshot(&manager.session_id).await;
        let verification = ws(&manager).verification_status(&manager.session_id).await;
        let verify_form = request::Form::from_config(&config::ArpClientConfig::default());
        Ok(json!({
            "schema_version": 1,
            "manager_version": env!("CARGO_PKG_VERSION"),
            "language": "zh-CN",
            "role_id": entry.role_id,
            "protocol": entry.protocol,
            "role": entry.role,
            "name": entry.name,
            "sections": crate::descriptions::sections(entry.role_id),
            "workspace": null,
            "configuration": {"saved": state["last_form"], "applied": null},
            "request_state": state,
            "verification": verification,
            "commands": {
                "describe": ["plabctl", "describe", id],
                "invoke": ["plabctl", "invoke", id, "--input", "request.json"]
            },
            "requests": {
                "status": {"operation": "status", "input": null},
                "interfaces": {"operation": "interfaces", "input": null},
                "stop": {"operation": "stop", "input": null},
                "send": {
                    "operation": "send",
                    "input": request::Form::default()
                },
                "verification_status": {"operation": "verification.status", "input": null},
                "verification_start": {
                    "operation": "verification.start",
                    "input": {
                        "method": "ALL",
                        "path": config::PATH,
                        "form": verify_form
                    }
                },
                "verification_stop": {"operation": "verification.stop", "input": null}
            },
            "notes": [
                "一次发送使用一个独立临时容器（隔离 Docker Bridge 或宿主机以太网接口），执行后自动清理。",
                "正常 ARP WHOIS（whois + normal）可省略 server_mac（null），报告每轮首个匹配应答的 MAC。",
                "ARP 无报文事务 ID 与应答确认；结果归于当前等待窗口，同样的迟到应答可能无法区分。"
            ]
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_send_schema_matches_form_fields() {
        let schema = MODULE.config_schema().unwrap();
        let default_form = serde_json::to_value(request::Form::default()).unwrap();
        let required = schema["required"].as_array().unwrap();
        assert_eq!(required.len(), default_form.as_object().unwrap().len());
        for field in required {
            let key = field.as_str().unwrap();
            assert!(default_form.get(key).is_some() && schema["properties"].get(key).is_some());
        }
        let parsed: request::Form = serde_json::from_value(default_form).unwrap();
        assert!(parsed.worker_config().is_ok());
    }
}
