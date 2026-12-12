//! `wc rest`：Windchill REST 通道（HTTP）。

use std::io::Read;

use clap::Subcommand;
use serde_json::{Value, json};
use std::collections::BTreeMap;

use crate::error::{WcError, WcResult};
use crate::guard;
use crate::output;
use crate::rest::{self, UreqTransport};
use crate::session;

fn transport() -> UreqTransport {
    UreqTransport
}

fn rest_error(e: rest::RestError, extra: &[(&str, Value)]) -> WcError {
    let mut err = WcError::msg(e.0);
    for (k, v) in extra {
        err = err.with_extra(k, v.clone());
    }
    err
}

/// `wc rest ping` 核心。
pub fn ping_payload(profile: Option<&str>) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    let result =
        rest::ping(&transport(), &p).map_err(|e| rest_error(e, &[("profile", json!(p.name))]))?;
    let ok = result.get("ok").and_then(Value::as_bool).unwrap_or(false);
    Ok((result, ok))
}

/// `wc rest token` 核心。
pub fn token_payload(profile: Option<&str>) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    let target = rest::resolve_target(&p)?;
    if target.auth != "oauth2" {
        return Ok((
            json!({
                "profile": p.name,
                "auth": target.auth,
                "checked": false,
                "hint": "rest.auth 不是 oauth2，无需换 token；用 `wc rest ping` 验证端点与凭据",
            }),
            true,
        ));
    }
    let password = rest::resolve_password(&p, &target).ok_or_else(|| {
        WcError::msg(format!(
            "取不到 profile [{}] 的 REST 密码：请向用户索要后执行 `wc profile set --rest-password <明文>`（用户 {}）",
            p.name,
            if target.user.is_empty() { "<user>" } else { &target.user }
        ))
        .with_code(2)
        .with_extra("profile", &p.name)
    })?;
    let summary = rest::fetch_token(&transport(), &target, &password)
        .map_err(|e| rest_error(e, &[("profile", json!(p.name))]))?;
    Ok((
        json!({
            "profile": p.name,
            "auth": "oauth2",
            "checked": true,
            "client_id": target.client_id,
            "token": summary,
        }),
        true,
    ))
}

/// `wc rest request` 核心。
#[allow(clippy::too_many_arguments)]
pub fn request_payload(
    method: &str,
    path: &str,
    query: &[String],
    header: &[String],
    data: Option<Vec<u8>>,
    form: &[String],
    in_file: Option<&str>,
    content_type: Option<&str>,
    out_file: Option<&str>,
    timeout: Option<u64>,
    yes: bool,
    force: bool,
    profile: Option<&str>,
) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    let verb = method.trim().to_uppercase();
    if !data.is_none() && !form.is_empty() {
        return Err(WcError::msg("--data 与 --form 不能同时使用").with_code(2));
    }
    if !data.is_none() && in_file.is_some() {
        return Err(WcError::msg("--data 与 --in-file 不能同时使用").with_code(2));
    }

    // 请求体：--data 优先，其次 --in-file（- 表示 stdin）
    let mut body: Option<Vec<u8>> = data;
    if let Some(in_path) = in_file {
        let bytes = if in_path == "-" {
            let mut buf = Vec::new();
            std::io::stdin()
                .read_to_end(&mut buf)
                .map_err(|e| WcError::msg(format!("读取 stdin 失败: {e}")))?;
            buf
        } else {
            let src = crate::fs::resolve_lexical(std::path::Path::new(in_path));
            if !src.is_file() {
                return Err(
                    WcError::msg(format!("本地请求体文件不存在: {}", src.display())).with_code(2),
                );
            }
            std::fs::read(&src).map_err(|e| WcError::msg(format!("读取请求体文件失败: {e}")))?
        };
        body = Some(bytes);
    }

    if !rest::SAFE_METHODS.contains(&verb.as_str()) {
        guard::require_write_confirm(
            &format!("rest request {verb} {path}"),
            p.protected,
            &p.name,
            yes,
            force,
        )?;
    }

    let query_map = rest::parse_kv_pairs(query)
        .map_err(|e| rest_error(e, &[]))?
        .into_iter()
        .map(|(k, v)| (k, Value::String(v)))
        .collect::<BTreeMap<_, _>>();
    let header_map = rest::parse_kv_pairs(header).map_err(|e| rest_error(e, &[]))?;
    let form_map = if form.is_empty() {
        None
    } else {
        Some(rest::parse_kv_pairs(form).map_err(|e| rest_error(e, &[]))?)
    };

    let dest = out_file.map(|path| crate::fs::resolve_lexical(std::path::Path::new(path)));
    let result = rest::request_inner(
        &transport(),
        &p,
        &verb,
        path,
        &query_map,
        &header_map,
        body,
        form_map.as_ref(),
        content_type,
        timeout,
        dest.as_deref(),
    )
    .map_err(|e| {
        rest_error(
            e,
            &[
                ("profile", json!(p.name)),
                ("method", json!(verb)),
                ("path", json!(path)),
            ],
        )
    })?;

    let ok = result.get("ok").and_then(Value::as_bool).unwrap_or(false);
    Ok((result, ok))
}

/// `wc rest` 子命令。
#[allow(clippy::large_enum_variant)] // Request 参数面是 CLI 一次性使用
#[derive(Subcommand, Debug)]
pub enum RestCmd {
    /// 探测 REST 端点可达性与认证状态（oauth2 会真跑一遍 token 流程）
    Ping {
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 校验 REST 凭据：basic 探测端点，oauth2 换一次 token（只输出脱敏摘要）
    Token {
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 发一次 REST 请求（GET/HEAD 等安全方法免确认，写方法需 --yes）
    Request {
        /// HTTP 方法: GET / POST / PUT / PATCH / DELETE ...
        method: String,
        /// 请求路径（相对 base_url，也可写同源完整 URL，不自动跟随重定向）
        path: String,
        /// query 参数 k=v（可重复）
        #[arg(short = 'q', long)]
        query: Vec<String>,
        /// 附加请求头 K=V（可重复）
        #[arg(short = 'H', long)]
        header: Vec<String>,
        /// JSON 请求体（字符串原样发送）
        #[arg(short = 'd', long)]
        data: Option<String>,
        /// 表单字段 k=v（可重复），与 --data 互斥
        #[arg(long)]
        form: Vec<String>,
        /// 从本地文件读请求体（- 表示 stdin）
        #[arg(long)]
        in_file: Option<String>,
        /// 显式指定 Content-Type（默认按 --data/--form 推断）
        #[arg(long)]
        content_type: Option<String>,
        /// 响应体写入本地文件而不是 stdout
        #[arg(short = 'o', long)]
        out: Option<String>,
        /// 超时秒数（默认取 rest.timeout）
        #[arg(long)]
        timeout: Option<u64>,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
}

impl RestCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        let emit_pair = |payload: Value, ok: bool, pretty: bool| -> WcResult<crate::cli::Outcome> {
            if ok {
                Ok(crate::cli::Outcome::Emit(payload, pretty))
            } else {
                output::emit(&payload, pretty);
                Err(WcError::exit(1))
            }
        };
        match self {
            RestCmd::Ping { profile, pretty } => {
                let (payload, ok) = ping_payload(profile.as_deref())?;
                emit_pair(payload, ok, *pretty)
            }
            RestCmd::Token { profile, pretty } => {
                let (payload, _ok) = token_payload(profile.as_deref())?;
                Ok(crate::cli::Outcome::Emit(payload, *pretty))
            }
            RestCmd::Request {
                method,
                path,
                query,
                header,
                data,
                form,
                in_file,
                content_type,
                out,
                timeout,
                yes,
                force,
                profile,
                pretty,
            } => {
                let (payload, ok) = request_payload(
                    method,
                    path,
                    query,
                    header,
                    data.as_ref().map(|s| s.as_bytes().to_vec()),
                    form,
                    in_file.as_deref(),
                    content_type.as_deref(),
                    out.as_deref(),
                    *timeout,
                    *yes,
                    *force,
                    profile.as_deref(),
                )?;
                emit_pair(payload, ok, *pretty)
            }
        }
    }
}
