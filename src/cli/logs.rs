//! `wc logs`：组件日志查看与下载。

use std::path::PathBuf;

use clap::Subcommand;
use serde_json::{Map, Value, json};

use crate::config::Profile;
use crate::error::{WcError, WcResult};
use crate::logtime;
use crate::output;
use crate::readiness;
use crate::remote;
use crate::session;
use crate::ssh::Channel;

const LOG_PREFIX_MAP: [(&str, &str); 2] = [
    ("methodserver", "MethodServer"),
    ("background", "BackgroundMethodServer"),
];

// 下载整文件时超过该大小给出 --tail 提示
const TAIL_WARN_BYTES: i64 = 50 * 1024 * 1024;

/// 组件日志路径解析失败（reason 给用户，available 为可选目录列表）。
struct ResolveError {
    reason: String,
    available: Option<Vec<String>>,
    code: i32,
    hint: Option<String>,
}

fn log_override(p: &Profile, component: &str) -> Option<String> {
    p.command(&format!("logs.{component}")).map(str::to_string)
}

/// 解析组件日志远端绝对路径，返回 (path, mode)。
///
/// mode: override（自定义路径）/ latest / previous（log4j 智能匹配）/
///       fixed（固定路径，含 log4j 匹配失败回退固定名）。
fn resolve_component_log(
    channel: &dyn Channel,
    p: &Profile,
    component: &str,
    previous: bool,
) -> Result<(String, &'static str), ResolveError> {
    if let Some(override_path) = log_override(p, component) {
        let path = remote::log_file_path(&p.os, &p.wt_home, component, Some(&override_path));
        match path {
            Some(path) => return Ok((path, "override")),
            None => {
                return Err(ResolveError {
                    reason: format!("无效的自定义路径: {override_path}"),
                    available: None,
                    code: 2,
                    hint: None,
                });
            }
        }
    }

    if let Some((_, prefix)) = LOG_PREFIX_MAP.iter().find(|(name, _)| *name == component) {
        // methodserver / background：智能匹配最新 log4j 日志
        let _ = prefix;
        let logs_dir = remote::join(&p.os, &[&p.wt_home, "logs"]);
        let listing = channel.exec(&remote::list_dir(&p.os, &logs_dir), Some(30));
        let available: Vec<String> = listing
            .stdout
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect();
        if let Some(matched) = readiness::match_log4j_file(&available, component, previous) {
            let mode = if previous { "previous" } else { "latest" };
            return Ok((remote::join(&p.os, &[&p.wt_home, "logs", &matched]), mode));
        }
        // 回退固定名（部分安装仍写 MethodServer.log / BackgroundMethodServer.log）
        if let Some(fallback) = remote::log_file_path(&p.os, &p.wt_home, component, None) {
            let exists = channel.exec(&remote::test_file(&p.os, &fallback), Some(15));
            if exists.exit_code == 0 {
                return Ok((fallback, "fixed"));
            }
        }
        return Err(ResolveError {
            reason: format!("未找到 {component} 的 log4j 日志文件"),
            available: Some(available),
            code: 1,
            hint: Some("确认 MethodServer 是否已启动并生成了日志".to_string()),
        });
    }

    let Some(path) = remote::log_file_path(&p.os, &p.wt_home, component, None) else {
        return Err(ResolveError {
            reason: format!(
                "未知日志组件: {component}（预设: [{}]；也可用 profile 的 commands['logs.<name>'] 自定义映射）",
                remote::log_components(&p.os).join(", ")
            ),
            available: None,
            code: 2,
            hint: None,
        });
    };
    Ok((path, "fixed"))
}

/// 校验日志文件存在；不存在时给出目录内容并抛 ResolveError。
fn check_log_exists(
    channel: &dyn Channel,
    p: &Profile,
    path: &str,
    _component: &str,
) -> Result<(), ResolveError> {
    let exists = channel.exec(&remote::test_file(&p.os, path), Some(30));
    if exists.exit_code == 0 {
        return Ok(());
    }
    let listing = channel.exec(
        &remote::list_dir(&p.os, &remote::dirname(&p.os, path)),
        Some(30),
    );
    let available: Vec<String> = listing
        .stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    Err(ResolveError {
        reason: format!("日志文件不存在: {path}"),
        available: Some(available),
        code: 1,
        hint: Some("可用 profile 的 commands['logs.<component>'] 覆盖日志路径映射".to_string()),
    })
}

fn resolve_error_payload(component: &str, e: &ResolveError) -> WcError {
    let mut err = WcError::msg(e.reason.clone())
        .with_code(e.code)
        .with_extra("component", component);
    if let Some(available) = &e.available {
        err = err.with_extra("available", json!(available));
    }
    if let Some(hint) = &e.hint {
        err = err.with_extra("hint", hint);
    }
    err
}

/// 本地文件名：远端 basename；--tail 时在扩展名前加 .tail{N}，避免覆盖整文件。
fn local_name(remote_path: &str, tail: Option<i64>) -> String {
    let parts: Vec<&str> = remote_path
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .collect();
    let base = parts.last().copied().unwrap_or("unknown.log");
    match tail {
        None => base.to_string(),
        Some(t) => {
            let stem_ext = base.split_once('.');
            match stem_ext {
                Some((stem, ext)) => format!("{stem}.tail{t}.{ext}"),
                None => format!("{base}.tail{t}"),
            }
        }
    }
}

/// `wc logs tail`。
pub fn tail_payload(
    component: &str,
    lines: i64,
    grep: Option<&str>,
    previous: bool,
    profile: Option<&str>,
) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    let channel = session::open_channel(&p)?;
    let result: WcResult<Value> = (|| {
        let (path, mode) = resolve_component_log(channel.as_ref(), &p, component, previous)
            .map_err(|e| resolve_error_payload(component, &e))?;
        check_log_exists(channel.as_ref(), &p, &path, component)
            .map_err(|e| resolve_error_payload(component, &e))?;

        let res = channel.exec(&remote::log_tail_cmd(&p.os, &path, lines, grep), Some(60));
        if res.exit_code != 0 {
            return Err(WcError::msg(format!(
                "读取日志失败（exit {}）: {}",
                res.exit_code,
                res.stderr.trim()
            ))
            .with_code(res.exit_code)
            .with_extra("path", &path));
        }
        Ok(json!({
            "profile": p.name,
            "component": component,
            "mode": mode,
            "file": path,
            "lines": res.stdout.lines().collect::<Vec<_>>(),
        }))
    })();
    channel.close();
    result
}

/// `wc logs download`：下载组件最近日志到本地。
pub fn download_payload(
    components: &[String],
    previous: bool,
    outdir: Option<&str>,
    tail: Option<i64>,
    profile: Option<&str>,
) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    let explicit = !components.is_empty();
    let targets: Vec<String> = if components.is_empty() {
        remote::log_components(&p.os)
            .iter()
            .map(|s| s.to_string())
            .collect()
    } else {
        components.to_vec()
    };

    let out: PathBuf = match outdir {
        Some(dir) => crate::fs::resolve_lexical(std::path::Path::new(dir)),
        None => crate::fs::resolve_lexical(
            &std::env::current_dir()
                .unwrap_or_default()
                .join("wc-logs")
                .join(&p.name),
        ),
    };
    let _ = std::fs::create_dir_all(&out);

    let channel = session::open_channel(&p)?;
    let result: WcResult<(Vec<Value>, Vec<Value>, Vec<String>)> = (|| {
        let mut files: Vec<Value> = Vec::new();
        let mut skipped: Vec<Value> = Vec::new();
        let mut warnings: Vec<String> = Vec::new();
        for comp in &targets {
            let resolved = resolve_component_log(channel.as_ref(), &p, comp, previous).and_then(
                |(path, mode)| {
                    check_log_exists(channel.as_ref(), &p, &path, comp).map(|_| (path, mode))
                },
            );
            let (path, mode) = match resolved {
                Ok(v) => v,
                Err(e) => {
                    if explicit {
                        return Err(resolve_error_payload(comp, &e));
                    }
                    skipped.push(json!({"component": comp, "reason": e.reason}));
                    continue;
                }
            };

            let mut remote_size: i64 = 0;
            let mut modified = String::new();
            let size_res = channel.exec(&remote::file_size_cmd(&p.os, &path), Some(30));
            if size_res.exit_code == 0 && !size_res.stdout.trim().is_empty() {
                remote_size = size_res
                    .stdout
                    .trim()
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .parse()
                    .unwrap_or(0);
            }
            let mtime_res = channel.exec(&remote::file_mtime_cmd(&p.os, &path), Some(30));
            if mtime_res.exit_code == 0 {
                modified = mtime_res.stdout.trim().to_string();
            }

            let local = out.join(local_name(&path, tail));
            let start = std::time::Instant::now();
            let download_result: Result<(), ResolveError> = if let Some(tail_n) = tail {
                let tmp = format!("{path}.wctail.tmp");
                let cut = channel.exec(
                    &remote::log_tail_to_file_cmd(&p.os, &path, tail_n, &tmp),
                    Some(120),
                );
                let dl = if cut.exit_code != 0 {
                    Err(ResolveError {
                        reason: format!(
                            "远端截取日志失败（exit {}）: {}",
                            cut.exit_code,
                            cut.stderr.trim()
                        ),
                        available: None,
                        code: 1,
                        hint: None,
                    })
                } else {
                    channel
                        .download(&tmp, &local.to_string_lossy())
                        .map_err(|e| ResolveError {
                            reason: format!("下载失败: {e}"),
                            available: None,
                            code: 1,
                            hint: None,
                        })
                };
                let cleanup = channel.exec(&remote::delete_file_cmd(&p.os, &tmp), Some(30));
                if cleanup.exit_code != 0 {
                    warnings.push(format!(
                        "{comp}: 远端临时文件清理失败: {tmp}（{}）",
                        cleanup.stderr.trim()
                    ));
                }
                dl
            } else {
                channel
                    .download(&path, &local.to_string_lossy())
                    .map_err(|e| ResolveError {
                        reason: format!("下载失败: {e}"),
                        available: None,
                        code: 1,
                        hint: None,
                    })
            };
            if let Err(e) = download_result {
                return Err(resolve_error_payload(comp, &e));
            }

            let size_bytes = if local.is_file() {
                std::fs::metadata(&local).map(|m| m.len()).unwrap_or(0)
            } else {
                0
            };
            let mut entry = Map::new();
            entry.insert("component".into(), json!(comp));
            entry.insert("mode".into(), json!(mode));
            entry.insert("remote".into(), json!(path));
            entry.insert("local".into(), json!(local.to_string_lossy()));
            entry.insert("size_bytes".into(), json!(size_bytes));
            entry.insert("remote_size".into(), json!(remote_size));
            entry.insert("modified".into(), json!(modified));
            entry.insert("tail".into(), json!(tail));
            entry.insert(
                "duration_ms".into(),
                json!(start.elapsed().as_millis() as u64),
            );
            if tail.is_none() && remote_size > TAIL_WARN_BYTES {
                let warn = format!(
                    "远端文件约 {} MB，可用 --tail N 只下载末尾 N 行",
                    remote_size / 1024 / 1024
                );
                entry.insert("warning".into(), json!(warn));
                warnings.push(warn);
            }
            files.push(Value::Object(entry));
        }
        Ok((files, skipped, warnings))
    })();
    channel.close();
    let (files, skipped, warnings) = result?;

    if files.is_empty() {
        if !skipped.is_empty() {
            return Err(WcError::msg(format!(
                "没有下载到任何日志（{} 个组件被跳过）",
                skipped.len()
            ))
            .with_extra("profile", &p.name)
            .with_extra("skipped", json!(skipped)));
        }
        return Err(WcError::msg(format!(
            "没有可下载的日志组件（预设: [{}]）",
            remote::log_components(&p.os).join(", ")
        ))
        .with_code(2)
        .with_extra("profile", &p.name));
    }

    Ok(json!({
        "profile": p.name,
        "outdir": out.to_string_lossy(),
        "files": files,
        "skipped": skipped,
        "warnings": warnings,
    }))
}

/// `wc logs search`：跨组件搜索日志，可选按时间窗过滤。
#[allow(clippy::too_many_arguments)]
pub fn search_payload(
    pattern: &str,
    components: &[String],
    lines: i64,
    since: Option<&str>,
    context: i64,
    ignore_case: bool,
    window_bytes: i64,
    previous: bool,
    drop_untimestamped: bool,
    profile: Option<&str>,
) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    let explicit = !components.is_empty();
    let targets: Vec<String> = if components.is_empty() {
        remote::log_components(&p.os)
            .iter()
            .map(|s| s.to_string())
            .collect()
    } else {
        components.to_vec()
    };

    let since_dt = match since {
        Some(s) => Some(logtime::parse_since(s, None)?),
        None => None,
    };

    let channel = session::open_channel(&p)?;
    let result: WcResult<(Vec<Value>, Vec<Value>, usize)> = (|| {
        let mut matches: Vec<Value> = Vec::new();
        let mut skipped: Vec<Value> = Vec::new();
        let mut total = 0usize;
        for comp in &targets {
            let resolved = resolve_component_log(channel.as_ref(), &p, comp, previous).and_then(
                |(path, mode)| {
                    check_log_exists(channel.as_ref(), &p, &path, comp).map(|_| (path, mode))
                },
            );
            let (path, mode) = match resolved {
                Ok(v) => v,
                Err(e) => {
                    if explicit {
                        return Err(resolve_error_payload(comp, &e));
                    }
                    skipped.push(json!({"component": comp, "reason": e.reason}));
                    continue;
                }
            };

            let cmd = remote::log_search_cmd(
                &p.os,
                &path,
                pattern,
                lines,
                window_bytes,
                ignore_case,
                context,
            );
            let res = channel.exec(
                &cmd,
                Some((60usize).max((window_bytes / 5000) as usize) as u64),
            );
            if res.exit_code != 0 {
                let err = if res.stderr.trim().is_empty() {
                    res.stdout.trim()
                } else {
                    res.stderr.trim()
                };
                skipped.push(json!({
                    "component": comp,
                    "reason": format!("搜索失败（exit {}）: {err}", res.exit_code),
                }));
                continue;
            }

            let mut raw_lines: Vec<String> = res
                .stdout
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(String::from)
                .collect();
            if context > 0 {
                raw_lines = logtime::dedupe_keep_order(raw_lines);
            }
            let (kept, _stamped, _unstamped) =
                logtime::filter_since(&raw_lines, since_dt, drop_untimestamped);
            let kept = if context > 0 {
                logtime::dedupe_keep_order(kept)
            } else {
                kept
            };
            total += kept.len();
            matches.push(json!({
                "component": comp,
                "mode": mode,
                "file": path,
                "count": kept.len(),
                "lines": kept,
            }));
        }
        Ok((matches, skipped, total))
    })();
    channel.close();
    let (matches, skipped, total) = result?;

    let payload = json!({
        "profile": p.name,
        "pattern": pattern,
        "components": targets,
        "since": since,
        "since_ts": since_dt.map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()),
        "total": total,
        "matches": matches,
        "skipped": skipped,
        "hint": if total == 0 {
            json!("无命中；可放宽 --since / 增大 --window-bytes，或用 wc logs tail <组件> 看最后几行确认日志是否在写")
        } else {
            Value::Null
        },
    });
    Ok((payload, total == 0))
}

/// `wc logs` 子命令。
#[derive(Subcommand, Debug)]
pub enum LogsCmd {
    /// 查看组件日志末尾内容，支持远端 grep 过滤
    Tail {
        /// 日志组件: methodserver / background / servermanager / tomcat
        component: String,
        /// 取末尾多少行
        #[arg(short = 'n', long, default_value_t = 200)]
        lines: i64,
        /// 远端过滤 pattern（正则）
        #[arg(short = 'g', long)]
        grep: Option<String>,
        /// 取上一次执行的进程日志（倒数第二新），默认取最新
        #[arg(long)]
        previous: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 下载组件最近日志到本地，供 IDE 直接打开查看（SFTP 只读，无需 --yes）
    Download {
        /// 日志组件（可多个）；缺省下载全部预设组件
        components: Vec<String>,
        /// 取上一次执行的进程日志（倒数第二新），默认取最新
        #[arg(long)]
        previous: bool,
        /// 本地保存目录（缺省 ./wc-logs/<profile>）
        #[arg(short = 'o', long)]
        outdir: Option<String>,
        /// 只下载末尾 N 行（远端截取后下载，避免大文件全量传输）
        #[arg(short = 'n', long)]
        tail: Option<i64>,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 跨组件搜索日志，可选按时间窗过滤
    Search {
        /// 正则 pattern（远端 grep -E / Select-String）
        pattern: String,
        /// 要搜的组件（可多个）；缺省全部预设组件
        components: Vec<String>,
        /// 每个组件最多回传多少条命中
        #[arg(short = 'n', long, default_value_t = 200)]
        lines: i64,
        /// 只看该时间点之后的行：now / now-30m / now-2h / 2026-10-17 / '2026-10-17 10:00'
        #[arg(long)]
        since: Option<String>,
        /// 每条命中额外带回后续 N 行（堆栈续行）
        #[arg(short = 'C', long, default_value_t = 0)]
        context: i64,
        /// 忽略大小写
        #[arg(short = 'i', long)]
        ignore_case: bool,
        /// 远端回溯读取的字节数（默认 1MB）
        #[arg(long, default_value_t = 1_000_000)]
        window_bytes: i64,
        /// 搜上一次执行的进程日志（默认最新）
        #[arg(long)]
        previous: bool,
        /// 丢掉无法解析时间戳的行（默认保留，堆栈续行没有时间戳）
        #[arg(long)]
        drop_untimestamped: bool,
        /// 无命中时以退出码 1 结束（便于脚本判断）
        #[arg(long)]
        fail_on_empty: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
}

impl LogsCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            LogsCmd::Tail {
                component,
                lines,
                grep,
                previous,
                profile,
                pretty,
            } => {
                let payload = tail_payload(
                    component,
                    *lines,
                    grep.as_deref(),
                    *previous,
                    profile.as_deref(),
                )?;
                Ok(crate::cli::Outcome::Emit(payload, *pretty))
            }
            LogsCmd::Download {
                components,
                previous,
                outdir,
                tail,
                profile,
                pretty,
            } => {
                let payload = download_payload(
                    components,
                    *previous,
                    outdir.as_deref(),
                    *tail,
                    profile.as_deref(),
                )?;
                Ok(crate::cli::Outcome::Emit(payload, *pretty))
            }
            LogsCmd::Search {
                pattern,
                components,
                lines,
                since,
                context,
                ignore_case,
                window_bytes,
                previous,
                drop_untimestamped,
                fail_on_empty,
                profile,
                pretty,
            } => {
                let (payload, empty) = search_payload(
                    pattern,
                    components,
                    *lines,
                    since.as_deref(),
                    *context,
                    *ignore_case,
                    *window_bytes,
                    *previous,
                    *drop_untimestamped,
                    profile.as_deref(),
                )?;
                // fail_on_empty：先输出再按退出码 1 结束
                if *fail_on_empty && empty {
                    output::emit(&payload, *pretty);
                    return Err(WcError::exit(1));
                }
                Ok(crate::cli::Outcome::Emit(payload, *pretty))
            }
        }
    }
}
