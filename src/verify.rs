//! 部署后验证模块（D1）：按 project.verify 步骤执行只读检查。
//!
//! 支持三种检查类型：
//! - status: 组件状态（all_running 为 pass）
//! - log: 日志末尾按 grep 过滤（无匹配或匹配行数=0 为 pass）
//! - api: helper 调用指定方法（返回 ok 为 pass）

use serde_json::{Value, json};

use crate::config::{self, Profile, VerifyStep};
use crate::error::{WcError, WcResult};
use crate::helper;
use crate::remote;
use crate::session;
use crate::ssh::Channel;
use crate::status as status_mod;

fn check_status(channel: &dyn Channel, p: &Profile, _step: &VerifyStep) -> Value {
    let template = p
        .command("status")
        .map(str::to_string)
        .unwrap_or_else(|| remote::default_status_cmd(&p.os, &p.wt_home, None));
    let res = channel.exec(&template, Some(120));
    if res.exit_code != 0 {
        return json!({
            "type": "status",
            "ok": false,
            "detail": format!("status 命令失败（exit {}）", res.exit_code),
        });
    }
    let parsed = status_mod::parse_status(&res.stdout);
    let ok = parsed.overall == "running";
    json!({
        "type": "status",
        "ok": ok,
        "detail": parsed.to_json(),
    })
}

fn check_log(channel: &dyn Channel, p: &Profile, step: &VerifyStep) -> Value {
    let component = &step.component;
    let grep = step.grep.as_deref();
    let lines = if step.lines > 0 { step.lines } else { 100 };

    // 获取日志路径
    let log_override = p.command(&format!("logs.{component}"));
    let Some(path) = remote::log_file_path(&p.os, &p.wt_home, component, log_override) else {
        return json!({
            "type": "log",
            "ok": false,
            "detail": format!("未知的日志组件: {component}"),
            "component": component,
        });
    };

    let cmd = remote::log_tail_cmd(&p.os, &path, lines, grep);
    let res = channel.exec(&cmd, Some(60));
    if res.exit_code != 0 {
        return json!({
            "type": "log",
            "ok": false,
            "detail": format!("读取日志失败（exit {}）", res.exit_code),
            "component": component,
            "path": path,
        });
    }

    let out_lines: Vec<&str> = res
        .stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    let ok = out_lines.is_empty(); // 无匹配行视为正常
    json!({
        "type": "log",
        "ok": ok,
        "component": component,
        "path": path,
        "grep": grep,
        "match_count": out_lines.len(),
        "matches": out_lines.iter().take(20).collect::<Vec<_>>(),
        "detail": format!("日志 '{component}' 匹配 {} 共 {} 行", grep.unwrap_or(""), out_lines.len()),
    })
}

fn check_api(channel: &dyn Channel, p: &Profile, step: &VerifyStep) -> Value {
    let target = step
        .target
        .clone()
        .unwrap_or_else(|| "wt.session.SessionHelper.getPrincipal".to_string());
    let r = helper::invoke(
        channel,
        &p.os,
        &p.wt_home,
        &["call", &target, "[]"],
        p,
        false,
        120,
        None,
        None,
    );
    let Ok(r) = r else {
        return json!({
            "type": "api",
            "ok": false,
            "detail": format!("API 调用异常: {}", r.unwrap_err()),
            "target": target,
        });
    };
    let ok = r.get("ok").and_then(Value::as_bool).unwrap_or(false);
    let error = r
        .get("payload")
        .and_then(|p| p.get("error"))
        .and_then(Value::as_str);
    json!({
        "type": "api",
        "ok": ok,
        "target": target,
        "detail": if ok { "ok".to_string() } else { error.unwrap_or("调用失败").to_string() },
    })
}

/// 按 project.verify 执行部署后验证，返回结果负载。
pub fn verify(profile_name: Option<&str>) -> WcResult<Value> {
    let p = config::get_profile(profile_name)?;
    let steps = p.project().verify_steps();

    if steps.is_empty() {
        return Err(WcError::msg(format!(
            "profile [{}] 未配置 project.verify 步骤，请执行 wc project init 或手动编辑",
            p.name
        ))
        .with_code(2));
    }

    let channel = session::open_channel(&p)?;
    let mut checks: Vec<Value> = Vec::new();
    let mut all_ok = true;
    for step in &steps {
        let result = match step.kind.as_str() {
            "status" => check_status(channel.as_ref(), &p, step),
            "log" => check_log(channel.as_ref(), &p, step),
            "api" => check_api(channel.as_ref(), &p, step),
            other => {
                json!({"type": other, "ok": false, "detail": format!("未知检查类型: {other}")})
            }
        };
        if result.get("ok").and_then(Value::as_bool) != Some(true) {
            all_ok = false;
        }
        checks.push(result);
    }
    channel.close();

    let failed: Vec<Value> = checks
        .iter()
        .filter(|c| c.get("ok").and_then(Value::as_bool) != Some(true))
        .cloned()
        .collect();
    let failed_count = failed.len();
    Ok(json!({
        "profile": p.name,
        "checks": checks,
        "overall": if all_ok { "passed" } else { "failed" },
        "failed_count": failed_count,
        "failed": if failed.is_empty() { Value::Null } else {
            json!(failed.iter().map(|c| c.get("detail").cloned().unwrap_or(Value::Null)).collect::<Vec<_>>())
        },
    }))
}
