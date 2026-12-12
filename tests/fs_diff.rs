//! wc fs diff：本地/远端比对、模式选择、路径映射一致性（移植 test_fs_diff.py）。
//!
//! 关键不变量：diff 推出的远端路径必须和 wc deploy 实际上传的位置一致。

mod common;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use common::ok;
use windchill_cli::config::{Profile, ProjectConfig};
use windchill_cli::fs;
use windchill_cli::ssh::{AttrKind, Channel, ChannelError, ExecResult, RemoteAttr, ShellSession};

const WT: &str = "/opt/ptc/Windchill_12.0";
const DEPLOY_ROOT: &str = "/opt/ptc/Windchill_12.0/deploy";

/// exec 路由闭包类型。
type ExecHandler = Box<dyn Fn(&str) -> Option<ExecResult> + Send + Sync>;

/// 把一棵内存里的远端文件树喂给 FakeChannel。
struct RemoteTree {
    files: BTreeMap<String, (u64, f64)>, // 绝对路径 -> (size, mtime)
    dirs: HashSet<String>,
    exec_handler: Mutex<ExecHandler>,
    exec_calls: Mutex<Vec<String>>,
}

impl RemoteTree {
    fn new() -> Self {
        Self {
            files: BTreeMap::new(),
            dirs: HashSet::new(),
            exec_handler: Mutex::new(Box::new(|_| None)),
            exec_calls: Mutex::new(Vec::new()),
        }
    }

    fn add(&mut self, path: &str, size: u64) {
        self.add_mtime(path, size, 1000.0);
    }

    fn add_mtime(&mut self, path: &str, size: u64, mtime: f64) {
        self.files.insert(path.to_string(), (size, mtime));
        let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
        for i in 1..parts.len() {
            self.dirs.insert(parts[..i].join("/"));
        }
    }

    fn set_exec(&self, f: impl Fn(&str) -> Option<ExecResult> + Send + Sync + 'static) {
        *self.exec_handler.lock().unwrap() = Box::new(f);
    }

    fn channel(self: &std::sync::Arc<Self>) -> TreeChannel {
        TreeChannel(self.clone())
    }
}

struct TreeChannel(std::sync::Arc<RemoteTree>);

fn attr(path: &str, kind: AttrKind, size: Option<u64>, mtime: Option<f64>) -> RemoteAttr {
    let name = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .to_string();
    RemoteAttr {
        name,
        kind,
        size,
        mtime,
    }
}

impl Channel for TreeChannel {
    fn exec(&self, command: &str, _timeout_secs: Option<u64>) -> ExecResult {
        self.0.exec_calls.lock().unwrap().push(command.to_string());
        (self.0.exec_handler.lock().unwrap())(command).unwrap_or(ExecResult {
            stdout: String::new(),
            stderr: String::new(),
            exit_code: 0,
        })
    }

    fn upload(&self, _l: &str, _r: &str) -> Result<(), ChannelError> {
        Ok(())
    }

    fn download(&self, _r: &str, _l: &str) -> Result<(), ChannelError> {
        Ok(())
    }

    fn listdir_attr(&self, remote_path: &str) -> Result<Vec<RemoteAttr>, ChannelError> {
        let tree = &self.0;
        let prefix = format!("{}/", remote_path.trim_end_matches('/'));
        let mut out: HashMap<String, RemoteAttr> = HashMap::new();
        for p in tree.files.keys().chain(tree.dirs.iter()) {
            if !p.starts_with(&prefix) {
                continue;
            }
            let rest = &p[prefix.len()..];
            let head = rest.split('/').next().unwrap_or(rest);
            if rest.contains('/') {
                out.entry(head.to_string())
                    .or_insert_with(|| attr(head, AttrKind::Dir, None, Some(1.0)));
            } else if let Some((size, mtime)) = tree.files.get(p) {
                out.insert(
                    head.to_string(),
                    attr(head, AttrKind::File, Some(*size), Some(*mtime)),
                );
            }
        }
        if out.is_empty() {
            return Err(ChannelError::NotFound(remote_path.to_string()));
        }
        Ok(out.into_values().collect())
    }

    fn stat(&self, remote_path: &str) -> Result<RemoteAttr, ChannelError> {
        let tree = &self.0;
        if tree.dirs.contains(remote_path) {
            return Ok(attr(remote_path, AttrKind::Dir, None, Some(1.0)));
        }
        if let Some((size, mtime)) = tree.files.get(remote_path) {
            return Ok(attr(remote_path, AttrKind::File, Some(*size), Some(*mtime)));
        }
        Err(ChannelError::NotFound(remote_path.to_string()))
    }

    fn open_shell(&self) -> Result<Box<dyn ShellSession>, ChannelError> {
        Err(ChannelError::Protocol("no shell".into()))
    }

    fn close(&self) {}
}

fn profile() -> Profile {
    Profile {
        name: "dev".into(),
        host: "h".into(),
        user: "u".into(),
        os: "linux".into(),
        wt_home: WT.into(),
        ..Default::default()
    }
}

fn diff(
    tree: &std::sync::Arc<RemoteTree>,
    p: &Profile,
    local: &Path,
    mut f: impl FnMut(&mut fs_diff_args::Args),
) -> Result<serde_json::Value, windchill_cli::fs::FsError> {
    let mut args = fs_diff_args::Args::default();
    f(&mut args);
    fs::diff_local_remote(
        &tree.channel(),
        p,
        &local.to_string_lossy(),
        args.remote_path,
        args.mode,
        args.target,
        args.strip,
        args.hash_limit,
        args.include_same,
        &args.ignore,
    )
}

mod fs_diff_args {

    pub struct Args {
        pub remote_path: Option<&'static str>,
        pub mode: &'static str,
        pub target: Option<&'static str>,
        pub strip: usize,
        pub hash_limit: i64,
        pub include_same: bool,
        pub ignore: Vec<String>,
    }
    impl Default for Args {
        fn default() -> Self {
            Self {
                remote_path: None,
                mode: "size",
                target: None,
                strip: 0,
                hash_limit: 20 * 1024 * 1024,
                include_same: false,
                ignore: vec![],
            }
        }
    }
}

fn write(path: &Path, content: &[u8]) -> PathBuf {
    std::fs::write(path, content).unwrap();
    path.to_path_buf()
}

// ---------------------------------------------------------------- 路径映射

#[test]
fn plan_remote_path_matches_deploy_for_jar() {
    // 核心不变量：fs diff 与 wc deploy 算出的远端路径必须一致
    let dir = tempfile::tempdir().unwrap();
    let jar = write(&dir.path().join("custom.jar"), b"j");
    let p = profile();
    let pc = ProjectConfig(&serde_json::json!({}));

    let planned =
        windchill_cli::cli::deploy::plan_path(&p, &pc, "deploy", &jar.to_string_lossy(), None, 0)
            .unwrap();
    assert_eq!(planned.len(), 1);
    assert_eq!(
        planned[0].1,
        fs::plan_remote_path(&p, &pc, "deploy", &jar, false, &jar, None, 0)
    );
    assert_eq!(planned[0].1, format!("{DEPLOY_ROOT}/codebase/custom.jar"));
}

#[test]
fn plan_remote_path_matches_deploy_for_dir() {
    let dir = tempfile::tempdir().unwrap();
    let root = windchill_cli::fs::resolve_lexical(&dir.path().join("out"));
    std::fs::create_dir_all(root.join("codebase/ext")).unwrap();
    write(&root.join("codebase/ext/c.jar"), b"j");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    write(&root.join("sub/a.txt"), b"a");
    let p = profile();
    let pc = ProjectConfig(&serde_json::json!({}));

    let planned =
        windchill_cli::cli::deploy::plan_path(&p, &pc, "deploy", &root.to_string_lossy(), None, 0)
            .unwrap();
    for (f, expected) in &planned {
        let got = fs::plan_remote_path(&p, &pc, "deploy", &root, true, f, None, 0);
        assert_eq!(&got, expected);
    }
    assert_eq!(
        planned
            .iter()
            .find(|(f, _)| f.ends_with("codebase/ext/c.jar"))
            .unwrap()
            .1,
        format!("{DEPLOY_ROOT}/codebase/ext/c.jar")
    );
}

#[test]
fn deploy_remote_base_for_dir() {
    // 目录内容平铺进 deploy_dir，所以目录自身的远端根就是 deploy_dir
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("pkg");
    std::fs::create_dir_all(&root).unwrap();
    write(&root.join("x.txt"), b"x");
    let p = profile();
    let pc = ProjectConfig(&serde_json::json!({}));
    assert_eq!(
        fs::deploy_remote_base(&p, &pc, "deploy", &root, true, None, 0),
        DEPLOY_ROOT
    );
    assert_eq!(
        fs::plan_remote_path(&p, &pc, "deploy", &root, true, &root.join("x.txt"), None, 0),
        format!("{DEPLOY_ROOT}/x.txt")
    );
}

#[test]
fn deploy_remote_base_is_prefix_of_every_planned_file() {
    // 核心不变量：远端根必须是每个文件远端路径的前缀，否则 diff 遍历不到它们
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("pkg");
    std::fs::create_dir_all(root.join("sub/deep")).unwrap();
    let files = vec![
        write(&root.join("a.txt"), b"x"),
        write(&root.join("sub/b.jar"), b"x"),
        write(&root.join("sub/deep/c.class"), b"x"),
    ];
    let p = profile();
    let pc = ProjectConfig(&serde_json::json!({}));

    for target in [None, Some("custom/dir")] {
        let base = fs::deploy_remote_base(&p, &pc, "deploy", &root, true, target, 0);
        for f in &files {
            let rp = fs::plan_remote_path(&p, &pc, "deploy", &root, true, f, target, 0);
            assert!(
                rp.starts_with(&format!("{base}/")),
                "target={target:?} rp={rp} base={base}"
            );
        }
    }
}

#[test]
fn deploy_remote_base_for_file() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"x");
    let p = profile();
    let pc = ProjectConfig(&serde_json::json!({}));
    assert_eq!(
        fs::deploy_remote_base(&p, &pc, "deploy", &f, false, None, 0),
        format!("{DEPLOY_ROOT}/a.txt")
    );
}

// ---------------------------------------------------------------- 基础比对

#[test]
fn diff_file_missing_remote() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"hello");
    let tree = std::sync::Arc::new(RemoteTree::new());
    let out = diff(&tree, &profile(), &f, |_| {}).unwrap();
    assert_eq!(out["counts"]["only_local"], 1);
    assert_eq!(
        out["only_local"][0]["remote"],
        format!("{DEPLOY_ROOT}/a.txt")
    );
    assert_eq!(out["only_local"][0]["reason"], "远端不存在");
    assert_eq!(out["ok"], false);
    assert!(out["hint"].as_str().unwrap().contains("wc deploy"));
}

#[test]
fn diff_file_same_size_is_same() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"hello");
    let mut tree = RemoteTree::new();
    tree.add(&format!("{DEPLOY_ROOT}/a.txt"), 5);
    let tree = std::sync::Arc::new(tree);
    let out = diff(&tree, &profile(), &f, |_| {}).unwrap();
    assert_eq!(
        out["counts"],
        serde_json::json!({
            "only_local": 0, "only_remote": 0, "differ": 0, "same": 0, "unhashed": 0,
        })
    );
    assert_eq!(out["ok"], true);
}

#[test]
fn diff_file_different_size() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"hello");
    let mut tree = RemoteTree::new();
    tree.add(&format!("{DEPLOY_ROOT}/a.txt"), 99);
    let tree = std::sync::Arc::new(tree);
    let out = diff(&tree, &profile(), &f, |_| {}).unwrap();
    assert_eq!(out["counts"]["differ"], 1);
    let entry = &out["differ"][0];
    assert!(entry["reason"].as_str().unwrap().contains("size 不一致"));
    assert_eq!(entry["local_size"], 5);
    assert_eq!(entry["remote_size"], 99);
}

#[test]
fn diff_include_same() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"hello");
    let mut tree = RemoteTree::new();
    tree.add(&format!("{DEPLOY_ROOT}/a.txt"), 5);
    let tree = std::sync::Arc::new(tree);
    let out = diff(&tree, &profile(), &f, |a| a.include_same = true).unwrap();
    assert_eq!(out["counts"]["same"], 1);
    assert_eq!(out["same"][0]["remote"], format!("{DEPLOY_ROOT}/a.txt"));
}

#[test]
fn diff_dir_only_remote() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("pkg");
    std::fs::create_dir_all(&root).unwrap();
    write(&root.join("a.txt"), b"a");
    let mut tree = RemoteTree::new();
    tree.add(&format!("{DEPLOY_ROOT}/a.txt"), 1);
    tree.add(&format!("{DEPLOY_ROOT}/stale.txt"), 1);
    tree.add(&format!("{DEPLOY_ROOT}/sub/old.txt"), 1);
    let tree = std::sync::Arc::new(tree);
    let out = diff(&tree, &profile(), &root, |_| {}).unwrap();
    assert_eq!(out["counts"]["same"], 0);
    assert_eq!(out["counts"]["only_remote"], 2);
    let mut rels: Vec<String> = out["only_remote"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["relpath"].as_str().unwrap().to_string())
        .collect();
    rels.sort();
    assert_eq!(rels, ["stale.txt", "sub/old.txt"]);
}

#[test]
fn diff_dir_mixed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("pkg");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    write(&root.join("same.txt"), b"aaa");
    write(&root.join("changed.txt"), b"bb");
    write(&root.join("new.txt"), b"c");
    write(&root.join("sub/deep.txt"), b"dd");
    let mut tree = RemoteTree::new();
    tree.add(&format!("{DEPLOY_ROOT}/same.txt"), 3);
    tree.add(&format!("{DEPLOY_ROOT}/changed.txt"), 50);
    tree.add(&format!("{DEPLOY_ROOT}/sub/deep.txt"), 2);
    tree.add(&format!("{DEPLOY_ROOT}/gone.txt"), 7);
    let tree = std::sync::Arc::new(tree);

    let out = diff(&tree, &profile(), &root, |_| {}).unwrap();
    let c = &out["counts"];
    assert_eq!(c["only_local"], 1);
    assert_eq!(c["differ"], 1);
    assert_eq!(c["only_remote"], 1);
    assert!(
        out["only_local"][0]["local"]
            .as_str()
            .unwrap()
            .ends_with("new.txt")
    );
    assert!(
        out["differ"][0]["local"]
            .as_str()
            .unwrap()
            .ends_with("changed.txt")
    );
    assert_eq!(out["only_remote"][0]["relpath"], "gone.txt");
    assert!(out["hint"].as_str().unwrap().contains("wc deploy"));
}

#[test]
fn diff_explicit_remote_dir() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("pkg");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    write(&root.join("sub/a.txt"), b"a");
    let mut tree = RemoteTree::new();
    tree.add("/opt/custom/sub/a.txt", 1);
    let tree = std::sync::Arc::new(tree);
    let out = diff(&tree, &profile(), &root, |a| {
        a.remote_path = Some("/opt/custom");
    })
    .unwrap();
    assert_eq!(out["remote_source"], "explicit");
    assert_eq!(out["remote"], "/opt/custom");
    assert_eq!(out["counts"]["differ"], 0);
    assert_eq!(out["counts"]["only_local"], 0);
}

#[test]
fn diff_explicit_remote_single_file() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"abc");
    let mut tree = RemoteTree::new();
    tree.add("/opt/custom/x.txt", 3);
    let tree = std::sync::Arc::new(tree);
    let out = diff(&tree, &profile(), &f, |a| {
        a.remote_path = Some("/opt/custom/x.txt");
    })
    .unwrap();
    assert_eq!(out["counts"]["differ"], 0);
    assert_eq!(out["differ"].as_array().unwrap().len(), 0);
    assert_eq!(out["only_local"].as_array().unwrap().len(), 0);
}

// ---------------------------------------------------------------- mtime / hash

#[test]
fn diff_mtime_mode() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"hello");
    let mut tree = RemoteTree::new();
    tree.add_mtime(&format!("{DEPLOY_ROOT}/a.txt"), 5, 1.0); // 远端极旧
    let tree = std::sync::Arc::new(tree);
    let out = diff(&tree, &profile(), &f, |a| a.mode = "mtime").unwrap();
    assert_eq!(out["counts"]["differ"], 1);
    assert!(
        out["differ"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("mtime 不一致")
    );
}

#[test]
fn diff_mtime_within_tolerance() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"hello");
    let local_mtime = std::fs::metadata(&f)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    let mut tree = RemoteTree::new();
    tree.add_mtime(&format!("{DEPLOY_ROOT}/a.txt"), 5, local_mtime + 1.0);
    let tree = std::sync::Arc::new(tree);
    let out = diff(&tree, &profile(), &f, |a| a.mode = "mtime").unwrap();
    assert_eq!(out["counts"]["differ"], 0);
}

#[test]
fn diff_hash_mode_detects_same_size_difference() {
    // 大小相同但内容不同——只有 hash 模式能发现
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"aaaaa");
    let digest = hex::encode(Sha256::digest(b"bbbbb"));
    let mut tree = RemoteTree::new();
    tree.add(&format!("{DEPLOY_ROOT}/a.txt"), 5);
    let tree = std::sync::Arc::new(tree);
    tree.set_exec(move |_| Some(ok(&format!("{digest}  x\n"))));
    let out = diff(&tree, &profile(), &f, |a| a.mode = "hash").unwrap();
    assert_eq!(out["counts"]["differ"], 1);
    assert!(
        out["differ"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("sha256 不一致")
    );
    let local_hex = hex::encode(Sha256::digest(b"aaaaa"));
    assert_eq!(out["differ"][0]["local_sha256"], local_hex);
}

#[test]
fn diff_hash_mode_same_content() {
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"hello");
    let digest = hex::encode(Sha256::digest(b"hello"));
    let mut tree = RemoteTree::new();
    tree.add(&format!("{DEPLOY_ROOT}/a.txt"), 5);
    let tree = std::sync::Arc::new(tree);
    tree.set_exec(move |_| Some(ok(&format!("{digest}  x\n"))));
    let out = diff(&tree, &profile(), &f, |a| {
        a.mode = "hash";
        a.include_same = true;
    })
    .unwrap();
    assert_eq!(out["counts"]["differ"], 0);
    assert_eq!(out["counts"]["same"], 1);
    assert_eq!(out["counts"]["unhashed"], 0);
}

#[test]
fn diff_hash_mode_skips_large_files() {
    // 超过 hash_limit 时不发起 hash 命令，按 size 认为一致并标注跳过
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("big.bin"), &[b'x'; 100]);
    let mut tree = RemoteTree::new();
    tree.add(&format!("{DEPLOY_ROOT}/big.bin"), 100);
    let tree = std::sync::Arc::new(tree);
    tree.set_exec(|_| Some(ok("")));
    let out = diff(&tree, &profile(), &f, |a| {
        a.mode = "hash";
        a.hash_limit = 10;
        a.include_same = true;
    })
    .unwrap();
    assert_eq!(out["counts"]["unhashed"], 1);
    assert_eq!(tree.exec_calls.lock().unwrap().len(), 0);
    assert_eq!(out["same"][0]["hash_skipped"], true);
    assert!(
        out["same"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("跳过 hash")
    );
}

#[test]
fn diff_hash_mode_remote_hash_failure_degrades() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"hello");
    let mut tree = RemoteTree::new();
    tree.add(&format!("{DEPLOY_ROOT}/a.txt"), 5);
    let tree = std::sync::Arc::new(tree);
    tree.set_exec(|_| Some(common::fail("no sha256sum")));
    let out = diff(&tree, &profile(), &f, |a| {
        a.mode = "hash";
        a.include_same = true;
    })
    .unwrap();
    assert_eq!(out["counts"]["differ"], 0);
    assert_eq!(out["counts"]["unhashed"], 1);
    assert_eq!(out["same"][0]["hash_skipped"], true);
}

#[test]
fn diff_size_mode_does_not_hash() {
    // size 模式绝不该发起 hash 命令（那是远端最贵的一步）
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"hello");
    let mut tree = RemoteTree::new();
    tree.add(&format!("{DEPLOY_ROOT}/a.txt"), 5);
    let tree = std::sync::Arc::new(tree);
    tree.set_exec(|_| Some(ok("")));
    diff(&tree, &profile(), &f, |_| {}).unwrap();
    assert_eq!(tree.exec_calls.lock().unwrap().len(), 0);
}

// ---------------------------------------------------------------- 校验

#[test]
fn diff_rejects_bad_mode() {
    let dir = tempfile::tempdir().unwrap();
    let f = write(&dir.path().join("a.txt"), b"x");
    let tree = std::sync::Arc::new(RemoteTree::new());
    let err = diff(&tree, &profile(), &f, |a| a.mode = "diff3").unwrap_err();
    assert!(err.message.contains("mode"));
}

#[test]
fn diff_missing_local() {
    let dir = tempfile::tempdir().unwrap();
    let tree = std::sync::Arc::new(RemoteTree::new());
    let err = diff(&tree, &profile(), &dir.path().join("nope"), |_| {}).unwrap_err();
    assert!(err.message.contains("本地路径不存在"));
}

#[test]
fn diff_empty_dir() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("empty");
    std::fs::create_dir_all(&root).unwrap();
    let tree = std::sync::Arc::new(RemoteTree::new());
    let err = diff(&tree, &profile(), &root, |_| {}).unwrap_err();
    assert!(err.message.contains("本地目录为空"));
}

#[test]
fn diff_ignore_pattern() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("pkg");
    std::fs::create_dir_all(&root).unwrap();
    write(&root.join("keep.txt"), b"k");
    write(&root.join("skip.map"), b"s");
    let mut tree = RemoteTree::new();
    tree.add(&format!("{DEPLOY_ROOT}/keep.txt"), 1);
    let tree = std::sync::Arc::new(tree);
    let out = diff(&tree, &profile(), &root, |a| {
        a.ignore = vec![".map".to_string()];
    })
    .unwrap();
    assert_eq!(out["counts"]["only_local"], 0);
}

#[test]
fn diff_project_root_relative() {
    // 配置了 project.root 时按 root 起算相对路径
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("proj");
    std::fs::create_dir_all(root.join("ext/foo")).unwrap();
    write(&root.join("ext/foo/Bar.class"), b"bc");

    let _env = common::cli_env();
    let mut p = windchill_cli::config::get_profile(Some("dev")).unwrap();
    p.project = serde_json::json!({"root": root.to_string_lossy()});
    windchill_cli::config::upsert_profile(&p, true).unwrap();

    let mut tree = RemoteTree::new();
    tree.add(&format!("{DEPLOY_ROOT}/codebase/ext/foo/Bar.class"), 2);
    let tree = std::sync::Arc::new(tree);
    let p2 = windchill_cli::config::get_profile(Some("dev")).unwrap();
    let out = diff(&tree, &p2, &root, |_| {}).unwrap();
    assert_eq!(out["counts"]["differ"], 0);
    assert_eq!(out["differ"].as_array().unwrap().len(), 0);
}
