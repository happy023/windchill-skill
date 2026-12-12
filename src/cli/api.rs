//! `wc api` / `wc test` / `wc helper`：服务端 helper 功能通道。

use clap::Subcommand;
use serde_json::{Value, json};

use crate::credentials;
use crate::error::{WcError, WcResult};
use crate::guard;
use crate::helper;
use crate::output;
use crate::remote;
use crate::session;

fn helper_error(e: helper::HelperError) -> WcError {
    WcError::msg(e.0)
}

/// api call / invoke / test run 的统一输出负载：{ok, result|output, error}。
fn helper_result_payload(
    p: &crate::config::Profile,
    action: &str,
    r: &Value,
    key: &str,
    as_user: Option<&str>,
) -> (Value, bool) {
    let payload = &r["payload"];
    let ok = r["ok"].as_bool().unwrap_or(false);
    if ok {
        let value = if payload.is_object() {
            payload.get(key).cloned().unwrap_or(Value::Null)
        } else {
            payload.clone()
        };
        let mut data = serde_json::Map::new();
        data.insert("profile".into(), json!(p.name));
        data.insert("ok".into(), json!(true));
        data.insert("action".into(), json!(action));
        data.insert(key.into(), value);
        data.insert("helper".into(), r["deploy"]["status"].clone());
        if let Some(user) = as_user {
            data.insert("as".into(), json!(user));
        }
        (Value::Object(data), true)
    } else {
        let error = if payload.is_object() {
            payload.get("error").cloned().unwrap_or(Value::Null)
        } else {
            payload.clone()
        };
        let mut data = serde_json::Map::new();
        data.insert("profile".into(), json!(p.name));
        data.insert("ok".into(), json!(false));
        data.insert("action".into(), json!(action));
        data.insert("error".into(), error);
        data.insert(
            "trace".into(),
            if payload.is_object() {
                payload.get("trace").cloned().unwrap_or(Value::Null)
            } else {
                Value::Null
            },
        );
        if let Some(user) = as_user {
            data.insert("as".into(), json!(user));
        }
        (Value::Object(data), false)
    }
}

fn resolve_as_password(as_user: &str, password: Option<&str>) -> WcResult<String> {
    credentials::require_as_password(as_user, password)
}

fn parse_args_json(args: Option<&str>) -> WcResult<String> {
    let args_json = args.unwrap_or("[]");
    match serde_json::from_str::<Value>(args_json) {
        Ok(v) if v.is_array() => Ok(args_json.to_string()),
        Ok(_) => Err(WcError::msg("--args 必须是 JSON 数组")
            .with_code(2)
            .with_extra("args", args_json)),
        Err(e) => Err(WcError::msg(format!("--args 不是合法 JSON: {e}"))
            .with_code(2)
            .with_extra("args", args_json)),
    }
}

/// `wc api call` 核心：调用任意 public static 方法（需 --yes）。
#[allow(clippy::too_many_arguments)]
pub fn api_call_payload(
    target: &str,
    args: Option<&str>,
    as_user: Option<&str>,
    password: Option<&str>,
    local: bool,
    timeout: u64,
    yes: bool,
    force: bool,
    profile: Option<&str>,
) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    guard::require_write_confirm(
        &format!(
            "api call {target}{}",
            as_user.map(|u| format!(" --as {u}")).unwrap_or_default()
        ),
        p.protected,
        &p.name,
        yes,
        force,
    )?;
    let args_json = parse_args_json(args)?;
    let password = match as_user {
        Some(user) => Some(resolve_as_password(user, password)?),
        None => None,
    };
    let channel = session::open_channel(&p)?;
    let r = helper::invoke(
        channel.as_ref(),
        &p.os,
        &p.wt_home,
        &["call", target, &args_json],
        &p,
        local,
        timeout,
        as_user,
        password.as_deref(),
    );
    channel.close();
    let r = r.map_err(helper_error)?;
    Ok(helper_result_payload(
        &p,
        &format!("api call {target}"),
        &r,
        "result",
        as_user,
    ))
}

/// `wc api invoke` 核心：经 public 字段链调用实例方法（需 --yes）。
#[allow(clippy::too_many_arguments)]
pub fn api_invoke_payload(
    target: &str,
    args: Option<&str>,
    as_user: Option<&str>,
    password: Option<&str>,
    local: bool,
    timeout: u64,
    yes: bool,
    force: bool,
    profile: Option<&str>,
) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    guard::require_write_confirm(
        &format!(
            "api invoke {target}{}",
            as_user.map(|u| format!(" --as {u}")).unwrap_or_default()
        ),
        p.protected,
        &p.name,
        yes,
        force,
    )?;
    let args_json = parse_args_json(args)?;
    let password = match as_user {
        Some(user) => Some(resolve_as_password(user, password)?),
        None => None,
    };
    let channel = session::open_channel(&p)?;
    let r = helper::invoke(
        channel.as_ref(),
        &p.os,
        &p.wt_home,
        &["invoke", target, &args_json],
        &p,
        local,
        timeout,
        as_user,
        password.as_deref(),
    );
    channel.close();
    let r = r.map_err(helper_error)?;
    Ok(helper_result_payload(
        &p,
        &format!("api invoke {target}"),
        &r,
        "result",
        as_user,
    ))
}

/// `wc api describe` 核心：列出类的 public 方法/字段签名（只读）。
pub fn api_describe_payload(
    class_name: &str,
    local: bool,
    timeout: u64,
    profile: Option<&str>,
) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    let channel = session::open_channel(&p)?;
    let r = helper::invoke(
        channel.as_ref(),
        &p.os,
        &p.wt_home,
        &["describe", class_name],
        &p,
        local,
        timeout,
        None,
        None,
    );
    channel.close();
    let r = r.map_err(helper_error)?;
    let payload = &r["payload"];
    if r["ok"].as_bool() != Some(true) {
        let error = if payload.is_object() {
            payload.get("error").cloned().unwrap_or(Value::Null)
        } else {
            payload.clone()
        };
        return Ok((
            json!({
                "profile": p.name,
                "ok": false,
                "action": format!("api describe {class_name}"),
                "error": error,
                "trace": if payload.is_object() { payload.get("trace").cloned().unwrap_or(Value::Null) } else { Value::Null },
            }),
            false,
        ));
    }
    Ok((
        json!({
            "profile": p.name,
            "ok": true,
            "action": format!("api describe {class_name}"),
            "class": if payload.is_object() { payload.get("class").cloned().unwrap_or(json!(class_name)) } else { json!(class_name) },
            "methods": if payload.is_object() { payload.get("methods").cloned().unwrap_or(json!([])) } else { json!([]) },
            "fields": if payload.is_object() { payload.get("fields").cloned().unwrap_or(json!([])) } else { json!([]) },
            "helper": r["deploy"]["status"],
        }),
        true,
    ))
}

/// `wc test run` 核心：执行类的 main 方法（需 --yes）。
#[allow(clippy::too_many_arguments)]
pub fn test_run_payload(
    class_name: &str,
    main_args: &[String],
    as_user: Option<&str>,
    password: Option<&str>,
    local: bool,
    timeout: u64,
    yes: bool,
    force: bool,
    profile: Option<&str>,
) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    guard::require_write_confirm(
        &format!(
            "test run {class_name}{}",
            as_user.map(|u| format!(" --as {u}")).unwrap_or_default()
        ),
        p.protected,
        &p.name,
        yes,
        force,
    )?;
    let password = match as_user {
        Some(user) => Some(resolve_as_password(user, password)?),
        None => None,
    };
    let mut helper_args = vec!["run".to_string(), class_name.to_string()];
    helper_args.extend(main_args.iter().cloned());
    let arg_refs: Vec<&str> = helper_args.iter().map(String::as_str).collect();
    let channel = session::open_channel(&p)?;
    let r = helper::invoke(
        channel.as_ref(),
        &p.os,
        &p.wt_home,
        &arg_refs,
        &p,
        local,
        timeout,
        as_user,
        password.as_deref(),
    );
    channel.close();
    let r = r.map_err(helper_error)?;
    Ok(helper_result_payload(
        &p,
        &format!("test run {class_name}"),
        &r,
        "output",
        as_user,
    ))
}

/// `wc helper status` 核心：远端 helper 部署状态 + ping 自检。
pub fn helper_status_payload(local: bool, profile: Option<&str>) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    let local_ver = helper::local_version();
    let channel = session::open_channel(&p)?;
    let remote_ver = helper::read_remote_version(channel.as_ref(), &p.os, &p.wt_home);
    let mut ping_payload: Option<Value> = None;
    let mut ping_error: Option<String> = None;
    if remote_ver.is_some() {
        match helper::ping(
            channel.as_ref(),
            &p.os,
            &p.wt_home,
            &p,
            local,
            helper::PING_TIMEOUT,
        ) {
            Ok(payload) => ping_payload = Some(payload),
            Err(e) => ping_error = Some(e.0),
        }
    }
    channel.close();
    Ok(json!({
        "profile": p.name,
        "remote_dir": remote::helper_dir(&p.os, &p.wt_home),
        "local_version": local_ver,
        "remote_version": remote_ver,
        "up_to_date": remote_ver == Some(local_ver.clone()),
        "ping": ping_payload,
        "ping_error": ping_error,
        "hint": if remote_ver.as_deref() == Some(local_ver.as_str()) {
            Value::Null
        } else {
            json!("可执行 wc helper redeploy 重新部署")
        },
    }))
}

/// `wc helper redeploy` 核心：强制重新部署（进度以 JSON 行打 stderr）。
pub fn helper_redeploy_payload(yes: bool, force: bool, profile: Option<&str>) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    guard::require_write_confirm("helper redeploy", p.protected, &p.name, yes, force)?;
    let mut progress = |message: &str| {
        let line = json!({
            "event": "progress",
            "scope": "helper.redeploy",
            "profile": p.name,
            "message": message,
        });
        eprintln!("{}", serde_json::to_string(&line).unwrap_or_default());
    };

    progress(&format!("连接 SSH: {}:{}", p.host, p.port));
    let channel = session::open_channel(&p)?;
    progress("SSH 已连接");
    let result = helper::ensure_deployed(
        channel.as_ref(),
        &p.os,
        &p.wt_home,
        &p,
        true,
        Some(&mut progress),
    );
    progress("关闭 SSH 连接");
    channel.close();
    let result = result.map_err(helper_error)?;
    let mut payload = serde_json::Map::new();
    payload.insert("profile".into(), json!(p.name));
    if let Value::Object(rest) = result {
        payload.extend(rest);
    }
    Ok(Value::Object(payload))
}

/// api/test/helper/auth 子命令组。
#[derive(Subcommand, Debug)]
pub enum ApiCmd {
    /// 调用任意 public static 方法（需 --yes）
    Call {
        /// 全限定类名.静态方法，如 wt.session.SessionHelper.getPrincipal
        target: String,
        /// JSON 数组参数，如 '["WTPart", 5]'（按方法签名做类型转换）
        #[arg(long)]
        args: Option<String>,
        /// 通过 RMS 认证为指定业务用户调用（须同时传 --password）
        #[arg(long = "as", visible_alias = "as-user")]
        as_user: Option<String>,
        /// 业务用户密码明文（向用户索要后传入；不存盘）
        #[arg(long)]
        password: Option<String>,
        /// 跳过 RemoteMethodServer 转发、直接在 shell JVM 执行（不可与 --as 同用）
        #[arg(long)]
        local: bool,
        /// 调用超时秒数
        #[arg(long, default_value_t = 300)]
        timeout: u64,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 经 public 字段链调用实例方法（Helper.service.xxx，需 --yes）
    Invoke {
        /// 类.字段.方法，如 wt.part.WTPartHelper.service.getPart
        target: String,
        /// JSON 数组参数（按方法签名做类型转换）
        #[arg(long)]
        args: Option<String>,
        #[arg(long = "as", visible_alias = "as-user")]
        as_user: Option<String>,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        local: bool,
        #[arg(long, default_value_t = 300)]
        timeout: u64,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 列出类的 public 方法/字段签名（只读探测，无需 --yes）
    Describe {
        /// 全限定类名，如 wt.part.WTPartHelper
        class_name: String,
        #[arg(long)]
        local: bool,
        #[arg(long, default_value_t = 120)]
        timeout: u64,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
}

/// `wc test` 子命令。
#[derive(Subcommand, Debug)]
pub enum TestCmd {
    /// 执行类的 main 方法；-- 之后的参数原样传给 main（需 --yes）
    Run {
        /// 带 main(String[]) 的类，如 com.xxx.TestMain
        class_name: String,
        /// -- 之后的参数原样传给 main
        #[arg(last = true)]
        main_args: Vec<String>,
        #[arg(long = "as", visible_alias = "as-user")]
        as_user: Option<String>,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        local: bool,
        #[arg(long, default_value_t = 300)]
        timeout: u64,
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

/// `wc helper` 子命令。
#[derive(Subcommand, Debug)]
pub enum HelperCmd {
    /// 查看远端 helper 部署状态：版本一致性 + ping 自检结果
    Status {
        /// ping 时跳过 RemoteMethodServer 转发
        #[arg(long)]
        local: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 强制重新部署 helper（上传源码 → 远程编译 → ping 自测）
    Redeploy {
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

macro_rules! emit_pair {
    ($payload:expr, $ok:expr, $pretty:expr) => {{
        let (payload, ok) = ($payload, $ok);
        if ok {
            Ok(crate::cli::Outcome::Emit(payload, $pretty))
        } else {
            // 失败结果也按约定输出 JSON（不进 stderr 错误通道），以退出码 1 结束
            output::emit(&payload, $pretty);
            Err(WcError::exit(1))
        }
    }};
}

impl ApiCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            ApiCmd::Call {
                target,
                args,
                as_user,
                password,
                local,
                timeout,
                yes,
                force,
                profile,
                pretty,
            } => {
                let (payload, ok) = api_call_payload(
                    target,
                    args.as_deref(),
                    as_user.as_deref(),
                    password.as_deref(),
                    *local,
                    *timeout,
                    *yes,
                    *force,
                    profile.as_deref(),
                )?;
                emit_pair!(payload, ok, *pretty)
            }
            ApiCmd::Invoke {
                target,
                args,
                as_user,
                password,
                local,
                timeout,
                yes,
                force,
                profile,
                pretty,
            } => {
                let (payload, ok) = api_invoke_payload(
                    target,
                    args.as_deref(),
                    as_user.as_deref(),
                    password.as_deref(),
                    *local,
                    *timeout,
                    *yes,
                    *force,
                    profile.as_deref(),
                )?;
                emit_pair!(payload, ok, *pretty)
            }
            ApiCmd::Describe {
                class_name,
                local,
                timeout,
                profile,
                pretty,
            } => {
                let (payload, ok) =
                    api_describe_payload(class_name, *local, *timeout, profile.as_deref())?;
                emit_pair!(payload, ok, *pretty)
            }
        }
    }
}

impl TestCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            TestCmd::Run {
                class_name,
                main_args,
                as_user,
                password,
                local,
                timeout,
                yes,
                force,
                profile,
                pretty,
            } => {
                let (payload, ok) = test_run_payload(
                    class_name,
                    main_args,
                    as_user.as_deref(),
                    password.as_deref(),
                    *local,
                    *timeout,
                    *yes,
                    *force,
                    profile.as_deref(),
                )?;
                emit_pair!(payload, ok, *pretty)
            }
        }
    }
}

impl HelperCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            HelperCmd::Status {
                local,
                profile,
                pretty,
            } => helper_status_payload(*local, profile.as_deref())
                .map(|v| crate::cli::Outcome::Emit(v, *pretty)),
            HelperCmd::Redeploy {
                yes,
                force,
                profile,
                pretty,
            } => helper_redeploy_payload(*yes, *force, profile.as_deref())
                .map(|v| crate::cli::Outcome::Emit(v, *pretty)),
        }
    }
}
