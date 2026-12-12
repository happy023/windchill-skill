//! `wc relation`：从只读 DB 通道拉取对象关系与属性↔列，生成 markdown 词典。
//!
//! 设计依据 `docs/windchill-object-relation-db.md`：只读、
//! 绑定 profile db 配置、不经 MethodServer、不写库。

use clap::Subcommand;

use crate::error::WcResult;
use crate::relation::{self, PullOptions};
use crate::session;

/// `wc relation` 子命令。
#[derive(Subcommand, Debug)]
pub enum RelationCmd {
    /// 拉取对象关系 + 属性↔列，生成 markdown 词典（README/relations/每表一份）
    Pull {
        /// 表名 LIKE 模式（* 自动转 %），默认全库；如 `ext*` 只拉客制化表
        #[arg(long, default_value = "*")]
        tables: String,
        /// schema 过滤（Oracle owner / SQL Server table_schema；缺省 Oracle 用当前用户）
        #[arg(long)]
        owner: Option<String>,
        /// 输出目录（缺省 ./wc-relation/<profile>）
        #[arg(short = 'o', long)]
        outdir: Option<String>,
        /// 跳过边解析（DISTINCT classnamekey 聚合查询，大表有全扫成本）
        #[arg(long)]
        skip_edges: bool,
        /// 跳过 flex 属性↔列拉取（LWCCOLUMNALLOCATION）
        #[arg(long)]
        skip_flex: bool,
        /// 建连/查询超时秒数
        #[arg(long, default_value_t = 60)]
        timeout: u64,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
}

impl RelationCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            RelationCmd::Pull {
                tables,
                owner,
                outdir,
                skip_edges,
                skip_flex,
                timeout,
                profile,
                pretty,
            } => {
                let p = session::resolve_profile(profile.as_deref())?;
                let out = outdir
                    .clone()
                    .unwrap_or_else(|| format!("./wc-relation/{}", p.name));
                let opts = PullOptions {
                    tables: tables.clone(),
                    owner: owner.clone(),
                    outdir: std::path::PathBuf::from(out),
                    skip_edges: *skip_edges,
                    skip_flex: *skip_flex,
                    timeout: *timeout,
                    progress: true,
                };
                let payload = relation::pull_payload(&p, &opts)?;
                Ok(crate::cli::Outcome::Emit(payload, *pretty))
            }
        }
    }
}
