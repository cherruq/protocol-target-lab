use crate::{
    api::ApiError,
    docker,
    framework::registry::Entry,
    manager::{Manager, Shared},
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};

pub fn schema() -> Value {
    json!({"operations":["start","stop","status","logs"],"start":{"type":"integer","minimum":0,"maximum":255}})
}

pub fn describe(
    _: Shared,
    entry: Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(async move {
        Ok(json!({"role_id":entry.role_id,"name":entry.name,
            "sections":crate::descriptions::sections(entry.role_id),
            "requests":{"start":{"operation":"start","input":5},
                "status":{"operation":"status","input":null},
                "stop":{"operation":"stop","input":null},
                "logs":{"operation":"logs","input":null}}}))
    })
}

pub async fn stop(deployment: &str, instance: &str, role: &str) -> Result<()> {
    for resource in docker::active_service_resources(deployment, instance, role).await? {
        docker::remove(&resource, deployment, instance).await?;
    }
    Ok(())
}

async fn execute(
    manager: &Manager,
    role: &str,
    instance: &str,
    script: &str,
    op: &str,
    input: Value,
) -> Result<Value> {
    let _guard = manager.control(instance).await?;
    let deployment = {
        let data = manager.data.lock().await;
        Manager::writable(&data)?;
        data.doc.deployment_id.clone()
    };
    if op == "stop" && input.is_null() {
        stop(&deployment, instance, role).await?;
        return Ok(json!({"status":"stopped"}));
    }
    let resources = docker::active_service_resources(&deployment, instance, role).await?;
    if op == "start" {
        let value: u8 = serde_json::from_value(input)?;
        ensure!(resources.is_empty(), "already started");
        let image = docker::prepare_image(manager.settings.image_for(role), role).await?;
        let id = docker::cmd(&[
            "run",
            "--detach",
            "--pull",
            "never",
            "--network",
            "none",
            "--name",
            &format!("plab-{deployment}-{instance}"),
            "--label",
            "io.protocol-target-lab.managed=true",
            "--label",
            &format!("{}={deployment}", docker::OWNER),
            "--label",
            &format!("{}={instance}", docker::INSTANCE),
            "--label",
            &format!("{}={role}", docker::ROLE),
            "--label",
            &format!("{}=service", docker::PURPOSE),
            &image,
            script,
            &value.to_string(),
        ])
        .await?;
        return Ok(json!({"container_id":id.trim()}));
    }
    ensure!(
        input.is_null() && matches!(op, "status" | "logs"),
        "invalid operation or input"
    );
    let Some(resource) = resources.first() else {
        return Ok(json!({"status":"stopped"}));
    };
    let id = docker::container_id(resource)?;
    if op == "logs" {
        return Ok(json!({"lines":docker::cmd(&["logs","--tail","4",&id]).await?}));
    }
    Ok(
        json!({"container_id":id,"running":docker::running(resource),"image_id":resource["Image"],
        "value":resource["Config"]["Cmd"][1]}),
    )
}

pub async fn log_snapshot(manager: Shared, role: &str, instance: &str) -> Result<Value, ApiError> {
    let deployment = {
        let data = manager.data.lock().await;
        Manager::writable(&data)?;
        data.doc.deployment_id.clone()
    };
    let resources = docker::active_service_resources(&deployment, instance, role).await?;
    let lines = if let Some(resource) = resources.first() {
        let id = docker::container_id(resource)?;
        docker::cmd(&["logs", "--tail", "200", &id])
            .await?
            .lines()
            .map(|line| line.chars().take(4096).collect::<String>())
            .collect::<Vec<_>>()
    } else {
        vec![]
    };
    Ok(json!({"lines":lines,"source":"docker"}))
}

pub async fn invoke(
    manager: Shared,
    entry: Entry,
    instance: &str,
    script: &str,
    op: String,
    input: Value,
) -> Value {
    match execute(&manager, entry.role_id, instance, script, &op, input).await {
        Ok(data) => json!({"kind":"result","data":data}),
        Err(error) => json!({"kind":"rejected","data":{"message":error.to_string()}}),
    }
}
