//! 项目约定管理（D1）：解析、校验、显示和初始化 profile.project 段。

use std::path::Path;

use serde_json::{Value, json};

use crate::config;
use crate::error::{WcError, WcResult};

/// 输出 profile 的开发约定详情（返回负载）。
pub fn show(profile_name: Option<&str>) -> WcResult<Value> {
    let p = config::get_profile(profile_name)?;
    let pc = p.project();

    let mut data = serde_json::Map::new();
    data.insert("profile".into(), json!(p.name));
    data.insert("host".into(), json!(p.host));
    data.insert(
        "has_project_section".into(),
        json!(!p.project.as_object().is_none_or(serde_json::Map::is_empty)),
    );

    if !p.project.as_object().is_none_or(serde_json::Map::is_empty) {
        data.insert(
            "project".into(),
            json!({
                "root": pc.root(),
                "restart": pc.restart(),
                "artifacts": pc.artifacts().iter()
                    .map(|a| json!({"src": a.src, "target": a.target}))
                    .collect::<Vec<_>>(),
                "verify": pc.verify_steps().iter()
                    .map(|v| json!({
                        "type": v.kind,
                        "component": v.component,
                        "grep": v.grep,
                        "lines": v.lines,
                        "target": v.target,
                    }))
                    .collect::<Vec<_>>(),
            }),
        );
    }

    // 构建命令（来自 profile.commands.build）
    let build_cmd = p.command("build");
    match build_cmd {
        Some(cmd) => data.insert("build_command".into(), json!(cmd)),
        None => {
            data.insert("build_command".into(), Value::Null);
            data.insert(
                "missing_hint".into(),
                json!("未配置 build 命令，请执行 wc project init 或手动设置 commands.build"),
            )
        }
    };

    // 校验缺失项
    let mut gaps: Vec<String> = Vec::new();
    if !pc.has_root() {
        gaps.push("project.root 未设置".to_string());
    }
    if build_cmd.is_none() {
        gaps.push("commands.build 未设置".to_string());
    }
    data.insert("gaps".into(), json!(gaps));

    Ok(Value::Object(data))
}

/// 探测项目根目录，生成 project 段草稿并写入 profile（返回负载）。
pub fn init(root: Option<&str>, profile_name: Option<&str>, set_current: bool) -> WcResult<Value> {
    let mut p = config::get_profile(profile_name)?;

    // 确定项目根目录
    let root_path: std::path::PathBuf = match root {
        Some(r) => std::path::PathBuf::from(r),
        None => {
            let pc = p.project();
            if pc.has_root() {
                std::path::PathBuf::from(pc.root())
            } else {
                // 从当前目录 + 常见布局推断
                let cwd = std::env::current_dir().unwrap_or_default();
                if ["build.xml", "pom.xml", "build.gradle"]
                    .iter()
                    .any(|f| cwd.join(f).exists())
                {
                    cwd
                } else {
                    return Err(WcError::msg(
                        "未指定 --root 且当前目录未发现构建文件（build.xml/pom.xml/build.gradle），请显式指定 --root <项目目录>",
                    )
                    .with_code(2));
                }
            }
        }
    };

    if !root_path.is_dir() {
        return Err(
            WcError::msg(format!("项目目录不存在: {}", root_path.display()))
                .with_code(2)
                .with_extra("root", root_path.to_string_lossy()),
        );
    }

    // 探测构建文件并生成草稿
    let mut draft = config::detect_build_files(&root_path.to_string_lossy());

    // 如果已有 commands.build，保留不覆盖
    if let Some(existing_build) = p.command("build")
        && let Some(obj) = draft.as_object_mut()
    {
        obj.entry("commands".to_string())
            .or_insert_with(|| json!({}))["build"] = json!(existing_build);
    }

    // 如果已有 project 段的部分内容，保留
    let mut existing_project = p.project.clone();
    if let (Value::Object(m), Value::Object(d)) = (&mut existing_project, &draft) {
        for (k, v) in d {
            m.insert(k.clone(), v.clone());
        }
    }
    p.project = existing_project;
    let draft_build = draft
        .get("commands")
        .and_then(|c| c.get("build"))
        .and_then(Value::as_str)
        .unwrap_or("ant jc");
    p.commands["build"] = json!(draft_build);

    config::upsert_profile(&p, set_current)?;

    // 输出结果
    let pc = p.project();
    Ok(json!({
        "profile": p.name,
        "project_root": root_path.to_string_lossy(),
        "build_command": p.command("build"),
        "artifacts": pc.artifacts().iter()
            .map(|a| json!({"src": a.src, "target": a.target}))
            .collect::<Vec<_>>(),
        "restart": pc.restart(),
        "verify_steps": pc.verify_steps().iter().map(|v| v.kind.clone()).collect::<Vec<_>>(),
    }))
}

/// project 段校验（供 deploy/publish 前置检查）。
pub fn validate(profile_name: Option<&str>) -> WcResult<Vec<String>> {
    let p = config::get_profile(profile_name)?;
    Ok(config::validate_project(&p.project))
}

/// 判断路径是否目录（工具函数，供命令层）。
pub fn is_dir(path: &str) -> bool {
    Path::new(path).is_dir()
}
