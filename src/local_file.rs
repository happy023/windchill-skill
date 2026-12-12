//! 同目录写完再替换，避免写入失败时截断旧配置或响应文件。
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub(crate) fn stage(path: &Path) -> io::Result<(tempfile::NamedTempFile, PathBuf)> {
    // 保留指向已有文件的符号链接。悬空链接返回错误，避免覆盖链接本身。
    let target = match fs::symlink_metadata(path) {
        Ok(m) if m.is_symlink() => path.canonicalize()?,
        Ok(_) => path.to_owned(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => path.to_owned(),
        Err(e) => return Err(e),
    };
    let dir = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let file = tempfile::NamedTempFile::new_in(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok((file, target))
}

pub(crate) fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (mut file, target) = stage(path)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(target).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_existing_and_clean_up_failed_persist() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sub/config.yaml");
        replace(&file, b"original").unwrap();
        replace(&file, b"new").unwrap();
        assert!(replace(file.parent().unwrap(), b"invalid").is_err());
        assert_eq!(fs::read(file).unwrap(), b"new");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
