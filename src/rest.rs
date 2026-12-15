//! Windchill REST 通道：HTTP 请求 + Basic / OAuth2 认证。
//!
//! 与 ssh / db 通道同样的约定：传输层抽象为 [`HttpTransport`]，
//! 真实实现基于 ureq，单测用 Fake 实现不打网络。
//!
//! profile 配置（`profile.rest` 段，全部可省略，缺省自动推导）：
//! base_url / auth(none|basic|oauth2) / user / client_id / client_secret /
//! scope / verify_ssl / timeout / use_proxy。
//!
//! 密码：profile.rest.password 或调用方传入的明文（向用户索要）；不读环境变量/keyring。

use std::collections::BTreeMap;
use std::io::Read;

use serde_json::{Map, Value, json};

use crate::config::Profile;
use crate::error::WcError;
use crate::output::truncate_chars;
use crate::ssh::decode_output;

pub const DEFAULT_SERVLET_PORT: u16 = 8080;
pub const DEFAULT_CONTEXT: &str = "Windchill";
pub const DEFAULT_TIMEOUT: u64 = 30;

/// 免 --yes 的安全方法；其余（POST/PUT/PATCH/DELETE...）都视为写操作
pub const SAFE_METHODS: [&str; 4] = ["GET", "HEAD", "OPTIONS", "TRACE"];

pub const TOKEN_PATH: &str = "/oauth2/token";

/// REST 通道错误（配置缺失 / 认证失败 / 网络失败）。
#[derive(Debug)]
pub struct RestError(pub String);

impl std::fmt::Display for RestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for RestError {}

impl From<RestError> for WcError {
    fn from(e: RestError) -> WcError {
        WcError::msg(e.0)
    }
}

/// 从 profile.rest 段解析出的连接目标。
#[derive(Debug, Clone, Default)]
pub struct RestTarget {
    pub base_url: String,
    pub auth: String, // none | basic | oauth2
    pub user: String,
    pub client_id: String,
    pub client_secret: String,
    pub scope: String,
    pub verify_ssl: bool,
    pub timeout: u64,
    // 默认不走系统代理：Windchill 服务器通常是内网直连，而本机常配着
    // HTTP_PROXY / 系统代理。走代理有两个害处：内网地址可能根本路由不通
    // （表现为代理返回 502，掩盖真实原因），以及 Authorization 头会被代理看到。
    pub use_proxy: bool,
}

impl RestTarget {
    /// 脱敏视图，供 wc rest ping / token 输出。
    pub fn to_json(&self) -> Value {
        json!({
            "base_url": self.base_url,
            "auth": self.auth,
            "user": self.user,
            "client_id": self.client_id,
            "scope": self.scope,
            "verify_ssl": self.verify_ssl,
            "timeout": self.timeout,
            "use_proxy": self.use_proxy,
        })
    }
}

/// 一次 HTTP 响应（body 保留原始字节，由调用方按 Content-Type 解码）。
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub reason: String,
    /// 保留响应头出现顺序。
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// 大小写不敏感取响应头。
    pub fn header(&self, name: &str) -> String {
        let lower = name.to_lowercase();
        self.headers
            .iter()
            .find(|(k, _)| k.to_lowercase() == lower)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }
}

/// HTTP 传输层：上层只依赖它，测试时用 Fake 替换。
#[allow(clippy::too_many_arguments)] // HTTP 请求参数面，与 urllib 对应
pub trait HttpTransport: Send + Sync {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&[u8]>,
        timeout: u64,
        verify_ssl: bool,
        use_proxy: bool,
    ) -> Result<HttpResponse, RestError>;
}

/// 是否在本地打印 REST 操作（与 `[wc ssh]` 同风格）；`WC_REST_TRACE=0` 关闭。
pub fn rest_trace_enabled() -> bool {
    let flag = std::env::var("WC_REST_TRACE").unwrap_or_else(|_| "1".into());
    !matches!(
        flag.trim().to_lowercase().as_str(),
        "0" | "false" | "no" | "off"
    )
}

fn trace_rest(kind: &str, detail: &str) {
    if !rest_trace_enabled() {
        return;
    }
    eprintln!("[wc rest] {kind}: {detail}");
}

/// 基于 ureq（native-tls）的真实传输层。
///
/// 非 2xx 也返回响应体（REST 的错误体常带诊断信息，不能丢）；
/// 只有连接层失败才抛 RestError。自签名证书用 verify_ssl=false 放行。
pub struct UreqTransport;

impl UreqTransport {
    fn agent(verify_ssl: bool, use_proxy: bool) -> Result<ureq::Agent, RestError> {
        let mut builder = ureq::AgentBuilder::new().redirects(0);
        // ureq 缺省不读代理环境变量（内网安全缺省）；use_proxy=true 时才尝试
        if use_proxy {
            builder = builder.try_proxy_from_env(true);
        }
        let mut tls = native_tls::TlsConnector::builder();
        if !verify_ssl {
            let _ = tls.danger_accept_invalid_certs(true);
            let _ = tls.danger_accept_invalid_hostnames(true);
        }
        let connector = tls
            .build()
            .map_err(|e| RestError(format!("TLS 初始化失败: {e}")))?;
        Ok(builder.tls_connector(Arc::new(connector)).build())
    }
}

use std::sync::Arc;

impl HttpTransport for UreqTransport {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&[u8]>,
        timeout: u64,
        verify_ssl: bool,
        use_proxy: bool,
    ) -> Result<HttpResponse, RestError> {
        let agent = Self::agent(verify_ssl, use_proxy)?;
        let verb = method.to_uppercase();
        trace_rest(&method.to_lowercase(), url);
        let mut request = agent
            .request(&verb, url)
            .timeout(std::time::Duration::from_secs(timeout));
        for (k, v) in headers {
            request = request.set(k, v);
        }
        let response = match body {
            Some(bytes) => request.send_bytes(bytes),
            None => request.call(),
        };
        match response {
            Ok(resp) | Err(ureq::Error::Status(_, resp)) => read_response(resp),
            Err(ureq::Error::Transport(t)) => {
                let reason = t.to_string();
                let mut hint = String::new();
                if reason.to_lowercase().contains("refused") {
                    hint = "\n提示：连接被拒绝，通常是端口不对。缺省 base_url 用的是 8080；\
                            若该环境在 IIS/Apache 后面监听 80，profile.rest.base_url 写成 \
                            'http://<host>/Windchill'（不写端口）或显式写 :80。"
                        .to_string();
                } else if reason.to_lowercase().contains("timed out") {
                    hint = "\n提示：连接超时，检查防火墙 / VPN 是否放行了该端口。".to_string();
                }
                Err(RestError(format!(
                    "HTTP 请求失败 {verb} {url}: {reason}{hint}"
                )))
            }
        }
    }
}

fn read_response(resp: ureq::Response) -> Result<HttpResponse, RestError> {
    let status = resp.status();
    let reason = if resp.status_text().is_empty() {
        default_reason(status)
    } else {
        resp.status_text().to_string()
    };
    let headers: Vec<(String, String)> = resp
        .headers_names()
        .iter()
        .filter_map(|name| resp.header(name).map(|v| (name.clone(), v.to_string())))
        .collect();
    let body = read_body(resp.into_reader(), 64 * 1024 * 1024)?;
    Ok(HttpResponse {
        status,
        reason,
        headers,
        body,
    })
}

fn read_body(reader: impl Read, limit: u64) -> Result<Vec<u8>, RestError> {
    let mut body = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut body)
        .map_err(|e| RestError(format!("读取 HTTP 响应失败: {e}")))?;
    if body.len() as u64 > limit {
        return Err(RestError(format!("HTTP 响应超过 {limit} 字节上限")));
    }
    Ok(body)
}

fn default_reason(status: u16) -> String {
    match status {
        200 => "OK".into(),
        301 => "Moved Permanently".into(),
        302 => "Found".into(),
        400 => "Bad Request".into(),
        401 => "Unauthorized".into(),
        403 => "Forbidden".into(),
        404 => "Not Found".into(),
        500 => "Internal Server Error".into(),
        _ => String::new(),
    }
}

/// 未配置 base_url 时的推导值：http://<host>:<8080>/Windchill。
pub fn default_base_url(profile: &Profile) -> String {
    format!(
        "http://{}:{DEFAULT_SERVLET_PORT}/{DEFAULT_CONTEXT}",
        profile.host
    )
}

/// 从 profile.rest 段解析连接目标（缺省值全部可推导）。
pub fn resolve_target(profile: &Profile) -> Result<RestTarget, RestError> {
    let info = &profile.rest;
    let base_url_raw = str_field(info, "base_url");
    let mut base_url = if base_url_raw.is_empty() {
        default_base_url(profile)
    } else {
        base_url_raw
    };
    if !base_url.to_lowercase().starts_with("http://")
        && !base_url.to_lowercase().starts_with("https://")
    {
        base_url = format!("http://{base_url}");
    }
    let auth = {
        let a = str_field(info, "auth");
        if a.is_empty() {
            "none".to_string()
        } else {
            a.to_lowercase()
        }
    };
    if !matches!(auth.as_str(), "none" | "basic" | "oauth2") {
        return Err(RestError(format!(
            "profile [{}] 的 rest.auth 非法: {auth}（可选 none/basic/oauth2）",
            profile.name
        )));
    }
    let timeout_raw = info.get("timeout").cloned().unwrap_or(Value::Null);
    let timeout = match &timeout_raw {
        Value::Null => DEFAULT_TIMEOUT,
        Value::Number(n) => n.as_u64().unwrap_or(DEFAULT_TIMEOUT),
        Value::String(s) => s.trim().parse().map_err(|_| {
            RestError(format!(
                "profile [{}] 的 rest.timeout 非法: {s}",
                profile.name
            ))
        })?,
        other => {
            return Err(RestError(format!(
                "profile [{}] 的 rest.timeout 非法: {other}",
                profile.name
            )));
        }
    };
    Ok(RestTarget {
        base_url: base_url.trim_end_matches('/').to_string(),
        auth,
        user: str_field(info, "user"),
        client_id: str_field(info, "client_id"),
        client_secret: str_field(info, "client_secret"),
        scope: str_field(info, "scope"),
        verify_ssl: info
            .get("verify_ssl")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        use_proxy: info
            .get("use_proxy")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        timeout,
    })
}

fn str_field(info: &Value, key: &str) -> String {
    match info.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// 取 REST 密码：仅 profile.rest.password（用户提供的明文）。
///
/// oauth2 模式下 client_secret 缺省时回退到同一个密码位。
pub fn resolve_password(profile: &Profile, target: &RestTarget) -> Option<String> {
    if target.auth == "none" {
        return None;
    }
    profile
        .rest
        .get("password")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// 优先用命令行显式密码，否则读 profile.rest.password。
pub fn resolve_password_with_override(
    profile: &Profile,
    target: &RestTarget,
    override_password: Option<&str>,
) -> Option<String> {
    if target.auth == "none" {
        return None;
    }
    override_password
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| resolve_password(profile, target))
}

/// 把 base_url 与请求路径拼成完整 URL。
///
/// - path 为空 → base_url 本身
/// - path 是绝对 URL → 原样返回
/// - 相对路径 → 拼在 base_url 之后
/// - path 已含 base_url 的上下文前缀（如 /Windchill）→ 不重复拼接
pub fn join_url(base_url: &str, path: &str) -> String {
    let base = base_url.trim_end_matches('/').to_string();
    let mut raw = path.trim().to_string();
    if raw.is_empty() || raw == "/" {
        return format!("{base}/");
    }
    let lower = raw.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return raw;
    }
    if !raw.starts_with('/') {
        raw = format!("/{raw}");
    }

    // 提取 origin 与 base_path（^https?://[^/?#]+)([^?#]*)
    let (origin, base_path) = split_origin(&base);
    let base_path = base_path.trim_end_matches('/');
    if !base_path.is_empty() && (raw == base_path || raw.starts_with(&format!("{base_path}/"))) {
        return format!("{origin}{raw}");
    }
    format!("{base}{raw}")
}

fn split_origin(base: &str) -> (String, String) {
    let lower = base.to_lowercase();
    let scheme_len = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        return (base.to_string(), String::new());
    };
    let rest = &base[scheme_len..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let origin = format!("{}{}", &base[..scheme_len], &rest[..end]);
    let base_path = &rest[end..];
    (origin, base_path.to_string())
}

/// percent-encode（对齐 urllib quote_plus：空格 → '+'）。
fn encode_plus(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// percent-decode（'+' 还原为空格）。
fn decode_plus(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() + 1 && i + 2 < bytes.len() + 1 => {
                if i + 2 < bytes.len() {
                    let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                    if let Ok(v) = u8::from_str_radix(hex, 16) {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                }
                out.push(b'%');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 把 query 参数编码成 query string；bool → true/false，None 跳过，list 展开。
pub fn build_query(pairs: &[(String, Value)]) -> String {
    let mut flat: Vec<(String, String)> = Vec::new();
    for (k, v) in pairs {
        match v {
            Value::Null => continue,
            Value::Bool(b) => flat.push((k.clone(), if *b { "true" } else { "false" }.to_string())),
            Value::Array(items) => {
                for item in items {
                    if !item.is_null() {
                        flat.push((k.clone(), value_to_string(item)));
                    }
                }
            }
            other => flat.push((k.clone(), value_to_string(other))),
        }
    }
    flat.iter()
        .map(|(k, v)| format!("{}={}", encode_plus(k), encode_plus(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// 解析 k=v 形式的 query/form/header 键值对（后写覆盖先写，保持顺序）。
pub fn parse_kv_pairs(items: &[String]) -> Result<BTreeMap<String, String>, RestError> {
    let mut out = BTreeMap::new();
    for item in items {
        match item.split_once('=') {
            Some((key, value)) if !key.trim().is_empty() => {
                out.insert(key.trim().to_string(), value.to_string());
            }
            _ => {
                return Err(RestError(format!("参数格式应为 key=value，收到: {item}")));
            }
        }
    }
    Ok(out)
}

/// OAuth2 password grant 的表单体（RFC 6749 §4.3）。
pub fn token_request_body(target: &RestTarget, password: &str) -> Vec<u8> {
    let mut form: Vec<(String, String)> = vec![
        ("grant_type".into(), "password".into()),
        ("client_id".into(), target.client_id.clone()),
        ("username".into(), target.user.clone()),
        ("password".into(), password.to_string()),
    ];
    let secret = if target.client_secret.is_empty() {
        password
    } else {
        &target.client_secret
    };
    if !secret.is_empty() {
        form.push(("client_secret".into(), secret.to_string()));
    }
    if !target.scope.is_empty() {
        form.push(("scope".into(), target.scope.clone()));
    }
    form.iter()
        .map(|(k, v)| format!("{}={}", encode_plus(k), encode_plus(v)))
        .collect::<Vec<_>>()
        .join("&")
        .into_bytes()
}

/// 解析 token 端点响应；同时兼容 JSON 与 form-encoded 两种返回。
pub fn parse_token_body(body: &[u8]) -> Result<BTreeMap<String, String>, RestError> {
    let text = decode_output(body).trim().to_string();
    if text.is_empty() {
        return Err(RestError("token 端点返回空响应".into()));
    }
    if let Ok(data) = serde_json::from_str::<Value>(&text) {
        if let Value::Object(map) = data {
            let out = map
                .into_iter()
                .map(|(k, v)| (k, value_to_string(&v)))
                .collect();
            return Ok(out);
        }
        return Err(RestError(format!(
            "token 响应不是对象: {}",
            truncate_chars(&text, 200)
        )));
    }
    // form-encoded
    let pairs: Vec<(String, String)> = text
        .split('&')
        .filter(|s| !s.is_empty())
        .map(|part| match part.split_once('=') {
            Some((k, v)) => (decode_plus(k), decode_plus(v)),
            None => (decode_plus(part), String::new()),
        })
        .collect();
    if pairs.is_empty() {
        return Err(RestError(format!(
            "无法解析 token 响应: {}",
            truncate_chars(&text, 200)
        )));
    }
    Ok(pairs.into_iter().collect())
}

/// 用 password grant 换 access_token，返回 (token 原文, 原始响应字段)。
pub fn obtain_token(
    transport: &dyn HttpTransport,
    target: &RestTarget,
    password: &str,
) -> Result<(String, BTreeMap<String, String>), RestError> {
    if target.client_id.is_empty() {
        return Err(RestError(
            "profile 缺少 rest.client_id：oauth2 需要在 Windchill 管理端注册\
             「可信应用」拿到 client id（也可用 rest.auth: basic 走 Basic 认证）"
                .into(),
        ));
    }
    let url = join_url(&target.base_url, TOKEN_PATH);
    let resp = transport.send(
        "POST",
        &url,
        &[
            (
                "Content-Type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            ),
            ("Accept".to_string(), "application/json".to_string()),
        ],
        Some(&token_request_body(target, password)),
        target.timeout,
        target.verify_ssl,
        target.use_proxy,
    )?;
    let data = parse_token_body(&resp.body)?;
    if !resp.ok() {
        let detail = data
            .get("error_description")
            .or_else(|| data.get("error"))
            .cloned()
            .unwrap_or_else(|| decode_output(&resp.body).chars().take(300).collect());
        return Err(RestError(format!(
            "取 token 失败（HTTP {}）: {detail}",
            resp.status
        )));
    }
    let Some(token) = data.get("access_token") else {
        let mut keys: Vec<&String> = data.keys().collect();
        keys.sort();
        return Err(RestError(format!(
            "token 响应中没有 access_token: {keys:?}"
        )));
    };
    Ok((token.clone(), data))
}

/// 换一次 token 并返回脱敏摘要（含 expires_in），失败抛 RestError。
pub fn fetch_token(
    transport: &dyn HttpTransport,
    target: &RestTarget,
    password: &str,
) -> Result<Value, RestError> {
    let (token, data) = obtain_token(transport, target, password)?;
    Ok(json!({
        "token_type": data.get("token_type").cloned().unwrap_or_else(|| "bearer".into()),
        "expires_in": data.get("expires_in").cloned().unwrap_or_default(),
        "scope": data.get("scope").cloned().or_else(|| if target.scope.is_empty() { None } else { Some(target.scope.clone()) }),
        "token_preview": token_preview(&token),
    }))
}

/// token 只给头尾片段，避免把凭据写进日志。
///
/// 按字符而非字节切分，token 含非 ASCII 字符时不会在边界处 panic。
pub fn token_preview(token: &str) -> String {
    let chars: Vec<char> = token.chars().collect();
    if chars.len() <= 12 {
        return "***".to_string();
    }
    let head: String = chars[..6].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}...{tail}")
}

/// 按 Content-Type 解码响应体，返回 (parsed, kind)。
///
/// kind: json / form / text / empty。超长文本截断并置 truncated 标记。
pub fn decode_body(resp: &HttpResponse, max_text: usize) -> (Value, &'static str, bool) {
    if resp.body.is_empty() {
        return (Value::Null, "empty", false);
    }
    let ctype = resp
        .header("Content-Type")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let mut text = decode_output(&resp.body);
    let cutoff = text.char_indices().nth(max_text);
    let truncated = cutoff.is_some();
    if let Some((offset, _)) = cutoff {
        text.truncate(offset);
    }

    let starts_json = text.trim_start().starts_with('{') || text.trim_start().starts_with('[');
    if (ctype.ends_with("json") || starts_json)
        && let Ok(v) = serde_json::from_str::<Value>(&text)
    {
        return (v, "json", truncated);
    }
    if ctype == "application/x-www-form-urlencoded" {
        let pairs: Vec<(String, String)> = text
            .split('&')
            .filter(|s| !s.is_empty())
            .map(|part| match part.split_once('=') {
                Some((k, v)) => (decode_plus(k), decode_plus(v)),
                None => (decode_plus(part), String::new()),
            })
            .collect();
        if !pairs.is_empty() {
            let map: serde_json::Map<String, Value> = pairs
                .into_iter()
                .map(|(k, v)| (k, Value::String(v)))
                .collect();
            return (Value::Object(map), "form", truncated);
        }
    }
    (Value::String(text), "text", truncated)
}

/// 组装请求头：Accept + 认证头 + 调用方附加头。
///
/// oauth2 走 Bearer token；basic 走 Basic 头（需要 target.user + password）。
pub fn build_headers(
    target: &RestTarget,
    extra: &BTreeMap<String, String>,
    password: Option<&str>,
    token: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = vec![("Accept".to_string(), "application/json".to_string())];
    if let Some(token) = token {
        headers.push(("Authorization".into(), format!("Bearer {token}")));
    } else if target.auth == "basic"
        && !target.user.is_empty()
        && password.is_some_and(|p| !p.is_empty())
    {
        headers.push((
            "Authorization".into(),
            basic_auth_header(&target.user, password.unwrap_or("")),
        ));
    }
    for (k, v) in extra {
        headers.push((k.clone(), v.clone()));
    }
    headers
}

pub fn basic_auth_header(user: &str, password: &str) -> String {
    use base64::Engine;
    let raw = format!("{user}:{password}");
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(raw.as_bytes())
    )
}

/// 把 --data / --form 归一成 (body, content-type)。
pub fn encode_body(
    data: Option<&[u8]>,
    form: Option<&BTreeMap<String, String>>,
    content_type: Option<&str>,
) -> (Option<Vec<u8>>, Option<String>) {
    if let Some(form) = form {
        let encoded = form
            .iter()
            .map(|(k, v)| format!("{}={}", encode_plus(k), encode_plus(v)))
            .collect::<Vec<_>>()
            .join("&");
        return (
            Some(encoded.into_bytes()),
            Some(
                content_type
                    .map(str::to_string)
                    .unwrap_or_else(|| "application/x-www-form-urlencoded".to_string()),
            ),
        );
    }
    match data {
        None => (None, content_type.map(str::to_string)),
        Some(bytes) => (
            Some(bytes.to_vec()),
            Some(
                content_type
                    .map(str::to_string)
                    .unwrap_or_else(|| "application/json".to_string()),
            ),
        ),
    }
}

/// 发一次 REST 请求，返回结构化结果。
///
/// 不抛错：非 2xx 一律带 status/body 返回，由调用方决定退出码。
#[allow(clippy::too_many_arguments)]
pub fn request(
    transport: &dyn HttpTransport,
    profile: &Profile,
    method: &str,
    path: &str,
    query: &BTreeMap<String, Value>,
    headers: &BTreeMap<String, String>,
    data: Option<Vec<u8>>,
    form: Option<&BTreeMap<String, String>>,
    content_type: Option<&str>,
    timeout: Option<u64>,
) -> Result<Value, RestError> {
    request_inner(
        transport,
        profile,
        method,
        path,
        query,
        headers,
        data,
        form,
        content_type,
        timeout,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn request_inner(
    transport: &dyn HttpTransport,
    profile: &Profile,
    method: &str,
    path: &str,
    query: &BTreeMap<String, Value>,
    headers: &BTreeMap<String, String>,
    data: Option<Vec<u8>>,
    form: Option<&BTreeMap<String, String>>,
    content_type: Option<&str>,
    timeout: Option<u64>,
    output: Option<&std::path::Path>,
) -> Result<Value, RestError> {
    let target = resolve_target(profile)?;
    let verb: String = if method.trim().is_empty() {
        "GET".into()
    } else {
        method.trim().to_uppercase()
    };
    // 在获取 OAuth 令牌之前检查目标，避免把凭据或请求体发送到其他站点。
    let mut url = join_url(&target.base_url, path);
    let base =
        url::Url::parse(&target.base_url).map_err(|_| RestError("无效的 REST base_url".into()))?;
    let dest = url::Url::parse(&url).map_err(|_| RestError("无效的 REST 请求地址".into()))?;
    if base.origin() != dest.origin() || !dest.username().is_empty() || dest.password().is_some() {
        return Err(RestError(
            "REST 请求必须与 base_url 同源，且 URL 不得包含凭据".into(),
        ));
    }
    let password = resolve_password(profile, &target);

    let mut token: Option<String> = None;
    let mut token_info: Option<Value> = None;
    if target.auth == "basic" || target.auth == "oauth2" {
        if target.user.is_empty() {
            return Err(RestError(format!(
                "rest.auth={} 需要 profile.rest.user（Windchill 用户名）",
                target.auth
            )));
        }
        if password.is_none() {
            return Err(RestError(format!(
                "取不到 profile [{}] 的 REST 密码：请在本地 config.yaml 中填写 rest.password（用户 {}）",
                profile.name, target.user
            )));
        }
    }
    if target.auth == "oauth2" {
        let (tok, raw) = obtain_token(transport, &target, password.as_deref().unwrap_or(""))?;
        token_info = Some(json!({
            "token_type": raw.get("token_type").cloned().unwrap_or_else(|| "bearer".into()),
            "expires_in": raw.get("expires_in").cloned().unwrap_or_default(),
            "scope": raw.get("scope").cloned().or_else(|| if target.scope.is_empty() { None } else { Some(target.scope.clone()) }),
            "token_preview": token_preview(&tok),
        }));
        token = Some(tok);
    }

    let (body, ctype) = encode_body(data.as_deref(), form, content_type);
    let qs = build_query(
        &query
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<Vec<_>>(),
    );
    if !qs.is_empty() {
        url.push_str(if url.contains('?') { "&" } else { "?" });
        url.push_str(&qs);
    }

    let mut req_headers = build_headers(&target, headers, password.as_deref(), token.as_deref());
    if let Some(ct) = ctype {
        req_headers.push(("Content-Type".into(), ct));
    }

    let resp = transport.send(
        &verb,
        &url,
        &req_headers,
        body.as_deref(),
        timeout.unwrap_or(target.timeout),
        target.verify_ssl,
        target.use_proxy,
    )?;
    let (parsed, kind, truncated) = decode_body(&resp, 200_000);
    let mut result = Map::new();
    result.insert("profile".into(), json!(profile.name));
    result.insert("method".into(), json!(verb));
    result.insert("url".into(), json!(url));
    result.insert("status".into(), json!(resp.status));
    result.insert("reason".into(), json!(resp.reason));
    result.insert(
        "content_type".into(),
        json!(if resp.header("Content-Type").is_empty() {
            Value::Null
        } else {
            json!(resp.header("Content-Type"))
        }),
    );
    result.insert("body_kind".into(), json!(kind));
    if let Some(dest) = output {
        crate::local_file::replace(dest, &resp.body)
            .map_err(|e| RestError(format!("写响应文件失败 {}: {e}", dest.display())))?;
        result.insert("body".into(), Value::Null);
        result.insert("body_saved_to".into(), json!(dest.to_string_lossy()));
    } else {
        if truncated {
            result.insert("truncated".into(), Value::Bool(true));
        }
        result.insert("body".into(), parsed);
    }
    result.insert("ok".into(), json!(resp.ok()));
    result.insert("auth".into(), json!(target.auth));
    if let Some(info) = token_info {
        result.insert("token".into(), info);
    }
    let interesting: Vec<(String, String)> = resp
        .headers
        .iter()
        .filter(|(k, _)| {
            matches!(
                k.to_lowercase().as_str(),
                "www-authenticate" | "location" | "retry-after"
            )
        })
        .cloned()
        .collect();
    if !interesting.is_empty() {
        let map: Map<String, Value> = interesting
            .into_iter()
            .map(|(k, v)| (k, Value::String(v)))
            .collect();
        result.insert("response_headers".into(), Value::Object(map));
    }
    Ok(Value::Object(result))
}

/// 探测 REST 端点可达性与认证状态（不要求路径存在）。
pub fn ping(transport: &dyn HttpTransport, profile: &Profile) -> Result<Value, RestError> {
    let target = resolve_target(profile)?;
    let mut out = Map::new();
    out.insert("profile".into(), json!(profile.name));
    out.insert("host".into(), json!(profile.host));
    out.insert("target".into(), target.to_json());
    let password = resolve_password(profile, &target);
    out.insert(
        "password_source".into(),
        json!(password_source(profile, &target, password.as_deref())),
    );

    if target.auth == "none" {
        out.insert("authenticated".into(), Value::Null);
        out.insert(
            "hint".into(),
            json!("rest.auth=none：不发送认证头，仅验证端点可达"),
        );
    } else if password.is_none() {
        out.insert("authenticated".into(), json!(false));
        out.insert("ok".into(), json!(false));
        out.insert(
            "hint".into(),
            json!(format!(
                "取不到 REST 密码：请在本地 config.yaml 中填写 rest.password（用户 {}）",
                if target.user.is_empty() {
                    "<user>"
                } else {
                    &target.user
                }
            )),
        );
        return Ok(Value::Object(out));
    } else {
        out.insert("authenticated".into(), Value::Null);
    }

    // oauth2 直接走一遍 token 流程——ping 的意义就是验证凭据真的能用
    if target.auth == "oauth2" {
        match obtain_token(transport, &target, password.as_deref().unwrap_or("")) {
            Err(e) => {
                out.insert("ok".into(), json!(false));
                out.insert("reachable".into(), Value::Null);
                out.insert("authenticated".into(), json!(false));
                out.insert("error".into(), json!(e.0));
                return Ok(Value::Object(out));
            }
            Ok((token, raw)) => {
                out.insert("reachable".into(), json!(true));
                out.insert("authenticated".into(), json!(true));
                out.insert(
                    "token".into(),
                    json!({
                        "token_type": raw.get("token_type").cloned().unwrap_or_else(|| "bearer".into()),
                        "expires_in": raw.get("expires_in").cloned().unwrap_or_default(),
                        "scope": raw.get("scope").cloned().or_else(|| if target.scope.is_empty() { None } else { Some(target.scope.clone()) }),
                        "token_preview": token_preview(&token),
                    }),
                );
                out.insert("ok".into(), json!(true));
                return Ok(Value::Object(out));
            }
        }
    }

    let url = join_url(&target.base_url, "/");
    let resp = transport.send(
        "GET",
        &url,
        &build_headers(&target, &BTreeMap::new(), password.as_deref(), None),
        None,
        target.timeout,
        target.verify_ssl,
        target.use_proxy,
    );
    let resp = match resp {
        Ok(r) => r,
        Err(e) => {
            out.insert("ok".into(), json!(false));
            out.insert("reachable".into(), json!(false));
            out.insert("error".into(), json!(e.0));
            return Ok(Value::Object(out));
        }
    };

    out.insert("reachable".into(), json!(true));
    out.insert("status".into(), json!(resp.status));
    out.insert("reason".into(), json!(resp.reason));
    out.insert(
        "ok".into(),
        json!(resp.status < 500 && resp.status != 401 && resp.status != 403),
    );
    if resp.status == 401 || resp.status == 403 {
        out.insert("authenticated".into(), json!(false));
        out.insert(
            "hint".into(),
            json!(format!(
                "认证被拒（HTTP {}）：核对 rest.user / 密码，oauth2 还需核对 rest.client_id 与可信应用是否授权了该 scope",
                resp.status
            )),
        );
    } else if resp.status == 404 {
        out.insert("authenticated".into(), json!(true));
        out.insert(
            "hint".into(),
            json!("端点可达但 / 返回 404：base_url 的上下文路径可能不是 /Windchill"),
        );
    } else if resp.status >= 500 {
        out.insert(
            "hint".into(),
            json!("端点可达但返回 5xx：看 Servlet Engine 日志（wc logs tail tomcat）"),
        );
    } else {
        out.insert("authenticated".into(), json!(true));
    }
    Ok(Value::Object(out))
}

/// 凭据来源标记：none / missing / profile / override / unknown。
fn password_source(profile: &Profile, target: &RestTarget, password: Option<&str>) -> &'static str {
    if target.auth == "none" {
        return "none";
    }
    if password.is_none() {
        return "missing";
    }
    if profile
        .rest
        .get("password")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
    {
        return "profile";
    }
    "unknown"
}

#[cfg(test)]
mod response_tests {
    use super::*;

    #[test]
    fn multibyte_token_text_does_not_panic() {
        // 中文非法响应：旧实现按字节切 200 会 panic
        let body = format!("\"{}\"", "错".repeat(200));
        let err = parse_token_body(body.as_bytes()).unwrap_err();
        assert!(err.0.starts_with("token 响应不是对象:"));

        // token 含多字节字符时按字符切首 6 / 尾 4
        let zh = "错".repeat(20);
        assert_eq!(
            token_preview(&zh),
            format!("{}...{}", "错".repeat(6), "错".repeat(4))
        );
        // ≤ 12 字符整体打码
        assert_eq!(token_preview("short"), "***");
        assert_eq!(token_preview(&"错".repeat(12)), "***");
    }

    #[test]
    fn response_read_failure_and_overflow_are_errors() {
        assert_eq!(read_body(&b"abc"[..], 3).unwrap(), b"abc");
        assert!(read_body(&b"abcd"[..], 3).is_err());
        let broken = std::io::repeat(0).take(1).chain(Broken);
        assert!(read_body(broken, 5).unwrap_err().0.contains("reset"));
    }

    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("reset"))
        }
    }

    struct Reply(Vec<u8>);
    impl HttpTransport for Reply {
        fn send(
            &self,
            _: &str,
            _: &str,
            _: &[(String, String)],
            _: Option<&[u8]>,
            _: u64,
            _: bool,
            _: bool,
        ) -> Result<HttpResponse, RestError> {
            Ok(HttpResponse {
                status: 200,
                reason: "OK".into(),
                headers: vec![],
                body: self.0.clone(),
            })
        }
    }

    #[test]
    fn file_output_preserves_bytes_beyond_preview() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("result");
        let p = Profile {
            host: "dev".into(),
            ..Default::default()
        };
        let reply = Reply(vec![0xff; 200_001]);
        let run = |out| {
            request_inner(
                &reply,
                &p,
                "GET",
                "/",
                &BTreeMap::new(),
                &BTreeMap::new(),
                None,
                None,
                None,
                None,
                out,
            )
            .unwrap()
        };
        let result = run(Some(&dest));
        assert!(result["body"].is_null());
        assert_eq!(std::fs::read(&dest).unwrap(), reply.0);
        assert_eq!(run(None)["truncated"], true);
    }
}
