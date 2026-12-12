//! `wc debug`：JVM remote debug 连接、单文件编译与热部署。

use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use clap::Subcommand;
use serde_json::{Map, Value, json};

use crate::config;
use crate::debug;
use crate::error::{WcError, WcResult};
use crate::guard;
use crate::session;
use crate::ssh::Channel;

use super::config_cmd;

fn debug_servers_example(host: &str) -> Value {
    json!({
        "debug": {
            "servers": [
                {"name": "methodserver", "host": host, "port": 9000},
                {"name": "background", "host": host, "port": 9001},
            ]
        },
        "note": "port 必须是现场 JDWP 端口（来自 MethodServer.debug.args → param.N 的 address=）；先跑 wc debug probe，不要猜 8787"
    })
}

/// `wc debug list` 核心。
pub fn list_payload(profile: Option<&str>) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    let servers = config::get_debug_servers(&p);
    if servers.is_empty() {
        return Err(WcError::msg(format!(
            "profile [{}] 未配置 debug.servers；先 wc debug probe 解析现场 JDWP 端口，再写入 config.yaml，例如:",
            p.name
        ))
        .with_code(2)
        .with_extra("example", debug_servers_example(&p.host))
        .with_extra("hint", "8787 不是 Windchill 默认端口；以 probe 结果为准"));
    }
    Ok((
        json!({
            "profile": p.name,
            "servers": servers.iter().map(|s| json!({
                "name": s.name, "host": s.host, "port": s.port,
            })).collect::<Vec<_>>(),
        }),
        true,
    ))
}

/// 解析某一角色（MethodServer / BackgroundMethodServer）的 JDWP 配置。
fn probe_role(channel: &dyn Channel, p: &config::Profile, role: &str) -> Value {
    let debug_key = format!("wt.manager.cmd.{role}.debug.args");
    let entry = config_cmd::xconf_get(channel, p, &debug_key);
    let raw = entry.as_ref().and_then(|e| e.value.clone());
    let mut resolved_key = debug_key.clone();
    let mut agent = raw.clone();
    let mut param_ref: Option<u32> = None;

    if let Some(ref v) = raw
        && let Some(n) = debug::parse_param_ref(v)
    {
        param_ref = Some(n);
        let param_key = format!("wt.manager.cmd.{role}.param.{n}");
        resolved_key = param_key.clone();
        agent = config_cmd::xconf_get(channel, p, &param_key).and_then(|e| e.value);
    }

    let port = agent.as_deref().and_then(debug::parse_jdwp_port);
    let listening = port.map(|port| check_port_listening(channel, &p.os, port));

    json!({
        "role": role,
        "debug_args_key": debug_key,
        "debug_args_value": raw,
        "param_ref": param_ref,
        "resolved_key": resolved_key,
        "agent_args": agent,
        "port": port,
        "listening": listening,
    })
}

fn check_port_listening(channel: &dyn Channel, os: &str, port: u16) -> Value {
    // OS 级探测，不进 WT_HOME wrap
    let cmd = if os.eq_ignore_ascii_case("windows") {
        format!("cmd /c \"netstat -ano | findstr :{port} | findstr LISTENING\"")
    } else {
        format!(
            "ss -lnt 2>/dev/null | grep -E ':{port}([[:space:]]|$)' || netstat -lnt 2>/dev/null | grep -E ':{port}([[:space:]]|$)' || true"
        )
    };
    let res = channel.exec(&cmd, Some(60));
    let out = format!("{}{}", res.stdout, res.stderr);
    let suffix = format!(":{port}");
    let listening = res.stdout.lines().any(|line| {
        if !os.eq_ignore_ascii_case("windows") {
            return line
                .split_whitespace()
                .any(|field| field.ends_with(&suffix));
        }
        let mut fields = line.split_whitespace();
        matches!(
            (fields.next(), fields.next(), fields.nth(1)),
            (Some("TCP"), Some(local), Some("LISTENING")) if local.ends_with(&suffix)
        )
    });
    json!({
        "port": port,
        "listening": listening,
        "exit_code": res.exit_code,
        "evidence": out.lines().take(5).collect::<Vec<_>>().join("\n"),
    })
}

fn check_local_reachability(host: &str, port: u16) -> Value {
    let reachable = (host, port).to_socket_addrs().is_ok_and(|mut addresses| {
        addresses
            .any(|address| TcpStream::connect_timeout(&address, Duration::from_secs(2)).is_ok())
    });
    json!({"host": host, "port": port, "reachable": reachable})
}

/// `wc debug probe`：解析 JDWP 端口，分别检查远端监听和本机 TCP 连通性。
pub fn probe_payload(profile: Option<&str>) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    let channel = session::open_channel(&p)?;
    let methodserver = probe_role(channel.as_ref(), &p, "MethodServer");
    let background = probe_role(channel.as_ref(), &p, "BackgroundMethodServer");
    channel.close();

    let configured = config::get_debug_servers(&p);
    let ms_port = methodserver["port"]
        .as_u64()
        .and_then(|port| u16::try_from(port).ok());
    let ms_listening = methodserver
        .pointer("/listening/listening")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let configured_methodserver = configured
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case("methodserver"));
    let target_host = configured_methodserver.map_or(p.host.as_str(), |s| s.host.as_str());
    let port_mismatch = configured_methodserver
        .is_some_and(|s| ms_port.is_some_and(|port| s.port != i64::from(port)));
    let client_probe = ms_port.map(|port| check_local_reachability(target_host, port));
    let reachable = client_probe
        .as_ref()
        .and_then(|probe| probe["reachable"].as_bool())
        .unwrap_or(false);
    let hot_deploy_ready = ms_listening && reachable && !port_mismatch;

    let mut hints = vec![match ms_port {
        None => "未解析到 MethodServer JDWP 端口：检查 site.xconf / wt.properties 是否配置了 MethodServer.debug.args 与对应 param.N".to_string(),
        Some(port) if !ms_listening => format!(
            "远端未检测到 JDWP 端口 {port} 监听：检查进程是否已加载 debug.args"
        ),
        Some(port) if !reachable => format!(
            "远端端口 {port} 正在监听，但本机无法连接 {target_host}：请检查 JDWP 绑定地址、网络和防火墙"
        ),
        Some(port) => format!(
            "本机可连接 {target_host}:{port}，请用该地址配置 methodserver 后执行 wc debug hot-deploy --server methodserver"
        ),
    }];
    hints.push(
        "禁止把 8787 当成 Windchill 默认 JDWP 端口；用户要求热部署时，未 ready 不要擅自全量重启"
            .to_string(),
    );

    if port_mismatch {
        hints.push(
            "profile debug.servers 中 methodserver 端口与服务器属性不一致，请按 probe.port 更正"
                .to_string(),
        );
    }

    Ok(json!({
        "profile": p.name,
        "host": p.host,
        "hot_deploy_ready": hot_deploy_ready,
        "client_probe": client_probe,
        "methodserver": methodserver,
        "background": background,
        "configured_servers": configured.iter().map(|s| json!({
            "name": s.name, "host": s.host, "port": s.port,
        })).collect::<Vec<_>>(),
        "suggested_debug": ms_port.map(|port| json!({
            "servers": [{
                "name": "methodserver",
                "host": target_host,
                "port": port,
            }]
        })),
        "hints": hints,
    }))
}

/// `wc debug compile` 核心：远程编译并下载 .class。
pub fn compile_payload(
    source_file: &str,
    output_path: Option<&str>,
    profile: Option<&str>,
    classpath: Option<&str>,
) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    let source_path = crate::fs::resolve_lexical(std::path::Path::new(source_file));
    if !source_path.is_file() {
        return Err(WcError::msg(format!("源文件不存在: {source_file}")).with_code(2));
    }
    if source_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        != Some("java".into())
    {
        return Err(WcError::msg("只支持 .java 源文件编译").with_code(2));
    }

    let channel = session::open_channel(&p)?;
    let result = debug::compile_remote(
        channel.as_ref(),
        &p.os,
        &p.wt_home,
        &source_path.to_string_lossy(),
        &p,
        classpath,
    );
    channel.close();

    if result.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(WcError::msg(
            result
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("编译失败")
                .to_string(),
        )
        .with_extra(
            "class_name",
            result.get("class_name").cloned().unwrap_or(Value::Null),
        ));
    }

    // 将编译产物保存到指定位置
    let local_class_path = match output_path {
        Some(o) => std::path::PathBuf::from(o),
        None => source_path.with_extension("class"),
    };
    let compiled = result["class_file"].as_str().unwrap_or("");
    std::fs::copy(compiled, &local_class_path)
        .map_err(|e| WcError::msg(format!("保存编译产物失败: {e}")))?;

    // 清理临时文件
    let _ = std::fs::remove_file(compiled);
    if let Some(parent) = std::path::Path::new(compiled).parent() {
        let _ = std::fs::remove_dir(parent);
    }

    Ok(json!({
        "profile": p.name,
        "source": source_path.to_string_lossy(),
        "class_name": result["class_name"],
        "output": local_class_path.to_string_lossy(),
        "compile_output": result.get("compile_output").cloned().unwrap_or(json!("")),
    }))
}

/// `wc debug hot-deploy` 核心。
pub fn hot_deploy_payload(
    source_file: &str,
    server: Option<&str>,
    yes: bool,
    force: bool,
    profile: Option<&str>,
    classpath: Option<&str>,
) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;

    // 获取 debug server 配置
    let servers = config::get_debug_servers(&p);
    if servers.is_empty() {
        return Err(WcError::msg(format!(
            "profile [{}] 未配置 debug.servers；先 wc debug probe，再写入真实 JDWP 端口",
            p.name
        ))
        .with_code(2)
        .with_extra("hint", "示例: debug.servers: [{name: methodserver, host: <IP>, port: <probe.port>}]；禁止默认猜 8787")
        .with_extra("example", debug_servers_example(&p.host)));
    }

    let target_server = match server {
        Some(name) => servers
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or_else(|| {
                WcError::msg(format!(
                    "debug server [{name}] 不存在，可用: [{}]",
                    servers
                        .iter()
                        .map(|s| s.name.clone())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
                .with_code(2)
            })?,
        None => servers[0].clone(),
    };

    let source_path = crate::fs::resolve_lexical(std::path::Path::new(source_file));
    if !source_path.is_file() {
        return Err(WcError::msg(format!("源文件不存在: {source_file}")).with_code(2));
    }

    guard::require_write_confirm(
        &format!(
            "hot-deploy {} → {} ({}:{})",
            source_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            target_server.name,
            target_server.host,
            target_server.port
        ),
        p.protected,
        &p.name,
        yes,
        force,
    )?;

    let channel = session::open_channel(&p)?;
    let result = debug::hot_deploy(
        channel.as_ref(),
        &p.os,
        &p.wt_home,
        &source_path.to_string_lossy(),
        &target_server,
        &p,
        None,
        classpath,
    );
    channel.close();

    if result.get("ok").and_then(Value::as_bool) != Some(true) {
        let details: Map<String, Value> = result
            .as_object()
            .map(|m| {
                m.iter()
                    .filter(|(k, _)| k.as_str() != "ok" && k.as_str() != "error")
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default();
        return Err(WcError::msg(
            result
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("热部署失败")
                .to_string(),
        )
        .with_extra_map(details));
    }

    Ok(json!({
        "profile": p.name,
        "source": source_path.to_string_lossy(),
        "class_name": result["class_name"],
        "server": result["server"],
        "host": result["host"],
        "port": result["port"],
        "hotswap": result["hotswap"],
    }))
}

/// `wc debug` 子命令。
#[derive(Subcommand, Debug)]
pub enum DebugCmd {
    /// 从服务器属性解析 JDWP 端口，检查远端监听和本机 TCP 连通性
    Probe {
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 列出 profile 中配置的 debug server 列表
    List {
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 上传单个 Java 源文件到远端编译（使用 Windchill classpath），下载 .class 到本地
    Compile {
        /// 本地 .java 源文件路径
        source_file: String,
        /// 本地输出 .class 文件路径（默认输出到源文件同目录）
        #[arg(short = 'o', long)]
        output: Option<String>,
        /// 追加远端编译依赖路径（Windows 用 ; 分隔，Linux 用 :）
        #[arg(long)]
        classpath: Option<String>,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 远程编译 Java 源文件并通过 JDWP 热替换到运行中的 JVM
    HotDeploy {
        /// 本地 .java 源文件
        source_file: String,
        /// 目标 debug server 名称（默认用 debug.servers 第一个）
        #[arg(short = 's', long)]
        server: Option<String>,
        /// 追加远端编译依赖路径（Windows 用 ; 分隔，Linux 用 :）
        #[arg(long)]
        classpath: Option<String>,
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

impl DebugCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            DebugCmd::Probe { profile, pretty } => {
                probe_payload(profile.as_deref()).map(|v| crate::cli::Outcome::Emit(v, *pretty))
            }
            DebugCmd::List { profile, pretty } => {
                let (payload, _ok) = list_payload(profile.as_deref())?;
                Ok(crate::cli::Outcome::Emit(payload, *pretty))
            }
            DebugCmd::Compile {
                source_file,
                output,
                profile,
                classpath,
                pretty,
            } => compile_payload(
                source_file,
                output.as_deref(),
                profile.as_deref(),
                classpath.as_deref(),
            )
            .map(|v| crate::cli::Outcome::Emit(v, *pretty)),
            DebugCmd::HotDeploy {
                source_file,
                server,
                yes,
                force,
                profile,
                classpath,
                pretty,
            } => hot_deploy_payload(
                source_file,
                server.as_deref(),
                *yes,
                *force,
                profile.as_deref(),
                classpath.as_deref(),
            )
            .map(|v| crate::cli::Outcome::Emit(v, *pretty)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::check_local_reachability;
    use std::net::TcpListener;

    #[test]
    fn client_probe_checks_the_target_address() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert_eq!(
            check_local_reachability("127.0.0.1", port)["reachable"],
            true
        );
        assert_eq!(check_local_reachability("::1", port)["reachable"], false);
    }
}
