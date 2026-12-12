//! wc api / test / helper 命令层测试（移植 test_api_cli.py 核心用例）。

mod common;

use common::{cli_env, ok};
use windchill_cli::config;

const VERSION_CAT: &str = "cat \"/opt/ptc/Windchill_12.0/src/ext/wccli/VERSION\"";

fn set_version_handler(env: &common::CliEnv, version: String) {
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        None
    });
}

#[test]
fn api_call_requires_yes() {
    let env = cli_env();
    set_version_handler(&env, windchill_cli::helper::local_version());
    let err = windchill_cli::cli::api::api_call_payload(
        "wt.session.SessionHelper.getPrincipal",
        None,
        None,
        None,
        false,
        300,
        false,
        false,
        None,
    )
    .unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--yes"));
}

#[test]
fn api_call_roundtrip_and_helper_status_field() {
    let env = cli_env();
    let version = windchill_cli::helper::local_version();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        if cmd.contains("WcHelper 'call'") {
            return Some(ok("WC_RESULT_OK\n{\"result\":\"Administrator\"}\n"));
        }
        None
    });
    let (payload, ok) = windchill_cli::cli::api::api_call_payload(
        "wt.session.SessionHelper.getPrincipal",
        None,
        None,
        None,
        false,
        300,
        true,
        false,
        None,
    )
    .unwrap();
    assert!(ok);
    assert_eq!(payload["ok"], true);
    assert_eq!(payload["result"], "Administrator");
    assert_eq!(payload["helper"], "current");
    assert_eq!(
        payload["action"],
        "api call wt.session.SessionHelper.getPrincipal"
    );
}

#[test]
fn api_call_bad_args_json_rejected() {
    let env = cli_env();
    set_version_handler(&env, windchill_cli::helper::local_version());
    let err = windchill_cli::cli::api::api_call_payload(
        "a.B.c",
        Some("{not-json"),
        None,
        None,
        false,
        300,
        true,
        false,
        None,
    )
    .unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--args"));
}

#[test]
fn api_call_non_array_args_rejected() {
    let env = cli_env();
    set_version_handler(&env, windchill_cli::helper::local_version());
    let err = windchill_cli::cli::api::api_call_payload(
        "a.B.c",
        Some("{\"a\":1}"),
        None,
        None,
        false,
        300,
        true,
        false,
        None,
    )
    .unwrap_err();
    assert!(err.message.contains("JSON 数组"));
}

#[test]
fn api_call_err_result_reports_and_fails() {
    let env = cli_env();
    let version = windchill_cli::helper::local_version();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        if cmd.contains("WcHelper 'call'") {
            return Some(ok(
                "WC_RESULT_ERR\n{\"error\":\"no such method\",\"trace\":\"...\"}\n",
            ));
        }
        None
    });
    let (payload, ok) = windchill_cli::cli::api::api_call_payload(
        "a.B.c", None, None, None, false, 300, true, false, None,
    )
    .unwrap();
    assert!(!ok);
    assert_eq!(payload["error"], "no such method");
    assert_eq!(payload["trace"], "...");
}

#[test]
fn api_describe_payload() {
    let env = cli_env();
    let version = windchill_cli::helper::local_version();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        if cmd.contains("WcHelper 'describe'") {
            return Some(ok(
                "WC_RESULT_OK\n{\"class\":\"wt.part.WTPart\",\"methods\":[\"getNumber\"],\"fields\":[]}\n",
            ));
        }
        None
    });
    let (payload, ok) =
        windchill_cli::cli::api::api_describe_payload("wt.part.WTPart", false, 120, None).unwrap();
    assert!(ok);
    assert_eq!(payload["class"], "wt.part.WTPart");
    assert_eq!(payload["methods"].as_array().unwrap().len(), 1);
    assert_eq!(payload["helper"], "current");
}

#[test]
fn test_run_passes_main_args() {
    let env = cli_env();
    let version = windchill_cli::helper::local_version();
    env.handler(move |cmd| {
        if cmd == VERSION_CAT {
            return Some(ok(&format!("{version}\n")));
        }
        if cmd.contains("WcHelper 'run'") {
            return Some(ok("WC_RESULT_OK\n{\"output\":\"done\"}\n"));
        }
        None
    });
    let (payload, ok) = windchill_cli::cli::api::test_run_payload(
        "com.example.Main",
        &["-x".to_string(), "foo".to_string()],
        None,
        None,
        false,
        300,
        true,
        false,
        None,
    )
    .unwrap();
    assert!(ok);
    assert_eq!(payload["output"], "done");
    let launch = env
        .factory
        .commands()
        .into_iter()
        .find(|c| c.contains("WcHelper 'run'"))
        .unwrap();
    // main 参数按位置透传（引号包裹）
    assert!(launch.contains("'-x'") && launch.contains("'foo'"));
}

#[test]
fn helper_status_reports_version_gap() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd == VERSION_CAT {
            return Some(ok("outdated00000000\n"));
        }
        None
    });
    let payload = windchill_cli::cli::api::helper_status_payload(false, None).unwrap();
    assert_eq!(payload["up_to_date"], false);
    assert_eq!(payload["remote_version"], "outdated00000000");
    assert!(payload["hint"].as_str().unwrap().contains("redeploy"));
    // 版本不一致时不发 ping（先 redeploy 才有意义）
    assert!(payload["ping"].is_null());
}

#[test]
fn helper_redeploy_requires_yes() {
    let _env = cli_env();
    let err = windchill_cli::cli::api::helper_redeploy_payload(false, false, None).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--yes"));
}

#[test]
fn helper_redeploy_flow() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd == VERSION_CAT {
            return Some(exec_result_stub::fail());
        }
        if cmd == "test -f \"/opt/ptc/Windchill_12.0/bin/windchill\"" {
            return Some(ok(""));
        }
        if cmd == "test -f \"/opt/ptc/Windchill_12.0/codebase/ext/wccli/WcHelper.class\"" {
            return Some(ok(""));
        }
        if cmd.starts_with("mkdir -p ") || cmd.contains("javac") || cmd.starts_with("printf ") {
            return Some(ok(""));
        }
        if cmd.contains("WcHelper 'ping'") {
            return Some(ok("WC_RESULT_OK\n{\"mode\":\"local\"}\n"));
        }
        None
    });
    let payload = windchill_cli::cli::api::helper_redeploy_payload(true, false, None).unwrap();
    assert_eq!(payload["status"], "deployed");
    assert_eq!(payload["ping"]["mode"], "local");
    assert_eq!(payload["profile"], "dev");
}

mod exec_result_stub {
    use windchill_cli::ssh::ExecResult;
    pub fn fail() -> ExecResult {
        ExecResult {
            stdout: String::new(),
            stderr: "No such file".into(),
            exit_code: 1,
        }
    }
}

#[test]
fn api_call_as_user_requires_password() {
    let env = cli_env();
    set_version_handler(&env, windchill_cli::helper::local_version());
    let err = windchill_cli::cli::api::api_call_payload(
        "a.B.c",
        None,
        Some("wcadmin"),
        None,
        false,
        300,
        true,
        false,
        None,
    )
    .unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--password"));
}

#[test]
fn api_call_as_user_with_password_flag() {
    let env = cli_env();
    let mut profile = config::get_profile(None).unwrap();
    profile.os = "windows".into();
    profile.wt_home = r"C:\ptc\Windchill".into();
    config::upsert_profile(&profile, true).unwrap();
    let version = windchill_cli::helper::local_version();
    env.handler(move |cmd| {
        if cmd == r#"type "C:\ptc\Windchill\src\ext\wccli\VERSION""# {
            return Some(ok(&format!("{version}\n")));
        }
        if cmd.contains("WcHelper") && cmd.contains("call") {
            return Some(ok("WC_RESULT_OK\n{\"result\":\"ADMIN\"}\n"));
        }
        None
    });
    let special_password = " %PATH%!\"密&\\ ";
    for password in ["secret", special_password] {
        let (payload, ok) = windchill_cli::cli::api::api_call_payload(
            "a.B.c",
            None,
            Some("wcadmin"),
            Some(password),
            false,
            300,
            true,
            false,
            None,
        )
        .unwrap();
        assert!(ok);
        assert_eq!(payload["as"], "wcadmin");
    }

    let commands = env.factory.commands();
    assert!(
        commands
            .iter()
            .any(|c| c.contains(r#""--as" "wcadmin" "--password" "secret" "call""#))
    );
    let marker = r#""--credentials-b64" ""#;
    let encoded = commands
        .iter()
        .find_map(|command| {
            let (_, tail) = command.split_once(marker)?;
            tail.split_once('"').map(|(value, _)| value)
        })
        .unwrap();
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .unwrap();
    let credentials: Vec<String> = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(credentials, ["wcadmin", special_password]);
    assert!(env.factory.uploads().is_empty());
    assert!(!commands.iter().any(|c| c.contains(".api-pass-")));
}
