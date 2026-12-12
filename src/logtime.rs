//! 日志时间戳解析与时间窗过滤（``wc logs search`` 用）。
//!
//! 纯函数模块，不碰 SSH。解析器对无法识别格式的行返回 None，由调用方决定去留——
//! 这是有意的取舍：Windchill / Tomcat / log4j 的行首时间戳格式随版本与
//! locale 变化，嗅探英文文本本身就脆，宁可把判断权交给 `--drop-untimestamped`，
//! 也不要静默吞掉整段堆栈。
//!
//! 所有时间戳都按 **服务器本地时间** 解析成 naive datetime，不做时区换算：
//! `--since` 的语义是"服务器日志里的墙上时间"。

use std::sync::LazyLock;

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use fancy_regex::{Captures, Regex};

use crate::error::WcError;

// 行首时间戳候选：宽松匹配"看起来像时间戳"的前缀，再按形状分派解析。
// 顺序无关（分组正则），这里只负责把可能的形式都框进来。
static LEADING_TS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)^\s*\[?\s*
        (?P<stamp>
            \d{4}[-/]\d{1,2}[-/]\d{1,2}[ T]\d{1,2}:\d{2}:\d{2}
            | \d{4}-\d{1,2}-\d{1,2}[ T]\d{1,2}:\d{2}
            | \d{1,2}[-/]\d{1,2}[-/]\d{2,4}\s+\d{1,2}:\d{2}:\d{2}
            | \d{1,2}[-/][A-Za-z]{3}[-/]\d{4}\s+\d{1,2}:\d{2}:\d{2}
            | [A-Za-z]{3}\s+\d{1,2},?\s+\d{4}\s+\d{1,2}:\d{2}:\d{2}
        )
        ",
    )
    .expect("logtime 行首时间戳正则")
});

// 抹小数秒 / 时区后缀 / AM-PM（时区是丢弃不是换算）
static FRACTION_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[.,]\d{1,9}(?=$|\s)").expect("fraction"));
static TZ_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:Z|[+-]\d{2}:?\d{2})$").expect("tz"));
static AMPM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+[AaPp]\.?[Mm]\.?$").expect("ampm"));
static MON_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{1,2})[-/]([A-Za-z]{3})[-/]").expect("mon"));
static WS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("ws"));

// --since 支持的相对写法
static RELATIVE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:now\s*(?P<sign>[-+])?\s*)?(?P<num>\d+)\s*(?P<unit>[a-z]+)$")
        .expect("relative")
});

static ISO_T_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{4}-\d{2}-\d{2}T").expect("iso-t"));
static ISO_T_SPLIT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{4}-\d{2}-\d{2})T").expect("iso-t-split"));
static NUM_DATE_CLOCK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\d{1,2})[/-](\d{1,2})[/-](\d{2,4})\s+(.+)$").expect("num-date")
});
static BARE_DATE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{1,2})[/-](\d{1,2})[/-](\d{4})$").expect("bare-date"));

/// --since 相对写法的单位换算（秒）。
fn unit_seconds(unit: &str) -> Option<i64> {
    Some(match unit {
        "s" | "sec" | "secs" | "second" | "seconds" => 1,
        "m" | "min" | "mins" | "minute" | "minutes" => 60,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
        "d" | "day" | "days" => 86400,
        _ => return None,
    })
}

/// `--since` 表达式无法解析（对应 Python 的 TimeSpecError）。
pub fn time_spec_error(spec: &str) -> WcError {
    WcError::msg(format!(
        "无法解析时间表达式: {spec:?}（支持 now / now-30m / now-2h / 2026-10-17 / '2026-10-17 10:00'）"
    ))
}

/// 抹掉小数秒 / 时区后缀 / AM-PM，剩下的交给宽容 strptime。
///
/// 时区是 **丢弃** 而不是换算：--since 用的也是服务器墙上时间，
/// 做换算反而会在跨时区部署时给出错误答案。
fn clean(stamp: &str) -> String {
    let s = FRACTION_RE.replace_all(stamp.trim(), "");
    let s = TZ_RE.replace_all(&s, "");
    let s = AMPM_RE.replace_all(&s, "");
    let s = s.replace(',', " "); // "Oct 17, 2026" -> "Oct 17 2026"
    // Tomcat 的 "17/Oct/2026" 统一成 "17-Oct-2026"
    let s = MON_PREFIX_RE.replace_all(&s, "$1-$2-");
    let s = WS_RE.replace_all(&s, " ");
    s.trim().to_string()
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

fn month_from_name(name: &str) -> Option<u32> {
    let lower = name.to_lowercase();
    MONTHS
        .iter()
        .position(|m| *m == lower)
        .map(|i| i as u32 + 1)
}

/// 从字符串位置读一段十进制数字。
fn read_int(chars: &[char], start: usize) -> Option<(i64, usize)> {
    let mut end = start;
    while end < chars.len() && chars[end].is_ascii_digit() {
        end += 1;
    }
    if end == start {
        return None;
    }
    let text: String = chars[start..end].iter().collect();
    text.parse().ok().map(|n| (n, end))
}

/// 宽容版 strptime：支持 %Y %m %d %H %M %S %b。
///
/// 对齐 Python strptime 的关键语义：
/// - 数字 token 接受 1-2 位（%Y 固定 4 位）；日期合法性由 chrono 校验；
/// - %b 三字母月名不分大小写；
/// - 格式与值必须完全匹配（尾部剩余数据视为失败）。
fn parse_strptime(fmt: &str, value: &str) -> Option<NaiveDateTime> {
    let (mut year, mut mon, mut day, mut hour, mut minute, mut sec) =
        (1i64, 1u32, 1u32, 0u32, 0u32, 0u32);
    let v: Vec<char> = value.chars().collect();
    let f: Vec<char> = fmt.chars().collect();
    let (mut vi, mut ci) = (0usize, 0usize);
    while ci < f.len() {
        if f[ci] == '%' && ci + 1 < f.len() {
            let token = f[ci + 1];
            ci += 2;
            while vi < v.len() && v[vi].is_whitespace() {
                vi += 1;
            }
            match token {
                'Y' => {
                    // 固定 4 位（同 Python %Y）
                    if vi + 4 > v.len() || !v[vi..vi + 4].iter().all(|c| c.is_ascii_digit()) {
                        return None;
                    }
                    let text: String = v[vi..vi + 4].iter().collect();
                    year = text.parse().ok()?;
                    vi += 4;
                }
                'm' | 'd' | 'H' | 'M' | 'S' => {
                    let (n, next) = read_int(&v, vi)?;
                    vi = next;
                    match token {
                        'm' => mon = n as u32,
                        'd' => day = n as u32,
                        'H' => hour = n as u32,
                        'M' => minute = n as u32,
                        _ => sec = n as u32,
                    }
                }
                'b' => {
                    if vi + 3 > v.len() {
                        return None;
                    }
                    let name: String = v[vi..vi + 3].iter().collect();
                    mon = month_from_name(&name)?;
                    vi += 3;
                }
                _ => return None,
            }
        } else {
            let fc = f[ci];
            ci += 1;
            if fc.is_whitespace() {
                while vi < v.len() && v[vi].is_whitespace() {
                    vi += 1;
                }
            } else {
                if vi >= v.len() || v[vi] != fc {
                    return None;
                }
                vi += 1;
            }
        }
    }
    if vi != v.len() {
        return None; // unconverted data remains
    }
    let date = NaiveDate::from_ymd_opt(year as i32, mon, day)?;
    let time = NaiveTime::from_hms_opt(hour, minute, sec)?;
    Some(NaiveDateTime::new(date, time))
}

fn try_formats(formats: &[&str], value: &str) -> Option<NaiveDateTime> {
    formats.iter().find_map(|fmt| parse_strptime(fmt, value))
}

/// 解析一行的行首时间戳；识别不了返回 None。
///
/// ```
/// use windchill_cli::logtime::parse_log_timestamp;
/// let ts = parse_log_timestamp("2026-10-17 10:23:45,123 INFO  [a.b] msg");
/// assert_eq!(ts.map(|t| t.to_string()), Some("2026-10-17 10:23:45".into()));
/// assert!(parse_log_timestamp("\tat com.foo.Bar.baz(Bar.java:10)").is_none());
/// ```
pub fn parse_log_timestamp(line: &str) -> Option<NaiveDateTime> {
    let caps: Captures<'_> = LEADING_TS_RE.captures(line).ok().flatten()?;
    let raw = clean(caps.name("stamp")?.as_str());
    parse_cleaned_stamp(&raw)
}

/// 对 clean 后的时间戳按形状分派解析（对齐 Python 的三段式流程）。
fn parse_cleaned_stamp(raw: &str) -> Option<NaiveDateTime> {
    // ISO 8601 的 T 分隔
    if ISO_T_RE.is_match(raw).unwrap_or(false) {
        let s = ISO_T_SPLIT_RE.replace(raw, "$1 ");
        return try_formats(&["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"], &s);
    }

    // 斜杠日期：靠第一段是否 >12 判定月/日顺序（>12 只能是日）
    if let Ok(Some(caps)) = NUM_DATE_CLOCK_RE.captures(raw) {
        let first: u32 = caps[1].parse().ok()?;
        let second: u32 = caps[2].parse().ok()?;
        let year = caps[3].to_string();
        let clock = caps[4].to_string();
        let joined = format!("{first}-{second}-{year} {clock}");
        return if first > 12 {
            try_formats(&["%d-%m-%Y %H:%M:%S", "%d-%m-%Y %H:%M"], &joined)
        } else {
            try_formats(&["%m-%d-%Y %H:%M:%S", "%m-%d-%Y %H:%M"], &joined)
        };
    }

    // 其余交给统一的模板列表（YYYY-M-D / D-Mon-Y / Mon D Y）
    try_formats(
        &[
            "%Y-%m-%d %H:%M:%S",
            "%Y-%m-%d %H:%M",
            "%Y-%m-%d",
            "%d-%b-%Y %H:%M:%S",
            "%d-%b-%Y %H:%M",
            "%b %d %Y %H:%M:%S",
            "%b %d %Y %H:%M",
        ],
        raw,
    )
}

/// 解析 `--since` 表达式为绝对时间点（naive，与日志同一时区）。
///
/// 支持：
///   - `now` / `now-30m` / `now+2h`（`30m` / `2 hours` 简写等价于"多久之前"）
///   - `2026-10-17`、`2026-10-17 10:00`、`2026-10-17T10:00:00`
///   - `10/17/2026 10:00`（首段 >12 时按 日/月/年 解释）
pub fn parse_since(spec: &str, now: Option<NaiveDateTime>) -> Result<NaiveDateTime, WcError> {
    let raw = spec.trim();
    if raw.is_empty() {
        return Err(WcError::msg("--since 不能为空"));
    }

    let base = now.unwrap_or_else(|| chrono::Local::now().naive_local());

    if raw.eq_ignore_ascii_case("now") {
        return Ok(base);
    }

    if let Ok(Some(caps)) = RELATIVE_RE.captures(raw) {
        let unit = caps["unit"].to_lowercase();
        let Some(seconds_per) = unit_seconds(&unit) else {
            return Err(time_spec_error(spec));
        };
        let seconds = caps["num"].parse::<i64>().unwrap_or(0) * seconds_per;
        // 裸写法（"30m"）一律是"多久之前"
        let sign = match caps.name("sign").map(|s| s.as_str()) {
            Some("-") => -1,
            Some("+") => 1,
            _ => -1,
        };
        return base
            .checked_add_signed(chrono::Duration::seconds(sign * seconds))
            .ok_or_else(|| time_spec_error(spec));
    }

    if let Some(ts) = parse_log_timestamp(raw) {
        return Ok(ts);
    }

    // 日期本身（无时间部分）单独试：行首正则要求带时刻，这里补齐
    let s = clean(&raw.replace('T', " "));
    let is_bare_slash_date = BARE_DATE_RE.is_match(&s).unwrap_or(false);
    if is_bare_slash_date {
        let caps = BARE_DATE_RE
            .captures(&s)
            .ok()
            .flatten()
            .expect("已判定命中");
        let first: u32 = caps[1].parse().unwrap_or(0);
        let second: u32 = caps[2].parse().unwrap_or(0);
        let year: i64 = caps[3].parse().unwrap_or(0);
        // 首段 >12：首段是日，按 年-日-月 解释
        let fmts: [&str; 1] = if first > 12 {
            ["%Y-%d-%m"]
        } else {
            ["%Y-%m-%d"]
        };
        if let Some(ts) = try_formats(&fmts, &format!("{year}-{first}-{second}")) {
            return Ok(ts);
        }
    } else if let Some(ts) = try_formats(&["%Y-%m-%d", "%Y/%m/%d"], &s) {
        return Ok(ts);
    }

    Err(time_spec_error(spec))
}

/// 按时间窗过滤行，返回 (保留行, 带时间戳的行数, 无时间戳的行数)。
///
/// `since=None` 时原样返回（不做任何解析）。
/// 默认保留无时间戳的行——堆栈的 `at com.foo.Bar.baz(...)` 续行本来就没有
/// 时间戳，丢掉它们等于丢掉最有价值的诊断信息。
pub fn filter_since(
    lines: &[String],
    since: Option<NaiveDateTime>,
    drop_untimestamped: bool,
) -> (Vec<String>, usize, usize) {
    let Some(since) = since else {
        return (lines.to_vec(), 0, 0);
    };
    let mut kept = Vec::new();
    let (mut stamped, mut unstamped) = (0usize, 0usize);
    for line in lines {
        match parse_log_timestamp(line) {
            None => {
                unstamped += 1;
                if !drop_untimestamped {
                    kept.push(line.clone());
                }
            }
            Some(ts) => {
                stamped += 1;
                if ts >= since {
                    kept.push(line.clone());
                }
            }
        }
    }
    (kept, stamped, unstamped)
}

/// 按出现顺序去重（`--context` 会让相邻匹配的上下文互相重叠）。
pub fn dedupe_keep_order(lines: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    lines
        .into_iter()
        .filter(|l| seen.insert(l.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Datelike;

    const NOW: &str = "2026-10-17 12:00:00";
    fn now() -> NaiveDateTime {
        NaiveDateTime::parse_from_str(NOW, "%Y-%m-%d %H:%M:%S").unwrap()
    }
    fn ts(line: &str) -> String {
        parse_log_timestamp(line)
            .map(|t| t.to_string())
            .unwrap_or_default()
    }

    #[test]
    fn parse_log_timestamp_known_formats() {
        // Windchill / log4j 默认格式
        assert_eq!(
            ts("2026-10-17 10:23:45,123 INFO  [a.b.C] (u@h) msg"),
            "2026-10-17 10:23:45"
        );
        assert_eq!(
            ts("2026-10-17 10:23:45.678 ERROR boom"),
            "2026-10-17 10:23:45"
        );
        // 只有一个时间戳（Windchill 部分日志）
        assert_eq!(ts("2026-10-17 10:23:45 WARN x"), "2026-10-17 10:23:45");
        // 只到分钟
        assert_eq!(ts("2026-10-17 10:23 ERROR x"), "2026-10-17 10:23:00");
        // 方括号包裹
        assert_eq!(ts("[2026-10-17 10:23:45,1] INFO x"), "2026-10-17 10:23:45");
        // ISO 8601
        assert_eq!(
            ts("2026-10-17T10:23:45.678+08:00 ERROR x"),
            "2026-10-17 10:23:45"
        );
        assert_eq!(ts("2026-10-17T10:23:45Z ERROR x"), "2026-10-17 10:23:45");
        // 美式斜杠日期（Tomcat 常见）
        assert_eq!(ts("10/17/2026 10:23:45 AM sev"), "2026-10-17 10:23:45");
        assert_eq!(ts("10/17/2026 10:23:45"), "2026-10-17 10:23:45");
        // 首段 >12 时按 日/月/年 解读
        assert_eq!(ts("25/12/2026 08:00:00"), "2026-12-25 08:00:00");
        // 月份名格式
        assert_eq!(ts("17-Oct-2026 10:23:45 catalina"), "2026-10-17 10:23:45");
        assert_eq!(ts("17/Oct/2026 10:23:45 catalina"), "2026-10-17 10:23:45");
        assert_eq!(ts("Oct 17, 2026 10:23:45 AM sev"), "2026-10-17 10:23:45");
    }

    #[test]
    fn parse_log_timestamp_unrecognized() {
        for line in [
            "",
            "\tat com.foo.Bar.baz(Bar.java:10)",
            "java.lang.NullPointerException",
            "Caused by: java.lang.IllegalStateException",
            "2026-13-45 99:99:99 impossible",
            "INFO 没有时间戳",
        ] {
            assert!(parse_log_timestamp(line).is_none(), "应无法识别: {line:?}");
        }
    }

    #[test]
    fn parse_since_relative_and_absolute() {
        let cases: Vec<(&str, &str)> = vec![
            ("now", NOW),
            ("now-30m", "2026-10-17 11:30:00"),
            ("now-2h", "2026-10-17 10:00:00"),
            ("now-1d", "2026-10-16 12:00:00"),
            ("now+2h", "2026-10-17 14:00:00"),
            ("30m", "2026-10-17 11:30:00"),
            ("45s", "2026-10-17 11:59:15"),
            ("2 hours", "2026-10-17 10:00:00"),
            ("3 days", "2026-10-14 12:00:00"),
            ("2026-10-17", "2026-10-17 00:00:00"),
            ("2026-10-17 10:00", "2026-10-17 10:00:00"),
            ("2026-10-17 10:00:30", "2026-10-17 10:00:30"),
            ("2026-10-17T09:30:00", "2026-10-17 09:30:00"),
            ("17/10/2026", "2026-10-17 00:00:00"),
        ];
        for (spec, expected) in cases {
            let got = parse_since(spec, Some(now())).expect(spec);
            assert_eq!(got.to_string(), expected, "spec={spec:?}");
        }
    }

    #[test]
    fn parse_since_rejects() {
        for spec in ["", "   ", "garbage", "next tuesday", "10:00"] {
            assert!(parse_since(spec, Some(now())).is_err(), "应拒绝: {spec:?}");
        }
    }

    #[test]
    fn parse_since_error_message_lists_formats() {
        let err = parse_since("nope", Some(now())).unwrap_err();
        assert!(err.message.contains("now-30m"));
    }

    #[test]
    fn parse_since_defaults_to_real_now() {
        let ts = parse_since("now-1h", None).unwrap();
        assert!(ts.year() > 2020);
    }

    fn lines() -> Vec<String> {
        vec![
            "2026-10-17 09:00:00,1 INFO old".into(),
            "2026-10-17 10:30:00,3 WARN mid".into(),
            "\tat com.foo.Bar.baz(Bar.java:10)".into(),
            "2026-10-17 11:00:00,2 ERROR new".into(),
        ]
    }

    fn since(s: &str) -> Option<NaiveDateTime> {
        Some(NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap())
    }

    #[test]
    fn filter_keeps_recent_and_untimestamped() {
        let (kept, stamped, unstamped) =
            filter_since(&lines(), since("2026-10-17 10:00:00"), false);
        assert_eq!(kept.len(), 3);
        assert_eq!(kept[0], "2026-10-17 10:30:00,3 WARN mid");
        assert_eq!(kept[1], "\tat com.foo.Bar.baz(Bar.java:10)");
        assert_eq!(kept[2], "2026-10-17 11:00:00,2 ERROR new");
        assert_eq!((stamped, unstamped), (3, 1));
    }

    #[test]
    fn filter_can_drop_untimestamped() {
        let (kept, _, _) = filter_since(&lines(), since("2026-10-17 10:00:00"), true);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0], "2026-10-17 10:30:00,3 WARN mid");
        assert_eq!(kept[1], "2026-10-17 11:00:00,2 ERROR new");
    }

    #[test]
    fn filter_none_is_passthrough() {
        let lines = lines();
        let (kept, stamped, unstamped) = filter_since(&lines, None, false);
        assert_eq!(kept, lines);
        assert_eq!((stamped, unstamped), (0, 0));
    }

    #[test]
    fn filter_excludes_everything_before_window() {
        // 时间戳全部早于窗口 → 只剩默认保留的无时间戳堆栈行
        let (kept, _, _) = filter_since(&lines(), since("2026-10-17 23:00:00"), false);
        assert_eq!(kept, ["\tat com.foo.Bar.baz(Bar.java:10)"]);
    }

    #[test]
    fn dedupe_keeps_order() {
        let out = dedupe_keep_order(
            ["a", "b", "a", "c", "b"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        );
        assert_eq!(out, ["a", "b", "c"]);
        let out = dedupe_keep_order(
            ["at X", "at X", "at X"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        );
        assert_eq!(out, ["at X"]);
    }
}
