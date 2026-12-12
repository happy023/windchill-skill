# windchill-cli 开发者指南

> 面向要读源码、改功能、加命令的开发者：架构导读 + 代码质量判断。
> 以 `src/windchill_cli/` 为准；文中行号会漂移，请以符号名为准。

## 1. 项目是什么

`windchill-cli`（命令入口 `wc`）是给 **本地 AI agent** 用的 Windchill 远程运维/开发 CLI：

| 目标 | 做法 |
|---|---|
| agent 能稳定调用 | 成功默认 JSON → stdout；错误 JSON → stderr + 非零退出码 |
| 危险操作可控 | `--yes` / protected 时 `--force`；shell 危险词；DB 只读双保险 |
| 服务器零安装 | 本地装 Python 包；服务器只经 SSH 执行已有命令，并自动部署 Java helper |

配套 `skills/windchill-cli/SKILL.md` 教 agent **怎么用**；本仓库代码是 **真正干活** 的部分。设计意图见 `docs/design.md`，本地/服务器分工见 `docs/deployment.md`，命令契约见 `docs/commands.md`。

入口：`pyproject.toml` → `wc = "windchill_cli.cli:app"`。

### 三条通道

```
本地 wc
 ├── SSH（paramiko）  → 启停、status、xconf、日志、上传、shell、helper 编译/启动
 ├── DB 直连（oracledb / pymssql） → 只读 SQL（不经 SSH）
 ├── HTTP（标准库 urllib） → Windchill REST 接口，Basic / OAuth2（`wc rest`）
 └── SSH 启动 WcHelper →（可选）RemoteMethodServer → MethodServer 内反射调 API / 跑 main
```

读代码时先问：走哪条通道？解析在哪一层？护栏在哪里拦？

## 2. 技术栈

| 依赖 | 用途 |
|---|---|
| Typer | CLI 框架（命令集中在 `cli.py`） |
| paramiko | SSH/SFTP（`ssh.py`，惰性导入） |
| PyYAML | `config.yaml` |
| keyring | 密码存储；`WC_*_PASSWORD` 环境变量兜底 |
| rich | 仅 `--pretty` |
| oracledb / pymssql（extras） | DB 驱动，按需导入 |
| pytest（dev） | 500+ 个测试 |

REST 通道只用标准库 `urllib`（`rest.py`），不引入 `requests`/`httpx`——传输层是
`HttpTransport` Protocol，要换库或换测试替身都只动一个类。

Java 源码在 crate 内 `src/java/`：`src/java/helper/`（服务端 helper，远端部署）、`src/java/hotswap/`（本地 JDWP 热替换）；构建期经 `include_dir`（`src/java_assets.rs`）内嵌进 wc 二进制，运行时无需外部文件。**源文件编码约定为 GBK**，远端/本地 `javac` 默认 `-encoding GBK`（可用 `profile.java_encoding` 覆盖用户源码编译）。

## 3. 分层架构

```
┌──────────────────────────────────────────────────────────┐
│ CLI（cli.py）  参数解析、护栏、组装结果、exit code          │
├──────────────────────────────────────────────────────────┤
│ 特性模块  probe / helper / db / build / publish…        │
│           session.py（resolve_profile / open_channel）    │
├─────────────────┬──────────────────┬─────────────────────┤
│ 纯解析           │ 护栏              │ 命令构造             │
│ status/xconf/   │ guard/sqlguard   │ remote.py           │
│ dbprops         │                  │                     │
├─────────────────┴──────────────────┴─────────────────────┤
│ 通道  ssh.SSHChannel / db.DBConnection                   │
├──────────────────────────────────────────────────────────┤
│ 配置  config.Profile + credentials                       │
└──────────────────────────────────────────────────────────┘
```

**理想规则：** `remote` 只拼命令字符串；解析器纯函数；特性模块只依赖 `SSHChannel`；`cli` 尽量薄。

**现实：** 命令实现按 Typer 子应用落在 `commands/`；通道工厂在 `session.py`；D1 编排与重启在独立模块。`deploy` 等仍可能较厚，但已不堆在单一 `cli.py`。

### 典型调用链（`wc api call`）

```
cli.api_call
  → guard.require_write_confirm
  → session.resolve_profile / open_channel
  → helper.invoke
      → ensure_deployed   # 源码 sha256 前 16 位 vs 远端 VERSION，不一致则上传+javac+ping
      → 拼 windchill 启动 WcHelper → channel.exec
      → parse_result      # WC_RESULT_OK|ERR + 一行 JSON
  → output.emit
```

## 4. 模块速查

| 文件 | 职责 |
|---|---|
| `cli.py` | Typer 入口：组装 `commands/` 子应用（自身很薄） |
| `commands/` | 按子应用拆分的命令实现（profile/server/config/db/api/dev…） |
| `session.py` | `resolve_profile` / `open_channel` |
| `config.py` | YAML、`Profile` / `ProjectConfig` / `DebugServer` |
| `credentials.py` | keyring + 环境变量 |
| `ssh.py` | `SSHChannel` Protocol、`ParamikoChannel` |
| `remote.py` | Win/Linux 命令字符串（纯函数） |
| `probe.py` | `wc init` 探测 |
| `helper.rs` + `src/java/helper/WcHelper.java` | 自愈部署与反射调用协议 |
| `db.py` / `dbprops.py` / `sqlguard.py` | 只读 DB |
| `rest.py` | REST/HTTP 通道：`HttpTransport` Protocol、`UrllibTransport`、Basic/OAuth2 |
| `fs.py` | SFTP 文件操作 + 部署路径映射（`plan_remote_path`）+ 本地/远端比对 |
| `logtime.py` | 日志行时间戳解析、`--since` 表达式、时间窗过滤（纯函数） |
| `guard.py` / `output.py` | 护栏与 JSON 契约 |
| `status.py` / `xconf.py` | 远端人读输出 → dict |
| `build` / `verify` / `publish` | D1 流水线（deploy → build → restart） |
| `debug.rs` + `src/java/hotswap/HotSwap.java` | 远端单文件编译 + JDWP 热替换 |
| `project.py` | project 约定 show/init |

### 关键机制

- **自愈部署**：`helper.ensure_deployed`；MethodServer 已加载旧 class 时仍需重启才能换新字节码。
- **调用协议**：stdout 首个 `WC_RESULT_OK`/`WC_RESULT_ERR` + 下一行 JSON；call/invoke 参数经 `--args-b64` 传递（避开 Windows `windchill.exe` 剥引号）。
- **命令覆盖**：`profile.commands[...]`（status/start/helper.compile/build 等）。
- **凭据**：SSH/API/REST 密码优先 keyring；**DB 密码可落在本地 `config.yaml` 的 profile.db**，也可用 keyring / `WC_DB_PASSWORD`。
- **配置路径**：默认仓库根 `config.yaml`，`WC_CONFIG` 可覆盖。
- **通道抽象**：ssh / db / rest 三条通道都是 Protocol + 真实实现 + Fake 单测，上层只面向 Protocol。
- **部署路径单一来源**：`fs.plan_remote_path` 是 `wc deploy` 与 `wc fs diff` 共用的映射实现；改规则只能改这里，否则 diff 的结论会和实际上传位置对不上。


## 5. 主流程

### 5.1 init

`cli._do_init` → SSH → `probe.run_probe`：OS → WT_HOME → 版本 → db.properties → `helper.ensure_deployed`（失败常降级 warning）→ 写 profile。

### 5.2 管理 / DB / helper

| 命令 | 主路径 |
|---|---|
| server / config / logs / shell | `remote.*` → SSH → 解析器 / 护栏 |
| deploy | 逻辑仍在 `cli.deploy`（路径推断 + SFTP） |
| db query/tables | `sqlguard` → `db.connect_from_profile` |
| api / test / helper | `helper.invoke` / `ensure_deployed` |

WcHelper（JDK **1.7** 可编译）支持 `ping` / `run` / `call` / `invoke` / `describe` / `type-list` / `type-show` / `type-data`。默认通过 RMS 进入 MethodServer，`--local` 跳过 RMS。`--as` 和 `--password` 一起传给 Java 客户端，由 RMS 认证，MethodServer 校验实际会话身份。Windows 命令行可能改写凭据字符时，CLI 将账号和密码一起用 UTF-8 Base64 放进 `--credentials-b64`。`type-data` 的 where/limit 走 `--where`/`--limit` 命名参数（空 where 不传，避免 windchill.exe 丢弃空占位参数导致错位）。

### 5.3 开发闭环（D1）

```
project → deploy（必须显式路径，可多个文件/目录）
       → build（远端 SSH 执行 commands.build，不是本地 ant）
       → server restart（Windows 默认 --interactive）
verify 可单独跑；publish 编排上述三步（同样要求显式路径）
debug compile|hot-deploy → 远端 javac + 本地 HotSwap
```

## 6. 测试

pytest，500+ 个测试，默认无网络。`tests/conftest.py` 的 `FakeChannel` / `FakeFactory` 脚本化命令→结果映射，替换 SSH；REST 通道用 `FakeTransport`（`tests/test_rest.py`）替换 HTTP。`test_helper_java.py` 可对真实 javac + `wt.method` 桩做 round-trip（无 JDK 则跳过）。`test_doc_consistency.py` 用 Typer app 对象本身做权威来源，新增顶层命令必须同步 `SKILL.md` 与 `docs/commands.md`。

时间戳解析（`logtime.py`）和部署路径映射（`fs.plan_remote_path`）都按纯函数单测：
前者覆盖多种日志格式 + `--since` 表达式，后者与 `deploy._plan_path` 做交叉校验，
保证 `wc fs diff` 算出的远端路径与 `wc deploy` 实际上传位置一致。

**缺口**：`wc debug` / HotSwap 测试偏少。

## 7. 扩展最短路径

1. 只读管理命令：`remote` 模板 →（可选）纯解析器 → `cli` 注册 → FakeChannel 单测。
2. 写操作：同上 + `guard.require_write_confirm`。
3. 扩展 helper：改 `src/java/helper/WcHelper.java`（保持 1.7）+ `helper.rs` 协议；靠源码 hash 自愈。
4. 打包：`src/java/` 经 `include_dir` 内嵌进二进制（`src/java_assets.rs`），无独立打包步骤。

读码顺序建议：`output` → `guard` → `ssh` / `session` → `config` → `remote` + `probe` → `helper` 注释 + `WcHelper` 类注释 → 跟一条 `cli` 命令 → D1 / debug。

## 8. 代码质量评估

总评：**横切层（输出、凭据、护栏、Protocol、remote、解析器）清晰克制；入口与 D1 有历史堆叠。没有插件/DI 等空转架构——过度的是覆盖面与复制，不是架子。**

### 8.1 做得好的

Protocol 便于 Fake 测试；`remote`/解析器边界清楚；护栏模块小；helper「源码上传 + 服务器编译」正确解决 JDK 版本问题；Java 侧手写 JSON / 反射复杂度来自 Windchill 现实。

### 8.2 已知问题与冗余（部分已在迭代中消化）

| 级别 | 项 |
|---|---|
| P0 | `src/java/hotswap` 必须经 include_dir 内嵌；Java 源码约定 **GBK**，`javac -encoding GBK`（与 `profile.java_encoding` 默认一致） |
| P0 | `build --clean` 曾错误（有 clean 只跑 clean / 无 clean 跑两遍 build）→ 应固定为 `clean && build` |
| P1 | 通道工厂须在 `session`（或同等模块），特性层不得反向依赖 `cli` |
| P2 | 三处「缺 db 配置」提示；英文文本嗅探（BUILD FAILED / File exists / start date）在本地化环境脆弱 |
| P2 | 文档曾漂移：以 `docs/commands.md` 为命令事实源 |
| 判断 | helper 双路径（交互 PTY vs exec）：Windows 已强制非交互；Linux PTY 有历史原因，成本偏高但非纯空转 |
| 判断 | `profile.commands` 覆盖键偏多；config 落在安装/仓库根而非 `~/.config` 属产品选择，迁移需谨慎 |

必要复杂度（保留）：Win/Linux、`windchill shell` 提示符不稳、启动器剥引号 → args-b64、JDK 1.7、RMS 两跳会话。

### 8.3 简洁吗？

骨架简洁；`commands/deploy.py` 等个别命令仍偏厚，但入口已按子应用拆开。优先收敛上传原语，而不是再堆回单一文件。

## 9. 改进优先级

| 优先级 | 事项 |
|---|---|
| P0 | `build --clean`；HotSwap 打包；Java 源码/编译统一 GBK |
| P1 | `session.open_channel`；清死代码/无用 import；debug 补测 |
| P2 | 文档以 commands.md 为准 |
| P3 | 评估去掉 helper 交互 PTY；收敛 `commands` 覆盖键；配置目录迁用户目录 |
