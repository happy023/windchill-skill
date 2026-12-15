//! 供外部库调用的稳定 API。
//!
//! 与 CLI 命令层分离：本模块**不**打印 / 不退出进程，错误以
//! [`WindchillCliError`] 或返回 serde_json::Value 表达。

use std::collections::BTreeMap;
use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::{Map, Value, json};

use crate::config;
use crate::db;
use crate::error::WcError;
use crate::fs as fs_mod;
use crate::remote;
use crate::session;
use crate::sqlguard;

pub const MAX_DB_LIMIT: u64 = 10000;

/// 库调用错误（配置 / 校验 / 数据库）。
#[derive(Debug, Clone)]
pub struct WindchillCliError {
    pub message: String,
    pub code: i32,
    pub extra: Map<String, Value>,
}

impl WindchillCliError {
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

    pub fn extra(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.extra.insert(key.to_string(), value.into());
        self
    }
}

impl std::fmt::Display for WindchillCliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for WindchillCliError {}

impl From<WcError> for WindchillCliError {
    fn from(e: WcError) -> Self {
        Self {
            message: e.message,
            code: e.code,
            extra: e.extra,
        }
    }
}

impl From<db::DBError> for WindchillCliError {
    fn from(e: db::DBError) -> Self {
        Self::msg(e.0)
    }
}

impl From<crate::fs::FsError> for WindchillCliError {
    fn from(e: crate::fs::FsError) -> Self {
        Self {
            message: e.message,
            code: e.code,
            extra: e.extra,
        }
    }
}

/// wt.properties 里与 web 基址相关的键（wt.server.codebase 是宏链）
const WT_BASE_KEYS: [&str; 5] = [
    "wt.webserver.protocol",
    "wt.rmi.server.hostname",
    "wt.webserver.port",
    "wt.webapp.name",
    "wt.server.codebase",
];

/// 把 `wt.server.codebase` 的宏值展开成完整 web 基址（纯函数，可测）。
///
/// 处理 properties 转义（`\:` → `:`）与 `$(key)` 宏替换（深度上限 5，
/// 引用缺失的宏原样保留）；结果非 http(s) URL 时返回 None。
pub fn expand_codebase_url(raw: &BTreeMap<String, String>) -> Option<String> {
    let value = raw.get("wt.server.codebase")?;
    let mut text = value.replace("\\:", ":").replace("\\/", "/");
    for _ in 0..5 {
        if !text.contains("$(") {
            break;
        }
        let replaced = MACRO_RE
            .replace_all(&text, |caps: &fancy_regex::Captures<'_>| {
                let key = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                raw.get(key).cloned().unwrap_or_else(|| {
                    caps.get(0)
                        .map(|m| m.as_str().to_string())
                        .unwrap_or_default()
                })
            })
            .into_owned();
        if replaced == text {
            break;
        }
        text = replaced;
    }
    let text = text.trim();
    if text.starts_with("http://") || text.starts_with("https://") {
        return Some(text.trim_end_matches('/').to_string());
    }
    None
}

static MACRO_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\$\(([\w.]+)\)").expect("macro re"));

fn resolve_profile_or_err(profile: Option<&str>) -> Result<config::Profile, WindchillCliError> {
    config::get_profile(profile).map_err(|e| WindchillCliError::msg(e.message).code(2))
}

/// 经 SSH 读服务器 `codebase/wt.properties`，推导 Windchill web 基址。
///
/// 失败抛 WindchillCliError（SSH/解析问题），不写 stdout、不退出进程。
pub fn server_base_url(profile: Option<&str>) -> Result<Value, WindchillCliError> {
    let p = resolve_profile_or_err(profile)?;
    if p.wt_home.is_empty() {
        return Err(WindchillCliError::msg(format!("profile [{}] 缺少 wt_home", p.name)).code(2));
    }

    let is_win = p.os.to_lowercase().starts_with("win");
    let sep = if is_win { "\\" } else { "/" };
    let cat = if is_win { "type" } else { "cat" };
    let cmd = remote::wrap_in_wt_home(
        &p.os,
        &p.wt_home,
        &format!("{cat} codebase{sep}wt.properties"),
    );
    let channel = session::open_channel(&p)
        .map_err(|e| WindchillCliError::msg(format!("SSH 连接失败: {e}")))?;
    let res = channel.exec(&cmd, Some(30));
    channel.close();
    if res.exit_code != 0 {
        let detail = if res.stderr.trim().is_empty() {
            res.stdout.trim()
        } else {
            res.stderr.trim()
        };
        return Err(WindchillCliError::msg(format!(
            "读取 wt.properties 失败: {}",
            crate::output::truncate_chars(detail, 200)
        ))
        .code(1));
    }

    let mut raw: BTreeMap<String, String> = BTreeMap::new();
    for line in res.stdout.lines() {
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let Some((key, val)) = s.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if WT_BASE_KEYS.contains(&key) {
            raw.insert(key.to_string(), val.trim().to_string());
        }
    }

    let base = expand_codebase_url(&raw).ok_or_else(|| {
        WindchillCliError::msg("wt.properties 缺少 wt.server.codebase 或宏无法展开").code(1)
    })?;
    Ok(json!({"ok": true, "profile": p.name, "base_url": base, "raw": raw}))
}

/// 列出全部 profile（含 has_db / protected，便于 UI 下拉）。
pub fn list_profiles() -> Result<Value, WindchillCliError> {
    let raw = config::list_profiles()?;
    let cfg = config::load_config()?;
    let mut profiles: Vec<Value> = Vec::new();
    for item in raw["profiles"].as_array().cloned().unwrap_or_default() {
        let name = item["name"].as_str().unwrap_or("").to_string();
        let pdata = cfg["profiles"].get(&name).cloned().unwrap_or(Value::Null);
        let db_info = pdata.get("db").cloned().unwrap_or(Value::Null);
        profiles.push(json!({
            "name": name,
            "host": item.get("host").filter(|v| !v.is_null()).cloned()
                .or_else(|| pdata.get("host").cloned()).unwrap_or(Value::Null),
            "user": item.get("user").filter(|v| !v.is_null()).cloned()
                .or_else(|| pdata.get("user").cloned()).unwrap_or(Value::Null),
            "protected": pdata.get("protected").and_then(Value::as_bool).unwrap_or(false),
            "has_db": db_info.get("type").and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false),
            "db_type": db_info.get("type").cloned().unwrap_or(Value::Null),
        }));
    }
    Ok(json!({
        "ok": true,
        "current": raw["current"],
        "profiles": profiles,
        "config_path": config::config_path().to_string_lossy(),
    }))
}

fn json_cell(value: Value) -> Value {
    match value {
        Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Null => value,
        other => Value::String(other.to_string()),
    }
}

/// 执行只读查询，返回结构化结果（不写 stdout、不退出进程）。
pub fn db_query(
    sql: &str,
    profile: Option<&str>,
    limit: u64,
    timeout: u64,
) -> Result<Value, WindchillCliError> {
    if limit == 0 || limit > MAX_DB_LIMIT {
        return Err(
            WindchillCliError::msg(format!("limit 需在 1-{MAX_DB_LIMIT} 之间: {limit}"))
                .code(2)
                .extra("limit", limit),
        );
    }
    if let Some(reason) = sqlguard::validate_readonly(sql) {
        return Err(
            WindchillCliError::msg(format!("SQL 未通过只读校验: {reason}"))
                .code(2)
                .extra("reason", reason),
        );
    }
    let p = resolve_profile_or_err(profile)?;
    let db_type = p
        .db
        .get("type")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            WindchillCliError::msg(format!(
                "profile [{}] 缺少数据库连接信息（db 段），请重新执行 wc init 或手动编辑 profile 补齐",
                p.name
            ))
        })?;
    let conn = db::connect_from_profile(&p, timeout)?;
    let result = (|| {
        let wrapped = db::wrap_limit(sql, db_type, limit).map_err(db::DBError)?;
        db::execute_query(conn.as_ref(), &wrapped)
    })();
    conn.close();
    let (columns, rows) = result.map_err(WindchillCliError::from)?;

    let safe_rows: Vec<Vec<Value>> = rows
        .into_iter()
        .map(|row| row.into_iter().map(json_cell).collect())
        .collect();
    let row_count = safe_rows.len();
    Ok(json!({
        "ok": true,
        "profile": p.name,
        "columns": columns,
        "rows": safe_rows,
        "row_count": row_count,
        "truncated": row_count as u64 >= limit,
        "limit": limit,
    }))
}

fn open_channel_or_err(
    p: &config::Profile,
) -> Result<Box<dyn crate::ssh::Channel>, WindchillCliError> {
    session::open_channel(p).map_err(|e| WindchillCliError::msg(e.message).code(1))
}

/// 列出远端目录一层（SFTP），返回结构化结果。
pub fn fs_ls(
    path: Option<&str>,
    profile: Option<&str>,
    limit: i64,
) -> Result<Value, WindchillCliError> {
    let p = resolve_profile_or_err(profile)?;
    let ch = open_channel_or_err(&p)?;
    let result = fs_mod::list_dir(ch.as_ref(), &p, path, limit);
    ch.close();
    result.map_err(WindchillCliError::from)
}

/// 查看远端路径元数据。
pub fn fs_stat(path: Option<&str>, profile: Option<&str>) -> Result<Value, WindchillCliError> {
    let p = resolve_profile_or_err(profile)?;
    let ch = open_channel_or_err(&p)?;
    let result = fs_mod::stat_path(ch.as_ref(), &p, path);
    ch.close();
    result.map_err(WindchillCliError::from)
}

/// SFTP 下载单个远端文件到本地。
pub fn fs_download(
    remote_path: &str,
    local_path: Option<&str>,
    profile: Option<&str>,
) -> Result<Value, WindchillCliError> {
    let p = resolve_profile_or_err(profile)?;
    let ch = open_channel_or_err(&p)?;
    let result = fs_mod::download_file(ch.as_ref(), &p, remote_path, local_path);
    ch.close();
    result.map_err(WindchillCliError::from)
}

/// SFTP 上传单个本地文件到远端（可覆盖）。需 `yes=true`。
pub fn fs_upload(
    local_path: &str,
    remote_path: &str,
    profile: Option<&str>,
    yes: bool,
    force: bool,
) -> Result<Value, WindchillCliError> {
    let p = resolve_profile_or_err(profile)?;
    let ch = open_channel_or_err(&p)?;
    let result = fs_mod::upload_file(ch.as_ref(), &p, local_path, remote_path, yes, force);
    ch.close();
    result.map_err(WindchillCliError::from)
}
