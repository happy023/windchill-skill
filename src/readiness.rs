//! MethodServer 就绪判定：以日志 ``MethodServer ready (in N secs)`` 为准。
//!
//! ``windchill status`` 在 Windows 上常只反映 ServerManager 统计，且 RMI 未就绪时
//! 可能长时间卡住；进程已拉起也不等于 MethodServer 可对外服务。启动完成应以
//! MethodServer 日志中的 ready 标记为准（并按时间戳过滤，避免误判旧启动残留）。

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use chrono::{NaiveDateTime, TimeDelta};
use fancy_regex::Regex;
use serde_json::{Value, json};

use crate::remote;
use crate::ssh::Channel;

// MethodServer / BackgroundMethodServer 滚动日志：
// {prefix}-{yyMMddHHmm}-{pid}-log4j.log
static LOG4J_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(MethodServer|BackgroundMethodServer)-(\d{10})-\d+-log4j\.log$").expect("log4j")
});
static READY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)MethodServer ready \(in ([\d.]+) secs?\)").expect("ready"));
static LINE_TS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}:\d{2})").expect("line-ts"));

pub const DEFAULT_TIMEOUT: i64 = 900;
pub const DEFAULT_INTERVAL: i64 = 5;
// 远程时钟与启停间隙留余量，避免刚好卡在边界漏检
pub const DEFAULT_SINCE_SKEW_SECONDS: i64 = 30;

/// 从文件列表中匹配最新（或上次）log4j 日志文件名。
pub fn match_log4j_file(files: &[String], component: &str, previous: bool) -> Option<String> {
    let prefix = match component {
        "methodserver" => "MethodServer",
        "background" => "BackgroundMethodServer",
        _ => return None,
    };
    let mut matched: Vec<(String, String)> = Vec::new();
    for f in files {
        let f = f.trim();
        if let Ok(Some(caps)) = LOG4J_RE.captures(f)
            && &caps[1] == prefix
        {
            matched.push((caps[2].to_string(), f.to_string()));
        }
    }
    if matched.is_empty() {
        return None;
    }
    matched.sort_by(|a, b| a.0.cmp(&b.0));
    let idx = if previous && matched.len() >= 2 {
        matched.len() - 2
    } else {
        matched.len() - 1
    };
    Some(matched.swap_remove(idx).1)
}

/// 解析日志行首时间戳（到秒）。
pub fn parse_log_timestamp(line: &str) -> Option<NaiveDateTime> {
    let line = line.trim();
    let caps = LINE_TS_RE.captures(line).ok().flatten()?;
    let raw = caps[1].replace('T', " ");
    NaiveDateTime::parse_from_str(&raw, "%Y-%m-%d %H:%M:%S").ok()
}

/// 一条 MethodServer ready 行的解析结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ReadyLine {
    pub timestamp: Option<NaiveDateTime>,
    pub ready_secs: f64,
    pub line: String,
}

impl ReadyLine {
    pub fn to_json(&self) -> Value {
        json!({
            "timestamp": self.timestamp.map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()),
            "ready_secs": self.ready_secs,
            "line": self.line,
        })
    }
}

/// 若行含 MethodServer ready，返回 timestamp / ready_secs / line。
pub fn parse_ready_line(line: &str) -> Option<ReadyLine> {
    let ready = READY_RE.captures(line).ok().flatten()?;
    Some(ReadyLine {
        timestamp: parse_log_timestamp(line),
        ready_secs: ready[1].parse().ok()?,
        line: line.trim().to_string(),
    })
}

/// 取远端本地时间（到秒），用于与日志时间戳对齐。
pub fn remote_now_cmd(os_type: &str) -> String {
    if remote::is_windows(os_type) {
        "powershell -NoProfile -Command \"Get-Date -Format 'yyyy-MM-dd HH:mm:ss'\"".to_string()
    } else {
        "date \"+%Y-%m-%d %H:%M:%S\"".to_string()
    }
}

pub fn parse_remote_now(text: &str) -> Option<NaiveDateTime> {
    let first = text.trim().lines().next().unwrap_or("").trim();
    if first.is_empty() {
        return None;
    }
    NaiveDateTime::parse_from_str(&first[..first.len().min(19)], "%Y-%m-%d %H:%M:%S").ok()
}

fn resolve_methodserver_log(channel: &dyn Channel, os_type: &str, wt_home: &str) -> Option<String> {
    let logs_dir = remote::join(os_type, &[wt_home, "logs"]);
    let listing = channel.exec(&remote::list_dir(os_type, &logs_dir), Some(30));
    if listing.exit_code != 0 {
        return None;
    }
    let available: Vec<String> = listing
        .stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    if let Some(matched) = match_log4j_file(&available, "methodserver", false) {
        return Some(remote::join(os_type, &[wt_home, "logs", &matched]));
    }
    // 回退固定名（部分 Linux 安装仍写 MethodServer.log）
    if let Some(fallback) = remote::log_file_path(os_type, wt_home, "methodserver", None) {
        let exists = channel.exec(&remote::test_file(os_type, &fallback), Some(15));
        if exists.exit_code == 0 {
            return Some(fallback);
        }
    }
    None
}

/// 取日志中最近一条 ready 行（远端 grep 末尾匹配）。
fn latest_ready_in_file(channel: &dyn Channel, os_type: &str, path: &str) -> Option<ReadyLine> {
    let cmd = remote::log_tail_cmd(os_type, path, 20, Some("MethodServer ready"));
    let res = channel.exec(&cmd, Some(60));
    if res.exit_code != 0 || res.stdout.trim().is_empty() {
        return None;
    }
    let mut found: Option<ReadyLine> = None;
    for line in res.stdout.lines() {
        if let Some(parsed) = parse_ready_line(line) {
            found = Some(parsed);
        }
    }
    found
}

fn fmt_ts(ts: NaiveDateTime) -> String {
    ts.format("%Y-%m-%d %H:%M:%S").to_string()
}

#[allow(clippy::too_many_arguments)] // 结果字段组装
fn wait_result_json(
    ready: bool,
    waited: f64,
    ready_secs: Option<f64>,
    file: Option<&str>,
    line: Option<&str>,
    since: NaiveDateTime,
    attempts: usize,
    error: Option<String>,
) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("ready".into(), json!(ready));
    map.insert("waited_secs".into(), json!(waited));
    map.insert("ready_secs".into(), json!(ready_secs));
    map.insert("file".into(), json!(file));
    map.insert("line".into(), json!(line));
    map.insert("since".into(), json!(fmt_ts(since)));
    map.insert("attempts".into(), json!(attempts));
    map.insert("marker".into(), json!("MethodServer ready"));
    if let Some(e) = error {
        map.insert("error".into(), json!(e));
    }
    Value::Object(map)
}

/// 轮询 MethodServer 日志直至出现有效 ready 标记。
///
/// * `since` — 只接受时间戳 >= since 的 ready（用于 start/restart 后等待本次启动）；
///   None 时取远端当前时间并减去 since_skew_seconds。
/// * `accept_existing` — true 时：若最新日志已有任意 ready 行则立即成功
///   （适合「确认是否已就绪」）。start/restart 后应 false，避免把上一次启动的
///   ready 当成本次完成。
#[allow(clippy::too_many_arguments)] // 与 Python 版签名一致
pub fn wait_methodserver_ready(
    channel: &dyn Channel,
    os_type: &str,
    wt_home: &str,
    timeout: i64,
    interval: i64,
    since: Option<NaiveDateTime>,
    accept_existing: bool,
    since_skew_seconds: i64,
) -> Value {
    let started = Instant::now();
    let timeout = timeout.max(1);
    let interval = Duration::from_secs(interval.max(1) as u64);

    let now_res = channel.exec(&remote_now_cmd(os_type), Some(30));
    let remote_now = if now_res.exit_code == 0 {
        parse_remote_now(&now_res.stdout)
    } else {
        None
    };
    let since = since.unwrap_or_else(|| {
        let base = remote_now.unwrap_or_else(|| chrono::Local::now().naive_local());
        base - TimeDelta::seconds(since_skew_seconds.max(0))
    });

    let mut last_file: Option<String> = None;
    let mut last_line: Option<String> = None;
    let mut attempts = 0usize;

    loop {
        attempts += 1;
        if let Some(path) = resolve_methodserver_log(channel, os_type, wt_home) {
            last_file = Some(path.clone());
            if let Some(hit) = latest_ready_in_file(channel, os_type, &path) {
                last_line = Some(hit.line.clone());
                let ok = if accept_existing {
                    true
                } else {
                    // 无行首时间戳时：仅 accept_existing 能信任；启动等待要求有 ts
                    matches!(hit.timestamp, Some(ts) if ts >= since)
                };
                if ok {
                    return wait_result_json(
                        true,
                        started.elapsed().as_secs_f64(),
                        Some(hit.ready_secs),
                        Some(&path),
                        Some(&hit.line),
                        since,
                        attempts,
                        None,
                    );
                }
            }
        }

        if started.elapsed().as_secs() as i64 >= timeout {
            return wait_result_json(
                false,
                started.elapsed().as_secs_f64(),
                None,
                last_file.as_deref(),
                last_line.as_deref(),
                since,
                attempts,
                Some(format!(
                    "等待 MethodServer ready 超时（{timeout}s）；\
                     勿仅依赖 windchill status——Windows 上常不能代表 MethodServer 就绪"
                )),
            );
        }
        std::thread::sleep(interval);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_log4j_latest_and_previous() {
        let files: Vec<String> = [
            "MethodServer-2610170930-1234-log4j.log",
            "MethodServer-2610171000-5678-log4j.log",
            "BackgroundMethodServer-2610171000-9999-log4j.log",
            "MethodServer.log",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            match_log4j_file(&files, "methodserver", false),
            Some("MethodServer-2610171000-5678-log4j.log".to_string())
        );
        assert_eq!(
            match_log4j_file(&files, "methodserver", true),
            Some("MethodServer-2610170930-1234-log4j.log".to_string())
        );
        assert_eq!(
            match_log4j_file(&files, "background", false),
            Some("BackgroundMethodServer-2610171000-9999-log4j.log".to_string())
        );
        assert_eq!(match_log4j_file(&files, "tomcat", false), None);
        // 只有 1 条时 previous 仍取它
        assert_eq!(
            match_log4j_file(
                &["MethodServer-2610170930-1234-log4j.log".to_string()],
                "methodserver",
                true
            ),
            Some("MethodServer-2610170930-1234-log4j.log".to_string())
        );
    }

    #[test]
    fn parse_ready_line_variants() {
        let hit =
            parse_ready_line("2026-10-17 10:00:05,123 INFO MethodServer ready (in 42.3 secs)")
                .unwrap();
        assert_eq!(hit.ready_secs, 42.3);
        assert_eq!(
            hit.timestamp.map(|t| t.to_string()),
            Some("2026-10-17 10:00:05".to_string())
        );
        assert!(parse_ready_line("MethodServer starting...").is_none());
        // 大小写不敏感
        assert!(parse_ready_line("MethodServer Ready (in 1 sec)").is_some());
    }

    #[test]
    fn remote_now_parsing() {
        assert!(remote_now_cmd("linux").contains("date"));
        assert!(remote_now_cmd("windows").contains("Get-Date"));
        assert_eq!(
            parse_remote_now("2026-10-17 10:00:05\n").map(|t| t.to_string()),
            Some("2026-10-17 10:00:05".to_string())
        );
        assert_eq!(parse_remote_now("garbage"), None);
        assert_eq!(parse_remote_now(""), None);
    }
}
