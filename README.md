# windchill-skill

**简体中文** | [English](README.en.md)

供 Windchill 二次开发人员在本机使用的 Rust CLI（`wc`）和两个 AI Agent Skill。适用于个人开发机、开发虚拟机及可信内网。

> **使用边界**：SSH 默认接受服务器公钥，REST 默认使用 HTTP，HTTPS 默认不校验证书，SQL Server 默认信任服务器证书。请先核对开发环境地址，避免连接生产环境。配置文件可能含明文密码，请限制本机读取权限，不要提交或分享。REST 请求只允许同源地址，不自动跟随重定向。

CLI 支持四种操作通道：

- **SSH 管理通道**：启停、xconfmanager 配置读写、日志查看、代码部署、windchill 命令透传
- **只读 DB 通道**：只读 SQL 查询（Oracle / SQL Server 直连）
- **服务端 helper 通道**：调用 Windchill Java API、执行测试类 main 方法（wc-helper + RMI）
- **REST 通道**：直接调 Windchill HTTP/REST 服务（Basic / OAuth2）

## 快速开始

使用 Rust 1.89 或更高版本。在仓库根目录执行以下命令，无需连接 Windchill 即可验证安装。

```bash
cargo build --release --locked
./target/release/wc --help
```

需要直连数据库时，改用对应的构建命令。

```bash
cargo build --release --locked --features oracle
cargo build --release --locked --features mssql
cargo build --release --locked --features oracle,mssql
```

首次连接会探测开发机并尝试部署服务端 helper。请将示例主机名、用户名和私钥路径换成自己的值。

```bash
./target/release/wc init dev.example.com --user developer --key ~/.ssh/id_ed25519
./target/release/wc profile list
./target/release/wc server status
```

Windows PowerShell 可使用 `./target/release/wc.exe`。Linux 和 macOS 上系统也有 `wc` 命令，建议使用完整路径，避免覆盖系统工具。以下示例中的 `wc` 均指本项目的可执行文件。

## 安装

CLI 以单个可执行文件分发，Oracle 另需客户端库。把 `target/release/wc`（Windows: `wc.exe`）放进 PATH 即可。

### DB 驱动 feature（编译期选择）

| feature | 驱动 | 说明 |
|---|---|---|
| `oracle` | oracle crate (ODPI-C) | 走 Instant Client（thick 模式），支持全部版本含 11g |
| `mssql` | tiberius | 纯 Rust，无外部依赖 |

不启用 feature 时 `wc db` 返回明确的编译提示，其余命令不受影响。

**Oracle**：运行时需要 [Oracle Instant Client](https://www.oracle.com/database/technologies/instant-client/downloads.html)
（与数据库版本匹配），把目录加入 `PATH`（Windows）或 `LD_LIBRARY_PATH`（Linux），
或设环境变量 `WC_ORACLE_LIB_DIR`。

配置文件 `config.yaml`（已加入 `.gitignore`）放在运行 `wc` 的当前目录；可用环境变量 `WC_CONFIG` 覆盖路径。格式与 Python 版完全兼容，`wc init` 自动生成。

## 常用命令

```bash
wc profile list                  # 查看 profile（current 指针）
wc server status                 # 组件状态 → JSON
wc server restart --yes          # 重启并等 MethodServer ready；protected 环境加 --force
wc config get wt.http.verbose    # xconfmanager 查询 → {key, value, target_file}
wc logs tail methodserver --lines 100 --grep "ERROR"
wc deploy ./custom.jar --yes     # 项目上传，默认放在 deploy/codebase/ 下
wc db query "select idA2A2, name from WTDocument"   # 只读查询 → {columns, rows, ...}
wc db tables "WTDoc*"            # 探索表名
wc relation pull                 # 对象关系词典：关系边 + 属性↔列 → markdown（./wc-relation/）
wc api describe wt.part.WTPartHelper                # 探测可调 API 签名
wc test run com.xxx.TestMain --yes -- arg1          # 执行测试类 main
wc logs search "ERROR" --since now-30m              # 跨组件搜索 + 时间窗
wc fs diff ./src/ext/foo --mode hash                # 部署前比对本地/远端（只读）
wc rest ping                                        # REST 端点可达性 + 认证状态
wc rest request GET /wm/parts                       # 调 Windchill REST（Basic/OAuth2）
wc publish src/ext/foo --yes     # 全流程发布：deploy → build → restart
```

输出约定：数据 JSON 到 stdout，错误 JSON（`{"error": ...}`）到 stderr + 非零退出码（护栏类为 2）——面向 agent 的机器可读契约，`--pretty` 是显式人读 opt-in。

完整命令清单（用法 / 后台操作 / 验证点）见 [docs/commands.md](docs/commands.md)。

## 开发

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo test --locked --all-features
```

Rust 测试使用模拟通道，不需要开发机账号。Java JSON 编解码器可单独验证（JDK 11+，目标 Java 8，无需 Windchill 类库）。

```bash
mkdir -p target/json-test
javac --release 8 -encoding UTF-8 -d target/json-test src/java/helper/WcJson.java tests/java/WcJsonTest.java
java -cp target/json-test ext.wccli.WcJsonTest
```

代码结构（`src/`，模块对应 Python 版同名文件）：

- 纯逻辑：`guard` / `sqlguard` / `logtime` / `status` / `xconf` / `dbprops` / `remote`（远端命令模板 = 行为契约）
- 基础设施：`config`/ `output` / `error` / `ssh`（russh）/ `session`
- 通道：`fs` / `helper`（WC_RESULT 协议）/ `rest` / `db`（feature 门控）/ `relation`（对象关系词典拉取）/ `debug` / `build` / `verify` / `publish` / `jar`
- 命令层：`cli/`（clap 子命令，核心函数返回负载，main 统一打印）

## 与 Python 版的差异

- DB 驱动为编译期 feature（Python 是 pip extras）；Oracle 仅 thick 模式（需 Instant Client），Python 版另有 thin 模式
- 配置文件缺省从**当前目录**读取（Python 版从源码树根）；`WC_CONFIG` 覆盖行为一致
- `wc model` 保留命令面，运行时提示需独立工具 wind-modeling（Python 版 import 可选包实现）

密码配置方式见 [config.example.yaml](config.example.yaml)。

## 配套 agent skill（skills/，两个独立 skill）

| skill | 职责 | 源目录 |
|---|---|---|
| **windchill-cli** | 远程操作本 CLI（命令用法、护栏规则、典型流程） | [skills/windchill-cli/](skills/windchill-cli/) |
| **windchill-ext** | Windchill 二开扩展点选型与平台知识索引 | [skills/windchill-ext/](skills/windchill-ext/) |

两者通过 frontmatter `complements` 互相指向、按需一起加载；安装与同步约定见
[skills/README.md](skills/README.md)（含资料处理方法漏斗）。

## 文档与知识库

- [docs/commands.md](docs/commands.md) — 命令清单与后台操作说明
- [docs/design.md](docs/design.md) — 设计方案
- [docs/deployment.md](docs/deployment.md) — 部署架构（本地 vs 服务器分工、离线环境核对）
- [docs/developer-guide.md](docs/developer-guide.md) — 开发者指南（读源码 / 加命令）
- [docs/wc-model.md](docs/wc-model.md) — `wc model` 远程建模说明
- [docs/knowledge/](docs/knowledge/) — Windchill 平台知识速查（数据表、IBA 查询、开发约束等）
- [docs/windchill-object-relation-db.md](docs/windchill-object-relation-db.md) — `wc relation pull` 设计依据（对象关系 + 属性↔列词典）；拉取产物可落 `docs/relation/`
- `materials/` — 人工素材库（**本地目录，不入库**：项目档案、运维长文、排障个案；给人用，不进 skill）
- [skills/README.md](skills/README.md) — 两个 skill 的分工、安装同步与资料处理方法
