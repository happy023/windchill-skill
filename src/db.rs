//! 数据库直连通道（只读）：JDBC URL 解析、驱动连接、LIMIT 包装。
//!
//! 驱动按需编译（cargo feature，对应 Python 的可选依赖 extras）：
//!   --features oracle   # oracle crate（thick 模式，需 Instant Client）
//!   --features mssql    # tiberius（纯 Rust）
//!
//! 连接抽象为 [`DbConnection`] trait，单元测试用 Fake 实现，不依赖真实数据库。

use serde_json::Value;

use crate::config::Profile;
use crate::error::WcError;

/// 数据库通道错误（连接失败 / 查询失败 / 配置缺失），CLI 层统一转 JSON 错误。
#[derive(Debug)]
pub struct DBError(pub String);

impl std::fmt::Display for DBError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for DBError {}

impl From<DBError> for WcError {
    fn from(e: DBError) -> WcError {
        WcError::msg(e.0)
    }
}

/// 从 JDBC URL 解析出的连接目标。
#[derive(Debug, Clone, PartialEq)]
pub struct DBTarget {
    pub db_type: String, // oracle / sqlserver
    pub host: String,
    pub port: u16,
    pub service: Option<String>,  // Oracle service 名或 SID
    pub is_sid: bool,             // Oracle SID 形式（@host:port:sid）
    pub database: Option<String>, // SQL Server databaseName
}

/// 解析 JDBC URL → DBTarget。支持：
///
/// - Oracle service: `jdbc:oracle:thin:@//host:port/service`
/// - Oracle SID:     `jdbc:oracle:thin:@host:port:sid`
/// - SQL Server:     `jdbc:sqlserver://host:port;databaseName=xxx`
///
/// 端口缺省 Oracle 1521 / SQL Server 1433。解析失败报错。
pub fn parse_jdbc_url(url: &str) -> Result<DBTarget, String> {
    let url = url.trim();
    // Oracle service 形式
    if let Some(rest) = strip_ignore_case(url, "jdbc:oracle:thin:@//") {
        // host(:port)?/service
        let (hostport, service) = match rest.split_once('/') {
            Some((hp, svc)) => (hp, svc.split(['?', ';', ' ']).next().unwrap_or(svc)),
            None => return Err(unrecognized(url)),
        };
        let (host, port) = split_host_port(hostport, 1521);
        if host.is_empty() || service.is_empty() {
            return Err(unrecognized(url));
        }
        return Ok(DBTarget {
            db_type: "oracle".into(),
            host,
            port,
            service: Some(service.to_string()),
            is_sid: false,
            database: None,
        });
    }
    // Oracle SID 形式
    if let Some(rest) = strip_ignore_case(url, "jdbc:oracle:thin:@")
        && !rest.starts_with("//")
    {
        // host(:port)?:sid
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() == 2 || parts.len() == 3 {
            let host = parts[0].to_string();
            if host.is_empty() || host.contains(['?', ';', ' ']) {
                return Err(unrecognized(url));
            }
            let (port, sid) = if parts.len() == 3 {
                (parts[1].parse().unwrap_or(1521), parts[2])
            } else {
                (1521, parts[1])
            };
            let valid_sid = !sid.is_empty()
                && sid
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '$' | '#' | '_'));
            if !valid_sid {
                return Err(unrecognized(url));
            }
            return Ok(DBTarget {
                db_type: "oracle".into(),
                host,
                port,
                service: Some(sid.to_string()),
                is_sid: true,
                database: None,
            });
        }
        return Err(unrecognized(url));
    }
    // SQL Server
    if let Some(rest) = strip_ignore_case(url, "jdbc:sqlserver://") {
        let (hostport, params) = match rest.find([';', '?']) {
            Some(idx) => (&rest[..idx], Some(&rest[idx..])),
            None => (rest, None),
        };
        if hostport.is_empty() || hostport.contains(' ') {
            return Err(unrecognized(url));
        }
        let (host, port) = split_host_port(hostport, 1433);
        let mut database = None;
        if let Some(params) = params {
            for param in params.split([';', '?']) {
                if let Some((key, value)) = param.split_once('=')
                    && key.trim().eq_ignore_ascii_case("databasename")
                {
                    let v = value.trim();
                    if !v.is_empty() {
                        database = Some(v.to_string());
                    }
                }
            }
        }
        return Ok(DBTarget {
            db_type: "sqlserver".into(),
            host,
            port,
            service: None,
            is_sid: false,
            database,
        });
    }
    Err(unrecognized(url))
}

fn unrecognized(url: &str) -> String {
    format!("无法识别的 JDBC URL（仅支持 oracle:thin / sqlserver）: {url}")
}

fn strip_ignore_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn split_host_port(hostport: &str, default_port: u16) -> (String, u16) {
    match hostport.rsplit_once(':') {
        Some((h, p)) => match p.parse::<u16>() {
            Ok(port) => (h.to_string(), port),
            Err(_) => (hostport.to_string(), default_port),
        },
        None => (hostport.to_string(), default_port),
    }
}

/// 给查询包一层行数上限。
///
/// - Oracle 用子查询 + ROWNUM：兼容 11g/12c+ 全版本；
/// - SQL Server 用 SELECT TOP N * FROM (...)。
pub fn wrap_limit(sql: &str, db_type: &str, limit: u64) -> Result<String, String> {
    let inner = sql.trim().trim_end_matches(';').trim();
    if db_type == "oracle" {
        return Ok(format!(
            "SELECT * FROM (\n{inner}\n) WHERE ROWNUM <= {limit}"
        ));
    }
    if db_type == "sqlserver" {
        return Ok(format!(
            "SELECT TOP {limit} * FROM (\n{inner}\n) AS _wc_limit"
        ));
    }
    Err(format!("暂不支持的数据库类型: {db_type}"))
}

/// 生成查数据字典表名的 SQL。pattern 中的 * 自动转 LIKE 的 %。
pub fn tables_sql(db_type: &str, pattern: &str) -> Result<String, String> {
    let pat = pattern.replace('\'', "''").replace('*', "%");
    if db_type == "oracle" {
        return Ok(format!(
            "SELECT owner, table_name FROM all_tables \
             WHERE UPPER(table_name) LIKE UPPER('{pat}') \
             ORDER BY owner, table_name"
        ));
    }
    if db_type == "sqlserver" {
        return Ok(format!(
            "SELECT table_schema, table_name FROM information_schema.tables \
             WHERE table_name LIKE '{pat}' \
             ORDER BY table_schema, table_name"
        ));
    }
    Err(format!("暂不支持的数据库类型: {db_type}"))
}

/// 查询结果行（JSON 安全值）。
pub type DbRow = Vec<Value>;

/// 只读查询连接：execute 返回 (列名, 行)。
pub trait DbConnection: Send {
    fn execute(&self, sql: &str) -> Result<(Vec<String>, Vec<DbRow>), DBError>;
    fn close(&self);
}

/// Windchill 加密占位符判断：encrypted.<propertyName> 不能直接拿去连库。
pub fn is_windchill_encrypted_password(value: Option<&str>) -> bool {
    match value {
        Some(v) => v.trim().to_lowercase().starts_with("encrypted."),
        None => false,
    }
}

/// 解析 DB 密码：仅读 profile.db.password（用户提供的明文），跳过 Windchill 加密占位符。
pub fn resolve_db_password(_profile_name: &str, profile_password: Option<&str>) -> Option<String> {
    profile_password
        .filter(|value| !value.is_empty() && !is_windchill_encrypted_password(Some(value)))
        .map(str::to_string)
}

/// JSON 安全化单元格：datetime/Decimal 等由驱动层转 str，二进制转 hex。
pub fn json_safe(value: Value) -> Value {
    match value {
        Value::Object(_) => {
            // 对象（如驱动原始类型包装）转字符串
            Value::String(value.to_string())
        }
        other => other,
    }
}

/// 从 profile 的 db 段解析连接参数（不含实际建连）。
///
/// 返回 (target, user, password, lib_dir)。
pub fn resolve_profile_db(
    profile: &Profile,
) -> Result<(DBTarget, String, String, Option<String>), DBError> {
    let info = &profile.db;
    let url = info.get("url").and_then(Value::as_str).unwrap_or("");
    let db_type = info.get("type").and_then(Value::as_str).unwrap_or("");
    if url.is_empty() || db_type.is_empty() {
        return Err(DBError(format!(
            "profile [{}] 缺少数据库连接信息（db 段），请重新执行 wc init 或手动编辑 profile 补齐 db.url/db.type/db.user",
            profile.name
        )));
    }
    let user = info
        .get("user")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DBError(format!("profile [{}] 的 db 段缺少 user", profile.name)))?;

    let profile_password = info.get("password").and_then(Value::as_str);
    let password = resolve_db_password(&profile.name, profile_password).ok_or_else(|| {
        DBError(format!(
            "取不到 profile [{}] 的 DB 密码：请向用户索要后执行 `wc profile set --db-password <明文>` \
             （或编辑 config.yaml 的 db.password）。若原值为 encrypted.* 占位符，必须换成真实明文",
            profile.name
        ))
    })?;
    let target = parse_jdbc_url(url).map_err(DBError)?;
    let lib_dir = info
        .get("oracle_lib_dir")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("WC_ORACLE_LIB_DIR")
                .ok()
                .filter(|s| !s.is_empty())
        });
    Ok((target, user.to_string(), password, lib_dir))
}

/// 驱动不可用（未编译对应 feature）时的统一错误。
#[allow(dead_code)] // 仅在未启用对应 feature 时被引用
fn feature_missing(what: &str, feature: &str) -> DBError {
    DBError(format!(
        "本构建未启用 {what} 驱动。请用 `cargo build --features {feature}` 重新编译，\
         或使用对应 feature 的发行版"
    ))
}

/// 按目标类型建连（驱动按 feature 编译）。
pub fn connect(
    target: &DBTarget,
    user: &str,
    password: &str,
    timeout: u64,
    lib_dir: Option<&str>,
) -> Result<Box<dyn DbConnection>, DBError> {
    match target.db_type.as_str() {
        "oracle" => Ok(Box::new(OracleConnection::connect(
            target, user, password, timeout, lib_dir,
        )?)),
        "sqlserver" => Ok(Box::new(MssqlConnection::connect(
            target, user, password, timeout,
        )?)),
        other => Err(DBError(format!("暂不支持的数据库类型: {other}"))),
    }
}

/// 从 profile 的 db 段建连。
pub fn connect_from_profile(
    profile: &Profile,
    timeout: u64,
) -> Result<Box<dyn DbConnection>, DBError> {
    let (target, user, password, lib_dir) = resolve_profile_db(profile)?;
    connect(&target, &user, &password, timeout, lib_dir.as_deref())
}

// ---------------------------------------------------------------------------
// 真实驱动实现（feature 门控；未启用时给出明确提示）
// ---------------------------------------------------------------------------

/// Oracle 连接（`oracle` crate，thick 模式：需 Oracle Instant Client）。
pub struct OracleConnection {
    #[cfg(feature = "oracle")]
    conn: oracle::Connection,
    #[cfg(not(feature = "oracle"))]
    _target: DBTarget,
}

impl OracleConnection {
    /// oracle crate 0.6 基于 ODPI-C，连接即走 Instant Client（等价 thick 模式）。
    /// lib_dir 通过 InitParams（进程级一次，须在首次建连前）显式指定；
    /// 不传时按 PATH / LD_LIBRARY_PATH 常规搜索。
    pub fn connect(
        _target: &DBTarget,
        user: &str,
        password: &str,
        _timeout: u64,
        _lib_dir: Option<&str>,
    ) -> Result<OracleConnection, DBError> {
        #[cfg(feature = "oracle")]
        {
            if let Some(dir) = _lib_dir {
                // 已初始化时 init() 返回 Ok(false)，参数被忽略——可接受
                let _ = oracle::InitParams::new()
                    .oracle_client_lib_dir(dir)
                    .and_then(|p| p.init())
                    .map_err(|e| {
                        DBError(format!("设置 Oracle Instant Client 目录失败 ({dir}): {e}"))
                    })?;
            }
            let service = _target.service.clone().unwrap_or_default();
            let connect_string = format!("//{}:{}/{}", _target.host, _target.port, service);
            let conn = oracle::Connector::new(user, password, connect_string.as_str())
                .connect()
                .map_err(|e| {
                    let text = e.to_string();
                    let hint = if text.contains("DPI-1047") || text.contains("libclnts") {
                        "\n提示：找不到 Oracle Instant Client。请下载并解压 Instant Client，                         然后把目录加入 PATH（Windows）或 LD_LIBRARY_PATH（Linux），                         或设置环境变量 WC_ORACLE_LIB_DIR。"
                            .to_string()
                    } else {
                        String::new()
                    };
                    DBError(format!(
                        "Oracle 连接失败 {}:{}: {e}{hint}",
                        _target.host, _target.port
                    ))
                })?;
            // 会话级只读。边界说明：SET TRANSACTION READ ONLY 只约束当前事务；
            // wc db 每次调用独立建连、随后只执行一条 SELECT，因此覆盖到位。
            // 另一道防线是 sqlguard 的语句白名单校验。
            let mut stmt = conn
                .statement("SET TRANSACTION READ ONLY")
                .build()
                .map_err(|e| DBError(format!("设置只读事务失败: {e}")))?;
            stmt.execute(&[])
                .map_err(|e| DBError(format!("设置只读事务失败: {e}")))?;
            Ok(OracleConnection { conn })
        }
        #[cfg(not(feature = "oracle"))]
        {
            let _ = (user, password);
            Err(feature_missing("Oracle", "oracle"))
        }
    }
}

impl DbConnection for OracleConnection {
    fn execute(&self, sql: &str) -> Result<(Vec<String>, Vec<DbRow>), DBError> {
        #[cfg(feature = "oracle")]
        {
            use oracle::sql_type::OracleType;
            use serde_json::json;
            let mut stmt = self
                .conn
                .statement(sql)
                .fetch_array_size(500)
                .build()
                .map_err(|e| DBError(format!("查询执行失败: {e}")))?;
            let rows = stmt
                .query(&[])
                .map_err(|e| DBError(format!("查询执行失败: {e}")))?;
            let mut columns: Vec<String> = Vec::new();
            let mut numeric_kinds: Vec<bool> = Vec::new(); // true = 数值列（输出 JSON number）
            let mut out: Vec<DbRow> = Vec::new();
            for row_result in rows {
                let row = row_result.map_err(|e| DBError(format!("查询执行失败: {e}")))?;
                if columns.is_empty() {
                    for info in row.column_info() {
                        columns.push(info.name().to_string());
                        let numeric = matches!(
                            info.oracle_type(),
                            OracleType::Number(_, _)
                                | OracleType::Int64
                                | OracleType::Float(_)
                                | OracleType::BinaryFloat
                                | OracleType::BinaryDouble
                        );
                        numeric_kinds.push(numeric);
                    }
                }
                let mut cells = Vec::with_capacity(columns.len());
                for (i, numeric) in numeric_kinds.iter().enumerate() {
                    // oracle crate 的 usize 列索引是 zero-based；
                    // NULL 必须用 Option<String> 承接（String 直接 get 会报 NULL value found）
                    let text = row
                        .get::<usize, Option<String>>(i)
                        .map_err(|e| DBError(format!("查询执行失败: {e}")))?;
                    match text {
                        None => cells.push(Value::Null),
                        Some(text) if text.is_empty() => cells.push(Value::Null),
                        Some(text) if *numeric => {
                            // 数值列输出 JSON number（对齐 Python 的 int/float 直通）
                            if let Ok(n) = text.parse::<i64>() {
                                cells.push(json!(n));
                            } else if let Ok(f) = text.parse::<f64>() {
                                cells.push(json!(f));
                            } else {
                                cells.push(Value::String(text));
                            }
                        }
                        Some(text) => cells.push(Value::String(text)),
                    }
                }
                out.push(cells);
            }
            Ok((columns, out))
        }
        #[cfg(not(feature = "oracle"))]
        {
            let _ = sql;
            Err(feature_missing("Oracle", "oracle"))
        }
    }

    fn close(&self) {
        #[cfg(feature = "oracle")]
        {
            let _ = self.conn.close();
        }
    }
}

/// SQL Server 连接（tiberius，纯 Rust）。
pub struct MssqlConnection {
    #[cfg(feature = "mssql")]
    inner: std::sync::Mutex<MssqlInner>,
    #[cfg(not(feature = "mssql"))]
    _unused: (),
}

#[cfg(feature = "mssql")]
struct MssqlInner {
    rt: tokio::runtime::Runtime,
    client: tiberius::Client<tokio_util::compat::Compat<tokio::net::TcpStream>>,
}

impl MssqlConnection {
    pub fn connect(
        target: &DBTarget,
        user: &str,
        password: &str,
        timeout: u64,
    ) -> Result<MssqlConnection, DBError> {
        #[cfg(feature = "mssql")]
        {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| DBError(format!("创建运行时失败: {e}")))?;
            let client = rt
                .block_on(async {
                    let addr = format!("{}:{}", target.host, target.port);
                    let tcp = tokio::net::TcpStream::connect(&addr)
                        .await
                        .map_err(|e| DBError(format!("SQL Server 连接失败 {addr}: {e}")))?;
                    tcp.set_nodelay(true).ok();
                    // tiberius 走 futures AsyncRead/Write，tokio 流需要 compat 包一层
                    use tokio_util::compat::TokioAsyncWriteCompatExt;
                    let tcp = tcp.compat_write();
                    let mut config = tiberius::Config::new();
                    config.host(&target.host);
                    config.port(target.port);
                    config.authentication(tiberius::AuthMethod::sql_server(user, password));
                    config.database(target.database.as_deref().unwrap_or("master"));
                    // 只读边界说明：T-SQL 没有 SET TRANSACTION READ ONLY；连接依赖
                    // 两道防线：1) sqlguard 语句白名单；2) 建议使用只读 DB 账号。
                    config.trust_cert();
                    tiberius::Client::connect(config, tcp)
                        .await
                        .map_err(|e| DBError(format!("SQL Server 连接失败 {}: {e}", target.host)))
                })
                .map_err(|e: DBError| e)?;
            let _ = timeout;
            Ok(MssqlConnection {
                inner: std::sync::Mutex::new(MssqlInner { rt, client }),
            })
        }
        #[cfg(not(feature = "mssql"))]
        {
            let _ = (target, user, password, timeout);
            Err(feature_missing("SQL Server", "mssql"))
        }
    }
}

impl DbConnection for MssqlConnection {
    fn execute(&self, sql: &str) -> Result<(Vec<String>, Vec<DbRow>), DBError> {
        #[cfg(feature = "mssql")]
        {
            use futures_util::StreamExt;
            use tiberius::QueryItem;
            let MssqlInner { rt, client } = &mut *self
                .inner
                .lock()
                .map_err(|_| DBError("连接锁失败".into()))?;
            rt.block_on(async {
                let stream = client
                    .simple_query(sql)
                    .await
                    .map_err(|e| DBError(format!("查询执行失败: {e}")))?;
                let mut stream = std::pin::pin!(stream);
                let mut columns: Vec<String> = Vec::new();
                let mut rows: Vec<DbRow> = Vec::new();
                let mut cells_buffer: Option<Vec<Value>> = None;
                while let Some(item) = stream
                    .next()
                    .await
                    .transpose()
                    .map_err(|e| DBError(format!("查询执行失败: {e}")))?
                {
                    if let Some(cells) = cells_buffer.take() {
                        rows.push(cells);
                    }
                    match item {
                        QueryItem::Metadata(meta) => {
                            columns = meta
                                .columns()
                                .iter()
                                .map(|c| c.name().to_string())
                                .collect();
                        }
                        QueryItem::Row(row) => {
                            // Row: IntoIterator<Item = ColumnData>，逐格取原始值
                            cells_buffer = Some(
                                row.into_iter()
                                    .map(|v| mssql_value_to_json(Some(v)))
                                    .collect(),
                            );
                        }
                    }
                }
                if let Some(cells) = cells_buffer.take() {
                    rows.push(cells);
                }
                Ok((columns, rows))
            })
        }
        #[cfg(not(feature = "mssql"))]
        {
            let _ = sql;
            Err(feature_missing("SQL Server", "mssql"))
        }
    }

    fn close(&self) {
        #[cfg(feature = "mssql")]
        {
            // tiberius 0.12 无显式 close：连接随进程退出关闭
        }
    }
}

#[cfg(feature = "mssql")]
fn mssql_value_to_json(v: Option<tiberius::ColumnData<'_>>) -> Value {
    use serde_json::json;
    use tiberius::ColumnData;
    match v {
        None => Value::Null,
        Some(ColumnData::U8(None))
        | Some(ColumnData::I16(None))
        | Some(ColumnData::I32(None))
        | Some(ColumnData::I64(None))
        | Some(ColumnData::F32(None))
        | Some(ColumnData::F64(None))
        | Some(ColumnData::Bit(None))
        | Some(ColumnData::Guid(None))
        | Some(ColumnData::Numeric(None))
        | Some(ColumnData::String(None))
        | Some(ColumnData::Xml(None))
        | Some(ColumnData::Binary(None))
        | Some(ColumnData::DateTime(None))
        | Some(ColumnData::SmallDateTime(None))
        | Some(ColumnData::Time(None))
        | Some(ColumnData::Date(None))
        | Some(ColumnData::DateTime2(None))
        | Some(ColumnData::DateTimeOffset(None)) => Value::Null,
        Some(ColumnData::Bit(Some(b))) => json!(b),
        Some(ColumnData::U8(Some(n))) => json!(n),
        Some(ColumnData::I16(Some(n))) => json!(n),
        Some(ColumnData::I32(Some(n))) => json!(n),
        Some(ColumnData::I64(Some(n))) => json!(n),
        Some(ColumnData::F32(Some(n))) => json!(n),
        Some(ColumnData::F64(Some(n))) => json!(n),
        Some(ColumnData::Numeric(Some(d))) => {
            // 定点数：与 Python 版 Decimal→str 的行为一致
            Value::String(format!("{d}"))
        }
        Some(ColumnData::String(Some(s))) => Value::String(s.into_owned()),
        Some(ColumnData::Xml(Some(x))) => Value::String(x.to_string()),
        Some(ColumnData::Guid(Some(g))) => Value::String(g.to_string()),
        Some(ColumnData::Binary(Some(b))) => Value::String(hex::encode(b)),
        Some(ColumnData::DateTime(Some(d))) => Value::String(format!("{d:?}")),
        Some(ColumnData::SmallDateTime(Some(d))) => Value::String(format!("{d:?}")),
        Some(ColumnData::Time(Some(t))) => Value::String(format!("{t:?}")),
        Some(ColumnData::Date(Some(d))) => Value::String(format!("{d:?}")),
        Some(ColumnData::DateTime2(Some(d))) => Value::String(format!("{d:?}")),
        Some(ColumnData::DateTimeOffset(Some(d))) => Value::String(format!("{d:?}")),
    }
}

/// 执行查询并返回 (列名, JSON 安全的行)。
pub fn execute_query(
    conn: &dyn DbConnection,
    sql: &str,
) -> Result<(Vec<String>, Vec<DbRow>), DBError> {
    let (columns, rows) = conn.execute(sql)?;
    Ok((columns, rows))
}
