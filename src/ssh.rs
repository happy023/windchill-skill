//! SSH 通道抽象。
//!
//! `Channel` 是 trait，所有依赖 SSH 的上层逻辑（探测、status、shell）只面向它，
//! 便于测试时用 Fake 替换；`SshChannel` 是真实实现（纯 Rust：russh + russh-sftp）。
//!
//! 真实通道在每次 exec/upload/download 前把操作打印到本地 stderr（``[wc ssh]``），
//! 不污染 stdout 的 JSON。设 `WC_SSH_TRACE=0` 可关闭；命令中的密码会脱敏。

use std::io::Write;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use regex::Regex;
use russh::client::{self, Msg};
use russh::keys::agent::{AgentIdentity, client::AgentClient};
use russh::keys::{self, HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{ChannelMsg, Disconnect};
use russh_sftp::client::SftpSession;
use tokio::io::AsyncWriteExt;
use tokio::runtime::Runtime;
use tokio::sync::Mutex;

use crate::error::WcError;

/// 自适应解码：先 UTF-8，出现替换字符则回退 GBK。
pub fn decode_output(data: &[u8]) -> String {
    let (text, _, _) = encoding_rs::UTF_8.decode(data);
    if text.contains('\u{FFFD}') {
        let (gbk, _, had_errors) = encoding_rs::GBK.decode(data);
        if !had_errors {
            return gbk.into_owned();
        }
    }
    text.into_owned()
}

/// 是否在本地打印远端操作；默认开，`WC_SSH_TRACE=0` 关闭。
pub fn ssh_trace_enabled() -> bool {
    let flag = std::env::var("WC_SSH_TRACE").unwrap_or_else(|_| "1".into());
    !matches!(
        flag.trim().to_lowercase().as_str(),
        "0" | "false" | "no" | "off"
    )
}

static REDACT_PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    // Windows sh_quote uses double quotes; POSIX sh_quote joins literal single quotes with '\''.
    let arg = r#"(?:'[^']*'(?:\\''[^']*')*|"[^"]*"|\S+)"#;
    vec![
        (
            Regex::new(&format!(
                r#"((?:"--as"|'--as') {arg} (?:"--password"|'--password') ){arg}"#
            ))
            .unwrap(),
            "${1}***",
        ),
        (
            Regex::new(&format!(
                r#"((?:"--credentials-b64"|'--credentials-b64') ){arg}"#
            ))
            .unwrap(),
            "${1}***",
        ),
        // schtasks /rp <password>
        (Regex::new(r"(?i)(/rp\s+)\S+").unwrap(), "${1}***"),
        // password=... / Password: ...
        (
            Regex::new(r"(?i)(password\s*[=:]\s*)\S+").unwrap(),
            "${1}***",
        ),
    ]
});

/// 脱敏命令字符串中的常见密码片段后再打印。
pub fn redact_remote_command(command: &str) -> String {
    let mut out = command.to_string();
    for (pat, repl) in REDACT_PATTERNS.iter() {
        out = pat.replace_all(&out, *repl).into_owned();
    }
    out
}

/// 把即将执行的远端操作打到本地 stderr。
pub fn trace_remote(kind: &str, detail: &str) {
    if !ssh_trace_enabled() {
        return;
    }
    let _ = writeln!(
        std::io::stderr(),
        "[wc ssh] {kind}: {}",
        redact_remote_command(detail)
    );
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExecResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

/// SFTP 列目录/stat 的一条元数据。
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteAttr {
    pub name: String,
    pub kind: AttrKind, // file | dir | other
    pub size: Option<u64>,
    pub mtime: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttrKind {
    File,
    Dir,
    Other,
}

impl AttrKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AttrKind::File => "file",
            AttrKind::Dir => "dir",
            AttrKind::Other => "other",
        }
    }

    fn from_sftp(meta: &russh_sftp::protocol::FileAttributes) -> AttrKind {
        if meta.is_dir() {
            AttrKind::Dir
        } else if meta.is_regular() {
            AttrKind::File
        } else {
            AttrKind::Other
        }
    }
}

/// 通道操作的错误类型（文件不存在/传输失败等，调用方按需转换成 WcError）。
#[derive(Debug)]
pub enum ChannelError {
    NotFound(String),
    Io(String),
    Auth(String),
    Protocol(String),
}

impl std::fmt::Display for ChannelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChannelError::NotFound(p) => write!(f, "远端路径不存在: {p}"),
            ChannelError::Io(m) => write!(f, "{m}"),
            ChannelError::Auth(m) => write!(f, "{m}"),
            ChannelError::Protocol(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for ChannelError {}

fn sftp_error(path: &str, error: russh_sftp::client::error::Error) -> ChannelError {
    use russh_sftp::{client::error::Error, protocol::StatusCode};
    match error {
        Error::Status(status) if status.status_code == StatusCode::NoSuchFile => {
            ChannelError::NotFound(path.to_owned())
        }
        other => ChannelError::Io(format!("SFTP {path}: {other}")),
    }
}

/// 交互式 shell 会话（windchill shell / helper 部署用）。
pub trait ShellSession: Send {
    /// 读取远端输出直至超时；返回本段累计的原始字节。
    fn read_available(&mut self) -> Vec<u8>;
    /// 暂时没有数据与远端已关闭需要区别处理。
    fn is_closed(&self) -> bool {
        false
    }
    /// 写入命令（调用方自带换行）。
    fn write_all(&mut self, data: &[u8]) -> Result<(), ChannelError>;
    fn close(&mut self);
}

/// 远程执行通道：exec 命令 + SFTP 上传/下载/列目录。
pub trait Channel: Send {
    fn exec(&self, command: &str, timeout_secs: Option<u64>) -> ExecResult;
    fn upload(&self, local_path: &str, remote_path: &str) -> Result<(), ChannelError>;
    fn download(&self, remote_path: &str, local_path: &str) -> Result<(), ChannelError>;
    fn listdir_attr(&self, remote_path: &str) -> Result<Vec<RemoteAttr>, ChannelError>;
    fn stat(&self, remote_path: &str) -> Result<RemoteAttr, ChannelError>;
    fn open_shell(&self) -> Result<Box<dyn ShellSession>, ChannelError>;
    fn close(&self);
}

/// 从远端路径取 basename（兼容 Win/Linux 分隔符）。
pub fn remote_basename(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let name = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    if name.is_empty() {
        path.to_string()
    } else {
        name.to_string()
    }
}

/// 内网运维场景：自动接受 host key（对齐 Python AutoAddPolicy）。
struct AcceptAllHandler;

impl client::Handler for AcceptAllHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

/// 基于 russh 的 SSH 通道，支持密钥 / 密码 / agent 认证。
pub struct SshChannel {
    runtime: Arc<Runtime>,
    handle: Arc<Mutex<client::Handle<AcceptAllHandler>>>,
}

/// 兼容旧名。
pub type Ssh2Channel = SshChannel;

const CONNECT_TIMEOUT_SECS: u64 = 15;

impl SshChannel {
    /// 建立连接并完成认证（对应 Python 版 ParamikoChannel）。
    pub fn connect(
        host: &str,
        user: &str,
        port: u16,
        password: Option<&str>,
        key_path: Option<&str>,
    ) -> Result<SshChannel, ChannelError> {
        if ssh_trace_enabled() {
            let _ = writeln!(std::io::stderr(), "[wc ssh] connect: {user}@{host}:{port}");
        }

        let runtime = Arc::new(
            Runtime::new()
                .map_err(|e| ChannelError::Io(format!("创建 Tokio runtime 失败: {e}")))?,
        );

        let host = host.to_string();
        let user = user.to_string();
        let password = password.map(|s| s.to_string());
        let key_path = key_path.map(|s| s.to_string());

        let handle = runtime.block_on(async {
            connect_async(&host, &user, port, password.as_deref(), key_path.as_deref()).await
        })?;

        Ok(SshChannel {
            runtime,
            handle: Arc::new(Mutex::new(handle)),
        })
    }

    async fn open_sftp(
        handle: &client::Handle<AcceptAllHandler>,
    ) -> Result<SftpSession, ChannelError> {
        let channel = handle
            .channel_open_session()
            .await
            .map_err(|e| ChannelError::Protocol(format!("打开 SFTP 通道失败: {e}")))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|e| ChannelError::Protocol(format!("请求 SFTP 子系统失败: {e}")))?;
        SftpSession::new(channel.into_stream())
            .await
            .map_err(|e| ChannelError::Io(format!("SFTP 会话失败: {e}")))
    }
}

async fn connect_async(
    host: &str,
    user: &str,
    port: u16,
    password: Option<&str>,
    key_path: Option<&str>,
) -> Result<client::Handle<AcceptAllHandler>, ChannelError> {
    let addr = format!("{host}:{port}");
    let addrs: Vec<SocketAddr> = addr
        .to_socket_addrs()
        .map_err(|e| ChannelError::Io(format!("地址解析失败 {addr}: {e}")))?
        .collect();
    let timeout = Duration::from_secs(CONNECT_TIMEOUT_SECS);
    let mut last_err = None;
    let mut std_stream = None;
    for sock in &addrs {
        match TcpStream::connect_timeout(sock, timeout) {
            Ok(s) => {
                std_stream = Some(s);
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }
    let std_stream = std_stream.ok_or_else(|| {
        ChannelError::Io(format!(
            "TCP 连接失败 {addr}: {}",
            last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "no address resolved".into())
        ))
    })?;
    std_stream
        .set_nonblocking(true)
        .map_err(|e| ChannelError::Io(format!("设置非阻塞失败: {e}")))?;
    let stream = tokio::net::TcpStream::from_std(std_stream)
        .map_err(|e| ChannelError::Io(format!("接管 TCP 流失败: {e}")))?;

    let config = Arc::new(client::Config {
        inactivity_timeout: Some(Duration::from_secs(300)),
        nodelay: true,
        ..Default::default()
    });

    let mut handle = client::connect_stream(config, stream, AcceptAllHandler)
        .await
        .map_err(|e| ChannelError::Protocol(format!("SSH 握手失败: {e}")))?;

    if let Some(key_path) = key_path {
        let key = keys::load_secret_key(key_path, None)
            .map_err(|e| ChannelError::Auth(format!("读取私钥失败 {key_path}: {e}")))?;
        let hash = handle
            .best_supported_rsa_hash()
            .await
            .map_err(|e| ChannelError::Auth(format!("查询 RSA 哈希算法失败: {e}")))?
            .flatten();
        let auth = handle
            .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
            .await
            .map_err(|e| ChannelError::Auth(format!("私钥认证失败 {user}@{host}:{port}: {e}")))?;
        if !auth.success() {
            return Err(ChannelError::Auth(format!(
                "私钥认证失败 {user}@{host}:{port}"
            )));
        }
    } else if let Some(password) = password {
        let auth = handle
            .authenticate_password(user, password)
            .await
            .map_err(|e| ChannelError::Auth(format!("密码认证失败 {user}@{host}:{port}: {e}")))?;
        if !auth.success() {
            return Err(ChannelError::Auth(format!(
                "密码认证失败 {user}@{host}:{port}"
            )));
        }
    } else {
        authenticate_with_agent(&mut handle, user, host, port).await?;
    }

    Ok(handle)
}

async fn authenticate_with_agent(
    handle: &mut client::Handle<AcceptAllHandler>,
    user: &str,
    host: &str,
    port: u16,
) -> Result<(), ChannelError> {
    #[cfg(unix)]
    {
        let mut agent = AgentClient::connect_env()
            .await
            .map_err(|e| ChannelError::Auth(format!("agent 不可用: {e}")))?
            .dynamic();
        try_agent_identities(handle, &mut agent, user, host, port).await
    }
    #[cfg(windows)]
    {
        // 优先 OpenSSH agent 命名管道，再试 Pageant。
        if let Ok(agent) = AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await {
            let mut agent = agent.dynamic();
            if try_agent_identities(handle, &mut agent, user, host, port)
                .await
                .is_ok()
            {
                return Ok(());
            }
        }
        let mut agent = AgentClient::connect_pageant()
            .await
            .map_err(|e| ChannelError::Auth(format!("agent 不可用: {e}")))?
            .dynamic();
        try_agent_identities(handle, &mut agent, user, host, port).await
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (handle, user, host, port);
        Err(ChannelError::Auth("当前平台不支持 SSH agent".into()))
    }
}

async fn try_agent_identities(
    handle: &mut client::Handle<AcceptAllHandler>,
    agent: &mut AgentClient<Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin>>,
    user: &str,
    host: &str,
    port: u16,
) -> Result<(), ChannelError> {
    if let Some(binding) = handle.agent_session_binding().cloned() {
        let _ = agent.bind_session(&binding, false).await;
    }

    let identities = agent
        .request_identities()
        .await
        .map_err(|e| ChannelError::Auth(format!("agent 身份列表失败: {e}")))?;

    let rsa_hash = handle
        .best_supported_rsa_hash()
        .await
        .ok()
        .and_then(|v| v)
        .flatten();

    for identity in identities {
        let ok = match identity {
            AgentIdentity::PublicKey { key, .. } => {
                let hash = rsa_hash_for_key(&key, rsa_hash);
                match handle
                    .authenticate_publickey_with(user, key, hash, agent)
                    .await
                {
                    Ok(r) => r.success(),
                    Err(_) => false,
                }
            }
            AgentIdentity::Certificate { certificate, .. } => {
                match handle
                    .authenticate_certificate_with(user, certificate, rsa_hash, agent)
                    .await
                {
                    Ok(r) => r.success(),
                    Err(_) => false,
                }
            }
        };
        if ok {
            return Ok(());
        }
    }

    Err(ChannelError::Auth(format!(
        "认证失败 {user}@{host}:{port}: agent 无可用身份"
    )))
}

fn rsa_hash_for_key(key: &keys::PublicKey, rsa_hash: Option<HashAlg>) -> Option<HashAlg> {
    match key.algorithm() {
        keys::Algorithm::Rsa { .. } => rsa_hash,
        _ => None,
    }
}

impl Channel for SshChannel {
    fn exec(&self, command: &str, timeout_secs: Option<u64>) -> ExecResult {
        trace_remote("exec", command);
        let handle = Arc::clone(&self.handle);
        // 出错/超时时要把命令回显到 stderr，故留一份脱敏前的原文
        let cmd_for_error = command.to_string();
        let command = command.to_string();

        let fut = async move {
            let handle = handle.lock().await;
            let mut channel = handle
                .channel_open_session()
                .await
                .map_err(|e| ChannelError::Protocol(format!("exec 打开通道失败: {e}")))?;
            channel
                .exec(true, command.as_str())
                .await
                .map_err(|e| ChannelError::Protocol(format!("exec 失败: {e}")))?;

            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            let mut exit_code = -1i32;
            loop {
                match channel.wait().await {
                    Some(ChannelMsg::Data { ref data }) => stdout.extend_from_slice(data),
                    Some(ChannelMsg::ExtendedData { ref data, ext: 1 }) => {
                        stderr.extend_from_slice(data);
                    }
                    Some(ChannelMsg::ExitStatus { exit_status }) => {
                        exit_code = exit_status as i32;
                    }
                    Some(_) => {}
                    None => break,
                }
            }
            Ok::<ExecResult, ChannelError>(ExecResult {
                stdout: decode_output(&stdout),
                stderr: decode_output(&stderr),
                exit_code,
            })
        };

        let result = match timeout_secs {
            Some(secs) if secs > 0 => self
                .runtime
                .block_on(async { tokio::time::timeout(Duration::from_secs(secs), fut).await }),
            _ => Ok(self.runtime.block_on(fut)),
        };

        match result {
            Ok(Ok(r)) => r,
            // 通道/协议失败与超时不再吞成空输出：把原因写进 stderr，
            // 否则调用方与 agent 只能看到 exit_code=-1 + 空输出，无从排查。
            Ok(Err(e)) => ExecResult {
                stdout: String::new(),
                stderr: format!("远端命令执行失败: {e}"),
                exit_code: -1,
            },
            Err(_) => ExecResult {
                stdout: String::new(),
                stderr: format!(
                    "远端命令执行超时（{}s）: {}",
                    timeout_secs.unwrap_or(0),
                    redact_remote_command(&cmd_for_error)
                ),
                exit_code: -1,
            },
        }
    }

    fn upload(&self, local_path: &str, remote_path: &str) -> Result<(), ChannelError> {
        trace_remote("upload", &format!("{local_path} -> {remote_path}"));
        let input = std::fs::File::open(local_path)
            .map_err(|e| ChannelError::Io(format!("打开本地文件失败 {local_path}: {e}")))?;
        let handle = Arc::clone(&self.handle);
        let remote_path = remote_path.to_string();
        self.runtime.block_on(async move {
            let handle = handle.lock().await;
            let sftp = Self::open_sftp(&handle).await?;
            if !input
                .metadata()
                .map_err(|e| ChannelError::Io(e.to_string()))?
                .is_file()
            {
                return Err(ChannelError::Io(format!(
                    "上传源不是普通文件: {local_path}"
                )));
            }
            let mut input = tokio::fs::File::from_std(input);
            let mut file = sftp
                .create(remote_path.clone())
                .await
                .map_err(|e| sftp_error(&remote_path, e))?;
            tokio::io::copy(&mut input, &mut file)
                .await
                .map_err(|e| ChannelError::Io(format!("SFTP 上传失败 {remote_path}: {e}")))?;
            file.shutdown()
                .await
                .map_err(|e| ChannelError::Io(format!("SFTP 关闭失败 {remote_path}: {e}")))?;
            Ok(())
        })
    }

    fn download(&self, remote_path: &str, local_path: &str) -> Result<(), ChannelError> {
        trace_remote("download", &format!("{remote_path} -> {local_path}"));
        let handle = Arc::clone(&self.handle);
        let remote_path = remote_path.to_string();
        let (temp, target) = crate::local_file::stage(std::path::Path::new(local_path))
            .map_err(|e| ChannelError::Io(format!("创建下载临时文件失败 {local_path}: {e}")))?;
        let (output, pending) = temp.into_parts();
        self.runtime.block_on(async move {
            let handle = handle.lock().await;
            let sftp = Self::open_sftp(&handle).await?;
            let mut input = sftp
                .open(&remote_path)
                .await
                .map_err(|e| sftp_error(&remote_path, e))?;
            let mut output = tokio::fs::File::from_std(output);
            tokio::io::copy(&mut input, &mut output)
                .await
                .map_err(|e| ChannelError::Io(format!("SFTP 下载失败 {remote_path}: {e}")))?;
            output
                .flush()
                .await
                .map_err(|e| ChannelError::Io(format!("写本地文件失败 {local_path}: {e}")))
        })?;
        pending
            .persist(target)
            .map_err(|e| ChannelError::Io(format!("写本地文件失败 {local_path}: {e}")))?;
        Ok(())
    }

    fn listdir_attr(&self, remote_path: &str) -> Result<Vec<RemoteAttr>, ChannelError> {
        trace_remote("listdir", remote_path);
        let handle = Arc::clone(&self.handle);
        let remote_path = remote_path.to_string();
        self.runtime.block_on(async move {
            let handle = handle.lock().await;
            let sftp = Self::open_sftp(&handle).await?;
            let entries = sftp
                .read_dir(&remote_path)
                .await
                .map_err(|e| sftp_error(&remote_path, e))?;
            let mut out = Vec::new();
            for entry in entries {
                let name = entry.file_name();
                if name.is_empty() || name == "." || name == ".." {
                    continue;
                }
                let meta = entry.metadata();
                out.push(RemoteAttr {
                    name,
                    kind: AttrKind::from_sftp(&meta),
                    size: meta.size,
                    mtime: meta.mtime.map(|v| v as f64),
                });
            }
            Ok(out)
        })
    }

    fn stat(&self, remote_path: &str) -> Result<RemoteAttr, ChannelError> {
        trace_remote("stat", remote_path);
        let handle = Arc::clone(&self.handle);
        let remote_path = remote_path.to_string();
        let name = remote_basename(&remote_path);
        self.runtime.block_on(async move {
            let handle = handle.lock().await;
            let sftp = Self::open_sftp(&handle).await?;
            let meta = sftp
                .metadata(&remote_path)
                .await
                .map_err(|e| sftp_error(&remote_path, e))?;
            Ok(RemoteAttr {
                name,
                kind: AttrKind::from_sftp(&meta),
                size: meta.size,
                mtime: meta.mtime.map(|v| v as f64),
            })
        })
    }

    fn open_shell(&self) -> Result<Box<dyn ShellSession>, ChannelError> {
        trace_remote("shell", "channel_direct");
        let handle = Arc::clone(&self.handle);
        let channel = self.runtime.block_on(async move {
            let handle = handle.lock().await;
            let channel = handle
                .channel_open_session()
                .await
                .map_err(|e| ChannelError::Protocol(format!("打开 shell 通道失败: {e}")))?;
            channel
                .request_pty(true, "xterm", 80, 24, 0, 0, &[])
                .await
                .map_err(|e| ChannelError::Protocol(format!("请求 PTY 失败: {e}")))?;
            channel
                .request_shell(true)
                .await
                .map_err(|e| ChannelError::Protocol(format!("启动 shell 失败: {e}")))?;
            Ok::<_, ChannelError>(channel)
        })?;
        Ok(Box::new(RusshShell {
            runtime: Arc::clone(&self.runtime),
            channel: Mutex::new(channel),
            closed: false,
        }))
    }

    fn close(&self) {
        let handle = Arc::clone(&self.handle);
        let _ = self.runtime.block_on(async move {
            let handle = handle.lock().await;
            handle
                .disconnect(Disconnect::ByApplication, "bye", "")
                .await
        });
    }
}

struct RusshShell {
    closed: bool,
    runtime: Arc<Runtime>,
    channel: Mutex<russh::Channel<Msg>>,
}

impl ShellSession for RusshShell {
    fn is_closed(&self) -> bool {
        self.closed
    }
    fn read_available(&mut self) -> Vec<u8> {
        let channel = &self.channel;
        self.runtime.block_on(async {
            let mut channel = channel.lock().await;
            let mut out = Vec::new();
            // 即使远端持续输出也要定期返回，让调用方检查完成标记和超时。
            let until = tokio::time::Instant::now() + Duration::from_millis(200);
            while !self.closed && tokio::time::Instant::now() < until {
                match tokio::time::timeout(Duration::from_millis(50), channel.wait()).await {
                    Ok(Some(ChannelMsg::Data { ref data })) => out.extend_from_slice(data),
                    Ok(Some(ChannelMsg::ExtendedData { ref data, .. })) => {
                        out.extend_from_slice(data);
                    }
                    Ok(None | Some(ChannelMsg::Eof | ChannelMsg::Close)) => self.closed = true,
                    Ok(Some(_)) => {}
                    Err(_) => break,
                }
            }
            out
        })
    }

    fn write_all(&mut self, data: &[u8]) -> Result<(), ChannelError> {
        let channel = &self.channel;
        let payload = data.to_vec();
        self.runtime.block_on(async {
            let channel = channel.lock().await;
            channel
                .data_bytes(payload)
                .await
                .map_err(|e| ChannelError::Io(format!("shell 写入失败: {e}")))
        })
    }

    fn close(&mut self) {
        let channel = &self.channel;
        self.runtime.block_on(async {
            let channel = channel.lock().await;
            let _ = channel.eof().await;
            let _ = channel.close().await;
        });
    }
}

/// 把 ChannelError 转成用户可见的 WcError（统一消息格式）。
pub fn channel_error(e: ChannelError) -> WcError {
    WcError::msg(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support;

    #[test]
    fn decode_prefers_utf8() {
        assert_eq!(decode_output("hello 世界".as_bytes()), "hello 世界");
    }

    #[test]
    fn decode_falls_back_to_gbk() {
        // "日志" 的 GBK 编码字节序列不是合法 UTF-8
        let gbk_bytes = [0xC8, 0xD5, 0xD6, 0xBE];
        assert_eq!(decode_output(&gbk_bytes), "日志");
    }

    #[test]
    fn redact_passwords() {
        assert_eq!(
            redact_remote_command("schtasks /create /rp s3cret /ru admin"),
            "schtasks /create /rp *** /ru admin"
        );
        assert_eq!(
            redact_remote_command("conn --password=hunter2 x"),
            "conn --password=*** x"
        );
        assert_eq!(
            redact_remote_command(r#"WcHelper "--as" "wcadmin" "--password" "secret" "call""#),
            r#"WcHelper "--as" "wcadmin" "--password" *** "call""#
        );
        assert_eq!(
            redact_remote_command(r#"WcHelper "--credentials-b64" "dGVzdA==" "call""#),
            r#"WcHelper "--credentials-b64" *** "call""#
        );
        assert_eq!(
            redact_remote_command(
                r"WcHelper '--as' 'wcadmin' '--password' ' edge'\''secret ' 'call'"
            ),
            "WcHelper '--as' 'wcadmin' '--password' *** 'call'"
        );
    }

    #[test]
    fn trace_can_be_disabled() {
        let _g = crate::test_support::env_lock();
        test_support::set_env("WC_SSH_TRACE", "0");
        assert!(!ssh_trace_enabled());
        test_support::remove_env("WC_SSH_TRACE");
        assert!(ssh_trace_enabled());
    }

    #[test]
    fn basename_handles_both_separators() {
        assert_eq!(remote_basename("/opt/ptc/x/y.log"), "y.log");
        assert_eq!(remote_basename("D:\\ptc\\x\\y.log"), "y.log");
        assert_eq!(remote_basename("y.log"), "y.log");
        assert_eq!(remote_basename("/opt/ptc/dir/"), "dir");
    }
}
