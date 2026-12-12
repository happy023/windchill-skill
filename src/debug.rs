//! JVM remote debug 连接与热部署模块。
//!
//! 提供：
//! - compile_remote: 上传源文件到远端 → 远程 javac 编译 → 下载 .class
//! - hotswap: 通过 HotSwap (JDI) 连接远程 JVM 并热替换 class
//! - hot_deploy: compile + hotswap 组合
//! - JDWP 属性解析（`wc debug probe`）：从 debug.args / param.N 取 address 端口

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use crate::config::{DebugServer, Profile};
use crate::remote;
use crate::ssh::Channel;

/// HotSwap 编译产物的缓存目录（项目根下的 .wc 目录）
const CACHE_DIR_NAME: &str = ".wc";
const HOTSWAP_CLASS_NAME: &str = "HotSwap";

fn cache_dir() -> PathBuf {
    let p = std::env::current_dir()
        .unwrap_or_default()
        .join(CACHE_DIR_NAME);
    let _ = std::fs::create_dir_all(&p);
    p
}

/// `debug.args` 值为 `{15}` 这类引用时，返回参数序号。
pub fn parse_param_ref(value: &str) -> Option<u32> {
    let t = value.trim();
    if t.starts_with('{') && t.ends_with('}') && t.len() > 2 {
        t[1..t.len() - 1].trim().parse().ok()
    } else {
        None
    }
}

/// 从 JDWP `-agentlib:jdwp=...` / `address=` 串解析监听端口。
/// 支持 `address=9000`、`address=host:9000`、`address=*:9000`。
pub fn parse_jdwp_port(agent_args: &str) -> Option<u16> {
    let lower = agent_args.to_ascii_lowercase();
    let idx = lower.find("address=")?;
    let rest = &agent_args[idx + "address=".len()..];
    let token = rest
        .split(&[',', ' ', '\t', '\r', '\n', '"'][..])
        .next()
        .unwrap_or("")
        .trim();
    if token.is_empty() {
        return None;
    }
    // host:port 或 *:port → 取最后一段；纯数字则整段即端口
    let port_str = token.rsplit(':').next().unwrap_or(token).trim();
    port_str.parse().ok().filter(|p| *p > 0)
}

fn hotswap_source_bytes() -> Vec<u8> {
    crate::java_assets::read_java_source("hotswap", "HotSwap.java")
        .expect("内置 HotSwap.java 源码缺失")
}

fn hotswap_source_hash() -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(hotswap_source_bytes()))[..16].to_string()
}

/// 从 PATH 推断 JAVA_HOME（javac 所在目录的上一级）。
fn infer_java_home() -> String {
    let which = if cfg!(windows) { "where" } else { "which" };
    let Ok(output) = Command::new(which).arg("javac").output() else {
        return String::new();
    };
    if !output.status.success() {
        return String::new();
    }
    let first = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if first.is_empty() {
        return String::new();
    }
    Path::new(&first)
        .parent()
        .and_then(Path::parent)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 确保 HotSwap.class 已编译并缓存，返回 class 文件路径。
/// 若缓存版本与源码不匹配，自动重新编译。
fn ensure_hotswap_class(java_home: Option<&str>) -> Result<PathBuf, String> {
    let java_home = java_home
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| std::env::var("JAVA_HOME").unwrap_or_default());
    let java_home = if java_home.is_empty() {
        infer_java_home()
    } else {
        java_home
    };

    let cache_dir = cache_dir();
    let version_file = cache_dir.join("hotswap_version");
    let class_file = cache_dir.join("HotSwap.class");

    let current_hash = hotswap_source_hash();
    let cached_hash = std::fs::read_to_string(&version_file)
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    if class_file.exists() && cached_hash == current_hash {
        return Ok(class_file);
    }

    // 写出源码并编译
    let src_file = cache_dir.join("HotSwap.java");
    std::fs::write(&src_file, hotswap_source_bytes())
        .map_err(|e| format!("写 HotSwap.java 失败: {e}"))?;

    let javac_name = if cfg!(windows) { "javac.exe" } else { "javac" };
    let javac = if java_home.is_empty() {
        javac_name.to_string()
    } else {
        Path::new(&java_home)
            .join("bin")
            .join(javac_name)
            .to_string_lossy()
            .into_owned()
    };

    let result = Command::new(&javac)
        .args(["-encoding", "GBK", "-d"])
        .arg(&cache_dir)
        .arg(&src_file)
        .output()
        .map_err(|e| format!("启动 javac 失败: {e}"))?;
    if !result.status.success() {
        let stderr = String::from_utf8_lossy(&result.stderr);
        let stdout_lossy = String::from_utf8_lossy(&result.stdout);
        let err = if stderr.trim().is_empty() {
            stdout_lossy
        } else {
            stderr
        };
        return Err(format!("HotSwap 本地编译失败:\n{}", err.trim()));
    }
    std::fs::write(&version_file, &current_hash)
        .map_err(|e| format!("写 hotswap_version 失败: {e}"))?;
    Ok(class_file)
}

/// 运行 HotSwap 工具连接远程 JVM 并热替换 class。
///
/// 返回 `{"ok": true, "message": "..."}` 或 `{"ok": false, "error": "..."}`。
fn run_hotswap(
    host: &str,
    port: i64,
    class_name: &str,
    class_file: &str,
    java_home: Option<&str>,
) -> Value {
    let hotswap_class_dir = match ensure_hotswap_class(java_home) {
        Ok(path) => path.parent().map(Path::to_path_buf).unwrap_or_default(),
        Err(e) => return json!({"ok": false, "error": e}),
    };

    let java_home = java_home
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| std::env::var("JAVA_HOME").unwrap_or_default());

    let tools_jar = remote::hotswap_cp_arg(Some(&java_home));
    let mut cp = hotswap_class_dir.to_string_lossy().into_owned();
    if tools_jar != "." {
        let sep = if cfg!(windows) { ";" } else { ":" };
        cp.push_str(sep);
        cp.push_str(&tools_jar);
    }

    let java_name = if cfg!(windows) { "java.exe" } else { "java" };
    let java_bin = if java_home.is_empty() {
        java_name.to_string()
    } else {
        Path::new(&java_home)
            .join("bin")
            .join(java_name)
            .to_string_lossy()
            .into_owned()
    };

    let result = Command::new(&java_bin)
        .args([
            "-cp",
            &cp,
            HOTSWAP_CLASS_NAME,
            host,
            &port.to_string(),
            class_name,
            class_file,
        ])
        .output();
    let Ok(result) = result else {
        return json!({"ok": false, "error": format!("启动 java 失败（本地 JDK）: {java_bin}")});
    };
    let stdout = String::from_utf8_lossy(&result.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&result.stderr).trim().to_string();

    if stdout.contains("HOTSWAP_OK") {
        let msg = stdout
            .split("HOTSWAP_OK")
            .nth(1)
            .unwrap_or("")
            .trim()
            .to_string();
        let message = if msg.is_empty() {
            format!("{class_name} hotswapped")
        } else {
            msg
        };
        json!({"ok": true, "message": message})
    } else {
        let mut err = if stderr.is_empty() {
            if stdout.is_empty() {
                format!("exit code {}", result.status.code().unwrap_or(-1))
            } else {
                stdout.clone()
            }
        } else {
            stderr.clone()
        };
        // 提取 HOTSWAP_ERR 后的信息
        for line in format!("{stderr}{stdout}").lines() {
            if let Some(idx) = line.find("HOTSWAP_ERR:") {
                err = line[idx + "HOTSWAP_ERR:".len()..].trim().to_string();
            }
        }
        json!({"ok": false, "error": err})
    }
}

/// 读取 Java 源文件内容，优先使用指定编码，失败时自动回退。
fn read_source_text(source_path: &str, encoding: &str) -> Option<String> {
    let raw = std::fs::read(source_path).ok()?;
    for enc in [encoding, "gbk", "gb18030", "utf-8", "gb2312"] {
        let (text, _, had_errors) = encoding_rs::Encoding::for_label(enc.as_bytes())?.decode(&raw);
        if !had_errors {
            return Some(text.into_owned());
        }
    }
    // latin-1 兜底（单字节映射永不失败）
    let (text, _, _) = encoding_rs::WINDOWS_1252.decode(&raw);
    Some(text.into_owned())
}

/// 从 Java 源文件中解析 package 声明，返回包名；无声明返回 ""。
fn parse_source_package(source_path: &str, encoding: &str) -> Option<String> {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?m)^\s*package\s+([\w.]+)\s*;").expect("package re")
    });
    let content = read_source_text(source_path, encoding)?;
    Some(
        RE.captures(&content)
            .map(|c| c[1].to_string())
            .unwrap_or_default(),
    )
}

/// 从源文件路径和 package 声明推断完全限定类名。
fn source_class_name(source_path: &str, encoding: &str) -> Option<String> {
    let pkg = parse_source_package(source_path, encoding)?;
    let stem = Path::new(source_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Some(if pkg.is_empty() {
        stem
    } else {
        format!("{pkg}.{stem}")
    })
}

/// 上传源文件到远端 → javac 编译 → 下载 .class 到本地临时文件。
///
/// 返回 `{"ok": true, "class_name", "class_file", "compile_output"}`
/// 或 `{"ok": false, "error": "..."}`。
pub fn compile_remote(
    channel: &dyn Channel,
    os_type: &str,
    wt_home: &str,
    source_path: &str,
    profile: &Profile,
    extra_classpath: Option<&str>,
) -> Value {
    let java_encoding = &profile.java_encoding;
    let local_src = Path::new(source_path);
    if !local_src.is_file() {
        return json!({"ok": false, "error": format!("源文件不存在: {source_path}")});
    }

    let Some(class_name) = source_class_name(source_path, java_encoding) else {
        return json!({
            "ok": false,
            "error": format!("无法解析 Java 源文件的 package 声明: {source_path}")
        });
    };

    let custom_compile = profile.command("debug.compile");
    if extra_classpath.is_some() && custom_compile.is_some() {
        return json!({"ok": false, "error": "--classpath 需要使用默认编译命令；当前 profile 配置了 commands.debug.compile"});
    }
    let classpath = [
        profile.debug.get("classpath").and_then(Value::as_str),
        extra_classpath,
    ]
    .into_iter()
    .flatten()
    .filter(|cp| !cp.trim().is_empty())
    .collect::<Vec<_>>()
    .join(if remote::is_windows(os_type) {
        ";"
    } else {
        ":"
    });
    if custom_compile.is_none()
        && (classpath.contains(['\r', '\n', '\0'])
            || (remote::is_windows(os_type) && classpath.contains(['"', '%', '!'])))
    {
        return json!({"ok": false, "error": "编译 classpath 包含无法安全传给远端 shell 的字符"});
    }

    // 上传到远端临时目录
    let temp_rel = format!(
        "ext/wccli/tmp/.hotswap-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let temp_dir = remote::join(os_type, &[wt_home, "codebase", &temp_rel]);
    channel.exec(&remote::mkdir_cmd(os_type, &temp_dir), None);

    let remote_src = remote::join(
        os_type,
        &[
            &temp_dir,
            &local_src
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ],
    );
    if let Err(e) = channel.upload(source_path, &remote_src) {
        return json!({"ok": false, "error": format!("上传源文件失败: {e}")});
    }

    // 远程编译
    let encoding = if java_encoding.is_empty() {
        "GBK"
    } else {
        java_encoding
    };
    let compile_cmd = custom_compile.map(str::to_string).unwrap_or_else(|| {
        let classpath = (!classpath.is_empty()).then_some(classpath.as_str());
        remote::single_file_compile_cmd(
            os_type,
            wt_home,
            &remote_src,
            &temp_dir,
            classpath,
            encoding,
        )
    });
    let compile_cmd = remote::wrap_in_wt_home(os_type, wt_home, &compile_cmd);
    let res = channel.exec(&compile_cmd, Some(120));
    if res.exit_code != 0 {
        // 清理远端临时文件
        channel.exec(&remote::delete_file_cmd(os_type, &remote_src), None);
        let err = if res.stderr.trim().is_empty() {
            res.stdout.trim()
        } else {
            res.stderr.trim()
        };
        return json!({
            "ok": false,
            "error": format!("远程编译失败（exit {}）:\n{err}", res.exit_code)
        });
    }

    // 查找编译产物（class 文件可能在 temp_dir 下有包目录结构）
    let base_name = local_src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let class_rel = format!("{}.class", class_name.replace('.', remote::sep(os_type)));
    let remote_class = remote::join(os_type, &[&temp_dir, &class_rel]);

    // 下载 .class 到本地临时目录（plain temp 路径，调用方负责清理）
    let local_class_dir =
        std::env::temp_dir().join(format!("wc-class-{}", uuid::Uuid::new_v4().simple()));
    let _ = std::fs::create_dir_all(&local_class_dir);
    let local_class = local_class_dir.join(format!("{base_name}.class"));

    // 通过 SFTP 下载；class 文件可能直接输出到 temp_dir（无包目录），回退平铺名
    let mut remote_class_final = remote_class;
    if channel
        .exec(&remote::test_file(os_type, &remote_class_final), None)
        .exit_code
        != 0
    {
        let flat_class = remote::join(os_type, &[&temp_dir, &format!("{base_name}.class")]);
        if channel
            .exec(&remote::test_file(os_type, &flat_class), None)
            .exit_code
            == 0
        {
            remote_class_final = flat_class;
        } else {
            // 列出目录帮助诊断
            let ls = channel.exec(&remote::list_dir(os_type, &temp_dir), None);
            return json!({
                "ok": false,
                "error": format!("编译产物未找到，目录内容: {}", &ls.stdout.trim().chars().take(500).collect::<String>())
            });
        }
    }

    let download = channel
        .download(&remote_class_final, &local_class.to_string_lossy())
        .map_err(|e| format!("下载编译产物失败: {e}"));

    // 清理远端临时文件
    channel.exec(&remote::delete_file_cmd(os_type, &remote_src), None);
    channel.exec(&remote::delete_dir_cmd(os_type, &temp_dir), None);

    if let Err(e) = download {
        return json!({"ok": false, "error": e});
    }

    json!({
        "ok": true,
        "class_name": class_name,
        "class_file": local_class.to_string_lossy(),
        "compile_output": res.stdout.trim().chars().take(1000).collect::<String>(),
    })
}

/// 编译源文件 → 热替换到远程 JVM。
///
/// 返回 `{"ok", "server", "host", "port", "compile", "hotswap", "class_name"}`。
#[allow(clippy::too_many_arguments)] // 参数与 Python 版一一对应
pub fn hot_deploy(
    channel: &dyn Channel,
    os_type: &str,
    wt_home: &str,
    source_path: &str,
    debug_server: &DebugServer,
    profile: &Profile,
    java_home: Option<&str>,
    extra_classpath: Option<&str>,
) -> Value {
    let mut result = json!({
        "ok": false,
        "server": debug_server.name,
        "host": debug_server.host,
        "port": debug_server.port,
    });

    // Step 1: 远程编译
    let compile_result = compile_remote(
        channel,
        os_type,
        wt_home,
        source_path,
        profile,
        extra_classpath,
    );
    result["compile"] = compile_result.clone();
    if compile_result.get("ok").and_then(Value::as_bool) != Some(true) {
        result["error"] = compile_result
            .get("error")
            .cloned()
            .unwrap_or(json!("compile failed"));
        return result;
    }

    let class_name = compile_result["class_name"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let class_file = compile_result["class_file"]
        .as_str()
        .unwrap_or("")
        .to_string();
    result["class_name"] = json!(class_name);

    // Step 2: HotSwap
    let hotswap_result = run_hotswap(
        &debug_server.host,
        debug_server.port,
        &class_name,
        &class_file,
        java_home,
    );
    result["hotswap"] = hotswap_result.clone();

    if hotswap_result.get("ok").and_then(Value::as_bool) == Some(true) {
        result["ok"] = json!(true);
    } else {
        result["error"] = hotswap_result
            .get("error")
            .cloned()
            .unwrap_or(json!("hotswap failed"));
    }

    // 清理临时 class 文件
    let _ = std::fs::remove_file(&class_file);

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_src(dir: &Path, rel: &str, content: &str) -> PathBuf {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, content).unwrap();
        p
    }

    #[test]
    fn source_class_name_with_package() {
        let dir = tempfile::tempdir().unwrap();
        let src = write_src(
            dir.path(),
            "Foo.java",
            "package com.example;\npublic class Foo {}\n",
        );
        assert_eq!(
            source_class_name(&src.to_string_lossy(), "gbk").unwrap(),
            "com.example.Foo"
        );
    }

    #[test]
    fn source_class_name_without_package() {
        let dir = tempfile::tempdir().unwrap();
        let src = write_src(dir.path(), "Bar.java", "public class Bar {}\n");
        assert_eq!(
            source_class_name(&src.to_string_lossy(), "gbk").unwrap(),
            "Bar"
        );
    }

    #[test]
    fn source_class_name_gbk_content() {
        let dir = tempfile::tempdir().unwrap();
        // GBK 编码的中文注释
        let (encoded, _, _) =
            encoding_rs::GBK.encode("package com.x; // 中文注释\npublic class Baz {}\n");
        let src = dir.path().join("Baz.java");
        std::fs::write(&src, encoded.as_ref()).unwrap();
        assert_eq!(
            source_class_name(&src.to_string_lossy(), "gbk").unwrap(),
            "com.x.Baz"
        );
    }

    #[test]
    fn source_class_name_missing_file() {
        assert_eq!(source_class_name("/no/such/File.java", "gbk"), None);
    }

    #[test]
    fn parse_param_ref_ok() {
        assert_eq!(parse_param_ref("{15}"), Some(15));
        assert_eq!(parse_param_ref("  {1}  "), Some(1));
        assert_eq!(parse_param_ref("-agentlib:jdwp=address=9000"), None);
        assert_eq!(parse_param_ref("{}"), None);
    }

    #[test]
    fn parse_jdwp_port_variants() {
        assert_eq!(
            parse_jdwp_port("-agentlib:jdwp=transport=dt_socket,address=9000,server=y,suspend=n"),
            Some(9000)
        );
        assert_eq!(
            parse_jdwp_port(
                "-agentlib:jdwp=transport=dt_socket,address=pdm.example.com:9001,server=y"
            ),
            Some(9001)
        );
        assert_eq!(parse_jdwp_port("address=*:5990"), Some(5990));
        assert_eq!(parse_jdwp_port("no address here"), None);
    }
}
