//! `wc model`：远程建模环境（依赖外部 wind-modeling 工具，本版本为提示版）。
//!
//! Python 版通过 import 可选包 wind-modeling 实现完整功能；Rust 版保留命令面，
//! 运行时返回明确的迁移提示，命令结构不变（脚本无需改动）。

use clap::Subcommand;

use crate::error::{WcError, WcResult};

const HINT: &str = "建模功能依赖独立工具 wind-modeling（gitee.com/happy0232/wind-modeling），\
                    当前 Rust 版尚未内置。请使用 Python 版 windchill-cli 的 wc model 命令，\
                    或单独安装 wind-modeling 工具后直接调用。";

/// `wc model` 子命令（提示版）。
#[derive(Subcommand, Debug)]
pub enum ModelCmd {
    /// 查看建模环境配置（需 wind-modeling）
    Show {
        #[arg(long)]
        pretty: bool,
    },
    /// 上传本地模型 Java 源到建模机（需 wind-modeling）
    Prepare {
        #[arg(short = 'c', long)]
        class_name: Vec<String>,
        #[arg(long)]
        local_root: Option<String>,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        pretty: bool,
    },
    /// 上传模型源码（需 wind-modeling）
    Upload {
        #[arg(short = 'c', long)]
        class_name: Vec<String>,
        #[arg(long)]
        local_root: Option<String>,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        pretty: bool,
    },
    /// 生成建模脚本（需 wind-modeling）
    Generate {
        #[arg(short = 'c', long)]
        class_name: Vec<String>,
        #[arg(long)]
        local_root: Option<String>,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        pretty: bool,
    },
    /// 收集建模产物（需 wind-modeling）
    Collect {
        #[arg(short = 'c', long)]
        class_name: Vec<String>,
        #[arg(long)]
        local_root: Option<String>,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        pretty: bool,
    },
    /// 远端执行建模（需 wind-modeling）
    Run {
        #[arg(short = 'c', long)]
        class_name: Vec<String>,
        #[arg(long)]
        local_root: Option<String>,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        pretty: bool,
    },
}

impl ModelCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        Err(WcError::msg(HINT).with_code(2))
    }
}
