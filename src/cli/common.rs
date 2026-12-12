//! 命令层共享常量与辅助。

/// config read-file / info-report --read 共用的大文件读取上限（1MB）。
pub const MAX_READ_FILE_BYTES: i64 = 1024 * 1024;
