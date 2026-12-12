//! 服务端 Java helper（wc-helper）部署与调用协议。
//!
//! 远端布局（相对 WT_HOME）：
//!
//! ```text
//! src/ext/wccli/WcHelper.java          内置源码上传而来
//! codebase/ext/wccli/WcHelper*.class   javac 编译输出，供 MethodServer 加载
//! src/ext/wccli/VERSION                内置源码 sha256 前 16 位
//! ```
//!
//! `ensure_deployed` 是"运行时自愈"入口：比对远端 VERSION 与本地源码 hash，
//! 缺失或不一致则自动 上传源码 → 远程编译 → ping 自测（P4 实现）。
//! 调用协议：stdout 中首个 WC_RESULT_OK / WC_RESULT_ERR 标记行，其后为一行 JSON payload。

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::error::WcError;
use crate::remote;
use crate::ssh::{Channel, ShellSession, decode_output};

pub const MAIN_CLASS: &str = "ext.wccli.WcHelper";
pub const RESULT_OK: &str = "WC_RESULT_OK";
pub const RESULT_ERR: &str = "WC_RESULT_ERR";

pub const COMPILE_TIMEOUT: u64 = 300;
pub const PING_TIMEOUT: u64 = 180;
pub const INVOKE_TIMEOUT: u64 = 300;
pub const SHELL_TIMEOUT: u64 = 600;

/// helper 通道错误。
#[derive(Debug)]
pub struct HelperError(pub String);

impl std::fmt::Display for HelperError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for HelperError {}

impl From<HelperError> for WcError {
    fn from(e: HelperError) -> WcError {
        WcError::msg(e.0)
    }
}

/// 在远端 windchill shell 中执行命令的交互式会话。
///
/// 打开后保持一个 shell 通道，通过唯一标记判断初始化和命令完成。
/// 不依赖提示符：不同 Windchill/OS 的提示符可能是 `wt>`，也可能是普通
/// `user@host C:\path>`，Windows OpenSSH 还会夹带 ANSI 光标控制序列。
pub struct WindchillShell {
    os_type: String,
    shell: Box<dyn ShellSession>,
    buf: String,
}

static EXIT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^__WC_EXIT__(\d+)\s*$").expect("exit"));
static ANSI_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07]*(?:\x07|\x1b\\))").expect("ansi")
});

impl WindchillShell {
    /// 打开 shell 通道并进入 windchill shell（UUID 标记就绪，不依赖提示符）。
    pub fn open(
        channel: &dyn Channel,
        os_type: &str,
        wt_home: &str,
        windchill_path: &str,
    ) -> Result<WindchillShell, HelperError> {
        let shell = channel
            .open_shell()
            .map_err(|e| HelperError(format!("打开交互 shell 失败: {e}")))?;
        let mut session = WindchillShell {
            os_type: os_type.to_string(),
            shell,
            buf: String::new(),
        };
        if let Err(e) = session.enter(wt_home, windchill_path) {
            session.close();
            return Err(e);
        }
        Ok(session)
    }

    fn enter(&mut self, wt_home: &str, windchill_path: &str) -> Result<(), HelperError> {
        let command = if remote::is_windows(&self.os_type) {
            format!("cd /d \"{wt_home}\" && \"{windchill_path}\" shell")
        } else {
            format!("cd \"{wt_home}\" && \"{windchill_path}\" shell")
        };
        self.send(&command)?;
        // 输入会被 PTY 回显，所以不能只搜索固定文本；必须等待单独成行的唯一标记。
        let marker = format!("__WC_READY__{}", uuid::Uuid::new_v4().simple());
        self.send(&format!("echo {marker}"))?;
        let ready = Regex::new(&format!(r"(?m)^{}\s*$", regex::escape(&marker))).expect("ready");
        self.read_until(&ready, 120, "进入 windchill shell", None)?;
        Ok(())
    }

    fn send(&mut self, text: &str) -> Result<(), HelperError> {
        self.shell
            .write_all(format!("{text}\n").as_bytes())
            .map_err(|e| HelperError(format!("写入 windchill shell 失败: {e}")))
    }

    fn strip_ansi(text: &str) -> String {
        ANSI_RE.replace_all(text, "").replace('\r', "")
    }

    /// 轮询读取远端输出直至命中 pattern；on_output 接收清洗后的新增文本。
    fn read_until(
        &mut self,
        pattern: &Regex,
        timeout_secs: u64,
        purpose: &str,
        mut on_output: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String, HelperError> {
        let start = std::time::Instant::now();
        let mut emitted_len = 0usize;
        while start.elapsed() < std::time::Duration::from_secs(timeout_secs) {
            let chunk = self.shell.read_available();
            if !chunk.is_empty() {
                self.buf.push_str(&decode_output(&chunk));
                let cleaned = Self::strip_ansi(&self.buf);
                if let Some(cb) = on_output.as_mut() {
                    let new = cleaned.get(emitted_len..).unwrap_or_default();
                    if !new.is_empty() {
                        cb(new);
                        emitted_len = cleaned.len();
                    }
                }
                if pattern.is_match(&cleaned).unwrap_or(false) {
                    self.buf.clear();
                    return Ok(cleaned);
                }
            }
            if self.shell.is_closed() {
                break;
            }
            if chunk.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        let excerpt = tail_str(&Self::strip_ansi(&self.buf), 500);
        self.buf.clear();
        let reason = if self.shell.is_closed() {
            "远端 shell 已关闭".to_owned()
        } else {
            format!("超时（{timeout_secs}s）")
        };
        Err(HelperError(format!("{purpose}{reason}: {excerpt}")))
    }

    /// 执行命令，返回去掉退出标记和提示符的输出。
    ///
    /// check=true 时 exit_code != 0 会抛 HelperError；check=false 时仅返回输出。
    /// on_output 可接收实时输出增量（用于长时间命令打印进度）。
    pub fn run(
        &mut self,
        cmd: &str,
        timeout_secs: u64,
        check: bool,
        on_output: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String, HelperError> {
        let wrapped = if remote::is_windows(&self.os_type) {
            // call 触发二次变量展开，避免同一行中的 %ERRORLEVEL% 在命令执行前取旧值
            format!("{cmd} & call echo __WC_EXIT__%%ERRORLEVEL%%")
        } else {
            format!("{cmd}; rc=$?; echo __WC_EXIT__$rc")
        };
        self.send(&wrapped)?;
        let output = self.read_until(
            &EXIT_RE,
            timeout_secs,
            "等待 windchill shell 命令完成",
            on_output,
        )?;
        let matches: Vec<(usize, usize, String)> = EXIT_RE
            .captures_iter(&output)
            .flatten()
            .map(|c| {
                let m = c.get(0).expect("group 0");
                let code = c.get(1).map(|g| g.as_str().to_string()).unwrap_or_default();
                (m.start(), m.end(), code)
            })
            .collect();
        let Some((start, _end, code)) = matches.last() else {
            return Err(HelperError(format!(
                "windchill shell 未返回命令退出码: {}",
                tail_str(&output, 500)
            )));
        };
        let exit_code: i32 = code.parse().unwrap_or(-1);
        // 标记后的内容只是下一次命令提示符，不能混入 helper 的 JSON payload。
        let cleaned = output[..*start].trim_end().to_string();
        if check && exit_code != 0 {
            return Err(HelperError(format!(
                "windchill shell 命令失败（exit {exit_code}）: {}",
                tail_str(&cleaned, 500)
            )));
        }
        Ok(cleaned)
    }

    pub fn close(&mut self) {
        let _ = self.send("exit");
        self.shell.close();
    }
}

fn tail_str(s: &str, n: usize) -> String {
    let start = s
        .char_indices()
        .rev()
        .nth(n)
        .map_or(0, |(i, c)| i + c.len_utf8());
    s[start..].to_owned()
}

// ---- 源码版本（内置资产的 sha256 前 16 位） ----

/// 内置所有源码的版本标识：全部 .java 文件内容 sha256 前 16 位。
pub fn local_version() -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    let files = crate::java_assets::list_java_sources("helper").expect("内置 helper 源码缺失");
    for (_name, content) in &files {
        hasher.update(content);
    }
    hex::encode(hasher.finalize())[..16].to_string()
}

/// 读远端 VERSION 文件（取首个 token）；不存在返回 None。
pub fn read_remote_version(channel: &dyn Channel, os_type: &str, wt_home: &str) -> Option<String> {
    let res = channel.exec(
        &remote::read_file(os_type, &remote::helper_version_file(os_type, wt_home)),
        None,
    );
    if res.exit_code != 0 {
        return None;
    }
    res.stdout.split_whitespace().next().map(str::to_string)
}

/// 进度回调类型。
pub type Progress<'a> = Option<&'a mut dyn FnMut(&str)>;

fn report(progress: &mut Progress<'_>, message: &str) {
    if let Some(cb) = progress.as_mut() {
        cb(message);
    }
}

// ---- WC_RESULT 协议 ----

/// 解析 WC_RESULT 协议。返回 (ok, payload)；找不到标记行返回 None。
///
/// 标记行之前允许有 windchill shell 的横幅等杂输出；payload 是标记行之后
/// 的内容，优先按 JSON 解析，失败则保留原文本。
pub fn parse_result(stdout: &str) -> Option<(bool, serde_json::Value)> {
    let lines: Vec<&str> = stdout.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let marker = line.trim();
        if marker == RESULT_OK || marker == RESULT_ERR {
            let text = lines[i + 1..].join("\n").trim().to_string();
            let payload = if text.is_empty() {
                serde_json::Value::String(String::new())
            } else {
                serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text))
            };
            return Some((marker == RESULT_OK, payload));
        }
    }
    None
}

fn payload_error(payload: &serde_json::Value) -> String {
    match payload {
        serde_json::Value::Object(map) => map
            .get("error")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| payload.to_string()),
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// 构造启动命令；profile.commands['helper.launch'] 可覆盖（支持 {args} 占位）。
fn launch_cmd(
    os_type: &str,
    wt_home: &str,
    args: &[&str],
    profile: &crate::config::Profile,
    windchill_path: Option<&str>,
) -> String {
    let template = profile.command("helper.launch").map(str::to_string);
    let cmd = match template {
        Some(template) => {
            let arg_str = args
                .iter()
                .map(|a| remote::sh_quote(os_type, a))
                .collect::<Vec<_>>()
                .join(" ");
            if template.contains("{args}") {
                template.replace("{args}", &arg_str)
            } else {
                format!("{template} {arg_str}")
            }
        }
        None => {
            remote::default_helper_launch_cmd(os_type, wt_home, MAIN_CLASS, args, windchill_path)
        }
    };
    remote::wrap_in_wt_home(os_type, wt_home, &cmd)
}

/// 启动 helper 并解析协议；协议级失败抛 HelperError。
fn run_helper_cmd(
    channel: &dyn Channel,
    os_type: &str,
    wt_home: &str,
    args: &[&str],
    profile: &crate::config::Profile,
    timeout: u64,
) -> Result<(bool, serde_json::Value), HelperError> {
    let windchill_path = remote::find_windchill_bin(channel, os_type, wt_home);
    let cmd = launch_cmd(os_type, wt_home, args, profile, windchill_path.as_deref());
    let res = channel.exec(&cmd, Some(timeout));
    match parse_result(&res.stdout) {
        Some(parsed) => Ok(parsed),
        None => {
            let raw = if res.stdout.trim().is_empty() {
                res.stderr.trim()
            } else {
                res.stdout.trim()
            };
            let excerpt: String = raw.chars().take(500).collect();
            Err(HelperError(format!(
                "helper 输出缺少 {RESULT_OK}/{RESULT_ERR} 标记（exit {}），\
                 启动命令可能不适用于该 Windchill 版本；可用 profile.commands['helper.launch'] \
                 覆盖启动模板。原始输出: {excerpt}",
                res.exit_code
            )))
        }
    }
}

/// 执行 helper ping 自检，返回 payload；失败抛 HelperError。
pub fn ping(
    channel: &dyn Channel,
    os_type: &str,
    wt_home: &str,
    profile: &crate::config::Profile,
    local: bool,
    timeout: u64,
) -> Result<serde_json::Value, HelperError> {
    let mut args = vec!["ping"];
    if local {
        args.push("--local");
    }
    let (ok, payload) = run_helper_cmd(channel, os_type, wt_home, &args, profile, timeout)?;
    if !ok {
        return Err(HelperError(format!(
            "helper ping 自检失败: {}",
            payload_error(&payload)
        )));
    }
    if payload.is_object() {
        Ok(payload)
    } else {
        Ok(serde_json::json!({ "raw": payload }))
    }
}

/// 确认 javac 确实在标准包路径生成了主 class，避免只看 exit code 误报成功。
fn verify_compiled_class(
    channel: &dyn Channel,
    os_type: &str,
    wt_home: &str,
    progress: &mut Progress<'_>,
) -> Result<(), HelperError> {
    let class_path = remote::helper_class_path(os_type, wt_home);
    report(progress, &format!("检查编译产物: {class_path}"));
    let result = channel.exec(&remote::test_file(os_type, &class_path), None);
    if result.exit_code != 0 {
        return Err(HelperError(format!(
            "javac 返回成功但未找到编译产物: {class_path}。请检查 helper.compile 的 -d 输出目录和 package ext.wccli"
        )));
    }
    Ok(())
}

/// 确保远端 helper 与内置版本一致（运行时自愈入口）。
///
/// 版本一致直接返回 `{"status": "current"}`；否则上传源码 → 远程编译 →
/// 写 VERSION → ping 自测，返回 `{"status": "deployed", "ping": ...}`。
/// 编译/自测失败抛 HelperError（message 含降级提示）。
pub fn ensure_deployed(
    channel: &dyn Channel,
    os_type: &str,
    wt_home: &str,
    profile: &crate::config::Profile,
    force: bool,
    mut progress: Progress<'_>,
) -> Result<serde_json::Value, HelperError> {
    let version = local_version();
    report(&mut progress, &format!("本地 helper 版本: {version}"));
    if !force && read_remote_version(channel, os_type, wt_home).as_deref() == Some(version.as_str())
    {
        report(&mut progress, "远端版本一致，无需重新部署");
        return Ok(serde_json::json!({ "status": "current", "version": version }));
    }

    let home = remote::helper_dir(os_type, wt_home);
    report(&mut progress, &format!("创建远端目录: {home}"));
    let res = channel.exec(&remote::mkdir_cmd(os_type, &home), None);
    if res.exit_code != 0 {
        return Err(HelperError(format!(
            "创建远端 helper 目录失败 {home}: {}",
            if res.stderr.trim().is_empty() {
                res.stdout.trim()
            } else {
                res.stderr.trim()
            }
        )));
    }

    // 上传所有 .java 文件到远端
    report(&mut progress, &format!("上传 helper 源码到: {home}"));
    let source_files = crate::java_assets::list_java_sources("helper")
        .map_err(|e| HelperError(format!("src/java/helper 目录未找到任何 .java 文件: {e}")))?;
    for (filename, content) in &source_files {
        let remote_path = remote::join(os_type, &[&home, filename]);
        report(&mut progress, &format!("  上传 {filename}"));
        let tmp = tempfile::Builder::new()
            .prefix(filename)
            .suffix(".java")
            .tempfile()
            .map_err(|e| HelperError(format!("创建临时文件失败: {e}")))?;
        std::fs::write(tmp.path(), content)
            .map_err(|e| HelperError(format!("写临时文件失败: {e}")))?;
        let upload = channel.upload(&tmp.path().to_string_lossy(), &remote_path);
        drop(tmp);
        upload.map_err(|e| HelperError(format!("上传 helper 源码失败 {remote_path}: {e}")))?;
    }
    report(
        &mut progress,
        &format!("源码上传完成（{} 个文件）", source_files.len()),
    );

    let has_custom =
        profile.command("helper.compile").is_some() || profile.command("helper.launch").is_some();
    // Windows 的 windchill shell 提示符并不稳定（10.2 常返回普通 cmd prompt，
    // OpenSSH 还会插入 ANSI 光标序列）。编译和启动都能用 exec_command 完成，
    // 因此 Windows 始终走非交互路径，避免等待 prompt 卡死。
    let use_shell = !remote::is_windows(os_type) && !has_custom;
    report(
        &mut progress,
        if use_shell {
            "执行模式: 交互式 windchill shell"
        } else {
            "执行模式: 非交互 exec_command"
        },
    );

    let payload = if use_shell {
        // 默认路径：进入 windchill shell，在同一会话中编译 + ping。
        // 通道不支持交互 shell 时回退非交互 exec（对齐 Python 的 isinstance 判断语义）。
        match channel.open_shell() {
            Ok(_shell_session) => {
                let compile_cmd = remote::default_helper_compile_cmd(os_type, wt_home);
                let version_file = remote::helper_version_file(os_type, wt_home);
                let write_ver = remote::write_file_cmd(os_type, &version_file, &version);
                let ping_cmd = format!("{MAIN_CLASS} 'ping' '--local'");

                let windchill_path = remote::find_windchill_bin(channel, os_type, wt_home);
                let Some(windchill_path) = windchill_path else {
                    return Err(HelperError(format!(
                        "WT_HOME 下未找到 windchill 命令: {wt_home}"
                    )));
                };
                report(
                    &mut progress,
                    &format!("进入 windchill shell: {windchill_path}"),
                );
                let mut shell = WindchillShell::open(channel, os_type, wt_home, &windchill_path)?;
                let shell_result = (|| -> Result<serde_json::Value, HelperError> {
                    report(
                        &mut progress,
                        &format!("编译 helper（超时 {COMPILE_TIMEOUT}s），命令: {compile_cmd}"),
                    );
                    shell.run(&compile_cmd, COMPILE_TIMEOUT, true, None)?;
                    verify_compiled_class(channel, os_type, wt_home, &mut progress)?;
                    report(&mut progress, "编译完成且 class 已生成，开始本地 ping 自测");
                    let output = shell.run(&ping_cmd, PING_TIMEOUT, true, None)?;
                    report(&mut progress, "ping 自测完成，写入 VERSION");
                    shell.run(&write_ver, 30, true, None)?;
                    match parse_result(&output) {
                        None => Err(HelperError(format!(
                            "helper 部署后自测失败: 输出缺少 {RESULT_OK}/{RESULT_ERR} 标记。\
                             可用 profile.commands['helper.launch'] 覆盖启动模板。原始输出: {}",
                            tail_str(&output, 500)
                        ))),
                        Some((false, payload)) => Err(HelperError(format!(
                            "helper 自测失败: {}",
                            payload_error(&payload)
                        ))),
                        Some((true, payload)) => Ok(if payload.is_object() {
                            payload
                        } else {
                            serde_json::json!({ "raw": payload })
                        }),
                    }
                })();
                shell.close();
                shell_result?
            }
            Err(_) => {
                exec_deploy_path(channel, os_type, wt_home, profile, &version, &mut progress)?
            }
        }
    } else {
        exec_deploy_path(channel, os_type, wt_home, profile, &version, &mut progress)?
    };

    report(&mut progress, "helper 重新部署完成");
    Ok(serde_json::json!({
        "status": "deployed",
        "version": version,
        "ping": payload,
    }))
}

/// 非交互 exec 部署路径（有自定义命令或通道不支持交互 shell 时）。
fn exec_deploy_path(
    channel: &dyn Channel,
    os_type: &str,
    wt_home: &str,
    profile: &crate::config::Profile,
    version: &str,
    progress: &mut Progress<'_>,
) -> Result<serde_json::Value, HelperError> {
    let compile_cmd = profile
        .command("helper.compile")
        .map(str::to_string)
        .unwrap_or_else(|| remote::default_helper_compile_cmd(os_type, wt_home));
    let wrapped_compile = remote::wrap_in_wt_home(os_type, wt_home, &compile_cmd);
    report(
        progress,
        &format!("编译 helper（超时 {COMPILE_TIMEOUT}s），命令: {wrapped_compile}"),
    );
    let res = channel.exec(&wrapped_compile, Some(COMPILE_TIMEOUT));
    if res.exit_code != 0 {
        return Err(HelperError(format!(
            "远程编译 helper 失败（javac exit {}）: {}。\
             若服务器 PATH 没有 javac，可用 profile.commands['helper.compile'] 指定完整 \
             javac 路径（Windchill 自带 JDK 一般在 <WT_HOME>/../Java 或安装时指定的 JDK 下）；\
             也可在本地编译后把 class 上传为降级方案",
            res.exit_code,
            if res.stderr.trim().is_empty() {
                res.stdout.trim()
            } else {
                res.stderr.trim()
            }
        )));
    }
    verify_compiled_class(channel, os_type, wt_home, progress)?;
    report(progress, "编译完成且 class 已生成，开始本地 ping 自测");
    let payload = ping(channel, os_type, wt_home, profile, true, PING_TIMEOUT)?;
    report(progress, "ping 自测完成，写入 VERSION");
    let version_file = remote::helper_version_file(os_type, wt_home);
    let write_res = channel.exec(
        &remote::write_file_cmd(os_type, &version_file, version),
        None,
    );
    if write_res.exit_code != 0 {
        return Err(HelperError(format!(
            "写入 helper VERSION 失败: {}",
            if write_res.stderr.trim().is_empty() {
                write_res.stdout.trim()
            } else {
                write_res.stderr.trim()
            }
        )));
    }
    Ok(payload)
}

// Windows CMD / windchill.exe 会破坏的字符：管道、重定向、以及非 ASCII（易打乱引号配对）
fn needs_args_b64(value: &str) -> bool {
    value.chars().any(|ch| {
        matches!(
            ch,
            '&' | '|' | '<' | '>' | '^' | '(' | ')' | '\r' | '\n' | '"'
        ) || (ch as u32) > 127
    })
}

fn b64_json(payload: &[&str]) -> String {
    let json = serde_json::to_string(&payload).unwrap_or_default();
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(json.as_bytes())
}

/// call/invoke 的 args 已是 JSON 文本，直接 base64，不再二次序列化。
fn b64_json_raw(text: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(text.as_bytes())
}

/// 把易被 Windows CMD / windchill.exe 破坏的参数改为 --args-b64。
///
/// - call/invoke：JSON 参数数组
/// - type-attr-add：始终打包 [type, attr, dataType, displayName, isIBA, isMultiValue]
///   （软类型内部名常含 ``|``，显示名常含中文）
/// - type-show / type-data：类型名含 ``|`` 或非 ASCII 时打包 [typeName]
pub fn encode_call_args_b64(helper_args: &[&str]) -> Vec<String> {
    if helper_args.is_empty() {
        return helper_args.iter().map(|s| s.to_string()).collect();
    }
    let cmd = helper_args[0];
    if cmd == "type-attr-add" && helper_args.len() >= 6 {
        let mut packed: Vec<String> = helper_args[1..6].iter().map(|s| s.to_string()).collect();
        // isMultiValue 缺省 = 单值（兼容旧 5 参调用方）
        while packed.len() < 6 {
            packed.push("false".to_string());
        }
        let refs: Vec<&str> = packed.iter().map(String::as_str).collect();
        return vec!["type-attr-add".into(), "--args-b64".into(), b64_json(&refs)];
    }
    if (cmd == "type-show" || cmd == "type-data")
        && helper_args.len() >= 2
        && needs_args_b64(helper_args[1])
    {
        let mut out = vec![
            cmd.to_string(),
            "--args-b64".into(),
            b64_json(&[helper_args[1]]),
        ];
        out.extend(helper_args[2..].iter().map(|s| s.to_string()));
        return out;
    }
    if helper_args.len() >= 3 && (cmd == "call" || cmd == "invoke") {
        let mut out = vec![
            cmd.to_string(),
            helper_args[1].to_string(),
            "--args-b64".into(),
            b64_json_raw(helper_args[2]),
        ];
        out.extend(helper_args[3..].iter().map(|s| s.to_string()));
        return out;
    }
    helper_args.iter().map(|s| s.to_string()).collect()
}

/// 自愈部署后执行一个 helper 子命令，返回 `{ok, payload, deploy}`。
///
/// as_user 非空时要求 as_password；两者都通过启动参数交给 RMS 客户端。
#[allow(clippy::too_many_arguments)]
pub fn invoke(
    channel: &dyn Channel,
    os_type: &str,
    wt_home: &str,
    helper_args: &[&str],
    profile: &crate::config::Profile,
    local: bool,
    timeout: u64,
    as_user: Option<&str>,
    as_password: Option<&str>,
) -> Result<serde_json::Value, HelperError> {
    if as_user.is_some() && local {
        return Err(HelperError(
            "--as 依赖 RemoteMethodServer 认证，不能与 --local 同时使用".to_string(),
        ));
    }
    let mut args = Vec::new();
    if let Some(user) = as_user {
        let Some(password) = as_password.filter(|p| !p.is_empty()) else {
            return Err(HelperError(format!(
                "--as {user} 需要密码：请向用户索要后追加 --password <明文>"
            )));
        };
        // Windows CMD 会展开 % 和 !，windchill.exe 也可能改写引号、空格和反斜杠。
        // 任一凭据遇到这类字符时，将两者一起按 UTF-8 编码成一个参数。
        let needs_encoding = |value: &str| {
            needs_args_b64(value)
                || value.contains(['%', '!', '\\'])
                || value.chars().any(char::is_whitespace)
        };
        if remote::is_windows(os_type) && (needs_encoding(user) || needs_encoding(password)) {
            args.extend(["--credentials-b64".into(), b64_json(&[user, password])]);
        } else {
            args.extend([
                "--as".into(),
                user.into(),
                "--password".into(),
                password.into(),
            ]);
        }
    }
    args.extend(encode_call_args_b64(helper_args));
    if local {
        args.push("--local".to_string());
    }
    let deploy = ensure_deployed(channel, os_type, wt_home, profile, false, None)?;
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (ok, payload) = run_helper_cmd(channel, os_type, wt_home, &arg_refs, profile, timeout)?;
    Ok(serde_json::json!({ "ok": ok, "payload": payload, "deploy": deploy }))
}

#[cfg(test)]
mod shell_tests {
    use super::*;
    use crate::ssh::ChannelError;

    struct Broken;
    impl ShellSession for Broken {
        fn read_available(&mut self) -> Vec<u8> {
            panic!("unexpected read")
        }
        fn write_all(&mut self, _: &[u8]) -> Result<(), ChannelError> {
            Err(ChannelError::Io("disconnected".into()))
        }
        fn close(&mut self) {}
    }

    #[test]
    fn write_failure_stops_before_waiting_for_marker() {
        let mut shell = WindchillShell {
            os_type: "linux".into(),
            shell: Box::new(Broken),
            buf: String::new(),
        };
        assert!(
            shell
                .run("echo test", 30, true, None)
                .unwrap_err()
                .0
                .contains("disconnected")
        );
    }

    struct Closed;
    impl ShellSession for Closed {
        fn is_closed(&self) -> bool {
            true
        }
        fn read_available(&mut self) -> Vec<u8> {
            "连接中断".as_bytes().to_vec()
        }
        fn write_all(&mut self, _: &[u8]) -> Result<(), ChannelError> {
            Ok(())
        }
        fn close(&mut self) {}
    }

    #[test]
    fn closed_shell_keeps_final_diagnostic() {
        let mut shell = WindchillShell {
            os_type: "linux".into(),
            shell: Box::new(Closed),
            buf: String::new(),
        };
        let err = shell.run("echo test", 1, true, None).unwrap_err();
        assert!(err.0.contains("已关闭") && err.0.contains("连接中断"));
        assert_eq!(tail_str("你好世界", 2), "世界");
    }
}
