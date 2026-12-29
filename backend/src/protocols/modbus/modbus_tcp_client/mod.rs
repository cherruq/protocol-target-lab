pub mod request;
pub mod workspace;

use crate::{
    api::ApiError,
    framework::registry::{Entry, Kind, Manifest, ProtocolRoleModule},
    limits::MAX_SUBMISSION_BYTES,
    manager::Shared,
};
use request::Form;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/modbus/modbus_tcp_client/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/modbus/modbus_tcp_client/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "modbus_tcp_client",
        protocol: "modbus",
        role: Kind::Client,
        name: "Modbus TCP Client",
    },
    page: "modbus_tcp_client",
    service: None,
    init: Some(|settings, deployment| Box::new(initialize(settings, deployment))),
    stop_all: Some(|deployment| {
        Box::pin(async move { workspace::clear_workers(&deployment).await })
    }),
    logs: None,
    details: Some(details),
    schema: Some(request::schema),
    invoke: invoke_modbus_tcp_client,
    describe,
};

pub fn initialize(
    settings: &crate::storage::Settings,
    deployment: &str,
) -> Arc<workspace::Workspace> {
    workspace::Workspace::for_deployment(
        &settings.data,
        deployment.into(),
        settings.image_for(MODULE.entry.role_id).into(),
    )
}

pub(crate) fn form_file() -> &'static str {
    &MANIFEST.state_files["last_form"]
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedForm {
    version: u8,
    form: Form,
}

pub(crate) fn read_form(path: &std::path::Path) -> std::io::Result<Option<Form>> {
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
            "saved Modbus TCP Client form exceeded size limit",
        ));
    }
    let saved: SavedForm = serde_json::from_slice(&bytes).map_err(Error::other)?;
    if saved.version != 1 || saved.form.validate().is_err() {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid saved Modbus TCP Client form",
        ));
    }
    Ok(Some(saved.form))
}

pub(crate) fn save_form(
    path: &std::path::Path,
    form: Form,
    sync_directory: impl FnOnce(&std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<bool> {
    crate::storage::write_private_json(path, &SavedForm { version: 1, form }, sync_directory)
}

fn ws(manager: &crate::manager::Manager) -> &Arc<workspace::Workspace> {
    manager.role_state::<Arc<workspace::Workspace>>()
}

pub(crate) fn invoke_modbus_tcp_client(
    manager: Shared,
    entry: crate::protocols::Entry,
    operation: String,
    input: Value,
) -> futures_util::future::BoxFuture<'static, Value> {
    Box::pin(async move {
        if operation == "send" {
            if crate::manager::Manager::writable(&*manager.data.lock().await).is_err() {
                return json!({"kind":"rejected","data":{
                    "code":"configuration_unavailable","message":"当前部署配置不可用。"
                }});
            }
            let form: Form = match serde_json::from_value(input) {
                Ok(form) => form,
                Err(_) => {
                    return json!({"kind":"rejected","data":{
                        "code":"invalid_input","field":"input","message":"请求字段缺失或格式错误。"
                    }});
                }
            };
            if let Err(error) = form.validate() {
                return json!({"kind":"rejected","data":{
                    "code":"invalid_input","field":error.field,"message":error.message
                }});
            }
            return match ws(&manager).submit(form).await {
                Ok(durability_unconfirmed) => json!({"kind":"accepted","data":{
                    "task_type":"send","durability_unconfirmed":durability_unconfirmed
                }}),
                Err(error) => json!({"kind":"rejected","data":{
                    "code":error.code,"message":error.message
                }}),
            };
        }
        if operation == "stop" && input.is_null() {
            return if ws(&manager).stop_current().await {
                json!({"kind":"result","data":{"task_type":"send","stopping":true}})
            } else {
                json!({"kind":"rejected","data":{
                    "code":"idle","message":"没有正在执行的 Modbus TCP Client 请求。"
                }})
            };
        }
        if operation != "status" || !input.is_null() {
            return json!({"kind":"rejected","data":{
                "message":"unsupported operation or invalid input"
            }});
        }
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
        json!({"kind":"result","data":data})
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
            "commands": {
                "describe": ["plabctl", "describe", id],
                "invoke": ["plabctl", "invoke", id, "--input", "request.json"]
            },
            "requests": {
                "status": {"operation": "status", "input": null},
                "stop": {"operation": "stop", "input": null},
                "send": {"operation": "send", "input": Form::default()}
            },
            "notes": [
                "一次提交使用一个独立无特权只读容器（pymodbus 3.17.0）；停止仅作用于当前发送任务。"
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
        let default_form = serde_json::to_value(Form::default()).unwrap();
        let required = schema["required"].as_array().unwrap();
        assert_eq!(required.len(), default_form.as_object().unwrap().len());
        for field in required {
            let key = field.as_str().unwrap();
            assert!(default_form.get(key).is_some() && schema["properties"].get(key).is_some());
        }
        let parsed: Form = serde_json::from_value(default_form).unwrap();
        assert!(parsed.validate().is_ok());

        for bad in [
            json!({"host": "0.0.0.0"}),
            json!({"port": 0}),
            json!({"unit_id": 248}),
            json!({"function_code": "fc16"}),
            json!({"quantity": 126}),
            json!({"timeout_ms": 100}),
            json!({"count": 101}),
            json!({"interval_ms": 6000}),
            json!({"function_code": "fc05_write_single_coil", "write_value": 1}),
            json!({"function_code": "fc06_write_single_register", "write_value": true}),
            json!({"address": 65530, "quantity": 10}),
        ] {
            let mut merged = serde_json::to_value(Form::default()).unwrap();
            for (k, v) in bad.as_object().unwrap() {
                merged[k] = v.clone();
            }
            let parsed: Form = serde_json::from_value(merged).unwrap();
            assert!(parsed.validate().is_err(), "{bad}");
        }
    }
}
