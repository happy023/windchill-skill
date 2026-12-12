//! `wc db`：数据库只读查询（直连 profile 的 db 配置）。

use std::io::Write;

use clap::Subcommand;
use serde_json::{Map, Value, json};

use crate::api as wc_api;
use crate::config;
use crate::db;
use crate::error::{WcError, WcResult};
use crate::output;
use crate::session;

pub const MAX_DB_LIMIT: u64 = wc_api::MAX_DB_LIMIT;

/// 校验 → 建连 → 包 limit → 执行，返回查询结果负载。
fn run_db_query(p: &config::Profile, sql: &str, limit: u64, timeout: u64) -> WcResult<Value> {
    wc_api::db_query(sql, Some(&p.name), limit, timeout).map_err(WcError::from)
}

/// 查询结果输出：json 走统一信封；csv 是纯数据流（truncated 元信息到 stderr）。
fn emit_rows(
    profile_name: &str,
    columns: &[String],
    rows: &[Vec<Value>],
    limit: u64,
    fmt: &str,
    pretty: bool,
    extra: Option<Map<String, Value>>,
) {
    let truncated = rows.len() as u64 >= limit;
    if fmt == "csv" {
        let stdout = std::io::stdout();
        let mut out = stdout.lock();
        let _ = writeln!(out, "{}", columns.join(","));
        for row in rows {
            let cells: Vec<String> = row
                .iter()
                .map(|v| match v {
                    Value::String(s) => csv_quote(s),
                    Value::Null => String::new(),
                    other => other.to_string(),
                })
                .collect();
            let _ = writeln!(out, "{}", cells.join(","));
        }
        if truncated {
            eprintln!(
                "{}",
                serde_json::to_string(&json!({"truncated": true, "row_count": rows.len()}))
                    .unwrap_or_default()
            );
        }
        return;
    }
    let mut payload = serde_json::Map::new();
    payload.insert("profile".into(), json!(profile_name));
    payload.insert("columns".into(), json!(columns));
    payload.insert("rows".into(), json!(rows));
    payload.insert("row_count".into(), json!(rows.len()));
    payload.insert("truncated".into(), json!(truncated));
    if let Some(extra) = extra {
        payload.extend(extra);
    }
    output::emit(&Value::Object(payload), pretty);
}

fn csv_quote(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// `wc db` 子命令。
#[derive(Subcommand, Debug)]
pub enum DbCmd {
    /// 执行只读查询，输出 {columns, rows, row_count, truncated}
    Query {
        /// 单条 SELECT/WITH 查询
        sql: String,
        /// 最大返回行数（默认 100，上限 10000）
        #[arg(short = 'n', long, default_value_t = 100)]
        limit: u64,
        /// 查询超时秒数
        #[arg(long, default_value_t = 60)]
        timeout: u64,
        /// 输出格式: json / csv
        #[arg(short = 'f', long, default_value = "json")]
        format: String,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 按 LIKE 模式列出数据字典中的表名（Oracle all_tables / SQL Server information_schema）
    Tables {
        /// 表名 LIKE 模式（* 自动转 %），如 WTDocument*
        #[arg(default_value = "*")]
        pattern: String,
        #[arg(short = 'n', long, default_value_t = 100)]
        limit: u64,
        #[arg(long, default_value_t = 60)]
        timeout: u64,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
}

impl DbCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            DbCmd::Query {
                sql,
                limit,
                timeout,
                format,
                profile,
                pretty,
            } => {
                if format != "json" && format != "csv" {
                    return Err(
                        WcError::msg(format!("未知输出格式: {format}（可选 json / csv）"))
                            .with_code(2)
                            .with_extra("format", format),
                    );
                }
                let p = session::resolve_profile(profile.as_deref())?;
                let result = run_db_query(&p, sql, *limit, *timeout)?;
                let columns: Vec<String> = result["columns"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let rows: Vec<Vec<Value>> = result["rows"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|r| r.as_array().cloned().unwrap_or_default())
                            .collect()
                    })
                    .unwrap_or_default();
                if format == "csv" {
                    emit_rows(&p.name, &columns, &rows, *limit, format, *pretty, None);
                    Ok(crate::cli::Outcome::Emit(
                        json!({ "written": "csv" }),
                        false,
                    ))
                } else {
                    Ok(crate::cli::Outcome::Emit(result, *pretty))
                }
            }
            DbCmd::Tables {
                pattern,
                limit,
                timeout,
                profile,
                pretty,
            } => {
                let p = session::resolve_profile(profile.as_deref())?;
                let db_type = p
                    .db
                    .get("type")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        WcError::msg(format!(
                            "profile [{}] 缺少数据库连接信息（db 段），请重新执行 wc init 或手动编辑 profile 补齐",
                            p.name
                        ))
                        .with_code(2)
                    })?;
                let sql =
                    db::tables_sql(db_type, pattern).map_err(|e| WcError::msg(e).with_code(2))?;
                let result = run_db_query(&p, &sql, *limit, *timeout)?;
                let columns: Vec<String> = result["columns"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let rows: Vec<Vec<Value>> = result["rows"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|r| r.as_array().cloned().unwrap_or_default())
                            .collect()
                    })
                    .unwrap_or_default();
                let mut extra = serde_json::Map::new();
                extra.insert("pattern".into(), json!(pattern));
                emit_rows(
                    &p.name,
                    &columns,
                    &rows,
                    *limit,
                    "json",
                    *pretty,
                    Some(extra),
                );
                Ok(crate::cli::Outcome::Emit(
                    json!({ "written": "json" }),
                    false,
                ))
            }
        }
    }
}
