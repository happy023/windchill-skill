//! wc：Windchill 远程操作 CLI（面向 AI agent）。
//!
//! 四条通道：SSH 管理通道 / 只读 DB / 服务端 wc-helper / HTTP REST。
//! 约定：数据 JSON 到 stdout，错误 JSON 到 stderr + 非零退出码（护栏类为 2）。

use clap::{Parser, Subcommand};

use windchill_cli::cli::{
    self,
    api::ApiCmd,
    api::HelperCmd,
    api::TestCmd,
    config_cmd,
    db_cmd::DbCmd,
    debug_cmd::DebugCmd,
    deploy::{DeployArgs, DeployCmd},
    dev::DevCmd,
    diag,
    download::{DownloadArgs, DownloadCmd},
    fs_cmd::FsCmd,
    logs::LogsCmd,
    model::ModelCmd,
    profile::ProfileCmd,
    relation_cmd::RelationCmd,
    rest_cmd::RestCmd,
    server, shell,
    type_cmd::TypeCmd,
};
use windchill_cli::error::WcResult;

#[derive(Parser)]
#[command(
    name = "wc",
    version,
    about = "Windchill 远程操作 CLI：SSH 管理通道 / 只读 DB / 服务端 helper / REST",
    arg_required_else_help = true
)]
struct Cli {
    /// SSH 密码明文（当次有效，不写入 config.yaml；向用户索要或从项目 AGENTS.md 读取后传入）
    #[arg(long, global = true)]
    ssh_password: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 多环境 profile 管理
    Profile {
        #[command(subcommand)]
        cmd: ProfileCmd,
    },
    /// 一键初始化：探测 OS/WT_HOME/版本/数据库，并生成完整配置骨架
    Init {
        /// Windchill 服务器地址
        host: String,
        /// SSH 用户名
        #[arg(short = 'u', long)]
        user: String,
        /// profile 名（默认用 host）
        #[arg(short = 'n', long)]
        name: Option<String>,
        /// SSH 端口
        #[arg(long, default_value_t = 22)]
        port: u16,
        /// SSH 密码明文（仅用于本次 init 连通探测，不写入 config.yaml）
        #[arg(long)]
        password: Option<String>,
        /// SSH 私钥路径
        #[arg(short = 'k', long)]
        key: Option<String>,
        /// 手动指定 WT_HOME（自动探测兜底）
        #[arg(long)]
        wt_home: Option<String>,
        /// 标记为受保护环境（prod），危险操作需二次确认
        #[arg(long)]
        protected: bool,
        /// 本地项目根目录：自动探测构建文件并生成 project 段 + commands.build
        #[arg(short = 'P', long)]
        project_root: Option<String>,
        /// 以人读格式渲染输出
        #[arg(long)]
        pretty: bool,
    },
    /// 上传一个或多个文件/目录到 Windchill deploy 目录
    #[command(subcommand_negates_reqs = true, subcommand_precedence_over_arg = true)]
    Deploy {
        #[command(flatten)]
        args: DeployArgs,
        #[command(subcommand)]
        legacy: Option<DeployCmd>,
    },
    /// 透传执行任意远端命令（带危险词护栏）
    Shell {
        /// 要在远端执行的命令（在 WT_HOME 上下文下）
        cmd: String,
        /// 确认执行含危险词的命令
        #[arg(short = 'y', long)]
        yes: bool,
        /// protected profile 的二次确认
        #[arg(long)]
        force: bool,
        /// 指定 profile 名（缺省用 current）
        #[arg(short = 'p', long)]
        profile: Option<String>,
        /// 原样透传远端输出（不走 JSON）
        #[arg(long)]
        pretty: bool,
    },
    /// Windchill 服务器管理
    Server {
        #[command(subcommand)]
        cmd: server::ServerCmd,
    },
    /// xconfmanager 配置读写
    Config {
        #[command(subcommand)]
        cmd: config_cmd::ConfigCmd,
    },
    /// 组件日志查看与下载
    Logs {
        #[command(subcommand)]
        cmd: LogsCmd,
    },
    /// 从远端 Windchill 下载文件到本地（SFTP 只读操作）
    #[command(subcommand_negates_reqs = true, subcommand_precedence_over_arg = true)]
    Download {
        #[command(flatten)]
        args: Option<DownloadArgs>,
        #[command(subcommand)]
        legacy: Option<DownloadCmd>,
    },
    /// 远端文件系统：列目录 / stat / 下载 / 上传 / 本地-远端比对（SFTP）
    Fs {
        #[command(subcommand)]
        cmd: FsCmd,
    },
    /// 查找 Windchill 加载某 class 的来源
    Which {
        /// 类相对路径或 FQCN，如 ext/app/Foo.class 或 org.apache.poi.ss.usermodel.Cell
        resource: String,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 生成模型属性 ↔ 数据库列映射报告（infoReport）
    InfoReport {
        /// Persistable 类名，如 wt.epm.EPMDocument
        classname: String,
        /// 尝试读取 temp 中匹配报告文件内容（限 1MB）
        #[arg(long)]
        read: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 按 DataUtility 名称（selector）定位注册类（解析 codebase/service.properties）
    #[command(name = "datautility", visible_alias = "du")]
    DataUtility {
        /// DataUtility 名称（selector）或实现类关键字；缺省忽略大小写子串匹配
        name: String,
        /// selector 精确匹配（区分大小写，不再匹配类名）
        #[arg(long)]
        exact: bool,
        /// 改查其它服务（缺省 com.ptc.core.components.descriptor.DataUtility）
        #[arg(long)]
        service: Option<String>,
        /// 顺带对实现类跑 Which，查加载位置（jar / codebase；每类约 10-30s）
        #[arg(long)]
        which: bool,
        /// 顺带在 codebase 的 xconf 里找候选注册来源文件
        #[arg(long)]
        source: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 项目开发闭环：project / build / verify / publish / jar
    #[command(flatten)]
    Dev(DevCmd),
    /// 经服务端 helper 反射调用 Windchill API（static / 实例方法）
    Api {
        #[command(subcommand)]
        cmd: ApiCmd,
    },
    /// 经服务端 helper 执行测试类的 main 方法
    Test {
        #[command(subcommand)]
        cmd: TestCmd,
    },
    /// 服务端 helper（wc-helper）部署管理
    Helper {
        #[command(subcommand)]
        cmd: HelperCmd,
    },
    /// 查询 Windchill 建模对象（类型）信息
    Type {
        #[command(subcommand)]
        cmd: TypeCmd,
    },
    /// JVM remote debug 连接、单文件编译与热部署
    Debug {
        #[command(subcommand)]
        cmd: DebugCmd,
    },
    /// 远程建模环境（需独立工具 wind-modeling）
    Model {
        #[command(subcommand)]
        cmd: ModelCmd,
    },
    /// Windchill REST 接口（HTTP 通道，Basic / OAuth2）
    Rest {
        #[command(subcommand)]
        cmd: RestCmd,
    },
    /// 数据库只读查询（直连 profile 的 db 配置）
    Db {
        #[command(subcommand)]
        cmd: DbCmd,
    },
    /// 对象关系词典拉取（只读 DB → markdown：关系边 + 属性↔列）
    Relation {
        #[command(subcommand)]
        cmd: RelationCmd,
    },
}

impl Command {
    fn run(self) -> WcResult<cli::Outcome> {
        match self {
            Command::Profile { cmd } => cmd.run(),
            Command::Init {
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
            } => windchill_cli::cli::profile::init_payload(
                &host,
                &user,
                name.as_deref().unwrap_or(&host),
                port,
                password.as_deref(),
                key.as_deref(),
                wt_home.as_deref(),
                protected,
                true,
                project_root.as_deref(),
            )
            .map(|v| cli::Outcome::Emit(v, pretty)),
            Command::Deploy { args, legacy } => match legacy {
                Some(cmd) => cmd.run(),
                None => args.run(),
            },
            Command::Shell {
                cmd,
                yes,
                force,
                profile,
                pretty,
            } => {
                let args = shell::ShellArgs {
                    cmd,
                    yes,
                    force,
                    profile,
                    pretty,
                };
                shell::run(&args).map(cli::Outcome::Shell)
            }
            Command::Server { cmd } => cmd.run(),
            Command::Config { cmd } => cmd.run(),
            Command::Logs { cmd } => cmd.run(),
            Command::Download { args, legacy } => match legacy {
                Some(cmd) => cmd.run(),
                None => args
                    .ok_or_else(|| {
                        windchill_cli::error::WcError::msg("请指定要下载的远端文件路径")
                            .with_code(2)
                    })?
                    .run(),
            },
            Command::Fs { cmd } => cmd.run(),
            Command::Which {
                resource,
                profile,
                pretty,
            } => diag::which_payload(&resource, profile.as_deref())
                .map(|payload| cli::Outcome::Emit(payload, pretty)),
            Command::InfoReport {
                classname,
                read,
                profile,
                pretty,
            } => diag::info_report_payload(&classname, read, profile.as_deref())
                .map(|payload| cli::Outcome::Emit(payload, pretty)),
            Command::DataUtility {
                name,
                exact,
                service,
                which,
                source,
                profile,
                pretty,
            } => {
                let q = diag::DataUtilityQuery {
                    name,
                    exact,
                    service,
                    which,
                    source,
                    profile,
                };
                diag::datautility_payload(&q).map(|payload| cli::Outcome::Emit(payload, pretty))
            }
            Command::Dev(cmd) => cmd.run(),
            Command::Api { cmd } => cmd.run(),
            Command::Test { cmd } => cmd.run(),
            Command::Helper { cmd } => cmd.run(),
            Command::Type { cmd } => cmd.run(),
            Command::Debug { cmd } => cmd.run(),
            Command::Model { cmd } => cmd.run(),
            Command::Rest { cmd } => cmd.run(),
            Command::Db { cmd } => cmd.run(),
            Command::Relation { cmd } => cmd.run(),
        }
    }
}

fn main() {
    let cli = Cli::parse();
    windchill_cli::session::set_ssh_password(cli.ssh_password);
    match cli.command.run() {
        Ok(outcome) => outcome.render(),
        Err(err) => {
            windchill_cli::output::print_fail(&err);
            std::process::exit(err.code);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cli, Command};
    use clap::Parser;

    #[test]
    fn deploy_accepts_direct_and_legacy_forms() {
        let direct = Cli::try_parse_from(["wc", "deploy", "a.jar", "b.jar", "--yes"]).unwrap();
        assert!(matches!(
            direct.command,
            Command::Deploy { legacy: None, .. }
        ));

        let legacy = Cli::try_parse_from(["wc", "deploy", "deploy", "a.jar", "--yes"]).unwrap();
        assert!(matches!(
            legacy.command,
            Command::Deploy {
                legacy: Some(_),
                ..
            }
        ));
        assert!(Cli::try_parse_from(["wc", "deploy", "--yes"]).is_err());
    }

    #[test]
    fn download_accepts_direct_and_legacy_forms() {
        for args in [
            vec!["wc", "download", "deploy/build.xml", "build.xml"],
            vec![
                "wc",
                "download",
                "download",
                "deploy/build.xml",
                "build.xml",
            ],
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            let Command::Download { args, legacy } = cli.command else {
                panic!("expected download");
            };
            let args = match legacy {
                Some(super::DownloadCmd::Download(args)) => args,
                None => args.unwrap(),
            };
            assert_eq!(args.remote_path, "deploy/build.xml");
            assert_eq!(args.local_path.as_deref(), Some("build.xml"));
        }
    }
}
