//! `wc fs`：远端文件系统浏览 / 下载 / 上传 / 比对（SFTP）。

use clap::Subcommand;

use crate::error::WcResult;
use crate::fs;
use crate::session;

/// `wc fs` 子命令。
#[derive(Subcommand, Debug)]
pub enum FsCmd {
    /// 列出远端目录一层内容（SFTP）。目录在前，按名称排序。
    Ls {
        /// 远端目录：绝对路径或相对 WT_HOME；缺省为 WT_HOME
        path: Option<String>,
        /// 最多返回条目数（1-10000）
        #[arg(long, default_value_t = fs::DEFAULT_LS_LIMIT)]
        limit: i64,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 查看远端路径元数据（kind / size / mtime）
    Stat {
        /// 远端路径：绝对路径或相对 WT_HOME；缺省为 WT_HOME
        path: Option<String>,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 从远端下载单个文件到本地（SFTP 只读，无需 --yes）
    Download {
        /// 远端文件路径：绝对路径或相对 WT_HOME
        remote_path: String,
        /// 本地保存路径；缺省为当前目录 + 远端文件名
        local_path: Option<String>,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 上传单个本地文件到远端（可覆盖；需 --yes，protected 另需 --force）
    Upload {
        /// 本地文件路径
        local_path: String,
        /// 远端目标：绝对路径或相对 WT_HOME；若为目录则保留本地文件名
        remote_path: String,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 比对本地与远端文件，列出「仅本地 / 仅远端 / 内容不同」（只读，无需 --yes）
    Diff {
        /// 本地文件或目录
        local_path: String,
        /// 远端对照路径（绝对或相对 WT_HOME）；缺省按 wc deploy 的映射规则推导
        #[arg(short = 'r', long)]
        remote: Option<String>,
        /// 比对依据: size / mtime / hash
        #[arg(short = 'm', long, default_value = "size")]
        mode: String,
        /// 远端目标目录（与 wc deploy 同义，影响推导出的路径）
        #[arg(short = 't', long)]
        target: Option<String>,
        /// 去掉本地路径前 N 层目录（同 wc deploy）
        #[arg(long, default_value_t = 0)]
        strip: usize,
        /// hash 模式下超过该大小只比 size（字节）
        #[arg(long, default_value_t = fs::DEFAULT_HASH_LIMIT)]
        hash_limit: i64,
        /// 把内容一致的文件也列进输出
        #[arg(long)]
        include_same: bool,
        /// 跳过路径含该子串的文件（可重复）
        #[arg(long = "ignore")]
        ignore: Vec<String>,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
}

impl FsCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            FsCmd::Ls {
                path,
                limit,
                profile,
                pretty,
            } => {
                let p = session::resolve_profile(profile.as_deref())?;
                let channel = session::open_channel(&p)?;
                let result = fs::list_dir(channel.as_ref(), &p, path.as_deref(), *limit);
                channel.close();
                Ok(crate::cli::Outcome::Emit(result?, *pretty))
            }
            FsCmd::Stat {
                path,
                profile,
                pretty,
            } => {
                let p = session::resolve_profile(profile.as_deref())?;
                let channel = session::open_channel(&p)?;
                let result = fs::stat_path(channel.as_ref(), &p, path.as_deref());
                channel.close();
                Ok(crate::cli::Outcome::Emit(result?, *pretty))
            }
            FsCmd::Download {
                remote_path,
                local_path,
                profile,
                pretty,
            } => {
                let p = session::resolve_profile(profile.as_deref())?;
                let channel = session::open_channel(&p)?;
                let result =
                    fs::download_file(channel.as_ref(), &p, remote_path, local_path.as_deref());
                channel.close();
                Ok(crate::cli::Outcome::Emit(result?, *pretty))
            }
            FsCmd::Upload {
                local_path,
                remote_path,
                yes,
                force,
                profile,
                pretty,
            } => {
                let p = session::resolve_profile(profile.as_deref())?;
                let channel = session::open_channel(&p)?;
                let result =
                    fs::upload_file(channel.as_ref(), &p, local_path, remote_path, *yes, *force);
                channel.close();
                Ok(crate::cli::Outcome::Emit(result?, *pretty))
            }
            FsCmd::Diff {
                local_path,
                remote,
                mode,
                target,
                strip,
                hash_limit,
                include_same,
                ignore,
                profile,
                pretty,
            } => {
                let p = session::resolve_profile(profile.as_deref())?;
                let channel = session::open_channel(&p)?;
                let result = fs::diff_local_remote(
                    channel.as_ref(),
                    &p,
                    local_path,
                    remote.as_deref(),
                    mode,
                    target.as_deref(),
                    *strip,
                    *hash_limit,
                    *include_same,
                    ignore,
                );
                channel.close();
                Ok(crate::cli::Outcome::Emit(result?, *pretty))
            }
        }
    }
}
