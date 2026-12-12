//! 凭据约定：CLI **不**管理、**不**落盘账号密码（无 keyring、无环境变量、不写 config.yaml）。
//!
//! 需要时由 agent 从项目 AGENTS.md / 向用户索要后，用命令行当次传入：
//! - SSH：`wc --ssh-password <明文> ...`
//! - API `--as`：`--password <明文>`

use crate::error::{WcError, WcResult};

/// 命令行显式传入的密码；空串视为未提供。
pub fn require_password(password: Option<&str>, what: &str) -> WcResult<String> {
    password
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            WcError::msg(format!(
                "缺少{what}密码：请向用户索要后，用 --password <明文> 传入（本工具不保存、不读环境变量）"
            ))
            .with_code(2)
        })
}

/// `--as` 场景：用户名已有，密码必须由调用方显式提供。
pub fn require_as_password(as_user: &str, password: Option<&str>) -> WcResult<String> {
    password
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            WcError::msg(format!(
                "--as {as_user} 需要密码：请向用户索要 [{as_user}] 的密码后，追加 --password <明文>"
            ))
            .with_code(2)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_password_rejects_empty() {
        assert!(require_password(None, "SSH").is_err());
        assert!(require_password(Some(""), "SSH").is_err());
        assert_eq!(require_password(Some("  "), "SSH").unwrap(), "  ");
    }

    #[test]
    fn require_as_password_ok() {
        assert_eq!(
            require_as_password("wcadmin", Some(" pw ")).unwrap(),
            " pw "
        );
        assert!(require_as_password("wcadmin", None).is_err());
    }
}
