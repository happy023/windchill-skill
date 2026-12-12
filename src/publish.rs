//! 发布编排：deploy → build → server restart（Windows 默认 --interactive）。
//!
//! 合成入口 wc publish <路径...> --yes，输出完整步骤链供 agent 解析。
//! 必须显式指定部署路径，禁止默认全量上传 project.root。

use serde_json::{Value, json};

use crate::build;
use crate::cli::deploy;
use crate::cli::server;
use crate::config;
use crate::error::{WcError, WcResult};
use crate::remote;

/// 执行发布流程。
///
/// 1. deploy — 上传明确指定的本地文件/目录到远端 deploy_dir
/// 2. build — 远端执行 commands.build
/// 3. restart — `wc server restart`；Windows 默认 `--interactive`
///
/// 返回 (负载, 是否失败)：失败时调用方按退出码 1 结束。
#[allow(clippy::too_many_arguments)] // 编排参数面
pub fn publish(
    profile_name: Option<&str>,
    paths: &[String],
    yes: bool,
    force: bool,
    skip_deploy: bool,
    skip_build: bool,
    skip_restart: bool,
    interactive: Option<bool>,
) -> WcResult<(Value, bool)> {
    let p = config::get_profile(profile_name)?;
    let paths: Vec<String> = paths
        .iter()
        .filter(|x| !x.trim().is_empty())
        .cloned()
        .collect();

    crate::guard::require_write_confirm("publish", p.protected, &p.name, yes, force)?;

    let mut steps: Vec<Value> = Vec::new();
    let mut failed_at: Option<String> = None;

    // ---- Step 1: Deploy ----
    if !skip_deploy {
        if paths.is_empty() {
            return Err(WcError::msg(
                "publish 必须指定要部署的文件或目录路径（禁止全量部署）：wc publish <路径...> --yes；\
                 若不需要上传可加 --skip-deploy",
            )
            .with_code(2));
        }
        match deploy::run_deploy(&p, &paths, None, 0, true, force) {
            Ok(result) => steps.push(json!({
                "step": "deploy",
                "ok": true,
                "locals": result.get("locals"),
                "count": result.get("count").cloned().unwrap_or(json!(1)),
            })),
            Err(_) => {
                steps.push(json!({"step": "deploy", "ok": false}));
                failed_at = Some("deploy".to_string());
            }
        }
    } else {
        if !paths.is_empty() {
            return Err(WcError::msg(
                "--skip-deploy 时不应再传部署路径；去掉路径或去掉 --skip-deploy",
            )
            .with_code(2));
        }
        steps.push(json!({"step": "deploy", "ok": true, "skipped": true}));
    }

    // ---- Step 2: Build ----
    if let Some(failed) = &failed_at {
        steps.push(json!({
            "step": "build", "ok": false,
            "skipped": format!("previous step failed: {failed}"),
        }));
    } else if !skip_build {
        let step_start = std::time::Instant::now();
        let result = build::build(profile_name, None, false, 20, 600, None);
        let duration_ms = step_start.elapsed().as_millis() as u64;
        match result {
            Ok(r) if r.get("ok").and_then(Value::as_bool).unwrap_or(false) => {
                steps.push(json!({"step": "build", "ok": true, "duration_ms": duration_ms}));
            }
            Ok(_) | Err(_) => {
                steps.push(json!({"step": "build", "ok": false, "duration_ms": duration_ms}));
                failed_at = Some("build".to_string());
            }
        }
    } else {
        steps.push(json!({"step": "build", "ok": true, "skipped": true}));
    }

    // ---- Step 3: Restart ----
    if let Some(failed) = &failed_at {
        steps.push(json!({
            "step": "restart", "ok": false,
            "skipped": format!("previous step failed: {failed}"),
        }));
    } else if !skip_restart {
        let use_interactive = interactive.unwrap_or_else(|| remote::is_windows(&p.os));
        match server::do_server_action(
            "restart",
            true,
            force,
            profile_name,
            Some(use_interactive),
            true,
            900,
            5,
        ) {
            Ok(result) => {
                let overall = result.get("overall").cloned().unwrap_or(Value::Null);
                let scope_ok = overall.as_str() == Some("running");
                steps.push(json!({
                    "step": "restart",
                    "ok": scope_ok,
                    "interactive": use_interactive,
                    "overall": overall,
                    "components": result.get("components").cloned().unwrap_or(Value::Null),
                }));
                if !scope_ok {
                    failed_at = Some("restart".to_string());
                }
            }
            Err(_) => {
                steps.push(json!({"step": "restart", "ok": false, "interactive": use_interactive}));
                failed_at = Some("restart".to_string());
            }
        }
    } else {
        steps.push(json!({"step": "restart", "ok": true, "skipped": true}));
    }

    let overall = if failed_at.is_none() {
        "passed"
    } else {
        "failed"
    };
    let mut out = serde_json::Map::new();
    out.insert("profile".into(), json!(p.name));
    out.insert("steps".into(), json!(steps));
    out.insert("overall".into(), json!(overall));
    if let Some(failed) = &failed_at {
        out.insert("failed_at".into(), json!(failed));
        out.insert(
            "hint".into(),
            json!(format!("publish 在 {failed} 步骤失败")),
        );
    }
    Ok((Value::Object(out), failed_at.is_some()))
}
