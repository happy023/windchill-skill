//! `wc shell`：透传执行任意远端命令（带危险词护栏）。

use serde_json::json;

use crate::error::{WcError, WcResult};
use crate::guard;
use crate::remote;
use crate::session;

pub struct ShellArgs {
    pub cmd: String,
    pub yes: bool,
    pub force: bool,
    pub profile: Option<String>,
    pub pretty: bool,
}

/// shell 输出通道：默认 JSON，pretty 时原样透传（退出码均原样返回）。
#[derive(Debug)]
pub enum ShellOutcome {
    Json {
        payload: serde_json::Value,
        exit_code: i32,
    },
    Raw {
        stdout: String,
        stderr: String,
        exit_code: i32,
    },
}

pub fn run(args: &ShellArgs) -> WcResult<ShellOutcome> {
    let p = session::resolve_profile(args.profile.as_deref())?;
    let hits = guard::find_dangerous(&args.cmd);
    if !hits.is_empty() {
        if !args.yes {
            return Err(WcError::msg(format!(
                "命令包含危险词 [{}], 如确认执行请加 --yes",
                hits.join(", ")
            ))
            .with_code(2)
            .with_extra("dangerous", json!(hits)));
        }
        if p.protected && !args.force {
            return Err(WcError::msg(format!(
                "profile [{}] 标记为 protected，危险命令需同时加 --force 二次确认",
                p.name
            ))
            .with_code(2)
            .with_extra("dangerous", json!(hits)));
        }
    }
    let channel = session::open_channel(&p)?;
    let res = channel.exec(&remote::wrap_in_wt_home(&p.os, &p.wt_home, &args.cmd), None);
    channel.close();
    // 透传结果：stdout 给数据流，退出码原样返回
    Ok(if args.pretty {
        ShellOutcome::Raw {
            stdout: res.stdout,
            stderr: res.stderr,
            exit_code: res.exit_code,
        }
    } else {
        ShellOutcome::Json {
            payload: json!({
                "exit_code": res.exit_code,
                "stdout": res.stdout,
                "stderr": res.stderr,
            }),
            exit_code: res.exit_code,
        }
    })
}
