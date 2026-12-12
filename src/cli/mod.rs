//! 命令层：clap 子命令定义与编排（对应 Python 版 commands/）。
//!
//! 共享选项以 `clap::Args` 结构体 + `#[command(flatten)]` 组合，
//! 对应 Python 版 commands/common.py 的选项常量。

pub mod api;
pub mod common;
pub mod config_cmd;
pub mod db_cmd;
pub mod debug_cmd;
pub mod deploy;
pub mod dev;
pub mod diag;
pub mod download;
pub mod fs_cmd;
pub mod logs;
pub mod model;
pub mod profile;
pub mod relation_cmd;
pub mod rest_cmd;
pub mod server;
pub mod shell;
pub mod type_cmd;

use serde_json::Value;

use crate::output;

/// 命令执行产物：由 main 统一负责打印（核心函数只产出数据，便于测试与编排复用）。
#[derive(Debug)]
pub enum Outcome {
    /// 常规 JSON 输出（携带该命令的 pretty 标志）
    Emit(Value, bool),
    /// wc shell 特殊通道：JSON 数据或原样透传（pretty）
    Shell(shell::ShellOutcome),
}

impl Outcome {
    /// 用约定方式输出本产物。
    pub fn render(self) {
        match self {
            Outcome::Emit(value, pretty) => output::emit(&value, pretty),
            Outcome::Shell(shell::ShellOutcome::Json { payload, exit_code }) => {
                output::emit(&payload, false);
                if exit_code != 0 {
                    std::process::exit(exit_code);
                }
            }
            Outcome::Shell(shell::ShellOutcome::Raw {
                stdout,
                stderr,
                exit_code,
            }) => {
                use std::io::Write;
                print!("{stdout}");
                let _ = std::io::stdout().flush();
                if !stderr.is_empty() {
                    eprint!("{stderr}");
                }
                if exit_code != 0 {
                    std::process::exit(exit_code);
                }
            }
        }
    }
}

use clap::Args;

/// --pretty：人读格式输出（显式 opt-in）。
#[derive(Args, Debug, Clone, Default)]
pub struct PrettyOpt {
    /// 以人读格式渲染输出
    #[arg(long)]
    pub pretty: bool,
}

/// -p/--profile：指定 profile（缺省用 current）。
#[derive(Args, Debug, Clone, Default)]
pub struct ProfileOpt {
    /// 指定 profile 名（缺省用 current）
    #[arg(short = 'p', long)]
    pub profile: Option<String>,
}

/// --yes：危险操作显式确认。
#[derive(Args, Debug, Clone, Default)]
pub struct YesOpt {
    /// 确认执行危险操作
    #[arg(long, short = 'y')]
    pub yes: bool,
}

/// --force：protected 环境二次确认。
#[derive(Args, Debug, Clone, Default)]
pub struct ForceOpt {
    /// protected 环境的二次确认
    #[arg(long)]
    pub force: bool,
}

/// 组合：profile + pretty（多数命令的公共尾部选项）。
#[derive(Args, Debug, Clone, Default)]
pub struct ProfilePretty {
    #[command(flatten)]
    pub profile: ProfileOpt,
    #[command(flatten)]
    pub pretty: PrettyOpt,
}
