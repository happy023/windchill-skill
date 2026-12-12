//! `wc project` / `wc build` / `wc verify` / `wc publish` / `wc jar`：D1 开发闭环。

use clap::Subcommand;

use crate::error::{WcError, WcResult};
use crate::{build, jar, project, publish, verify};

/// dev 闭环子命令。
#[derive(Subcommand, Debug)]
pub enum DevCmd {
    /// 项目开发约定管理
    Project {
        #[command(subcommand)]
        cmd: ProjectCmd,
    },
    /// SSH 到远端服务器，在 WT_HOME/deploy_dir 下执行构建命令（profile.commands.build）
    Build {
        /// 构建目标（如 jc / dev），对应 commands.build.<target>
        #[arg(long)]
        target: Option<String>,
        /// 先执行 clean 命令（commands.build.clean）
        #[arg(long)]
        clean: bool,
        /// 远端构建子目录（相对 WT_HOME，默认 deploy_dir）
        #[arg(long)]
        cwd: Option<String>,
        /// 输出末尾行数（默认 50）
        #[arg(long, default_value_t = 50)]
        tail: usize,
        /// 构建超时秒数（默认 600）
        #[arg(long, default_value_t = 600)]
        timeout: u64,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 执行 project.verify 部署后验证步骤
    Verify {
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 发布：deploy → build → server restart（Windows 默认 --interactive）
    Publish {
        /// 要部署的本地文件或目录（可多个；未加 --skip-deploy 时必填）
        paths: Vec<String>,
        /// 跳过上传步骤
        #[arg(long)]
        skip_deploy: bool,
        /// 跳过构建步骤
        #[arg(long)]
        skip_build: bool,
        /// 跳过重启步骤
        #[arg(long)]
        skip_restart: bool,
        /// 重启时是否弹 Windows 控制台（默认：Windows 开，Linux 关）
        #[arg(long, overrides_with = "no_interactive")]
        interactive: bool,
        #[arg(long, overrides_with = "interactive")]
        no_interactive: bool,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 远端 ant 打包 WT_HOME/codebase 下全部 .class，下载为本地 codebase.jar
    Jar {
        /// 本地下载路径（覆盖 project.codebase_jar）
        #[arg(short = 'o', long)]
        output: Option<String>,
        /// 保留远端临时 ant xml / jar（默认下载后删除）
        #[arg(long)]
        keep_remote: bool,
        /// 远端打包超时秒数（默认 600）
        #[arg(long, default_value_t = 600)]
        timeout: u64,
        /// ant 输出末尾行数（默认 50）
        #[arg(long, default_value_t = 50)]
        tail: usize,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
}

///  子命令。
#[derive(Subcommand, Debug)]
pub enum ProjectCmd {
    /// 查看当前 profile 的开发约定（构建命令、产物、验证步骤）
    Show {
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 初始化项目约定：探测构建文件，生成 project 段草稿
    Init {
        /// 本地项目根目录（默认探测当前目录）
        #[arg(long)]
        root: Option<String>,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
}

impl ProjectCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            ProjectCmd::Show { profile, pretty } => {
                project::show(profile.as_deref()).map(|v| crate::cli::Outcome::Emit(v, *pretty))
            }
            ProjectCmd::Init {
                root,
                profile,
                pretty,
            } => project::init(root.as_deref(), profile.as_deref(), false)
                .map(|v| crate::cli::Outcome::Emit(v, *pretty)),
        }
    }
}

impl DevCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        match self {
            DevCmd::Project { cmd } => cmd.run(),
            DevCmd::Build {
                target,
                clean,
                cwd,
                tail,
                timeout,
                profile,
                pretty,
            } => {
                let payload = build::build(
                    profile.as_deref(),
                    target.as_deref(),
                    *clean,
                    *tail,
                    *timeout,
                    cwd.as_deref(),
                )?;
                let ok = payload
                    .get("ok")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let outcome = crate::cli::Outcome::Emit(payload, *pretty);
                if ok {
                    Ok(outcome)
                } else {
                    // 先输出再以非零码退出（对齐 Python typer.Exit）
                    outcome.render();
                    Err(WcError::exit(1))
                }
            }
            DevCmd::Verify { profile, pretty } => {
                verify::verify(profile.as_deref()).map(|v| crate::cli::Outcome::Emit(v, *pretty))
            }
            DevCmd::Publish {
                paths,
                skip_deploy,
                skip_build,
                skip_restart,
                interactive,
                no_interactive,
                yes,
                force,
                profile,
                pretty,
            } => {
                let interactive = if *interactive {
                    Some(true)
                } else if *no_interactive {
                    Some(false)
                } else {
                    None
                };
                let (payload, failed) = publish::publish(
                    profile.as_deref(),
                    paths,
                    *yes,
                    *force,
                    *skip_deploy,
                    *skip_build,
                    *skip_restart,
                    interactive,
                )?;
                let outcome = crate::cli::Outcome::Emit(payload, *pretty);
                if failed {
                    outcome.render();
                    Err(WcError::exit(1))
                } else {
                    Ok(outcome)
                }
            }
            DevCmd::Jar {
                output,
                keep_remote,
                timeout,
                tail,
                profile,
                pretty,
            } => {
                let payload = jar::fetch_codebase_jar(
                    profile.as_deref(),
                    output.as_deref(),
                    *timeout,
                    *keep_remote,
                    *tail,
                )?;
                Ok(crate::cli::Outcome::Emit(payload, *pretty))
            }
        }
    }
}
