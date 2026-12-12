//! windchill status 输出解析：把人读文本解析成结构化组件状态。
//!
//! 解析逻辑与命令模板解耦——只依赖输出文本中的组件名与状态词，
//! 兼容 "MethodServer: running" / "ServerManager is running" 等常见格式。

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

/// 长的放前面，避免 backgroundmethodserver 被 methodserver 抢先匹配
const COMPONENTS: [&str; 5] = [
    "backgroundmethodserver",
    "methodserver",
    "servermanager",
    "tomcat",
    "apache",
];

// 状态词："not running" 必须先于 "running" 判断
static STOPPED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(not running|stopped|down|dead|failed)\b").expect("stopped")
});
static RUNNING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(running|started|up|ok|alive)\b").expect("running"));

/// 解析结果：组件状态表（保持出现顺序）+ overall。
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub components: Vec<(String, String)>,
    pub overall: String,
}

impl Status {
    pub fn get(&self, component: &str) -> Option<&str> {
        self.components
            .iter()
            .find(|(name, _)| name == component)
            .map(|(_, state)| state.as_str())
    }

    pub fn to_json(&self) -> Value {
        let mut components = serde_json::Map::new();
        for (name, state) in &self.components {
            components.insert(name.clone(), json!(state));
        }
        json!({"components": components, "overall": self.overall})
    }
}

/// 解析 status 输出。
pub fn parse_status(text: &str) -> Status {
    let mut components: Vec<(String, String)> = Vec::new();
    let lower = text.to_lowercase();
    for line in text.lines() {
        let line_lower = line.to_lowercase();
        for comp in COMPONENTS {
            let already = components.iter().any(|(name, _)| name == comp);
            if line_lower.contains(comp) && !already {
                if STOPPED.is_match(&line_lower) {
                    components.push((comp.to_string(), "stopped".into()));
                } else if RUNNING.is_match(&line_lower) {
                    components.push((comp.to_string(), "running".into()));
                }
                break;
            }
        }
    }

    // Windows 上 windchill status 返回 ServerManager 统计信息而非组件列表
    let has_servermanager = components.iter().any(|(name, _)| name == "servermanager");
    if !has_servermanager
        && lower.contains("start date")
        && lower.contains("number of servers launched")
    {
        components.push(("servermanager".into(), "running".into()));
    }

    let overall = if components.is_empty() {
        "unknown"
    } else if components.iter().all(|(_, s)| s == "running") {
        "running"
    } else if components.iter().all(|(_, s)| s == "stopped") {
        "stopped"
    } else {
        "partial"
    };

    Status {
        components,
        overall: overall.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colon_format() {
        let text = "MethodServer: running\nServerManager: running\nTomcat: stopped\n";
        let result = parse_status(text);
        assert_eq!(
            result.components,
            vec![
                ("methodserver".to_string(), "running".to_string()),
                ("servermanager".to_string(), "running".to_string()),
                ("tomcat".to_string(), "stopped".to_string()),
            ]
        );
        assert_eq!(result.overall, "partial");
    }

    #[test]
    fn is_running_format() {
        let text = "ServerManager is running\nTomcat is stopped\n";
        let result = parse_status(text);
        assert_eq!(result.get("servermanager"), Some("running"));
        assert_eq!(result.get("tomcat"), Some("stopped"));
    }

    #[test]
    fn not_running_beats_running() {
        let text = "BackgroundMethodServer is not running\nMethodServer is running\n";
        let result = parse_status(text);
        assert_eq!(result.get("backgroundmethodserver"), Some("stopped"));
        assert_eq!(result.get("methodserver"), Some("running"));
        assert_eq!(result.overall, "partial");
    }

    #[test]
    fn all_running() {
        let text = "MethodServer: Running\nTomcat: Running\n";
        assert_eq!(parse_status(text).overall, "running");
    }

    #[test]
    fn empty_output_unknown() {
        assert_eq!(parse_status("").overall, "unknown");
        assert!(
            parse_status("some unrelated output\n")
                .components
                .is_empty()
        );
    }

    #[test]
    fn windows_servermanager_stats() {
        let text = "Start date: 2026-10-17\nNumber of servers launched: 2\n";
        let result = parse_status(text);
        assert_eq!(result.get("servermanager"), Some("running"));
        assert_eq!(result.overall, "running");
    }
}
