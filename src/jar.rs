//! 从远端 Windchill codebase 打包 .class 为 jar 并下载到本地。
//!
//! 流程：上传临时 ant 脚本 → windchill shell 执行 ant → SFTP 下载 → 清理远端临时文件。

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::build;
use crate::config::{self, Profile, ProjectConfig};
use crate::error::{WcError, WcResult};
use crate::remote;
use crate::session;

/// 解析本地下载路径：-o > project.codebase_jar > {project.root}/dist/codebase.jar。
pub fn resolve_local_jar_path(p: &Profile, output_path: Option<&str>) -> WcResult<PathBuf> {
    if let Some(out) = output_path.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(crate::fs::resolve_lexical(std::path::Path::new(out)));
    }
    let pc: ProjectConfig<'_> = p.project();
    let configured = pc.codebase_jar();
    if !configured.is_empty() {
        let mut path = crate::fs::resolve_lexical(std::path::Path::new(&configured));
        if !path.is_absolute() && pc.has_root() {
            path = crate::fs::resolve_lexical(&std::path::PathBuf::from(pc.root()).join(&path));
        }
        return Ok(path);
    }
    if pc.has_root() {
        return Ok(crate::fs::resolve_lexical(
            &std::path::PathBuf::from(pc.root())
                .join("dist")
                .join("codebase.jar"),
        ));
    }
    Err(WcError::msg(
        "未指定本地下载路径：请使用 -o/--output，或在 config.yaml 配置 project.codebase_jar，\
         或设置 project.root（默认下载到 {project.root}/dist/codebase.jar）",
    )
    .with_code(2))
}

/// 生成等价于 ant pack 目标的临时 build.xml（仅 **/*.class）。
pub fn build_pack_xml(wt_home: &str, dest_jar: &str) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    format!(
        "<?xml version=\"1.0\"?>\n\
         <project name=\"wc-jar\" default=\"pack\">\n\
         \x20 <property name=\"wt.home\" value=\"{}\"/>\n\
         \x20 <property name=\"dest.jar\" value=\"{}\"/>\n\
         \x20 <target name=\"pack\">\n\
         \x20   <jar destfile=\"${{dest.jar}}\" basedir=\"${{wt.home}}/codebase\" includes=\"**/*.class\"/>\n\
         \x20 </target>\n\
         </project>\n",
        esc(wt_home),
        esc(dest_jar)
    )
}

fn tail(text: &str, n: usize) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() > n {
        lines[lines.len() - n..]
            .iter()
            .map(|s| s.to_string())
            .collect()
    } else {
        lines.iter().map(|s| s.to_string()).collect()
    }
}

/// 远端 ant 打包 codebase/*.class，下载到本地，默认清理远端临时文件。
pub fn fetch_codebase_jar(
    profile_name: Option<&str>,
    output_path: Option<&str>,
    timeout: u64,
    keep_remote: bool,
    tail_lines: usize,
) -> WcResult<Value> {
    let p = config::get_profile(profile_name)?;
    let local_jar = resolve_local_jar_path(&p, output_path)?;

    let uid: String = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
    let xml_name = format!("wc-jar-{uid}.xml");
    let jar_name = format!("wc-codebase-{uid}.jar");
    let remote_temp = remote::join(&p.os, &[&p.wt_home, "temp"]);
    let remote_xml = remote::join(&p.os, &[&remote_temp, &xml_name]);
    let remote_jar = remote::join(&p.os, &[&remote_temp, &jar_name]);

    // 默认只传文件名：执行前会 cd 到 temp，避免 Windows echo 管道嵌套引号问题
    let pack_cmd = p
        .command("pack")
        .map(str::to_string)
        .unwrap_or_else(|| format!("ant -f {xml_name}"));
    let xml_content = build_pack_xml(&p.wt_home, &remote_jar);

    let channel = session::open_channel(&p)?;
    let start = std::time::Instant::now();
    let ant_result: WcResult<String> = (|| -> WcResult<String> {
        let windchill_path = remote::find_windchill_bin(channel.as_ref(), &p.os, &p.wt_home);
        let Some(windchill_path) = windchill_path else {
            return Err(
                WcError::msg(format!("WT_HOME 下未找到 windchill 命令: {}", p.wt_home))
                    .with_code(2),
            );
        };

        channel.exec(&remote::mkdir_cmd(&p.os, &remote_temp), None);

        let local_xml = tempfile::Builder::new()
            .prefix("wc-jar-")
            .suffix(".xml")
            .tempfile()
            .map_err(|e| WcError::msg(format!("创建临时文件失败: {e}")))?;
        std::fs::write(local_xml.path(), &xml_content)
            .map_err(|e| WcError::msg(format!("写临时文件失败: {e}")))?;
        let upload_result = channel.upload(&local_xml.path().to_string_lossy(), &remote_xml);
        drop(local_xml); // 删除本地临时文件（对齐 Python finally unlink）
        upload_result.map_err(|e| WcError::msg(format!("SFTP 上传失败 {remote_xml}: {e}")))?;

        if remote::is_windows(&p.os) {
            Ok(build::build_windows(
                channel.as_ref(),
                &p.wt_home,
                &remote_temp,
                &pack_cmd,
                &windchill_path,
                timeout,
            ))
        } else {
            build::build_linux(
                channel.as_ref(),
                &p.os,
                &p.wt_home,
                &remote_temp,
                &pack_cmd,
                &windchill_path,
                timeout,
            )
        }
    })();

    let ant_output = match ant_result {
        Ok(out) => {
            channel.close();
            out
        }
        Err(e) => {
            channel.close();
            return Err(e);
        }
    };

    if ant_output.contains("BUILD FAILED") {
        return Err(WcError::msg("远端 ant 打包失败")
            .with_extra("output_tail", json!(tail(&ant_output, tail_lines)))
            .with_extra("remote_xml", &remote_xml));
    }

    // 确认远端 jar 存在
    let exists = channel.exec(&remote::test_file(&p.os, &remote_jar), Some(30));
    if exists.exit_code != 0 {
        channel.close();
        return Err(WcError::msg(format!("远端未生成 jar: {remote_jar}"))
            .with_extra("output_tail", json!(tail(&ant_output, tail_lines))));
    }

    if let Some(parent) = local_jar.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    channel
        .download(&remote_jar, &local_jar.to_string_lossy())
        .map_err(|e| WcError::msg(format!("SFTP 下载失败 {remote_jar}: {e}")))?;

    if !keep_remote {
        channel.exec(&remote::delete_file_cmd(&p.os, &remote_xml), Some(30));
        channel.exec(&remote::delete_file_cmd(&p.os, &remote_jar), Some(30));
    }
    channel.close();

    let duration_ms = start.elapsed().as_millis() as u64;
    let size_bytes = if local_jar.is_file() {
        std::fs::metadata(&local_jar).map(|m| m.len()).unwrap_or(0)
    } else {
        0
    };

    Ok(json!({
        "ok": true,
        "profile": p.name,
        "host": p.host,
        "remote_jar": remote_jar,
        "remote_xml": remote_xml,
        "local_jar": local_jar.to_string_lossy(),
        "size_bytes": size_bytes,
        "duration_ms": duration_ms,
        "keep_remote": keep_remote,
        "command": pack_cmd,
        "output_tail": tail(&ant_output, tail_lines),
    }))
}
