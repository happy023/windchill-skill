//! CLI 层测试：shell 护栏、config 读写、profile 管理（移植 test_cli.py 与 test_config.py 的 CLI 部分）。

mod common;

use common::{cli_env, ok};
use windchill_cli::cli::config_cmd;
use windchill_cli::cli::profile::ProfileCmd;
use windchill_cli::cli::shell::{self, ShellArgs};
use windchill_cli::config;

const GET_OUT: &str = "<Property Name=\"wt.http.verbose\" Value=\"true\" \
                       targetFile=\"/opt/ptc/Windchill_12.0/codebase/wt.properties\"/>\n";

fn shell_args(cmd: &str) -> ShellArgs {
    ShellArgs {
        cmd: cmd.into(),
        yes: false,
        force: false,
        profile: None,
        pretty: false,
    }
}

#[test]
fn shell_dangerous_requires_yes() {
    let _env = cli_env();
    let err = shell::run(&shell_args("windchill stop")).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("stop"));
    assert!(err.extra.contains_key("dangerous"));
}

#[test]
fn shell_dangerous_with_yes() {
    let env = cli_env();
    env.handler(|_| Some(ok("")));
    let mut a = shell_args("windchill stop");
    a.yes = true;
    let outcome = shell::run(&a).unwrap();
    match outcome {
        shell::ShellOutcome::Json { payload, exit_code } => {
            assert_eq!(exit_code, 0);
            assert_eq!(payload["exit_code"], 0);
        }
        _ => panic!("应为 JSON 通道"),
    }
    // 命令被包进 WT_HOME 上下文
    assert!(env.factory.commands()[0].contains("WT_HOME="));
}

#[test]
fn shell_safe_command() {
    let env = cli_env();
    env.handler(|_| Some(ok("Windchill 12.0.2.0")));
    let outcome = shell::run(&shell_args("windchill version")).unwrap();
    match outcome {
        shell::ShellOutcome::Json { exit_code, .. } => assert_eq!(exit_code, 0),
        _ => panic!("应为 JSON 通道"),
    }
}

#[test]
fn shell_protected_profile_requires_force() {
    let _env = cli_env();
    let mut p = config::get_profile(Some("dev")).unwrap();
    p.protected = true;
    config::upsert_profile(&p, false).unwrap();
    let mut a = shell_args("windchill stop");
    a.yes = true;
    let err = shell::run(&a).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--force"));
}

#[test]
fn shell_remote_nonzero_exit_passthrough() {
    let env = cli_env();
    env.handler(|_| {
        Some(windchill_cli::ssh::ExecResult {
            stdout: String::new(),
            stderr: "boom".into(),
            exit_code: 3,
        })
    });
    let mut a = shell_args("exit 3");
    a.yes = true;
    let outcome = shell::run(&a).unwrap();
    match outcome {
        shell::ShellOutcome::Json { payload, exit_code } => {
            assert_eq!(exit_code, 3);
            assert_eq!(payload["exit_code"], 3);
            assert_eq!(payload["stderr"], "boom");
        }
        _ => panic!("应为 JSON 通道"),
    }
}

#[test]
fn server_status_json() {
    let env = cli_env();
    env.handler(|_| Some(ok("MethodServer: running\nTomcat: running\n")));
    let payload = windchill_cli::cli::server::status_payload(None).unwrap();
    assert_eq!(payload["overall"], "running");
    assert_eq!(payload["components"]["methodserver"], "running");
}

#[test]
fn profile_list_and_use() {
    let env = cli_env();
    let outcome = ProfileCmd::List { pretty: false }.run().unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => {
            assert_eq!(v["current"], "dev");
        }
        _ => panic!("应为 Emit"),
    }
    let outcome = ProfileCmd::Use {
        name: "dev".into(),
        pretty: false,
    }
    .run()
    .unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => assert_eq!(v["current"], "dev"),
        _ => panic!("应为 Emit"),
    }
    let _ = env;
}

#[test]
fn profile_use_missing_fails() {
    let _env = cli_env();
    let err = ProfileCmd::Use {
        name: "nope".into(),
        pretty: false,
    }
    .run()
    .unwrap_err();
    assert!(err.message.contains("profile 不存在"));
}

#[test]
fn profile_show_contains_config_file() {
    let env = cli_env();
    let outcome = ProfileCmd::Show {
        name: None,
        pretty: false,
    }
    .run()
    .unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => {
            assert_eq!(v["name"], "dev");
            assert_eq!(v["os"], "linux");
            assert_eq!(
                v["config_file"].as_str().unwrap(),
                env.config_path.to_string_lossy()
            );
        }
        _ => panic!("应为 Emit"),
    }
}

// ---------- wc config get/set/read-file ----------

#[test]
fn config_get() {
    let env = cli_env();
    env.handler(|_| Some(ok(GET_OUT)));
    let payload = config_cmd::get_payload("wt.http.verbose", None).unwrap();
    assert_eq!(payload["key"], "wt.http.verbose");
    assert_eq!(payload["value"], "true");
    assert!(
        payload["target_file"]
            .as_str()
            .unwrap()
            .ends_with("wt.properties")
    );
    // 命令在 WT_HOME 上下文里执行，且 -p 参数加了引号
    let cmd = &env.factory.commands()[0];
    assert!(cmd.contains("cd") && cmd.contains("-p 'wt.http.verbose'"));
    assert!(cmd.contains("bin/xconfmanager\""));
}

#[test]
fn config_get_unparseable() {
    let env = cli_env();
    env.handler(|_| Some(ok("garbage output")));
    assert!(config_cmd::get_payload("wt.http.verbose", None).is_err());
}

#[test]
fn config_set_requires_yes() {
    let env = cli_env();
    let err = config_cmd::set_payload("wt.http.verbose", "false", false, false, None).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--yes"));
    assert_eq!(env.channel_count(), 0);
}

#[test]
fn config_set_reports_before_after() {
    let env = cli_env();
    let get_calls = std::sync::atomic::AtomicUsize::new(0);
    env.handler(move |cmd| {
        if cmd.contains(" -s ") {
            return Some(ok("propagated"));
        }
        let n = get_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let value = if n == 1 { "true" } else { "false" };
        Some(ok(&format!(
            "<Property Name=\"wt.http.verbose\" Value=\"{value}\" \
             targetFile=\"/opt/ptc/Windchill_12.0/codebase/wt.properties\"/>\n"
        )))
    });
    let payload = config_cmd::set_payload("wt.http.verbose", "false", true, false, None).unwrap();
    assert_eq!(payload["before"], "true");
    assert_eq!(payload["after"], "false");
    assert_eq!(payload["command_exit_code"], 0);
    // 顺序：get（改前） → set → get（改后）
    let cmds = env.factory.commands();
    assert!(cmds[1].contains(" -s "));
    assert!(cmds[1].contains("'wt.http.verbose=false'"));
}

#[test]
fn config_set_protected_requires_force() {
    let _env = cli_env();
    let mut p = config::get_profile(Some("dev")).unwrap();
    p.protected = true;
    config::upsert_profile(&p, false).unwrap();
    let err = config_cmd::set_payload("wt.http.verbose", "false", true, false, None).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--force"));
}

#[test]
fn config_add_requires_yes() {
    let _env = cli_env();
    let err = config_cmd::add_payload(
        "com.ptc.netmarkets.util.misc.customActionModels",
        "config/actions/x.xml",
        "codebase/wt.properties",
        false,
        false,
        None,
    )
    .unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--yes"));
}

#[test]
fn config_add_ok() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.contains("--add") {
            return Some(ok("added"));
        }
        Some(ok(
            "<Property Name=\"com.ptc.netmarkets.util.misc.customActionModels\" \
             Value=\"a.xml,x.xml\" \
             targetFile=\"/opt/ptc/Windchill_12.0/codebase/wt.properties\"/>\n",
        ))
    });
    let payload = config_cmd::add_payload(
        "com.ptc.netmarkets.util.misc.customActionModels",
        "config/actions/x.xml",
        "codebase/wt.properties",
        true,
        false,
        None,
    )
    .unwrap();
    assert_eq!(payload["action"], "add");
    assert_eq!(payload["value"], "config/actions/x.xml");
    let cmds = env.factory.commands();
    assert!(cmds[1].contains("--add"));
    assert!(cmds[1].contains("-t 'codebase/wt.properties'"));
}

#[test]
fn config_remove_ok() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.contains("--remove") {
            return Some(ok("removed"));
        }
        Some(ok("<Property Name=\"k\" Value=\"keep\" \
             targetFile=\"/opt/ptc/Windchill_12.0/codebase/wt.properties\"/>\n"))
    });
    let payload =
        config_cmd::remove_payload("k", "drop", "codebase/wt.properties", true, false, None)
            .unwrap();
    assert_eq!(payload["action"], "remove");
    let cmds = env.factory.commands();
    assert!(cmds[1].contains("--remove"));
    assert!(cmds[1].contains("'k=drop'"));
}

#[test]
fn read_file_relative_resolved_under_wt_home() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.starts_with("stat -c") {
            return Some(ok("12\n"));
        }
        if cmd.starts_with("cat") {
            return Some(ok("wt.home=/opt\n"));
        }
        None
    });
    let payload = config_cmd::read_file_payload("codebase/wt.properties", None).unwrap();
    assert_eq!(
        payload["path"],
        "/opt/ptc/Windchill_12.0/codebase/wt.properties"
    );
    assert_eq!(payload["content"], "wt.home=/opt\n");
    assert_eq!(payload["size"], 12);
}

#[test]
fn read_file_absolute_path_passthrough() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.starts_with("stat -c") {
            return Some(ok("3\n"));
        }
        Some(ok("abc"))
    });
    let payload = config_cmd::read_file_payload("/etc/hosts", None).unwrap();
    assert_eq!(payload["path"], "/etc/hosts");
}

#[test]
fn read_file_too_large() {
    let env = cli_env();
    env.handler(|_| Some(ok(&format!("{}\n", 2 * 1024 * 1024))));
    let err = config_cmd::read_file_payload("logs/big.log", None).unwrap_err();
    assert!(
        err.extra
            .get("hint")
            .and_then(|h| h.as_str())
            .unwrap()
            .contains("tail")
    );
}

#[test]
fn read_file_missing() {
    let env = cli_env();
    env.handler(|_| None); // stat 失败
    assert!(config_cmd::read_file_payload("nope.txt", None).is_err());
}

// ---------- wc which / info-report ----------

#[test]
fn which_resolves_class() {
    let env = cli_env();
    env.handler(|_| Some(ok("/opt/ptc/Windchill_12.0/codebase/ext/foo/Bar.class\n")));
    let payload = windchill_cli::cli::diag::which_payload("ext.foo.Bar", None).unwrap();
    assert_eq!(payload["resource"], "ext/foo/Bar.class");
    assert_eq!(payload["locations"].as_array().unwrap().len(), 1);
    assert_eq!(payload["command_exit_code"], 0);
}

#[test]
fn which_failure_carries_exit_code() {
    let env = cli_env();
    env.handler(|_| None); // exit 1
    let err = windchill_cli::cli::diag::which_payload("ext.foo.Bar", None).unwrap_err();
    assert_eq!(err.code, 1);
    assert!(err.message.contains("Which 执行失败"));
    assert_eq!(
        err.extra.get("resource").and_then(|v| v.as_str()),
        Some("ext/foo/Bar.class")
    );
}

#[test]
fn info_report_lists_matched_files() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.contains("infoReport") {
            return Some(ok("report generated\n"));
        }
        if cmd.starts_with("ls -1") || cmd.starts_with("dir /b") {
            return Some(ok(
                "EPMDocument_report.txt\nOther_report.txt\nunrelated.log\n",
            ));
        }
        None
    });
    let payload =
        windchill_cli::cli::diag::info_report_payload("wt.epm.EPMDocument", false, None).unwrap();
    assert_eq!(payload["temp_dir"], "/opt/ptc/Windchill_12.0/temp");
    let files = payload["matched_files"].as_array().unwrap();
    assert_eq!(files.len(), 1); // 仅 EPMDocument_report.txt 匹配
    assert_eq!(files[0]["name"], "EPMDocument_report.txt");
    assert_eq!(payload["command_exit_code"], 0);
}

// ---------- wc datautility ----------

use windchill_cli::cli::diag::{self, DataUtilityQuery, parse_service_reg_line};

/// 实测（pdm.example.com, WC 10.2）service.properties 的两条注册行 + 一条干扰行。
const SVC_PROPS: &str = "\
wt.services/svc/default/com.ptc.core.components.descriptor.DataUtility/mpmlName/java.lang.Object/0=com.ptc.windchill.mpml.client.MpmlNameDataUtility/duplicate\n\
wt.services/svc/default/com.ptc.core.components.descriptor.DataUtility/FolderDataUtility/null/0=ext.acme.optimization.mvc.builders.FolderDataUtility/duplicate\n\
some.other.property=irrelevant\n";

#[test]
fn datautility_parse_service_line() {
    let reg = parse_service_reg_line(
        "wt.services/svc/default/com.ptc.core.components.descriptor.DataUtility/mpmlName/java.lang.Object/0=com.ptc.windchill.mpml.client.MpmlNameDataUtility/duplicate",
    )
    .unwrap();
    assert_eq!(reg.context, "default");
    assert_eq!(reg.selector, "mpmlName");
    assert_eq!(reg.arg_types, "java.lang.Object");
    assert_eq!(reg.index, "0");
    assert_eq!(
        reg.service_class,
        "com.ptc.windchill.mpml.client.MpmlNameDataUtility"
    );
    assert_eq!(reg.instantiation.as_deref(), Some("duplicate"));

    // argTypes=null、selector 带点的行也能解析
    let reg2 = parse_service_reg_line(
        "wt.services/svc/default/com.ptc.core.components.descriptor.DataUtility/classification.id/java.lang.Object/0=com.ptc.windchill.enterprise.classification.dataUtilities.DefaultClfPickerUtility/duplicate",
    )
    .unwrap();
    assert_eq!(reg2.selector, "classification.id");
    let reg3 = parse_service_reg_line(
        "wt.services/svc/default/com.ptc.core.components.descriptor.DataUtility/FolderDataUtility/null/0=ext.acme.optimization.mvc.builders.FolderDataUtility/duplicate",
    )
    .unwrap();
    assert_eq!(reg3.arg_types, "null");

    // 非注册行忽略
    assert!(parse_service_reg_line("# comment").is_none());
    assert!(parse_service_reg_line("some.other.property=irrelevant").is_none());
    assert!(parse_service_reg_line("wt.services.foo=bar").is_none());
}

#[test]
fn datautility_contains_match_case_insensitive() {
    let env = cli_env();
    env.handler(|cmd| {
        // dev profile 是 linux：应走 grep -F 且只扫 service.properties 单文件
        assert!(cmd.contains("grep -F"));
        assert!(cmd.contains("/opt/ptc/Windchill_12.0/codebase/service.properties"));
        Some(ok(SVC_PROPS))
    });
    let q = DataUtilityQuery {
        name: "mpmlname".into(),
        ..Default::default()
    };
    let payload = diag::datautility_payload(&q).unwrap();
    assert_eq!(payload["count"], 1);
    assert_eq!(payload["registered_total"], 2);
    assert_eq!(payload["match_mode"], "contains");
    assert_eq!(payload["matches"][0]["selector"], "mpmlName");
    assert_eq!(
        payload["matches"][0]["service_class"],
        "com.ptc.windchill.mpml.client.MpmlNameDataUtility"
    );
    assert_eq!(payload["matches"][0]["instantiation"], "duplicate");
    assert!(payload.get("hint").is_none());
}

#[test]
fn datautility_matches_by_class_fragment() {
    let env = cli_env();
    env.handler(|_| Some(ok(SVC_PROPS)));
    let q = DataUtilityQuery {
        name: "optimization.mvc".into(),
        ..Default::default()
    };
    let payload = diag::datautility_payload(&q).unwrap();
    assert_eq!(payload["count"], 1);
    assert_eq!(payload["matches"][0]["selector"], "FolderDataUtility");
}

#[test]
fn datautility_exact_is_case_sensitive() {
    let env = cli_env();
    env.handler(|_| Some(ok(SVC_PROPS)));
    // 大小写不一致 → exact 不命中，但仍是成功输出（count=0 + hint）
    let q = DataUtilityQuery {
        name: "mpmlname".into(),
        exact: true,
        ..Default::default()
    };
    let payload = diag::datautility_payload(&q).unwrap();
    assert_eq!(payload["count"], 0);
    assert!(
        payload["hint"]
            .as_str()
            .unwrap()
            .contains("xconfmanager -p")
    );
    // 精确大小写 → 命中
    let q = DataUtilityQuery {
        name: "mpmlName".into(),
        exact: true,
        ..Default::default()
    };
    let payload = diag::datautility_payload(&q).unwrap();
    assert_eq!(payload["count"], 1);
}

#[test]
fn datautility_missing_service_properties_errors() {
    let env = cli_env();
    env.handler(|_| {
        Some(windchill_cli::ssh::ExecResult {
            stdout: String::new(),
            stderr: "No such file".into(),
            exit_code: 2, // grep/findstr 的"文件不存在"
        })
    });
    let q = DataUtilityQuery {
        name: "x".into(),
        ..Default::default()
    };
    let err = diag::datautility_payload(&q).unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("service.properties"));
}

#[test]
fn datautility_no_match_exit1_is_ok() {
    let env = cli_env();
    env.handler(|_| {
        Some(windchill_cli::ssh::ExecResult {
            stdout: String::new(),
            stderr: String::new(),
            exit_code: 1, // grep/findstr 的"无命中"
        })
    });
    let q = DataUtilityQuery {
        name: "notRegistered".into(),
        ..Default::default()
    };
    let payload = diag::datautility_payload(&q).unwrap();
    assert_eq!(payload["count"], 0);
    assert_eq!(payload["registered_total"], 0);
    assert!(payload["hint"].as_str().is_some());
}

#[test]
fn datautility_which_chain() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.contains("service.properties") {
            return Some(ok(SVC_PROPS));
        }
        if cmd.contains("wt.util.jmx.Which") {
            assert!(cmd.contains("com/ptc/windchill/mpml/client/MpmlNameDataUtility.class"));
            return Some(ok("/opt/ptc/Windchill_12.0/codebase/com/ptc/windchill/mpml/client/MpmlNameDataUtility.class\n"));
        }
        None
    });
    let q = DataUtilityQuery {
        name: "mpmlName".into(),
        exact: true,
        which: true,
        ..Default::default()
    };
    let payload = diag::datautility_payload(&q).unwrap();
    let which = payload["which"].as_array().unwrap();
    assert_eq!(which.len(), 1);
    assert_eq!(
        which[0]["service_class"],
        "com.ptc.windchill.mpml.client.MpmlNameDataUtility"
    );
    assert_eq!(which[0]["locations"].as_array().unwrap().len(), 1);
}

#[test]
fn datautility_source_search_dedupes() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.contains("service.properties") {
            return Some(ok(SVC_PROPS));
        }
        if cmd.contains("--include") && cmd.contains(".xconf") {
            // 三个搜索根都命中同一文件 → 输出应去重为一条
            return Some(ok("codebase/ext/acme/conf/cust_acme.xconf\n"));
        }
        None // 目录不存在等 → 非零退出，按空处理
    });
    let q = DataUtilityQuery {
        name: "FolderDataUtility".into(),
        exact: true,
        source: true,
        ..Default::default()
    };
    let payload = diag::datautility_payload(&q).unwrap();
    let files = payload["source_files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0], "codebase/ext/acme/conf/cust_acme.xconf");
}

#[test]
fn datautility_source_falls_back_to_raw_query_when_no_match() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.contains("service.properties") {
            return Some(ok("")); // 无任何注册（未合并场景）
        }
        if cmd.contains("--include") {
            // 无命中时应回退用原始查询词搜 xconf（能揪出改后未 -p 合并的声明）
            assert!(cmd.contains("SPStaffResources"));
            return Some(ok("codebase/ext/acme/conf/cust_fai.xconf\n"));
        }
        None
    });
    let q = DataUtilityQuery {
        name: "SPStaffResources".into(),
        exact: true,
        source: true,
        ..Default::default()
    };
    let payload = diag::datautility_payload(&q).unwrap();
    assert_eq!(payload["count"], 0);
    let files = payload["source_files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0], "codebase/ext/acme/conf/cust_fai.xconf");
}
