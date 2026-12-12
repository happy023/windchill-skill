//! `wc init` / `wc profile`：多环境 profile 管理。

use std::path::Path;

use clap::Subcommand;
use serde_json::{Map, Value, json};

use crate::config;
use crate::error::{WcError, WcResult};
use crate::probe;
use crate::session;

/// init 探测建档核心（顶级 wc init 与 wc profile add 共用）。
#[allow(clippy::too_many_arguments)]
pub fn init_payload(
    host: &str,
    user: &str,
    name: &str,
    port: u16,
    password: Option<&str>,
    key: Option<&str>,
    wt_home: Option<&str>,
    protected: bool,
    set_current: bool,
    project_root: Option<&str>,
) -> WcResult<Value> {
    do_init(
        host,
        user,
        name,
        port,
        password,
        key,
        wt_home,
        protected,
        set_current,
        project_root,
    )
}

#[derive(Subcommand, Debug)]
pub enum ProfileCmd {
    /// 手动添加 profile（内部复用 init 探测流程，不切换 current）
    Add {
        host: String,
        #[arg(short = 'u', long)]
        user: String,
        /// profile 名
        #[arg(short = 'n', long)]
        name: String,
        #[arg(long, default_value_t = 22)]
        port: u16,
        /// SSH 密码明文（仅本次连通探测，不写入 config.yaml）
        #[arg(long)]
        password: Option<String>,
        #[arg(short = 'k', long)]
        key: Option<String>,
        #[arg(long)]
        wt_home: Option<String>,
        #[arg(long)]
        protected: bool,
        #[arg(short = 'P', long)]
        project_root: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 列出全部 profile
    List {
        #[arg(long)]
        pretty: bool,
    },
    /// 切换 current profile
    Use {
        name: String,
        #[arg(long)]
        pretty: bool,
    },
    /// 查看 profile 详情（不含任何密码）
    Show {
        name: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 打印本机唯一配置文件路径（~/.windchill-skill/config.yaml）
    Path {
        #[arg(long)]
        pretty: bool,
    },
    /// 局部更新已有 profile（不重跑 SSH 探测）
    Set {
        /// profile 名（缺省 current）
        name: Option<String>,
        #[arg(long)]
        host: Option<String>,
        #[arg(short = 'u', long)]
        user: Option<String>,
        #[arg(long)]
        port: Option<u16>,
        #[arg(long)]
        wt_home: Option<String>,
        #[arg(short = 'k', long)]
        key: Option<String>,
        /// 清除私钥路径
        #[arg(long)]
        clear_key: bool,
        #[arg(long)]
        protected: Option<bool>,
        #[arg(long)]
        db_type: Option<String>,
        #[arg(long)]
        db_url: Option<String>,
        #[arg(long)]
        db_user: Option<String>,
        #[arg(long)]
        db_oracle_lib_dir: Option<String>,
        #[arg(long)]
        rest_base_url: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
}

fn detect_project_draft(project_root: Option<&str>) -> (Value, Option<String>) {
    let Some(root) = project_root.map(str::trim).filter(|s| !s.is_empty()) else {
        return (json!({}), None);
    };
    let root_path = Path::new(root);
    if !root_path.is_dir() {
        return (
            json!({}),
            Some(format!("project.root={root} 不是目录，已跳过构建探测")),
        );
    }
    let detected = config::detect_build_files(root);
    let mut draft = Map::new();
    draft.insert("root".into(), json!(root));
    if let Some(cmds) = detected.get("commands").cloned() {
        draft.insert("commands".into(), cmds);
    }
    (Value::Object(draft), None)
}

fn pending_items(profile: &config::Profile) -> Vec<String> {
    let mut pending = Vec::new();
    if profile.key_path.is_none() {
        pending
            .push("SSH：后续命令加 --ssh-password <明文>（不落盘；可写在项目 AGENTS.md）".into());
    }
    if profile.db.as_object().is_none_or(|m| m.is_empty()) {
        pending.push("db（重新 wc init 或手工补 db.url/type/user）".into());
    }
    if profile.debug.as_object().is_none_or(|m| m.is_empty()) {
        pending.push("debug.servers（wc debug hot-deploy 使用；先 wc debug probe）".into());
    }
    pending
}

fn note(msg: &str) {
    eprintln!("{msg}");
}

/// init 探测建档。
#[allow(clippy::too_many_arguments)]
fn do_init(
    host: &str,
    user: &str,
    name: &str,
    port: u16,
    password: Option<&str>,
    key: Option<&str>,
    wt_home: Option<&str>,
    protected: bool,
    set_current: bool,
    project_root: Option<&str>,
) -> WcResult<Value> {
    let password = password.filter(|s| !s.is_empty());
    if password.is_none() && key.is_none() {
        return Err(WcError::msg(
            "未提供 SSH 认证方式：请向用户索要 SSH 密码后使用 --password <明文>，或使用 --key <私钥路径>",
        )
        .with_code(2));
    }

    let channel = match session::connect_channel(&session::ChannelParams {
        host,
        user,
        port,
        password,
        key_path: key,
    }) {
        Ok(c) => c,
        Err(e) => {
            let mut msg = e.to_string();
            if msg.contains("No authentication methods available") {
                msg = "未提供有效的 SSH 认证方式，请使用 --password <明文> 或 --key".to_string();
            }
            return Err(WcError::msg(format!(
                "SSH 连接失败 {user}@{host}:{port}: {msg}"
            )));
        }
    };

    let info = match probe::run_probe(channel.as_ref(), wt_home) {
        Ok(info) => info,
        Err(e) => {
            channel.close();
            return Err(e);
        }
    };
    channel.close();

    let auth = if password.is_some() {
        "password"
    } else if key.is_some() {
        "key"
    } else {
        "agent"
    };
    let os_type = info["os"].as_str().unwrap_or("").to_string();
    let wt_home_found = info["wt_home"].as_str().unwrap_or("").to_string();
    let windchill_version = info["windchill_version"].as_str().unwrap_or("").to_string();
    let helper_status = info["helper"]
        .as_str()
        .unwrap_or("not_deployed")
        .to_string();

    let mut profile = config::Profile {
        name: name.to_string(),
        host: host.to_string(),
        user: user.to_string(),
        port: port as i64,
        os: os_type.clone(),
        auth: auth.to_string(),
        key_path: key.map(str::to_string),
        // 密码不当次写入 config.yaml；后续命令用全局 --ssh-password
        password: None,
        wt_home: wt_home_found.clone(),
        windchill_version: windchill_version.clone(),
        protected,
        helper: helper_status.clone(),
        ..Default::default()
    };
    if let Some(db) = info.get("db").filter(|d| !d.is_null()) {
        profile.db = db.clone();
    }

    let mut warnings: Vec<String> = info["warnings"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|w| w.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let (project_draft, project_hint) = detect_project_draft(project_root);
    if !project_draft.as_object().is_none_or(Map::is_empty) {
        let mut merged = profile.project.clone();
        if let (Value::Object(m), Value::Object(d)) = (&mut merged, &project_draft) {
            for (k, v) in d {
                m.insert(k.clone(), v.clone());
            }
        }
        profile.project = merged;
        let build_cmd = project_draft
            .get("commands")
            .and_then(|c| c.get("build"))
            .and_then(Value::as_str);
        if let Some(bc) = build_cmd {
            profile.commands["build"] = json!(bc);
        }
    }
    if let Some(hint) = project_hint {
        warnings.push(hint);
    }

    config::upsert_profile(&profile, set_current)?;

    let pending = pending_items(&profile);
    let db = info.get("db").filter(|d| !d.is_null());
    let db_type = db
        .and_then(|d| d.get("type"))
        .cloned()
        .unwrap_or(Value::Null);
    let db_url = db
        .and_then(|d| d.get("url"))
        .cloned()
        .unwrap_or(Value::Null);
    let current = config::load_config()?
        .get("current")
        .cloned()
        .unwrap_or(Value::Null);
    let payload = json!({
            "profile": name,
            "current": current,
            "host": host,
            "user": user,
            "os": os_type,
            "wt_home": wt_home_found,
            "windchill_version": windchill_version,
            "db": {"type": db_type, "url": db_url},
            "helper": helper_status,
            "project": {
                "root": if profile.project.as_object().is_none_or(Map::is_empty) { Value::Null } else { profile.project.get("root").cloned().unwrap_or(Value::Null) },
                "commands": profile.project.get("commands").cloned().unwrap_or(json!({})),
            },
            "pending": pending,
            "warnings": warnings,
            "config_path": config::config_path().to_string_lossy(),
            "ssh_password_saved": false,
            "hint": if password.is_some() {
                "SSH 密码仅用于本次 init，未写入 config；之后请用 wc --ssh-password <明文> ..."
            } else {
                "后续可用私钥认证，或命令加 --ssh-password"
            },
    });
    for w in &warnings {
        note(&format!("⚠ {w}"));
    }
    Ok(payload)
}

impl ProfileCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            ProfileCmd::Add {
                host,
                user,
                name,
                port,
                password,
                key,
                wt_home,
                protected,
                project_root,
                pretty,
            } => do_init(
                host,
                user,
                name,
                *port,
                password.as_deref(),
                key.as_deref(),
                wt_home.as_deref(),
                *protected,
                false,
                project_root.as_deref(),
            )
            .map(|v| crate::cli::Outcome::Emit(v, *pretty)),
            ProfileCmd::List { pretty } => {
                config::list_profiles().map(|v| crate::cli::Outcome::Emit(v, *pretty))
            }
            ProfileCmd::Use { name, pretty } => {
                config::use_profile(name)?;
                Ok(crate::cli::Outcome::Emit(
                    json!({ "current": name }),
                    *pretty,
                ))
            }
            ProfileCmd::Show { name, pretty } => {
                let profile = config::get_profile(name.as_deref())?;
                let mut data = config::profile_public_view(&profile);
                if let Some(obj) = data.as_object_mut()
                    && let Some(p) = obj.get("config_path").cloned()
                {
                    obj.insert("config_file".into(), p);
                }
                Ok(crate::cli::Outcome::Emit(data, *pretty))
            }
            ProfileCmd::Path { pretty } => Ok(crate::cli::Outcome::Emit(
                json!({
                    "config_path": config::config_path().to_string_lossy(),
                }),
                *pretty,
            )),
            ProfileCmd::Set {
                name,
                host,
                user,
                port,
                wt_home,
                key,
                clear_key,
                protected,
                db_type,
                db_url,
                db_user,
                db_oracle_lib_dir,
                rest_base_url,
                pretty,
            } => {
                let opts = config::ProfileSetOpts {
                    name: name.clone(),
                    host: host.clone(),
                    user: user.clone(),
                    port: *port,
                    wt_home: wt_home.clone(),
                    key_path: key.clone(),
                    clear_key: *clear_key,
                    protected: *protected,
                    ssh_password: None,
                    db_type: db_type.clone(),
                    db_url: db_url.clone(),
                    db_user: db_user.clone(),
                    db_password: None,
                    db_oracle_lib_dir: db_oracle_lib_dir.clone(),
                    rest_base_url: rest_base_url.clone(),
                    rest_password: None,
                };
                config::set_profile(opts).map(|v| crate::cli::Outcome::Emit(v, *pretty))
            }
        }
    }
}
