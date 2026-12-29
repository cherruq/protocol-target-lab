use super::common::{
    client_request::{self, NtpClientSpec},
    client_workspace::{self, Workspace},
};
use crate::{
    api::ApiError,
    framework::registry::{Entry, Kind, Manifest, ProtocolRoleModule},
    manager::Shared,
};
use futures_util::future::BoxFuture;
use serde_json::Value;
use std::sync::{Arc, LazyLock};

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/ntp/sntp_client/manifest.json"
    ))
});

pub const SPEC: NtpClientSpec = NtpClientSpec {
    role_id: "sntp_client",
    display_name: "SNTP Client",
    rfc_label: "RFC 4330 SNTPv4",
    purpose_value: "sntp-query-request",
    container_prefix: "plab-sc",
    worker_entry: "run_sntp_query.py",
    allowed_versions: &[3, 4],
    default_version: 4,
    default_port: 123,
};

// Distinct newtype so Manager::role_state<T>() stores each client role independently.
pub struct SntpClientState(pub Arc<Workspace>);

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/ntp/sntp_client/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "sntp_client",
        protocol: "ntp",
        role: Kind::Client,
        name: "SNTP Client",
    },
    page: "sntp_client",
    service: None,
    init: Some(|settings, deployment| {
        Box::new(SntpClientState(Workspace::for_deployment(
            &SPEC,
            &MANIFEST.state_files["last_form"],
            &settings.data,
            deployment.into(),
            settings.image_for(MODULE.entry.role_id).into(),
        )))
    }),
    stop_all: Some(|deployment| {
        Box::pin(async move { client_workspace::clear_workers(&SPEC, &deployment).await })
    }),
    logs: None,
    details: Some(|manager, data, image_error| {
        let state = manager.role_state::<SntpClientState>();
        client_workspace::details(&state.0, data, image_error)
    }),
    schema: Some(|| client_request::schema(&SPEC)),
    invoke,
    describe,
};

fn invoke(
    manager: Shared,
    entry: Entry,
    operation: String,
    input: Value,
) -> BoxFuture<'static, Value> {
    let ws = manager.role_state::<SntpClientState>().0.clone();
    Box::pin(client_workspace::invoke(
        &SPEC, ws, manager, entry, operation, input,
    ))
}

fn describe(manager: Shared, entry: Entry) -> BoxFuture<'static, Result<Value, ApiError>> {
    let ws = manager.role_state::<SntpClientState>().0.clone();
    Box::pin(client_workspace::describe(&SPEC, ws, manager, entry))
}

#[cfg(test)]
mod tests {
    use super::*;
    use client_request::Form;

    #[test]
    fn published_send_schema_matches_form_fields() {
        let schema = MODULE.config_schema().unwrap();
        let default_form = serde_json::to_value(Form::default_for(&SPEC)).unwrap();
        let required = schema["required"].as_array().unwrap();
        assert_eq!(required.len(), default_form.as_object().unwrap().len());
        for field in required {
            let key = field.as_str().unwrap();
            assert!(default_form.get(key).is_some() && schema["properties"].get(key).is_some());
        }
        let parsed: Form = serde_json::from_value(default_form).unwrap();
        assert!(parsed.validate(&SPEC).is_ok());

        // SNTP client rejects NTPv2
        let v2 = Form {
            version: 2,
            ..Form::default_for(&SPEC)
        };
        assert!(v2.validate(&SPEC).is_err());
    }
}
