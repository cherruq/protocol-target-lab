use crate::model::ProtocolConfig;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use tokio::process::Command;

pub const OWNER: &str = "io.protocol-target-lab.deployment";
pub const INSTANCE: &str = "io.protocol-target-lab.instance";
pub const HASH: &str = "io.protocol-target-lab.config";
pub const ROLE: &str = "io.protocol-target-lab.role";
pub const PURPOSE: &str = "io.protocol-target-lab.purpose";

pub async fn command(args: &[String]) -> Result<String> {
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        Command::new("docker")
            .arg("--host")
            .arg(format!(
                "unix://{}",
                std::env::var("PLAB_DOCKER_SOCKET")
                    .unwrap_or_else(|_| "/var/run/docker.sock".into())
            ))
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("Docker operation timed out")?
    .context("cannot execute Docker CLI")?;
    if !result.status.success() {
        bail!(
            "Docker: {}",
            String::from_utf8_lossy(&result.stderr)
                .chars()
                .take(2000)
                .collect::<String>()
                .trim()
        );
    }
    let mut output = String::from_utf8_lossy(&result.stdout).into_owned();
    if args.first().is_some_and(|value| value == "logs") {
        output.push_str(&String::from_utf8_lossy(&result.stderr));
    }
    Ok(output)
}

pub async fn cmd(args: &[&str]) -> Result<String> {
    command(
        &args
            .iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>(),
    )
    .await
}

pub async fn available() -> Result<String> {
    cmd(&["version", "--format", "{{.Server.Version}}"]).await
}

pub async fn image_id(image: &str) -> Result<String> {
    Ok(cmd(&["image", "inspect", "--format", "{{.Id}}", image])
        .await?
        .trim()
        .into())
}

fn check_labels(role: &str, labels: &Value) -> Result<()> {
    let module = crate::protocols::published_module(role).context("unknown role")?;
    let required = &module
        .runtime()
        .context("missing image requirements")?
        .labels;
    if required.is_empty() {
        bail!("missing image requirements");
    }
    for (name, version) in required {
        if labels[format!("io.protocol-target-lab.{name}")].as_str() != Some(version.as_str()) {
            bail!("{role} image requires {name}={version}");
        }
    }
    Ok(())
}

pub async fn prepare_image(image: &str, role: &str) -> Result<String> {
    prepare_runtime(image, &[role]).await
}

pub async fn prepare_runtime(image: &str, roles: &[&str]) -> Result<String> {
    anyhow::ensure!(!roles.is_empty(), "no consumers for {image}");
    let metadata: Vec<Value> = serde_json::from_str(&cmd(&["image", "inspect", image]).await?)?;
    let [image] = metadata.as_slice() else {
        bail!("expected exactly one image")
    };
    for role in roles {
        if let Err(error) = check_labels(role, &image["Config"]["Labels"]) {
            if roles.len() == 1 {
                return Err(error);
            }
            bail!("{error} (affected roles: {})", roles.join(", "));
        }
    }
    Ok(image["Id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .context("image ID unavailable")?
        .to_owned())
}

pub async fn owned(deployment: &str, instance: Option<&str>) -> Result<Vec<Value>> {
    let mut args = vec![
        "ps".into(),
        "-aq".into(),
        "--no-trunc".into(),
        "--filter".into(),
        format!("label={OWNER}={deployment}"),
        "--filter".into(),
        "label=io.protocol-target-lab.managed=true".into(),
    ];
    if let Some(id) = instance {
        args.extend(["--filter".into(), format!("label={INSTANCE}={id}")]);
    }
    let ids = command(&args).await?;
    if ids.trim().is_empty() {
        return Ok(vec![]);
    }
    let mut inspect = vec!["inspect".into()];
    inspect.extend(ids.split_whitespace().map(str::to_owned));
    Ok(serde_json::from_str(&command(&inspect).await?)?)
}

fn service_order(resource: &Value) -> Option<(&str, &str, &str)> {
    let created = resource["Created"].as_str()?.strip_suffix('Z')?;
    let id = resource["Id"].as_str().filter(|id| !id.is_empty())?;
    let (second, fraction) = created.split_once('.').unwrap_or((created, ""));
    Some((second, fraction.trim_end_matches('0'), id))
}

fn order_service_resources(
    resources: &mut [Value],
    deployment: &str,
    instance: &str,
    role: &str,
) -> Result<()> {
    for resource in resources.iter() {
        if !is_service_resource(resource, deployment, instance, role) {
            bail!("refusing service resources with mismatched ownership, role or purpose");
        }
    }
    if resources.len() > 1 {
        if resources
            .iter()
            .any(|resource| service_order(resource).is_none())
        {
            bail!("cannot determine newest service container from Docker inspection");
        }
        resources.sort_by(|left, right| service_order(left).cmp(&service_order(right)));
    }
    Ok(())
}

pub fn is_service_resource(resource: &Value, deployment: &str, instance: &str, role: &str) -> bool {
    let labels = &resource["Config"]["Labels"];
    labels[OWNER].as_str() == Some(deployment)
        && labels[INSTANCE].as_str() == Some(instance)
        && labels[ROLE].as_str() == Some(role)
        && labels[PURPOSE].as_str() == Some("service")
        && labels["io.protocol-target-lab.test"] != "true"
        && labels["io.protocol-target-lab.managed"].as_str() == Some("true")
}

pub async fn active_service_resources(
    deployment: &str,
    instance: &str,
    role: &str,
) -> Result<Vec<Value>> {
    let mut resources = owned(deployment, Some(instance)).await?;
    order_service_resources(&mut resources, deployment, instance, role)?;
    if resources.len() > 1 {
        let newest = container_id(
            resources
                .last()
                .context("missing newest service container")?,
        )?;
        for duplicate in &resources[..resources.len() - 1] {
            remove(duplicate, deployment, instance).await?;
        }
        resources = owned(deployment, Some(instance)).await?;
        order_service_resources(&mut resources, deployment, instance, role)?;
        if resources.len() != 1 || container_id(&resources[0])? != newest {
            bail!("service container changed during cleanup");
        }
    }
    Ok(resources)
}

pub fn container_id(value: &Value) -> Result<String> {
    Ok(value["Id"]
        .as_str()
        .context("Docker inspect missing Id")?
        .to_owned())
}

pub fn running(value: &Value) -> bool {
    value["State"]["Running"].as_bool() == Some(true)
}

pub fn matches(value: &Value, config: &ProtocolConfig) -> bool {
    if !config.matches_resource(value) {
        return false;
    }
    value["Config"]["Labels"][HASH].as_str() == Some(config.fingerprint().as_str())
}

pub async fn remove(value: &Value, deployment: &str, instance: &str) -> Result<()> {
    let id = container_id(value)?;
    let current: Vec<Value> = serde_json::from_str(&cmd(&["inspect", &id]).await?)?;
    let current = current
        .first()
        .context("container missing from Docker inspection")?;
    let labels = &current["Config"]["Labels"];
    let expected = &value["Config"]["Labels"];
    if labels[OWNER].as_str() != Some(deployment)
        || labels[INSTANCE].as_str() != Some(instance)
        || labels["io.protocol-target-lab.managed"].as_str() != Some("true")
        || labels[ROLE] != expected[ROLE]
        || labels[PURPOSE] != expected[PURPOSE]
        || container_id(current)? != id
    {
        bail!("refusing to remove resource with mismatched ownership");
    }
    if running(current) {
        cmd(&["stop", "--time", "5", &id]).await?;
    }
    cmd(&["rm", &id]).await?;
    Ok(())
}

pub async fn start_with_plan(
    deployment: &str,
    id: &str,
    config: &ProtocolConfig,
    image: &str,
    plan: &crate::shared::managed::StartPlan,
) -> Result<String> {
    let immutable_image = image_id(image).await?;
    let name = format!("plab-{}-{id}", &deployment[..8]);
    let mut args = vec![
        "create".into(),
        "--name".into(),
        name,
        "--network".into(),
        plan.network.clone(),
        "--restart".into(),
        "no".into(),
        "--pull".into(),
        "never".into(),
        "--log-driver".into(),
        "json-file".into(),
        "--log-opt".into(),
        "max-size=5m".into(),
        "--log-opt".into(),
        "max-file=2".into(),
        "--label".into(),
        "io.protocol-target-lab.managed=true".into(),
        "--label".into(),
        format!("{OWNER}={deployment}"),
        "--label".into(),
        format!("{INSTANCE}={id}"),
        "--label".into(),
        format!("{ROLE}={}", config.role_id()),
        "--label".into(),
        format!("{PURPOSE}=service"),
        "--label".into(),
        format!("{HASH}={}", config.fingerprint()),
    ];
    args.extend(plan.extra_docker_args.iter().cloned());
    config.service_args(immutable_image, &mut args)?;
    args.extend(plan.extra_worker_args.iter().cloned());
    let container = command(&args).await?.trim().to_owned();
    if let Err(error) = cmd(&["start", &container]).await {
        let _ = cmd(&["rm", &container]).await;
        return Err(error);
    }
    Ok(container)
}

pub async fn probe_owned(
    settings: &crate::storage::Settings,
    deployment: &str,
    instance: &str,
    source_id: &str,
    config: &ProtocolConfig,
) -> Result<()> {
    config
        .probe_with_settings(settings, deployment, instance, source_id)
        .await
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_cleanup_sorts_only_verified_scope_and_keeps_newest() {
        let resource = |id, created, role, purpose| {
            serde_json::json!({
                "Id": id,
                "Created": created,
                "Config": {"Labels": {
                    (OWNER): "deployment",
                    (INSTANCE): "instance",
                    (ROLE): role,
                    (PURPOSE): purpose,
                    "io.protocol-target-lab.managed": "true"
                }}
            })
        };
        let mut candidates = [
            resource("bb", "2026-12-10T01:10:00.1Z", "http_server", "service"),
            resource("zz", "2026-12-10T01:10:00Z", "http_server", "service"),
            resource("aa", "2026-12-10T01:10:00.1Z", "http_server", "service"),
        ];
        order_service_resources(&mut candidates, "deployment", "instance", "http_server").unwrap();
        assert_eq!(
            candidates.map(|value| value["Id"].as_str().unwrap().to_owned()),
            ["zz", "aa", "bb"]
        );
        let old_role = ["http", "server"].join("-");
        let mut mixed = [
            resource("aa", "2026-12-10T01:10:00Z", "http_server", "service"),
            resource("bb", "2026-12-10T01:10:01Z", &old_role, "service"),
        ];
        assert!(
            order_service_resources(&mut mixed, "deployment", "instance", "http_server").is_err()
        );
        let mut different_purpose = [
            resource("bb", "2026-12-10T01:10:00.1Z", "http_server", "service"),
            resource("aa", "2026-12-10T01:10:01Z", "http_server", "verification"),
        ];
        assert!(
            order_service_resources(
                &mut different_purpose,
                "deployment",
                "instance",
                "http_server"
            )
            .is_err()
        );
    }
    #[test]
    fn image_checks_cover_every_published_runtime_and_fail_closed() {
        for module in crate::protocols::MODULES
            .iter()
            .filter(|m| m.image().is_some())
        {
            assert!(check_labels(module.entry.role_id, &Value::Null).is_err());
        }
        for module in crate::protocols::MODULES {
            let Some(image) = module.runtime() else {
                continue;
            };
            let mut labels = serde_json::json!({});
            for (key, value) in &image.labels {
                labels[format!("io.protocol-target-lab.{key}")] = value.clone().into();
            }
            check_labels(module.entry.role_id, &labels).unwrap();
            for key in image.labels.keys() {
                let mut invalid = labels.clone();
                invalid[format!("io.protocol-target-lab.{key}")] = "wrong".into();
                assert!(check_labels(module.entry.role_id, &invalid).is_err());
            }
        }
    }
}
