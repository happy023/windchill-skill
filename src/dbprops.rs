//! Java .properties 解析 + Windchill db.properties 连接信息提取。
//!
//! Windchill 的 `<WT_HOME>/db/db.properties` 里常见键：
//!   wt.pom.jdbc.driver / wt.pom.jdbc.url / wt.pom.dbUser / wt.pom.dbPassword
//! 部分安装只写 host/port/database 分段键，此时按 DB 类型拼出 JDBC URL。

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

// 常见键名后缀，兼容 wt.pom.* 及其他前缀
static URL_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|\.)jdbc\.url$").expect("url key"));
static DRIVER_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|\.)jdbc\.driver$").expect("driver key"));
static USER_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|\.)dbUser$").expect("user key"));
static PASSWORD_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|\.)dbPassword$").expect("password key"));
static HOST_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|\.)jdbc\.host$").expect("host key"));
static PORT_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|\.)jdbc\.port$").expect("port key"));
static SERVICE_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|\.)jdbc\.service$").expect("service key"));
static DATABASE_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|\.)jdbc\.database$").expect("database key"));
static CONTINUATION_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\\r?\n").expect("continuation"));
static KEYVAL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([^=:\s]+)\s*[=:]?\s*(.*)$").expect("keyval"));

const DB_TYPES: [(&str, &str); 2] = [
    ("oracle", "oracle.jdbc.OracleDriver"),
    ("sqlserver", "com.microsoft.sqlserver.jdbc.SQLServerDriver"),
];

/// 解析 .properties 文本（支持 # 注释与反斜杠续行）；保持出现顺序。
pub fn parse_properties(text: &str) -> Vec<(String, String)> {
    let joined = CONTINUATION_RE.replace_all(text, "");
    let mut props = Vec::new();
    for line in joined.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        if let Some(caps) = KEYVAL_RE.captures(line) {
            props.push((caps[1].to_string(), caps[2].trim().to_string()));
        }
    }
    props
}

fn find(props: &[(String, String)], pattern: &Regex) -> Option<String> {
    props
        .iter()
        .find(|(key, value)| !value.is_empty() && pattern.is_match(key))
        .map(|(_, value)| value.clone())
}

/// 按显式 url/driver 判断 DB 类型；都没有时，从分段键推断（service → Oracle）。
pub fn detect_db_type(
    url: Option<&str>,
    driver: Option<&str>,
    db_key_value: Option<&str>,
) -> Option<String> {
    let haystack = format!("{} {}", url.unwrap_or(""), driver.unwrap_or("")).to_lowercase();
    // oracle 在前（与 Python 版 _DB_TYPES 的检查顺序一致）
    if haystack.contains("oracle") {
        return Some("oracle".to_string());
    }
    if haystack.contains("sqlserver") {
        return Some("sqlserver".to_string());
    }
    // 没有显式 url/driver 时，从分段键推断：service → Oracle
    if db_key_value.is_some() {
        return Some("oracle".to_string());
    }
    None
}

fn default_driver(db_type: &str) -> &'static str {
    DB_TYPES
        .iter()
        .find(|(t, _)| *t == db_type)
        .map(|(_, d)| *d)
        .expect("已知 DB 类型")
}

fn build_url(db_type: &str, host: &str, port: Option<&str>, database: Option<&str>) -> String {
    match db_type {
        "oracle" => format!(
            "jdbc:oracle:thin:@//{}:{}/{}",
            host,
            port.unwrap_or("1521"),
            database.unwrap_or("")
        ),
        "sqlserver" => format!(
            "jdbc:sqlserver://{}:{};databaseName={}",
            host,
            port.unwrap_or("1433"),
            database.unwrap_or("")
        ),
        other => panic!("不支持的 DB 类型: {other}"),
    }
}

/// 从 db.properties 文本提取 JDBC 连接信息；缺项为 None。
#[derive(Debug, Clone, PartialEq)]
pub struct DbPropsInfo {
    pub db_type: Option<String>,
    pub url: Option<String>,
    pub driver: Option<String>,
    pub user: Option<String>,
    pub password: Option<String>,
}

impl DbPropsInfo {
    pub fn to_json(&self) -> Value {
        json!({
            "type": self.db_type,
            "url": self.url,
            "driver": self.driver,
            "user": self.user,
            "password": self.password,
        })
    }
}

pub fn parse_db_properties(text: &str) -> DbPropsInfo {
    let props = parse_properties(text);
    let mut url = find(&props, &URL_KEY);
    let mut driver = find(&props, &DRIVER_KEY);
    let user = find(&props, &USER_KEY);
    let password = find(&props, &PASSWORD_KEY);
    let host = find(&props, &HOST_KEY);
    let port = find(&props, &PORT_KEY);
    let db_key = find(&props, &SERVICE_KEY).or_else(|| find(&props, &DATABASE_KEY));
    let db_type = detect_db_type(url.as_deref(), driver.as_deref(), db_key.as_deref());

    if url.is_none() && host.is_some() && db_type.is_some() {
        url = Some(build_url(
            db_type.as_deref().expect("已判定"),
            host.as_deref().expect("已判定"),
            port.as_deref(),
            db_key.as_deref(),
        ));
    }
    if driver.is_none() && db_type.is_some() {
        driver = Some(default_driver(db_type.as_deref().expect("已判定")).to_string());
    }

    DbPropsInfo {
        db_type,
        url,
        driver,
        user,
        password,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_basic_properties() {
        let text = "# comment\n\
                    wt.pom.jdbc.driver=oracle.jdbc.OracleDriver\n\
                    wt.pom.jdbc.url=jdbc:oracle:thin:@//dbhost:1521/wind\n\
                    wt.pom.dbUser=windchill\n\
                    wt.pom.dbPassword=s3cret\n";
        let props = parse_properties(text);
        assert_eq!(
            props.iter().find(|(k, _)| k == "wt.pom.dbUser").unwrap().1,
            "windchill"
        );
        assert_eq!(
            props
                .iter()
                .find(|(k, _)| k == "wt.pom.dbPassword")
                .unwrap()
                .1,
            "s3cret"
        );
    }

    #[test]
    fn oracle_full() {
        let text = "wt.pom.jdbc.driver=oracle.jdbc.OracleDriver\n\
                    wt.pom.jdbc.url=jdbc:oracle:thin:@//dbhost:1521/wind\n\
                    wt.pom.dbUser=wc\nwt.pom.dbPassword=pw\n";
        let info = parse_db_properties(text);
        assert_eq!(info.db_type.as_deref(), Some("oracle"));
        assert!(
            info.url
                .as_deref()
                .unwrap()
                .starts_with("jdbc:oracle:thin:")
        );
        assert_eq!(info.user.as_deref(), Some("wc"));
        assert_eq!(info.password.as_deref(), Some("pw"));
    }

    #[test]
    fn sqlserver_url() {
        let text = "wt.pom.jdbc.url=jdbc:sqlserver://db:1433;databaseName=wind\nwt.pom.dbUser=sa\n";
        let info = parse_db_properties(text);
        assert_eq!(info.db_type.as_deref(), Some("sqlserver"));
        // 驱动缺失时按类型补默认驱动
        assert!(
            info.driver
                .as_deref()
                .unwrap()
                .to_lowercase()
                .contains("sqlserver")
        );
    }

    #[test]
    fn url_built_from_split_keys() {
        // 部分安装只写 host/port/database 分段键
        let text = "wt.pom.jdbc.driver=oracle.jdbc.OracleDriver\n\
                    wt.pom.jdbc.host=dbhost\n\
                    wt.pom.jdbc.port=1522\n\
                    wt.pom.jdbc.database=wind\n\
                    wt.pom.dbUser=wc\n";
        let info = parse_db_properties(text);
        assert_eq!(
            info.url.as_deref(),
            Some("jdbc:oracle:thin:@//dbhost:1522/wind")
        );
    }

    #[test]
    fn missing_info_returns_none() {
        let info = parse_db_properties("foo=bar\n");
        assert_eq!(info.url, None);
        assert_eq!(info.db_type, None);
    }

    #[test]
    fn continuation_line() {
        let text = "wt.pom.jdbc.url=jdbc:oracle:thin:@//dbhost:\\\n1521/wind\n";
        let props = parse_properties(text);
        assert_eq!(
            props
                .iter()
                .find(|(k, _)| k == "wt.pom.jdbc.url")
                .unwrap()
                .1,
            "jdbc:oracle:thin:@//dbhost:1521/wind"
        );
    }
}
