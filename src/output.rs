//! 统一输出约定：默认 JSON 到 stdout，错误 JSON 到 stderr + 非零退出码。
//!
//! `--pretty` 时渲染人读格式（tty 上带色彩），但 stdout 的机器可读约定不变
//! （pretty 是显式 opt-in）。错误走 `print_fail`（stderr，紧凑 JSON），
//! 由 main 统一调用后按 `WcError.code` 退出。

use serde_json::Value;

use crate::error::WcError;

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
