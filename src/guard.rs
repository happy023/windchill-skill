//! 危险命令护栏：wc shell 透传前的关键词拦截，以及写操作的 --yes/--force 确认。

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::error::{WcError, WcResult};

/// 危险词表：命中即要求显式确认
pub const DANGEROUS_WORDS: [&str; 11] = [
    "stop", "restart", "shutdown", "kill", "rm", "del", "rmdir", "format", "drop", "truncate",
    "reboot",
];

/// 词边界匹配，避免命中 model/delete 或 /opt/ptc/rm/ 之类路径片段
static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)(?<![\w./\\-])({})(?!\w)",
        DANGEROUS_WORDS.join("|")
    ))
    .expect("guard 危险词正则")
});

/// 返回命令中命中的危险词（去重、小写，保持出现顺序）。
pub fn find_dangerous(cmd: &str) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for hit in PATTERN.find_iter(cmd).flatten() {
        let word = hit.as_str().to_lowercase();
        if !seen.contains(&word) {
            seen.push(word);
        }
    }
    seen
}

/// 写/危险操作护栏：必须 --yes 显式确认；protected profile 另需 --force 二次确认。
pub fn require_write_confirm(
    action: &str,
    protected: bool,
    profile_name: &str,
    yes: bool,
    force: bool,
) -> WcResult<()> {
    if !yes {
        return Err(
            WcError::msg(format!("{action} 属于危险操作，如确认执行请加 --yes"))
                .with_code(2)
                .with_extra("action", action),
        );
    }
    if protected && !force {
        return Err(WcError::msg(format!(
            "profile [{profile_name}] 标记为 protected，危险操作需同时加 --force 二次确认"
        ))
        .with_code(2)
        .with_extra("action", action));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_dangerous_words() {
        assert_eq!(find_dangerous("windchill stop"), ["stop"]);
        assert_eq!(find_dangerous("rm -rf /tmp/x"), ["rm"]);
        assert_eq!(find_dangerous("shutdown -h now"), ["shutdown"]);
        let mut hits = find_dangerous("windchill stop && rm -rf logs");
        hits.sort();
        assert_eq!(hits, ["rm", "stop"]);
    }

    #[test]
    fn case_insensitive() {
        assert_eq!(find_dangerous("KILL -9 123"), ["kill"]);
    }

    #[test]
    fn normal_words_not_flagged() {
        // model/delete 不误报
        assert!(find_dangerous("echo model deleted files").is_empty());
        assert!(find_dangerous("windchill version").is_empty());
        // stopwords 不含词边界
        assert!(find_dangerous("grep stopwords.log app.log").is_empty());
    }

    #[test]
    fn path_fragment_not_flagged() {
        // 路径片段里的 rm/del 不应误报
        assert!(find_dangerous("cat /opt/ptc/rm/readme.txt").is_empty());
    }

    #[test]
    fn write_confirm_requires_yes() {
        let err = require_write_confirm("deploy", false, "dev", false, false).unwrap_err();
        assert_eq!(err.code, 2);
        assert_eq!(err.message, "deploy 属于危险操作，如确认执行请加 --yes");
        assert_eq!(
            err.extra.get("action").and_then(|v| v.as_str()),
            Some("deploy")
        );
        require_write_confirm("deploy", false, "dev", true, false).unwrap();
    }

    #[test]
    fn write_confirm_protected_requires_force() {
        let err = require_write_confirm("deploy", true, "prod", true, false).unwrap_err();
        assert_eq!(err.code, 2);
        assert!(err.message.contains("--force"));
        require_write_confirm("deploy", true, "prod", true, true).unwrap();
    }
}
