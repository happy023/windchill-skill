//! wc server start/stop/restart：命令模板渲染与护栏触发（移植 test_server.py）。

mod common;

use common::{cli_env, fail, ok};
use serde_json::Value;
use windchill_cli::cli::server::{ServerActionArgs, action_payload, do_server_action};
use windchill_cli::config;

const STATUS_OUT: &str = "MethodServer: running\nServerManager: running\nTomcat: running\n";

fn status_handler(cmd: &str) -> Option<windchill_cli::ssh::ExecResult> {
    if cmd.contains(" status") {
        return Some(ok(STATUS_OUT));
    }
    Some(ok(""))
}

fn args(action: &'static str) -> ServerActionArgs {
    ServerActionArgs {
        action,
        yes: false,
        force: false,
        interactive: None,
        no_wait: false,
        wait_timeout: 900,
        profile: None,
        pretty: false,
    }
}

fn set_windows_profile() {
    let mut p = config::get_profile(Some("dev")).unwrap();
    p.os = "windows".into();
    p.wt_home = "D:\\ptc\\Windchill".into();
    p.user = "administrator".into();
    p.auth = "password".into();
    config::upsert_profile(&p, false).unwrap();
    windchill_cli::session::set_ssh_password(Some("s3cret".into()));
}

#[test]
fn default_server_cmd_linux_restart_is_stop_and_start() {
    let cmd = windchill_cli::remote::default_server_cmd(
        "linux",
        "/opt/ptc/Windchill_12.0",
        "restart",
        None,
    );
    assert_eq!(
        cmd,
        "\"/opt/ptc/Windchill_12.0/bin/windchill\" stop && \
         \"/opt/ptc/Windchill_12.0/bin/windchill\" start"
    );
}

#[test]
fn default_server_cmd_windows_start_uses_wmic() {
    let cmd =
        windchill_cli::remote::default_server_cmd("windows", "D:\\ptc\\Windchill", "start", None);
    assert_eq!(
        cmd,
        "wmic process call create \"cmd /c cd /d D:\\ptc\\Windchill && bin\\windchill start\""
    );
    let cmd =
        windchill_cli::remote::default_server_cmd("windows", "D:\\ptc\\Windchill", "restart", None);
    assert_eq!(
        cmd,
        "\"D:\\ptc\\Windchill\\bin\\windchill\" stop && \
         wmic process call create \"cmd /c cd /d D:\\ptc\\Windchill && bin\\windchill start\""
    );
}

#[test]
fn stop_requires_yes() {
    let env = cli_env();
    let err = action_payload(&args("stop")).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--yes"));
    assert_eq!(env.channel_count(), 0); // 未建立任何连接
}

#[test]
fn restart_requires_yes() {
    let _env = cli_env();
    let err = action_payload(&args("restart")).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--yes"));
}

#[test]
fn start_needs_no_yes() {
    let env = cli_env();
    env.handler(status_handler);
    let mut a = args("start");
    a.no_wait = true;
    let payload = action_payload(&a).unwrap();
    assert_eq!(payload["action"], "start");
    assert_eq!(payload["command_exit_code"], 0);
    assert_eq!(payload["components"]["methodserver"], "running");
    // 先 start 后 status
    assert_eq!(
        env.factory.commands(),
        vec![
            "\"/opt/ptc/Windchill_12.0/bin/windchill\" start".to_string(),
            "\"/opt/ptc/Windchill_12.0/bin/windchill\" status".to_string(),
        ]
    );
}

#[test]
fn stop_with_yes_runs_and_reports_status() {
    let env = cli_env();
    env.handler(status_handler);
    let mut a = args("stop");
    a.yes = true;
    let payload = action_payload(&a).unwrap();
    assert_eq!(payload["action"], "stop");
    assert_eq!(payload["command_exit_code"], 0);
    assert!(payload["components"].get("methodserver").is_some());
}

#[test]
fn protected_profile_requires_force() {
    let env = cli_env();
    let mut p = config::get_profile(Some("dev")).unwrap();
    p.protected = true;
    config::upsert_profile(&p, false).unwrap();

    let mut a = args("stop");
    a.yes = true;
    let err = action_payload(&a).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--force"));
    assert_eq!(env.channel_count(), 0);

    env.handler(status_handler);
    a.force = true;
    assert!(action_payload(&a).is_ok());
}

#[test]
fn command_template_override() {
    let env = cli_env();
    let mut p = config::get_profile(Some("dev")).unwrap();
    p.commands = serde_json::json!({"stop": "/etc/init.d/windchill stop"});
    config::upsert_profile(&p, false).unwrap();
    env.handler(status_handler);
    let mut a = args("stop");
    a.yes = true;
    assert!(action_payload(&a).is_ok());
    assert_eq!(env.factory.commands()[0], "/etc/init.d/windchill stop");
}

#[test]
fn action_failure_nonzero_exit() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.contains(" status") {
            Some(ok(""))
        } else {
            None
        }
    });
    let mut a = args("start");
    a.no_wait = true;
    let err = action_payload(&a).unwrap_err();
    assert!(err.message.contains("start"));
    assert_eq!(err.code, 1);
}

#[test]
fn interactive_rejected_on_linux() {
    let _env = cli_env();
    let err = do_server_action("start", false, false, None, Some(true), false, 900, 5).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("Windows"));
}

#[test]
fn interactive_rejected_on_stop() {
    let _env = cli_env();
    let err = do_server_action("stop", true, true, None, Some(true), false, 900, 5).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("start/restart"));
}

fn interactive_args(action: &'static str) -> ServerActionArgs {
    let mut a = args(action);
    a.interactive = Some(true);
    a.no_wait = true;
    a.yes = action == "restart" || action == "stop";
    a
}

#[test]
fn interactive_start_flow() {
    let env = cli_env();
    set_windows_profile();
    env.handler(|cmd| {
        if cmd.contains(" status") {
            Some(ok(STATUS_OUT))
        } else {
            Some(ok(""))
        }
    });
    let payload = action_payload(&interactive_args("start")).unwrap();
    assert_eq!(payload["overall"], "running");
    assert_eq!(payload["interactive_mode"], "desktop");
    let cmds = env.factory.commands();
    // quser 检查 → 删旧任务 → 注册任务（/it）→ 触发 → 占位命令 → status 轮询
    assert_eq!(cmds[0], "quser");
    assert_eq!(
        cmds[1],
        windchill_cli::remote::interactive_task_delete_cmd()
    );
    assert!(cmds[2].contains("schtasks /create") && cmds[2].contains("/it"));
    assert_eq!(cmds[3], windchill_cli::remote::interactive_task_run_cmd());
    assert_eq!(cmds[4], "echo wccli-interactive-task-triggered");
}

#[test]
fn interactive_start_falls_back_to_ps_desktop() {
    // schtasks /it 触发失败（2019/OpenSSH）时改用 PowerShell Interactive 弹窗
    let env = cli_env();
    set_windows_profile();
    env.handler(|cmd| {
        if cmd == "quser" {
            return Some(ok(""));
        }
        if cmd == windchill_cli::remote::interactive_task_delete_cmd() {
            return Some(ok(""));
        }
        if cmd.starts_with("schtasks /create") {
            return Some(ok(""));
        }
        if cmd == windchill_cli::remote::interactive_task_run_cmd() {
            return Some(fail("找不到元素"));
        }
        if cmd.starts_with("powershell") && cmd.contains("Register-ScheduledTask") {
            return Some(ok("START_OK=True\n"));
        }
        if cmd.contains(" status") {
            return Some(ok(STATUS_OUT));
        }
        Some(ok(""))
    });
    let payload = action_payload(&interactive_args("start")).unwrap();
    assert_eq!(payload["interactive_mode"], "desktop");
    // /it 注册失败后转 ps 路径，不再尝试后台任务
    assert_eq!(
        env.factory
            .commands()
            .iter()
            .filter(|c| c.contains("schtasks /create"))
            .count(),
        1
    );
    assert!(
        env.factory
            .commands()
            .iter()
            .any(|c| c.contains("Register-ScheduledTask"))
    );
}

#[test]
fn interactive_start_full_degrade_to_background() {
    // schtasks /it 与 PowerShell Interactive 都失败时降级为后台任务
    let env = cli_env();
    set_windows_profile();
    let run_calls = std::sync::atomic::AtomicUsize::new(0);
    env.handler(move |cmd| {
        if cmd == "quser" {
            return Some(ok(""));
        }
        if cmd == windchill_cli::remote::interactive_task_delete_cmd() {
            return Some(ok(""));
        }
        if cmd.starts_with("schtasks /create") {
            return Some(ok(""));
        }
        if cmd == windchill_cli::remote::interactive_task_run_cmd() {
            let n = run_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            // 第一次（/it）失败，第二次（后台）成功
            return Some(if n == 0 {
                fail("找不到元素")
            } else {
                ok("")
            });
        }
        if cmd.starts_with("powershell") && cmd.contains("Register-ScheduledTask") {
            return Some(fail("Start-ScheduledTask 失败"));
        }
        if cmd.contains(" status") {
            return Some(ok(STATUS_OUT));
        }
        Some(ok(""))
    });
    let payload = action_payload(&interactive_args("start")).unwrap();
    assert_eq!(payload["interactive_mode"], "background");
    // 两次 schtasks 注册：第一次带 /it，降级后第二次不带
    let creates: Vec<String> = env
        .factory
        .commands()
        .into_iter()
        .filter(|c| c.contains("schtasks /create"))
        .collect();
    assert_eq!(creates.len(), 2);
    assert!(creates[0].contains("/it") && !creates[1].contains("/it"));
}

#[test]
fn interactive_restart_flow() {
    let env = cli_env();
    set_windows_profile();
    env.handler(|cmd| {
        if cmd.contains(" status") {
            Some(ok(STATUS_OUT))
        } else {
            Some(ok(""))
        }
    });
    let _payload = action_payload(&interactive_args("restart")).unwrap();
    let cmds = env.factory.commands();
    // quser → stop → 删旧任务 → 注册任务（/it）→ 触发 → 占位命令 → status 轮询
    assert_eq!(cmds[0], "quser");
    assert_eq!(cmds[1], "\"D:\\ptc\\Windchill\\bin\\windchill\" stop");
    assert_eq!(
        cmds[2],
        windchill_cli::remote::interactive_task_delete_cmd()
    );
    assert!(cmds[3].contains("schtasks /create") && cmds[3].contains("/it"));
    assert_eq!(cmds[4], windchill_cli::remote::interactive_task_run_cmd());
}

#[test]
fn interactive_no_session() {
    let env = cli_env();
    set_windows_profile();
    env.handler(|cmd| {
        if cmd == "quser" {
            None // exit 1：没人登录
        } else {
            Some(ok(""))
        }
    });
    let err = do_server_action("start", false, false, None, Some(true), false, 900, 5).unwrap_err();
    assert_eq!(err.code, 1);
    assert!(err.message.contains("headless"));
}

#[test]
fn windows_start_defaults_interactive() {
    // Windows 上 server start 不带 --interactive 也默认弹控制台
    let env = cli_env();
    set_windows_profile();
    env.handler(|cmd| {
        if cmd.contains(" status") {
            Some(ok(STATUS_OUT))
        } else {
            Some(ok(""))
        }
    });
    let payload = action_payload(&interactive_args("start")).unwrap();
    assert_eq!(payload["overall"], "running");
    assert_eq!(payload["interactive_mode"], "desktop");
}

#[test]
fn windows_restart_defaults_interactive() {
    // Windows 上 server restart 不带 --interactive 也默认弹控制台（先停后起）
    let env = cli_env();
    set_windows_profile();
    env.handler(|cmd| {
        if cmd.contains(" status") {
            Some(ok(STATUS_OUT))
        } else {
            Some(ok(""))
        }
    });
    let _payload = action_payload(&interactive_args("restart")).unwrap();
    let cmds = env.factory.commands();
    assert_eq!(cmds[0], "quser");
    assert_eq!(cmds[1], "\"D:\\ptc\\Windchill\\bin\\windchill\" stop");
    assert!(cmds[3].contains("schtasks /create") && cmds[3].contains("/it"));
}

#[test]
fn windows_stop_not_affected_by_default() {
    // Windows 上 server stop 不受默认 interactive 影响，照常 headless 执行
    let env = cli_env();
    set_windows_profile();
    env.handler(status_handler);
    let mut a = args("stop");
    a.yes = true;
    let payload: Value = action_payload(&a).unwrap();
    assert_eq!(payload["action"], "stop");
    assert!(payload.get("interactive_mode").is_none());
    assert_eq!(
        env.factory.commands()[0],
        "\"D:\\ptc\\Windchill\\bin\\windchill\" stop"
    );
}

#[test]
fn windows_start_forced_headless() {
    // Windows 上用 --no-interactive 可强制 headless 启动（wmic 路径）
    let env = cli_env();
    set_windows_profile();
    env.handler(status_handler);
    let mut a = args("start");
    a.no_wait = true;
    a.interactive = Some(false);
    let payload = action_payload(&a).unwrap();
    assert_eq!(payload["action"], "start");
    assert!(payload.get("interactive_mode").is_none());
    assert!(env.factory.commands()[0].contains("wmic process call create"));
}
