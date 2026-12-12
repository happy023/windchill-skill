//! profile 配置：config.yaml，多 profile + current 指针。
//!
//! 账号密码不由 CLI 托管、不写入 config.yaml。
//! SSH：`wc --ssh-password`；API `--as`：`--password`；均可由项目 AGENTS.md 提供后传入。
//! Project 段定义本地开发约定（构建、部署、验证）。
//!
//! 与 Python 版共用同一份配置文件：原始文档以 `serde_json::Value` 树透传
//! （未知的顶层段/字段在保存时原样保留），只有 profile 读取时走强类型视图。
//! 未知字段在 `Profile::from_value` 中被忽略，保证向后兼容。

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::error::{WcError, WcResult};

/// 用户级配置目录：`~/.windchill-skill`（跨软件共用；唯一默认位置）。
pub fn default_config_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    match home {
        Some(h) => h.join(".windchill-skill"),
        None => PathBuf::from(".windchill-skill"),
    }
}

/// 配置文件路径：`WC_CONFIG` 仅测试/逃生口；默认 `~/.windchill-skill/config.yaml`。
///
/// 不跟 cwd，避免 Desk / 仓库 / 终端各写一份。
pub fn config_path() -> PathBuf {
    match std::env::var("WC_CONFIG") {
        Ok(p) if !p.is_empty() => PathBuf::from(p),
        _ => default_config_dir().join("config.yaml"),
    }
}

fn blank(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        _ => false,
    }
}

/// 读取 config.yaml；文件缺失时返回空骨架 {"current": null, "profiles": {}}。
pub fn load_config() -> WcResult<Value> {
    load_config_from(&config_path())
}

pub(crate) fn load_config_from(path: &Path) -> WcResult<Value> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(WcError::msg(format!(
                "读取配置失败 {}: {e}",
                path.display()
            )));
        }
    };
    let data: Value = serde_yaml::from_str(&text).map_err(|e| {
        WcError::msg(format!(
            "配置解析失败 {}（YAML 格式错误）: {e}",
            path.display()
        ))
    })?;
    let mut data = match data {
        Value::Null => json!({}),
        v @ Value::Object(_) => v,
        _ => {
            return Err(WcError::msg(format!(
                "配置根节点必须是映射: {}",
                path.display()
            )));
        }
    };
    if data["profiles"].is_null() {
        data["profiles"] = json!({});
    } else if !data["profiles"].is_object() {
        return Err(WcError::msg(format!(
            "配置 profiles 必须是映射: {}",
            path.display()
        )));
    }
    if data.get("current").is_none() {
        data["current"] = Value::Null;
    }
    Ok(data)
}

/// 写回 config.yaml（保留键顺序）；POSIX 上权限 600。
pub fn save_config(data: &Value) -> WcResult<PathBuf> {
    save_config_to(&config_path(), data)
}

pub(crate) fn save_config_to(path: &Path, data: &Value) -> WcResult<PathBuf> {
    let text =
        serde_yaml::to_string(data).map_err(|e| WcError::msg(format!("配置序列化失败: {e}")))?;
    // serde_yaml 部分版本会输出文档起始标记，统一去掉
    let text = text.strip_prefix("---\n").unwrap_or(&text);
    crate::local_file::replace(path, text.as_bytes())
        .map_err(|e| WcError::msg(format!("写入配置失败 {}: {e}", path.display())))?;
    Ok(path.to_path_buf())
}

/// 单条产物映射：本地构建产物路径 → 远端相对 WT_HOME 的目标路径。
#[derive(Debug, Clone)]
pub struct ArtifactMapping {
    pub src: String,
    pub target: String,
}

/// 验证步骤：status / log / api 三类。
#[derive(Debug, Clone)]
pub struct VerifyStep {
    pub kind: String, // status | log | api
    pub component: String,
    pub grep: Option<String>,
    pub lines: i64,
    pub target: Option<String>,
}

/// profile.project 段的读取视图（原始 dict 透传 + 带默认值的访问器）。
#[derive(Debug, Clone, Copy)]
pub struct ProjectConfig<'a>(pub &'a Value);

impl ProjectConfig<'_> {
    /// 本地项目根目录（构建工作目录）。
    pub fn root(&self) -> String {
        str_or_empty(self.0.get("root"))
    }

    /// 本地 codebase.jar 下载路径（wc jar）；空则回退到 {root}/dist/codebase.jar。
    pub fn codebase_jar(&self) -> String {
        str_or_empty(self.0.get("codebase_jar"))
    }

    /// 重启粒度：none / methodserver / full。
    pub fn restart(&self) -> String {
        let val = str_or_empty(self.0.get("restart")).to_lowercase();
        if matches!(val.as_str(), "none" | "methodserver" | "full") {
            val
        } else {
            "methodserver".to_string()
        }
    }

    /// 产物映射列表。
    pub fn artifacts(&self) -> Vec<ArtifactMapping> {
        self.0
            .get("artifacts")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let src = item.get("src")?.as_str()?.to_string();
                        if src.is_empty() {
                            return None;
                        }
                        let target = item
                            .get("target")
                            .and_then(Value::as_str)
                            .unwrap_or("codebase")
                            .to_string();
                        Some(ArtifactMapping { src, target })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 验证步骤列表。
    pub fn verify_steps(&self) -> Vec<VerifyStep> {
        self.0
            .get("verify")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let kind = item.get("type")?.as_str()?.to_string();
                        if !matches!(kind.as_str(), "status" | "log" | "api") {
                            return None;
                        }
                        Some(VerifyStep {
                            kind,
                            component: item
                                .get("component")
                                .and_then(Value::as_str)
                                .unwrap_or("methodserver")
                                .to_string(),
                            grep: item.get("grep").and_then(Value::as_str).map(str::to_string),
                            lines: item.get("lines").and_then(Value::as_i64).unwrap_or(100),
                            target: item
                                .get("target")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn has_root(&self) -> bool {
        !self.root().is_empty()
    }

    pub fn to_raw(&self) -> Value {
        self.0.clone()
    }
}

fn str_or_empty(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).unwrap_or("").trim().to_string()
}

/// 校验 project 段，返回错误列表（空表示通过）。
pub fn validate_project(data: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    if data.is_null() {
        return errors;
    }
    let root = str_or_empty(data.get("root"));
    if !root.is_empty() {
        let p = Path::new(&root);
        if !p.exists() {
            errors.push(format!("project.root 路径不存在: {root}"));
        } else if !p.is_dir() {
            errors.push(format!("project.root 不是目录: {root}"));
        }
    }
    if let Some(items) = data.get("artifacts").and_then(Value::as_array) {
        for (i, a) in items.iter().enumerate() {
            if !a.is_object() {
                errors.push(format!("project.artifacts[{i}] 不是对象"));
                continue;
            }
            if blank(a.get("src").unwrap_or(&Value::Null)) {
                errors.push(format!("project.artifacts[{i}] 缺少 src"));
            }
            if blank(a.get("target").unwrap_or(&Value::Null)) {
                errors.push(format!("project.artifacts[{i}] 缺少 target"));
            }
        }
    }
    let restart = str_or_empty(data.get("restart")).to_lowercase();
    if !restart.is_empty() && !matches!(restart.as_str(), "none" | "methodserver" | "full") {
        errors.push(format!(
            "project.restart 无效: {restart}，可选 {{none, methodserver, full}}"
        ));
    }
    if let Some(items) = data.get("verify").and_then(Value::as_array) {
        for (i, v) in items.iter().enumerate() {
            if !v.is_object() {
                errors.push(format!("project.verify[{i}] 不是对象"));
                continue;
            }
            let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
            if !matches!(kind, "status" | "log" | "api") {
                errors.push(format!(
                    "project.verify[{i}].type 无效，可选 status/log/api"
                ));
            }
        }
    }
    errors
}

/// 探测项目根目录下的构建文件，返回 project 段草稿。
pub fn detect_build_files(root: &str) -> Value {
    let root_path = Path::new(root);
    if !root_path.is_dir() {
        return json!({});
    }
    let mut draft = Map::new();
    draft.insert("root".into(), json!(root));

    // 探测构建文件
    let mut commands = Map::new();
    if root_path.join("build.xml").exists() {
        commands.insert("build".into(), json!("ant jc"));
    }
    if root_path.join("pom.xml").exists() {
        commands.insert("build".into(), json!("mvn -q package"));
    }
    if root_path.join("build.gradle").exists() {
        commands.insert("build".into(), json!("gradle build"));
    }
    if !commands.is_empty() {
        draft.insert("commands".into(), Value::Object(commands));
    }

    // 探测常见产物的默认映射
    let mut artifacts: Vec<Value> = Vec::new();
    let classes_dir = root_path.join("build").join("classes");
    if classes_dir.is_dir() {
        artifacts.push(json!({"src": "build/classes", "target": "codebase"}));
    }
    // 扫描 build/lib 下 jar 文件
    let lib_dir = root_path.join("build").join("lib");
    if lib_dir.is_dir() {
        let mut jars: Vec<PathBuf> = std::fs::read_dir(&lib_dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "jar"))
            .collect();
        jars.sort();
        for jar in jars {
            let rel = jar.strip_prefix(root_path).unwrap_or(&jar);
            artifacts.push(json!({
                "src": rel.to_string_lossy(),
                "target": "codebase/WEB-INF/lib",
            }));
        }
    }
    let res_dir = root_path.join("src").join("resources");
    if res_dir.is_dir() {
        artifacts.push(json!({"src": "src/resources", "target": "codebase"}));
    }
    if !artifacts.is_empty() {
        draft.insert("artifacts".into(), Value::Array(artifacts));
    }

    draft.insert("restart".into(), json!("methodserver"));
    draft.insert(
        "verify".into(),
        json!([
            {"type": "status"},
            {"type": "log", "component": "methodserver", "grep": "ERROR|Exception", "lines": 100},
        ]),
    );
    Value::Object(draft)
}

/// 单个 JVM debug 连接配置（对应 Windchill MethodServer / BackgroundServer 等）。
#[derive(Debug, Clone)]
pub struct DebugServer {
    pub name: String,
    pub host: String,
    pub port: i64,
}

/// 从 profile.debug 提取 debug server 列表。
pub fn get_debug_servers(profile: &Profile) -> Vec<DebugServer> {
    profile
        .debug
        .get("servers")
        .and_then(Value::as_array)
        .map(|servers| {
            servers
                .iter()
                .filter_map(|s| {
                    let name = s.get("name")?.as_str()?.to_string();
                    if name.is_empty() {
                        return None;
                    }
                    let port = s.get("port").and_then(Value::as_i64).filter(|p| *p > 0)?;
                    Some(DebugServer {
                        name,
                        host: s
                            .get("host")
                            .and_then(Value::as_str)
                            .unwrap_or("localhost")
                            .to_string(),
                        // 禁止默认 8787：现场端口来自 MethodServer.debug.args，须显式配置
                        port,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 单个环境的连接与探测结果。未知字段忽略，保证向后兼容。
#[derive(Debug, Clone)]
pub struct Profile {
    pub name: String,
    pub host: String,
    pub user: String,
    pub port: i64,
    pub os: String,   // linux / windows
    pub auth: String, // key / password / agent
    pub key_path: Option<String>,
    /// SSH 密码（本地测试明文；由用户提供后写入，CLI 不另存）
    pub password: Option<String>,
    pub wt_home: String,
    pub windchill_version: String,
    pub protected: bool,
    pub helper: String,        // not_deployed / current
    pub deploy_dir: String,    // 相对 WT_HOME 的部署根
    pub java_encoding: String, // Java 源文件编码（项目约定 GBK）
    pub admin_user: String,    // 站点管理员用户名
    pub db: Value,
    pub commands: Value,
    pub project: Value,
    pub debug: Value, // {"servers": [{"name","host","port"}, ...], "classpath": "..."}
    pub rest: Value,  // wc rest：base_url/auth/user/client_id/...
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            host: String::new(),
            user: String::new(),
            port: 22,
            os: String::new(),
            auth: "agent".to_string(),
            key_path: None,
            password: None,
            wt_home: String::new(),
            windchill_version: String::new(),
            protected: false,
            helper: "not_deployed".to_string(),
            deploy_dir: "deploy".to_string(),
            java_encoding: "gbk".to_string(),
            admin_user: String::new(),
            db: json!({}),
            commands: json!({}),
            project: json!({}),
            debug: json!({}),
            rest: json!({}),
        }
    }
}

impl Profile {
    /// 从原始 dict 构造；未知字段忽略（向后兼容），缺省值同 Python dataclass。
    pub fn from_value(name: &str, data: &Value) -> Profile {
        let mut p = Profile {
            name: name.to_string(),
            ..Default::default()
        };
        let get = |k: &str| data.get(k).filter(|v| !v.is_null());
        if let Some(v) = get("host").and_then(Value::as_str) {
            p.host = v.to_string();
        }
        if let Some(v) = get("user").and_then(Value::as_str) {
            p.user = v.to_string();
        }
        p.port = get("port")
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
            })
            .unwrap_or(22);
        if let Some(v) = get("os").and_then(Value::as_str) {
            p.os = v.to_string();
        }
        if let Some(v) = get("auth").and_then(Value::as_str) {
            p.auth = v.to_string();
        }
        p.key_path = get("key_path").and_then(Value::as_str).map(str::to_string);
        p.password = get("password")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(v) = get("wt_home").and_then(Value::as_str) {
            p.wt_home = v.to_string();
        }
        if let Some(v) = get("windchill_version").and_then(Value::as_str) {
            p.windchill_version = v.to_string();
        }
        if let Some(v) = get("protected").and_then(Value::as_bool) {
            p.protected = v;
        }
        if let Some(v) = get("helper").and_then(Value::as_str) {
            p.helper = v.to_string();
        }
        if let Some(v) = get("deploy_dir").and_then(Value::as_str) {
            p.deploy_dir = v.to_string();
        }
        if let Some(v) = get("java_encoding").and_then(Value::as_str) {
            p.java_encoding = v.to_string();
        }
        if let Some(v) = get("admin_user").and_then(Value::as_str) {
            p.admin_user = v.to_string();
        }
        for (field, key) in [
            ("db", "db"),
            ("commands", "commands"),
            ("project", "project"),
            ("debug", "debug"),
            ("rest", "rest"),
        ] {
            if let Some(v) = get(key) {
                p.set_passthrough(field, v.clone());
            }
        }
        p
    }

    fn set_passthrough(&mut self, field: &str, value: Value) {
        // null 保持缺省 {}（Python 版允许 None 并在使用处兜底，这里直接归一化）
        let value = if value.is_null() { json!({}) } else { value };
        match field {
            "db" => self.db = value,
            "commands" => self.commands = value,
            "project" => self.project = value,
            "debug" => self.debug = value,
            "rest" => self.rest = value,
            _ => {}
        }
    }

    /// 序列化为存储 dict（不含 name；键序对齐 Python dataclass 声明序）。
    pub fn to_value(&self) -> Value {
        json!({
            "host": self.host,
            "user": self.user,
            "port": self.port,
            "os": self.os,
            "auth": self.auth,
            "key_path": self.key_path,
            // 故意不序列化 password：账号密码不落盘
            "wt_home": self.wt_home,
            "windchill_version": self.windchill_version,
            "protected": self.protected,
            "helper": self.helper,
            "deploy_dir": self.deploy_dir,
            "java_encoding": self.java_encoding,
            "admin_user": self.admin_user,
            "db": self.db,
            "commands": self.commands,
            "project": self.project,
            "debug": self.debug,
            "rest": self.rest,
        })
    }

    pub fn project(&self) -> ProjectConfig<'_> {
        ProjectConfig(&self.project)
    }

    /// 读取 profile.commands[key]（远端命令模板覆盖）。
    pub fn command(&self, key: &str) -> Option<&str> {
        self.commands.get(key).and_then(Value::as_str)
    }

    /// commands 子树里的二级键，如 commands.logs.methodserver。
    pub fn command2(&self, section: &str, key: &str) -> Option<&str> {
        self.commands
            .get(section)
            .and_then(|s| s.get(key))
            .and_then(Value::as_str)
    }
}

/// 新增/覆盖一个 profile；set_current 或 current 为空时切换 current。
pub fn upsert_profile(profile: &Profile, set_current: bool) -> WcResult<()> {
    let mut cfg = load_config()?;
    cfg["profiles"][profile.name.as_str()] = profile.to_value();
    if set_current || blank(&cfg["current"]) {
        cfg["current"] = json!(profile.name);
    }
    save_config(&cfg)?;
    Ok(())
}

/// 取 profile；name 为 None 时用 current。
pub fn get_profile(name: Option<&str>) -> WcResult<Profile> {
    let cfg = load_config()?;
    let name = match name {
        Some(n) if !n.is_empty() => n.to_string(),
        _ => match cfg["current"].as_str() {
            Some(c) if !c.is_empty() => c.to_string(),
            _ => {
                return Err(WcError::msg(
                    "尚未配置任何 profile，请先执行 wc init <host> --user <name>",
                ));
            }
        },
    };
    let raw = cfg["profiles"]
        .get(&name)
        .ok_or_else(|| WcError::msg(format!("profile 不存在: {name}")))?;
    Ok(Profile::from_value(&name, raw))
}

/// 列出全部 profile：{"current": ..., "profiles": [{"name","host","user"}], "config_path": ...}。
pub fn list_profiles() -> WcResult<Value> {
    let cfg = load_config()?;
    let mut profiles = Vec::new();
    if let Some(items) = cfg["profiles"].as_object() {
        for (name, p) in items {
            profiles.push(json!({
                "name": name,
                "host": p.get("host"),
                "user": p.get("user"),
            }));
        }
    }
    Ok(json!({
        "current": cfg["current"].clone(),
        "profiles": profiles,
        "config_path": config_path().to_string_lossy(),
    }))
}

/// `wc profile set` 局部更新（不重跑 SSH 探测）。
#[derive(Debug, Clone, Default)]
pub struct ProfileSetOpts {
    pub name: Option<String>,
    pub host: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub wt_home: Option<String>,
    pub key_path: Option<String>,
    pub clear_key: bool,
    pub protected: Option<bool>,
    pub ssh_password: Option<String>,
    pub db_type: Option<String>,
    pub db_url: Option<String>,
    pub db_user: Option<String>,
    pub db_password: Option<String>,
    pub db_oracle_lib_dir: Option<String>,
    /// `Some`：写入 `rest.base_url`（空串则清除该键）；`None`：不动 rest。
    pub rest_base_url: Option<String>,
    /// REST 密码明文写入 `rest.password`。
    pub rest_password: Option<String>,
}

/// 局部改 profile；SSH/DB 密码写本地 profile 明文（由用户提供）。
pub fn set_profile(opts: ProfileSetOpts) -> WcResult<Value> {
    let mut profile = get_profile(opts.name.as_deref())?;
    let name = profile.name.clone();

    if let Some(h) = opts
        .host
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        profile.host = h;
    }
    if let Some(u) = opts
        .user
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        profile.user = u;
    }
    if let Some(p) = opts.port.filter(|&p| p > 0) {
        profile.port = p as i64;
    }
    if let Some(w) = opts
        .wt_home
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        profile.wt_home = w;
    }
    if opts.clear_key {
        profile.key_path = None;
        if profile.auth == "key" {
            profile.auth = "password".into();
        }
    } else if let Some(k) = opts
        .key_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        profile.key_path = Some(k.to_string());
        profile.auth = "key".into();
    }
    if let Some(flag) = opts.protected {
        profile.protected = flag;
    }

    let mut db = profile.db.as_object().cloned().unwrap_or_default();
    if let Some(t) = opts
        .db_type
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        db.insert("type".into(), json!(t));
    }
    if let Some(u) = opts
        .db_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        db.insert("url".into(), json!(u));
    }
    if let Some(u) = opts
        .db_user
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        db.insert("user".into(), json!(u));
    }
    // 不写入 db.password / rest.password / SSH password（账号密码不落盘）
    let _ = (&opts.db_password, &opts.ssh_password, &opts.rest_password);
    if let Some(d) = opts
        .db_oracle_lib_dir
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        db.insert("oracle_lib_dir".into(), json!(d));
    }
    if !db.is_empty() {
        profile.db = Value::Object(db);
    }

    if let Some(raw) = opts.rest_base_url {
        let mut rest = profile.rest.as_object().cloned().unwrap_or_default();
        let trimmed = raw.trim().trim_end_matches('/').to_string();
        if trimmed.is_empty() {
            rest.remove("base_url");
        } else {
            rest.insert("base_url".into(), json!(trimmed));
        }
        rest.remove("password");
        profile.rest = Value::Object(rest);
    }

    upsert_profile(&profile, false)?;
    Ok(json!({
        "ok": true,
        "profile": name,
        "config_path": config_path().to_string_lossy(),
    }))
}

/// show 用：去掉密码明文，标 has_* 供 UI 判断是否已配置。
pub fn profile_public_view(profile: &Profile) -> Value {
    let mut data = Map::new();
    data.insert("name".into(), json!(profile.name));
    if let Value::Object(rest) = profile.to_value() {
        data.extend(rest);
    }
    data.insert("password".into(), Value::Null);
    data.insert("has_ssh_password".into(), json!(false));
    data.insert(
        "ssh_password_hint".into(),
        json!("用 wc --ssh-password <明文> 当次传入，不写入本文件"),
    );
    let mut has_db_password = false;
    if let Some(db) = data.get_mut("db").and_then(Value::as_object_mut) {
        if let Some(pw) = db.get("password").and_then(Value::as_str) {
            has_db_password = !pw.is_empty();
        }
        db.insert("password".into(), Value::Null);
        db.insert("has_password".into(), json!(has_db_password));
    }
    data.insert("has_db_password".into(), json!(has_db_password));
    let mut has_rest_password = false;
    if let Some(rest) = data.get_mut("rest").and_then(Value::as_object_mut) {
        if let Some(pw) = rest.get("password").and_then(Value::as_str) {
            has_rest_password = !pw.is_empty();
        }
        rest.insert("password".into(), Value::Null);
        rest.insert("has_password".into(), json!(has_rest_password));
    }
    data.insert("has_rest_password".into(), json!(has_rest_password));
    data.insert("config_path".into(), json!(config_path().to_string_lossy()));
    Value::Object(data)
}

/// 切换 current profile。
pub fn use_profile(name: &str) -> WcResult<()> {
    let mut cfg = load_config()?;
    if !cfg["profiles"]
        .as_object()
        .is_some_and(|p| p.contains_key(name))
    {
        return Err(WcError::msg(format!("profile 不存在: {name}")));
    }
    cfg["current"] = json!(name);
    save_config(&cfg)?;
    Ok(())
}

/// 独立建模环境（与日常 profile 分离；密码明文写在 config.yaml，本地测试用）。
#[derive(Debug, Clone)]
pub struct ModelingEnv {
    pub host: String,
    pub user: String,
    pub password: String,
    pub wt_home: String,
    pub port: i64,
    pub timeout: i64,
    pub local_root: String,
    pub local_base: String,
    pub os: String, // linux / windows；留空 = 连接后自动探测
}

impl ModelingEnv {
    pub fn to_value(&self) -> Value {
        json!({
            "host": self.host,
            "user": self.user,
            "password": self.password,
            "wt_home": self.wt_home,
            "port": self.port,
            "timeout": self.timeout,
            "local_root": self.local_root,
            "local_base": self.local_base,
            "os": self.os,
        })
    }
}

/// 读取 config.yaml 顶层 modeling 段；缺失或不全则报错。
pub fn get_modeling_env() -> WcResult<ModelingEnv> {
    let cfg = load_config()?;
    let raw = cfg.get("modeling").cloned().unwrap_or(Value::Null);
    if !raw.is_object() {
        return Err(WcError::msg(
            "未配置 modeling 环境。请在 config.yaml 增加 modeling 段（明文密码即可），例如:\n\
             modeling:\n\
             \x20 host: 192.0.2.10\n\
             \x20 user: modeler\n\
             \x20 password: change-me\n\
             \x20 port: 22\n\
             \x20 wt_home: /ptc/Windchill\n\
             \x20 local_root: ../model\n\
             \x20 local_base: ../dist",
        ));
    }
    let missing: Vec<&str> = ["host", "user", "password", "wt_home"]
        .into_iter()
        .filter(|k| str_or_empty(raw.get(k)).is_empty())
        .collect();
    if !missing.is_empty() {
        return Err(WcError::msg(format!(
            "modeling 段缺少必填字段: {}",
            missing.join(", ")
        )));
    }
    let int_of = |key: &str, default: i64| {
        raw.get(key)
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
            })
            .unwrap_or(default)
    };
    Ok(ModelingEnv {
        host: str_or_empty(raw.get("host")),
        user: str_or_empty(raw.get("user")),
        password: str_or_empty(raw.get("password")),
        wt_home: str_or_empty(raw.get("wt_home")),
        port: int_of("port", 22),
        timeout: int_of("timeout", 60),
        local_root: raw
            .get("local_root")
            .and_then(Value::as_str)
            .unwrap_or("../model")
            .to_string(),
        local_base: raw
            .get("local_base")
            .and_then(Value::as_str)
            .unwrap_or("../dist")
            .to_string(),
        os: str_or_empty(raw.get("os")),
    })
}

/// 写入 / 覆盖 config.yaml 的 modeling 段。
pub fn save_modeling_env(env: &ModelingEnv) -> WcResult<PathBuf> {
    let mut cfg = load_config()?;
    if !cfg.is_object() {
        return Err(WcError::msg("配置文件结构异常：顶层不是对象"));
    }
    cfg["modeling"] = env.to_value();
    save_config(&cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support;

    fn sample_profile(name: &str) -> Profile {
        Profile {
            name: name.to_string(),
            host: "wc.example.com".into(),
            user: "wcadmin".into(),
            os: "linux".into(),
            auth: "key".into(),
            key_path: Some("/home/me/.ssh/id_rsa".into()),
            wt_home: "/opt/ptc/Windchill_12.0".into(),
            windchill_version: "12.0.2.0".into(),
            db: json!({"type": "oracle", "url": "jdbc:oracle:thin:@//db:1521/wind"}),
            ..Default::default()
        }
    }

    /// 把 WC_CONFIG 指向临时文件并执行闭包（持锁串行）。
    fn with_cfg(f: impl FnOnce(&Path)) {
        let _guard = test_support::env_lock();
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.yaml");
        test_support::set_env("WC_CONFIG", &path.to_string_lossy());
        f(&path);
        test_support::remove_env("WC_CONFIG");
    }

    #[test]
    fn default_config_dir_is_user_windchill_skill() {
        let dir = default_config_dir();
        assert!(dir.ends_with(".windchill-skill"), "got {}", dir.display());
    }

    #[test]
    fn save_and_load_roundtrip() {
        with_cfg(|path| {
            upsert_profile(&sample_profile("dev"), true).unwrap();
            let cfg = load_config().unwrap();
            assert_eq!(cfg["current"].as_str(), Some("dev"));
            let p = get_profile(None).unwrap();
            assert_eq!(p.host, "wc.example.com");
            assert_eq!(p.wt_home, "/opt/ptc/Windchill_12.0");
            assert_eq!(p.db["type"].as_str(), Some("oracle"));
            // name 不重复存储在 profile 体里
            assert!(cfg["profiles"]["dev"].get("name").is_none());
            assert!(path.exists());
        });
    }

    #[test]
    fn set_profile_updates_wt_home_and_db_without_probe() {
        with_cfg(|_path| {
            upsert_profile(&sample_profile("dev"), true).unwrap();
            set_profile(ProfileSetOpts {
                name: Some("dev".into()),
                wt_home: Some(r"C:\ptc\Windchill".into()),
                db_user: Some("pdm".into()),
                db_password: Some("secret".into()),
                db_url: Some("jdbc:oracle:thin:@//h:1521/wind".into()),
                ..Default::default()
            })
            .unwrap();
            let p = get_profile(Some("dev")).unwrap();
            assert_eq!(p.wt_home, r"C:\ptc\Windchill");
            assert_eq!(p.db["user"].as_str(), Some("pdm"));
            assert!(p.db.get("password").is_none());
            assert_eq!(
                p.db["url"].as_str(),
                Some("jdbc:oracle:thin:@//h:1521/wind")
            );
            let view = profile_public_view(&p);
            assert_eq!(view["has_db_password"], json!(false));
            assert!(view["db"]["password"].is_null());
        });
    }

    #[test]
    fn set_profile_updates_and_clears_rest_base_url() {
        with_cfg(|_path| {
            upsert_profile(&sample_profile("dev"), true).unwrap();
            set_profile(ProfileSetOpts {
                name: Some("dev".into()),
                rest_base_url: Some("http://pdm.example.com:81/Windchill/".into()),
                ..Default::default()
            })
            .unwrap();
            let p = get_profile(Some("dev")).unwrap();
            assert_eq!(
                p.rest["base_url"].as_str(),
                Some("http://pdm.example.com:81/Windchill")
            );
            set_profile(ProfileSetOpts {
                name: Some("dev".into()),
                rest_base_url: Some("".into()),
                ..Default::default()
            })
            .unwrap();
            let p = get_profile(Some("dev")).unwrap();
            assert!(p.rest.get("base_url").is_none());
        });
    }

    #[test]
    fn first_profile_becomes_current() {
        with_cfg(|_path| {
            upsert_profile(&sample_profile("a"), false).unwrap();
            upsert_profile(&sample_profile("b"), false).unwrap();
            // 不自动覆盖已有 current
            assert_eq!(load_config().unwrap()["current"].as_str(), Some("a"));
            use_profile("b").unwrap();
            assert_eq!(load_config().unwrap()["current"].as_str(), Some("b"));
        });
    }

    #[cfg(unix)]
    #[test]
    fn config_file_permission_600() {
        use std::os::unix::fs::PermissionsExt;
        with_cfg(|path| {
            upsert_profile(&sample_profile("dev"), false).unwrap();
            let mode = std::fs::metadata(path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        });
    }

    #[test]
    fn unknown_fields_ignored_on_load() {
        with_cfg(|path| {
            std::fs::write(
                path,
                "current: dev\nprofiles:\n  dev:\n    host: h\n    user: u\n    future_field: x\n",
            )
            .unwrap();
            let p = get_profile(Some("dev")).unwrap();
            assert_eq!(p.host, "h");
        });
    }

    #[test]
    fn get_profile_missing_raises() {
        with_cfg(|_path| {
            assert!(get_profile(None).is_err());
        });
    }

    #[test]
    fn list_profiles_lists_all() {
        with_cfg(|_path| {
            upsert_profile(&sample_profile("dev"), true).unwrap();
            upsert_profile(&sample_profile("prod"), false).unwrap();
            let listing = list_profiles().unwrap();
            assert_eq!(listing["current"].as_str(), Some("dev"));
            let names: Vec<&str> = listing["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["name"].as_str().unwrap())
                .collect();
            assert_eq!(names.len(), 2);
            assert!(names.contains(&"dev") && names.contains(&"prod"));
        });
    }

    #[test]
    fn use_profile_missing_fails() {
        with_cfg(|_path| {
            upsert_profile(&sample_profile("dev"), true).unwrap();
            let err = use_profile("nope").unwrap_err();
            assert!(err.message.contains("profile 不存在"));
        });
    }

    #[test]
    fn yaml_roundtrip_preserves_unknown_top_level_keys() {
        with_cfg(|path| {
            std::fs::write(
                path,
                "custom_section:\n  keep: me\ncurrent: null\nprofiles: {}\n",
            )
            .unwrap();
            upsert_profile(&sample_profile("dev"), true).unwrap();
            let cfg = load_config().unwrap();
            assert_eq!(cfg["custom_section"]["keep"].as_str(), Some("me"));
        });
    }

    #[test]
    fn project_view_and_validate() {
        let data = json!({
            "root": ".",
            "artifacts": [{"src": "build/classes", "target": "codebase"}],
            "restart": "full",
            "verify": [{"type": "status"}, {"type": "log", "grep": "ERROR"}],
        });
        let view = ProjectConfig(&data);
        assert_eq!(view.root(), ".");
        assert_eq!(view.restart(), "full");
        assert_eq!(view.artifacts().len(), 1);
        assert_eq!(view.artifacts()[0].target, "codebase");
        let steps = view.verify_steps();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[1].component, "methodserver"); // 缺省值
        assert!(validate_project(&data).is_empty());

        let bad = json!({"artifacts": [{"target": "x"}], "verify": [{"type": "deploy"}]});
        let errors = validate_project(&bad);
        assert_eq!(errors.len(), 2); // artifacts[0] 缺 src、verify[0].type 无效
        assert!(errors.iter().any(|e| e.contains("src")));
        assert!(errors.iter().any(|e| e.contains("type")));
    }

    #[test]
    fn detect_build_files_skips_missing_dir() {
        assert_eq!(detect_build_files("Z:\\no\\such\\dir"), json!({}));
    }

    #[test]
    fn debug_servers_extracted() {
        let p = Profile {
            debug: json!({"servers": [
                {"name": "methodserver", "port": 9000},
                {"name": "no-port"},             // 缺 port → 忽略（不再默认 8787）
                {"host": "h2", "port": 9001},   // 缺 name → 忽略
            ]}),
            ..Default::default()
        };
        let servers = get_debug_servers(&p);
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].name, "methodserver");
        assert_eq!(servers[0].host, "localhost"); // 缺省
        assert_eq!(servers[0].port, 9000);
    }

    #[test]
    fn modeling_env_validation() {
        with_cfg(|path| {
            assert!(get_modeling_env().is_err());
            std::fs::write(
                path,
                "modeling:\n  host: h\n  user: u\n  password: p\n  wt_home: /ptc\n",
            )
            .unwrap();
            let env = get_modeling_env().unwrap();
            assert_eq!(env.host, "h");
            assert_eq!(env.port, 22); // 缺省
            assert_eq!(env.local_root, "../model"); // 缺省
        });
    }
}

#[cfg(test)]
mod validation_tests {
    use super::*;

    #[test]
    fn reject_invalid_mapping_without_rewriting_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yaml");
        for yaml in ["[]", "42", "profiles: [dev]", "profiles: bad"] {
            std::fs::write(&path, yaml).unwrap();
            assert!(load_config_from(&path).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), yaml);
        }
    }
}
