//! windchill-cli 库层：供二进制入口与外部调用方（如 agent 框架）复用。
//!
//! 分层（自底向上）：
//! - 纯逻辑：`guard` / `sqlguard` / `logtime` / `status` / `xconf` / `dbprops` / `remote`
//! - 基础设施：`config` / `credentials` / `output` / `error` / `ssh` / `session`
//! - 通道实现：`fs` / `helper` / `rest` / `db` / `debug` 等
//! - 命令层：`cli`（clap 子命令，只做参数解析与编排）

pub mod api;
pub mod build;
pub mod cli;
pub mod config;
pub mod credentials;
pub mod db;
pub mod dbprops;
pub mod debug;
pub mod error;
pub mod fs;
pub mod guard;
pub mod helper;
pub mod jar;
pub mod java_assets;
mod local_file;
pub mod logtime;
pub mod output;
pub mod probe;
pub mod project;
pub mod publish;
pub mod readiness;
pub mod relation;
pub mod remote;
pub mod rest;
pub mod session;
pub mod sqlguard;
pub mod ssh;
pub mod status;
pub mod type_attr_xml;
pub mod verify;
pub mod xconf;

#[cfg(test)]
pub(crate) mod test_support {
    use std::sync::{Mutex, MutexGuard, OnceLock};

    /// 环境变量类测试互斥锁：同进程并行测试共享环境，需串行。
    pub fn env_lock() -> MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_env(key: &str, value: &str) {
        // edition 2024 起为 unsafe；测试持锁串行执行
        unsafe { std::env::set_var(key, value) }
    }

    pub fn remove_env(key: &str) {
        unsafe { std::env::remove_var(key) }
    }
}
