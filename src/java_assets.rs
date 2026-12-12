//! 内置 Java 源码资产：编译期内嵌 `src/java/` 目录（helper 与 hotswap 工具）。
//!
//! 对应 Python 版的 importlib.resources + setup.py 打包钩子；单二进制直接
//! include_dir 内嵌，运行时无需外部文件。

use include_dir::{Dir, include_dir};

/// crate 内 `src/java/` 目录（helper/ + hotswap/），构建期内嵌。
pub static JAVA_DIR: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/src/java");

/// 返回 `src/java/<kind>` 下所有 .java 文件的 (文件名, 内容)，按文件名排序。
pub fn list_java_sources(kind: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let sub = JAVA_DIR
        .get_dir(kind)
        .ok_or_else(|| format!("src/java/{kind} not found (embedded assets)"))?;
    let mut files: Vec<(String, Vec<u8>)> = sub
        .files()
        .filter(|f| f.path().extension().is_some_and(|e| e == "java"))
        .map(|f| {
            (
                f.path()
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                f.contents().to_vec(),
            )
        })
        .collect();
    if files.is_empty() {
        return Err(format!("src/java/{kind} has no .java files"));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

/// 按名字读取单个 Java 源文件。
pub fn read_java_source(kind: &str, filename: &str) -> Result<Vec<u8>, String> {
    for (name, content) in list_java_sources(kind)? {
        if name == filename {
            return Ok(content);
        }
    }
    Err(format!("src/java/{kind}/{filename} not found"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_sources_present() {
        let files = list_java_sources("helper").unwrap();
        assert!(
            files.iter().any(|(n, _)| n == "WcHelper.java"),
            "helper 应包含 WcHelper.java，实际: {:?}",
            files.iter().map(|(n, _)| n).collect::<Vec<_>>()
        );
    }

    #[test]
    fn read_single_source() {
        let content = read_java_source("helper", "WcHelper.java").unwrap();
        assert!(content.len() > 100);
        assert!(read_java_source("helper", "Nope.java").is_err());
        assert!(list_java_sources("no-such-kind").is_err());
    }
}
