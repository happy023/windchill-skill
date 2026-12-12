//! wc init 自动探测流程。
//!
//! 只依赖 Channel trait，可用 Fake 单测。每一步失败都返回带手动兜底提示的错误。

use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::{Value, json};

use crate::dbprops::{self, DbPropsInfo};
use crate::error::WcError;
use crate::helper;
use crate::remote;
use crate::ssh::Channel;

pub type ProbeResult<T> = Result<T, WcError>;

fn probe_error(msg: impl Into<String>) -> WcError {
    WcError::msg(msg)
}

/// 识别远端 OS：能跑 uname 即 Linux，否则试 cmd 的 ver。
pub fn detect_os(channel: &dyn Channel) -> ProbeResult<String> {
    if channel.exec("uname -s", None).exit_code == 0 {
        return Ok("linux".to_string());
    }
    if channel.exec("ver", None).exit_code == 0 {
        return Ok("windows".to_string());
    }
    Err(probe_error(
        "无法识别服务器 OS（uname / ver 均失败），请检查 SSH 登录 shell",
    ))
}

fn wt_home_from_which(channel: &dyn Channel, os_type: &str) -> Option<String> {
    let res = channel.exec(&remote::which(os_type, "windchill"), None);
    if res.exit_code != 0 || res.stdout.trim().is_empty() {
        return None;
    }
    let path = res
        .stdout
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches('"')
        .to_string();
    // windchill 位于 <WT_HOME>/bin/ 下，取上两级
    let sep = remote::sep(os_type);
    let parts: Vec<&str> = path
        .trim_end_matches(['/', '\\'])
        .split(sep)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() >= 3 && parts[parts.len() - 2].eq_ignore_ascii_case("bin") {
        let home_parts = &parts[..parts.len() - 2];
        let mut wt_home = home_parts.join(sep);
        // 绝对路径还原前导分隔符
        if path.starts_with(sep) && !wt_home.starts_with(sep) {
            wt_home = format!("{sep}{wt_home}");
        }
        return Some(wt_home);
    }
    None
}

fn wt_home_from_env(channel: &dyn Channel, os_type: &str) -> Option<String> {
    let res = channel.exec(&remote::printenv(os_type, "WT_HOME"), None);
    let value = res.stdout.trim();
    // Windows 未设置时原样回显 %WT_HOME%
    if res.exit_code == 0 && !value.is_empty() && !value.contains('%') {
        return Some(value.to_string());
    }
    None
}

// ptc 安装根目录候选（Linux）
const PTC_ROOTS_LINUX: [&str; 3] = ["/opt/ptc", "/usr/local/ptc", "/ptc"];

/// 检查 wt_home 下是否存在 windchill 入口（.bat/.cmd/无扩展名）。
pub fn windchill_exists(channel: &dyn Channel, os_type: &str, wt_home: &str) -> bool {
    for name in remote::windchill_names(os_type) {
        let path = remote::join(os_type, &[wt_home, "bin", name]);
        let cmd = remote::test_file(os_type, &path);
        let result = channel.exec(&cmd, None);
        if result.exit_code == 0 {
            return true;
        }
    }
    false
}

/// 尝试 version_dir 下的两种 WT_HOME 布局，返回命中的路径或 None。
///
/// 新布局（标准）: <version_dir>/Windchill
/// 旧布局（兼容）: <version_dir> 直接就是 WT_HOME
fn try_wt_home_candidates(
    channel: &dyn Channel,
    os_type: &str,
    version_dir: &str,
) -> Option<String> {
    let sep = remote::sep(os_type);
    // 新布局优先
    let candidate = format!("{version_dir}{sep}Windchill");
    if windchill_exists(channel, os_type, &candidate) {
        return Some(candidate);
    }
    // 兼容旧布局
    if windchill_exists(channel, os_type, version_dir) {
        return Some(version_dir.to_string());
    }
    None
}

fn scan_linux_ptc(channel: &dyn Channel, os_type: &str) -> Option<String> {
    for ptc_root in PTC_ROOTS_LINUX {
        let pattern = format!("{ptc_root}/Windchill_*");
        let res = channel.exec(&remote::list_glob(os_type, &pattern), None);
        if res.exit_code != 0 {
            continue;
        }
        for line in res.stdout.lines() {
            let version_dir = line.trim();
            if version_dir.is_empty() {
                continue;
            }
            if let Some(found) = try_wt_home_candidates(channel, os_type, version_dir) {
                return Some(found);
            }
        }
    }
    None
}

/// 枚举 Windows 所有磁盘，在每个 :\ptc 下 glob Windchill* 定位 WT_HOME。
fn scan_windows_ptc(channel: &dyn Channel, os_type: &str) -> Option<String> {
    // 1. 枚举磁盘
    let drives_res = channel.exec(&remote::list_windows_drives(), None);
    let mut drives: Vec<String> = Vec::new();
    if drives_res.exit_code == 0 {
        for line in drives_res.stdout.lines() {
            let d = line.trim().trim_end_matches(':');
            if d.len() == 1 && d.chars().all(|c| c.is_ascii_alphabetic()) {
                drives.push(d.to_string());
            }
        }
    }
    // wmic 不可用时降级扫描 C 和 D
    if drives.is_empty() {
        drives = vec!["C".to_string(), "D".to_string()];
    }

    // 2. 在每个磁盘的 ptc 目录下找 Windchill*
    for drive in drives {
        let pattern = format!("{drive}:\\ptc\\Windchill*");
        let res = channel.exec(&remote::list_glob(os_type, &pattern), None);
        if res.exit_code != 0 {
            continue;
        }
        for line in res.stdout.lines() {
            let name = line.trim();
            if name.is_empty() {
                continue;
            }
            // dir /b 只返回目录名，需拼回盘符路径
            let version_dir = format!("{drive}:\\ptc\\{name}");
            if let Some(found) = try_wt_home_candidates(channel, os_type, &version_dir) {
                return Some(found);
            }
        }
    }
    None
}

fn wt_home_from_common_paths(channel: &dyn Channel, os_type: &str) -> Option<String> {
    if remote::is_windows(os_type) {
        scan_windows_ptc(channel, os_type)
    } else {
        scan_linux_ptc(channel, os_type)
    }
}

/// 依次尝试 which/where → WT_HOME 环境变量 → 常见安装路径。
pub fn locate_wt_home(channel: &dyn Channel, os_type: &str) -> ProbeResult<String> {
    for finder in [
        wt_home_from_which,
        wt_home_from_env,
        wt_home_from_common_paths,
    ] {
        if let Some(home) = finder(channel, os_type) {
            return Ok(home);
        }
    }
    Err(probe_error(
        "无法自动定位 WT_HOME，请用 --wt-home <path> 手动指定，\
         例如: wc init <host> --user <name> --wt-home /opt/ptc/Windchill_12.0",
    ))
}

static VERSION_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d+\.\d+(?:\.\d+)*)").expect("version"));

/// 执行 windchill version 采集版本。
///
/// 经 wrap_in_wt_home 设置 JAVA_HOME（自带 JDK），避免 SSH 会话 PATH 无 java。
pub fn fetch_version(channel: &dyn Channel, os_type: &str, wt_home: &str) -> ProbeResult<String> {
    let bin_path = remote::find_windchill_bin(channel, os_type, wt_home)
        .ok_or_else(|| probe_error(format!("WT_HOME 下未找到 windchill 命令: {wt_home}")))?;
    let cmd = remote::wrap_in_wt_home(os_type, wt_home, &format!("\"{bin_path}\" version"));
    let res = channel.exec(&cmd, Some(120));
    if res.exit_code != 0 {
        return Err(probe_error(format!(
            "执行 windchill version 失败: {}",
            if res.stderr.trim().is_empty() {
                res.stdout.trim()
            } else {
                res.stderr.trim()
            }
        )));
    }
    // 找不到版本号时保留首行输出，便于人工辨认
    match VERSION_RE.captures(&res.stdout).ok().flatten() {
        Some(caps) => Ok(caps[1].to_string()),
        None => {
            let first = res.stdout.trim().lines().next().unwrap_or("").to_string();
            Ok(if first.is_empty() {
                "unknown".to_string()
            } else {
                first
            })
        }
    }
}

/// 读取并解析 <WT_HOME>/db/db.properties。
pub fn read_db_info(
    channel: &dyn Channel,
    os_type: &str,
    wt_home: &str,
) -> ProbeResult<DbPropsInfo> {
    let db_dir = remote::join(os_type, &[wt_home, "db"]);
    let props_path = remote::join(os_type, &[&db_dir, "db.properties"]);
    let res = channel.exec(&remote::read_file(os_type, &props_path), None);
    let mut text = if res.exit_code == 0 {
        res.stdout.clone()
    } else {
        String::new()
    };

    if text.trim().is_empty() {
        // 标准位置读不到时在 db 目录下 glob 找 properties 文件
        let glob_cmd =
            remote::list_glob(os_type, &remote::join(os_type, &[&db_dir, "*.properties"]));
        let listing = channel.exec(&glob_cmd, None);
        for line in listing.stdout.lines() {
            let mut candidate = line.trim().to_string();
            if candidate.is_empty() {
                continue;
            }
            if remote::is_windows(os_type) && !candidate.contains(':') {
                candidate = format!("{db_dir}\\{candidate}");
            }
            let r = channel.exec(&remote::read_file(os_type, &candidate), None);
            if r.exit_code == 0 && !r.stdout.trim().is_empty() {
                text = r.stdout;
                break;
            }
        }
    }

    if text.trim().is_empty() {
        return Err(probe_error(format!(
            "读取服务端 db.properties 失败（{db_dir} 下未找到），\
             数据库连接信息将缺失；可后续手动编辑 profile 的 db 段补齐"
        )));
    }

    let info = dbprops::parse_db_properties(&text);
    if info.url.is_none() {
        return Err(probe_error(
            "db.properties 中未解析出 JDBC 连接信息，请检查该文件内容",
        ));
    }
    Ok(info)
}

/// 完整探测：OS → WT_HOME → 版本 → db.properties → 部署 helper。
pub fn run_probe(channel: &dyn Channel, wt_home: Option<&str>) -> ProbeResult<Value> {
    let os_type = detect_os(channel)?;
    let home = match wt_home {
        Some(w) if !w.is_empty() => {
            if !windchill_exists(channel, &os_type, w) {
                return Err(probe_error(format!(
                    "--wt-home 指定的路径下未找到 windchill 命令: {w}"
                )));
            }
            w.to_string()
        }
        _ => locate_wt_home(channel, &os_type)?,
    };
    let version = fetch_version(channel, &os_type, &home)?;
    let mut warnings: Vec<String> = Vec::new();

    // DB 信息缺失不阻断 init，降级为警告，后续可手动补 profile 的 db 段
    let db = match read_db_info(channel, &os_type, &home) {
        Ok(info) => Some(info),
        Err(e) => {
            warnings.push(e.message);
            None
        }
    };
    // helper 部署失败不阻断 init，降级为警告，后续可 wc helper redeploy 重试
    let helper_status = match helper::ensure_deployed(
        channel,
        &os_type,
        &home,
        &crate::config::Profile::default(),
        false,
        None,
    ) {
        Ok(deploy) => deploy
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("deploy_failed")
            .to_string(),
        Err(e) => {
            warnings.push(format!(
                "helper 自动部署失败（不阻断 init，可后续执行 wc helper redeploy）: {e}"
            ));
            "deploy_failed".to_string()
        }
    };

    Ok(json!({
        "os": os_type,
        "wt_home": home,
        "windchill_version": version,
        "db": db.map(|d| json!({
            "type": d.db_type,
            "url": d.url,
            "driver": d.driver,
            "user": d.user,
            "password": d.password,
        })),
        "helper": helper_status,
        "warnings": warnings,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::ChannelError;
    use crate::ssh::{ExecResult, RemoteAttr};

    type Handler = Box<dyn Fn(&str) -> Option<ExecResult> + Send>;

    struct FakeChannel {
        handler: Handler,
    }

    impl FakeChannel {
        fn new(handler: impl Fn(&str) -> Option<ExecResult> + Send + 'static) -> Self {
            Self {
                handler: Box::new(handler),
            }
        }
    }

    fn ok(stdout: &str) -> ExecResult {
        ExecResult {
            stdout: stdout.into(),
            stderr: String::new(),
            exit_code: 0,
        }
    }
    fn fail() -> ExecResult {
        ExecResult {
            stdout: String::new(),
            stderr: String::new(),
            exit_code: 1,
        }
    }

    impl Channel for FakeChannel {
        fn exec(&self, command: &str, _timeout_secs: Option<u64>) -> ExecResult {
            (self.handler)(command).unwrap_or_else(|| ExecResult {
                stdout: String::new(),
                stderr: "not found".into(),
                exit_code: 1,
            })
        }
        fn upload(&self, _l: &str, _r: &str) -> Result<(), ChannelError> {
            Ok(())
        }
        fn download(&self, _r: &str, _l: &str) -> Result<(), ChannelError> {
            Ok(())
        }
        fn listdir_attr(&self, p: &str) -> Result<Vec<RemoteAttr>, ChannelError> {
            Err(ChannelError::NotFound(p.into()))
        }
        fn stat(&self, p: &str) -> Result<RemoteAttr, ChannelError> {
            Err(ChannelError::NotFound(p.into()))
        }
        fn open_shell(&self) -> Result<Box<dyn crate::ssh::ShellSession>, ChannelError> {
            Err(ChannelError::Protocol("not implemented".into()))
        }
        fn close(&self) {}
    }

    /// 模拟一台 Linux Windchill 服务器：which 找不到，靠常见路径定位。
    fn linux_server(cmd: &str) -> Option<ExecResult> {
        if cmd == "uname -s" {
            return Some(ok("Linux\n"));
        }
        if cmd.starts_with("which ") {
            return Some(fail());
        }
        if cmd.starts_with("printenv ") {
            return Some(fail());
        }
        if cmd.starts_with("ls -d /opt/ptc/Windchill_*") {
            return Some(ok("/opt/ptc/Windchill_12.0\n"));
        }
        if cmd == "test -f \"/opt/ptc/Windchill_12.0/bin/windchill\"" {
            return Some(ok(""));
        }
        if cmd.contains("version") && cmd.contains("windchill") && cmd.contains("JAVA_HOME=") {
            return Some(ok("Windchill 12.0.2.0\nBuild: 45\n"));
        }
        if cmd == "cat \"/opt/ptc/Windchill_12.0/db/db.properties\"" {
            return Some(ok(DB_PROPERTIES));
        }
        None
    }

    const DB_PROPERTIES: &str = "wt.pom.jdbc.driver=oracle.jdbc.OracleDriver\n\
                                 wt.pom.jdbc.url=jdbc:oracle:thin:@//dbhost:1521/wind\n\
                                 wt.pom.dbUser=windchill\n\
                                 wt.pom.dbPassword=dbpw\n";

    #[test]
    fn detect_os_linux_and_windows() {
        let ch = FakeChannel::new(linux_server);
        assert_eq!(detect_os(&ch).unwrap(), "linux");
        let ch = FakeChannel::new(|cmd: &str| {
            if cmd == "ver" {
                return Some(ok("Microsoft Windows [Version 10.0.20348]"));
            }
            None
        });
        assert_eq!(detect_os(&ch).unwrap(), "windows");
        let ch = FakeChannel::new(|_| None);
        assert!(detect_os(&ch).is_err());
    }

    #[test]
    fn full_probe_linux() {
        let ch = FakeChannel::new(linux_server);
        let info = run_probe(&ch, None).unwrap();
        assert_eq!(info["os"], "linux");
        assert_eq!(info["wt_home"], "/opt/ptc/Windchill_12.0");
        assert_eq!(info["windchill_version"], "12.0.2.0");
        assert_eq!(info["db"]["type"], "oracle");
        assert_eq!(info["db"]["user"], "windchill");
        assert_eq!(info["db"]["password"], "dbpw");
        // linux_server 不响应部署命令 → 自动部署失败，降级为 warning，不阻断 init
        assert_eq!(info["helper"], "deploy_failed");
        assert_eq!(info["warnings"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn full_probe_windows_where_hit() {
        let ch = FakeChannel::new(|cmd: &str| {
            if cmd == "uname -s" {
                return Some(fail());
            }
            if cmd == "ver" {
                return Some(ok("Microsoft Windows [Version 10.0.17763]\n"));
            }
            if cmd == "where windchill" {
                return Some(ok("D:\\ptc\\Windchill_12.0\\bin\\windchill.bat\n"));
            }
            if cmd
                == "if exist \"D:\\ptc\\Windchill_12.0\\bin\\windchill.bat\" (exit 0) else (exit 1)"
            {
                return Some(ok(""));
            }
            if cmd.contains("version")
                && cmd.to_lowercase().contains("windchill")
                && cmd.contains("JAVA_HOME=")
            {
                return Some(ok("Windchill 12.1.0.0\n"));
            }
            if cmd == "type \"D:\\ptc\\Windchill_12.0\\db\\db.properties\"" {
                return Some(ok(DB_PROPERTIES));
            }
            None
        });
        let info = run_probe(&ch, None).unwrap();
        assert_eq!(info["os"], "windows");
        assert_eq!(info["wt_home"], "D:\\ptc\\Windchill_12.0");
        assert_eq!(info["windchill_version"], "12.1.0.0");
    }

    #[test]
    fn wt_home_manual_override_invalid() {
        let ch = FakeChannel::new(linux_server);
        let err = run_probe(&ch, Some("/no/such/wt")).unwrap_err();
        assert!(err.message.contains("--wt-home"));
    }

    #[test]
    fn env_fallback_for_wt_home() {
        // which 失败 → WT_HOME 环境变量命中
        let ch = FakeChannel::new(|cmd: &str| {
            if cmd == "uname -s" {
                return Some(ok("Linux\n"));
            }
            if cmd.starts_with("which ") {
                return Some(fail());
            }
            if cmd == "printenv WT_HOME" {
                return Some(ok("/ptc/Windchill\n"));
            }
            if cmd == "test -f \"/ptc/Windchill/bin/windchill\"" {
                return Some(ok(""));
            }
            if cmd.contains("version") && cmd.contains("JAVA_HOME=") {
                return Some(ok("12.0.2.0\n"));
            }
            if cmd == "cat \"/ptc/Windchill/db/db.properties\"" {
                return Some(ok("wt.pom.jdbc.url=jdbc:oracle:thin:@//db:1521/wind\n"));
            }
            None
        });
        let info = run_probe(&ch, None).unwrap();
        assert_eq!(info["wt_home"], "/ptc/Windchill");
    }

    #[test]
    fn db_missing_degrades_to_warning() {
        let ch = FakeChannel::new(|cmd: &str| {
            if cmd == "uname -s" {
                return Some(ok("Linux\n"));
            }
            if cmd.starts_with("which ") {
                return Some(fail());
            }
            if cmd.starts_with("ls -d /opt/ptc/Windchill_*") {
                return Some(ok("/opt/ptc/Windchill_12.0\n"));
            }
            if cmd == "test -f \"/opt/ptc/Windchill_12.0/bin/windchill\"" {
                return Some(ok(""));
            }
            if cmd.contains("version") && cmd.contains("JAVA_HOME=") {
                return Some(ok("12.0.2.0\n"));
            }
            None // db.properties 与 glob 全部读不到
        });
        let info = run_probe(&ch, None).unwrap();
        assert!(info["db"].is_null());
        assert!(
            info["warnings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|w| w.as_str().unwrap().contains("db.properties"))
        );
    }
}
