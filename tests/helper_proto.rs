//! helper 协议测试：版本比对、自愈部署流程、WC_RESULT 协议解析（移植 test_helper.py）。

mod common;

use common::{FakeFactory, cli_env, ok};
use std::sync::Arc;
use windchill_cli::config::Profile;
use windchill_cli::helper;
use windchill_cli::ssh::{Channel, ChannelError, ExecResult, RemoteAttr, ShellSession};

const WT: &str = "/opt/ptc/Windchill_12.0";
const VERSION_CAT: &str = "cat \"/opt/ptc/Windchill_12.0/src/ext/wccli/VERSION\"";
const PING_LINE: &str = "WC_RESULT_OK\n{\"helper_version\":\"1.0\",\"mode\":\"local\"}\n";

/// 可动态设置 handler 的假通道（记录命令与上传）。
struct DynFake {
    inner: Arc<FakeFactory>,
}

impl Channel for DynFake {
    fn exec(&self, command: &str, _timeout_secs: Option<u64>) -> ExecResult {
        self.inner.exec_via_handler(command)
    }
    fn upload(&self, l: &str, r: &str) -> Result<(), ChannelError> {
        self.inner.record_upload(l, r)
    }
    fn download(&self, _r: &str, _l: &str) -> Result<(), ChannelError> {
        Ok(())
    }
    fn listdir_attr(&self, p: &str) -> Result<Vec<RemoteAttr>, ChannelError> {
        Err(ChannelError::NotFound(p.into()))
    }
    fn stat(&self, p: &str) -> Result<RemoteAttr, ChannelError> {
        Err(ChannelError::NotFound(p.into()))
    }
    fn open_shell(&self) -> Result<Box<dyn ShellSession>, ChannelError> {
        Err(ChannelError::Protocol("fake 无交互 shell".into()))
    }
    fn close(&self) {}
}

fn default_profile() -> Profile {
    Profile::default()
}

/// 模拟一台尚未部署 helper 的服务器：部署命令全部成功。
fn fresh_deploy_handler(cmd: &str) -> Option<ExecResult> {
    if cmd == VERSION_CAT {
        return Some(ExecResult {
            stdout: String::new(),
            stderr: "No such file".into(),
            exit_code: 1,
        });
    }
    if cmd == "test -f \"/opt/ptc/Windchill_12.0/bin/windchill\"" {
        return Some(ok(""));
    }
    if cmd == "test -f \"/opt/ptc/Windchill_12.0/codebase/ext/wccli/WcHelper.class\"" {
        return Some(ok(""));
    }
    if cmd.starts_with("mkdir -p ") {
        return Some(ok(""));
    }
    if cmd.contains("javac") {
        return Some(ok(""));
    }
    if cmd.starts_with("printf ") {
        return Some(ok(""));
    }
    if cmd.contains("WcHelper 'ping'") {
        return Some(ok(PING_LINE));
    }
    None
}

// ---- WC_RESULT 协议解析 ----

#[test]
fn parse_result_ok_json() {
    let (ok, payload) = helper::parse_result("WC_RESULT_OK\n{\"result\": 42}\n").unwrap();
    assert!(ok);
    assert_eq!(payload["result"], 42);
}

#[test]
fn parse_result_tolerates_banner_before_marker() {
    let (ok, payload) = helper::parse_result(
        "Windchill shell initializing...\n some banner\nWC_RESULT_OK\n{\"a\": 1}\n",
    )
    .unwrap();
    assert!(ok);
    assert_eq!(payload["a"], 1);
}

#[test]
fn parse_result_err() {
    let (ok, payload) =
        helper::parse_result("WC_RESULT_ERR\n{\"error\": \"boom\", \"trace\": \"...\"}\n").unwrap();
    assert!(!ok);
    assert_eq!(payload["error"], "boom");
}

#[test]
fn parse_result_non_json_payload_kept_as_text() {
    let (ok, payload) = helper::parse_result("WC_RESULT_OK\nplain text\n").unwrap();
    assert!(ok);
    assert_eq!(payload, serde_json::json!("plain text"));
}

#[test]
fn parse_result_missing_marker() {
    assert!(helper::parse_result("no marker here\n").is_none());
}

// ---- 部署流程 ----

#[test]
fn version_match_skips_deploy() {
    let version = helper::local_version();
    let env = cli_env();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        None
    });
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    let result =
        helper::ensure_deployed(&channel, "linux", WT, &default_profile(), false, None).unwrap();
    assert_eq!(result["status"], "current");
    assert_eq!(result["version"], helper::local_version());
    assert!(env.factory.uploads().is_empty());
    assert!(!env.factory.commands().iter().any(|c| c.contains("javac")));
}

#[test]
fn fresh_deploy_uploads_compiles_writes_version_pings() {
    let env = cli_env();
    env.handler(fresh_deploy_handler);
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    let result =
        helper::ensure_deployed(&channel, "linux", WT, &default_profile(), false, None).unwrap();
    assert_eq!(result["status"], "deployed");
    assert_eq!(result["version"], helper::local_version());
    assert_eq!(result["ping"]["mode"], "local");
    // 上传源码到 Windchill 标准 src 包路径
    assert_eq!(
        env.factory.uploads()[0].1,
        "/opt/ptc/Windchill_12.0/src/ext/wccli/WcHelper.java"
    );
    // 远程编译（javac 挂 codebase classpath）
    let compile_cmds: Vec<String> = env
        .factory
        .commands()
        .iter()
        .filter(|c| c.contains("javac"))
        .cloned()
        .collect();
    assert_eq!(compile_cmds.len(), 1);
    assert!(compile_cmds[0].contains("-cp") && compile_cmds[0].contains("codebase"));
    // 写 VERSION 文件 + ping 自测
    assert!(
        env.factory
            .commands()
            .iter()
            .any(|c| c.starts_with("printf ") && c.contains(&helper::local_version()))
    );
    assert!(
        env.factory
            .commands()
            .iter()
            .any(|c| c.contains("WcHelper 'ping'"))
    );
}

#[test]
fn force_redeploys_even_when_current() {
    let version = helper::local_version();
    let env = cli_env();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        fresh_deploy_handler(cmd)
    });
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    let result =
        helper::ensure_deployed(&channel, "linux", WT, &default_profile(), true, None).unwrap();
    assert_eq!(result["status"], "deployed");
    assert_eq!(
        env.factory.uploads().len(),
        windchill_cli::java_assets::list_java_sources("helper")
            .unwrap()
            .len()
    );
}

#[test]
fn compile_failure_raises_with_fallback_hint() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd == VERSION_CAT {
            return Some(ExecResult {
                stdout: String::new(),
                stderr: String::new(),
                exit_code: 1,
            });
        }
        if cmd.starts_with("mkdir -p ") {
            return Some(ok(""));
        }
        if cmd.contains("javac") {
            return Some(ExecResult {
                stdout: String::new(),
                stderr: "javac: command not found".into(),
                exit_code: 1,
            });
        }
        None
    });
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    let err = helper::ensure_deployed(&channel, "linux", WT, &default_profile(), false, None)
        .unwrap_err();
    assert!(err.0.contains("helper.compile"));
}

#[test]
fn ping_failure_after_compile_raises() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.contains("WcHelper 'ping'") {
            return Some(ExecResult {
                stdout: String::new(),
                stderr: "windchill: command not found".into(),
                exit_code: 1,
            });
        }
        fresh_deploy_handler(cmd)
    });
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    let err = helper::ensure_deployed(&channel, "linux", WT, &default_profile(), false, None)
        .unwrap_err();
    assert!(err.0.contains("helper.launch") || err.0.contains("标记"));
    assert!(
        !env.factory
            .commands()
            .iter()
            .any(|c| c.starts_with("printf "))
    );
}

#[test]
fn compile_command_override() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd == VERSION_CAT {
            return Some(ExecResult {
                stdout: String::new(),
                stderr: String::new(),
                exit_code: 1,
            });
        }
        if cmd.starts_with("mkdir -p ") {
            return Some(ok(""));
        }
        if cmd.contains("/opt/jdk/bin/javac") {
            return Some(ok(""));
        }
        if cmd == "test -f \"/opt/ptc/Windchill_12.0/codebase/ext/wccli/WcHelper.class\"" {
            return Some(ok(""));
        }
        if cmd.starts_with("printf ") {
            return Some(ok(""));
        }
        if cmd.contains("WcHelper 'ping'") {
            return Some(ok(PING_LINE));
        }
        None
    });
    let mut profile = default_profile();
    profile.commands["helper.compile"] = serde_json::json!("/opt/jdk/bin/javac -d classes src");
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    let result = helper::ensure_deployed(&channel, "linux", WT, &profile, false, None).unwrap();
    assert_eq!(result["status"], "deployed");
    assert!(
        !env.factory
            .commands()
            .iter()
            .any(|c| c.starts_with("javac "))
    );
}

// 上一测试的完整版本（避免花哨宏；直接写平）
#[test]
fn windows_deploy_noninteractive() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.starts_with("if not exist ") {
            return Some(ok(""));
        }
        if cmd.contains("javac.exe") {
            return Some(ok(""));
        }
        if cmd.starts_with(
            "if exist \"C:\\ptc\\Windchill_10.2\\Windchill\\codebase\\ext\\wccli\\WcHelper.class\"",
        ) {
            return Some(ok(""));
        }
        if cmd.starts_with("if exist \"C:\\ptc\\Windchill_10.2\\Windchill\\bin\\windchill") {
            return Some(ok(""));
        }
        if cmd.contains("WcHelper") && cmd.contains("ping") {
            return Some(ok(PING_LINE));
        }
        if cmd.starts_with("echo ") && cmd.contains("VERSION") {
            return Some(ok(""));
        }
        None
    });
    let mut profile = default_profile();
    profile.os = "windows".into();
    profile.wt_home = "C:\\ptc\\Windchill_10.2\\Windchill".into();
    let mut progress: Vec<String> = Vec::new();
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    let result = helper::ensure_deployed(
        &channel,
        "windows",
        &profile.wt_home,
        &profile,
        true,
        Some(&mut |msg: &str| progress.push(msg.to_string())),
    )
    .unwrap();
    assert_eq!(result["ping"]["mode"], "local");
    assert!(progress.iter().any(|p| p.contains("非交互 exec_command")));
    assert!(
        env.factory
            .commands()
            .iter()
            .any(|c| c.contains("javac.exe"))
    );
}

// ---- invoke：自愈 + 调用 ----

fn b64_payload_of(launch: &str) -> String {
    let marker = "'--args-b64' '";
    let start = launch.find(marker).expect("应有 --args-b64") + marker.len();
    let end = launch[start..].find('\'').unwrap() + start;
    use base64::Engine;
    String::from_utf8(
        base64::engine::general_purpose::STANDARD
            .decode(&launch[start..end])
            .unwrap(),
    )
    .unwrap()
}

#[test]
fn invoke_call_roundtrip() {
    let version = helper::local_version();
    let env = cli_env();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        if cmd.contains("WcHelper 'call'") {
            return Some(ok(
                "WC_RESULT_OK\n{\"target\":\"a.B.c\",\"result\":\"Administrator\"}\n",
            ));
        }
        None
    });
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    let r = helper::invoke(
        &channel,
        "linux",
        WT,
        &["call", "a.B.c", "[1]"],
        &default_profile(),
        false,
        300,
        None,
        None,
    )
    .unwrap();
    assert_eq!(r["ok"], true);
    assert_eq!(r["payload"]["result"], "Administrator");
    assert_eq!(r["deploy"]["status"], "current");
}

#[test]
fn invoke_call_args_sent_as_base64() {
    // call/invoke 的 args JSON 以 --args-b64 传输，明文 JSON 不上命令行
    let version = helper::local_version();
    let env = cli_env();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        if cmd.contains("WcHelper 'call'") {
            return Some(ok("WC_RESULT_OK\n{\"ok\":1}\n"));
        }
        None
    });
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    helper::invoke(
        &channel,
        "linux",
        WT,
        &["call", "a.B.c", "[\"wt.part.WTPart\",\"SECURITYLEVEL\"]"],
        &default_profile(),
        false,
        300,
        None,
        None,
    )
    .unwrap();
    let launch = env
        .factory
        .commands()
        .into_iter()
        .find(|c| c.contains("WcHelper 'call'"))
        .unwrap();
    assert_eq!(
        b64_payload_of(&launch),
        "[\"wt.part.WTPart\",\"SECURITYLEVEL\"]"
    );
    assert!(!launch.contains("wt.part.WTPart"));
}

#[test]
fn invoke_type_attr_add_args_sent_as_base64() {
    // 软类型名含 | 与中文显示名不得出现在命令行，统一走 --args-b64
    let version = helper::local_version();
    let type_name = "com.ptc.windchill.mpml.processplan.operation.MPMOperation|Procedure";
    let env = cli_env();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        if cmd.contains("WcHelper") && cmd.contains("type-attr-add") {
            return Some(ok("WC_RESULT_OK\n{\"ok\":true}\n"));
        }
        None
    });
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    helper::invoke(
        &channel,
        "linux",
        WT,
        &[
            "type-attr-add",
            type_name,
            "myAttr",
            "string",
            "我的属性",
            "true",
            "false",
        ],
        &default_profile(),
        false,
        300,
        None,
        None,
    )
    .unwrap();
    let launch = env
        .factory
        .commands()
        .into_iter()
        .find(|c| c.contains("type-attr-add"))
        .unwrap();
    assert!(!launch.contains('|'));
    assert!(!launch.contains("我的属性"));
    let decoded: Vec<String> = serde_json::from_str(&b64_payload_of(&launch)).unwrap();
    assert_eq!(
        decoded,
        vec![
            type_name.to_string(),
            "myAttr".into(),
            "string".into(),
            "我的属性".into(),
            "true".into(),
            "false".into(),
        ]
    );
}

#[test]
fn invoke_type_attr_add_legacy_5_args_defaults_single_value() {
    // 旧 5 参调用（无 isMultiValue）打包后仍为 6 元素，isMultiValue 缺省 false（单值）
    let version = helper::local_version();
    let env = cli_env();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        if cmd.contains("WcHelper") && cmd.contains("type-attr-add") {
            return Some(ok("WC_RESULT_OK\n{\"ok\":true}\n"));
        }
        None
    });
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    helper::invoke(
        &channel,
        "linux",
        WT,
        &[
            "type-attr-add",
            "wt.part.WTPart",
            "myAttr",
            "string",
            "我的属性",
            "true",
        ],
        &default_profile(),
        false,
        300,
        None,
        None,
    )
    .unwrap();
    let launch = env
        .factory
        .commands()
        .into_iter()
        .find(|c| c.contains("type-attr-add"))
        .unwrap();
    let decoded: Vec<String> = serde_json::from_str(&b64_payload_of(&launch)).unwrap();
    assert_eq!(
        decoded,
        vec![
            "wt.part.WTPart".to_string(),
            "myAttr".into(),
            "string".into(),
            "我的属性".into(),
            "true".into(),
            "false".into(),
        ]
    );
}

#[test]
fn invoke_passes_local_flag() {
    let version = helper::local_version();
    let env = cli_env();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        if cmd.contains("WcHelper 'run'") {
            return Some(ok("WC_RESULT_OK\n{\"class\":\"X\",\"output\":\"done\"}\n"));
        }
        None
    });
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    let r = helper::invoke(
        &channel,
        "linux",
        WT,
        &["run", "X"],
        &default_profile(),
        true,
        300,
        None,
        None,
    )
    .unwrap();
    assert_eq!(r["ok"], true);
    let launch = env
        .factory
        .commands()
        .into_iter()
        .find(|c| c.contains("WcHelper 'run'"))
        .unwrap();
    assert!(launch.contains("--local"));
}

#[test]
fn invoke_rejects_as_with_local() {
    let version = helper::local_version();
    let env = cli_env();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        None
    });
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    let err = helper::invoke(
        &channel,
        "linux",
        WT,
        &["ping"],
        &default_profile(),
        true,
        300,
        Some("wcadmin"),
        Some("secret"),
    )
    .unwrap_err();
    assert!(err.0.contains("--as") && err.0.contains("--local"));
}

#[test]
fn invoke_err_result_not_exception() {
    let version = helper::local_version();
    let env = cli_env();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        if cmd.contains("WcHelper 'call'") {
            return Some(ok("WC_RESULT_ERR\n{\"error\":\"method blew up\"}\n"));
        }
        None
    });
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    let r = helper::invoke(
        &channel,
        "linux",
        WT,
        &["call", "a.B.c"],
        &default_profile(),
        false,
        300,
        None,
        None,
    )
    .unwrap();
    assert_eq!(r["ok"], false);
    assert_eq!(r["payload"]["error"], "method blew up");
}

#[test]
fn launch_template_override_with_args_placeholder() {
    let version = helper::local_version();
    let env = cli_env();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        if cmd.contains("MYCMD") {
            return Some(ok("WC_RESULT_OK\n{\"mode\":\"local\"}\n"));
        }
        None
    });
    let mut profile = default_profile();
    profile.commands["helper.launch"] = serde_json::json!("MYCMD -- {args}");
    let channel = DynFake {
        inner: env.factory.clone(),
    };
    let payload = helper::ping(&channel, "linux", WT, &profile, true, 180).unwrap();
    assert_eq!(payload["mode"], "local");
    let launch = env
        .factory
        .commands()
        .into_iter()
        .find(|c| c.contains("MYCMD"))
        .unwrap();
    assert!(launch.contains("'ping'") && launch.contains("'--local'"));
}

#[test]
fn encode_call_args_passthrough_for_safe_args() {
    assert_eq!(
        helper::encode_call_args_b64(&["ping"]),
        vec!["ping".to_string()]
    );
    assert_eq!(
        helper::encode_call_args_b64(&["type-show", "wt.part.WTPart"]),
        vec!["type-show".to_string(), "wt.part.WTPart".to_string()]
    );
}
