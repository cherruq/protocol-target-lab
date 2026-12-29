pub mod config;
pub mod runtime;
pub mod verification;

use crate::framework::registry::{Entry, Kind, Manifest, ProtocolRoleModule};
use crate::shared::managed::{self, ManagedConfig};
use crate::{api::ApiError, manager::Shared};
use serde_json::{Value, json};
use std::sync::LazyLock;

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/dicom/dicom_scp/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/dicom/dicom_scp/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "dicom_scp",
        protocol: "dicom",
        role: Kind::Service,
        name: "DICOM SCP",
    },
    page: "dicom_scp",
    service: Some(|| {
        crate::model::Instance::new("dicom-demo".into(), config::DicomConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke: managed::invoke_managed_role,
    describe,
};

impl ManagedConfig for config::DicomConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::DicomConfig::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::DicomConfig::patch(self, value)
    }
    fn connection(&self) -> Value {
        connection(self)
    }
    fn verification(&self) -> Value {
        verification(self)
    }
    fn matches_resource(&self, value: &Value) -> bool {
        runtime::matches_resource(self, value)
    }
    fn service_args(&self, image: String, args: &mut Vec<String>) -> anyhow::Result<()> {
        runtime::service_args(self, image, args)
    }
    fn probe<'a>(
        &'a self,
        deployment: &'a str,
        instance: &'a str,
        source_id: &'a str,
    ) -> futures_util::future::BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::probe(self, deployment, instance, source_id))
    }
    fn check_candidate<'a>(
        &'a self,
        own: Option<&'a Self>,
        own_id: Option<&'a str>,
    ) -> futures_util::future::BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::preflight(self, own, own_id))
    }
}

fn details(
    _: &crate::manager::Manager,
    data: &crate::manager::Data,
    image_error: Option<&str>,
) -> Value {
    let mut details = managed::details(data, MODULE.entry, image_error);
    details["supported_transports"] = json!(["TCP", "TLS"]);
    details["supported_dimse"] = json!(["C-ECHO", "C-STORE", "C-FIND"]);
    details["response_modes"] = json!(["normal", "store_out_of_resources", "echo_error"]);
    details
}

pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(managed::describe(
        manager,
        entry,
        json!({"port": 11112, "require_called_ae": true, "tls_enabled": false}),
        json!({"method": "ALL", "path": config::PATH}),
    ))
}

pub fn verification(config: &config::DicomConfig) -> Value {
    json!({
        "cases": config.cases(),
        "paths": [config::PATH],
        "path_label": "关联"
    })
}

fn posix_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn connection(config: &config::DicomConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    let scheme = if config.tls_enabled {
        "dicom+tls"
    } else {
        "dicom"
    };
    let base_url = format!("{scheme}://{host}:{}", config.port);
    let quoted_ae = posix_single_quote(&config.ae_title);
    let mut commands = vec![
        if config.tls_enabled {
            format!(
                "echoscu +tla -rc +cf shared/tls/lab.crt -aet LAB_SCU -aec {quoted_ae} {host} {}",
                config.port
            )
        } else {
            format!(
                "echoscu -aet LAB_SCU -aec {quoted_ae} {host} {}",
                config.port
            )
        },
        "plabctl invoke dicom_scp --input request.json".into(),
    ];
    let mut notes = vec![
        format!(
            "Called AE Title: {} (require_called_ae={}, max_associations={}, max_pdu={}, max_dataset_bytes={})",
            config.ae_title,
            config.require_called_ae,
            config.maximum_associations,
            config.maximum_pdu_size,
            config.max_dataset_bytes
        ),
        format!(
            "Active response_mode={} (bounded in-memory C-STORE sink with zero disk persistence; C-FIND returns 2 synthetic non-PHI studies)",
            config.response_mode.as_str()
        ),
    ];
    if config.tls_enabled {
        commands.push(format!(
            "openssl s_client -connect {host}:{} -CAfile shared/tls/lab.crt -verify_hostname protocol-target-lab.test",
            config.port
        ));
        notes.push(
            "DICOM over TLS 1.2+ enabled using repository shared lab TLS certificate (CN/SAN: protocol-target-lab.test)".into(),
        );
    } else {
        notes.push("Plaintext DICOM TCP enabled (tls_enabled=false)".into());
    }
    json!({
        "base_url": base_url,
        "host": host,
        "port": config.port,
        "ae_title": config.ae_title,
        "require_called_ae": config.require_called_ae,
        "tls_enabled": config.tls_enabled,
        "maximum_associations": config.maximum_associations,
        "maximum_pdu_size": config.maximum_pdu_size,
        "max_dataset_bytes": config.max_dataset_bytes,
        "response_mode": config.response_mode,
        "commands": commands,
        "notes": notes
    })
}

#[cfg(test)]
mod persistence {
    use super::MODULE;
    use crate::storage::{load, save, tests::Fixture};

    #[test]
    fn draft_and_successful_snapshot_remain_separate_after_reload() {
        let fixture = Fixture::new();
        let settings = fixture.settings();
        let mut doc = load(&settings).unwrap();
        let instance = doc
            .instances
            .iter_mut()
            .find(|item| item.role_id == MODULE.entry.role_id)
            .unwrap();
        instance.enabled = true;
        instance.applied_config = Some(instance.config.clone());
        instance.config = instance
            .config
            .patch(serde_json::json!({
                "port": 11112,
                "ae_title": "PLAB_TLS_SCP",
                "require_called_ae": true,
                "tls_enabled": true,
                "response_mode": "store_out_of_resources"
            }))
            .unwrap();
        save(&settings.config, &doc).unwrap();
        let loaded = load(&settings).unwrap();
        let saved = loaded
            .instances
            .iter()
            .find(|item| item.role_id == MODULE.entry.role_id)
            .unwrap();
        assert!(saved.enabled);
        let crate::model::ProtocolConfig::Dicom(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::Dicom(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.port, 104);
        assert_eq!(applied.ae_title, "PLAB_SCP");
        assert!(!applied.require_called_ae);
        assert!(!applied.tls_enabled);
        assert_eq!(applied.response_mode, super::config::ResponseMode::Normal);
        assert_eq!(config.port, 11112);
        assert_eq!(config.ae_title, "PLAB_TLS_SCP");
        assert!(config.require_called_ae);
        assert!(config.tls_enabled);
        assert_eq!(
            config.response_mode,
            super::config::ResponseMode::StoreOutOfResources
        );
    }

    #[test]
    fn connection_uses_valid_dcmtk_tls_flags_and_posix_quotes_ae_title() {
        let cfg = super::config::DicomConfig {
            bind_ip: "127.0.0.1".into(),
            port: 11112,
            ae_title: "MY 'SCP' 01".into(),
            tls_enabled: true,
            ..super::config::DicomConfig::default()
        };
        cfg.validate().unwrap();
        let conn = super::connection(&cfg);
        let commands = conn["commands"].as_array().unwrap();
        let echoscu = commands[0].as_str().unwrap();
        assert!(
            echoscu.contains("echoscu +tla -rc +cf shared/tls/lab.crt"),
            "unexpected TLS command: {echoscu}"
        );
        assert!(
            !echoscu.contains(" -ic ") && !echoscu.contains(" -cf "),
            "deprecated/broken DCMTK flags present: {echoscu}"
        );
        assert!(
            echoscu.contains("-aec 'MY '\\''SCP'\\'' 01' 127.0.0.1 11112"),
            "AE title not POSIX single-quoted: {echoscu}"
        );

        let plain_cfg = super::config::DicomConfig {
            tls_enabled: false,
            ..cfg
        };
        let plain_conn = super::connection(&plain_cfg);
        let plain_cmd = plain_conn["commands"][0].as_str().unwrap();
        assert_eq!(
            plain_cmd,
            "echoscu -aet LAB_SCU -aec 'MY '\\''SCP'\\'' 01' 127.0.0.1 11112"
        );
    }
}
