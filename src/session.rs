//! 按 profile 解析配置并打开 SSH 通道。
//!
//! 供 CLI 与特性模块（build/verify/publish 等）共用，避免特性层反向依赖 cli。
//! 通道工厂可注入：真实运行时用 `SshChannel`；测试注入 Fake，行为对拍不触网。
//!
//! SSH 密码**不**存 profile：由全局 `--ssh-password` 当次传入（见 `set_ssh_password`）。

use std::cell::RefCell;
use std::sync::{Arc, RwLock};

use crate::config;
use crate::config::Profile;
use crate::error::{WcError, WcResult};
use crate::ssh::{Channel, ChannelError, SshChannel};

thread_local! {
    /// 当次命令的 SSH 密码（`--ssh-password`）；不落盘。
    static SSH_PASSWORD: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// 设置当次进程内 SSH 密码覆盖（通常由 `wc --ssh-password` 注入）。
pub fn set_ssh_password(password: Option<String>) {
    SSH_PASSWORD.with(|c| {
        *c.borrow_mut() = password.filter(|s| !s.is_empty());
    });
}

/// 读取当次 `--ssh-password`（供 schtasks 等需要明文的路径）。
pub fn ssh_password_override() -> Option<String> {
    SSH_PASSWORD.with(|c| c.borrow().clone())
}

/// 建立通道所需的参数。
pub struct ChannelParams<'a> {
    pub host: &'a str,
    pub user: &'a str,
    pub port: u16,
    pub password: Option<&'a str>,
    pub key_path: Option<&'a str>,
}

type Factory = dyn Fn(&ChannelParams<'_>) -> Result<Box<dyn Channel>, ChannelError> + Send + Sync;

static FACTORY: RwLock<Option<Arc<Factory>>> = RwLock::new(None);

/// 注入通道工厂（测试用）；传 None 恢复真实实现。
pub fn set_channel_factory(factory: Option<Arc<Factory>>) {
    *FACTORY.write().unwrap_or_else(|e| e.into_inner()) = factory;
}

/// 取 profile；不存在或未初始化时返回 JSON 错误。
pub fn resolve_profile(name: Option<&str>) -> WcResult<Profile> {
    config::get_profile(name)
}

/// 直连建通道（wc init 探测阶段用，密码显式传入，不走 profile）。
pub fn connect_channel(params: &ChannelParams<'_>) -> Result<Box<dyn Channel>, ChannelError> {
    if let Some(factory) = FACTORY.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return factory(params);
    }
    SshChannel::connect(
        params.host,
        params.user,
        params.port,
        params.password,
        params.key_path,
    )
    .map(|c| Box::new(c) as Box<dyn Channel>)
}

/// 按 profile 建立 SSH 通道。
///
/// 密码认证时只用当次 `--ssh-password`（不读、不写 config.yaml）。
pub fn open_channel(profile: &Profile) -> WcResult<Box<dyn Channel>> {
    let password = ssh_password_override();
    if profile.auth == "password" && profile.key_path.is_none() && password.is_none() {
        return Err(WcError::msg(format!(
            "profile [{}] 需要 SSH 密码：请向用户索要后，在本命令加 `--ssh-password <明文>` \
             （不写入 config.yaml；可写在项目 AGENTS.md，由 agent 读取后传入）",
            profile.name
        ))
        .with_code(2));
    }
    connect_channel(&ChannelParams {
        host: &profile.host,
        user: &profile.user,
        port: profile.port as u16,
        password: password.as_deref(),
        key_path: profile.key_path.as_deref(),
    })
    .map_err(|e| {
        WcError::msg(format!(
            "SSH 连接失败 {}@{}:{}: {e}",
            profile.user, profile.host, profile.port
        ))
    })
}

/// 便捷封装：一次 exec 后必关通道（对应 commands/common.py 的 exec_remote）。
pub fn exec_remote(
    profile: &Profile,
    cmd: &str,
    timeout_secs: Option<u64>,
) -> WcResult<crate::ssh::ExecResult> {
    let channel = open_channel(profile)?;
    let res = channel.exec(cmd, timeout_secs);
    channel.close();
    Ok(res)
}
