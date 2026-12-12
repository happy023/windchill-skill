//! 远端文件系统操作（SFTP）：列目录 / stat / 下载 / 上传 / 本地-远端比对。
//!
//! 供 `wc fs`、`wc deploy` 与 lib API 共用；错误以 [`FsError`] 表达，
//! 不直接退出进程（CLI 层统一转 JSON）。
//!
//! 部署路径映射（`plan_remote_path` / `deploy_remote_base`）也放在这里：
//! `wc deploy` 与 `wc fs diff` 必须算出完全一致的远端路径，否则 diff 的结论
//! 对不上实际部署行为，所以两者共用同一份实现。

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::config::{Profile, ProjectConfig};
use crate::error::WcError;
use crate::remote;
use crate::ssh::Channel;

pub const DEFAULT_LS_LIMIT: i64 = 2000;
pub const MAX_LS_LIMIT: i64 = 10000;

// fs diff：远端遍历上限，防止误指到 WT_HOME 根目录时把服务器拖死
pub const MAX_DIFF_ENTRIES: usize = 20000;
// mtime 比对的容差秒数（SFTP / 文件系统时间戳精度不一）
pub const MTIME_TOLERANCE: f64 = 2.0;
// 默认超过这个大小只比 size 不比 hash（远端算 hash 要传整个文件）
pub const DEFAULT_HASH_LIMIT: i64 = 20 * 1024 * 1024;

/// 可按文件类型自动推断的部署子目录（相对 deploy_dir），与 wc deploy 一致
pub const DEPLOY_SUBDIR_JAR: &str = "codebase";
pub const DEPLOY_SUBDIR_CLASS: &str = "codebase";

pub const DIFF_MODES: [&str; 3] = ["size", "mtime", "hash"];

/// 文件系统操作错误（路径 / SFTP / 护栏）。
#[derive(Debug, Clone)]
pub struct FsError {
    pub message: String,
    pub code: i32,
    pub extra: Map<String, Value>,
}

impl FsError {
    pub fn msg(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: 1,
            extra: Map::new(),
        }
    }

    pub fn code(mut self, code: i32) -> Self {
        self.code = code;
        self
    }

    pub fn extra(mut self, key: &str, value: impl serde::Serialize) -> Self {
        self.extra.insert(
            key.to_string(),
            serde_json::to_value(value).unwrap_or(Value::Null),
        );
        self
    }
}

impl From<FsError> for WcError {
    fn from(e: FsError) -> WcError {
        WcError {
            message: e.message,
            code: e.code,
            extra: e.extra,
            silent: false,
        }
    }
}

type FsResult<T> = Result<T, FsError>;

/// 跨平台"resolve"：绝对化 + 尽量规范化（不要求路径存在，对齐 Python Path.resolve）。
pub fn resolve_lexical(path: &Path) -> PathBuf {
    let expanded = if path.starts_with("~") {
        if let Some(home) = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
        {
            home.join(path.strip_prefix("~").unwrap_or(path))
        } else {
            path.to_path_buf()
        }
    } else {
        path.to_path_buf()
    };
    let absolute = if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir().unwrap_or_default().join(expanded)
    };
    if let Ok(canon) = absolute.canonicalize() {
        return strip_verbatim(&canon);
    }
    // 不存在的路径做词法规范化
    let mut out = PathBuf::new();
    for comp in absolute.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    strip_verbatim(&out)
}

/// 剥离 Windows canonicalize 产生的 verbatim 前缀（`\\?\C:\` → `C:\`）。
fn strip_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    p.to_path_buf()
}

fn path_components(p: &Path) -> Vec<String> {
    p.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect()
}

/// 解析远端路径：空/`.` → WT_HOME；相对路径按 WT_HOME；绝对路径原样。
pub fn resolve_fs_path(profile: &Profile, path: Option<&str>) -> FsResult<String> {
    if profile.wt_home.is_empty() {
        return Err(FsError::msg(format!("profile [{}] 缺少 wt_home", profile.name)).code(2));
    }
    let raw = path.unwrap_or("").trim().to_string();
    if raw.is_empty() || raw == "." || raw == "./" || raw == ".\\" {
        return Ok(profile.wt_home.clone());
    }
    reject_dotdot(&raw)?;
    Ok(remote::resolve_path(&profile.os, &profile.wt_home, &raw))
}

fn reject_dotdot(path: &str) -> FsResult<()> {
    let has_dotdot = path.split(['/', '\\']).any(|p| p == "..");
    if has_dotdot {
        return Err(FsError::msg("路径不允许包含 '..'")
            .code(2)
            .extra("path", path));
    }
    Ok(())
}

/// 从远端路径提取文件名（兼容 Windows \ 与 Linux /）。
pub fn remote_basename(remote_path: &str) -> FsResult<String> {
    let parts: Vec<&str> = remote_path
        .split(['/', '\\'])
        .filter(|p| !p.is_empty())
        .collect();
    match parts.last() {
        Some(name) => Ok(name.to_string()),
        None => Err(
            FsError::msg(format!("无法从远端路径解析文件名: {remote_path}"))
                .code(2)
                .extra("remote", remote_path),
        ),
    }
}

/// 解析本地下载保存路径。
///
/// - local_path 缺省 → 当前目录 + 远端文件名
/// - local_path 是已存在目录或以 / \ 结尾 → 目录 + 远端文件名
/// - 否则 → 直接作为目标文件路径
pub fn resolve_local_path(remote_path: &str, local_path: Option<&str>) -> FsResult<PathBuf> {
    let base = remote_basename(remote_path)?;
    let Some(local_path) = local_path.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(resolve_lexical(
            &std::env::current_dir().unwrap_or_default().join(base),
        ));
    };
    let p = resolve_lexical(Path::new(local_path));
    if local_path.ends_with('/') || local_path.ends_with('\\') || p.is_dir() {
        return Ok(resolve_lexical(&p.join(base)));
    }
    Ok(p)
}

fn join_child(os_type: &str, parent: &str, name: &str) -> String {
    remote::join(os_type, &[parent, name])
}

fn entry_json(name: &str, path: &str, kind: &str, size: Option<u64>, mtime: Option<f64>) -> Value {
    json!({
        "name": name,
        "path": path,
        "kind": kind,
        "size": if kind == "dir" { Value::Null } else { json!(size) },
        "mtime": mtime,
    })
}

/// 列出远端目录一层内容（SFTP）。目录在前，按名称排序。
pub fn list_dir(
    channel: &dyn Channel,
    profile: &Profile,
    path: Option<&str>,
    limit: i64,
) -> FsResult<Value> {
    if !(1..=MAX_LS_LIMIT).contains(&limit) {
        return Err(
            FsError::msg(format!("limit 需在 1-{MAX_LS_LIMIT} 之间: {limit}"))
                .code(2)
                .extra("limit", limit),
        );
    }
    let remote_path = resolve_fs_path(profile, path)?;
    let st = channel.stat(&remote_path).map_err(|_| {
        FsError::msg(format!("远端路径不存在或无法访问: {remote_path}")).extra("path", &remote_path)
    })?;
    if st.kind != crate::ssh::AttrKind::Dir {
        return Err(FsError::msg(format!("不是目录: {remote_path}"))
            .code(2)
            .extra("path", &remote_path)
            .extra("kind", st.kind.as_str()));
    }
    let attrs = channel.listdir_attr(&remote_path).map_err(|e| {
        FsError::msg(format!("列目录失败: {remote_path}: {e}")).extra("path", &remote_path)
    })?;

    type LsEntry = (String, String, String, Option<u64>, Option<f64>);
    let mut entries: Vec<LsEntry> = attrs
        .iter()
        .map(|a| {
            (
                a.name.clone(),
                join_child(&profile.os, &remote_path, &a.name),
                a.kind.as_str().to_string(),
                a.size,
                a.mtime,
            )
        })
        .collect();
    // 目录在前，按名称（小写）排序
    entries.sort_by(|a, b| {
        let dir_a = if a.2 == "dir" { 0 } else { 1 };
        let dir_b = if b.2 == "dir" { 0 } else { 1 };
        (dir_a, a.0.to_lowercase()).cmp(&(dir_b, b.0.to_lowercase()))
    });
    let truncated = entries.len() as i64 > limit;
    if truncated {
        entries.truncate(limit as usize);
    }
    let entry_values: Vec<Value> = entries
        .iter()
        .map(|(name, path, kind, size, mtime)| entry_json(name, path, kind, *size, *mtime))
        .collect();
    Ok(json!({
        "ok": true,
        "profile": profile.name,
        "host": profile.host,
        "path": remote_path,
        "wt_home": profile.wt_home,
        "entries": entry_values,
        "count": entry_values.len(),
        "truncated": truncated,
        "limit": limit,
    }))
}

/// 查看远端路径元数据。
pub fn stat_path(channel: &dyn Channel, profile: &Profile, path: Option<&str>) -> FsResult<Value> {
    let remote_path = resolve_fs_path(profile, path)?;
    let st = channel.stat(&remote_path).map_err(|_| {
        FsError::msg(format!("远端路径不存在或无法访问: {remote_path}")).extra("path", &remote_path)
    })?;
    Ok(json!({
        "ok": true,
        "profile": profile.name,
        "host": profile.host,
        "path": remote_path,
        "name": st.name,
        "kind": st.kind.as_str(),
        "size": if st.kind == crate::ssh::AttrKind::Dir { Value::Null } else { json!(st.size) },
        "mtime": st.mtime,
    }))
}

/// SFTP 下载单个文件到本地。
pub fn download_file(
    channel: &dyn Channel,
    profile: &Profile,
    remote_path: &str,
    local_path: Option<&str>,
) -> FsResult<Value> {
    let remote_file = resolve_fs_path(profile, Some(remote_path))?;
    let st = channel.stat(&remote_file).map_err(|_| {
        FsError::msg(format!("远端文件不存在: {remote_file}")).extra("remote", &remote_file)
    })?;
    if st.kind == crate::ssh::AttrKind::Dir {
        return Err(FsError::msg(format!(
            "远端是目录，无法用 download 下载（请逐文件下载）: {remote_file}"
        ))
        .code(2)
        .extra("remote", &remote_file));
    }
    let local = resolve_local_path(&remote_file, local_path)?;
    let start = std::time::Instant::now();
    if let Some(parent) = local.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    channel
        .download(&remote_file, &local.to_string_lossy())
        .map_err(|e| {
            FsError::msg(format!("下载失败: {e}"))
                .extra("remote", &remote_file)
                .extra("local", local.to_string_lossy())
        })?;
    let size_bytes = if local.is_file() {
        std::fs::metadata(&local).map(|m| m.len()).unwrap_or(0)
    } else {
        0
    };
    Ok(json!({
        "ok": true,
        "profile": profile.name,
        "host": profile.host,
        "remote": remote_file,
        "local": local.to_string_lossy(),
        "size_bytes": size_bytes,
        "duration_ms": start.elapsed().as_millis() as u64,
    }))
}

/// SFTP 上传单个本地文件到远端（可覆盖）。需 `yes`；protected 另需 `force`。
pub fn upload_file(
    channel: &dyn Channel,
    profile: &Profile,
    local_path: &str,
    remote_path: &str,
    yes: bool,
    force: bool,
) -> FsResult<Value> {
    let local = resolve_lexical(Path::new(local_path));
    if !local.is_file() {
        return Err(FsError::msg(format!("本地文件不存在: {}", local.display()))
            .code(2)
            .extra("local", local.to_string_lossy()));
    }

    let mut remote_file = resolve_fs_path(profile, Some(remote_path))?;
    // 若远端路径以分隔符结尾或已是目录，则作为目录 + 本地文件名
    match channel.stat(&remote_file) {
        Ok(st) => {
            if st.kind == crate::ssh::AttrKind::Dir {
                remote_file = join_child(
                    &profile.os,
                    &remote_file,
                    &local.file_name().expect("有文件名").to_string_lossy(),
                );
            }
        }
        Err(_) => {
            if remote_path.trim_end().ends_with('/') || remote_path.trim_end().ends_with('\\') {
                remote_file = join_child(
                    &profile.os,
                    &remote_file,
                    &local.file_name().expect("有文件名").to_string_lossy(),
                );
            }
        }
    }

    if !yes {
        return Err(FsError::msg(format!(
            "fs upload → {remote_file} 属于危险操作，如确认执行请加 --yes"
        ))
        .code(2)
        .extra("action", "fs upload")
        .extra("remote", &remote_file));
    }
    if profile.protected && !force {
        return Err(FsError::msg(format!(
            "profile [{}] 标记为 protected，危险操作需同时加 --force 二次确认",
            profile.name
        ))
        .code(2)
        .extra("action", "fs upload")
        .extra("remote", &remote_file));
    }

    let parent = remote::dirname(&profile.os, &remote_file);
    let start = std::time::Instant::now();
    if !parent.is_empty() {
        let mkdir_res = channel.exec(&remote::mkdir_cmd(&profile.os, &parent), Some(60));
        if mkdir_res.exit_code != 0 && !mkdir_res.stderr.contains("File exists") {
            let detail = if mkdir_res.stderr.trim().is_empty() {
                mkdir_res.stdout.trim()
            } else {
                mkdir_res.stderr.trim()
            };
            return Err(FsError::msg(format!(
                "创建远端目录失败: {parent}{}",
                if detail.is_empty() {
                    String::new()
                } else {
                    format!("\n{detail}")
                }
            ))
            .extra("remote", &parent));
        }
    }
    channel
        .upload(&local.to_string_lossy(), &remote_file)
        .map_err(|e| {
            FsError::msg(format!("上传失败: {e}"))
                .extra("local", local.to_string_lossy())
                .extra("remote", &remote_file)
        })?;
    let size_bytes = std::fs::metadata(&local).map(|m| m.len()).unwrap_or(0);
    Ok(json!({
        "ok": true,
        "profile": profile.name,
        "host": profile.host,
        "local": local.to_string_lossy(),
        "remote": remote_file,
        "size_bytes": size_bytes,
        "duration_ms": start.elapsed().as_millis() as u64,
    }))
}

// --------------------------------------------------------------------------
// 部署路径映射：wc deploy 与 wc fs diff 共用
// --------------------------------------------------------------------------

fn file_stem(file: &Path) -> String {
    file.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn file_suffix(file: &Path) -> String {
    file.extension()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// 把本地根下的某个文件映射成远端绝对路径。
///
/// 相对路径起算规则（与 `wc deploy` 的文档一致）：
/// 1. 配置了 `project.root` 就以它为基准，否则以 `local_root` 为基准
/// 2. 单文件只取文件名（平铺），目录保持内部结构
/// 3. `--strip N` 去掉前 N 层
/// 4. `.jar` / `.class` 自动加 `codebase/` 前缀（除非显式 `--target`）
///
/// `deploy_base` 是 `<WT_HOME>/` 之后的部署根（profile.deploy_dir）。
#[allow(clippy::too_many_arguments)] // 与 wc deploy 共用签名
pub fn plan_remote_path(
    profile: &Profile,
    pc: &ProjectConfig<'_>,
    deploy_base: &str,
    local_root: &Path,
    is_dir: bool,
    file: &Path,
    target: Option<&str>,
    strip: usize,
) -> String {
    let rel: String = if let Some(target) = target {
        if is_dir {
            let rel_parts = path_components(file.strip_prefix(local_root).unwrap_or(file));
            let refs: Vec<&str> = rel_parts.iter().map(String::as_str).collect();
            let mut all = vec![target];
            all.extend(refs);
            remote::join(&profile.os, &all)
        } else {
            // 多文件共用 --target 时 target 当目录前缀，追加文件名；
            // 单文件且 target 已含文件名时直接用 target
            let name = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if target.ends_with(&name)
                || target
                    .trim_end_matches(['/', '\\'])
                    .ends_with(&file_stem(file))
            {
                target.to_string()
            } else {
                remote::join(&profile.os, &[target, &name])
            }
        }
    } else {
        let mut rel_parts: Vec<String> = if pc.has_root() {
            let root = resolve_lexical(Path::new(&pc.root()));
            match file.strip_prefix(&root) {
                Ok(rest) => path_components(rest),
                Err(_) => {
                    if is_dir {
                        path_components(file.strip_prefix(local_root).unwrap_or(file))
                    } else {
                        vec![
                            file.file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        ]
                    }
                }
            }
        } else if is_dir {
            path_components(file.strip_prefix(local_root).unwrap_or(file))
        } else {
            vec![
                file.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ]
        };

        if strip > 0 && rel_parts.len() > strip {
            rel_parts = rel_parts[strip..].to_vec();
        } else if strip >= rel_parts.len() {
            rel_parts = vec![
                file.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ];
        }

        let ext = file_suffix(file);
        if (ext == "jar" || ext == "class") && !rel_parts.is_empty() {
            let has_codebase = rel_parts
                .iter()
                .any(|part| part.to_lowercase().trim_end_matches(['/', '\\']) == "codebase");
            if !has_codebase {
                let mut prefixed = vec!["codebase".to_string()];
                prefixed.extend(rel_parts);
                rel_parts = prefixed;
            }
        }

        let refs: Vec<&str> = rel_parts.iter().map(String::as_str).collect();
        remote::join(&profile.os, &refs)
    };

    let parts: Vec<&str> = rel
        .trim_matches(['/', '\\'])
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .collect();
    let mut all = vec![profile.wt_home.as_str(), deploy_base];
    all.extend(parts);
    remote::join(&profile.os, &all)
}

/// 本地根路径自身对应的远端目录（fs diff 遍历远端一侧时用）。
///
/// 单文件：就是该文件的远端路径（委托 `plan_remote_path`）。
/// 目录：**目录名不进远端路径**——`wc deploy` 把目录内容平铺进部署根，
/// 所以远端根就是 `<WT_HOME>/<deploy_base>`（或 `--target` 指定的前缀）。
pub fn deploy_remote_base(
    profile: &Profile,
    pc: &ProjectConfig<'_>,
    deploy_base: &str,
    local_root: &Path,
    is_dir: bool,
    target: Option<&str>,
    strip: usize,
) -> String {
    if !is_dir {
        return plan_remote_path(
            profile,
            pc,
            deploy_base,
            local_root,
            is_dir,
            local_root,
            target,
            strip,
        );
    }
    if let Some(target) = target {
        let parts: Vec<&str> = target
            .trim_matches(['/', '\\'])
            .split(['/', '\\'])
            .filter(|s| !s.is_empty())
            .collect();
        let mut all = vec![profile.wt_home.as_str(), deploy_base];
        all.extend(parts);
        return remote::join(&profile.os, &all);
    }
    remote::join(&profile.os, &[&profile.wt_home, deploy_base])
}

/// 本地文件 sha256（分块读，避免大文件吃满内存）。
pub fn local_file_sha256(path: &Path) -> FsResult<String> {
    let mut file =
        std::fs::File::open(path).map_err(|e| FsError::msg(format!("读取本地文件失败: {e}")))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| FsError::msg(format!("读取本地文件失败: {e}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

static HEX64_RE: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"^[0-9a-fA-F]{64}$").expect("hex64"));

/// 从远端 hash 命令输出里取出 sha256 十六进制。
///
/// Windows `certutil -hashfile` 的输出带本地化文案，但 hex 那行是固定的
/// 64 位十六进制——按形状取，不依赖英文。
pub fn parse_sha256_output(text: &str) -> Option<String> {
    for line in text.lines() {
        let token = line.trim().split(' ').next().unwrap_or("");
        if HEX64_RE.is_match(token) {
            return Some(token.to_lowercase());
        }
    }
    None
}

// --------------------------------------------------------------------------
// wc fs diff：本地与远端比对
// --------------------------------------------------------------------------

/// SFTP stat 的精简结果。
#[derive(Debug, Clone, Copy)]
struct RemoteStat {
    size: Option<u64>,
    mtime: Option<f64>,
}

fn remote_stat(channel: &dyn Channel, path: &str) -> Option<RemoteStat> {
    let st = channel.stat(path).ok()?;
    Some(RemoteStat {
        size: st.size,
        mtime: st.mtime,
    })
}

fn remote_sha256(channel: &dyn Channel, os_type: &str, path: &str) -> Option<String> {
    let res = channel.exec(&remote::file_hash_cmd(os_type, path), Some(180));
    if res.exit_code != 0 {
        return None;
    }
    parse_sha256_output(&format!("{}\n{}", res.stdout, res.stderr))
}

/// 递归列出远端目录下的所有文件（相对 root 的 posix 风格键 → stat）。
fn walk_remote(
    channel: &dyn Channel,
    profile: &Profile,
    root: &str,
    limit: usize,
) -> (BTreeMap<String, RemoteStat>, bool) {
    let mut files: BTreeMap<String, RemoteStat> = BTreeMap::new();
    let mut truncated = false;
    let mut stack = vec![(String::new(), root.to_string())];
    while let Some((rel, cur)) = stack.pop() {
        let Ok(attrs) = channel.listdir_attr(&cur) else {
            continue;
        };
        for a in attrs {
            let child_rel = if rel.is_empty() {
                a.name.clone()
            } else {
                format!("{rel}/{}", a.name)
            };
            if files.len() >= limit {
                truncated = true;
                return (files, truncated);
            }
            match a.kind {
                crate::ssh::AttrKind::Dir => {
                    stack.push((child_rel, join_child(&profile.os, &cur, &a.name)));
                }
                crate::ssh::AttrKind::File => {
                    files.insert(
                        child_rel,
                        RemoteStat {
                            size: a.size,
                            mtime: a.mtime,
                        },
                    );
                }
                crate::ssh::AttrKind::Other => {}
            }
        }
    }
    (files, truncated)
}

fn mtime_differs(local_mtime: f64, remote_mtime: Option<f64>) -> bool {
    match remote_mtime {
        None => true,
        Some(rm) => (local_mtime - rm).abs() > MTIME_TOLERANCE,
    }
}

/// 按 mode 判断两侧是否一致；返回不一致原因，一致返回 None。
fn compare(mode: &str, lstat_size: u64, lstat_mtime: f64, rstat: &RemoteStat) -> Option<String> {
    if let Some(rsize) = rstat.size
        && lstat_size != rsize
    {
        return Some(format!("size 不一致（本地 {lstat_size} / 远端 {rsize}）"));
    }
    if mode == "size" {
        return None;
    }
    if mode == "mtime" {
        if mtime_differs(lstat_mtime, rstat.mtime) {
            return Some("mtime 不一致".to_string());
        }
        return None;
    }
    // hash 模式：先按 size 初筛，真正的 hash 在调用处算
    None
}

fn diff_hint(counts: &Map<String, Value>, has_actionable: bool) -> Option<String> {
    let only_remote = counts
        .get("only_remote")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let only_local = counts
        .get("only_local")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let differ = counts.get("differ").and_then(Value::as_i64).unwrap_or(0);
    if !has_actionable {
        if only_remote > 0 {
            return Some(
                "本地侧与远端一致；only_remote 是仅存在于远端的文件（可考虑清理）".to_string(),
            );
        }
        return None;
    }
    if only_local > 0 && differ > 0 {
        return Some(format!(
            "{only_local} 个仅本地 + {differ} 个内容不同，用 `wc deploy <local> --yes` 上传（会全量覆盖，不只传差异）"
        ));
    }
    if only_local > 0 {
        return Some(format!(
            "{only_local} 个文件远端还没有，用 `wc deploy <local> --yes` 上传"
        ));
    }
    Some(format!(
        "{differ} 个文件内容不同，用 `wc deploy <local> --yes` 重新上传"
    ))
}

/// 比对本地文件/目录与远端对应内容，输出只本地 / 只远端 / 有差异三组清单。
///
/// 远端侧路径：给了 `remote_path` 就用它，否则按 `wc deploy` 的映射规则
/// 推导（共用 `plan_remote_path`，保证结论和实际部署行为一致）。
#[allow(clippy::too_many_arguments)]
pub fn diff_local_remote(
    channel: &dyn Channel,
    profile: &Profile,
    local_path: &str,
    remote_path: Option<&str>,
    mode: &str,
    target: Option<&str>,
    strip: usize,
    hash_limit: i64,
    include_same: bool,
    ignore: &[String],
) -> FsResult<Value> {
    if !DIFF_MODES.contains(&mode) {
        return Err(
            FsError::msg(format!("mode 需为 {} 之一: {mode}", DIFF_MODES.join("/")))
                .code(2)
                .extra("mode", mode),
        );
    }

    let local_root = resolve_lexical(Path::new(local_path));
    if !local_root.exists() {
        return Err(
            FsError::msg(format!("本地路径不存在: {}", local_root.display()))
                .code(2)
                .extra("local", local_root.to_string_lossy()),
        );
    }

    let pc = profile.project();
    let deploy_base = if profile.deploy_dir.is_empty() {
        "deploy"
    } else {
        &profile.deploy_dir
    };
    let is_dir = local_root.is_dir();

    let local_files: Vec<PathBuf> = if is_dir {
        let mut files: Vec<PathBuf> = walkdir::WalkDir::new(&local_root)
            .sort_by_file_name()
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .map(|e| e.into_path())
            .collect();
        files.sort();
        if files.is_empty() {
            return Err(
                FsError::msg(format!("本地目录为空: {}", local_root.display()))
                    .code(2)
                    .extra("local", local_root.to_string_lossy()),
            );
        }
        files
    } else {
        vec![local_root.clone()]
    };

    let explicit_remote = match remote_path {
        Some(r) if !r.trim().is_empty() => Some(resolve_fs_path(profile, Some(r))?),
        _ => None,
    };

    let remote_root = match &explicit_remote {
        Some(explicit) => {
            let base_is_dir = channel
                .stat(explicit)
                .map(|st| st.kind == crate::ssh::AttrKind::Dir)
                .unwrap_or(false);
            if base_is_dir {
                explicit.clone()
            } else {
                remote::dirname(&profile.os, explicit)
            }
        }
        None => deploy_remote_base(
            profile,
            &pc,
            deploy_base,
            &local_root,
            is_dir,
            target,
            strip,
        ),
    };

    let should_ignore = |f: &Path| -> bool {
        if ignore.is_empty() {
            return false;
        }
        let posix = f.to_string_lossy().replace('\\', "/");
        ignore
            .iter()
            .any(|pat| !pat.is_empty() && posix.contains(pat.as_str()))
    };

    // ---- 本地 -> 预期远端路径 ----
    let mut expected: BTreeMap<String, PathBuf> = BTreeMap::new();
    for f in &local_files {
        if should_ignore(f) {
            continue;
        }
        let rp = match &explicit_remote {
            Some(explicit) => {
                if is_dir {
                    let rel_parts = path_components(f.strip_prefix(&local_root).unwrap_or(f));
                    let refs: Vec<&str> = rel_parts.iter().map(String::as_str).collect();
                    join_child(&profile.os, explicit, &remote::join(&profile.os, &refs))
                } else {
                    explicit.clone()
                }
            }
            None => plan_remote_path(
                profile,
                &pc,
                deploy_base,
                &local_root,
                is_dir,
                f,
                target,
                strip,
            ),
        };
        expected.insert(rp, f.clone());
    }

    // 远端侧只在目录比对时需要遍历；单文件比对只 stat 那一个路径
    let (remote_files, remote_truncated) = if is_dir {
        walk_remote(channel, profile, &remote_root, MAX_DIFF_ENTRIES)
    } else {
        (BTreeMap::new(), false)
    };

    let mut only_local: Vec<Value> = Vec::new();
    let mut differ: Vec<Value> = Vec::new();
    let mut same: Vec<Value> = Vec::new();
    let mut errors: Vec<Value> = Vec::new();
    let mut unhashed = 0usize;

    for (rp, f) in &expected {
        let Ok(lmeta) = std::fs::metadata(f) else {
            errors.push(json!({
                "local": f.to_string_lossy(),
                "reason": format!("读取本地文件失败: {}", f.display()),
            }));
            continue;
        };
        let lsize = lmeta.len();
        let lmtime = lmeta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);

        let mut entry = Map::new();
        entry.insert("local".into(), json!(f.to_string_lossy()));
        entry.insert("remote".into(), json!(rp));
        entry.insert("local_size".into(), json!(lsize));

        let Some(rstat) = remote_stat(channel, rp) else {
            entry.insert("reason".into(), json!("远端不存在"));
            entry.insert("local_mtime".into(), json!(lmtime));
            only_local.push(Value::Object(entry));
            continue;
        };

        entry.insert("remote_size".into(), json!(rstat.size));
        entry.insert("remote_mtime".into(), json!(rstat.mtime));
        entry.insert("local_mtime".into(), json!(lmtime));

        let mut reason = compare(mode, lsize, lmtime, &rstat);
        if reason.is_none() && mode == "hash" {
            // size 一致在 hash 模式下 **不能** 判为相同：必须真算 hash。
            // 超过 hash_limit 时才退化成"按 size 认为一致"并标注跳过。
            if (lsize as i64) > hash_limit {
                entry.insert(
                    "reason".into(),
                    json!(format!("size 一致（>{hash_limit} 字节跳过 hash 比对）")),
                );
                entry.insert("hash_skipped".into(), json!(true));
                unhashed += 1;
                same.push(Value::Object(entry));
                continue;
            }
            let lh = local_file_sha256(f).ok();
            let rh = remote_sha256(channel, &profile.os, rp);
            entry.insert("local_sha256".into(), json!(lh));
            entry.insert("remote_sha256".into(), json!(rh));
            match rh {
                None => {
                    entry.insert(
                        "reason".into(),
                        json!("远端 sha256 计算失败，仅按 size 判定为一致"),
                    );
                    entry.insert("hash_skipped".into(), json!(true));
                    unhashed += 1;
                    same.push(Value::Object(entry));
                    continue;
                }
                Some(rh) => {
                    reason = if lh.as_deref() == Some(rh.as_str()) {
                        None
                    } else {
                        Some("sha256 不一致".to_string())
                    };
                }
            }
        }

        if let Some(reason) = reason {
            entry.insert("reason".into(), json!(reason));
            differ.push(Value::Object(entry));
        } else if include_same {
            same.push(Value::Object(entry));
        }
    }

    // ---- 只远端：本地没有对应文件 ----
    let mut only_remote: Vec<Value> = Vec::new();
    if is_dir && !remote_truncated {
        for (rel, st) in &remote_files {
            let rel_parts: Vec<&str> = rel.split('/').collect();
            let mut all = vec![remote_root.as_str()];
            all.extend(rel_parts);
            let full = remote::join(&profile.os, &all);
            if expected.contains_key(&full) {
                continue;
            }
            let mut entry = Map::new();
            entry.insert("remote".into(), json!(full));
            entry.insert("relpath".into(), json!(rel));
            if let Some(size) = st.size {
                entry.insert("remote_size".into(), json!(size));
            }
            if let Some(mtime) = st.mtime {
                entry.insert("remote_mtime".into(), json!(mtime));
            }
            only_remote.push(Value::Object(entry));
        }
    }

    let counts = json!({
        "only_local": only_local.len(),
        "only_remote": only_remote.len(),
        "differ": differ.len(),
        "same": same.len(),
        "unhashed": unhashed,
    });
    let has_actionable = !only_local.is_empty() || !differ.is_empty();
    let mut result = Map::new();
    result.insert(
        "ok".into(),
        json!(!(has_actionable || !only_remote.is_empty())),
    );
    result.insert("profile".into(), json!(profile.name));
    result.insert("host".into(), json!(profile.host));
    result.insert("local".into(), json!(local_root.to_string_lossy()));
    result.insert("remote".into(), json!(remote_root));
    result.insert(
        "remote_source".into(),
        json!(if explicit_remote.is_some() {
            "explicit"
        } else {
            "deploy-mapping"
        }),
    );
    result.insert("mode".into(), json!(mode));
    result.insert("hash_limit".into(), json!(hash_limit));
    result.insert("counts".into(), counts.clone());
    result.insert("only_local".into(), json!(only_local));
    result.insert("only_remote".into(), json!(only_remote));
    result.insert("differ".into(), json!(differ));
    if include_same {
        result.insert("same".into(), json!(same));
    }
    if !errors.is_empty() {
        result.insert("errors".into(), json!(errors));
    }
    if remote_truncated {
        result.insert("truncated".into(), json!(true));
        result.insert(
            "hint".into(),
            json!(format!(
                "远端文件超过 {MAX_DIFF_ENTRIES} 个，only_remote 可能不全"
            )),
        );
    }
    result.insert(
        "hint".into(),
        json!(diff_hint(
            counts.as_object().expect("counts"),
            has_actionable
        )),
    );
    Ok(Value::Object(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_fs_path_variants() {
        let p = Profile {
            name: "dev".into(),
            wt_home: "/opt/ptc/Windchill_12.0".into(),
            os: "linux".into(),
            ..Default::default()
        };
        assert_eq!(resolve_fs_path(&p, None).unwrap(), p.wt_home);
        assert_eq!(resolve_fs_path(&p, Some(".")).unwrap(), p.wt_home);
        assert_eq!(
            resolve_fs_path(&p, Some("logs/a.log")).unwrap(),
            "/opt/ptc/Windchill_12.0/logs/a.log"
        );
        assert_eq!(
            resolve_fs_path(&p, Some("/etc/hosts")).unwrap(),
            "/etc/hosts"
        );
        assert!(resolve_fs_path(&p, Some("../escape")).unwrap_err().code == 2);
        // 缺 wt_home
        let p2 = Profile {
            name: "x".into(),
            ..Default::default()
        };
        assert!(resolve_fs_path(&p2, Some("a")).is_err());
    }

    #[test]
    fn remote_basename_ok() {
        assert_eq!(remote_basename("/opt/ptc/x/y.log").unwrap(), "y.log");
        assert_eq!(remote_basename("D:\\ptc\\x\\y.log").unwrap(), "y.log");
        assert!(remote_basename("").is_err());
    }

    #[test]
    fn parse_sha256_output_shapes() {
        // Linux sha256sum
        assert_eq!(parse_sha256_output("abc123def  /w/file"), None);
        let certutil = "SHA256 hash of D:\\x.jar:\n\
                        aabbccddeeff00112233445566778899aabbccddeeff00112233445566778899\n\
                        CertUtil: -hashfile command completed successfully.\n";
        assert_eq!(
            parse_sha256_output(certutil).as_deref(),
            Some("aabbccddeeff00112233445566778899aabbccddeeff00112233445566778899")
        );
        let sha256sum = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  /w/f\n";
        assert_eq!(
            parse_sha256_output(sha256sum).as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
    }

    #[test]
    fn plan_remote_path_single_file_flat() {
        let p = Profile {
            name: "dev".into(),
            wt_home: "/w".into(),
            os: "linux".into(),
            deploy_dir: "deploy".into(),
            ..Default::default()
        };
        let pc = p.project();

        // 单文件平铺取文件名
        let root = Path::new("/tmp/proj");
        let file = Path::new("/tmp/proj/Foo.class");
        assert_eq!(
            plan_remote_path(&p, &pc, "deploy", root, false, file, None, 0),
            "/w/deploy/codebase/Foo.class"
        );
        // 显式 target 直接用（已含文件名）
        assert_eq!(
            plan_remote_path(
                &p,
                &pc,
                "deploy",
                root,
                false,
                file,
                Some("codebase/Foo.class"),
                0
            ),
            "/w/deploy/codebase/Foo.class"
        );
        // target 当目录前缀
        assert_eq!(
            plan_remote_path(&p, &pc, "deploy", root, false, file, Some("xconf"), 0),
            "/w/deploy/xconf/Foo.class"
        );
    }

    #[test]
    fn plan_remote_path_strip() {
        let p = Profile {
            name: "dev".into(),
            wt_home: "/w".into(),
            os: "linux".into(),
            ..Default::default()
        };
        let pc = p.project();
        let root = Path::new("/tmp/proj");
        // build/classes/Foo.class --strip 1 → classes/Foo.class + codebase 前缀
        let file = Path::new("/tmp/proj/build/classes/Foo.class");
        assert_eq!(
            plan_remote_path(&p, &pc, "deploy", root, true, file, None, 1),
            "/w/deploy/codebase/classes/Foo.class"
        );
        // 已含 codebase 段时不重复加前缀
        let file2 = Path::new("/tmp/proj/codebase/ext/Bar.class");
        assert_eq!(
            plan_remote_path(&p, &pc, "deploy", root, true, file2, None, 0),
            "/w/deploy/codebase/ext/Bar.class"
        );
    }

    #[test]
    fn deploy_remote_base_dirname_not_in_path() {
        let p = Profile {
            name: "dev".into(),
            wt_home: "/w".into(),
            os: "linux".into(),
            ..Default::default()
        };
        let pc = p.project();
        // 目录部署时目录名不进远端路径
        assert_eq!(
            deploy_remote_base(&p, &pc, "deploy", Path::new("/tmp/proj/src"), true, None, 0),
            "/w/deploy"
        );
        assert_eq!(
            deploy_remote_base(
                &p,
                &pc,
                "deploy",
                Path::new("/tmp/proj/src"),
                true,
                Some("xconf"),
                0
            ),
            "/w/deploy/xconf"
        );
    }

    #[test]
    fn resolve_local_path_rules() {
        let dir = tempfile::tempdir().unwrap();
        let dir_str = dir.path().to_string_lossy().to_string();
        // 缺省 → cwd + basename
        let got = resolve_local_path("/w/logs/M.log", None).unwrap();
        assert_eq!(got.file_name().unwrap(), "M.log");
        // 目录 → 目录 + 文件名
        let got = resolve_local_path("/w/logs/M.log", Some(&dir_str)).unwrap();
        assert_eq!(got.file_name().unwrap(), "M.log");
        assert_eq!(got.parent().unwrap(), dir.path());
        // 以分隔符结尾 → 目录
        let got = resolve_local_path("/w/logs/M.log", Some(&format!("{dir_str}/"))).unwrap();
        assert_eq!(got.file_name().unwrap(), "M.log");
        // 具体文件路径 → 原样
        let got = resolve_local_path("/w/logs/M.log", Some("/tmp/other.log")).unwrap();
        assert_eq!(got.file_name().unwrap(), "other.log");
    }

    #[test]
    fn compare_modes() {
        let rstat = RemoteStat {
            size: Some(100),
            mtime: Some(1000.0),
        };
        assert!(compare("size", 100, 999.0, &rstat).is_none());
        assert!(compare("size", 101, 999.0, &rstat).is_some());
        // mtime 容差 2 秒
        assert!(compare("mtime", 100, 1001.0, &rstat).is_none());
        assert!(compare("mtime", 100, 1005.0, &rstat).is_some());
        assert!(
            compare(
                "mtime",
                100,
                1000.0,
                &RemoteStat {
                    size: Some(100),
                    mtime: None
                }
            )
            .is_some()
        );
    }
}
