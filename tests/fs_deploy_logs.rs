//! wc fs 操作 / deploy 护栏 / download / logs（移植 test_fs.py、test_deploy.py、test_download.py、test_logs*.py）。

mod common;

use common::{cli_env, ok};
use windchill_cli::cli::logs::LogsCmd;
use windchill_cli::config;
use windchill_cli::ssh::{AttrKind, RemoteAttr};

fn attr(name: &str, kind: AttrKind, size: Option<u64>) -> RemoteAttr {
    RemoteAttr {
        name: name.into(),
        kind,
        size,
        mtime: Some(1000.0),
    }
}

// ---------------------------------------------------------------- wc deploy

#[test]
fn deploy_jar_inferred_to_codebase() {
    let env = cli_env();
    env.handler(|_| Some(ok("")));
    let dir = tempfile::tempdir().unwrap();
    let jar = dir.path().join("custom.jar");
    std::fs::write(&jar, b"fake-jar").unwrap();
    let payload = windchill_cli::cli::deploy::run_deploy(
        &config::get_profile(Some("dev")).unwrap(),
        &[jar.to_string_lossy().into_owned()],
        None,
        0,
        true,
        false,
    )
    .unwrap();
    assert_eq!(
        payload["remote"],
        "/opt/ptc/Windchill_12.0/deploy/codebase/custom.jar"
    );
    assert_eq!(payload["size"], 8);
    assert!(payload["hint"].as_str().unwrap().contains("重启"));
    assert_eq!(
        env.factory.uploads(),
        vec![(
            jar.to_string_lossy().into_owned(),
            "/opt/ptc/Windchill_12.0/deploy/codebase/custom.jar".to_string()
        )]
    );
}

#[test]
fn deploy_class_inferred_to_codebase() {
    let env = cli_env();
    env.handler(|_| Some(ok("")));
    let dir = tempfile::tempdir().unwrap();
    let cls = dir.path().join("MyAction.class");
    std::fs::write(&cls, b"bytecode").unwrap();
    let payload = windchill_cli::cli::deploy::run_deploy(
        &config::get_profile(Some("dev")).unwrap(),
        &[cls.to_string_lossy().into_owned()],
        None,
        0,
        true,
        false,
    )
    .unwrap();
    assert!(
        payload["remote"]
            .as_str()
            .unwrap()
            .ends_with("deploy/codebase/MyAction.class")
    );
}

#[test]
fn deploy_properties_uploaded_flat_by_default() {
    let env = cli_env();
    env.handler(|_| Some(ok("")));
    let dir = tempfile::tempdir().unwrap();
    let prop = dir.path().join("custom.properties");
    std::fs::write(&prop, "x").unwrap();
    let payload = windchill_cli::cli::deploy::run_deploy(
        &config::get_profile(Some("dev")).unwrap(),
        &[prop.to_string_lossy().into_owned()],
        None,
        0,
        true,
        false,
    )
    .unwrap();
    assert!(
        payload["remote"]
            .as_str()
            .unwrap()
            .ends_with("deploy/custom.properties")
    );
}

#[test]
fn deploy_explicit_target_overrides_inference() {
    let env = cli_env();
    env.handler(|_| Some(ok("")));
    let dir = tempfile::tempdir().unwrap();
    let rb = dir.path().join("actions.rbInfo");
    std::fs::write(&rb, "x").unwrap();
    windchill_cli::cli::deploy::run_deploy(
        &config::get_profile(Some("dev")).unwrap(),
        &[rb.to_string_lossy().into_owned()],
        Some("codebase/com/example/actions.rbInfo"),
        0,
        true,
        false,
    )
    .unwrap();
    assert_eq!(
        env.factory.uploads()[0].1,
        "/opt/ptc/Windchill_12.0/deploy/codebase/com/example/actions.rbInfo"
    );
}

#[test]
fn deploy_missing_local_file() {
    let env = cli_env();
    let err = windchill_cli::cli::deploy::run_deploy(
        &config::get_profile(Some("dev")).unwrap(),
        &["/no/such/file.jar".to_string()],
        None,
        0,
        true,
        false,
    )
    .unwrap_err();
    assert_eq!(err.code, 2);
    assert!(env.factory.uploads().is_empty());
}

#[test]
fn deploy_requires_yes() {
    let env = cli_env();
    let dir = tempfile::tempdir().unwrap();
    let jar = dir.path().join("custom.jar");
    std::fs::write(&jar, b"x").unwrap();
    let err = windchill_cli::cli::deploy::run_deploy(
        &config::get_profile(Some("dev")).unwrap(),
        &[jar.to_string_lossy().into_owned()],
        None,
        0,
        false,
        false,
    )
    .unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--yes"));
    assert_eq!(env.channel_count(), 0);
}

#[test]
fn deploy_protected_requires_force() {
    let env = cli_env();
    let mut p = config::get_profile(Some("dev")).unwrap();
    p.protected = true;
    config::upsert_profile(&p, false).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let jar = dir.path().join("custom.jar");
    std::fs::write(&jar, b"x").unwrap();
    let err = windchill_cli::cli::deploy::run_deploy(
        &config::get_profile(Some("dev")).unwrap(),
        &[jar.to_string_lossy().into_owned()],
        None,
        0,
        true,
        false,
    )
    .unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--force"));

    env.handler(|_| Some(ok("")));
    windchill_cli::cli::deploy::run_deploy(
        &config::get_profile(Some("dev")).unwrap(),
        &[jar.to_string_lossy().into_owned()],
        None,
        0,
        true,
        true,
    )
    .unwrap();
}

#[test]
fn deploy_directory_preserves_structure() {
    let env = cli_env();
    env.handler(|_| Some(ok("")));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("out");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/a.txt"), "a").unwrap();
    std::fs::write(root.join("b.jar"), b"j").unwrap();

    let payload = windchill_cli::cli::deploy::run_deploy(
        &config::get_profile(Some("dev")).unwrap(),
        &[root.to_string_lossy().into_owned()],
        None,
        0,
        true,
        false,
    )
    .unwrap();
    assert_eq!(payload["count"], 2);
    let mut remotes: Vec<String> = env
        .factory
        .uploads()
        .iter()
        .map(|(_, r)| r.clone())
        .collect();
    remotes.sort();
    assert_eq!(
        remotes,
        vec![
            "/opt/ptc/Windchill_12.0/deploy/codebase/b.jar".to_string(),
            "/opt/ptc/Windchill_12.0/deploy/sub/a.txt".to_string(),
        ]
    );
    // 目录内已带 codebase 前缀的 .jar 不重复加前缀
    assert_eq!(payload["total_size"], 2);
}

#[test]
fn deploy_remote_path_conflict_detected() {
    let env = cli_env();
    env.handler(|_| Some(ok("")));
    let dir = tempfile::tempdir().unwrap();
    // 两个目录各含 x/a.txt → 都映射到 deploy/x/a.txt → 冲突
    for name in ["pkg1", "pkg2"] {
        std::fs::create_dir_all(dir.path().join(name).join("x")).unwrap();
        std::fs::write(dir.path().join(name).join("x/a.txt"), "v").unwrap();
    }
    let err = windchill_cli::cli::deploy::run_deploy(
        &config::get_profile(Some("dev")).unwrap(),
        &[
            dir.path().join("pkg1").to_string_lossy().into_owned(),
            dir.path().join("pkg2").to_string_lossy().into_owned(),
        ],
        None,
        0,
        true,
        false,
    )
    .unwrap_err();
    assert!(err.message.contains("多个本地文件映射到同一远端路径"));
}

// ---------------------------------------------------------------- wc fs

fn entries_channel() -> HashMap<String, Vec<RemoteAttr>> {
    let mut m = HashMap::new();
    m.insert(
        "/opt/ptc/Windchill_12.0".to_string(),
        vec![
            attr("codebase", AttrKind::Dir, None),
            attr("README.txt", AttrKind::File, Some(12)),
        ],
    );
    m
}

#[test]
fn fs_ls_lists_sorted_dirs_first() {
    use windchill_cli::cli::fs_cmd::FsCmd;
    let env = cli_env();
    env.factory.set_entries(entries_channel());
    env.handler(|_| Some(ok("")));
    let outcome = FsCmd::Ls {
        path: None,
        limit: 100,
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => {
            let entries = v["entries"].as_array().unwrap();
            assert_eq!(entries[0]["name"], "codebase"); // 目录在前
            assert_eq!(entries[1]["name"], "README.txt");
            assert_eq!(entries[0]["size"], serde_json::Value::Null); // 目录无 size
            assert_eq!(entries[1]["size"], 12);
            assert_eq!(v["count"], 2);
        }
        _ => panic!("应为 Emit"),
    }
}

#[test]
fn fs_ls_limit_truncates() {
    use windchill_cli::cli::fs_cmd::FsCmd;
    let env = cli_env();
    env.factory.set_entries(entries_channel());
    env.handler(|_| Some(ok("")));
    let outcome = FsCmd::Ls {
        path: None,
        limit: 1,
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => {
            assert_eq!(v["count"], 1);
            assert_eq!(v["truncated"], true);
        }
        _ => panic!("应为 Emit"),
    }
}

#[test]
fn fs_stat_reports_kind_and_size() {
    use windchill_cli::cli::fs_cmd::FsCmd;
    let env = cli_env();
    env.handler(|_| Some(ok("")));
    let outcome = FsCmd::Stat {
        path: Some("README.txt".into()),
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => {
            assert_eq!(v["kind"], "file");
            assert_eq!(v["size"], 100); // FakeChannel 缺省 size
            assert_eq!(v["name"], "README.txt");
        }
        _ => panic!("应为 Emit"),
    }
}

#[test]
fn fs_upload_requires_yes() {
    use windchill_cli::cli::fs_cmd::FsCmd;
    let env = cli_env();
    env.handler(|_| Some(ok("")));
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("a.txt");
    std::fs::write(&f, b"x").unwrap();
    let err = FsCmd::Upload {
        local_path: f.to_string_lossy().into_owned(),
        remote_path: "codebase/a.txt".into(),
        yes: false,
        force: false,
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--yes"));
}

#[test]
fn fs_upload_ok_and_mkdirs_parent() {
    use windchill_cli::cli::fs_cmd::FsCmd;
    let env = cli_env();
    env.handler(|_| Some(ok("")));
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("a.txt");
    std::fs::write(&f, b"xyz").unwrap();
    let outcome = FsCmd::Upload {
        local_path: f.to_string_lossy().into_owned(),
        remote_path: "codebase/ext/a.txt".into(),
        yes: true,
        force: false,
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => {
            assert_eq!(v["remote"], "/opt/ptc/Windchill_12.0/codebase/ext/a.txt");
            assert_eq!(v["size_bytes"], 3);
        }
        _ => panic!("应为 Emit"),
    }
    // 先建父目录再上传
    let cmds = env.factory.commands();
    assert!(cmds[0].contains("mkdir -p"));
    assert_eq!(env.factory.uploads().len(), 1);
}

// ---------------------------------------------------------------- wc download

#[test]
fn download_writes_local_file() {
    use windchill_cli::cli::download::DownloadArgs;
    let env = cli_env();
    env.handler(|_| Some(ok("")));
    let outdir = tempfile::tempdir().unwrap();
    let local = outdir.path().join("MethodServer.log");
    let outcome = DownloadArgs {
        remote_path: "logs/MethodServer.log".into(),
        local_path: Some(local.to_string_lossy().into_owned()),
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => {
            assert_eq!(v["remote"], "/opt/ptc/Windchill_12.0/logs/MethodServer.log");
            assert!(v["size_bytes"].as_u64().unwrap() > 0);
        }
        _ => panic!("应为 Emit"),
    }
    assert!(local.exists());
    assert_eq!(env.factory.downloads().len(), 1);
}

// ---------------------------------------------------------------- wc logs

const STATUS_OK: &str = "";

#[test]
fn logs_tail_unknown_component_fails() {
    let env = cli_env();
    env.handler(|_| Some(ok(STATUS_OK)));
    let err = LogsCmd::Tail {
        component: "nosuch".into(),
        lines: 100,
        grep: None,
        previous: false,
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap_err();
    assert_eq!(err.code, 2);
    assert!(err.message.contains("未知日志组件"));
    // 提示里包含预设组件
    assert!(err.message.contains("tomcat"));
}

#[test]
fn logs_tail_fixed_component() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.starts_with("test -f") {
            return Some(ok("")); // 固定路径存在
        }
        if cmd.starts_with("tail -n") {
            return Some(ok("2026-10-17 10:00:00 line1\n2026-10-17 10:00:01 line2\n"));
        }
        Some(ok(""))
    });
    let outcome = LogsCmd::Tail {
        component: "servermanager".into(),
        lines: 200,
        grep: None,
        previous: false,
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => {
            assert_eq!(v["mode"], "fixed");
            assert_eq!(v["file"], "/opt/ptc/Windchill_12.0/logs/ServerManager.log");
            assert_eq!(v["lines"].as_array().unwrap().len(), 2);
        }
        _ => panic!("应为 Emit"),
    }
}

#[test]
fn logs_tail_log4j_latest_match() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.starts_with("ls -1") || cmd.starts_with("dir /b") {
            return Some(ok(
                "MethodServer-2610170930-1-log4j.log\nMethodServer-2610171200-9-log4j.log\n",
            ));
        }
        if cmd.starts_with("tail -n") {
            return Some(ok("ready line\n"));
        }
        Some(ok(""))
    });
    let outcome = LogsCmd::Tail {
        component: "methodserver".into(),
        lines: 10,
        grep: None,
        previous: false,
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => {
            assert_eq!(v["mode"], "latest");
            assert_eq!(
                v["file"],
                "/opt/ptc/Windchill_12.0/logs/MethodServer-2610171200-9-log4j.log"
            );
        }
        _ => panic!("应为 Emit"),
    }
}

#[test]
fn logs_tail_previous_picks_second_latest() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.starts_with("ls -1") || cmd.starts_with("dir /b") {
            return Some(ok(
                "MethodServer-2610170930-1-log4j.log\nMethodServer-2610171200-9-log4j.log\n",
            ));
        }
        if cmd.starts_with("tail -n") {
            return Some(ok("old run\n"));
        }
        Some(ok(""))
    });
    let outcome = LogsCmd::Tail {
        component: "methodserver".into(),
        lines: 10,
        grep: None,
        previous: true,
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => {
            assert_eq!(v["mode"], "previous");
            assert_eq!(
                v["file"],
                "/opt/ptc/Windchill_12.0/logs/MethodServer-2610170930-1-log4j.log"
            );
        }
        _ => panic!("应为 Emit"),
    }
}

#[test]
fn logs_tail_missing_log_file_hints_override() {
    let env = cli_env();
    env.handler(|_| None); // 全部失败
    let err = LogsCmd::Tail {
        component: "servermanager".into(),
        lines: 10,
        grep: None,
        previous: false,
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap_err();
    assert!(err.message.contains("日志文件不存在"));
    assert!(
        err.extra
            .get("hint")
            .and_then(|h| h.as_str())
            .unwrap()
            .contains("logs.<component>")
    );
}

#[test]
fn logs_search_aggregates_components() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.starts_with("test -f") {
            return Some(ok(""));
        }
        if cmd.contains("grep -E") {
            let component_log = if cmd.contains("MethodServer.log") {
                "2026-10-17 10:00:00,1 ERROR oops\n\tat com.foo.Bar.baz(Bar.java:10)\n"
            } else if cmd.contains("ServerManager.log") {
                "2026-10-17 10:00:02,2 ERROR sm-err\n"
            } else {
                ""
            };
            return Some(ok(component_log));
        }
        Some(ok(""))
    });
    let (payload, empty) = windchill_cli::cli::logs::search_payload(
        "ERROR",
        &["methodserver".to_string(), "servermanager".to_string()],
        200,
        None,
        0,
        false,
        1_000_000,
        false,
        false,
        None,
    )
    .unwrap();
    assert!(!empty);
    // 无 since 时原始行全保留：methodserver 2 行（命中 + 堆栈）+ servermanager 1 行
    assert_eq!(payload["total"], 3);
    let matches = payload["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 2);
    let ms = matches
        .iter()
        .find(|m| m["component"] == "methodserver")
        .unwrap();
    assert_eq!(ms["count"], 2);
}

#[test]
fn logs_search_since_filters_old_lines() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.starts_with("test -f") {
            return Some(ok(""));
        }
        if cmd.contains("grep -E") {
            return Some(ok(concat!(
                "2026-10-17 09:00:00,1 ERROR old\n",
                "2026-10-17 10:30:00,3 ERROR recent\n",
                "\tat com.foo.Bar.baz(Bar.java:10)\n",
            )));
        }
        Some(ok(""))
    });
    // since 固定时间点（服务器本地时间语义）
    let (payload, _) = windchill_cli::cli::logs::search_payload(
        "ERROR",
        &["methodserver".to_string()],
        200,
        Some("2026-10-17 10:00"),
        0,
        false,
        1_000_000,
        false,
        false,
        None,
    )
    .unwrap();
    let ms = payload["matches"].as_array().unwrap();
    assert_eq!(ms[0]["count"], 2); // recent + 无时间戳堆栈行
    let lines = ms[0]["lines"].as_array().unwrap();
    assert!(lines[0].as_str().unwrap().contains("recent"));
    assert!(lines[1].as_str().unwrap().contains("at com.foo"));
}

#[test]
fn logs_search_drop_untimestamped() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.starts_with("test -f") {
            return Some(ok(""));
        }
        if cmd.contains("grep -E") {
            return Some(ok(concat!(
                "2026-10-17 10:30:00,3 ERROR recent\n",
                "\tat com.foo.Bar.baz(Bar.java:10)\n",
            )));
        }
        Some(ok(""))
    });
    let (payload, _) = windchill_cli::cli::logs::search_payload(
        "ERROR",
        &["methodserver".to_string()],
        200,
        Some("2026-10-17 10:00"),
        0,
        false,
        1_000_000,
        false,
        true, // drop_untimestamped
        None,
    )
    .unwrap();
    let lines = payload["matches"][0]["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 1);
}

#[test]
fn logs_search_bad_since_fails() {
    let _env = cli_env();
    let err = windchill_cli::cli::logs::search_payload(
        "ERROR",
        &["methodserver".to_string()],
        200,
        Some("next tuesday"),
        0,
        false,
        1_000_000,
        false,
        false,
        None,
    )
    .unwrap_err();
    assert!(err.message.contains("无法解析时间表达式"));
}

#[test]
fn logs_download_all_components_with_skips() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.starts_with("test -f") {
            return Some(ok("")); // 固定路径存在
        }
        if cmd.starts_with("ls -1") || cmd.starts_with("dir /b") {
            return Some(ok("")); // log4j 智能匹配失败 → 回退固定名
        }
        Some(ok(""))
    });
    let outdir = tempfile::tempdir().unwrap();
    let outcome = LogsCmd::Download {
        components: vec!["servermanager".to_string(), "tomcat".to_string()],
        previous: false,
        outdir: Some(outdir.path().to_string_lossy().into_owned()),
        tail: None,
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => {
            let files = v["files"].as_array().unwrap();
            assert_eq!(files.len(), 2);
            assert!(
                files[0]["local"]
                    .as_str()
                    .unwrap()
                    .contains("ServerManager.log")
            );
            // tomcat 在 linux 是 catalina.out
            assert!(
                files[1]["remote"]
                    .as_str()
                    .unwrap()
                    .contains("catalina.out")
            );
        }
        _ => panic!("应为 Emit"),
    }
    assert_eq!(env.factory.downloads().len(), 2);
}

#[test]
fn logs_download_skips_missing_components() {
    let env = cli_env();
    env.handler(|_| None); // 全部不存在
    let outdir = tempfile::tempdir().unwrap();
    let err = LogsCmd::Download {
        components: vec![], // 全部预设组件
        previous: false,
        outdir: Some(outdir.path().to_string_lossy().into_owned()),
        tail: None,
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap_err();
    // 全部被跳过 → 报错并列出原因（对齐 Python 语义）
    assert!(err.message.contains("没有下载到任何日志"));
    let skipped = err.extra.get("skipped").and_then(|v| v.as_array()).unwrap();
    assert_eq!(skipped.len(), 4);
}

#[test]
fn logs_download_explicit_missing_component_fails() {
    let env = cli_env();
    env.handler(|_| None);
    let outdir = tempfile::tempdir().unwrap();
    let err = LogsCmd::Download {
        components: vec!["servermanager".to_string()],
        previous: false,
        outdir: Some(outdir.path().to_string_lossy().into_owned()),
        tail: None,
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap_err();
    assert!(err.message.contains("日志文件不存在"));
}

#[test]
fn logs_download_with_tail_names_file() {
    let env = cli_env();
    env.handler(|cmd| {
        if cmd.starts_with("test -f") {
            return Some(ok(""));
        }
        if cmd.contains("FileStream") || cmd.contains("WriteAllLines") || cmd.contains("> \"") {
            return Some(ok("")); // 远端截取命令成功
        }
        Some(ok(""))
    });
    let outdir = tempfile::tempdir().unwrap();
    let outcome = LogsCmd::Download {
        components: vec!["servermanager".to_string()],
        previous: false,
        outdir: Some(outdir.path().to_string_lossy().into_owned()),
        tail: Some(100),
        profile: None,
        pretty: false,
    }
    .run()
    .unwrap();
    match outcome {
        windchill_cli::cli::Outcome::Emit(v, _) => {
            let local = v["files"][0]["local"].as_str().unwrap();
            assert!(local.contains("ServerManager.tail100.log"));
            assert_eq!(v["files"][0]["tail"], 100);
        }
        _ => panic!("应为 Emit"),
    }
    // 截取后清理远端临时文件
    assert!(
        env.factory
            .commands()
            .iter()
            .any(|c| c.contains("rm -f") && c.contains(".wctail.tmp"))
    );
}

use std::collections::HashMap;
