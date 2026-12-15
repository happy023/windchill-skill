//! 统一输出约定：默认 JSON 到 stdout，错误 JSON 到 stderr + 非零退出码。
//!
//! `--pretty` 时渲染人读格式（tty 上带色彩），但 stdout 的机器可读约定不变
//! （pretty 是显式 opt-in）。错误走 `print_fail`（stderr，紧凑 JSON），
//! 由 main 统一调用后按 `WcError.code` 退出。

use serde_json::Value;

use crate::error::WcError;

/// 按**字符**截取前缀（不是字节），避免多字节 UTF-8 在字节边界上 panic。
///
/// 超过 `max_chars` 个字符时截断到该长度，否则原样返回。
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((offset, _)) => text[..offset].to_string(),
        None => text.to_string(),
    }
}

/// 成功结果输出：默认 JSON（indent=2）；pretty 时人读渲染。
pub fn emit(data: &Value, pretty: bool) {
    if pretty {
        let rendered = colored_json::to_colored_json_auto(data)
            .unwrap_or_else(|_| serde_json::to_string_pretty(data).unwrap_or_default());
        println!("{rendered}");
    } else {
        println!("{}", serde_json::to_string_pretty(data).unwrap_or_default());
    }
}

/// 错误输出：紧凑 JSON 到 stderr（随后以非零码退出，退出由 main 负责）。
/// silent 错误不打印（如远端退出码透传）。
pub fn print_fail(err: &WcError) {
    if err.silent {
        return;
    }
    use std::io::Write;
    let payload = err.payload();
    let _ = writeln!(
        std::io::stderr(),
        "{}",
        serde_json::to_string(&payload).unwrap_or_default()
    );
}

#[cfg(test)]
mod tests {
    use super::truncate_chars;

    #[test]
    fn truncate_chars_is_multibyte_safe() {
        assert_eq!(truncate_chars("abcdef", 3), "abc");
        assert_eq!(truncate_chars("abc", 3), "abc");
        assert_eq!(truncate_chars("abcdef", 0), "");
        // 每个汉字 3 字节：按字节切片在 200 处会 panic，按字符截断不会
        let zh = "错".repeat(300);
        let cut = truncate_chars(&zh, 200);
        assert_eq!(cut.chars().count(), 200);
        assert_eq!(truncate_chars("中a文", 2), "中a");
    }
}
