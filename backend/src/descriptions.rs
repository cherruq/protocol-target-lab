//! Authoritative protocol guidance shared by Web and automated CLI callers.
use serde_json::{Value, json};
use std::sync::LazyLock;

static TEXT: LazyLock<Value> = LazyLock::new(|| {
    let mut catalog: Value = serde_json::from_str(include_str!("../descriptions/zh-CN.json"))
        .expect("valid bundled protocol guidance");
    let managed_role_ids = crate::protocols::MODULES
        .iter()
        .filter(|module| module.service.is_some() && module.guidance.is_some())
        .map(|module| module.entry.role_id)
        .collect::<Vec<_>>();
    let entries = catalog["entries"].as_array_mut().expect("shared guidance");
    for entry in entries.iter_mut() {
        if let Some(scope) = entry.get("scope").and_then(Value::as_str) {
            assert_eq!(
                scope, "managed_services",
                "unsupported guidance scope: {scope}"
            );
            assert!(
                entry.get("role_ids").is_none(),
                "shared guidance entry must not combine scope and explicit role_ids"
            );
            let object = entry.as_object_mut().expect("guidance entry object");
            object.remove("scope");
            object.insert("role_ids".into(), json!(managed_role_ids));
        }
    }
    let mut role_ids = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for module in crate::protocols::MODULES {
        if seen.insert(module.entry.protocol)
            && let Some(source) = module.protocol.guidance
        {
            let common: Vec<Value> = serde_json::from_str(source).expect("protocol guidance");
            entries.extend(common);
        }
        let Some(source) = module.guidance else {
            continue;
        };
        let role_id = module.entry.role_id;
        role_ids.push(role_id);
        let mut local: Vec<Value> = serde_json::from_str(source).expect("role guidance");
        for entry in &mut local {
            entry["role_ids"] = json!([role_id]);
        }
        entries.extend(local);
    }
    catalog["role_ids"] = json!(role_ids);
    catalog
});
pub const SECTIONS: [(&str, &str); 5] = [
    ("overview", "协议能力与范围"),
    ("configuration", "配置与参数"),
    ("connection", "连接与接入"),
    ("verification", "验证与结果判定"),
    ("runtime", "运行态与证据"),
];
pub fn catalog() -> Value {
    let mut result = TEXT.clone();
    result["manager_version"] = env!("CARGO_PKG_VERSION").into();
    result
}
pub fn sections(role_id: &str) -> Vec<Value> {
    SECTIONS
        .iter()
        .map(|(id, title)| {
            let items = TEXT["entries"]
                .as_array()
                .expect("guidance entries")
                .iter()
                .filter(|e| {
                    e["section"] == *id
                        && e.get("ui_only").and_then(Value::as_bool) != Some(true)
                        && e["role_ids"]
                            .as_array()
                            .is_some_and(|p| p.iter().any(|p| p == role_id))
                })
                .map(|e| {
                    let mut item = e.clone();
                    let object = item.as_object_mut().unwrap();
                    object.remove("role_ids");
                    object.remove("ui_only");
                    item
                })
                .collect::<Vec<_>>();
            json!({"id":id,"title":title,"items":items})
        })
        .collect()
}
pub fn case_labels(role_id: &str) -> Value {
    let mut labels = serde_json::Map::new();
    for entry in TEXT["entries"].as_array().expect("guidance entries") {
        if entry["choice"]["group"] == "case_labels"
            && entry["role_ids"]
                .as_array()
                .is_some_and(|p| p.iter().any(|p| p == role_id))
            && let Some(key) = entry["choice"]["value"].as_str()
        {
            labels.insert(key.into(), entry["text"].clone());
        }
    }
    Value::Object(labels)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_registered_roles_have_valid_shared_guidance_and_unique_ids() {
        let ids = TEXT["role_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap())
            .collect::<Vec<_>>();
        let public = catalog();
        let guided = crate::protocols::MODULES
            .iter()
            .filter(|m| m.guidance.is_some())
            .map(|module| module.entry)
            .collect::<Vec<_>>();
        let product: serde_json::Value =
            serde_json::from_str(include_str!("../../product.json")).unwrap();
        for row in product["roles"].as_array().unwrap() {
            let role_id = row["role_id"].as_str().unwrap();
            assert!(
                guided.iter().any(|entry| entry.role_id == role_id),
                "released role {role_id} is missing guidance"
            );
        }
        assert_eq!(public["role_ids"].as_array().unwrap().len(), guided.len());
        for role in guided {
            assert!(
                public["role_ids"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(role.role_id))
            );
            assert!(public["entries"].as_array().unwrap().iter().any(|entry| {
                entry["role_ids"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(role.role_id))
            }));
        }
        let mut seen = std::collections::HashSet::new();
        for e in TEXT["entries"].as_array().unwrap() {
            assert!(seen.insert(e["id"].as_str().unwrap()));
            assert!(!e["text"].as_str().unwrap().trim().is_empty());
            assert!(!e["topic"].as_str().unwrap().trim().is_empty());
            assert!(!e["role_ids"].as_array().unwrap().is_empty());
            assert!(SECTIONS.iter().any(|(id, _)| e["section"] == *id));
            for p in e["role_ids"].as_array().unwrap() {
                assert!(ids.contains(&p.as_str().unwrap()));
            }
        }
        for protocol in ids {
            let sections = sections(protocol);
            for section in &sections {
                for item in section["items"].as_array().unwrap() {
                    assert!(item.get("ui_only").is_none());
                    let id = item["id"].as_str().unwrap();
                    let raw = TEXT["entries"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|entry| entry["id"] == id)
                        .unwrap();
                    assert_ne!(raw.get("ui_only").and_then(Value::as_bool), Some(true));
                }
            }
            for required in ["overview", "configuration", "connection", "verification"] {
                assert!(
                    sections
                        .iter()
                        .any(|s| s["id"] == required && !s["items"].as_array().unwrap().is_empty()),
                    "{protocol}/{required}"
                );
            }
        }
    }
}
