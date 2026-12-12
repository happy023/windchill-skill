//! 远程构建模块：SSH 到服务器，在 deploy_dir 下用 windchill 环境执行构建。

use serde_json::{Value, json};

use crate::config;
use crate::error::{WcError, WcResult};
use crate::helper::WindchillShell;
use crate::remote;
use crate::session;

/// 拼装远端构建命令：有 --clean 且配置了 build.clean 时为 ``clean && build``。
pub fn compose_build_shell_cmd(build_cmd: &str, clean: bool, clean_cmd: Option<&str>) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if clean && let Some(c) = clean_cmd {
        parts.push(c);
    }
    parts.push(build_cmd);
    parts.join(" && ")
}

fn stderr_note(msg: &str) {
    // 实时进度仅在交互终端输出，避免污染 agent/测试的 stdout/stderr 捕获
    if std::io::IsTerminal::is_terminal(&std::io::stderr()) {
        eprint!("{msg}");
    }
}

/// Windows：非交互 exec，管道传命令给 windchill shell。
///
/// windchill shell 是交互式程序，通过 echo 多行命令 + 管道实现非交互执行。
pub fn build_windows(
    channel: &dyn crate::ssh::Channel,
    wt_home: &str,
    build_dir: &str,
    cmd: &str,
    windchill_path: &str,
    timeout: u64,
) -> String {
    let wrapped = format!(
        "set \"WT_HOME={wt_home}\" && \
         (echo cd /d \"{build_dir}\" & echo {cmd} & echo exit) | \
         \"{windchill_path}\" shell"
    );
    let res = channel.exec(&wrapped, Some(timeout));
    if !res.stdout.is_empty() {
        stderr_note(&res.stdout);
    }
    if !res.stderr.is_empty() {
        stderr_note(&res.stderr);
    }
    format!("{}\n{}", res.stdout, res.stderr).trim().to_string()
}

/// Linux：交互式 windchill shell，可实时输出进度。
pub fn build_linux(
    channel: &dyn crate::ssh::Channel,
    os_type: &str,
    wt_home: &str,
    build_dir: &str,
    cmd: &str,
    windchill_path: &str,
    timeout: u64,
) -> WcResult<String> {
    let mut shell =
        WindchillShell::open(channel, os_type, wt_home, windchill_path).map_err(WcError::from)?;
    let full_cmd = format!("cd \"{build_dir}\" && {cmd}");
    let result = shell.run(
        &full_cmd,
        timeout,
        false,
        Some(&mut |chunk: &str| stderr_note(chunk)),
    );
    shell.close();
    result.map_err(WcError::from)
}

/// SSH 到远端，在 deploy_dir 下通过 windchill 环境执行构建命令。
///
/// 远端工作目录：WT_HOME/<deploy_dir>（或 --cwd/commands.build.cwd 覆盖）
/// Windows 走非交互管道；Linux 走交互式 windchill shell。
pub fn build(
    profile_name: Option<&str>,
    target: Option<&str>,
    clean: bool,
    tail_lines: usize,
    timeout: u64,
    cwd: Option<&str>,
) -> WcResult<Value> {
    let p = config::get_profile(profile_name)?;

    // 确定构建工作目录（远端路径，相对 WT_HOME）
    let cwd = cwd
        .map(str::to_string)
        .or_else(|| p.command("build.cwd").map(str::to_string));
    let build_dir = match &cwd {
        Some(c) => {
            let parts: Vec<&str> = c
                .trim_matches(['/', '\\'])
                .split(['/', '\\'])
                .filter(|s| !s.is_empty())
                .collect();
            let mut all = vec![p.wt_home.as_str()];
            all.extend(parts);
            remote::join(&p.os, &all)
        }
        None => {
            let deploy_dir = if p.deploy_dir.is_empty() {
                "deploy"
            } else {
                &p.deploy_dir
            };
            remote::join(&p.os, &[&p.wt_home, deploy_dir])
        }
    };

    // 确定构建命令（commands 键为扁平点号形式：build / build.<target>）
    let cmd = match target {
        Some(t) => p
            .command(&format!("build.{t}"))
            .map(str::to_string)
            .or_else(|| p.command("build").map(str::to_string)),
        None => p.command("build").map(str::to_string),
    };
    let Some(cmd) = cmd else {
        return Err(WcError::msg(format!(
            "profile [{}] 未配置 commands.build，请在 config.yaml 中设置（如 ant jc）",
            p.name
        ))
        .with_code(2));
    };

    let shell_cmd = compose_build_shell_cmd(&cmd, clean, p.command("build.clean"));

    let channel = session::open_channel(&p)?;

    let windchill_path = remote::find_windchill_bin(channel.as_ref(), &p.os, &p.wt_home);
    let Some(windchill_path) = windchill_path else {
        channel.close();
        return Err(
            WcError::msg(format!("WT_HOME 下未找到 windchill 命令: {}", p.wt_home)).with_code(2),
        );
    };

    let start = std::time::Instant::now();
    let output_text = if remote::is_windows(&p.os) {
        build_windows(
            channel.as_ref(),
            &p.wt_home,
            &build_dir,
            &shell_cmd,
            &windchill_path,
            timeout,
        )
    } else {
        let r = build_linux(
            channel.as_ref(),
            &p.os,
            &p.wt_home,
            &build_dir,
            &shell_cmd,
            &windchill_path,
            timeout,
        );
        channel.close();
        r?
    };
    if remote::is_windows(&p.os) {
        channel.close();
    }
    let duration_ms = start.elapsed().as_millis() as u64;

    let lines: Vec<&str> = output_text.lines().collect();
    let tail: Vec<String> = if lines.len() > tail_lines {
        lines[lines.len() - tail_lines..]
            .iter()
            .map(|s| s.to_string())
            .collect()
    } else {
        lines.iter().map(|s| s.to_string()).collect()
    };

    // 检测构建是否失败
    let head3: String = tail.iter().take(3).cloned().collect::<Vec<_>>().join("");
    let ok = !output_text.contains("BUILD FAILED") && !head3.contains("FAILED");

    Ok(json!({
        "profile": p.name,
        "host": p.host,
        "cwd": build_dir,
        "command": shell_cmd,
        "duration_ms": duration_ms,
        "output_tail": tail,
        "output_truncated": lines.len() > tail_lines,
        "ok": ok,
    }))
}
