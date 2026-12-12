//! 统一错误：错误 JSON 负载 + 退出码。
//!
//! 对应 Python 版 `output.fail(message, code, **extra)`：错误以
//! `{"error": message, ...extra}` 输出到 stderr 并以 `code` 退出。
//! 命令层不直接退出进程，而是返回 `WcError`，由 `main` 统一渲染。

use serde_json::{Map, Value};

#[derive(Debug, Clone)]
pub struct WcError {
    pub message: String,
    pub code: i32,
    pub extra: Map<String, Value>,
    /// true 时 main 只按 code 退出，不打印错误 JSON（如远端退出码透传）。
    pub silent: bool,
}

impl WcError {
    /// 普通失败（退出码 1）。
    pub fn msg(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: 1,
            extra: Map::new(),
            silent: false,
        }
    }

    /// 静默退出：不打印错误负载，仅以指定码结束（对应 Python 的 typer.Exit）。
    pub fn exit(code: i32) -> Self {
        Self {
            message: String::new(),
            code,
            extra: Map::new(),
            silent: true,
        }
    }

    /// 护栏类失败（退出码 2）等。
    pub fn with_code(mut self, code: i32) -> Self {
        self.code = code;
        self
    }

    /// 附加诊断字段（任意可序列化值）。
    pub fn with_extra(mut self, key: &str, value: impl serde::Serialize) -> Self {
        self.extra.insert(
            key.to_string(),
            serde_json::to_value(value).unwrap_or(Value::Null),
        );
        self
    }

    /// 合并一批附加字段（同名覆盖）。
    pub fn with_extra_map(mut self, map: Map<String, Value>) -> Self {
        self.extra.extend(map);
        self
    }

    /// 错误 JSON 负载：{"error": message, ...extra}。
    pub fn payload(&self) -> Value {
        let mut map = self.extra.clone();
        map.insert("error".into(), Value::String(self.message.clone()));
        Value::Object(map)
    }
}

impl std::fmt::Display for WcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for WcError {}

impl From<crate::api::WindchillCliError> for WcError {
    fn from(e: crate::api::WindchillCliError) -> Self {
        Self {
            message: e.message,
            code: e.code,
            extra: e.extra,
            silent: false,
        }
    }
}

pub type WcResult<T> = Result<T, WcError>;
