//! SQL 只读校验器：wc db 的第一道护栏（第二道是 DB 会话/账号层，见 db.rs）。
//!
//! 判定规则（全部在去掉注释、清空字符串字面量后的文本上做，防注释/大小写绕过）：
//!   - 只允许单条 SELECT 或 WITH 开头的语句；
//!   - 除末尾一个分号外不允许出现分号（防多语句）；
//!   - 全文扫描写操作/DDL/PLSQL 关键词（含 FOR UPDATE、SELECT INTO）。
//!
//! 已知边界：关键词扫描作用于列名时可能误报（如某表真有名为 "update" 的列），
//! 宁可误报不可漏报——这是面向 agent 的只读通道，不是通用 SQL 客户端。

use std::sync::LazyLock;

use fancy_regex::Regex;

/// 写操作 / DDL / PLSQL / 危险关键词（词边界匹配，大小写不敏感）
/// update 同时覆盖 FOR UPDATE；into 覆盖 SQL Server 的 SELECT ... INTO 建表
pub const FORBIDDEN_KEYWORDS: [&str; 21] = [
    "insert", "update", "delete", "merge", "drop", "create", "alter", "truncate", "grant",
    "revoke", "deny", "exec", "execute", "call", "begin", "declare", "set", "commit", "rollback",
    "lock", "into",
];

static FORBIDDEN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)(?<![\w$#])({})(?![\w$#])",
        FORBIDDEN_KEYWORDS.join("|")
    ))
    .expect("sqlguard 关键词正则")
});

/// 去注释、清空字符串/引用标识符内容。
///
/// - `--` 行注释、`/* */` 块注释整体移除（内容不参与关键词扫描，防止
///   注释里藏写操作、也防止注释里的词误报）；
/// - '...' 字符串字面量内容清空为 ''（其中的分号/关键词不参与判定）；
/// - "..." 引用标识符内容清空（避免名为 update 之类的列误报）。
fn strip_comments_and_strings(sql: &str) -> String {
    let chars: Vec<char> = sql.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(sql.len());
    let mut i = 0;
    while i < n {
        let ch = chars[i];
        let nxt = if i + 1 < n { chars[i + 1] } else { '\0' };
        if ch == '-' && nxt == '-' {
            while i < n && chars[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && nxt == '*' {
            i += 2;
            while i + 1 < n && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2; // 未闭合的块注释会吃掉剩余文本，留给 DB 报错即可
        } else if ch == '\'' {
            out.push_str("''");
            i += 1;
            while i < n {
                if chars[i] == '\'' {
                    if i + 1 < n && chars[i + 1] == '\'' {
                        // '' 转义
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
        } else if ch == '"' {
            i += 1;
            while i < n && chars[i] != '"' {
                i += 1;
            }
            i += 1;
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

/// 校验 SQL 是否为单条只读查询。合法返回 None，否则返回拒绝原因。
pub fn validate_readonly(sql: &str) -> Option<String> {
    let mut body = strip_comments_and_strings(sql).trim().to_string();
    if body.is_empty() {
        return Some("空 SQL（或全是注释）".into());
    }
    // 末尾允许一个分号，其余位置出现分号即视为多语句
    if body.ends_with(';') {
        body.pop();
        body = body.trim_end().to_string();
    }
    if body.contains(';') {
        return Some("检测到多语句（分号），只允许单条 SELECT/WITH".into());
    }
    if body.is_empty() {
        return Some("空 SQL（只有一个分号）".into());
    }
    let head: String = body.chars().take_while(char::is_ascii_alphabetic).collect();
    if !matches!(head.to_lowercase().as_str(), "select" | "with") {
        return Some("只允许 SELECT 或 WITH 开头的查询".into());
    }
    if let Ok(Some(hit)) = FORBIDDEN_RE.find(&body) {
        return Some(format!(
            "检测到禁止的关键词: {}",
            hit.as_str().to_uppercase()
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(sql: &str) {
        assert!(validate_readonly(sql).is_none(), "应通过却被拒: {sql:?}");
    }

    fn bad(sql: &str) -> String {
        validate_readonly(sql).unwrap_or_else(|| panic!("应拒绝却通过: {sql:?}"))
    }

    // ---- 合法查询 ----

    #[test]
    fn plain_select() {
        ok("select * from wtdocument");
        ok("SELECT id, name FROM wtpart WHERE name = 'x'");
    }

    #[test]
    fn case_and_whitespace() {
        ok("  \n\t SeLeCt * from t");
        ok("\n\nWITH cte AS (SELECT 1 AS a) SELECT * FROM cte");
    }

    #[test]
    fn with_cte() {
        ok("with x as (select id from a) select * from x");
    }

    #[test]
    fn trailing_semicolon_allowed() {
        ok("select * from t;");
    }

    #[test]
    fn comments_allowed() {
        ok("-- 查询所有文档\nselect * from wtdocument");
        ok("/* 注释里写 drop table x 也没关系 */ select 1 from dual");
        ok("select 1 -- 行尾注释 delete from t");
    }

    #[test]
    fn forbidden_word_inside_string_ok() {
        ok("select * from t where status = 'deleted'");
        ok("select 'a;b' from t"); // 字符串里的分号不算多语句
    }

    // ---- 拒绝项 ----

    #[test]
    fn empty_or_comment_only() {
        assert!(bad("").contains("空"));
        assert!(bad("   ").contains("空"));
        assert!(bad("-- just a comment").contains("空"));
        assert!(bad(";").contains("分号"));
    }

    #[test]
    fn dml_rejected() {
        // DML 开头直接被"只允许 SELECT/WITH 开头"拦截
        bad("insert into t values (1)");
        bad("update t set a = 1");
        bad("delete from t");
        bad("merge into t using s on (t.id = s.id) when matched then update set x=1");
    }

    #[test]
    fn ddl_rejected() {
        for kw in [
            "drop table t",
            "create table t (a int)",
            "alter table t add a int",
            "truncate table t",
            "grant select on t to u",
            "revoke select on t from u",
        ] {
            bad(kw);
        }
    }

    #[test]
    fn plsql_rejected() {
        bad("begin dbms_output.put_line('x'); end;");
        bad("declare x number; begin x := 1; end;");
        bad("execute immediate 'drop table t'");
        bad("call my_proc()");
    }

    #[test]
    fn multi_statement_rejected() {
        assert!(bad("select 1 from dual; drop table t").contains("多语句"));
        bad("select 1; select 2");
    }

    #[test]
    fn for_update_rejected() {
        assert!(bad("select * from t for update").contains("UPDATE"));
        assert!(bad("SELECT * FROM t FOR UPDATE").contains("UPDATE"));
    }

    #[test]
    fn select_into_rejected() {
        assert!(bad("select * into new_table from old_table").contains("INTO"));
    }

    #[test]
    fn bypass_attempts() {
        // 注释藏写操作：去掉注释后现形
        bad("select 1 from dual /*;*/ ; drop table t");
        // 大小写混合
        bad("SeLeCt * fRoM t FoR UpDaTe");
        // 前导注释 + 多语句
        bad("-- hello\nselect 1; delete from t");
        // 以写语句开头
        bad("update t set x=1 where id=2");
    }

    #[test]
    fn keyword_as_word_part_ok() {
        // 词边界：updated/selector 等不误报
        ok("select updated_at from t");
        ok("select name from user_settings");
    }
}
