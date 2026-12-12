//! CLI 冒烟测试：运行真实二进制，保证 main → Outcome::render 的输出链路不断。
//!
//! 这里只做不需要 SSH 的纯本地命令（profile list 等）；需要真实 config 时
//! 用 WC_CONFIG 指向临时文件。

use std::process::Command;

fn wc_path() -> std::path::PathBuf {
    // CARGO_BIN_EXE_wc 由 cargo test 注入
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_wc"))
}

fn run_wc(args: &[&str], config: &str) -> (i32, String, String) {
    let output = Command::new(wc_path())
        .args(args)
        .env("WC_CONFIG", config)
        .output()
        .expect("运行 wc 失败");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn write_config(dir: &std::path::Path) -> String {
    let path = dir.join("config.yaml");
    std::fs::write(
        &path,
        "current: dev\nprofiles:\n  dev:\n    host: h\n    user: u\n    os: linux\n    wt_home: /w\n",
    )
    .unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn profile_list_prints_json() {
    let dir = tempfile::tempdir().unwrap();
    let config = write_config(dir.path());
    let (code, stdout, stderr) = run_wc(&["profile", "list"], &config);
    assert_eq!(code, 0, "stderr: {stderr}");
    // 关键回归：main 必须渲染 Outcome（曾因遗漏 render() 导致零输出）
    assert!(stdout.contains("\"current\": \"dev\""), "stdout: {stdout}");
    assert!(stdout.contains("\"name\": \"dev\""));
}

#[test]
fn profile_use_missing_prints_error_to_stderr() {
    let dir = tempfile::tempdir().unwrap();
    let config = write_config(dir.path());
    let (code, stdout, stderr) = run_wc(&["profile", "use", "nope"], &config);
    assert_eq!(code, 1);
    assert!(stdout.is_empty());
    assert!(stderr.contains("profile 不存在"), "stderr: {stderr}");
}

#[test]
fn shell_dangerous_guard_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    let config = write_config(dir.path());
    let (code, _stdout, stderr) = run_wc(&["shell", "windchill stop"], &config);
    assert_eq!(code, 2);
    assert!(stderr.contains("--yes"), "stderr: {stderr}");
}

#[test]
fn help_lists_all_command_groups() {
    let output = Command::new(wc_path()).arg("--help").output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    for cmd in [
        "profile",
        "init",
        "deploy",
        "shell",
        "server",
        "config",
        "logs",
        "download",
        "fs",
        "which",
        "info-report",
        "project",
        "build",
        "verify",
        "publish",
        "jar",
        "api",
        "test",
        "helper",
        "type",
        "debug",
        "rest",
        "db",
    ] {
        assert!(stdout.contains(cmd), "help 缺少子命令 {cmd}");
    }
    assert!(
        !stdout
            .lines()
            .any(|line| line.split_whitespace().next() == Some("model"))
    );
}
