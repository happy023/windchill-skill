//! xconfmanager 输出解析：把 -p 查询结果解析成结构化数据。
//!
//! xconfmanager -p <key> 的输出因版本/平台不同有几种常见格式，解析器依次兼容：
//!
//! 1. XML 属性式:  `<Property Name="wt.http.verbose" Value="true" targetFile=".../wt.properties"/>`
//! 2. 标签式:      `Property: <key>` / `Value: <value>` / `Target file: <path>`
//! 3. properties 式: `<key>=<value>`
//!
//! 解析不到时返回 None，由调用方报错并附原始输出。

use std::sync::LazyLock;

use fancy_regex::Regex;
use regex::Regex as StdRegex;

static XML_PROP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<Property\s+([^>]*?)/?>").expect("xconf xml"));
static ATTR_RE: LazyLock<StdRegex> =
    LazyLock::new(|| StdRegex::new(r#"(\w+)\s*=\s*"([^"]*)""#).expect("xconf attr"));
static LABELED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?im)^\s*(Property(?:\s*Name)?|Value|Target\s*[Ff]ile|File)\s*[:=]\s*(.+?)\s*$")
        .expect("xconf labeled")
});

/// 一条 xconf 属性：{key, value, target_file}。
#[derive(Debug, Clone, PartialEq)]
pub struct XConfEntry {
    pub key: String,
    pub value: Option<String>,
    pub target_file: Option<String>,
}

impl XConfEntry {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "key": self.key,
            "value": self.value,
            "target_file": self.target_file,
        })
    }
}

/// 解析 xconfmanager -p 输出；失败返回 None。
pub fn parse_get(text: &str, key: &str) -> Option<XConfEntry> {
    // 1. XML 属性式
    for caps in XML_PROP_RE.captures_iter(text).flatten() {
        let seg = caps.get(1)?.as_str();
        let mut name = None;
        let mut value = None;
        let mut target_file = None;
        for attr in ATTR_RE.captures_iter(seg) {
            let k = attr[1].to_lowercase();
            let v = attr.get(2).map(|m| m.as_str().to_string());
            match k.as_str() {
                "name" => name = v,
                "value" => value = v,
                "targetfile" => target_file = v,
                _ => {}
            }
        }
        if let Some(name) = name
            && (name == key || name.contains(key))
        {
            return Some(XConfEntry {
                key: name,
                value,
                target_file,
            });
        }
    }

    // 2. 标签式
    let mut value: Option<String> = None;
    let mut target_file: Option<String> = None;
    for caps in LABELED_RE.captures_iter(text).flatten() {
        let low = caps[1].to_lowercase();
        if low.starts_with("value") {
            value = caps.get(2).map(|m| m.as_str().to_string());
        } else if low.contains("file") {
            target_file = caps.get(2).map(|m| m.as_str().to_string());
        }
    }
    if value.is_some() || target_file.is_some() {
        return Some(XConfEntry {
            key: key.to_string(),
            value,
            target_file,
        });
    }

    // 3. properties 式 key=value
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            return Some(XConfEntry {
                key: key.to_string(),
                value: Some(v.trim().to_string()),
                target_file: None,
            });
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "wt.http.verbose";

    #[test]
    fn xml_format() {
        let text = "Some banner line\n\
                    <Property Name=\"wt.http.verbose\" Value=\"true\" \
                    targetFile=\"/opt/ptc/Windchill_12.0/codebase/wt.properties\"/>\n";
        let result = parse_get(text, KEY).expect("应解析成功");
        assert_eq!(
            result,
            XConfEntry {
                key: KEY.into(),
                value: Some("true".into()),
                target_file: Some("/opt/ptc/Windchill_12.0/codebase/wt.properties".into()),
            }
        );
    }

    #[test]
    fn labeled_format() {
        let text = "Property: wt.http.verbose\nValue: false\n\
                    Target file: D:\\ptc\\Windchill\\codebase\\wt.properties\n";
        let result = parse_get(text, KEY).expect("应解析成功");
        assert_eq!(result.value.as_deref(), Some("false"));
        assert_eq!(
            result.target_file.as_deref(),
            Some("D:\\ptc\\Windchill\\codebase\\wt.properties")
        );
    }

    #[test]
    fn properties_format() {
        let text = "banner\nwt.http.verbose=true\nother.prop=x\n";
        let result = parse_get(text, KEY).expect("应解析成功");
        assert_eq!(result.value.as_deref(), Some("true"));
        assert_eq!(result.target_file, None);
    }

    #[test]
    fn properties_format_ignores_other_keys() {
        assert!(parse_get("other.prop=1\n", KEY).is_none());
    }

    #[test]
    fn unparseable_returns_none() {
        assert!(parse_get("total garbage\nno match here\n", KEY).is_none());
        assert!(parse_get("", KEY).is_none());
    }
}
