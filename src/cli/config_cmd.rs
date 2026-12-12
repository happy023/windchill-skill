//! `wc config`：xconfmanager 配置读写。

use clap::Subcommand;
use serde_json::{Map, Value, json};

use crate::cli::common::MAX_READ_FILE_BYTES;
use crate::error::{WcError, WcResult};
use crate::guard;
use crate::remote;
use crate::session;
use crate::ssh::Channel;
use crate::xconf;

/// `wc config` 子命令。
#[derive(Subcommand, Debug)]
pub enum ConfigCmd {
    /// 查询属性值（xconfmanager -p），输出属性所在 properties 文件与值
    Get {
        /// 属性名，如 wt.http.verbose
        key: String,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 修改属性（xconfmanager -s <key>=<value> -p），输出修改前后的值
    Set {
        key: String,
        value: String,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 多值属性追加一项（xconfmanager --add KEY=VALUE -t TARGET -p）
    Add {
        key: String,
        /// 要追加的一项值
        value: String,
        /// 目标 properties 相对/绝对路径，如 codebase/wt.properties
        #[arg(short = 't', long)]
        target: String,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 多值属性删除一项（xconfmanager --remove KEY=VALUE -t TARGET -p）
    Remove {
        key: String,
        /// 要删除的一项值
        value: String,
        #[arg(short = 't', long)]
        target: String,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 读取远端配置文件内容（超过 1MB 拒绝，改用 wc shell + tail/grep）
    ReadFile {
        /// 配置文件路径（绝对路径，或相对 WT_HOME）
        path: String,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
}

impl ConfigCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            ConfigCmd::Get {
                key,
                profile,
                pretty,
            } => {
                get_payload(key, profile.as_deref()).map(|v| crate::cli::Outcome::Emit(v, *pretty))
            }
            ConfigCmd::Set {
                key,
                value,
                yes,
                force,
                profile,
                pretty,
            } => set_payload(key, value, *yes, *force, profile.as_deref())
                .map(|v| crate::cli::Outcome::Emit(v, *pretty)),
            ConfigCmd::Add {
                key,
                value,
                target,
                yes,
                force,
                profile,
                pretty,
            } => add_payload(key, value, target, *yes, *force, profile.as_deref())
                .map(|v| crate::cli::Outcome::Emit(v, *pretty)),
            ConfigCmd::Remove {
                key,
                value,
                target,
                yes,
                force,
                profile,
                pretty,
            } => remove_payload(key, value, target, *yes, *force, profile.as_deref())
                .map(|v| crate::cli::Outcome::Emit(v, *pretty)),
            ConfigCmd::ReadFile {
                path,
                profile,
                pretty,
            } => read_file_payload(path, profile.as_deref())
                .map(|v| crate::cli::Outcome::Emit(v, *pretty)),
        }
    }
}

/// 在已打开的通道上执行 xconfmanager -p 并解析；命令失败或解析失败返回 None。
pub fn xconf_get(
    channel: &dyn Channel,
    p: &crate::config::Profile,
    key: &str,
) -> Option<xconf::XConfEntry> {
    let cmd = remote::wrap_in_wt_home(
        &p.os,
        &p.wt_home,
        &remote::xconf_get_cmd(&p.os, &p.wt_home, key, None),
    );
    let res = channel.exec(&cmd, Some(120));
    if res.exit_code != 0 {
        return None;
    }
    xconf::parse_get(&res.stdout, key)
}

/// `wc config get` 核心：返回负载。
pub fn get_payload(key: &str, profile: Option<&str>) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    let channel = session::open_channel(&p)?;
    let parsed = xconf_get(channel.as_ref(), &p, key);
    channel.close();
    let Some(parsed) = parsed else {
        return Err(
            WcError::msg(format!("查询属性失败或无法解析输出: {key}")).with_extra("key", key)
        );
    };
    let mut payload = Map::new();
    payload.insert("profile".into(), json!(p.name));
    if let Value::Object(rest) = parsed.to_json() {
        payload.extend(rest);
    }
    Ok(Value::Object(payload))
}

/// `wc config set` 核心：返回修改前后的值。
pub fn set_payload(
    key: &str,
    value: &str,
    yes: bool,
    force: bool,
    profile: Option<&str>,
) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    guard::require_write_confirm(
        &format!("config set {key}"),
        p.protected,
        &p.name,
        yes,
        force,
    )?;
    let set_cmd = remote::wrap_in_wt_home(
        &p.os,
        &p.wt_home,
        &remote::xconf_set_cmd(&p.os, &p.wt_home, key, value, None),
    );
    let channel = session::open_channel(&p)?;
    let result: WcResult<Value> = (|| {
        let before = xconf_get(channel.as_ref(), &p, key);
        let res = channel.exec(&set_cmd, Some(300));
        if res.exit_code != 0 {
            return Err(WcError::msg(format!(
                "config set 执行失败（exit {}）: {}",
                res.exit_code,
                if res.stderr.trim().is_empty() {
                    res.stdout.trim()
                } else {
                    res.stderr.trim()
                }
            ))
            .with_code(res.exit_code)
            .with_extra("key", key));
        }
        let after = xconf_get(channel.as_ref(), &p, key);
        let command_exit_code = res.exit_code;
        Ok(json!({
            "profile": p.name,
            "key": key,
            "before": before.as_ref().and_then(|e| e.value.clone()),
            "after": after.as_ref().and_then(|e| e.value.clone()),
            "target_file": after.as_ref().or(before.as_ref()).and_then(|e| e.target_file.clone()),
            "command_exit_code": command_exit_code,
        }))
    })();
    channel.close();
    result
}

/// config add/remove 共用：xconfmanager --add|--remove KEY=VALUE -t TARGET -p。
fn list_mutate(
    action: &str,
    key: &str,
    value: &str,
    target: &str,
    yes: bool,
    force: bool,
    profile: Option<&str>,
) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    guard::require_write_confirm(
        &format!("config {action} {key}"),
        p.protected,
        &p.name,
        yes,
        force,
    )?;
    let inner = match action {
        "add" => remote::xconf_add_cmd(&p.os, &p.wt_home, key, value, target, None),
        "remove" => remote::xconf_remove_cmd(&p.os, &p.wt_home, key, value, target, None),
        _ => unreachable!("action 仅 add/remove"),
    };
    let mutate_cmd = remote::wrap_in_wt_home(&p.os, &p.wt_home, &inner);
    let channel = session::open_channel(&p)?;
    let result: WcResult<Value> = (|| {
        let before = xconf_get(channel.as_ref(), &p, key);
        let res = channel.exec(&mutate_cmd, Some(300));
        if res.exit_code != 0 {
            return Err(WcError::msg(format!(
                "config {action} 执行失败（exit {}）: {}",
                res.exit_code,
                if res.stderr.trim().is_empty() {
                    res.stdout.trim()
                } else {
                    res.stderr.trim()
                }
            ))
            .with_code(res.exit_code)
            .with_extra("key", key)
            .with_extra("target", target));
        }
        let after = xconf_get(channel.as_ref(), &p, key);
        let command_exit_code = res.exit_code;
        let stdout = res.stdout.trim().to_string();
        Ok(json!({
            "profile": p.name,
            "action": action,
            "key": key,
            "value": value,
            "target": target,
            "before": before.as_ref().and_then(|e| e.value.clone()),
            "after": after.as_ref().and_then(|e| e.value.clone()),
            "command_exit_code": command_exit_code,
            "stdout": if stdout.is_empty() { None } else { Some(stdout) },
        }))
    })();
    channel.close();
    result
}

/// `wc config add` 核心：多值属性追加一项。
pub fn add_payload(
    key: &str,
    value: &str,
    target: &str,
    yes: bool,
    force: bool,
    profile: Option<&str>,
) -> WcResult<Value> {
    list_mutate("add", key, value, target, yes, force, profile)
}

/// `wc config remove` 核心：多值属性删除一项。
pub fn remove_payload(
    key: &str,
    value: &str,
    target: &str,
    yes: bool,
    force: bool,
    profile: Option<&str>,
) -> WcResult<Value> {
    list_mutate("remove", key, value, target, yes, force, profile)
}

/// `wc config read-file` 核心：读取远端配置文件内容（超过 1MB 拒绝）。
pub fn read_file_payload(path: &str, profile: Option<&str>) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    let full = remote::resolve_path(&p.os, &p.wt_home, path);
    let sres = session::exec_remote(&p, &remote::file_size_cmd(&p.os, &full), Some(30))?;
    let size_str = sres.stdout.trim().to_string();
    if sres.exit_code != 0 || size_str.parse::<u64>().is_err() {
        return Err(
            WcError::msg(format!("读不到文件（不存在或无权限）: {full}"))
                .with_extra("path", full.as_str()),
        );
    }
    let size: i64 = size_str.parse().unwrap_or(0);
    if size > MAX_READ_FILE_BYTES {
        return Err(WcError::msg(format!(
            "文件 {full} 大小 {size} 字节超过 1MB 上限，请改用 wc shell 配合 tail/grep 分段读取"
        ))
        .with_extra("path", full.as_str())
        .with_extra("size", size)
        .with_extra("hint", format!("wc shell \"tail -n 200 {full}\"")));
    }
    let res = session::exec_remote(&p, &remote::read_file(&p.os, &full), Some(60))?;
    if res.exit_code != 0 {
        return Err(WcError::msg(format!(
            "读取文件失败（exit {}）: {}",
            res.exit_code,
            res.stderr.trim()
        ))
        .with_code(res.exit_code)
        .with_extra("path", full.as_str()));
    }
    Ok(json!({"profile": p.name, "path": full, "size": size, "content": res.stdout}))
}
