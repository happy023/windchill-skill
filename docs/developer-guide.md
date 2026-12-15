# windchill-cli 开发者指南

> 面向要读源码、改功能、加命令的开发者：架构导读 + 代码质量判断。
> 以 `src/` 为准；文中行号会漂移，请以符号名为准。

## 1. 项目是什么

`windchill-cli`（命令入口 `wc`）是给 **本地 AI agent** 用的 Windchill 远程运维/开发 CLI：

| 目标 | 做法 |
|---|---|
| agent 能稳定调用 | 成功默认 JSON → stdout；错误 JSON → stderr + 非零退出码（护栏类为 2） |
| 危险操作可控 | `--yes` / protected 时 `--force`；shell 危险词；DB 只读双保险 |
| 服务器零安装 | 本地跑单个二进制；服务器只经 SSH 执行已有命令，并自动部署 Java helper |

配套 `skills/windchill-cli/SKILL.md` 教 agent **怎么用**；本仓库代码是 **真正干活** 的部分。设计意图见 `docs/design.md`，本地/服务器分工见 `docs/deployment.md`，命令契约见 `docs/commands.md`。

入口：`Cargo.toml` → 二进制 `wc`（`src/main.rs`，clap 子命令）+ 库 `windchill_cli`（`src/lib.rs`）。

### 四条通道

```
本地 wc
 ├── SSH（russh + russh-sftp） → 启停、status、xconf、日志、上传、shell、helper 编译/启动
 ├── DB 直连（oracle crate / tiberius，编译期 feature 门控） → 只读 SQL（不经 SSH）
 ├── HTTP（ureq + native-tls） → Windchill REST 接口，Basic / OAuth2（`wc rest`）
 └── SSH 启动 WcHelper →（可选）RemoteMethodServer → MethodServer 内反射调 API / 跑 main
```

读代码时先问：走哪条通道？解析在哪一层？护栏在哪里拦？

## 2. 技术栈

| 依赖 | 用途 |
|---|---|
| clap（derive） | CLI 框架（`src/main.rs` 定义顶层子命令，`src/cli/` 实现） |
| russh / russh-sftp | SSH / SFTP（`src/ssh.rs`），纯 Rust，ring 密码学后端 |
| ureq + native-tls | REST/HTTP（`src/rest.rs`），传输层抽象为 `HttpTransport`，测试用 Fake 替换 |
| serde / serde_json / serde_yaml | JSON 输出契约与 `config.yaml` |
| fancy-regex / regex | 护栏、日志时间戳、xconf 等解析 |
| oracle（feature `oracle`） / tiberius（feature `mssql`） | DB 驱动，默认构建不含 |
| chrono / sha2 / base64 / walkdir / tempfile / include_dir / colored_json | 时间、哈希、编码、遍历、原子写、内嵌 Java 资产、`--pretty` |

DB 驱动是**编译期** feature（对应 Python 版的 pip extras）：

```bash
cargo build --release --locked --features oracle       # Oracle（ODPI-C thick，需 Instant Client）
cargo build --release --locked --features mssql        # SQL Server（纯 Rust）
```

Java 源码在 `src/java/`：`src/java/helper/`（服务端 helper：`WcHelper` / `WcReflect` / `WcJson` / `WcUtil` / `WcTypeAttr` / `WcTypeQuery`，远端部署）、`src/java/hotswap/`（本地 JDWP 热替换 `HotSwap`）；构建期经 `include_dir`（`src/java_assets.rs`）内嵌进 wc 二进制，运行时无需外部文件。**源文件编码约定为 GBK**，远端/本地 `javac` 默认 `-encoding GBK`（用户源码编译可用 `profile.java_encoding` 覆盖）；helper 保持 JDK 7 语法（不用 lambda / stream）。

## 3. 分层架构

```
┌──────────────────────────────────────────────────────────┐
│ CLI（src/main.rs + src/cli/*）  参数解析、护栏、组装结果、exit code │
├──────────────────────────────────────────────────────────┤
│ 特性模块  probe / helper / db / build / verify / publish…  │
│           session.rs（resolve_profile / open_channel）     │
├─────────────────┬──────────────────┬─────────────────────┤
│ 纯解析           │ 护栏              │ 命令构造             │
│ status/xconf/   │ guard/sqlguard   │ remote.rs           │
│ dbprops/logtime │                  │                     │
├─────────────────┴──────────────────┴─────────────────────┤
│ 通道  ssh.Channel（真实 SshChannel / 测试 FakeChannel）     │
│       db / rest.HttpTransport / helper（经 SSH）           │
├──────────────────────────────────────────────────────────┤
│ 配置  config.Profile + credentials（当次传参，不落盘）       │
└──────────────────────────────────────────────────────────┘
```

**理想规则：** `remote` 只拼命令字符串；解析器纯函数；特性模块只依赖 `Channel` / `HttpTransport`；`cli` 尽量薄。命令核心函数返回 `Value`，由 `main` 统一打印（`cli::Outcome`）。

**现实：** 命令实现按子应用落在 `src/cli/`；通道工厂在 `session.rs`（可注入，测试不触网）；D1 编排在 `build` / `publish` / `cli/server.rs`；`api.rs` 是给外部库调用方（如 agent 框架）的稳定 API，不打印、不退出进程。

### 典型调用链（`wc api call`）

```
cli/api.rs（ApiCmd::Call）
  → guard.require_write_confirm
  → session.resolve_profile / open_channel
  → helper.invoke
      → ensure_deployed   # 源码 sha256 前 16 位 vs 远端 VERSION，不一致则上传+javac+ping
      → 拼 windchill 启动 WcHelper → channel.exec
      → parse_result      # WC_RESULT_OK|ERR + 一行 JSON
  → Outcome::Emit → output::emit
```

## 4. 模块速查

| 文件 | 职责 |
|---|---|
| `main.rs` | clap 顶层命令、全局 `--ssh-password`、统一错误渲染与退出码 |
| `cli/` | 命令层：`api` / `common` / `config_cmd` / `db_cmd` / `debug_cmd` / `deploy` / `dev` / `diag` / `download` / `fs_cmd` / `logs` / `profile` / `relation_cmd` / `rest_cmd` / `server` / `shell` / `type_cmd` |
| `cli/mod.rs` | `Outcome`（Emit / Shell）与公共 `Args`：`PrettyOpt` / `ProfileOpt` / `YesOpt` / `ForceOpt` |
| `session.rs` | `resolve_profile` / `open_channel` / `exec_remote`；通道工厂注入；当次 SSH 密码（thread-local） |
| `config.rs` | YAML、`Profile` / `ProjectConfig`；配置默认 `~/.windchill-skill/config.yaml`，`WC_CONFIG` 覆盖；写入走 `local_file`（POSIX 600） |
| `credentials.rs` | 密码约定：只接受当次命令行传入，不落盘、不读环境变量、无 keyring |
| `ssh.rs` | `Channel` trait（exec / upload / download / listdir / stat / open_shell）、`SshChannel` 真实实现、`decode_output`（UTF-8→GBK 回退）、`redact_remote_command` |
| `remote.rs` | Win/Linux 命令字符串模板（纯函数，行为契约，有 golden 测试）：WT_HOME 包装、xconfmanager、日志、javac 选择、schtasks/wmic、helper 部署 |
| `probe.rs` | `wc init` 探测：OS → WT_HOME → 版本 → `db.properties` → helper 部署（失败降级 warning） |
| `helper.rs` + `src/java/helper/*.java` | 自愈部署与反射调用协议（`WC_RESULT_OK` / `WC_RESULT_ERR`） |
| `db.rs` / `dbprops.rs` / `sqlguard.rs` | 只读 DB（feature 门控）；解析 `db.properties`；单条 SELECT/WITH 白名单校验 |
| `rest.rs` | REST/HTTP 通道：`HttpTransport` trait、`UreqTransport`、Basic / OAuth2；同源校验、不跟随重定向 |
| `fs.rs` | SFTP 文件操作 + 部署路径映射（`plan_remote_path`）+ 本地/远端比对（`wc fs diff`） |
| `logtime.rs` | 日志行时间戳解析、`--since` 表达式、时间窗过滤（纯函数） |
| `guard.rs` / `output.rs` | 护栏（危险词 / `--yes` / `--force`）与 JSON 输出契约（含 `truncate_chars`） |
| `status.rs` / `xconf.rs` | 远端人读输出 → dict |
| `build.rs` / `verify.rs` / `publish.rs` / `project.rs` | D1 流水线（远端 build → deploy → restart → verify）与 project 约定 |
| `readiness.rs` | MethodServer 就绪判定（日志 `MethodServer ready (in N secs)` + 时间戳过滤） |
| `debug.rs` + `src/java/hotswap/HotSwap.java` | 远端单文件编译 + JDWP 热替换 |
| `type_cmd.rs` / `type_attr_xml.rs` | `wc type` 子命令与最小化 LoadFileSet XML 构造 |
| `relation.rs` / `jar.rs` | 对象关系词典拉取（只读 DB → markdown）；远端 ant 打包并下载 codebase.jar |
| `api.rs` | 供外部库调用的稳定 API（不打印/不退出，错误用 `WindchillCliError`） |
| `error.rs` / `local_file.rs` | `WcError`（message/code/extra/silent）；同目录写临时文件再替换的原子写 |

### 关键机制

- **自愈部署**：`helper.ensure_deployed`；MethodServer 已加载旧 class 时仍需重启才能换新字节码。
- **调用协议**：stdout 首个 `WC_RESULT_OK`/`WC_RESULT_ERR` + 下一行 JSON；call/invoke 参数经 `--args-b64` 传递（避开 Windows `windchill.exe` 剥引号）；账号密码一起用 `--credentials-b64` 传给 Java 侧（命令行可能改写凭据字符时）。
- **命令覆盖**：`profile.commands[...]`（status/start/helper.compile/helper.launch/build 等）。
- **凭据**：SSH 密码只走全局 `--ssh-password`；API 身份只走 `--as` + `--password`；**不读环境变量、不写 config.yaml**。DB / REST 密码可落在本地 `config.yaml` 的 `profile.db` / `profile.rest` 段（文件由 `local_file` 在 POSIX 上以 600 写入）。
- **配置路径**：默认 `~/.windchill-skill/config.yaml`；`WC_CONFIG` 仅测试/逃生口。
- **通道抽象**：ssh / db / rest 三条通道都是 trait + 真实实现 + Fake 单测，上层只面向抽象。
- **部署路径单一来源**：`fs.plan_remote_path` 是 `wc deploy` 与 `wc fs diff` 共用的映射实现；改规则只能改这里，否则 diff 的结论会和实际上传位置对不上。

## 5. 主流程

### 5.1 init

`profile.rs` 的 init 编排 → SSH → `probe`：`detect_os` → `locate_wt_home` → `fetch_version` → `read_db_info` → helper 部署（失败降级 warning）→ 写 profile。

### 5.2 管理 / DB / helper

| 命令 | 主路径 |
|---|---|
| server / config / logs / shell | `remote.*` → SSH → 解析器 / 护栏 |
| deploy | `cli/deploy.rs`（路径规划 `fs.plan_remote_path` + SFTP 上传） |
| db query/tables | `sqlguard` → `db`（feature 门控） |
| api / test / helper | `helper.*` → `ensure_deployed` / `invoke` |

WcHelper（保持 JDK 7 语法）支持 `ping` / `run` / `call` / `invoke` / `describe` / `type-list` / `type-show` / `type-data`。默认通过 RMS 进入 MethodServer，`--local` 跳过 RMS。`--as` 和 `--password` 一起传给 Java 客户端，由 RMS 认证，MethodServer 校验实际会话身份。Windows 命令行可能改写凭据字符时，CLI 将账号和密码一起用 UTF-8 Base64 放进 `--credentials-b64`。`type-data` 的 where/limit 走 `--where`/`--limit` 命名参数（空 where 不传，避免 windchill.exe 丢弃空占位参数导致错位）。

### 5.3 开发闭环（D1）

```
project → deploy（必须显式路径，可多个文件/目录）
       → build（远端 SSH 执行 commands.build，不是本地 ant）
       → server restart（Windows 默认 --interactive）
verify 可单独跑；publish 编排上述三步（同样要求显式路径）
debug compile|hot-deploy → 远端 javac + 本地 HotSwap
```

## 6. 测试

全部 Rust 测试，默认无网络（不连真实服务器）。

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
```

- **单元测试**：跟随模块写在 `src/*.rs` 的 `#[cfg(test)] mod tests`（护栏、解析、命令模板、配置、sshd 辅助、rest 编解码等）。
- **集成测试**：`tests/*.rs`（cli_api / cli_server / cli_shell_config / cli_smoke / db_and_api / fs_deploy_logs / fs_diff / helper_proto / relation / rest_proto）。基建在 `tests/common/mod.rs`：`FakeChannel`（按命令串返回预置 `ExecResult`，记录命令/上传/下载）、注入通道工厂、受控 `WC_CONFIG`；`WC_CONFIG` 与通道工厂是进程级全局，测试串行执行。
- **Java JSON 编解码器**：`tests/java/WcJsonTest.java`，用 `javac --release 8` + `java` 单独跑（命令见 README）。

时间戳解析（`logtime.rs`）和部署路径映射（`fs.plan_remote_path`）都按纯函数单测；后者与 `wc deploy` 共用同一实现，保证 `wc fs diff` 与实际上传位置一致。

**已知覆盖弱点**：`debug` / HotSwap 的测试偏少。

## 7. 扩展最短路径

1. 只读管理命令：`remote` 模板 →（可选）纯解析器 → `cli` 注册 → FakeChannel 集成测试。
2. 写操作：同上 + `guard.require_write_confirm`。
3. 扩展 helper：改 `src/java/helper/WcHelper.java`（保持 JDK 7 语法）+ `helper.rs` 协议；靠源码 hash 自愈。
4. 打包：`src/java/` 经 `include_dir` 内嵌进二进制（`src/java_assets.rs`），无独立打包步骤。
5. 新增顶层命令后：同步更新 `docs/commands.md`（命令事实源）与 `skills/windchill-cli/SKILL.md`。

读码顺序建议：`output` → `guard` → `ssh` / `session` → `config` → `remote` + `probe` → `helper` 注释 + `WcHelper` 类注释 → 跟一条 `cli` 命令 → D1 / debug。

## 8. 代码质量评估

总评：**横切层（输出、凭据、护栏、Channel 抽象、remote、解析器）清晰克制；没有插件/DI 等空转架构——复杂的是覆盖面与复制，不是架子。**

### 8.1 做得好的

- 通道抽象（`Channel` / `HttpTransport`）便于 Fake 测试；`remote` 与解析器边界清楚；护栏模块小而明确。
- helper「源码上传 + 服务器编译」正确解决 JDK 版本差异；Java 侧手写 JSON / 反射复杂度来自 Windchill 现实。
- 配置与下载文件都走 `local_file` 的「同目录临时文件 + 替换」，POSIX 上 600 权限。

### 8.2 已知边界与待改项

| 级别 | 项 |
|---|---|
| P0 | `src/java/` 必须经 `include_dir` 内嵌；Java 源码约定 **GBK**，`javac -encoding GBK`（与 `profile.java_encoding` 默认一致） |
| P1 | 「缺 db 配置」提示散落在 `db.rs` / `cli/profile.rs`，可收敛到一处；英文文本嗅探（BUILD FAILED / File exists / start date）在本地化环境脆弱 |
| P2 | 文档漂移风险：命令事实源以 `docs/commands.md` 为准，新增命令须同步 |
| 判断 | helper 启动走交互式 `windchill` shell 会话（`helper::WindchillShell`，用唯一标记判定命令完成），成本偏高但对应真实环境差异 |
| 判断 | `profile.commands` 覆盖键偏多；配置落在用户目录 `~/.windchill-skill` 属产品选择，迁移需谨慎 |

必要复杂度（保留）：Win/Linux 差异、`windchill shell` 提示符不稳、Windows 启动器剥引号 → args-b64、JDK 7、RMS 两跳会话。

### 8.3 简洁吗？

骨架简洁；`cli/type_cmd.rs`、`relation.rs`、`rest.rs` 等个别模块偏厚，但命令层已按子应用拆开。优先收敛上传/探测原语，而不是再堆回单一文件。

## 9. 改进优先级

| 优先级 | 事项 |
|---|---|
| P0 | HotSwap 打包；Java 源码/编译统一 GBK |
| P1 | debug 补测；收敛重复的「缺 db 配置」提示 |
| P2 | 文档以 `docs/commands.md` 为准；新增命令同步 SKILL.md |
| P3 | 收敛 `profile.commands` 覆盖键；评估非英文远端输出的解析健壮性 |
