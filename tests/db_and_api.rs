//! wc db / api 库层测试（移植 test_db.py、test_db_cli.py、test_api_server_base.py 的纯逻辑部分）。

mod common;

use std::collections::BTreeMap;

use serde_json::json;
use windchill_cli::api;
use windchill_cli::config::Profile;
use windchill_cli::db;

// ---------------------------------------------------------------- JDBC URL 解析

#[test]
fn parse_jdbc_oracle_service() {
    let t = db::parse_jdbc_url("jdbc:oracle:thin:@//dbhost:1521/wind").unwrap();
    assert_eq!(t.db_type, "oracle");
    assert_eq!(t.host, "dbhost");
    assert_eq!(t.port, 1521);
    assert_eq!(t.service.as_deref(), Some("wind"));
    assert!(!t.is_sid);
}

#[test]
fn parse_jdbc_oracle_service_default_port() {
    let t = db::parse_jdbc_url("jdbc:oracle:thin:@//dbhost/wind").unwrap();
    assert_eq!(t.port, 1521);
    assert_eq!(t.service.as_deref(), Some("wind"));
}

#[test]
fn parse_jdbc_oracle_sid() {
    let t = db::parse_jdbc_url("jdbc:oracle:thin:@dbhost:1521:wind").unwrap();
    assert_eq!(t.db_type, "oracle");
    assert_eq!(t.host, "dbhost");
    assert_eq!(t.port, 1521);
    assert_eq!(t.service.as_deref(), Some("wind"));
    assert!(t.is_sid);
}

#[test]
fn parse_jdbc_oracle_sid_special_chars() {
    // SID 允许 $ # _
    let t = db::parse_jdbc_url("jdbc:oracle:thin:@dbhost:1521:wind$1").unwrap();
    assert_eq!(t.service.as_deref(), Some("wind$1"));
    assert!(t.is_sid);
}

#[test]
fn parse_jdbc_sqlserver() {
    let t = db::parse_jdbc_url("jdbc:sqlserver://dbhost:1433;databaseName=wind").unwrap();
    assert_eq!(t.db_type, "sqlserver");
    assert_eq!(t.host, "dbhost");
    assert_eq!(t.port, 1433);
    assert_eq!(t.database.as_deref(), Some("wind"));
}

#[test]
fn parse_jdbc_sqlserver_default_port_and_db() {
    let t = db::parse_jdbc_url("jdbc:sqlserver://dbhost").unwrap();
    assert_eq!(t.port, 1433);
    assert_eq!(t.database, None);
}

#[test]
fn parse_jdbc_sqlserver_query_param() {
    // Python 版按 [;?] 分割参数：? 之后整段作为参数区，& 不分割（与实现一致）
    let t = db::parse_jdbc_url("jdbc:sqlserver://dbhost?databaseName=wind&encrypt=true").unwrap();
    assert_eq!(t.database.as_deref(), Some("wind&encrypt=true"));
}

#[test]
fn parse_jdbc_rejects_unknown() {
    assert!(db::parse_jdbc_url("jdbc:mysql://db:3306/x").is_err());
    assert!(db::parse_jdbc_url("not a url").is_err());
    assert!(db::parse_jdbc_url("").is_err());
}

// ---------------------------------------------------------------- limit 包装

#[test]
fn wrap_limit_oracle_uses_subquery_and_rownum() {
    // Oracle 用子查询 + ROWNUM：兼容 11g/12c+
    assert_eq!(
        db::wrap_limit("select * from t;", "oracle", 100).unwrap(),
        "SELECT * FROM (\nselect * from t\n) WHERE ROWNUM <= 100"
    );
}

#[test]
fn wrap_limit_sqlserver_uses_top() {
    assert_eq!(
        db::wrap_limit("select * from t", "sqlserver", 50).unwrap(),
        "SELECT TOP 50 * FROM (\nselect * from t\n) AS _wc_limit"
    );
}

#[test]
fn wrap_limit_rejects_unknown_type() {
    assert!(db::wrap_limit("select 1", "mysql", 10).is_err());
}

// ---------------------------------------------------------------- 数据字典 SQL

#[test]
fn tables_sql_oracle_uses_all_tables() {
    let sql = db::tables_sql("oracle", "WTDocument*").unwrap();
    assert!(sql.contains("all_tables"));
    assert!(sql.contains("UPPER(table_name) LIKE UPPER('WTDocument%')"));
    // 单引号转义
    let sql = db::tables_sql("oracle", "a'b").unwrap();
    assert!(sql.contains("'a''b'"));
}

#[test]
fn tables_sql_sqlserver_uses_information_schema() {
    let sql = db::tables_sql("sqlserver", "*Part*").unwrap();
    assert!(sql.contains("information_schema.tables"));
    assert!(sql.contains("LIKE '%Part%'"));
}

#[test]
fn tables_sql_rejects_unknown_type() {
    assert!(db::tables_sql("mysql", "x").is_err());
}

// ---------------------------------------------------------------- 密码解析

#[test]
fn resolve_db_password_priority_and_encrypted_skip() {
    let _env = common::cli_env();
    // profile 密码是加密占位符 → 跳过
    assert_eq!(
        db::resolve_db_password("dev", Some("encrypted.wt.pom.dbPassword")),
        None
    );
    // profile 明文密码可用
    assert_eq!(
        db::resolve_db_password("dev", Some("real-pw")),
        Some("real-pw".to_string())
    );
    // 空串视为缺失
    assert_eq!(db::resolve_db_password("dev", Some("")), None);
}

#[test]
fn encrypted_password_check() {
    assert!(db::is_windchill_encrypted_password(Some(
        "encrypted.wt.pom.dbPassword"
    )));
    assert!(db::is_windchill_encrypted_password(Some(" ENCRYPTED.X ")));
    assert!(!db::is_windchill_encrypted_password(Some("plain")));
    assert!(!db::is_windchill_encrypted_password(None));
}

// ---------------------------------------------------------------- profile db 段解析

#[test]
fn resolve_profile_db_requires_url_and_type() {
    let mut p = Profile {
        name: "dev".into(),
        db: json!({"user": "wc"}),
        ..Default::default()
    };
    let err = db::resolve_profile_db(&p).unwrap_err();
    assert!(err.0.contains("缺少数据库连接信息"));

    p.db = json!({"url": "jdbc:oracle:thin:@//db:1521/wind", "type": "oracle"});
    let err = db::resolve_profile_db(&p).unwrap_err();
    assert!(err.0.contains("缺少 user"));
}

#[test]
fn resolve_profile_db_ok() {
    let mut p = Profile {
        name: "dev".into(),
        db: json!({
            "url": "jdbc:oracle:thin:@//db:1521/wind",
            "type": "oracle",
            "user": "wc",
            "password": " pw ",
        }),
        ..Default::default()
    };
    let (target, user, password, lib_dir) = db::resolve_profile_db(&p).unwrap();
    assert_eq!(target.host, "db");
    assert_eq!(user, "wc");
    assert_eq!(password, " pw ");
    assert_eq!(
        lib_dir,
        std::env::var("WC_ORACLE_LIB_DIR")
            .ok()
            .filter(|s| !s.is_empty())
    );
    // oracle_lib_dir / WC_ORACLE_LIB_DIR 透传
    p.db["oracle_lib_dir"] = json!("C:\\instantclient");
    let (_, _, _, lib_dir) = db::resolve_profile_db(&p).unwrap();
    assert_eq!(lib_dir.as_deref(), Some("C:\\instantclient"));
}

#[test]
fn connect_rejects_unsupported_type() {
    let t = db::parse_jdbc_url("jdbc:oracle:thin:@//db:1521/wind").unwrap();
    // 未启用 feature 时返回明确提示（启用时连接失败而非提示）
    let result = db::connect(&t, "u", "p", 60, None);
    if let Err(e) = result {
        // 两种可接受结果：未启用 feature 的提示（CI 无 Instant Client）
        assert!(
            e.0.contains("feature") || e.0.contains("Oracle 连接失败"),
            "unexpected: {e}"
        );
    }
}

// ---------------------------------------------------------------- expand_codebase_url

fn raw_map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn expand_codebase_url_full_chain() {
    let raw = raw_map(&[
        ("wt.webserver.protocol", "http"),
        ("wt.rmi.server.hostname", "pdm.example.com"),
        ("wt.webserver.port", "80"),
        ("wt.webapp.name", "Windchill"),
        (
            "wt.server.codebase",
            "$(wt.webserver.protocol)\\:\\/\\/$ wt.skip",
        ),
    ]);
    // $(wt.webserver.protocol) 展开为 http，"\:"→":"、"\/"→"/"；"$ wt.skip" 原样保留
    assert_eq!(
        api::expand_codebase_url(&raw).as_deref(),
        Some("http://$ wt.skip")
    );
}

#[test]
fn expand_codebase_url_macro_expansion() {
    let raw = raw_map(&[
        ("wt.webserver.protocol", "http"),
        ("wt.rmi.server.hostname", "pdm.example.com"),
        ("wt.webserver.port", "8080"),
        ("wt.webapp.name", "Windchill"),
        (
            "wt.server.codebase",
            "$(wt.webserver.protocol)://$(wt.rmi.server.hostname):$(wt.webserver.port)/$(wt.webapp.name)",
        ),
    ]);
    assert_eq!(
        api::expand_codebase_url(&raw).as_deref(),
        Some("http://pdm.example.com:8080/Windchill")
    );
}

#[test]
fn expand_codebase_url_escapes_and_depth() {
    // \: 与 \/ 转义还原
    let raw = raw_map(&[
        ("wt.webserver.protocol", "https"),
        ("wt.rmi.server.hostname", "h"),
        ("wt.webserver.port", "443"),
        ("wt.webapp.name", "W"),
        (
            "wt.server.codebase",
            "$(wt.webserver.protocol)\\:\\/\\/$(...)//$(wt.rmi.server.hostname):$(wt.webserver.port)/$(wt.webapp.name)",
        ),
    ]);
    // $(...) 引用缺失宏原样保留；https 前缀已成形 → 返回拼接结果
    assert_eq!(
        api::expand_codebase_url(&raw).as_deref(),
        Some("https://$(...)//h:443/W")
    );
}

#[test]
fn expand_codebase_url_none_cases() {
    assert_eq!(api::expand_codebase_url(&raw_map(&[])), None);
    let raw = raw_map(&[("wt.server.codebase", "not-a-url")]);
    assert_eq!(api::expand_codebase_url(&raw), None);
}

#[test]
fn expand_codebase_url_trailing_slash_stripped() {
    let raw = raw_map(&[("wt.server.codebase", "http://h:8080/Windchill/")]);
    assert_eq!(
        api::expand_codebase_url(&raw).as_deref(),
        Some("http://h:8080/Windchill")
    );
}

// ---------------------------------------------------------------- server_base_url

#[test]
fn server_base_url_reads_properties_via_ssh() {
    let env = common::cli_env();
    env.handler(|cmd| {
        if cmd.contains("wt.properties") {
            return Some(common::ok(
                "wt.webserver.protocol=http\n\
                 wt.rmi.server.hostname=pdm.example.com\n\
                 wt.webserver.port=8080\n\
                 wt.webapp.name=Windchill\n\
                 wt.server.codebase=$(wt.webserver.protocol)://$(wt.rmi.server.hostname):$(wt.webserver.port)/$(wt.webapp.name)\n",
            ));
        }
        None
    });
    let result = api::server_base_url(None).unwrap();
    assert_eq!(result["base_url"], "http://pdm.example.com:8080/Windchill");
    assert_eq!(result["profile"], "dev");
    assert_eq!(result["raw"]["wt.webserver.port"], "8080");
}

#[test]
fn server_base_url_missing_codebase_fails() {
    let env = common::cli_env();
    env.handler(|cmd| {
        if cmd.contains("wt.properties") {
            return Some(common::ok("wt.webserver.port=8080\n"));
        }
        None
    });
    let err = api::server_base_url(None).unwrap_err();
    assert!(err.message.contains("wt.server.codebase"));
}

#[test]
fn server_base_url_ssh_failure_propagates() {
    let env = common::cli_env();
    env.handler(|_| None); // 读取失败（exit 1）
    let err = api::server_base_url(None).unwrap_err();
    assert!(err.message.contains("读取 wt.properties 失败"));
}

#[test]
fn server_base_url_requires_wt_home() {
    let _env = common::cli_env();
    let mut p = windchill_cli::config::get_profile(Some("dev")).unwrap();
    p.wt_home = String::new();
    windchill_cli::config::upsert_profile(&p, true).unwrap();
    let err = api::server_base_url(None).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("wt_home"));
}

// ---------------------------------------------------------------- list_profiles

#[test]
fn list_profiles_includes_db_info() {
    let env = common::cli_env();
    env.handler(|_| None);
    let mut p = windchill_cli::config::get_profile(Some("dev")).unwrap();
    p.db = json!({"type": "oracle", "url": "jdbc:oracle:thin:@//db:1521/wind"});
    windchill_cli::config::upsert_profile(&p, true).unwrap();

    let result = api::list_profiles().unwrap();
    assert_eq!(result["ok"], true);
    let profiles = result["profiles"].as_array().unwrap();
    let dev = profiles.iter().find(|x| x["name"] == "dev").unwrap();
    assert_eq!(dev["has_db"], true);
    assert_eq!(dev["db_type"], "oracle");
    assert_eq!(dev["protected"], false);
    assert!(result["config_path"].as_str().is_some());
}

// ---------------------------------------------------------------- db_query guard

#[test]
fn db_query_rejects_non_readonly() {
    let env = common::cli_env();
    env.handler(|_| None);
    let mut p = windchill_cli::config::get_profile(Some("dev")).unwrap();
    p.db = json!({"type": "oracle", "url": "jdbc:oracle:thin:@//db:1521/wind", "user": "u", "password": "p"});
    windchill_cli::config::upsert_profile(&p, true).unwrap();

    let err = api::db_query("delete from t", None, 100, 60).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("SQL 未通过只读校验"));
}

#[test]
fn db_query_rejects_bad_limit() {
    let _env = common::cli_env();
    let err = api::db_query("select 1", None, 0, 60).unwrap_err();
    assert_eq!(err.code, 2);
    let err = api::db_query("select 1", None, 99999, 60).unwrap_err();
    assert_eq!(err.code, 2);
}

#[test]
fn db_query_requires_db_section() {
    let env = common::cli_env();
    env.handler(|_| None);
    let err = api::db_query("select 1", None, 100, 60).unwrap_err();
    assert!(err.message.contains("缺少数据库连接信息"));
}
