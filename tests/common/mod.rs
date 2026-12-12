//! CLI 层集成测试基建：假 SSH 通道 + 工厂注入 + 受控 config。
//!
//! 对应 Python 版 tests/conftest.py 的 FakeChannel/FakeFactory/cli_env。
//! WC_CONFIG 与通道工厂是进程级全局，测试串行执行（持全局锁）。

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use windchill_cli::config;
use windchill_cli::session::{self, ChannelParams};
use windchill_cli::ssh::{Channel, ChannelError, ExecResult, RemoteAttr, ShellSession};

type Handler = Box<dyn Fn(&str) -> Option<ExecResult> + Send + Sync>;
type SharedHandler = Arc<Mutex<Handler>>;

/// 假 SSH 通道：按命令串返回预置结果，记录全部命令/上传/下载。
/// handler 与工厂共享（Arc），测试在命令执行前设置/替换均可生效。
pub struct FakeChannel {
    handler: SharedHandler,
    entries: HashMap<String, Vec<RemoteAttr>>,
    stats: HashMap<String, RemoteAttr>,
    missing: HashSet<String>,
    pub commands: Mutex<Vec<String>>,
    pub uploads: Mutex<Vec<(String, String)>>,
    pub downloads: Mutex<Vec<(String, String)>>,
}

impl FakeChannel {
    fn new(
        handler: SharedHandler,
        entries: HashMap<String, Vec<RemoteAttr>>,
        stats: HashMap<String, RemoteAttr>,
        missing: HashSet<String>,
    ) -> Self {
        Self {
            handler,
            entries,
            stats,
            missing,
            commands: Mutex::new(Vec::new()),
            uploads: Mutex::new(Vec::new()),
            downloads: Mutex::new(Vec::new()),
        }
    }
}

impl Channel for FakeChannel {
    fn exec(&self, command: &str, _timeout_secs: Option<u64>) -> ExecResult {
        self.commands.lock().unwrap().push(command.to_string());
        (self.handler.lock().unwrap())(command).unwrap_or(ExecResult {
            stdout: String::new(),
            stderr: "not found".into(),
            exit_code: 1,
        })
    }
    fn upload(&self, local_path: &str, remote_path: &str) -> Result<(), ChannelError> {
        self.uploads
            .lock()
            .unwrap()
            .push((local_path.to_string(), remote_path.to_string()));
        Ok(())
    }

    fn download(&self, remote_path: &str, local_path: &str) -> Result<(), ChannelError> {
        self.downloads
            .lock()
            .unwrap()
            .push((remote_path.to_string(), local_path.to_string()));
        if let Some(parent) = std::path::Path::new(local_path).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if !std::path::Path::new(local_path).exists() {
            let _ = std::fs::write(local_path, b"PK\x03\x04fake-jar");
        }
        Ok(())
    }

    fn listdir_attr(&self, remote_path: &str) -> Result<Vec<RemoteAttr>, ChannelError> {
        if self.missing.contains(remote_path) || !self.entries.contains_key(remote_path) {
            return Err(ChannelError::NotFound(remote_path.to_string()));
        }
        Ok(self.entries.get(remote_path).expect("已判定").clone())
    }

    fn stat(&self, remote_path: &str) -> Result<RemoteAttr, ChannelError> {
        if self.missing.contains(remote_path) {
            return Err(ChannelError::NotFound(remote_path.to_string()));
        }
        if let Some(stat) = self.stats.get(remote_path) {
            return Ok(stat.clone());
        }
        if let Some(_entry) = self.entries.get(remote_path) {
            return Ok(RemoteAttr {
                name: basename_of(remote_path),
                kind: windchill_cli::ssh::AttrKind::Dir,
                size: None,
                mtime: Some(1.0),
            });
        }
        Ok(RemoteAttr {
            name: basename_of(remote_path),
            kind: windchill_cli::ssh::AttrKind::File,
            size: Some(100),
            mtime: Some(1.0),
        })
    }

    fn open_shell(&self) -> Result<Box<dyn ShellSession>, ChannelError> {
        Err(ChannelError::Protocol("fake channel 无交互 shell".into()))
    }

    fn close(&self) {}
}

fn basename_of(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

/// 记录每次创建的 FakeChannel（跨多通道聚合 commands/uploads/downloads）。
pub struct FakeFactory {
    pub channels: Mutex<Vec<Arc<FakeChannel>>>,
    direct_uploads: Mutex<Vec<(String, String)>>,
    direct_commands: Mutex<Vec<String>>,
    handler: SharedHandler,
    entries: Mutex<HashMap<String, Vec<RemoteAttr>>>,
    stats: Mutex<HashMap<String, RemoteAttr>>,
    missing: Mutex<HashSet<String>>,
}

impl Default for FakeFactory {
    fn default() -> Self {
        Self {
            channels: Mutex::new(Vec::new()),
            direct_uploads: Mutex::new(Vec::new()),
            direct_commands: Mutex::new(Vec::new()),
            handler: Arc::new(Mutex::new(Box::new(no_match) as Handler)),
            entries: Mutex::new(HashMap::new()),
            stats: Mutex::new(HashMap::new()),
            missing: Mutex::new(HashSet::new()),
        }
    }
}

/// 让共享的 FakeChannel 能作为 Box<dyn Channel> 返回（状态共享给测试断言）。
/// （Arc 不是 fundamental 类型，不能直接为外部 trait 实现，需要本地包装。）
pub struct SharedFake(pub Arc<FakeChannel>);

impl Channel for SharedFake {
    fn exec(&self, command: &str, timeout_secs: Option<u64>) -> ExecResult {
        self.0.exec(command, timeout_secs)
    }
    fn upload(&self, l: &str, r: &str) -> Result<(), ChannelError> {
        self.0.upload(l, r)
    }
    fn download(&self, r: &str, l: &str) -> Result<(), ChannelError> {
        self.0.download(r, l)
    }
    fn listdir_attr(&self, p: &str) -> Result<Vec<RemoteAttr>, ChannelError> {
        self.0.listdir_attr(p)
    }
    fn stat(&self, p: &str) -> Result<RemoteAttr, ChannelError> {
        self.0.stat(p)
    }
    fn open_shell(&self) -> Result<Box<dyn ShellSession>, ChannelError> {
        self.0.open_shell()
    }
    fn close(&self) {
        self.0.close()
    }
}

impl FakeFactory {
    pub fn set_handler(
        &self,
        handler: impl Fn(&str) -> Option<ExecResult> + Send + Sync + 'static,
    ) {
        *self.handler.lock().unwrap() = Box::new(handler);
    }

    pub fn set_entries(&self, entries: HashMap<String, Vec<RemoteAttr>>) {
        *self.entries.lock().unwrap() = entries;
    }

    pub fn set_missing(&self, missing: &[&str]) {
        *self.missing.lock().unwrap() = missing.iter().map(|s| s.to_string()).collect();
    }

    fn create(&self) -> Arc<FakeChannel> {
        let channel = Arc::new(FakeChannel::new(
            Arc::clone(&self.handler),
            self.entries.lock().unwrap().clone(),
            self.stats.lock().unwrap().clone(),
            self.missing.lock().unwrap().clone(),
        ));
        self.channels.lock().unwrap().push(channel.clone());
        channel
    }

    /// 全部通道执行过的命令（按时间顺序，含直通 DynFake 通道）。
    pub fn commands(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .channels
            .lock()
            .unwrap()
            .iter()
            .flat_map(|c| c.commands.lock().unwrap().clone())
            .collect();
        out.extend(self.direct_commands.lock().unwrap().clone());
        out
    }

    pub fn uploads(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .channels
            .lock()
            .unwrap()
            .iter()
            .flat_map(|c| c.uploads.lock().unwrap().clone())
            .collect();
        out.extend(self.direct_uploads.lock().unwrap().clone());
        out
    }

    /// 直接经由当前 handler 执行一次命令（供共享 DynFake 通道复用）。
    pub fn exec_via_handler(&self, command: &str) -> ExecResult {
        self.direct_commands
            .lock()
            .unwrap()
            .push(command.to_string());
        (self.handler.lock().unwrap())(command).unwrap_or(ExecResult {
            stdout: String::new(),
            stderr: "not found".into(),
            exit_code: 1,
        })
    }

    /// 共享通道的上传记录（不经 create() 创建的通道）。
    pub fn record_upload(&self, local: &str, remote: &str) -> Result<(), ChannelError> {
        self.direct_uploads
            .lock()
            .unwrap()
            .push((local.to_string(), remote.to_string()));
        Ok(())
    }

    pub fn downloads(&self) -> Vec<(String, String)> {
        self.channels
            .lock()
            .unwrap()
            .iter()
            .flat_map(|c| c.downloads.lock().unwrap().clone())
            .collect()
    }

    pub fn channel_count(&self) -> usize {
        self.channels.lock().unwrap().len()
    }
}

fn no_match(_cmd: &str) -> Option<ExecResult> {
    None
}

static ENV_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub fn env_lock() -> MutexGuard<'static, ()> {
    ENV_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub fn set_env(key: &str, value: &str) {
    // edition 2024 起为 unsafe；测试持全局锁串行执行
    unsafe { std::env::set_var(key, value) }
}

pub fn remove_env(key: &str) {
    unsafe { std::env::remove_var(key) }
}

pub fn ok(stdout: &str) -> ExecResult {
    ExecResult {
        stdout: stdout.into(),
        stderr: String::new(),
        exit_code: 0,
    }
}

pub fn fail(stderr: &str) -> ExecResult {
    ExecResult {
        stdout: String::new(),
        stderr: stderr.into(),
        exit_code: 1,
    }
}

/// 受控测试环境：WC_CONFIG 指向临时文件 + dev profile（linux）+ 假通道工厂。
/// Drop 时清理环境变量与工厂。
pub struct CliEnv {
    pub factory: Arc<FakeFactory>,
    pub config_path: PathBuf,
    _guard: Option<MutexGuard<'static, ()>>,
}

impl CliEnv {
    /// 设置全部通道的响应 handler。
    pub fn handler(&self, f: impl Fn(&str) -> Option<ExecResult> + Send + Sync + 'static) {
        self.factory.set_handler(f);
    }

    pub fn channel_count(&self) -> usize {
        self.factory.channel_count()
    }

    pub fn commands(&self) -> Vec<String> {
        self.factory.commands()
    }
}

impl Drop for CliEnv {
    fn drop(&mut self) {
        session::set_channel_factory(None);
        remove_env("WC_CONFIG");
        self._guard = None;
    }
}

/// 建立 CLI 测试环境（持锁直到 CliEnv 被 drop）。
pub fn cli_env() -> CliEnv {
    let guard = env_lock();
    let dir = tempfile::tempdir().expect("tempdir");
    let path: PathBuf = dir.keep().join("config.yaml");
    set_env("WC_CONFIG", &path.to_string_lossy());

    let profile = config::Profile {
        name: "dev".into(),
        host: "h".into(),
        user: "u".into(),
        os: "linux".into(),
        wt_home: "/opt/ptc/Windchill_12.0".into(),
        ..Default::default()
    };
    config::upsert_profile(&profile, true).expect("upsert profile");

    let factory = Arc::new(FakeFactory::default());
    let factory_for_hook = factory.clone();
    session::set_channel_factory(Some(Arc::new(move |_params: &ChannelParams<'_>| {
        Ok(Box::new(SharedFake(factory_for_hook.create())) as Box<dyn Channel>)
    })));

    CliEnv {
        factory,
        config_path: path,
        _guard: Some(guard),
    }
}
