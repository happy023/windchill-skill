//! `wc server`：Windchill 服务器管理（status / wait-ready / start / stop / restart）。

use clap::Subcommand;
use serde_json::{Map, Value, json};

use crate::error::{WcError, WcResult};
use crate::guard;
use crate::readiness;
use crate::remote;
use crate::session;
use crate::status as status_mod;

/// `wc server` 子命令。
#[derive(Subcommand, Debug)]
pub enum ServerCmd {
    /// 查询 MethodServer/ServerManager/Tomcat 等组件状态
    Status {
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 等待 MethodServer 日志出现 ready 标记（真正可服务）
    WaitReady {
        /// 最长等待秒数（冷启动可能数分钟）
        #[arg(short = 't', long, default_value_t = readiness::DEFAULT_TIMEOUT)]
        timeout: i64,
        /// 轮询间隔秒数
        #[arg(long, default_value_t = readiness::DEFAULT_INTERVAL)]
        interval: i64,
        /// 若最新日志已有 ready 行则立即成功（确认当前是否已就绪）
        #[arg(long)]
        accept_existing: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 执行 windchill start，默认等待 MethodServer 日志 ready 标记
    Start {
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        /// 仅 Windows：在服务器登录桌面上弹出 MethodServer 控制台窗口
        #[arg(long, overrides_with = "no_interactive")]
        interactive: bool,
        /// 强制 headless 启动
        #[arg(long, overrides_with = "interactive")]
        no_interactive: bool,
        /// start/restart 后不调 wait-ready，仅短轮询 windchill status
        #[arg(long)]
        no_wait: bool,
        /// 等待 MethodServer ready 的最长秒数（与 --no-wait 互斥）
        #[arg(long, default_value_t = readiness::DEFAULT_TIMEOUT)]
        wait_timeout: i64,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 执行 windchill stop（模板可用 profile.commands.stop 覆盖），完成后解析组件状态
    Stop {
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 执行 windchill restart，默认等待 MethodServer 日志 ready 标记
    Restart {
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(long, overrides_with = "no_interactive")]
        interactive: bool,
        #[arg(long, overrides_with = "interactive")]
        no_interactive: bool,
        #[arg(long)]
        no_wait: bool,
        #[arg(long, default_value_t = readiness::DEFAULT_TIMEOUT)]
        wait_timeout: i64,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
}

/// --interactive/--no-interactive 双 flag → 三态（None/Some(true)/Some(false)）。
fn tri_interactive(interactive: bool, no_interactive: bool) -> Option<bool> {
    if interactive {
        Some(true)
    } else if no_interactive {
        Some(false)
    } else {
        None
    }
}

impl ServerCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            ServerCmd::Status { profile, pretty } => {
                status_payload(profile.as_deref()).map(|v| crate::cli::Outcome::Emit(v, *pretty))
            }
            ServerCmd::WaitReady {
                timeout,
                interval,
                accept_existing,
                profile,
                pretty,
            } => wait_ready_payload(*timeout, *interval, *accept_existing, profile.as_deref())
                .map(|v| crate::cli::Outcome::Emit(v, *pretty)),
            ServerCmd::Start {
                yes,
                force,
                interactive,
                no_interactive,
                no_wait,
                wait_timeout,
                profile,
                pretty,
            } => Ok(crate::cli::Outcome::Emit(
                action_payload(&ServerActionArgs {
                    action: "start",
                    yes: *yes,
                    force: *force,
                    interactive: tri_interactive(*interactive, *no_interactive),
                    no_wait: *no_wait,
                    wait_timeout: *wait_timeout,
                    profile: profile.clone(),
                    pretty: *pretty,
                })?,
                *pretty,
            )),
            ServerCmd::Stop {
                yes,
                force,
                profile,
                pretty,
            } => Ok(crate::cli::Outcome::Emit(
                action_payload(&ServerActionArgs {
                    action: "stop",
                    yes: *yes,
                    force: *force,
                    interactive: None,
                    no_wait: false,
                    wait_timeout: readiness::DEFAULT_TIMEOUT,
                    profile: profile.clone(),
                    pretty: *pretty,
                })?,
                *pretty,
            )),
            ServerCmd::Restart {
                yes,
                force,
                interactive,
                no_interactive,
                no_wait,
                wait_timeout,
                profile,
                pretty,
            } => Ok(crate::cli::Outcome::Emit(
                action_payload(&ServerActionArgs {
                    action: "restart",
                    yes: *yes,
                    force: *force,
                    interactive: tri_interactive(*interactive, *no_interactive),
                    no_wait: *no_wait,
                    wait_timeout: *wait_timeout,
                    profile: profile.clone(),
                    pretty: *pretty,
                })?,
                *pretty,
            )),
        }
    }
}

/// `wc server status` 核心：返回负载（CLI 层负责打印）。
pub fn status_payload(profile: Option<&str>) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    let template = p
        .command("status")
        .map(str::to_string)
        .unwrap_or_else(|| remote::default_status_cmd(&p.os, &p.wt_home, None));
    let channel = session::open_channel(&p)?;
    let res = channel.exec(&template, Some(120));
    channel.close();
    if res.exit_code != 0 {
        return Err(WcError::msg(format!(
            "status 命令执行失败（exit {}）: {}",
            res.exit_code,
            if res.stderr.trim().is_empty() {
                res.stdout.trim()
            } else {
                res.stderr.trim()
            }
        ))
        .with_code(res.exit_code)
        .with_extra("command", template));
    }
    let parsed = status_mod::parse_status(&res.stdout);
    let mut payload = Map::new();
    payload.insert("profile".into(), json!(p.name));
    payload.insert("host".into(), json!(p.host));
    if let Value::Object(rest) = parsed.to_json() {
        payload.extend(rest);
    }
    Ok(Value::Object(payload))
}

/// `wc server wait-ready` 核心：返回负载。
pub fn wait_ready_payload(
    timeout: i64,
    interval: i64,
    accept_existing: bool,
    profile: Option<&str>,
) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    let channel = session::open_channel(&p)?;
    let result = readiness::wait_methodserver_ready(
        channel.as_ref(),
        &p.os,
        &p.wt_home,
        timeout,
        interval,
        None,
        accept_existing,
        readiness::DEFAULT_SINCE_SKEW_SECONDS,
    );
    channel.close();

    let mut payload = Map::new();
    payload.insert("profile".into(), json!(p.name));
    payload.insert("host".into(), json!(p.host));
    if let Value::Object(rest) = result {
        payload.extend(rest);
    }
    let ready = payload
        .get("ready")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !ready {
        let message = payload
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("MethodServer 未就绪")
            .to_string();
        payload.remove("error");
        return Err(WcError::msg(message).with_extra_map(payload));
    }
    Ok(Value::Object(payload))
}

/// 触发交互式计划任务；逐级降级，返回运行模式。
///
/// - "desktop": 进程落在用户交互会话（MethodServer 窗口显示在服务器桌面）。
/// - "background": 均失败，注册为后台任务（窗口不弹，windchill start 照常执行）。
fn trigger_interactive_task(
    channel: &dyn crate::ssh::Channel,
    wt_home: &str,
    user: &str,
    password: &str,
) -> WcResult<String> {
    fn make_and_run(
        channel: &dyn crate::ssh::Channel,
        wt_home: &str,
        user: &str,
        password: &str,
        with_it: bool,
    ) -> WcResult<(i32, String)> {
        // 清理 → 注册（可选 /it）→ 触发；返回 (exit_code, 错误信息)
        channel.exec(&remote::interactive_task_delete_cmd(), Some(30));
        let cres = channel.exec(
            &remote::interactive_task_create_cmd(wt_home, user, password, with_it),
            Some(60),
        );
        if cres.exit_code != 0 {
            return Err(WcError::msg(format!(
                "注册计划任务失败（exit {}）: {}",
                cres.exit_code,
                if cres.stderr.trim().is_empty() {
                    cres.stdout.trim()
                } else {
                    cres.stderr.trim()
                }
            ))
            .with_code(cres.exit_code));
        }
        let rres = channel.exec(&remote::interactive_task_run_cmd(), Some(60));
        let err = if rres.stderr.trim().is_empty() {
            rres.stdout.trim()
        } else {
            rres.stderr.trim()
        };
        Ok((rres.exit_code, err.to_string()))
    }

    // 1) schtasks /it（弹窗；2008R2 等老路径）
    if make_and_run(channel, wt_home, user, password, true)?.0 == 0 {
        return Ok("desktop".to_string());
    }
    // 2) PowerShell ScheduledTasks Interactive（弹窗；2019/OpenSSH 下 /it 触发失败）
    channel.exec(&remote::interactive_task_delete_cmd(), Some(30));
    let pres = channel.exec(
        &remote::interactive_task_create_ps_cmd(wt_home, user),
        Some(90),
    );
    if pres.exit_code == 0 && pres.stdout.contains("START_OK=True") {
        return Ok("desktop".to_string());
    }
    // 3) 后台任务（不弹窗，windchill start 照常执行）
    let (code, err) = make_and_run(channel, wt_home, user, password, false)?;
    if code != 0 {
        return Err(WcError::msg(format!(
            "触发计划任务失败（exit {code}）: {err}。可改用 --no-interactive 启动（headless）"
        ))
        .with_code(code));
    }
    Ok("background".to_string())
}

/// 轮询 status，直到解析出非 unknown 或达到最大次数。
fn poll_status(
    channel: &dyn crate::ssh::Channel,
    status_template: &str,
    max_attempts: usize,
    interval_secs: u64,
) -> status_mod::Status {
    let mut parsed = status_mod::Status {
        components: vec![],
        overall: "unknown".into(),
    };
    for _ in 0..max_attempts {
        let sres = channel.exec(status_template, Some(120));
        parsed = status_mod::parse_status(&sres.stdout);
        if parsed.overall != "unknown" {
            return parsed;
        }
        std::thread::sleep(std::time::Duration::from_secs(interval_secs));
    }
    parsed
}

/// server start/stop/restart 公共流程。
///
/// start/restart 默认等待 MethodServer ready（日志标记）；`wait=false` 退回
/// 短轮询 windchill status（快但不保证可服务）。
/// `interactive=None` 时按服务器 OS 决定：Windows 默认弹控制台，Linux headless。
/// 返回结果负载（由调用方决定打印——供 publish 编排复用）。
#[allow(clippy::too_many_arguments)]
pub fn do_server_action(
    action: &str,
    yes: bool,
    force: bool,
    profile: Option<&str>,
    interactive: Option<bool>,
    wait: bool,
    wait_timeout: i64,
    wait_interval: i64,
) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    let interactive = interactive.unwrap_or_else(|| {
        // Windows 默认弹控制台（避免进程随 SSH 会话被杀）；Linux 无控制台概念，headless。
        // stop 不涉及弹窗，永远保持默认 headless。
        remote::is_windows(&p.os) && (action == "start" || action == "restart")
    });
    if action == "stop" || action == "restart" {
        guard::require_write_confirm(
            &format!("server {action}"),
            p.protected,
            &p.name,
            yes,
            force,
        )?;
    }

    let mut interactive_password: Option<String> = None;
    if interactive {
        if action == "stop" {
            return Err(WcError::msg("--interactive 仅用于 start/restart").with_code(2));
        }
        if !remote::is_windows(&p.os) {
            return Err(WcError::msg(
                "--interactive 仅适用于 Windows 服务器（Linux 的 MethodServer 没有控制台窗口，无需弹窗）",
            )
            .with_code(2));
        }
        let pw = session::ssh_password_override();
        if pw.is_none() {
            return Err(WcError::msg(
                "--interactive 需要 SSH 密码：请向用户索要后加 `--ssh-password <明文>`（不写入 config）",
            )
            .with_code(2));
        }
        interactive_password = pw;
    }

    let mut template = p
        .command(action)
        .map(str::to_string)
        .unwrap_or_else(|| remote::default_server_cmd(&p.os, &p.wt_home, action, None));
    let status_template = p
        .command("status")
        .map(str::to_string)
        .unwrap_or_else(|| remote::default_status_cmd(&p.os, &p.wt_home, None));
    let mut ready_info: Option<Value> = None;
    let mut interactive_mode: Option<String> = None;
    let channel = session::open_channel(&p)?;
    let result: WcResult<Value> = (|| {
        if interactive {
            // schtasks /it 需要服务器上存在交互登录会话，否则窗口无处显示
            let qres = channel.exec("quser", Some(30));
            if qres.exit_code != 0 {
                return Err(WcError::msg(
                    "--interactive 需要服务器上有人保持登录（控制台或 RDP），当前没有交互会话；请改用 --no-interactive 启动（headless）",
                ));
            }
            if action == "restart" {
                // 先停后起：stop 单独执行，start 由计划任务触发
                let stop_cmd = format!(
                    "\"{}\" stop",
                    remote::windchill_bin(&p.os, &p.wt_home, None)
                );
                let sres = channel.exec(&stop_cmd, Some(600));
                if sres.exit_code != 0 {
                    return Err(WcError::msg(format!(
                        "server stop 执行失败（exit {}）: {}",
                        sres.exit_code,
                        if sres.stderr.trim().is_empty() {
                            sres.stdout.trim()
                        } else {
                            sres.stderr.trim()
                        }
                    ))
                    .with_code(sres.exit_code)
                    .with_extra("command", stop_cmd));
                }
            }
            // 注册并触发计划任务；弹窗失败时逐级降级（ps 交互 → 后台）
            interactive_mode = Some(trigger_interactive_task(
                channel.as_ref(),
                &p.wt_home,
                &p.user,
                interactive_password.as_deref().expect("已检查"),
            )?);
            // 任务已触发，用占位命令走统一流程，避免重复触发
            template = "echo wccli-interactive-task-triggered".to_string();
        }

        // 启动前记下远端时间，只认此后的 ready，避免旧日志误判
        let mut since = None;
        if (action == "start" || action == "restart") && wait {
            let now_res = channel.exec(&readiness::remote_now_cmd(&p.os), Some(30));
            if now_res.exit_code == 0 {
                since = readiness::parse_remote_now(&now_res.stdout);
            }
        }

        let res = channel.exec(&template, Some(600));
        if res.exit_code != 0 {
            return Err(WcError::msg(format!(
                "server {action} 执行失败（exit {}）: {}",
                res.exit_code,
                if res.stderr.trim().is_empty() {
                    res.stdout.trim()
                } else {
                    res.stderr.trim()
                }
            ))
            .with_code(res.exit_code)
            .with_extra("command", template));
        }
        let command_exit_code = res.exit_code;

        let parsed = if action == "start" || action == "restart" {
            if wait {
                let info = readiness::wait_methodserver_ready(
                    channel.as_ref(),
                    &p.os,
                    &p.wt_home,
                    wait_timeout,
                    wait_interval,
                    since,
                    false,
                    readiness::DEFAULT_SINCE_SKEW_SECONDS,
                );
                let ready = info.get("ready").and_then(Value::as_bool).unwrap_or(false);
                if ready {
                    ready_info = Some(info);
                    status_mod::Status {
                        components: vec![("methodserver".into(), "running".into())],
                        overall: "running".into(),
                    }
                } else {
                    let message = info
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("MethodServer 未就绪")
                        .to_string();
                    let mut extra = info.clone();
                    let extra_map = match extra.take().as_object() {
                        Some(map) => {
                            let mut m = map.clone();
                            m.remove("error");
                            m
                        }
                        None => Default::default(),
                    };
                    return Err(WcError::msg(message)
                        .with_extra("action", action)
                        .with_extra("command_exit_code", command_exit_code)
                        .with_extra_map(extra_map));
                }
            } else {
                poll_status(channel.as_ref(), &status_template, 8, 3)
            }
        } else {
            let sres = channel.exec(&status_template, Some(120));
            status_mod::parse_status(&sres.stdout)
        };

        let mut result = Map::new();
        result.insert("profile".into(), json!(p.name));
        result.insert("action".into(), json!(action));
        result.insert("command_exit_code".into(), json!(command_exit_code));
        if let Value::Object(rest) = parsed.to_json() {
            result.extend(rest);
        }
        if let Some(mode) = &interactive_mode {
            result.insert("interactive_mode".into(), json!(mode));
        }
        if let Some(ready) = ready_info {
            result.insert("ready".into(), ready);
        }
        Ok(Value::Object(result))
    })();
    channel.close();
    result
}

/// CLI 选项组：server start/stop/restart 共用。
pub struct ServerActionArgs {
    pub action: &'static str,
    pub yes: bool,
    pub force: bool,
    pub interactive: Option<bool>,
    pub no_wait: bool,
    pub wait_timeout: i64,
    pub profile: Option<String>,
    pub pretty: bool,
}

/// start/stop/restart 的 CLI 入口：直接复用核心负载。
pub fn action_payload(args: &ServerActionArgs) -> WcResult<Value> {
    let wait = if args.action == "start" || args.action == "restart" {
        !args.no_wait
    } else {
        false
    };
    do_server_action(
        args.action,
        args.yes,
        args.force,
        args.profile.as_deref(),
        args.interactive,
        wait,
        args.wait_timeout,
        readiness::DEFAULT_INTERVAL,
    )
}
