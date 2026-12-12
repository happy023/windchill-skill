//! `wc deploy`：上传一个或多个文件/目录到 Windchill deploy 目录。

use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use serde_json::{Value, json};

use crate::config::Profile;
use crate::config::ProjectConfig;
use crate::error::{WcError, WcResult};
use crate::fs;
use crate::guard;
use crate::remote;
use crate::session;

/// 把一个本地路径展开为 (本地文件, 远端绝对路径) 列表。
///
/// 路径映射规则集中在 `fs::plan_remote_path`，`wc fs diff` 共用同一份实现。
pub fn plan_path(
    p: &Profile,
    pc: &ProjectConfig<'_>,
    deploy_base: &str,
    local_path: &str,
    target: Option<&str>,
    strip: usize,
) -> WcResult<Vec<(PathBuf, String)>> {
    let local = crate::fs::resolve_lexical(Path::new(local_path));
    let (is_dir, files): (bool, Vec<PathBuf>) = if local.is_dir() {
        let mut files: Vec<PathBuf> = walkdir::WalkDir::new(&local)
            .sort_by_file_name()
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .map(|e| e.into_path())
            .collect();
        files.sort();
        if files.is_empty() {
            return Err(WcError::msg(format!("本地目录为空: {local_path}"))
                .with_code(2)
                .with_extra("local", local.to_string_lossy()));
        }
        (true, files)
    } else if local.is_file() {
        (false, vec![local.clone()])
    } else {
        return Err(WcError::msg(format!("本地文件不存在: {local_path}"))
            .with_code(2)
            .with_extra("local", local_path));
    };

    Ok(files
        .into_iter()
        .map(|f| {
            let rp = fs::plan_remote_path(p, pc, deploy_base, &local, is_dir, &f, target, strip);
            (f, rp)
        })
        .collect())
}

/// 上传核心：返回结果负载（publish 编排复用，不打印）。
pub fn run_deploy(
    p: &Profile,
    paths: &[String],
    target: Option<&str>,
    strip: usize,
    yes: bool,
    force: bool,
) -> WcResult<Value> {
    if paths.is_empty() {
        return Err(
            WcError::msg("请指定要部署的文件或目录路径（禁止无路径全量部署）").with_code(2),
        );
    }

    let pc = p.project();
    let deploy_base = if p.deploy_dir.is_empty() {
        "deploy"
    } else {
        &p.deploy_dir
    };

    let mut planned: Vec<(PathBuf, String)> = Vec::new();
    for path in paths {
        planned.extend(plan_path(p, &pc, deploy_base, path, target, strip)?);
    }

    // 远端路径冲突检测
    let mut by_remote: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for (f, r) in &planned {
        by_remote
            .entry(r.clone())
            .or_default()
            .push(f.to_string_lossy().into_owned());
    }
    let conflicts: Vec<(&String, &Vec<String>)> = by_remote
        .iter()
        .filter(|(_, locs)| locs.len() > 1)
        .collect();
    if !conflicts.is_empty() {
        let detail = conflicts
            .iter()
            .take(3)
            .map(|(r, locs)| format!("{r} <- {locs:?}"))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(WcError::msg(format!("多个本地文件映射到同一远端路径: {detail}")).with_code(2));
    }

    let mut label: Vec<String> = paths
        .iter()
        .take(3)
        .map(|x| {
            Path::new(x)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| x.clone())
        })
        .collect();
    if paths.len() > 3 {
        label.push(format!("等 {} 项", paths.len()));
    }
    guard::require_write_confirm(
        &format!("deploy {}（{} 个文件）", label.join(", "), planned.len()),
        p.protected,
        &p.name,
        yes,
        force,
    )?;

    let channel = session::open_channel(p)?;
    let upload_result: WcResult<()> = (|| {
        let mut made_dirs: std::collections::HashSet<String> = Default::default();
        for (f, remote_path) in &planned {
            let parent_dir = remote::dirname(&p.os, remote_path);
            if !parent_dir.is_empty() && !made_dirs.contains(&parent_dir) {
                let mkdir_res = channel.exec(&remote::mkdir_cmd(&p.os, &parent_dir), None);
                if mkdir_res.exit_code != 0 && !mkdir_res.stderr.contains("File exists") {
                    return Err(WcError::msg(format!(
                        "创建远端目录失败: {parent_dir}\n{}",
                        if mkdir_res.stderr.trim().is_empty() {
                            mkdir_res.stdout.trim()
                        } else {
                            mkdir_res.stderr.trim()
                        }
                    ))
                    .with_code(mkdir_res.exit_code));
                }
                made_dirs.insert(parent_dir);
            }
            channel
                .upload(&f.to_string_lossy(), remote_path)
                .map_err(|e| WcError::msg(format!("上传失败 {remote_path}: {e}")))?;
        }
        Ok(())
    })();
    channel.close();
    upload_result?;

    let resolved_locals: Vec<String> = paths
        .iter()
        .map(|x| {
            crate::fs::resolve_lexical(Path::new(x))
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let total_size: u64 = planned
        .iter()
        .map(|(f, _)| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0))
        .sum();
    let files: Vec<Value> = planned
        .iter()
        .map(|(f, r)| {
            json!({
                "local": f.to_string_lossy(),
                "remote": r,
                "size": std::fs::metadata(f).map(|m| m.len()).unwrap_or(0),
            })
        })
        .collect();
    let mut result = serde_json::Map::new();
    result.insert("profile".into(), json!(p.name));
    result.insert("locals".into(), json!(resolved_locals));
    result.insert("deploy_dir".into(), json!(deploy_base));
    result.insert("count".into(), json!(planned.len()));
    result.insert("total_size".into(), json!(total_size));
    result.insert("files".into(), Value::Array(files));
    result.insert(
        "hint".into(),
        json!("MethodServer 重启后生效；若为热部署请使用 wc debug hot-deploy"),
    );
    // 单路径兼容旧字段
    if paths.len() == 1 {
        result.insert("local".into(), json!(resolved_locals[0]));
    }
    if planned.len() == 1 {
        result.insert("remote".into(), json!(planned[0].1.clone()));
        result.insert(
            "size".into(),
            json!(
                std::fs::metadata(&planned[0].0)
                    .map(|m| m.len())
                    .unwrap_or(0)
            ),
        );
    }
    Ok(Value::Object(result))
}

/// `wc deploy` 子命令。
#[derive(Subcommand, Debug)]
pub enum DeployCmd {
    #[command(hide = true)]
    Deploy(DeployArgs),
}

impl DeployCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            Self::Deploy(args) => args.run(),
        }
    }
}

#[derive(Args, Debug)]
pub struct DeployArgs {
    /// 要上传的本地文件或目录（可多个，禁止省略）
    #[arg(required = true)]
    paths: Vec<String>,
    /// 远端目标路径（相对 profile.deploy_dir）
    #[arg(short = 't', long)]
    target: Option<String>,
    /// 去掉本地路径前 N 层目录（0=保留完整相对路径）
    #[arg(long, default_value_t = 0)]
    strip: usize,
    #[arg(short = 'y', long)]
    yes: bool,
    #[arg(long)]
    force: bool,
    #[arg(short = 'p', long)]
    profile: Option<String>,
    #[arg(long)]
    pretty: bool,
}

impl DeployArgs {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        let Self {
            paths,
            target,
            strip,
            yes,
            force,
            profile,
            pretty,
        } = self;
        let p = session::resolve_profile(profile.as_deref())?;
        let payload = run_deploy(&p, paths, target.as_deref(), *strip, *yes, *force)?;
        Ok(crate::cli::Outcome::Emit(payload, *pretty))
    }
}
