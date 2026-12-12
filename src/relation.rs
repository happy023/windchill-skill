//! 对象关系词典拉取：从只读 DB 通道生成 markdown 词典（关系边 + 属性↔列）。
//!
//! 设计依据：本仓 `docs/windchill-object-relation-db.md`：
//! - §1.2 引用对 = `CLASSNAMEKEYXn` ↔ `IDA3Xn` 列名约定配对，零查询成本；
//! - §1.3 边解析用 DISTINCT classnamekey 聚合，**不做行采样**；
//! - §2 纯 DB 可行性：表/列/类型 ← 数据字典；引用对 ← 列名配对；
//!   flex 属性↔列 ← `LWCCOLUMNALLOCATION`；hard 属性↔列 ← .cdi（缺口，降级标注）；
//! - §4 边界：只读、绑定 profile、不经 MethodServer、不写库。
//!
//! 纯逻辑（配对/类型渲染/markdown 渲染）与连接解耦：[`pull_with_connection`]
//! 接受 `&dyn DbConnection`，单测用 Fake 实现；[`pull_payload`] 负责真实建连。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{Value, json};

use crate::config::Profile;
use crate::db::{self, DbConnection};
use crate::error::{WcError, WcResult};
use crate::fs as wc_fs;
use crate::sqlguard;

/// 边解析 DISTINCT 查询的结果行上限（目标类名集合通常很小）。
const EDGE_LIMIT: u64 = 1000;
/// flex 拉取（LWCCOLUMNALLOCATION / LWCTYPEDEFINITION）的行数上限。
const FLEX_LIMIT: u64 = 20000;

// ---------------------------------------------------------------------------
// 数据模型
// ---------------------------------------------------------------------------

/// 一列的字段信息（数据字典）。
#[derive(Debug, Clone)]
pub struct ColumnInfo {
    /// 列名（字典原样，配对时用大写）。
    pub name: String,
    /// 渲染后的类型，如 `VARCHAR2(60)` / `NUMBER(38)`。
    pub data_type: String,
    /// 是否可空（Y/N）。
    pub nullable: bool,
    /// 列注释（MSSQL 无则为 None）。
    pub comment: Option<String>,
    /// 列序号。
    pub position: i64,
}

/// 一个引用位：typed（classname+id 配对）或 untyped（降级标注）。
#[derive(Debug, Clone)]
pub struct RefPair {
    /// ID 列（IDA3Xn）。
    pub id_column: String,
    /// 类名列（CLASSNAMEKEYXn）；untyped 引用为 None。
    pub classname_column: Option<String>,
    /// 已知引用/降级说明（untyped 时）。
    pub note: Option<String>,
    /// DISTINCT classnamekey 解析出的目标类名（typed 时）。
    pub targets: Vec<String>,
    /// 目标解析状态说明（未解析/解析失败）。
    pub targets_note: Option<String>,
}

/// flex 属性 ↔ 物理列（来自 LWCCOLUMNALLOCATION）。
#[derive(Debug, Clone)]
pub struct FlexAttr {
    pub attr: String,
    pub physical: String,
}

/// 一张表的文档数据。
#[derive(Debug, Clone)]
pub struct TableDoc {
    pub name: String,
    pub rows: Option<i64>,
    pub comment: Option<String>,
    pub columns: Vec<ColumnInfo>,
    pub ref_pairs: Vec<RefPair>,
    pub flex: Vec<FlexAttr>,
}

/// 被引用（反向边）的一条记录。
pub struct IncomingEdge {
    pub source_table: String,
    /// 引用列对描述（`CLASSNAMEKEYXn` ↔ `IDA3Xn`）。
    pub desc: String,
    /// 目标类全名。
    pub target: String,
}

/// flex 整体结果：按目标表名分组 + 获取失败时的说明。
#[derive(Default)]
pub struct FlexMap {
    pub by_table: BTreeMap<String, Vec<FlexAttr>>,
    pub note: Option<String>,
}

/// 拉取选项（CLI 层构造）。
#[derive(Debug, Clone)]
pub struct PullOptions {
    /// 表名 LIKE 模式（`*` 自动转 `%`），默认 `*`。
    pub tables: String,
    /// schema 过滤：Oracle owner / MSSQL table_schema；None 时 Oracle 用 USER。
    pub owner: Option<String>,
    /// 输出目录（已 resolve 前的原始字符串）。
    pub outdir: PathBuf,
    /// 跳过边解析（最保守模式，不产生额外查询）。
    pub skip_edges: bool,
    /// 跳过 flex 属性↔列拉取。
    pub skip_flex: bool,
    /// 建连/查询超时秒数。
    pub timeout: u64,
    /// 向 stderr 输出进度 JSON 行。
    pub progress: bool,
}

/// 词典元信息（写进产物头部的生成来源标注）。
pub struct PullMeta {
    pub profile: String,
    pub db_desc: String,
}

// ---------------------------------------------------------------------------
// 纯逻辑：引用对提取（列名约定，§1.2 零查询成本）
// ---------------------------------------------------------------------------

/// 从列清单提取引用位。
///
/// 规则（全部基于大写列名）：
/// - `IDA2A2` 固定为主键，不是引用；
/// - `IDA3<后缀>` 且同表存在 `CLASSNAMEKEY<后缀>` → typed 引用对；
/// - 其余 `IDA3<后缀>` / 非主键的 `IDA2<后缀>` → untyped 引用，
///   尽量给出已知引用说明，否则降级标注「引用#后缀」（hard 映射缺口）。
pub fn extract_ref_pairs(table_name: &str, columns: &[ColumnInfo]) -> Vec<RefPair> {
    let upper_names: std::collections::BTreeSet<String> = columns
        .iter()
        .map(|c| c.name.to_ascii_uppercase())
        .collect();
    let mut pairs = Vec::new();
    let mut untyped = Vec::new();
    for col in columns {
        let name = col.name.to_ascii_uppercase();
        if name == "IDA2A2" {
            continue; // 主键
        }
        if let Some(suffix) = name.strip_prefix("IDA3") {
            if suffix.is_empty() {
                continue;
            }
            let classname = format!("CLASSNAMEKEY{suffix}");
            if upper_names.contains(&classname) {
                pairs.push(RefPair {
                    id_column: col.name.clone(),
                    classname_column: Some(classname),
                    note: None,
                    targets: Vec::new(),
                    targets_note: None,
                });
            } else {
                untyped.push((col.name.clone(), name));
            }
        } else if let Some(suffix) = name.strip_prefix("IDA2") {
            // IDA2 开头但非主键：如 IDA2TYPEDEFINITIONREFERENCE（untyped 引用）
            if suffix.is_empty() {
                continue;
            }
            let classname = format!("CLASSNAMEKEY{suffix}");
            if upper_names.contains(&classname) {
                pairs.push(RefPair {
                    id_column: col.name.clone(),
                    classname_column: Some(classname),
                    note: None,
                    targets: Vec::new(),
                    targets_note: None,
                });
            } else {
                untyped.push((col.name.clone(), name));
            }
        }
    }
    for (col_name, upper) in untyped {
        pairs.push(RefPair {
            note: known_ref_note(table_name, &upper),
            id_column: col_name,
            classname_column: None,
            targets: Vec::new(),
            targets_note: None,
        });
    }
    pairs
}

/// 已知 untyped 引用的说明；无匹配时返回降级标注。
fn known_ref_note(table_name: &str, upper: &str) -> Option<String> {
    let table = table_name.to_ascii_uppercase();
    if upper.ends_with("MASTERREFERENCE") {
        Some("Master 对象（*.Master.IDA2A2）".into())
    } else if upper.ends_with("CONTAINERREFERENCE") {
        Some("容器对象（PDMLinkProduct / WTLibrary / Project2 的 IDA2A2）".into())
    } else if upper.ends_with("TYPEDEFINITIONREFERENCE") {
        Some("类型定义（WTTypeDefinition.IDA2A2）".into())
    } else if upper == "IDA3VIEW" {
        Some("视图（wt.view.View.IDA2A2）".into())
    } else if table.contains("OBJECTLINK") && upper == "IDA3A5" {
        Some("RoleA 对象（一般为具体版本）".into())
    } else if table.contains("OBJECTLINK") && upper == "IDA3B5" {
        Some("RoleB 对象（一般为 Master）".into())
    } else {
        Some(format!(
            "引用#{suffix}（目标类型未知，需 .cdi/infoReport 确认）",
            suffix = &upper[4..]
        ))
    }
}

/// 类全名 → 猜测表名（约定：类名最后一段的大写，§4.1 驼峰转下划线；
/// 大多数 OOTB/建模类成立，README 中须声明该局限）。
pub fn class_to_table(classname: &str) -> String {
    let simple = classname.rsplit('.').next().unwrap_or(classname);
    simple.to_ascii_uppercase()
}

/// 目标类名的展示片段：能在表集合中命中约定表名时给 markdown 链接。
fn target_cell(target: &str, table_set: &std::collections::BTreeSet<String>) -> String {
    let t = class_to_table(target);
    if table_set.contains(&t) {
        format!("[{target}]({t}.md)")
    } else {
        format!("`{target}`")
    }
}

/// 标识符白名单（防止字典里的怪名字拼进 SQL）。
pub fn valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '$' | '#'))
        && name.len() <= 128
}

// ---------------------------------------------------------------------------
// SQL 构建（字符串拼装，连接层已有 feature 门控与 sqlguard 校验）
// ---------------------------------------------------------------------------

fn like_pattern(pattern: &str) -> String {
    pattern.replace('\'', "''").replace('*', "%")
}

/// owner 条件：显式 --owner 用字符串字面量，缺省用当前用户（Oracle USER）。
fn oracle_owner_cond(alias: &str, owner: Option<&str>) -> String {
    match owner {
        Some(o) => {
            let o = o.trim().replace('\'', "''");
            format!("{alias}.owner = '{o}'")
        }
        None => format!("{alias}.owner = USER"),
    }
}

/// 表清单 + 统计行数 + 表注释。
pub fn tables_sql(db_type: &str, pattern: &str, owner: Option<&str>) -> Result<String, String> {
    let pat = like_pattern(pattern);
    if db_type == "oracle" {
        return Ok(format!(
            "SELECT t.table_name, t.num_rows, cc.comments \
             FROM all_tables t \
             LEFT JOIN all_tab_comments cc ON cc.owner = t.owner AND cc.table_name = t.table_name \
             WHERE {} AND UPPER(t.table_name) LIKE UPPER('{}') \
             ORDER BY t.table_name",
            oracle_owner_cond("t", owner),
            pat
        ));
    }
    if db_type == "sqlserver" {
        let schema_cond = match owner {
            Some(o) => {
                let o = o.trim().replace('\'', "''");
                format!(" AND t.table_schema = '{o}'")
            }
            None => String::new(),
        };
        return Ok(format!(
            "SELECT t.table_schema + '.' + t.table_name AS table_name, \
                    SUM(p.rows) AS row_count \
             FROM information_schema.tables t \
             LEFT JOIN sys.partitions p \
               ON p.object_id = OBJECT_ID('[' + t.table_schema + '].[' + t.table_name + ']') \
              AND p.index_id IN (0, 1) \
             WHERE t.table_type = 'BASE TABLE' AND t.table_name LIKE '{pat}'{schema_cond} \
             GROUP BY t.table_schema + '.' + t.table_name \
             ORDER BY 1"
        ));
    }
    Err(format!("暂不支持的数据库类型: {db_type}"))
}

/// 全部列信息（一次字典查询，Rust 侧按表分组）。
pub fn columns_sql(db_type: &str, pattern: &str, owner: Option<&str>) -> Result<String, String> {
    let pat = like_pattern(pattern);
    if db_type == "oracle" {
        return Ok(format!(
            "SELECT c.table_name, c.column_name, c.data_type, c.data_length, c.char_length, \
                    c.data_precision, c.data_scale, c.nullable, c.column_id, cc.comments \
             FROM all_tab_columns c \
             LEFT JOIN all_col_comments cc \
               ON cc.owner = c.owner AND cc.table_name = c.table_name AND cc.column_name = c.column_name \
             WHERE {} AND UPPER(c.table_name) LIKE UPPER('{}') \
             ORDER BY c.table_name, c.column_id",
            oracle_owner_cond("c", owner),
            pat
        ));
    }
    if db_type == "sqlserver" {
        let schema_cond = match owner {
            Some(o) => {
                let o = o.trim().replace('\'', "''");
                format!(" AND c.table_schema = '{o}'")
            }
            None => String::new(),
        };
        return Ok(format!(
            "SELECT c.table_name, c.column_name, c.data_type, \
                    c.character_maximum_length, c.numeric_precision, c.numeric_scale, \
                    c.is_nullable, c.ordinal_position \
             FROM information_schema.columns c \
             WHERE c.table_name LIKE '{pat}'{schema_cond} \
             ORDER BY c.table_name, c.ordinal_position"
        ));
    }
    Err(format!("暂不支持的数据库类型: {db_type}"))
}

/// 一个引用对的边解析（DISTINCT 聚合，非采样）。
pub fn edges_sql(table: &str, classname_column: &str) -> String {
    format!("SELECT DISTINCT {classname_column} FROM {table} WHERE {classname_column} IS NOT NULL")
}

/// flex 属性↔列：先按字典探测 allocation 表名（版本间命名有差异）。
pub fn flex_probe_sql() -> String {
    "SELECT table_name FROM all_tables WHERE table_name LIKE '%COLUMNALLOC%' ORDER BY table_name"
        .into()
}

/// LWC 类型定义 id → 名字（用于 allocation 行的类型反查）。
pub fn flex_types_sql() -> String {
    "SELECT ida2a2, name FROM lwctypedefinition".into()
}

// ---------------------------------------------------------------------------
// 字典行解析
// ---------------------------------------------------------------------------

fn as_i64(v: Option<&Value>) -> Option<i64> {
    match v {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(s)) => s.parse().ok(),
        _ => None,
    }
}

fn as_str(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

/// Oracle 列类型渲染：VARCHAR2(60) / NUMBER(38,2) / CLOB ...
fn oracle_type(
    data_type: &str,
    data_length: Option<i64>,
    char_length: Option<i64>,
    precision: Option<i64>,
    scale: Option<i64>,
) -> String {
    let t = data_type.to_ascii_uppercase();
    match t.as_str() {
        "VARCHAR2" | "NVARCHAR2" | "CHAR" | "NCHAR" => {
            let len = char_length.filter(|l| *l > 0).or(data_length).unwrap_or(0);
            format!("{t}({len})")
        }
        "NUMBER" => match (precision, scale) {
            (Some(p), Some(s)) => format!("NUMBER({p},{s})"),
            (Some(p), None) => format!("NUMBER({p})"),
            _ => "NUMBER".into(),
        },
        "RAW" => format!("RAW({})", data_length.unwrap_or(0)),
        _ => t,
    }
}

/// SQL Server 列类型渲染。
fn mssql_type(
    data_type: &str,
    char_len: Option<i64>,
    precision: Option<i64>,
    scale: Option<i64>,
) -> String {
    let t = data_type.to_ascii_lowercase();
    match t.as_str() {
        "char" | "nchar" | "varchar" | "nvarchar" => match char_len {
            Some(-1) => format!("{t}(max)"),
            Some(n) => format!("{t}({n})"),
            None => t,
        },
        "decimal" | "numeric" => match (precision, scale) {
            (Some(p), Some(s)) => format!("{t}({p},{s})"),
            _ => t,
        },
        _ => t,
    }
}

/// 按 db_type 解析列信息行（列序见 columns_sql）。
fn column_from_row(db_type: &str, row: &[Value]) -> Option<ColumnInfo> {
    let g = |i: usize| row.get(i);
    if db_type == "oracle" {
        let name = as_str(g(1))?;
        Some(ColumnInfo {
            data_type: oracle_type(
                &as_str(g(2)).unwrap_or_default(),
                as_i64(g(3)),
                as_i64(g(4)),
                as_i64(g(5)),
                as_i64(g(6)),
            ),
            nullable: as_str(g(7)).map(|s| s != "N").unwrap_or(true),
            comment: as_str(g(9)).filter(|s| !s.is_empty()),
            position: as_i64(g(8)).unwrap_or(i64::MAX),
            name,
        })
    } else {
        let name = as_str(g(1))?;
        Some(ColumnInfo {
            data_type: mssql_type(
                &as_str(g(2)).unwrap_or_default(),
                as_i64(g(3)),
                as_i64(g(4)),
                as_i64(g(5)),
            ),
            nullable: as_str(g(6))
                .map(|s| s.eq_ignore_ascii_case("YES"))
                .unwrap_or(true),
            comment: None,
            position: as_i64(g(7)).unwrap_or(i64::MAX),
            name,
        })
    }
}

// ---------------------------------------------------------------------------
// markdown 渲染（纯函数）
// ---------------------------------------------------------------------------

fn md_escape(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ").replace('\r', "")
}

fn rows_cell(n: Option<i64>) -> String {
    match n {
        Some(v) => v.to_string(),
        None => "-".into(),
    }
}

/// 单表文档（列清单 + 引用位 + 被引用 + flex + 局限）。
pub fn render_table_doc(
    table: &TableDoc,
    incoming: &[IncomingEdge],
    table_set: &std::collections::BTreeSet<String>,
    meta: &PullMeta,
    generated_at: &str,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", table.name));
    if let Some(c) = &table.comment {
        out.push_str(&format!("> {c}\n>\n"));
    }
    out.push_str(&format!(
        "> 统计行数 {} · 列 {} · 引用位 {} · 生成于 {generated_at} UTC  \n",
        rows_cell(table.rows),
        table.columns.len(),
        table.ref_pairs.len()
    ));
    out.push_str(&format!(
        "> 来源：站点现网 DB 扫描（profile={}，{}）。只读拉取，勿当全库真值。\n\n",
        meta.profile, meta.db_desc
    ));

    // 列清单
    out.push_str("## 列\n\n");
    out.push_str("| # | 列名 | 类型 | 可空 | 注释 |\n|---|---|---|---|---|\n");
    for col in &table.columns {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            col.position,
            md_escape(&col.name),
            md_escape(&col.data_type),
            if col.nullable { "Y" } else { "N" },
            md_escape(col.comment.as_deref().unwrap_or(""))
        ));
    }
    out.push('\n');

    // 引用位
    out.push_str("## 引用位\n\n");
    if table.ref_pairs.is_empty() {
        out.push_str("无（本表没有 IDA3/CLASSNAMEKEY 形态的引用列）。\n\n");
    } else {
        out.push_str("| 引用列 | 形态 | 目标 |\n|---|---|---|\n");
        for pair in &table.ref_pairs {
            let (shape, target) = match (&pair.classname_column, pair.targets.is_empty()) {
                (Some(cn), false) => (
                    format!("`{}` ↔ `{}`（类名+ID 配对）", cn, pair.id_column),
                    pair.targets
                        .iter()
                        .map(|t| target_cell(t, table_set))
                        .collect::<Vec<_>>()
                        .join("、"),
                ),
                (Some(cn), true) => (
                    format!("`{}` ↔ `{}`（类名+ID 配对）", cn, pair.id_column),
                    pair.targets_note
                        .clone()
                        .unwrap_or_else(|| "未解析".into())
                        .to_string(),
                ),
                (None, _) => (
                    format!("`{}`（无 classname 列）", pair.id_column),
                    pair.note.clone().unwrap_or_else(|| "未知引用".into()),
                ),
            };
            out.push_str(&format!(
                "| {} | {} | {} |\n",
                md_escape(&pair.id_column),
                md_escape(&shape),
                target
            ));
        }
        out.push_str("\n> untyped 引用行为**降级标注**：hard 属性↔列映射缺口（.cdi 未导出），\n> 目标类型未知时以「引用#后缀」占位；已知引用按列名给出说明。\n\n");
    }

    // 被引用（反向边）
    out.push_str("## 被引用\n\n");
    if incoming.is_empty() {
        out.push_str("无（按约定表名匹配；类名→表名由类名末段大写约定推断）。\n\n");
    } else {
        out.push_str("| 来源表 | 引用列 | 目标类 |\n|---|---|---|\n");
        for e in incoming {
            out.push_str(&format!(
                "| [{}]({}.md) | {} | {} |\n",
                e.source_table,
                e.source_table,
                md_escape(&e.desc),
                target_cell(&e.target, table_set)
            ));
        }
        out.push('\n');
    }

    // flex 属性↔列
    out.push_str("## flex 属性 ↔ 物理列（LWCCOLUMNALLOCATION）\n\n");
    if table.flex.is_empty() {
        out.push_str("无（本表对应的类型没有 flex 列分配记录，或 flex 拉取被跳过/失败）。\n\n");
    } else {
        out.push_str("| 属性 | 物理列 |\n|---|---|\n");
        for f in &table.flex {
            out.push_str(&format!(
                "| {} | `{}` |\n",
                md_escape(&f.attr),
                md_escape(&f.physical)
            ));
        }
        out.push('\n');
    }

    out.push_str("## 局限\n\n\
- 只覆盖**基表**语义：硬子类全量表（如 WTPART 的 iteration/master 分表关系）按行存在，不展开继承链。\n\
- 引用位目标来自 `DISTINCT classnamekey` 聚合，只反映**当前库中出现过**的目标类。\n\
- hard 属性↔列映射为缺口（.cdi 未导出），untyped 引用位仅有降级标注。\n");
    out
}

/// 边清单（relations.md）：一行一条 (表, 列对, 目标类)，便于 grep。
pub fn render_edges(tables: &[TableDoc], meta: &PullMeta, generated_at: &str) -> String {
    let mut out = String::new();
    out.push_str("# 关系边清单\n\n");
    out.push_str(&format!(
        "> 生成于 {generated_at} UTC · profile={} · {}  \n> 一行一条边：`表 | 引用列 | 目标类`；目标类按约定表名可跳转对应表文档。\n\n",
        meta.profile, meta.db_desc
    ));
    out.push_str("| 表 | 引用列 | 目标类 |\n|---|---|---|\n");
    for t in tables {
        for pair in &t.ref_pairs {
            match &pair.classname_column {
                Some(cn) => {
                    if pair.targets.is_empty() {
                        out.push_str(&format!(
                            "| [{}]({}.md) | `{}` ↔ `{}` | {} |\n",
                            t.name,
                            t.name,
                            cn,
                            pair.id_column,
                            pair.targets_note.clone().unwrap_or_else(|| "未解析".into())
                        ));
                    } else {
                        for target in &pair.targets {
                            out.push_str(&format!(
                                "| [{}]({}.md) | `{}` ↔ `{}` | {} |\n",
                                t.name, t.name, cn, pair.id_column, target
                            ));
                        }
                    }
                }
                None => {
                    out.push_str(&format!(
                        "| [{}]({}.md) | `{}` | {} |\n",
                        t.name,
                        t.name,
                        pair.id_column,
                        pair.note.clone().unwrap_or_else(|| "未知引用".into())
                    ));
                }
            }
        }
    }
    out
}

/// 索引（README.md）：生成元信息、表总览、阅读说明、局限性。
pub fn render_index(
    tables: &[TableDoc],
    flex_note: Option<&str>,
    opts: &PullOptions,
    meta: &PullMeta,
    generated_at: &str,
) -> String {
    let mut out = String::new();
    out.push_str("# Windchill 对象关系词典（站点现网扫描）\n\n");
    out.push_str(&format!(
        "> 生成：{generated_at} UTC · profile={} · {} · 表模式 `{}`  \n> 来源标注：**站点现网扫出**（非 OOTB 手册级映射）；与 wctype（逻辑层）互补，本文档 = 物理层。\n\n",
        meta.profile, meta.db_desc, opts.tables
    ));
    out.push_str(&format!(
        "生成命令：`wc relation pull --tables \"{}\"{}`\n\n",
        opts.tables,
        if opts.skip_edges { " --skip-edges" } else { "" }
    ));

    out.push_str(&format!("## 表总览（{}）\n\n", tables.len()));
    out.push_str("| 表 | 统计行数 | 列 | 引用位 | 备注 |\n|---|---|---|---|---|\n");
    for t in tables {
        let mut note = String::new();
        if !t.flex.is_empty() {
            note.push_str(&format!("flex×{}", t.flex.len()));
        }
        out.push_str(&format!(
            "| [{}]({}.md) | {} | {} | {} | {} |\n",
            t.name,
            t.name,
            rows_cell(t.rows),
            t.columns.len(),
            t.ref_pairs.len(),
            note
        ));
    }
    out.push('\n');

    out.push_str("## 阅读说明\n\n\
- 每表一个 `<TABLE>.md`：列清单、引用位（含 DISTINCT classnamekey 聚合出的目标类）、被引用（反向边）、flex 属性↔物理列。\n\
- `relations.md`：全量边清单（表 | 引用列 | 目标类），便于 grep。\n\
- 引用位形态两种：`CLASSNAMEKEYXn ↔ IDA3Xn`（类名+ID 配对，可解析）；无 classname 列的 `IDA3X/IDA2X`（untyped，降级标注）。\n\n");

    out.push_str(
        "## 局限性\n\n\
- 只看基表，不含硬子类全量表语义。\n\
- hard 属性↔列映射缺口：.cdi 未导出，untyped 引用位降级标注为「引用#后缀」。\n\
- 类名→表名链接按「类名末段大写 = 表名」约定推断，个别类（如迭代/链接包装类）可能无对应表。\n\
- 边只反映当前库中出现过的目标类；空表/新类型可能采不到。\n",
    );
    if let Some(note) = flex_note {
        out.push_str(&format!("- flex 属性↔列：{note}\n"));
    }
    if opts.skip_edges {
        out.push_str("- 本次以 `--skip-edges` 运行：所有引用位未做目标解析。\n");
    }
    out
}

// ---------------------------------------------------------------------------
// 编排
// ---------------------------------------------------------------------------

fn progress(opts: &PullOptions, step: &str, done: usize, total: usize, item: &str) {
    if opts.progress {
        eprintln!(
            "{}",
            serde_json::to_string(&json!({
                "progress": step, "done": done, "total": total, "item": item,
            }))
            .unwrap_or_default()
        );
    }
}

/// 校验 → 包 limit → 执行，返回 (列名, 行)。
fn run_query(
    conn: &dyn DbConnection,
    sql: &str,
    limit: Option<u64>,
    db_type: &str,
) -> Result<(Vec<String>, Vec<Vec<Value>>), String> {
    if let Some(reason) = sqlguard::validate_readonly(sql) {
        return Err(format!("生成 SQL 未通过只读校验（{reason}）: {sql}"));
    }
    let sql = match limit {
        Some(n) => db::wrap_limit(sql, db_type, n)?,
        None => sql.to_string(),
    };
    conn.execute(&sql).map_err(|e| e.0)
}

/// 按约定把目标类名挂到被引用（反向边）索引。
fn incoming_index(tables: &[TableDoc]) -> BTreeMap<String, Vec<IncomingEdge>> {
    let mut idx: BTreeMap<String, Vec<IncomingEdge>> = BTreeMap::new();
    for t in tables {
        for pair in &t.ref_pairs {
            if pair.classname_column.is_none() || pair.targets.is_empty() {
                continue;
            }
            let desc = format!(
                "`{}` ↔ `{}`",
                pair.classname_column.clone().unwrap_or_default(),
                pair.id_column
            );
            for target in &pair.targets {
                idx.entry(class_to_table(target))
                    .or_default()
                    .push(IncomingEdge {
                        source_table: t.name.clone(),
                        desc: desc.clone(),
                        target: target.clone(),
                    });
            }
        }
    }
    idx
}

/// 写文件（父目录已建好）；返回相对文件名。
fn write_doc(outdir: &Path, name: &str, content: &str) -> Result<String, String> {
    let path = outdir.join(name);
    std::fs::write(&path, content).map_err(|e| format!("写 {} 失败: {e}", path.display()))?;
    Ok(name.to_string())
}

/// 用现有连接拉取并生成词典（测试可注入 Fake 连接）。
///
/// 返回 JSON 摘要负载；失败返回错误消息字符串。
#[allow(clippy::too_many_lines)]
pub fn pull_with_connection(
    conn: &dyn DbConnection,
    db_type: &str,
    meta: &PullMeta,
    opts: &PullOptions,
) -> Result<Value, String> {
    let started = Instant::now();
    if db_type != "oracle" && db_type != "sqlserver" {
        return Err(format!("暂不支持的数据库类型: {db_type}"));
    }
    let generated_at = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();

    // 1. 表清单
    let sql = tables_sql(db_type, &opts.tables, opts.owner.as_deref())?;
    let (_, rows) = run_query(conn, &sql, None, db_type)?;
    let mut tables: Vec<TableDoc> = Vec::with_capacity(rows.len());
    let mut skipped_tables = 0usize;
    for row in &rows {
        let Some(name) = as_str(row.first()) else {
            continue;
        };
        // MSSQL 的表名是 schema.table，取末段；Oracle 直接就是表名
        let simple: String = name.rsplit('.').next().unwrap_or(&name).to_string();
        if !valid_identifier(&simple) {
            skipped_tables += 1;
            continue;
        }
        let rows_stat = as_i64(row.get(1));
        let comment = if db_type == "oracle" {
            as_str(row.get(2)).filter(|s| !s.is_empty())
        } else {
            None
        };
        tables.push(TableDoc {
            name: simple,
            rows: rows_stat,
            comment,
            columns: Vec::new(),
            ref_pairs: Vec::new(),
            flex: Vec::new(),
        });
    }
    if tables.is_empty() {
        return Err(format!(
            "模式 `{}` 没有匹配的表（检查 --tables / --owner / profile 的 db 配置）",
            opts.tables
        ));
    }
    let by_table: BTreeMap<String, usize> = tables
        .iter()
        .enumerate()
        .map(|(i, t)| (t.name.clone(), i))
        .collect();

    // 2. 列信息（一次查询，按表分组）
    let sql = columns_sql(db_type, &opts.tables, opts.owner.as_deref())?;
    let (_, rows) = run_query(conn, &sql, None, db_type)?;
    let mut grouped: BTreeMap<String, Vec<ColumnInfo>> = BTreeMap::new();
    for row in &rows {
        let Some(raw_name) = as_str(row.first()) else {
            continue;
        };
        let simple: String = raw_name.rsplit('.').next().unwrap_or(&raw_name).to_string();
        if let Some(col) = column_from_row(db_type, row) {
            grouped.entry(simple).or_default().push(col);
        }
    }
    let mut column_count = 0usize;
    for t in &mut tables {
        if let Some(cols) = grouped.remove(&t.name) {
            column_count += cols.len();
            t.columns = cols;
        }
        t.ref_pairs = extract_ref_pairs(&t.name, &t.columns);
    }

    // 3. 边解析（DISTINCT classnamekey 聚合，非采样）
    let mut edges_resolved = 0usize;
    let mut edge_failures = 0usize;
    let mut pair_total = 0usize;
    let table_total = tables.len();
    for (done, t) in tables.iter_mut().enumerate() {
        for pair in &mut t.ref_pairs {
            if pair.classname_column.is_some() {
                pair_total += 1;
            }
        }
        if opts.skip_edges {
            for pair in &mut t.ref_pairs {
                if pair.classname_column.is_some() && pair.targets.is_empty() {
                    pair.targets_note = Some("未解析（--skip-edges）".into());
                }
            }
            continue;
        }
        let pairs: Vec<(String, String)> = t
            .ref_pairs
            .iter()
            .filter_map(|p| {
                p.classname_column
                    .clone()
                    .map(|cn| (cn, p.id_column.clone()))
            })
            .collect();
        for (cn, id_col) in &pairs {
            progress(
                opts,
                "edges",
                done + 1,
                table_total,
                &format!("{}.{}", t.name, cn),
            );
            let sql = edges_sql(&t.name, cn);
            match run_query(conn, &sql, Some(EDGE_LIMIT), db_type) {
                Ok((_, rows)) => {
                    let targets: Vec<String> = rows
                        .iter()
                        .filter_map(|r| as_str(r.first()))
                        .filter(|s| !s.is_empty())
                        .collect();
                    edges_resolved += targets.len();
                    if let Some(p) = t.ref_pairs.iter_mut().find(|p| {
                        p.classname_column.as_deref() == Some(cn) && p.id_column == *id_col
                    }) {
                        p.targets = targets;
                    }
                }
                Err(e) => {
                    edge_failures += 1;
                    if let Some(p) = t.ref_pairs.iter_mut().find(|p| {
                        p.classname_column.as_deref() == Some(cn) && p.id_column == *id_col
                    }) {
                        p.targets_note = Some(format!("解析失败: {e}"));
                    }
                }
            }
        }
    }

    // 4. flex 属性↔列（LWCCOLUMNALLOCATION，防御式解析）
    let flex_map: FlexMap = if opts.skip_flex {
        FlexMap {
            note: Some("已按 --skip-flex 跳过".into()),
            by_table: BTreeMap::new(),
        }
    } else {
        pull_flex(conn, db_type, &by_table)
    };
    let flex_mapped: usize = flex_map.by_table.values().map(|v| v.len()).sum();
    for t in &mut tables {
        if let Some(list) = flex_map.by_table.get(&t.name) {
            t.flex = list.clone();
        }
    }

    // 5. 落盘
    let outdir = wc_fs::resolve_lexical(&opts.outdir);
    std::fs::create_dir_all(&outdir)
        .map_err(|e| format!("创建输出目录失败 {}: {e}", outdir.display()))?;
    let table_set: std::collections::BTreeSet<String> =
        tables.iter().map(|t| t.name.clone()).collect();
    let incoming = incoming_index(&tables);
    let mut files = vec![
        write_doc(
            &outdir,
            "README.md",
            &render_index(&tables, flex_map.note.as_deref(), opts, meta, &generated_at),
        )?,
        write_doc(
            &outdir,
            "relations.md",
            &render_edges(&tables, meta, &generated_at),
        )?,
    ];
    for t in &tables {
        files.push(write_doc(
            &outdir,
            &format!("{}.md", t.name),
            &render_table_doc(
                t,
                incoming.get(&t.name).map(Vec::as_slice).unwrap_or(&[]),
                &table_set,
                meta,
                &generated_at,
            ),
        )?);
    }

    Ok(json!({
        "ok": true,
        "profile": meta.profile,
        "db": meta.db_desc,
        "tables": tables.len(),
        "columns": column_count,
        "ref_pairs": pair_total,
        "untyped_refs": tables.iter().map(|t| t.ref_pairs.iter().filter(|p| p.classname_column.is_none()).count()).sum::<usize>(),
        "edges_resolved": edges_resolved,
        "edge_failures": edge_failures,
        "flex_mapped": flex_mapped,
        "skipped_tables": skipped_tables,
        "outdir": outdir.to_string_lossy(),
        "files": files,
        "duration_ms": started.elapsed().as_millis() as u64,
        "skip_edges": opts.skip_edges,
        "skip_flex": opts.skip_flex,
    }))
}

/// flex 拉取：探测 allocation 表 → 全量行 → 类型反查 → 按约定表名分组。
/// 任何一步失败都降级为 note，不影响主产物。
fn pull_flex(
    conn: &dyn DbConnection,
    db_type: &str,
    by_table: &BTreeMap<String, usize>,
) -> FlexMap {
    let mut out = FlexMap::default();
    let failed = |note: &str| FlexMap {
        by_table: BTreeMap::new(),
        note: Some(note.to_string()),
    };
    // 4.1 探测 allocation 表（仅 Oracle 字典；MSSQL 直接按约定名试）
    let alloc_table = if db_type == "oracle" {
        match run_query(conn, &flex_probe_sql(), Some(10), db_type) {
            Ok((_, rows)) => match rows.first().and_then(|r| as_str(r.first())) {
                Some(name) if valid_identifier(&name) => name,
                _ => {
                    return failed(
                        "未在数据字典中找到 LWCCOLUMNALLOCATION 类表（版本过旧或无 flex 数据）",
                    );
                }
            },
            Err(e) => return failed(&format!("探测 LWCCOLUMNALLOCATION 失败: {e}")),
        }
    } else {
        "LWCCOLUMNALLOCATION".into()
    };
    // 4.2 allocation 全量行
    let (headers, rows) = match run_query(
        conn,
        &format!("SELECT * FROM {alloc_table}"),
        Some(FLEX_LIMIT),
        db_type,
    ) {
        Ok(v) => v,
        Err(e) => return failed(&format!("读取 {alloc_table} 失败: {e}")),
    };
    if headers.is_empty() || rows.is_empty() {
        return failed("LWCCOLUMNALLOCATION 无数据");
    }
    let lower: Vec<String> = headers.iter().map(|h| h.to_ascii_lowercase()).collect();
    let find_col = |candidates: &[&str]| -> Option<usize> {
        candidates
            .iter()
            .filter_map(|c| lower.iter().position(|h| h == c))
            .next()
    };
    let Some(physical_idx) = find_col(&["physical_name", "physicalname", "physicalcolumnname"])
    else {
        return failed(&format!(
            "{alloc_table} 中找不到物理列名列（PHYSICAL_NAME）"
        ));
    };
    let attr_idx = find_col(&["attname", "attributename", "attribute_name", "name"]);
    // 类型引用：优先类名列，否则 IDA3 列的数值 → LWCTYPEDEFINITION 反查
    let classname_idx = find_col(&["classnamekeya4", "typename", "typedefname"]);
    let typeid_idx = lower.iter().position(|h| h.starts_with("ida3"));
    let type_names: BTreeMap<i64, String> = if classname_idx.is_none() && typeid_idx.is_some() {
        match run_query(conn, &flex_types_sql(), Some(FLEX_LIMIT), db_type) {
            Ok((_, rows)) => rows
                .iter()
                .filter_map(|r| {
                    let id = as_i64(r.first())?;
                    let name = as_str(r.get(1))?;
                    Some((id, name))
                })
                .collect(),
            Err(_) => BTreeMap::new(),
        }
    } else {
        BTreeMap::new()
    };
    // 4.3 逐行归类
    let mut unknown_type = 0usize;
    for row in &rows {
        let Some(physical) = as_str(row.get(physical_idx)) else {
            continue;
        };
        let attr = attr_idx
            .and_then(|i| as_str(row.get(i)))
            .unwrap_or_else(|| "?".into());
        let type_name = classname_idx.and_then(|i| as_str(row.get(i))).or_else(|| {
            typeid_idx
                .and_then(|i| as_i64(row.get(i)))
                .and_then(|id| type_names.get(&id).cloned())
        });
        let Some(tn) = type_name else {
            unknown_type += 1;
            continue;
        };
        let table = class_to_table(&tn);
        if by_table.contains_key(&table) {
            out.by_table
                .entry(table)
                .or_default()
                .push(FlexAttr { attr, physical });
        } else {
            unknown_type += 1;
        }
    }
    out.note = Some(format!(
        "flex 属性↔列来自 {alloc_table}；{} 条映射{}。",
        out.by_table.values().map(Vec::len).sum::<usize>(),
        if unknown_type > 0 {
            format!("另有 {unknown_type} 条类型无法对应到本次拉取的表")
        } else {
            String::new()
        }
    ));
    out
}

/// 真实建连并拉取（CLI 入口）。
pub fn pull_payload(profile: &Profile, opts: &PullOptions) -> WcResult<Value> {
    let db_type = profile
        .db
        .get("type")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            WcError::msg(format!(
                "profile [{}] 缺少数据库连接信息（db 段），请重新执行 wc init 或手动编辑 profile 补齐",
                profile.name
            ))
            .with_code(2)
        })?;
    let (target, _user, _password, _lib) =
        db::resolve_profile_db(profile).map_err(|e| WcError::msg(e.0).with_code(2))?;
    let db_desc = match (&target.service, &target.database) {
        (Some(svc), _) => format!("oracle {}:{}/{}", target.host, target.port, svc),
        (None, Some(d)) => format!("sqlserver {}:{}/{}", target.host, target.port, d),
        _ => format!("{} {}:{}", target.db_type, target.host, target.port),
    };
    let conn = db::connect_from_profile(profile, opts.timeout).map_err(|e| WcError::msg(e.0))?;
    let meta = PullMeta {
        profile: profile.name.clone(),
        db_desc,
    };
    let result = pull_with_connection(conn.as_ref(), db_type, &meta, opts).map_err(WcError::msg);
    conn.close();
    result
}

// ---------------------------------------------------------------------------
// 测试：纯逻辑（配对 / SQL 构建 / 渲染）
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn col(name: &str, position: i64) -> ColumnInfo {
        ColumnInfo {
            name: name.into(),
            data_type: "NUMBER".into(),
            nullable: true,
            comment: None,
            position,
        }
    }

    #[test]
    fn pairs_typed_and_untyped() {
        let cols = vec![
            col("IDA2A2", 1),
            col("CLASSNAMEKEYA5", 2),
            col("IDA3A5", 3),
            col("IDA3MASTERREFERENCE", 4),
            col("NAME", 5),
        ];
        let pairs = extract_ref_pairs("WTPART", &cols);
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0].id_column, "IDA3A5");
        assert_eq!(pairs[0].classname_column.as_deref(), Some("CLASSNAMEKEYA5"));
        assert_eq!(pairs[1].id_column, "IDA3MASTERREFERENCE");
        assert!(pairs[1].classname_column.is_none());
        assert!(
            pairs[1]
                .note
                .as_deref()
                .unwrap_or_default()
                .contains("Master")
        );
    }

    #[test]
    fn pairs_ida2_non_pk_reference() {
        let cols = vec![col("IDA2A2", 1), col("IDA2TYPEDEFINITIONREFERENCE", 2)];
        let pairs = extract_ref_pairs("X", &cols);
        assert_eq!(pairs.len(), 1);
        assert!(pairs[0].classname_column.is_none());
        assert!(
            pairs[0]
                .note
                .as_deref()
                .unwrap_or_default()
                .contains("类型定义")
        );
    }

    #[test]
    fn pairs_case_insensitive_and_container() {
        let cols = vec![
            col("IDA2A2", 1),
            col("classnamekeya4", 2),
            col("ida3a4", 3),
            col("IDA3CONTAINERREFERENCE", 4),
        ];
        let pairs = extract_ref_pairs("WTPART", &cols);
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0].classname_column.as_deref(), Some("CLASSNAMEKEYA4"));
        assert!(
            pairs[1]
                .note
                .as_deref()
                .unwrap_or_default()
                .contains("容器")
        );
    }

    #[test]
    fn pairs_objectlink_roles() {
        let cols = vec![col("IDA2A2", 1), col("IDA3A5", 2), col("IDA3B5", 3)];
        let pairs = extract_ref_pairs("WTDOCUMENT_OBJECTLINK", &cols);
        assert_eq!(pairs.len(), 2);
        assert!(
            pairs[0]
                .note
                .as_deref()
                .unwrap_or_default()
                .contains("RoleA")
        );
        assert!(
            pairs[1]
                .note
                .as_deref()
                .unwrap_or_default()
                .contains("RoleB")
        );
    }

    #[test]
    fn pairs_degraded_annotation() {
        let cols = vec![col("IDA2A2", 1), col("IDA3A7", 2)];
        let pairs = extract_ref_pairs("SOMEPART", &cols);
        assert_eq!(pairs.len(), 1);
        assert!(
            pairs[0]
                .note
                .as_deref()
                .unwrap_or_default()
                .contains("引用#A7")
        );
    }

    #[test]
    fn class_to_table_convention() {
        assert_eq!(class_to_table("wt.part.WTPart"), "WTPART");
        assert_eq!(
            class_to_table("ext.app.model.BOPStructPicture"),
            "BOPSTRUCTPICTURE"
        );
        assert_eq!(class_to_table("NoPackage"), "NOPACKAGE");
    }

    #[test]
    fn identifiers_validated() {
        assert!(valid_identifier("WTPART"));
        assert!(valid_identifier("IDA3A5"));
        assert!(valid_identifier("LWCCOLUMNALLOCATION"));
        assert!(!valid_identifier(""));
        assert!(!valid_identifier("1ABC"));
        assert!(!valid_identifier("A B"));
        assert!(!valid_identifier("A;DROP"));
    }

    #[test]
    fn sql_builders_oracle() {
        let t = tables_sql("oracle", "WTDoc*", None).unwrap();
        assert!(t.contains("all_tables"));
        assert!(t.contains("owner = USER"));
        assert!(t.contains("UPPER('WTDoc%')"));
        let t2 = tables_sql("oracle", "*", Some("Wind")).unwrap();
        assert!(t2.contains("owner = 'Wind'"));
        let c = columns_sql("oracle", "*", Some("Wind")).unwrap();
        assert!(c.contains("all_tab_columns"));
        assert!(c.contains("all_col_comments"));
        let e = edges_sql("WTPART", "CLASSNAMEKEYA5");
        assert_eq!(
            e,
            "SELECT DISTINCT CLASSNAMEKEYA5 FROM WTPART WHERE CLASSNAMEKEYA5 IS NOT NULL"
        );
        // 生成 SQL 必须过只读护栏
        assert!(sqlguard::validate_readonly(&t).is_none());
        assert!(sqlguard::validate_readonly(&c).is_none());
        assert!(sqlguard::validate_readonly(&e).is_none());
        assert!(sqlguard::validate_readonly(&flex_probe_sql()).is_none());
        assert!(sqlguard::validate_readonly(&flex_types_sql()).is_none());
    }

    #[test]
    fn sql_builders_mssql() {
        let t = tables_sql("sqlserver", "WT*", None).unwrap();
        assert!(t.contains("information_schema.tables"));
        assert!(t.contains("sys.partitions"));
        let c = columns_sql("sqlserver", "WT*", Some("dbo")).unwrap();
        assert!(c.contains("information_schema.columns"));
        assert!(c.contains("table_schema = 'dbo'"));
        for sql in [&t, &c] {
            assert!(
                sqlguard::validate_readonly(sql).is_none(),
                "sqlguard 拒绝: {sql}"
            );
        }
    }

    #[test]
    fn unsupported_db_type() {
        assert!(tables_sql("mysql", "*", None).is_err());
        assert!(columns_sql("mysql", "*", None).is_err());
    }

    #[test]
    fn type_rendering() {
        assert_eq!(
            oracle_type("VARCHAR2", Some(120), Some(60), None, None),
            "VARCHAR2(60)"
        );
        assert_eq!(
            oracle_type("NUMBER", None, None, Some(38), None),
            "NUMBER(38)"
        );
        assert_eq!(
            oracle_type("NUMBER", None, None, Some(38), Some(2)),
            "NUMBER(38,2)"
        );
        assert_eq!(oracle_type("CLOB", None, None, None, None), "CLOB");
        assert_eq!(mssql_type("nvarchar", Some(60), None, None), "nvarchar(60)");
        assert_eq!(
            mssql_type("nvarchar", Some(-1), None, None),
            "nvarchar(max)"
        );
        assert_eq!(
            mssql_type("decimal", None, Some(28), Some(6)),
            "decimal(28,6)"
        );
    }

    #[test]
    fn markdown_rendering_contains_essentials() {
        let cols = vec![
            ColumnInfo {
                name: "IDA2A2".into(),
                data_type: "NUMBER(38)".into(),
                nullable: false,
                comment: Some("主|键".into()),
                position: 1,
            },
            ColumnInfo {
                name: "IDA3A5".into(),
                data_type: "NUMBER(38)".into(),
                nullable: true,
                comment: None,
                position: 2,
            },
            ColumnInfo {
                name: "CLASSNAMEKEYA5".into(),
                data_type: "VARCHAR2(40)".into(),
                nullable: true,
                comment: None,
                position: 3,
            },
        ];
        let mut table = TableDoc {
            name: "WTPART".into(),
            rows: Some(42),
            comment: None,
            columns: cols,
            ref_pairs: Vec::new(),
            flex: vec![FlexAttr {
                attr: "myAttr".into(),
                physical: "IDA3A6".into(),
            }],
        };
        table.ref_pairs = extract_ref_pairs("WTPART", &table.columns);
        table.ref_pairs[0].targets = vec!["wt.part.WTPartMaster".into()];
        let mut set = std::collections::BTreeSet::new();
        set.insert("WTPART".to_string());
        set.insert("WTPARTMASTER".to_string());
        let meta = PullMeta {
            profile: "dev".into(),
            db_desc: "oracle h:1521/wc".into(),
        };
        let incoming = vec![IncomingEdge {
            source_table: "WTPARTUSAGELINK".into(),
            desc: "`CLASSNAMEKEYA5` ↔ `IDA3A5`".into(),
            target: "wt.part.WTPartMaster".into(),
        }];
        let doc = render_table_doc(&table, &incoming, &set, &meta, "2026-11-01 00:00:00");
        assert!(doc.contains("# WTPART"));
        assert!(doc.contains("主\\|键")); // 注释管道符转义
        assert!(doc.contains("CLASSNAMEKEYA5"));
        assert!(doc.contains("[wt.part.WTPartMaster](WTPARTMASTER.md)"));
        assert!(doc.contains("[WTPARTUSAGELINK](WTPARTUSAGELINK.md)"));
        assert!(doc.contains("myAttr"));
        assert!(doc.contains("站点现网"));

        let idx = render_index(
            &[table.clone()],
            Some("flex 来自 LWCCOLUMNALLOCATION"),
            &PullOptions {
                tables: "*".into(),
                owner: None,
                outdir: PathBuf::from("."),
                skip_edges: false,
                skip_flex: false,
                timeout: 60,
                progress: false,
            },
            &meta,
            "2026-11-01 00:00:00",
        );
        assert!(idx.contains("站点现网扫出"));
        assert!(idx.contains("## 表总览（1）"));
        assert!(idx.contains("hard 属性↔列映射缺口"));
        assert!(idx.contains("flex 来自 LWCCOLUMNALLOCATION"));

        let edges = render_edges(std::slice::from_ref(&table), &meta, "2026-11-01 00:00:00");
        assert!(edges.contains(
            "| [WTPART](WTPART.md) | `CLASSNAMEKEYA5` ↔ `IDA3A5` | wt.part.WTPartMaster |"
        ));
    }

    #[test]
    fn incoming_index_groups_by_convention() {
        let t = TableDoc {
            name: "WTPART".into(),
            rows: None,
            comment: None,
            columns: Vec::new(),
            ref_pairs: vec![RefPair {
                id_column: "IDA3A5".into(),
                classname_column: Some("CLASSNAMEKEYA5".into()),
                note: None,
                targets: vec!["wt.part.WTPartMaster".into(), "wt.foo.Bar".into()],
                targets_note: None,
            }],
            flex: Vec::new(),
        };
        let idx = incoming_index(&[t]);
        assert!(idx.contains_key("WTPARTMASTER"));
        assert_eq!(idx["WTPARTMASTER"][0].source_table, "WTPART");
        assert!(idx.contains_key("BAR"));
    }
}
