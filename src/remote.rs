//! 远端 OS 差异抽象：路径分隔、命令存在性探测、读文件、目录通配等。
//!
//! 所有函数返回可直接交给 SSH 通道 exec 的命令字符串（无 IO）。
//! 本文件是**行为契约**：命令串与 Python 版逐字节一致（golden 测试对拍），
//! Windows CMD 的坑全部沉淀在这些模板里，勿"顺手优化"。

use crate::ssh::Channel;

pub fn is_windows(os_type: &str) -> bool {
    os_type.to_lowercase().starts_with("win")
}

pub fn sep(os_type: &str) -> &'static str {
    if is_windows(os_type) { "\\" } else { "/" }
}

/// 跨平台路径拼接：首段保留前导分隔符（根路径 / 或盘符），其余段剥离两端分隔符。
pub fn join(os_type: &str, parts: &[&str]) -> String {
    let mut cleaned: Vec<String> = Vec::new();
    for p in parts {
        if p.is_empty() {
            continue;
        }
        if cleaned.is_empty() {
            cleaned.push(p.trim_end_matches(['/', '\\']).to_string());
        } else {
            cleaned.push(p.trim_matches(['/', '\\']).to_string());
        }
    }
    cleaned.join(sep(os_type))
}

pub fn which(os_type: &str, name: &str) -> String {
    if is_windows(os_type) {
        format!("where {name}")
    } else {
        format!("which {name}")
    }
}

pub fn read_file(os_type: &str, path: &str) -> String {
    if is_windows(os_type) {
        format!("type \"{path}\"")
    } else {
        format!("cat \"{path}\"")
    }
}

pub fn printenv(os_type: &str, name: &str) -> String {
    if is_windows(os_type) {
        format!("echo %{name}%")
    } else {
        format!("printenv {name}")
    }
}

pub fn list_glob(os_type: &str, pattern: &str) -> String {
    if is_windows(os_type) {
        // cmd 的 dir 不支持多段通配，只对叶子目录名通配
        format!("dir /b /ad \"{pattern}\" 2>nul")
    } else {
        format!("ls -d {pattern} 2>/dev/null")
    }
}

pub fn test_file(os_type: &str, path: &str) -> String {
    if is_windows(os_type) {
        format!("if exist \"{path}\" (exit 0) else (exit 1)")
    } else {
        format!("test -f \"{path}\"")
    }
}

/// 在单个文件中按字面量搜索行（Windows `findstr /L`、Linux `grep -F`）。
///
/// 退出码约定（两平台一致）：0 命中 / 1 无命中 / ≥2 出错（文件不存在等），
/// 调用方应把 0 与 1 都当作"执行成功"，仅 ≥2 视为错误。
pub fn grep_file_literal_cmd(os_type: &str, path: &str, literal: &str) -> String {
    let lit = sh_quote(os_type, literal);
    let p = sh_quote(os_type, path);
    if is_windows(os_type) {
        format!("findstr /L {lit} {p}")
    } else {
        format!("grep -F -e {lit} {p}")
    }
}

/// 在目录下按字面量搜索 `*.xconf`，只列出命中的文件名
/// （Windows `findstr /M`、Linux `grep -l`）。
///
/// `recursive=true` 时递归子目录（Windows `findstr /S`、Linux `grep -r`）。
/// 目录不存在 / 无命中都会以非零退出码结束，调用方按"空结果"处理即可。
pub fn grep_xconf_names_cmd(os_type: &str, dir: &str, literal: &str, recursive: bool) -> String {
    let lit = sh_quote(os_type, literal);
    if is_windows(os_type) {
        let pattern = format!("{}\\*.xconf", dir.replace('/', "\\"));
        if recursive {
            format!("findstr /S /M /L {lit} \"{}\"", pattern)
        } else {
            format!("findstr /M /L {lit} \"{}\"", pattern)
        }
    } else {
        let inc = sh_quote(os_type, "*.xconf");
        let d = sh_quote(os_type, dir);
        if recursive {
            format!("grep -rlF --include={inc} -e {lit} {d} 2>/dev/null")
        } else {
            format!("grep -lF --include={inc} -e {lit} {d}/* 2>/dev/null")
        }
    }
}

/// 可能的 windchill 入口文件名（Windows 上 .bat/.cmd/.exe/无扩展名 都试一下）。
pub fn windchill_names(os_type: &str) -> Vec<&'static str> {
    if is_windows(os_type) {
        vec![
            "windchill.bat",
            "windchill.cmd",
            "windchill.exe",
            "windchill",
        ]
    } else {
        vec!["windchill"]
    }
}

/// 枚举 Windows 磁盘盘符（每行一个，如 C: D:）。
pub fn list_windows_drives() -> String {
    "wmic logicaldisk get name 2>nul | findstr \":\"".to_string()
}

/// 探测实际存在的 windchill 入口路径，返回完整路径或 None。
pub fn find_windchill_bin(channel: &dyn Channel, os_type: &str, wt_home: &str) -> Option<String> {
    for name in windchill_names(os_type) {
        let path = join(os_type, &[wt_home, "bin", name]);
        if channel.exec(&test_file(os_type, &path), None).exit_code == 0 {
            return Some(path);
        }
    }
    None
}

/// windchill shell 入口路径；bin_path 为探测到的真实路径时优先使用。
pub fn windchill_bin(os_type: &str, wt_home: &str, bin_path: Option<&str>) -> String {
    if let Some(p) = bin_path {
        return p.to_string();
    }
    // 不带扩展名，让 OS 自动匹配（Windows PATHEXT: .exe → .bat → .cmd）
    join(os_type, &[wt_home, "bin", "windchill"])
}

/// server status 默认命令模板（可在 profile.commands.status 覆盖）。
pub fn default_status_cmd(os_type: &str, wt_home: &str, bin_path: Option<&str>) -> String {
    format!("\"{}\" status", windchill_bin(os_type, wt_home, bin_path))
}

/// server start/stop/restart 默认命令模板（可在 profile.commands.<action> 覆盖）。
///
/// Windows 远程 SSH 直接执行 windchill start 时，子进程会挂在 SSH 会话树下，
/// 通道一关就被杀掉；改用 wmic process call create 启动一个脱离当前会话的 cmd。
/// restart 没有对应原生命令，展开为 stop && start。
pub fn default_server_cmd(
    os_type: &str,
    wt_home: &str,
    action: &str,
    bin_path: Option<&str>,
) -> String {
    if is_windows(os_type) && (action == "start" || action == "restart") {
        // wmic 的 Create 把整个命令作为一条命令行字符串接收；路径无空格时可不带引号
        let start_cmd =
            format!("wmic process call create \"cmd /c cd /d {wt_home} && bin\\windchill start\"");
        if action == "start" {
            return start_cmd;
        }
        return format!(
            "\"{}\" stop && {start_cmd}",
            windchill_bin(os_type, wt_home, bin_path)
        );
    }
    if action == "restart" {
        let wc = windchill_bin(os_type, wt_home, bin_path);
        return format!("\"{wc}\" stop && \"{wc}\" start");
    }
    format!("\"{}\" {action}", windchill_bin(os_type, wt_home, bin_path))
}

/// 交互式启动用的计划任务名（--interactive 模式）
pub const INTERACTIVE_TASK_NAME: &str = "wccli-windchill-start";

/// 注册/更新一个"用户登录时交互运行"的计划任务（schtasks /it）。
///
/// 进程落在该用户的交互会话，MethodServer 控制台窗口会显示在服务器桌面上；
/// 效果等同于在服务器本地手动执行 windchill start。
/// 密码经 SSH 加密通道传输，Windows 侧由计划任务服务加密保存。
/// interactive=false 时注册为后台任务（窗口不弹，windchill start 照常执行）；
/// 部分系统（OpenSSH 非交互会话 + 非管理员）无法为 /it 任务取得交互令牌，触发会失败，需降级。
///
/// 注意 /tr 里先 cd 到 WT_HOME：计划任务默认工作目录是 system32，
/// windchill 脚本在错误的工作目录下会静默启动失败。
/// 外层引号用 cmd 原生双引号（cmd 不认 \" 转义，会把 && 拆成两条命令）。
pub fn interactive_task_create_cmd(
    wt_home: &str,
    user: &str,
    password: &str,
    interactive: bool,
) -> String {
    let tr = format!("cmd /c cd /d {wt_home} && bin\\windchill start");
    let it = if interactive { " /it" } else { "" };
    let password = sh_quote("windows", password);
    format!(
        "schtasks /create /tn {INTERACTIVE_TASK_NAME} /tr \"{tr}\" /sc once /st 00:00 /f /ru {user} /rp {password}{it}"
    )
}

/// 删除计划任务（幂等；重建/降级前清理）。
pub fn interactive_task_delete_cmd() -> String {
    format!("schtasks /delete /tn {INTERACTIVE_TASK_NAME} /f")
}

/// 用 PowerShell ScheduledTasks 注册并触发交互式任务（LogonType=Interactive）。
///
/// Windows Server 2019 经 OpenSSH 非交互会话触发 schtasks /it 任务会报
/// 0x80070490（找不到元素）；PowerShell API 的 Interactive 登录类型可把进程
/// 启动到目标用户的交互会话（MethodServer 窗口显示在服务器桌面）。
/// Principal 无需密码：Interactive 登录类型直接复用当前交互登录用户令牌。
///
/// 注意**不注册触发器**：若带 once 触发器，会在 Start-ScheduledTask 之后
/// 自动再触发一次，造成两次 windchill start（第二个 ServerManager 端口 5002
/// 冲突 abort）。只靠 Start-ScheduledTask 手动触发一次。
pub fn interactive_task_create_ps_cmd(wt_home: &str, user: &str) -> String {
    let tr = format!("cmd /c cd /d {wt_home} && bin\\windchill start");
    format!(
        "powershell -NoProfile -Command \"\
         Unregister-ScheduledTask -TaskName '{INTERACTIVE_TASK_NAME}' -Confirm:$false -ErrorAction SilentlyContinue; \
         $a=New-ScheduledTaskAction -Execute 'cmd.exe' -Argument '{tr}'; \
         $p=New-ScheduledTaskPrincipal -UserId '{user}' -LogonType Interactive -RunLevel Limited; \
         Register-ScheduledTask -TaskName '{INTERACTIVE_TASK_NAME}' -Action $a -Principal $p -Force | Out-Null; \
         Start-ScheduledTask -TaskName '{INTERACTIVE_TASK_NAME}'; \
         Write-Output START_OK=$?\""
    )
}

/// 触发交互式计划任务（立即运行，窗口出现在当前登录会话桌面）。
pub fn interactive_task_run_cmd() -> String {
    format!("schtasks /run /tn {INTERACTIVE_TASK_NAME}")
}

/// xconfmanager 入口路径；bin_path 为探测到的真实路径时优先使用。
pub fn xconfmanager_bin(os_type: &str, wt_home: &str, bin_path: Option<&str>) -> String {
    if let Some(p) = bin_path {
        return p.to_string();
    }
    // 不带扩展名，让 OS 自动匹配（Windows PATHEXT）
    join(os_type, &[wt_home, "bin", "xconfmanager"])
}

/// 把单个参数加引号，防注入。
///
/// 注意 Windows 分支的 `""` 转义对齐的是 PowerShell / .NET argv 解析规则，
/// 而 CMD 对参数内双引号的语义不同；含双引号的参数在 CMD 下可能被拆解。
/// 本函数是行为契约（对齐 Python 版），改动前先对照 golden 测试。
pub fn sh_quote(os_type: &str, s: &str) -> String {
    if is_windows(os_type) {
        // CMD 双引号参数内用 "" 表示字面双引号；\" 不会被 CMD 识别为转义。
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// xconfmanager -p <key>（需在 WT_HOME 上下文执行）。
pub fn xconf_get_cmd(os_type: &str, wt_home: &str, key: &str, bin_path: Option<&str>) -> String {
    format!(
        "\"{}\" -p {}",
        xconfmanager_bin(os_type, wt_home, bin_path),
        sh_quote(os_type, key)
    )
}

/// xconfmanager -s <key>=<value> -p：先改 site.xconf 再传播到目标文件。
pub fn xconf_set_cmd(
    os_type: &str,
    wt_home: &str,
    key: &str,
    value: &str,
    bin_path: Option<&str>,
) -> String {
    let pair = sh_quote(os_type, &format!("{key}={value}"));
    format!(
        "\"{}\" -s {pair} -p",
        xconfmanager_bin(os_type, wt_home, bin_path)
    )
}

/// xconfmanager --add <key>=<value> -t <target> -p（多值属性追加一项）。
pub fn xconf_add_cmd(
    os_type: &str,
    wt_home: &str,
    key: &str,
    value: &str,
    target: &str,
    bin_path: Option<&str>,
) -> String {
    let pair = sh_quote(os_type, &format!("{key}={value}"));
    let t = sh_quote(os_type, target);
    format!(
        "\"{}\" --add {pair} -t {t} -p",
        xconfmanager_bin(os_type, wt_home, bin_path)
    )
}

/// xconfmanager --remove <key>=<value> -t <target> -p（多值属性删除一项）。
pub fn xconf_remove_cmd(
    os_type: &str,
    wt_home: &str,
    key: &str,
    value: &str,
    target: &str,
    bin_path: Option<&str>,
) -> String {
    let pair = sh_quote(os_type, &format!("{key}={value}"));
    let t = sh_quote(os_type, target);
    format!(
        "\"{}\" --remove {pair} -t {t} -p",
        xconfmanager_bin(os_type, wt_home, bin_path)
    )
}

/// 把类名规范成 Which 接受的相对路径（slash + .class）。
///
/// 已是 `ext/foo/Bar.class` / 含 `/` 则原样；FQCN 如 `org.apache.poi.Cell`
/// 转为 `org/apache/poi/Cell.class`。
pub fn normalize_which_resource(resource: &str) -> String {
    let r = resource.trim().replace('\\', "/");
    if r.contains('/') || r.ends_with(".class") {
        return r;
    }
    if r.contains('.') {
        return r.replace('.', "/").to_string() + ".class";
    }
    r + ".class"
}

/// windchill wt.util.jmx.Which <class相对路径>。
pub fn which_cmd(os_type: &str, wt_home: &str, resource: &str, bin_path: Option<&str>) -> String {
    let res = sh_quote(os_type, &normalize_which_resource(resource));
    format!(
        "\"{}\" wt.util.jmx.Which {res}",
        windchill_bin(os_type, wt_home, bin_path)
    )
}

/// infoReport 入口路径。
pub fn info_report_bin(os_type: &str, wt_home: &str, bin_path: Option<&str>) -> String {
    if let Some(p) = bin_path {
        return p.to_string();
    }
    join(os_type, &[wt_home, "bin", "infoReport"])
}

/// infoReport <Persistable类名>，报告写入 WT_HOME/temp。
pub fn info_report_cmd(
    os_type: &str,
    wt_home: &str,
    classname: &str,
    bin_path: Option<&str>,
) -> String {
    format!(
        "\"{}\" {}",
        info_report_bin(os_type, wt_home, bin_path),
        sh_quote(os_type, classname)
    )
}

// 日志组件映射：component -> 相对 WT_HOME 的日志文件路径。
// 可用 profile.commands["logs.<component>"] 覆盖（值同样相对 WT_HOME）。
pub fn log_templates(os_type: &str) -> &'static [(&'static str, &'static str)] {
    if is_windows(os_type) {
        &WINDOWS_LOG_TEMPLATES
    } else {
        &LINUX_LOG_TEMPLATES
    }
}

pub static LINUX_LOG_TEMPLATES: [(&str, &str); 4] = [
    ("methodserver", "logs/MethodServer.log"),
    ("background", "logs/BackgroundMethodServer.log"),
    ("servermanager", "logs/ServerManager.log"),
    ("tomcat", "Tomcat/logs/catalina.out"),
];

pub static WINDOWS_LOG_TEMPLATES: [(&str, &str); 4] = [
    ("methodserver", "logs/MethodServer.log"),
    ("background", "logs/BackgroundMethodServer.log"),
    ("servermanager", "logs/ServerManager.log"),
    ("tomcat", "Tomcat/logs/stdout.log"),
];

/// 当前 OS 下预设的日志组件名（字母序）。
pub fn log_components(os_type: &str) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = log_templates(os_type)
        .iter()
        .map(|(name, _)| *name)
        .collect();
    names.sort_unstable();
    names
}

/// 组件日志文件的绝对路径；未知组件返回 None。
pub fn log_file_path(
    os_type: &str,
    wt_home: &str,
    component: &str,
    override_path: Option<&str>,
) -> Option<String> {
    let rel = match override_path {
        Some(o) => Some(o.to_string()),
        None => log_templates(os_type)
            .iter()
            .find(|(name, _)| *name == component)
            .map(|(_, path)| path.to_string()),
    }?;
    // 模板里的分隔符按目标 OS 归一化
    let parts: Vec<&str> = rel
        .trim_matches(['/', '\\'])
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .collect();
    let mut all: Vec<&str> = vec![wt_home];
    all.extend(parts);
    Some(join(os_type, &all))
}

/// tail（可带 grep 过滤）日志文件。
pub fn log_tail_cmd(os_type: &str, path: &str, lines: i64, grep: Option<&str>) -> String {
    if is_windows(os_type) {
        let f = path.replace('\'', "''");
        // 用 FileStream.Seek 只读末尾 ~200KB，避免 Get-Content -Tail 对大文件全量读取
        // FileShare.ReadWrite 允许 MethodServer 同时写入（日志文件被占用时不报错）
        if let Some(grep) = grep {
            let pat = grep.replace('\'', "''");
            return format!(
                "powershell -NoProfile -InputFormat None -Command \"$p='{f}'; \
                 $n=[System.Environment]::NewLine; \
                 $fs=New-Object System.IO.FileStream($p,[System.IO.FileMode]::Open,\
                 [System.IO.FileAccess]::Read,[System.IO.FileShare]::ReadWrite); \
                 if($fs.Length -gt 200000){{[void]$fs.Seek(-200000,2)}}; \
                 $sr=New-Object System.IO.StreamReader($fs,[System.Text.Encoding]::Default); \
                 ($sr.ReadToEnd() -split $n) \
                 | Select-String '{pat}' | Select-Object -Last {lines} \
                 | ForEach-Object {{ $_.Line }}; $sr.Close(); $fs.Close()\""
            );
        }
        return format!(
            "powershell -NoProfile -InputFormat None -Command \"$p='{f}'; \
             $n=[System.Environment]::NewLine; \
             $fs=New-Object System.IO.FileStream($p,[System.IO.FileMode]::Open,\
             [System.IO.FileAccess]::Read,[System.IO.FileShare]::ReadWrite); \
             if($fs.Length -gt 200000){{[void]$fs.Seek(-200000,2)}}; \
             $sr=New-Object System.IO.StreamReader($fs,[System.Text.Encoding]::Default); \
             ($sr.ReadToEnd() -split $n) \
             | Select-Object -Last {lines}; $sr.Close(); $fs.Close()\""
        );
    }
    if let Some(grep) = grep {
        return format!(
            "grep -E {} \"{path}\" | tail -n {lines}",
            sh_quote(os_type, grep)
        );
    }
    format!("tail -n {lines} \"{path}\"")
}

/// 在日志文件里按正则搜索，只回传最后 ``lines`` 条命中（可选带上下文）。
///
/// 与 log_tail_cmd 同样的读法：Windows 用 FileStream 只读末尾 ``window_bytes``，
/// FileShare.ReadWrite 允许 MethodServer 边写边读；Linux 用 grep | tail。
/// ``context > 0`` 时额外带上每条命中之后的 N 行（堆栈续行没有时间戳，
/// 是排查时最该看到的内容）。
pub fn log_search_cmd(
    os_type: &str,
    path: &str,
    pattern: &str,
    lines: i64,
    window_bytes: i64,
    ignore_case: bool,
    context: i64,
) -> String {
    if is_windows(os_type) {
        let f = path.replace('\'', "''");
        let pat = pattern.replace('\'', "''");
        let cs = if ignore_case { "" } else { " -CaseSensitive" };
        // 有上下文时用 Select-String -Context，再把 Match 与 PostContext 一行行铺平
        let tail_expr = if context > 0 {
            format!(
                "| Select-String '{pat}'{cs} -Context 0,{context} \
                 | Select-Object -Last {lines} \
                 | ForEach-Object {{ $_.Line; $_.Context.PostContext }}"
            )
        } else {
            format!(
                "| Select-String '{pat}'{cs} \
                 | Select-Object -Last {lines} \
                 | ForEach-Object {{ $_.Line }}"
            )
        };
        return format!(
            "powershell -NoProfile -InputFormat None -Command \"$p='{f}'; \
             $n=[System.Environment]::NewLine; \
             $fs=New-Object System.IO.FileStream($p,[System.IO.FileMode]::Open,\
             [System.IO.FileAccess]::Read,[System.IO.FileShare]::ReadWrite); \
             if($fs.Length -gt {window_bytes}){{[void]$fs.Seek(-{window_bytes},2)}}; \
             $sr=New-Object System.IO.StreamReader($fs,[System.Text.Encoding]::Default); \
             ($sr.ReadToEnd() -split $n) {tail_expr}; \
             $sr.Close(); $fs.Close()\""
        );
    }
    let mut args = vec!["-E".to_string()];
    if ignore_case {
        args.push("-i".to_string());
    }
    if context > 0 {
        args.push("-A".to_string());
        args.push(context.to_string());
    }
    let opts = args.join(" ");
    format!(
        "grep {opts} {} \"{path}\" | tail -n {lines}",
        sh_quote(os_type, pattern)
    )
}

/// 列出目录内容（每行一个名字）。
pub fn list_dir(os_type: &str, path: &str) -> String {
    if is_windows(os_type) {
        format!("dir /b \"{path}\"")
    } else {
        format!("ls -1 \"{path}\"")
    }
}

pub fn dirname(os_type: &str, path: &str) -> String {
    let s = sep(os_type);
    match path.rsplit_once(s) {
        Some((parent, _)) => parent.to_string(),
        None => ".".to_string(),
    }
}

/// 输出文件字节数（找不到文件时非零退出）。
///
/// Windows 用 cmd 原生 for %~zI，避免 PowerShell 冷启动慢（部分服务器 >30s）。
pub fn file_size_cmd(os_type: &str, path: &str) -> String {
    if is_windows(os_type) {
        format!("for %I in (\"{path}\") do @echo %~zI")
    } else {
        format!("stat -c %s \"{path}\"")
    }
}

/// 输出文件最后修改时间（Windows 为区域格式，Linux 为完整格式）。
pub fn file_mtime_cmd(os_type: &str, path: &str) -> String {
    if is_windows(os_type) {
        format!("for %I in (\"{path}\") do @echo %~tI")
    } else {
        format!("stat -c %y \"{path}\"")
    }
}

/// 输出文件 sha256 十六进制（找不到文件时非零退出）。
///
/// Windows 用 certutil 而非 PowerShell Get-FileHash：项目里已经踩过
/// PowerShell 冷启动在部分服务器 >30s 的坑（见 file_size_cmd 的注释），
/// certutil 是 cmd 原生命令，无冷启动开销。输出里的本地化文案由调用方按
/// "64 位十六进制" 的形状过滤掉。
pub fn file_hash_cmd(os_type: &str, path: &str) -> String {
    if is_windows(os_type) {
        format!("certutil -hashfile \"{path}\" SHA256")
    } else {
        format!("sha256sum \"{path}\"")
    }
}

/// 把文件末尾 N 行写入 tmp_path（供 SFTP 下载，避免大文件全量传输）。
///
/// 与 log_tail_cmd 同思路：Windows 用 FileStream 只读末尾 ~1MB，
/// FileShare.ReadWrite 允许 MethodServer 同时写入；Linux 用 tail 重定向。
pub fn log_tail_to_file_cmd(os_type: &str, path: &str, lines: i64, tmp_path: &str) -> String {
    if is_windows(os_type) {
        let f = path.replace('\'', "''");
        let t = tmp_path.replace('\'', "''");
        return format!(
            "powershell -NoProfile -InputFormat None -Command \"$p='{f}'; \
             $t='{t}'; $n=[System.Environment]::NewLine; \
             $fs=New-Object System.IO.FileStream($p,[System.IO.FileMode]::Open,\
             [System.IO.FileAccess]::Read,[System.IO.FileShare]::ReadWrite); \
             if($fs.Length -gt 1000000){{[void]$fs.Seek(-1000000,2)}}; \
             $sr=New-Object System.IO.StreamReader($fs,[System.Text.Encoding]::Default); \
             $lines=$sr.ReadToEnd() -split $n; $sr.Close(); $fs.Close(); \
             [System.IO.File]::WriteAllLines($t, ($lines | Select-Object -Last {lines}), \
             [System.Text.Encoding]::Default)\""
        );
    }
    format!("tail -n {lines} \"{path}\" > \"{tmp_path}\"")
}

/// 绝对路径原样返回；相对路径按 WT_HOME 解析。
pub fn resolve_path(os_type: &str, wt_home: &str, path: &str) -> String {
    if is_windows(os_type) {
        // [A-Za-z]:[\\/] 或 UNC \\\\
        let bytes: Vec<char> = path.chars().collect();
        let drive_absolute = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == ':'
            && (bytes[2] == '\\' || bytes[2] == '/');
        if drive_absolute || path.starts_with("\\\\") {
            return path.to_string();
        }
    } else if path.starts_with('/') {
        return path.to_string();
    }
    join(os_type, &[wt_home, path])
}

/// Windchill 自带 JDK 根目录：``<WT_HOME>/../Java``。
pub fn java_home(os_type: &str, wt_home: &str) -> String {
    join(os_type, &[&dirname(os_type, wt_home), "Java"])
}

/// 把任意命令包进 WT_HOME 上下文。
///
/// 设置 WT_HOME；若自带 JDK（<WT_HOME>/../Java）真实存在则把 JAVA_HOME 指向它并加入
/// PATH 前缀，否则保留系统 JAVA_HOME（SSH 非登录 shell 通常没有系统 java，Windchill
/// 脚本依赖自带 JDK；JDK 装在非标准位置时不能覆盖系统 JAVA_HOME）。
pub fn wrap_in_wt_home(os_type: &str, wt_home: &str, cmd: &str) -> String {
    let jhome = java_home(os_type, wt_home);
    if is_windows(os_type) {
        // 注意：cmd 中 `if cond cmd && next` 会把整条 && 链吞进 if 语句体（条件假时全部跳过），
        // 因此条件设置 JAVA_HOME 必须用括号包成独立语句 `(if ... )`，后续 && 链才总会执行。
        return format!(
            "set \"WT_HOME={wt_home}\" && \
             (if exist \"{jhome}\\bin\\java.exe\" set \"JAVA_HOME={jhome}\") && \
             set \"PATH={jhome}\\bin;{wt_home}\\bin;%PATH%\" && \
             cd /d \"{wt_home}\" && {cmd}"
        );
    }
    format!(
        "export WT_HOME=\"{wt_home}\"; \
         if [ -d \"{jhome}\" ]; then export JAVA_HOME=\"{jhome}\"; fi; \
         export PATH=\"{jhome}/bin:{wt_home}/bin:$PATH\"; \
         cd \"{wt_home}\" && {cmd}"
    )
}

/// 幂等创建目录（含父目录）。
pub fn mkdir_cmd(os_type: &str, path: &str) -> String {
    if is_windows(os_type) {
        format!("if not exist \"{path}\" mkdir \"{path}\"")
    } else {
        format!("mkdir -p \"{path}\"")
    }
}

/// 写入一个小文本文件（覆盖）。content 只能是简单内容（如 hash），不做复杂转义。
///
/// Windows 分支直接拼 `echo {content}>"{path}"`：调用方不得传入含 `&` `|` `>` `<` 等
/// CMD 元字符的内容（当前唯一调用场景是 64 位十六进制 hash）。
pub fn write_file_cmd(os_type: &str, path: &str, content: &str) -> String {
    if is_windows(os_type) {
        format!("echo {content}>\"{path}\"")
    } else {
        format!("printf '%s' {} > \"{path}\"", sh_quote(os_type, content))
    }
}

/// 删除文件（不存在也视为成功）。
pub fn delete_file_cmd(os_type: &str, path: &str) -> String {
    if is_windows(os_type) {
        format!("if exist \"{path}\" del /f /q \"{path}\"")
    } else {
        format!("rm -f \"{path}\"")
    }
}

/// 递归删除目录（不存在也视为成功）。
pub fn delete_dir_cmd(os_type: &str, path: &str) -> String {
    if is_windows(os_type) {
        format!("if exist \"{path}\" rmdir /s /q \"{path}\"")
    } else {
        format!("rm -rf \"{path}\"")
    }
}

// ---- 服务端 helper（wc-helper）的命令模板 ----
// 远端布局遵循 Windchill 标准扩展目录：
//   源码/VERSION: <WT_HOME>/src/ext/wccli
//   class:        <WT_HOME>/codebase/ext/wccli
// 各 Windchill 版本的启动方式有差异，以下两条均可用 profile.commands 覆盖：
//   commands["helper.compile"]：整条编译命令
//   commands["helper.launch"] ：整条启动命令，可含 {args} 占位符（缺省追加到末尾）

pub fn helper_dir(os_type: &str, wt_home: &str) -> String {
    join(os_type, &[wt_home, "src", "ext", "wccli"])
}

pub fn helper_src_path(os_type: &str, wt_home: &str) -> String {
    join(os_type, &[&helper_dir(os_type, wt_home), "WcHelper.java"])
}

/// helper 字节码输出根目录；放入 codebase 供 MethodServer 加载。
pub fn helper_class_output_dir(os_type: &str, wt_home: &str) -> String {
    join(os_type, &[wt_home, "codebase"])
}

/// helper 主 class 的标准包路径。
pub fn helper_class_path(os_type: &str, wt_home: &str) -> String {
    join(
        os_type,
        &[wt_home, "codebase", "ext", "wccli", "WcHelper.class"],
    )
}

pub fn helper_version_file(os_type: &str, wt_home: &str) -> String {
    join(os_type, &[&helper_dir(os_type, wt_home), "VERSION"])
}

/// 远端 shell 动态选择 javac 并执行 args 的命令串。
///
/// 候选顺序：Windchill 自带 JDK（<WT_HOME>/../Java）→ 系统 JAVA_HOME → PATH 里的 javac。
/// 适配 JDK 装在非标准位置的版本（如 Windows 上 JAVA_HOME 指向 Program Files 下的 Java 目录）。
/// Windows 用 if exist 分支（cmd 无延迟变量展开），Linux 用 [ -x ] 变量链。
fn javac_select_template(os_type: &str, wt_home: &str, args: &str) -> String {
    let javac_name = if is_windows(os_type) {
        "javac.exe"
    } else {
        "javac"
    };
    let primary = javac_bin(os_type, wt_home);
    if is_windows(os_type) {
        // 注：cmd 括号块对含 ')' 的 %JAVA_HOME% 路径（如 Program Files (x86)）脆弱；
        // 已知环境未受影响，特殊环境可用 profile.commands['helper.compile'] 覆盖。
        return format!(
            "if exist \"{primary}\" (\"{primary}\" {args}) else \
             if exist \"%JAVA_HOME%\\bin\\{javac_name}\" \
             (\"%JAVA_HOME%\\bin\\{javac_name}\" {args}) else \
             (javac {args})"
        );
    }
    format!(
        "{{ JAVAC=\"{primary}\"; [ -x \"$JAVAC\" ] || JAVAC=\"${{JAVA_HOME:+$JAVA_HOME/bin/}}{javac_name}\"; \
          [ -x \"$JAVAC\" ] || JAVAC=\"$(command -v {javac_name} 2>/dev/null)\"; \
          [ -x \"$JAVAC\" ] || JAVAC=\"{javac_name}\"; \"$JAVAC\" {args}; }}"
    )
}

/// 编译 helper 源码。
///
/// 远端动态选择 javac：优先 Windchill 自带 JDK（<WT_HOME>/../Java），
/// 回退系统 JAVA_HOME，再回退 PATH 里的 javac。
/// 编译 src/ext/wccli/ 下所有 .java 文件（通配符 *.java）。
/// 可用 profile.commands["helper.compile"] 覆盖整条命令。
pub fn default_helper_compile_cmd(os_type: &str, wt_home: &str) -> String {
    let home = helper_dir(os_type, wt_home);
    let classes = helper_class_output_dir(os_type, wt_home);
    let codebase = join(os_type, &[wt_home, "codebase"]);
    let args = format!("-encoding GBK -d \"{classes}\" -cp \"{codebase}\" *.java");
    let cmd = javac_select_template(os_type, wt_home, &args);
    if is_windows(os_type) {
        format!("cd /d \"{home}\" && {cmd}")
    } else {
        format!("cd \"{home}\" && {cmd}")
    }
}

/// 用 windchill shell 启动 helper 主类（自动带完整 Windchill classpath）。
///
/// helper 编译到 codebase，windchill shell 与 MethodServer 都能加载。
/// 个别定制环境行为不同时，可用 profile.commands["helper.launch"] 覆盖整条命令。
pub fn default_helper_launch_cmd(
    os_type: &str,
    wt_home: &str,
    main_class: &str,
    args: &[&str],
    windchill_path: Option<&str>,
) -> String {
    let arg_str = args
        .iter()
        .map(|a| sh_quote(os_type, a))
        .collect::<Vec<_>>()
        .join(" ");
    let bin_path = windchill_bin(os_type, wt_home, windchill_path);
    format!("\"{bin_path}\" {main_class} {arg_str}")
}

/// Windchill 自带 JDK 的 javac 路径。
pub fn javac_bin(os_type: &str, wt_home: &str) -> String {
    let javac_name = if is_windows(os_type) {
        "javac.exe"
    } else {
        "javac"
    };
    join(os_type, &[&java_home(os_type, wt_home), "bin", javac_name])
}

/// 编译单个 Java 源文件。
///
/// source_path: 远端源文件绝对路径
/// output_dir: 远端 .class 输出目录
/// classpath: 额外 classpath（默认只用 codebase）
/// encoding: 源文件编码（项目约定默认 GBK）
pub fn single_file_compile_cmd(
    os_type: &str,
    wt_home: &str,
    source_path: &str,
    output_dir: &str,
    classpath: Option<&str>,
    encoding: &str,
) -> String {
    let mut cp_parts = vec![join(os_type, &[wt_home, "codebase"])];
    if is_windows(os_type) {
        cp_parts.extend([
            join(os_type, &[wt_home, "codebase", "lib", "*"]),
            join(os_type, &[wt_home, "codebase", "WEB-INF", "lib", "*"]),
            join(os_type, &[wt_home, "srclib", "servlet.jar"]),
            join(os_type, &[wt_home, "srclib", "tool", "Annotations.jar"]),
            join(os_type, &[wt_home, "lib", "wnc.jar"]),
        ]);
    }
    if let Some(cp) = classpath {
        cp_parts.push(cp.to_string());
    }
    let cp = cp_parts.join(if is_windows(os_type) { ";" } else { ":" });
    let cp = sh_quote(os_type, &cp);
    let args = format!("-encoding {encoding} -d \"{output_dir}\" -cp {cp} \"{source_path}\"");
    javac_select_template(os_type, wt_home, &args)
}

/// 构造 HotSwap 运行时的 classpath（需包含 tools.jar for JDK 8）。
///
/// JDK 9+ 不需要额外 classpath（jdk.jdi 在模块路径中）。
pub fn hotswap_cp_arg(java_home: Option<&str>) -> String {
    let jhome = java_home
        .map(str::to_string)
        .or_else(|| std::env::var("JAVA_HOME").ok())
        .unwrap_or_default();
    if jhome.is_empty() {
        return ".".to_string();
    }
    let tools_jar = std::path::Path::new(&jhome).join("lib").join("tools.jar");
    if tools_jar.is_file() {
        return tools_jar.to_string_lossy().into_owned();
    }
    ".".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_cross_platform() {
        assert_eq!(
            join("linux", &["/opt/ptc", "Windchill", "bin"]),
            "/opt/ptc/Windchill/bin"
        );
        assert_eq!(
            join("windows", &["D:\\ptc\\", "/Windchill/", "bin"]),
            "D:\\ptc\\Windchill\\bin"
        );
        assert_eq!(join("linux", &["", "a", "", "b"]), "a/b");
        // 首段保留根
        assert_eq!(join("linux", &["/opt", "x"]), "/opt/x");
    }

    #[test]
    fn which_and_read_file() {
        assert_eq!(which("linux", "windchill"), "which windchill");
        assert_eq!(which("windows", "windchill"), "where windchill");
        assert_eq!(read_file("linux", "/a/b"), "cat \"/a/b\"");
        assert_eq!(read_file("windows", "D:\\a\\b"), "type \"D:\\a\\b\"");
    }

    #[test]
    fn server_cmd_linux_restart_is_stop_and_start() {
        // windchill 没有原生 restart 命令，展开为 stop && start
        let cmd = default_server_cmd("linux", "/opt/ptc/Windchill_12.0", "restart", None);
        assert_eq!(
            cmd,
            "\"/opt/ptc/Windchill_12.0/bin/windchill\" stop && \
             \"/opt/ptc/Windchill_12.0/bin/windchill\" start"
        );
    }

    #[test]
    fn server_cmd_windows_stop() {
        let cmd = default_server_cmd("windows", "D:\\ptc\\Windchill", "stop", None);
        assert_eq!(cmd, "\"D:\\ptc\\Windchill\\bin\\windchill\" stop");
    }

    #[test]
    fn server_cmd_windows_start_uses_wmic() {
        // Windows 远程 start 走 wmic 脱离 SSH 会话
        let cmd = default_server_cmd("windows", "D:\\ptc\\Windchill", "start", None);
        assert_eq!(
            cmd,
            "wmic process call create \"cmd /c cd /d D:\\ptc\\Windchill && bin\\windchill start\""
        );
        // restart = stop && wmic start
        let cmd = default_server_cmd("windows", "D:\\ptc\\Windchill", "restart", None);
        assert_eq!(
            cmd,
            "\"D:\\ptc\\Windchill\\bin\\windchill\" stop && \
             wmic process call create \"cmd /c cd /d D:\\ptc\\Windchill && bin\\windchill start\""
        );
    }

    #[test]
    fn interactive_task_cmds() {
        let create =
            interactive_task_create_cmd("D:\\ptc\\Windchill", "administrator", " s3cret ", true);
        assert!(create.contains("schtasks /create"));
        assert!(create.contains(&format!("/tn {INTERACTIVE_TASK_NAME}")));
        assert!(create.contains("/tr \"cmd /c cd /d D:\\ptc\\Windchill && bin\\windchill start\""));
        assert!(create.contains("/ru administrator"));
        assert!(create.contains("/rp \" s3cret \""));
        assert!(create.contains("/it"));
        // 降级模式：不弹窗，后台运行
        let bg =
            interactive_task_create_cmd("D:\\ptc\\Windchill", "administrator", "s3cret", false);
        assert!(!bg.contains("/it"));
        assert_eq!(
            interactive_task_delete_cmd(),
            format!("schtasks /delete /tn {INTERACTIVE_TASK_NAME} /f")
        );
        assert_eq!(
            interactive_task_run_cmd(),
            format!("schtasks /run /tn {INTERACTIVE_TASK_NAME}")
        );
        // PowerShell Interactive 弹窗路径（2019/OpenSSH 下 /it 触发失败的 fallback）
        let ps = interactive_task_create_ps_cmd("D:\\ptc\\Windchill", "administrator");
        assert!(ps.starts_with("powershell -NoProfile -Command"));
        assert!(ps.contains("LogonType Interactive"));
        assert!(ps.contains("Register-ScheduledTask") && ps.contains("Start-ScheduledTask"));
        // 不得带 once 触发器：触发器会在 Start 之后自动再触发一次，造成重复启动
        assert!(!ps.contains("-Trigger"));
        assert!(!ps.contains("New-ScheduledTaskTrigger"));
        assert!(ps.contains("cmd /c cd /d D:\\ptc\\Windchill && bin\\windchill start"));
    }

    #[test]
    fn sh_quote_both_os() {
        assert_eq!(sh_quote("linux", "a'b"), "'a'\\''b'");
        assert_eq!(sh_quote("windows", "a\"b"), "\"a\"\"b\"");
    }

    #[test]
    fn xconf_cmds() {
        let get = xconf_get_cmd("linux", "/opt/ptc/Windchill_12.0", "wt.http.verbose", None);
        assert_eq!(
            get,
            "\"/opt/ptc/Windchill_12.0/bin/xconfmanager\" -p 'wt.http.verbose'"
        );
        let set = xconf_set_cmd("windows", "D:\\ptc\\Windchill", "k", "v", None);
        assert!(set.ends_with(" -s \"k=v\" -p"));
        let add = xconf_add_cmd("linux", "/w", "k", "v", "codebase/wt.properties", None);
        assert!(add.contains("--add 'k=v' -t 'codebase/wt.properties' -p"));
        let remove = xconf_remove_cmd("linux", "/w", "k", "v", "codebase/wt.properties", None);
        assert!(remove.contains("--remove 'k=v' -t 'codebase/wt.properties' -p"));
    }

    #[test]
    fn normalize_which_resource_shapes() {
        assert_eq!(
            normalize_which_resource("ext/foo/Bar.class"),
            "ext/foo/Bar.class"
        );
        assert_eq!(
            normalize_which_resource("org.apache.poi.Cell"),
            "org/apache/poi/Cell.class"
        );
        assert_eq!(
            normalize_which_resource("ext\\foo\\Bar.class"),
            "ext/foo/Bar.class"
        );
        assert_eq!(normalize_which_resource("Bare"), "Bare.class");
    }

    #[test]
    fn log_templates_by_os() {
        assert_eq!(
            log_components("linux"),
            ["background", "methodserver", "servermanager", "tomcat"]
        );
        // tomcat：linux 是 catalina.out，windows 是 stdout.log
        assert_eq!(
            log_file_path("linux", "/w", "tomcat", None).unwrap(),
            "/w/Tomcat/logs/catalina.out"
        );
        assert_eq!(
            log_file_path("windows", "D:\\w", "tomcat", None).unwrap(),
            "D:\\w\\Tomcat\\logs\\stdout.log"
        );
        // override 支持
        assert_eq!(
            log_file_path("linux", "/w", "whatever", Some("custom/app.log")).unwrap(),
            "/w/custom/app.log"
        );
        assert!(log_file_path("linux", "/w", "unknown", None).is_none());
    }

    #[test]
    fn log_tail_cmd_linux() {
        assert_eq!(
            log_tail_cmd("linux", "/w/logs/M.log", 100, None),
            "tail -n 100 \"/w/logs/M.log\""
        );
        assert_eq!(
            log_tail_cmd("linux", "/w/logs/M.log", 50, Some("ERROR|Exception")),
            "grep -E 'ERROR|Exception' \"/w/logs/M.log\" | tail -n 50"
        );
    }

    #[test]
    fn log_tail_cmd_windows_filestream() {
        let cmd = log_tail_cmd("windows", "D:\\w\\logs\\M.log", 100, None);
        assert!(cmd.starts_with("powershell -NoProfile -InputFormat None -Command"));
        assert!(cmd.contains("[System.IO.FileShare]::ReadWrite"));
        assert!(cmd.contains("Seek(-200000,2)"));
        assert!(cmd.contains("Select-Object -Last 100"));
        assert!(cmd.contains("$p='D:\\w\\logs\\M.log'"));
    }

    #[test]
    fn log_search_cmd_windows_context() {
        let cmd = log_search_cmd(
            "windows",
            "D:\\w\\M.log",
            "NullPointer",
            50,
            1_000_000,
            false,
            5,
        );
        assert!(cmd.contains("Select-String 'NullPointer' -CaseSensitive -Context 0,5"));
        assert!(cmd.contains("Select-Object -Last 50"));
        assert!(cmd.contains("$_.Line; $_.Context.PostContext"));
        assert!(cmd.contains("Seek(-1000000,2)"));
    }

    #[test]
    fn log_search_cmd_linux() {
        let cmd = log_search_cmd("linux", "/w/M.log", "Null", 30, 1_000_000, true, 3);
        assert_eq!(cmd, "grep -E -i -A 3 'Null' \"/w/M.log\" | tail -n 30");
        // ignore_case=false 时无 -i
        let cmd = log_search_cmd("linux", "/w/M.log", "Null", 30, 1_000_000, false, 0);
        assert!(cmd.starts_with("grep -E 'Null'"));
    }

    #[test]
    fn file_stat_cmds_windows_prefer_cmd_native() {
        // Windows 用 cmd 原生 for %~zI 而非 PowerShell（冷启动慢）
        assert_eq!(
            file_size_cmd("windows", "D:\\a\\b.log"),
            "for %I in (\"D:\\a\\b.log\") do @echo %~zI"
        );
        assert_eq!(
            file_size_cmd("linux", "/a/b.log"),
            "stat -c %s \"/a/b.log\""
        );
        assert_eq!(
            file_hash_cmd("windows", "D:\\a\\b"),
            "certutil -hashfile \"D:\\a\\b\" SHA256"
        );
        assert_eq!(file_hash_cmd("linux", "/a/b"), "sha256sum \"/a/b\"");
    }

    #[test]
    fn resolve_path_variants() {
        assert_eq!(resolve_path("linux", "/w", "/etc/hosts"), "/etc/hosts");
        assert_eq!(resolve_path("linux", "/w", "logs/a.log"), "/w/logs/a.log");
        assert_eq!(resolve_path("windows", "D:\\w", "D:\\abs\\f"), "D:\\abs\\f");
        assert_eq!(
            resolve_path("windows", "D:\\w", "\\\\srv\\share\\f"),
            "\\\\srv\\share\\f"
        );
        assert_eq!(
            resolve_path("windows", "D:\\w", "logs\\a.log"),
            "D:\\w\\logs\\a.log"
        );
    }

    #[test]
    fn wrap_in_wt_home_both_os() {
        let cmd = wrap_in_wt_home(
            "linux",
            "/opt/ptc/Windchill_12.0",
            "\"/opt/ptc/Windchill_12.0/bin/windchill\" status",
        );
        assert!(cmd.starts_with("export WT_HOME=\"/opt/ptc/Windchill_12.0\"; "));
        assert!(cmd.contains(
            "if [ -d \"/opt/ptc/Java\" ]; then export JAVA_HOME=\"/opt/ptc/Java\"; fi; "
        ));
        assert!(
            cmd.contains("export PATH=\"/opt/ptc/Java/bin:/opt/ptc/Windchill_12.0/bin:$PATH\"; ")
        );
        assert!(cmd.ends_with(
            "cd \"/opt/ptc/Windchill_12.0\" && \"/opt/ptc/Windchill_12.0/bin/windchill\" status"
        ));

        let cmd = wrap_in_wt_home("windows", "D:\\ptc\\Windchill", "echo hi");
        // JAVA_HOME 条件设置必须括号隔离（cmd 的 && 吞链问题）
        assert!(cmd.contains(
            "(if exist \"D:\\ptc\\Java\\bin\\java.exe\" set \"JAVA_HOME=D:\\ptc\\Java\") && "
        ));
        assert!(cmd.contains("set \"PATH=D:\\ptc\\Java\\bin;D:\\ptc\\Windchill\\bin;%PATH%\""));
        assert!(cmd.ends_with("cd /d \"D:\\ptc\\Windchill\" && echo hi"));
    }

    #[test]
    fn mkdir_and_delete_cmds() {
        assert_eq!(mkdir_cmd("linux", "/a/b"), "mkdir -p \"/a/b\"");
        assert_eq!(
            mkdir_cmd("windows", "D:\\a\\b"),
            "if not exist \"D:\\a\\b\" mkdir \"D:\\a\\b\""
        );
        assert_eq!(delete_file_cmd("linux", "/a"), "rm -f \"/a\"");
        assert_eq!(
            delete_dir_cmd("windows", "D:\\a"),
            "if exist \"D:\\a\" rmdir /s /q \"D:\\a\""
        );
    }

    #[test]
    fn helper_paths() {
        assert_eq!(helper_dir("linux", "/w"), "/w/src/ext/wccli");
        assert_eq!(
            helper_src_path("linux", "/w"),
            "/w/src/ext/wccli/WcHelper.java"
        );
        assert_eq!(
            helper_class_path("linux", "/w"),
            "/w/codebase/ext/wccli/WcHelper.class"
        );
        assert_eq!(
            helper_version_file("linux", "/w"),
            "/w/src/ext/wccli/VERSION"
        );
    }

    #[test]
    fn helper_compile_cmd_linux_javac_fallback_chain() {
        let cmd = default_helper_compile_cmd("linux", "/opt/ptc/Windchill_12.0");
        assert!(cmd.starts_with("cd \"/opt/ptc/Windchill_12.0/src/ext/wccli\" && "));
        // javac 三级回退：自带 JDK → JAVA_HOME → PATH
        assert!(cmd.contains("{ JAVAC=\"/opt/ptc/Java/bin/javac\";"));
        assert!(cmd.contains("[ -x \"$JAVAC\" ] || JAVAC=\"${JAVA_HOME:+$JAVA_HOME/bin/}javac\";"));
        assert!(cmd.contains("[ -x \"$JAVAC\" ] || JAVAC=\"$(command -v javac 2>/dev/null)\";"));
        assert!(cmd.contains("[ -x \"$JAVAC\" ] || JAVAC=\"javac\";"));
        assert!(cmd.contains(
            "-encoding GBK -d \"/opt/ptc/Windchill_12.0/codebase\" -cp \"/opt/ptc/Windchill_12.0/codebase\" *.java"
        ));
    }

    #[test]
    fn helper_compile_cmd_windows() {
        let cmd = default_helper_compile_cmd("windows", "D:\\ptc\\Windchill");
        assert!(cmd.starts_with("cd /d \"D:\\ptc\\Windchill\\src\\ext\\wccli\" && "));
        assert!(cmd.contains("if exist \"D:\\ptc\\Java\\bin\\javac.exe\""));
        assert!(cmd.contains("if exist \"%JAVA_HOME%\\bin\\javac.exe\""));
        assert!(cmd.contains("(javac -encoding GBK"));
    }

    #[test]
    fn helper_launch_cmd_quotes_args() {
        let cmd =
            default_helper_launch_cmd("linux", "/w", "ext.wccli.WcHelper", &["a b", "c"], None);
        assert_eq!(cmd, "\"/w/bin/windchill\" ext.wccli.WcHelper 'a b' 'c'");
    }

    #[test]
    fn single_file_compile_cmd_renders() {
        let cmd = single_file_compile_cmd("linux", "/w", "/tmp/x/A.java", "/w/out", None, "GBK");
        assert!(cmd.contains("-encoding GBK -d \"/w/out\" -cp '/w/codebase' \"/tmp/x/A.java\""));
        let cmd = single_file_compile_cmd(
            "windows",
            "D:\\w",
            "C:\\t\\A.java",
            "D:\\o",
            Some("D:\\lib\\x.jar"),
            "GBK",
        );
        let expected = r#"-cp "D:\w\codebase;D:\w\codebase\lib\*;D:\w\codebase\WEB-INF\lib\*;D:\w\srclib\servlet.jar;D:\w\srclib\tool\Annotations.jar;D:\w\lib\wnc.jar;D:\lib\x.jar""#;
        assert!(cmd.contains(expected));
    }

    #[test]
    fn hotswap_cp_jdk8_tools_jar() {
        assert_eq!(hotswap_cp_arg(Some("")), ".");
        assert_eq!(hotswap_cp_arg(Some("Z:\\no\\such\\jdk")), ".");
    }

    #[test]
    fn log_tail_to_file_cmd_renders() {
        let cmd = log_tail_to_file_cmd("linux", "/w/M.log", 500, "/tmp/tail.txt");
        assert_eq!(cmd, "tail -n 500 \"/w/M.log\" > \"/tmp/tail.txt\"");
        let cmd = log_tail_to_file_cmd("windows", "D:\\w\\M.log", 500, "D:\\t\\tail.txt");
        assert!(cmd.contains("WriteAllLines($t"));
        assert!(cmd.contains("Select-Object -Last 500"));
    }

    #[test]
    fn dirname_variants() {
        assert_eq!(dirname("linux", "/w/logs"), "/w");
        assert_eq!(dirname("windows", "D:\\w\\logs"), "D:\\w");
        assert_eq!(dirname("linux", "bare"), ".");
    }

    #[test]
    fn list_dir_and_glob() {
        assert_eq!(list_dir("linux", "/w"), "ls -1 \"/w\"");
        assert_eq!(list_dir("windows", "D:\\w"), "dir /b \"D:\\w\"");
        assert_eq!(
            list_glob("linux", "/opt/ptc/Windchill_*"),
            "ls -d /opt/ptc/Windchill_* 2>/dev/null"
        );
        assert_eq!(
            list_glob("windows", "C:\\ptc\\Windchill*"),
            "dir /b /ad \"C:\\ptc\\Windchill*\" 2>nul"
        );
        assert_eq!(
            list_windows_drives(),
            "wmic logicaldisk get name 2>nul | findstr \":\""
        );
    }
}
