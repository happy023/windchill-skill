//! `wc relation pull` 拉取流程测试：Fake DbConnection 驱动全流程（离线，不触网）。
//!
//! Fake 按脚本（SQL 子串 → 结果）应答，并内部强制 sqlguard 只读校验——
//! 保证生成 SQL 全部可过护栏；未脚本化的查询直接报错，兼当查询面断言。

use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::{Value, json};

use windchill_cli::db::{DBError, DbConnection, DbRow};
use windchill_cli::relation::{PullMeta, PullOptions, pull_with_connection};
use windchill_cli::sqlguard;

/// 脚本化 Fake 连接：首个子串命中的脚本项应答。
struct FakeDb {
    script: Vec<(&'static str, Vec<String>, Vec<DbRow>)>,
    calls: Mutex<Vec<String>>,
}

impl FakeDb {
    fn new() -> Self {
        FakeDb {
            script: Vec::new(),
            calls: Mutex::new(Vec::new()),
        }
    }

    fn when(mut self, needle: &'static str, columns: Vec<&str>, rows: Vec<Vec<Value>>) -> Self {
        self.script.push((
            needle,
            columns.iter().map(|s| s.to_string()).collect(),
            rows,
        ));
        self
    }

    fn executed(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl DbConnection for FakeDb {
    fn execute(&self, sql: &str) -> Result<(Vec<String>, Vec<DbRow>), DBError> {
        // 生成 SQL 必须全部可过只读护栏（护栏回归的最强断言点）
        if let Some(reason) = sqlguard::validate_readonly(sql) {
            return Err(DBError(format!(
                "fake: SQL 未过只读校验（{reason}）: {sql}"
            )));
        }
        self.calls.lock().unwrap().push(sql.to_string());
        let upper = sql.to_uppercase();
        for (needle, columns, rows) in &self.script {
            if upper.contains(&needle.to_uppercase()) {
                return Ok((columns.clone(), rows.clone()));
            }
        }
        Err(DBError(format!("fake: 未脚本化的查询: {sql}")))
    }

    fn close(&self) {}
}

/// Oracle 场景：2 表（WTPART/WTPARTMASTER），1 typed 引用对 + 1 untyped，1 条边，flex 1 条。
fn oracle_fake() -> FakeDb {
    FakeDb::new()
        .when(
            "all_tab_comments",
            vec!["TABLE_NAME", "NUM_ROWS", "COMMENTS"],
            vec![
                vec![json!("WTPART"), json!(100), json!("部件")],
                vec![json!("WTPARTMASTER"), json!(100), Value::Null],
            ],
        )
        .when(
            "all_tab_columns",
            vec![
                "TABLE_NAME",
                "COLUMN_NAME",
                "DATA_TYPE",
                "DATA_LENGTH",
                "CHAR_LENGTH",
                "DATA_PRECISION",
                "DATA_SCALE",
                "NULLABLE",
                "COLUMN_ID",
                "COMMENTS",
            ],
            vec![
                vec![
                    json!("WTPART"),
                    json!("IDA2A2"),
                    json!("NUMBER"),
                    json!(38),
                    json!(0),
                    json!(38),
                    json!(0),
                    json!("N"),
                    json!(1),
                    json!("主键"),
                ],
                vec![
                    json!("WTPART"),
                    json!("CLASSNAMEKEYA5"),
                    json!("VARCHAR2"),
                    json!(80),
                    json!(40),
                    Value::Null,
                    Value::Null,
                    json!("Y"),
                    json!(2),
                    json!("holder class"),
                ],
                vec![
                    json!("WTPART"),
                    json!("IDA3A5"),
                    json!("NUMBER"),
                    json!(38),
                    json!(0),
                    json!(38),
                    json!(0),
                    json!("Y"),
                    json!(3),
                    Value::Null,
                ],
                vec![
                    json!("WTPART"),
                    json!("NAME"),
                    json!("VARCHAR2"),
                    json!(120),
                    json!(60),
                    Value::Null,
                    Value::Null,
                    json!("Y"),
                    json!(4),
                    json!("名称"),
                ],
                vec![
                    json!("WTPART"),
                    json!("IDA3MASTERREFERENCE"),
                    json!("NUMBER"),
                    json!(38),
                    json!(0),
                    json!(38),
                    json!(0),
                    json!("Y"),
                    json!(5),
                    Value::Null,
                ],
                vec![
                    json!("WTPARTMASTER"),
                    json!("IDA2A2"),
                    json!("NUMBER"),
                    json!(38),
                    json!(0),
                    json!(38),
                    json!(0),
                    json!("N"),
                    json!(1),
                    Value::Null,
                ],
                vec![
                    json!("WTPARTMASTER"),
                    json!("WTPARTNUMBER"),
                    json!("VARCHAR2"),
                    json!(120),
                    json!(60),
                    Value::Null,
                    Value::Null,
                    json!("Y"),
                    json!(2),
                    json!("编号"),
                ],
            ],
        )
        // 边解析：DISTINCT classnamekey 聚合（wrap_limit 包裹后仍命中）
        .when(
            "DISTINCT CLASSNAMEKEYA5",
            vec!["CLASSNAMEKEYA5"],
            vec![vec![json!("wt.part.WTPartMaster")]],
        )
        // flex：探测（注意 needle 带 %，避免命中 SELECT * FROM LWCCOLUMNALLOCATION）
        .when(
            "%COLUMNALLOC%",
            vec!["TABLE_NAME"],
            vec![vec![json!("LWCCOLUMNALLOCATION")]],
        )
        .when(
            "FROM LWCCOLUMNALLOCATION",
            vec!["IDA2A2", "IDA3A4", "ATTNAME", "PHYSICALNAME"],
            vec![vec![
                json!(101),
                json!(361),
                json!("procSeq"),
                json!("IDA3A6"),
            ]],
        )
        .when(
            "FROM LWCTYPEDEFINITION",
            vec!["IDA2A2", "NAME"],
            vec![vec![json!(361), json!("wt.part.WTPart")]],
        )
}

/// MSSQL 场景：表名带 schema 前缀（dbo.WTPART），验证取末段归一。
fn mssql_fake() -> FakeDb {
    FakeDb::new()
        .when(
            "information_schema.tables",
            vec!["table_name", "row_count"],
            vec![vec![json!("dbo.WTPART"), json!(10)]],
        )
        .when(
            "information_schema.columns",
            vec![
                "table_name",
                "column_name",
                "data_type",
                "character_maximum_length",
                "numeric_precision",
                "numeric_scale",
                "is_nullable",
                "ordinal_position",
            ],
            vec![
                vec![
                    json!("dbo.WTPART"),
                    json!("IDA2A2"),
                    json!("numeric"),
                    Value::Null,
                    json!(38),
                    json!(0),
                    json!("NO"),
                    json!(1),
                ],
                vec![
                    json!("dbo.WTPART"),
                    json!("CLASSNAMEKEYA5"),
                    json!("nvarchar"),
                    json!(40),
                    Value::Null,
                    Value::Null,
                    json!("YES"),
                    json!(2),
                ],
                vec![
                    json!("dbo.WTPART"),
                    json!("IDA3A5"),
                    json!("numeric"),
                    Value::Null,
                    json!(38),
                    json!(0),
                    json!("YES"),
                    json!(3),
                ],
            ],
        )
        .when(
            "DISTINCT CLASSNAMEKEYA5",
            vec!["CLASSNAMEKEYA5"],
            vec![vec![json!("wt.part.WTPartMaster")]],
        )
        .when(
            "FROM LWCCOLUMNALLOCATION",
            vec!["IDA2A2", "IDA3A4", "ATTNAME", "PHYSICALNAME"],
            vec![vec![
                json!(101),
                json!(361),
                json!("procSeq"),
                json!("IDA3A6"),
            ]],
        )
        .when(
            "FROM LWCTYPEDEFINITION",
            vec!["IDA2A2", "NAME"],
            vec![vec![json!(361), json!("wt.part.WTPart")]],
        )
}

fn opts(dir: &tempfile::TempDir, skip_edges: bool, skip_flex: bool) -> PullOptions {
    PullOptions {
        tables: "*".into(),
        owner: None,
        outdir: dir.path().join("out"),
        skip_edges,
        skip_flex,
        timeout: 60,
        progress: false,
    }
}

fn meta() -> PullMeta {
    PullMeta {
        profile: "dev".into(),
        db_desc: "oracle db:1521/wc".into(),
    }
}

#[test]
fn full_pull_oracle_writes_dictionary() {
    let dir = tempfile::tempdir().unwrap();
    let fake = oracle_fake();
    let payload =
        pull_with_connection(&fake, "oracle", &meta(), &opts(&dir, false, false)).unwrap();

    assert_eq!(payload["tables"], 2);
    assert_eq!(payload["columns"], 7);
    assert_eq!(payload["ref_pairs"], 1); // typed 对
    assert_eq!(payload["untyped_refs"], 1); // IDA3MASTERREFERENCE
    assert_eq!(payload["edges_resolved"], 1);
    assert_eq!(payload["flex_mapped"], 1);
    assert_eq!(payload["edge_failures"], 0);
    assert_eq!(payload["skipped_tables"], 0);

    let outdir = PathBuf::from(payload["outdir"].as_str().unwrap());
    for f in ["README.md", "relations.md", "WTPART.md", "WTPARTMASTER.md"] {
        assert!(outdir.join(f).exists(), "缺少产物 {f}");
    }

    // WTPART.md：列清单 + 边目标 + untyped 降级 + flex
    let part = std::fs::read_to_string(outdir.join("WTPART.md")).unwrap();
    assert!(part.contains("# WTPART"));
    assert!(part.contains("部件"));
    assert!(part.contains("主键"));
    assert!(part.contains("CLASSNAMEKEYA5"));
    assert!(part.contains("[wt.part.WTPartMaster](WTPARTMASTER.md)"));
    assert!(part.contains("IDA3MASTERREFERENCE"));
    assert!(part.contains("Master 对象"));
    assert!(part.contains("procSeq"));
    assert!(part.contains("只覆盖**基表**语义"));

    // WTPARTMASTER.md：被引用（反向边）链接回 WTPART，含目标类列
    let master = std::fs::read_to_string(outdir.join("WTPARTMASTER.md")).unwrap();
    assert!(master.contains("[WTPART](WTPART.md)"));
    assert!(master.contains("CLASSNAMEKEYA5"));
    assert!(master.contains("| [WTPART](WTPART.md) | `CLASSNAMEKEYA5` ↔ `IDA3A5` | [wt.part.WTPartMaster](WTPARTMASTER.md) |"));

    // relations.md：边清单
    let edges = std::fs::read_to_string(outdir.join("relations.md")).unwrap();
    assert!(
        edges.contains(
            "| [WTPART](WTPART.md) | `CLASSNAMEKEYA5` ↔ `IDA3A5` | wt.part.WTPartMaster |"
        )
    );

    // README.md：来源标注 + 总览 + 局限性
    let readme = std::fs::read_to_string(outdir.join("README.md")).unwrap();
    assert!(readme.contains("站点现网扫出"));
    assert!(readme.contains("## 表总览（2）"));
    assert!(readme.contains("hard 属性↔列映射缺口"));
    assert!(readme.contains("flex 属性↔列来自 LWCCOLUMNALLOCATION"));

    // 查询面：确实走了 DISTINCT 聚合与 flex 两张表
    let calls = fake.executed();
    assert!(
        calls
            .iter()
            .any(|c| c.contains("DISTINCT CLASSNAMEKEYA5 FROM WTPART")),
        "calls: {calls:#?}"
    );
    assert!(
        calls.iter().any(|c| c.contains("FROM LWCCOLUMNALLOCATION")),
        "calls: {calls:#?}"
    );
    // flex_types_sql 生成的是小写表名 → 大小写不敏感断言
    assert!(
        calls
            .iter()
            .any(|c| c.to_uppercase().contains("FROM LWCTYPEDEFINITION")),
        "calls: {calls:#?}"
    );
}

#[test]
fn skip_edges_marks_unresolved() {
    let dir = tempfile::tempdir().unwrap();
    let fake = oracle_fake();
    let payload = pull_with_connection(&fake, "oracle", &meta(), &opts(&dir, true, false)).unwrap();
    assert_eq!(payload["edges_resolved"], 0);
    assert_eq!(payload["skip_edges"], true);

    let outdir = PathBuf::from(payload["outdir"].as_str().unwrap());
    let part = std::fs::read_to_string(outdir.join("WTPART.md")).unwrap();
    assert!(part.contains("未解析（--skip-edges）"));
    assert!(fake.executed().iter().all(|c| !c.contains("DISTINCT")));
}

#[test]
fn skip_flex_omits_flex_queries() {
    let dir = tempfile::tempdir().unwrap();
    let fake = oracle_fake();
    let payload = pull_with_connection(&fake, "oracle", &meta(), &opts(&dir, false, true)).unwrap();
    assert_eq!(payload["flex_mapped"], 0);
    assert!(
        fake.executed()
            .iter()
            .all(|c| !c.contains("LWCCOLUMNALLOCATION"))
    );
    let readme = std::fs::read_to_string(
        PathBuf::from(payload["outdir"].as_str().unwrap()).join("README.md"),
    )
    .unwrap();
    assert!(readme.contains("--skip-flex"));
}

#[test]
fn empty_table_set_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeDb::new().when(
        "all_tab_comments",
        vec!["TABLE_NAME", "NUM_ROWS", "COMMENTS"],
        vec![],
    );
    let err =
        pull_with_connection(&fake, "oracle", &meta(), &opts(&dir, false, false)).unwrap_err();
    assert!(err.contains("没有匹配的表"), "实际: {err}");
}

#[test]
fn mssql_pull_splits_schema_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let fake = mssql_fake();
    let payload =
        pull_with_connection(&fake, "sqlserver", &meta(), &opts(&dir, false, false)).unwrap();

    assert_eq!(payload["tables"], 1);
    assert_eq!(payload["ref_pairs"], 1);
    assert_eq!(payload["edges_resolved"], 1);
    let outdir = PathBuf::from(payload["outdir"].as_str().unwrap());
    let part = std::fs::read_to_string(outdir.join("WTPART.md")).unwrap();
    assert!(part.contains("# WTPART"));
    // MSSQL 无列注释 → 空
    assert!(part.contains("| 1 | IDA2A2 | numeric(38,0) | N |  |"));
    // fake 场景只有 WTPART 一张表：WTPARTMASTER 不在表集合 → 目标类退化为代码文本（不生成链接）
    assert!(part.contains("`wt.part.WTPartMaster`"));
    assert!(!part.contains("(WTPARTMASTER.md)"));
}

#[test]
fn unsupported_db_type_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let fake = oracle_fake();
    let err = pull_with_connection(&fake, "mysql", &meta(), &opts(&dir, false, false)).unwrap_err();
    assert!(err.contains("暂不支持的数据库类型"), "实际: {err}");
}
