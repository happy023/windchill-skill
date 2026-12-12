//! `wc download`：从远端 Windchill 下载文件到本地（SFTP 只读操作）。

use clap::{Args, Subcommand};
use serde_json::Value;

use crate::error::{WcError, WcResult};
use crate::fs;
use crate::session;

/// 下载核心：返回负载（publish 等编排复用）。
pub fn run_download(
    p: &crate::config::Profile,
    remote_path: &str,
    local_path: Option<&str>,
) -> WcResult<Value> {
    let channel = session::open_channel(p)?;
    let result = fs::download_file(channel.as_ref(), p, remote_path, local_path);
    channel.close();
    result.map_err(WcError::from)
}

/// `wc download` 子命令。
#[derive(Subcommand, Debug)]
pub enum DownloadCmd {
    #[command(hide = true)]
    Download(DownloadArgs),
}

impl DownloadCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            Self::Download(args) => args.run(),
        }
    }
}

#[derive(Args, Debug)]
pub struct DownloadArgs {
    /// 远端文件路径：绝对路径或相对 WT_HOME 的路径
    pub remote_path: String,
    /// 本地保存路径；缺省为当前目录 + 远端文件名
    pub local_path: Option<String>,
    #[arg(short = 'p', long)]
    pub profile: Option<String>,
    #[arg(long)]
    pub pretty: bool,
}

impl DownloadArgs {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        let Self {
            remote_path,
            local_path,
            profile,
            pretty,
        } = self;
        let p = session::resolve_profile(profile.as_deref())?;
        let payload = run_download(&p, remote_path, local_path.as_deref())?;
        Ok(crate::cli::Outcome::Emit(payload, *pretty))
    }
}
