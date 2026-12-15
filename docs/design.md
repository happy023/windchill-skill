# Windchill Skill + windchill-cli 设计方案

> 目标：为本地 AI agent 提供一套操作远程 Windchill 服务器的工具链（windchill-cli + 配套 skill），覆盖三类操作：服务器管理、数据库操作、功能操作（API 调用 / 测试类 main 方法执行）。
>
> **实现现状**：本文保留当年的架构推理与取舍；早期原型是 Python + Typer，现已整体迁为 Rust 单二进制（clap / russh / ureq，DB 驱动为编译期 feature）。技术细节与命令参数以 README、`docs/commands.md` 和源码为准。

## 一、可行性评估：可行，且模式成熟

本方案本质上是 **"agent-friendly 的运维/开发工具链"**：AI agent 不擅长自由拼接 SSH 命令、解析人读输出，擅长的是调用**结构化、可组合、输出可解析（JSON）的 CLI**。这正是 lark-cli + lark-\* skill 已验证的模式，套用到 Windchill 完全成立。

三类操作的可行性逐一分析：

### 1. Windchill 服务器管理 —— 可行性高，无技术障碍

Windchill 的管理动作本身就是命令行化的：

- 启停：`windchill start/stop`（shell 脚本/bat，包装了 MethodServer、ServerManager、Tomcat、Apache 的启停）
- 配置：`xconfmanager -s/-d/-p`（site.xconf 体系）
- 部署：往 `codebase/` 放 jar/class/resourcebundle，部分场景需重启或 `windchill` 触发热加载
- 日志：MethodServer/BackgroundMethodServer 日志文件，SSH 后 tail/grep 即可

当前实现统一通过 SSH 执行；Windows Server 需要启用 OpenSSH。WinRM 仅保留为未实现的备选方向。

### 2. Windchill 数据库操作 —— 可行性高，但要明确边界

- 本地直连数据库（Rust 实现：`oracle` crate 走 ODPI-C thick 模式，需 Instant Client；\
  SQL Server 用纯 Rust 的 `tiberius`），执行查询、导出结果。
- **边界必须划清**：Windchill 的对象数据有完整的关系模型 + 缓存（MethodServer 内存缓存）+ 事件机制，**直接写库是高危操作**（绕过缓存和审计，极易造成数据不一致）。方案定为：**DB 通道只读**，一切写操作走 Java API 通道。

### 3. Windchill 功能操作 —— 可行，是整个方案的技术核心

- Windchill 的 Java API（wt.\*、com.ptc.\*）必须运行在 Windchill classpath 内，且大部分业务 API 需要 MethodServer 上下文。
- 前提：可以在服务器部署辅助程序。做法：
  - 开发一个 `wc-helper`（Java 源码在 `src/java/helper/`，编译期内嵌、服务端远程编译），提供通用入口：`run`（反射执行任意类的 main）和 `call`（反射调用 public static 方法，参数/返回值 JSON 化）。
  - 本地 CLI 通过 SSH 用服务器的 **`windchill` shell 启动 helper 主类**（`windchill` 命令会自动构建完整 classpath 和环境变量），天然解决 classpath 问题。
  - helper 入口先检查 `RemoteMethodServer.ServerFlag`；不在 MethodServer 上下文时，用 `RemoteMethodServer.invoke` 回调 helper 的公开静态入口，再执行目标方法。这是 Windchill 常用的远程调用模式。
- 补充通道：Windchill 12+ 有 Windchill REST Services（OData），常用对象查询/修改可以直接走 HTTP，不需要 helper jar。可作为可选的第三通道。

## 二、windchill-cli 有没有必要？—— 有，但要做"薄"

**有必要**，理由：

1. AI agent 直接自由拼 SSH 命令 = 不可控、输出不可解析、危险命令无拦截。CLI 是"能力白名单 + 结构化输出 + 安全护栏"的载体。
2. 凭据管理、多环境（dev/test/prod）profile、超时/重试、JSON 输出约定，这些横切逻辑必须有个落点，不能散在每次对话里。
3. Skill（SKILL.md）本身只是"教 agent 怎么用这个 CLI 的说明书"，不干活；真正干活的必须是 CLI。

**但要做薄**，原则：**不重复封装 Windchill 已有命令的细节**。CLI 只做三件事——连接管理、通道路由（SSH/DB/helper）、输出规范化。Windchill 侧的具体命令参数尽量透传，避免 Windchill 升版本后 CLI 大面积失效。

## 三、整体架构

```
本地 AI agent
   │  读取 SKILL.md 学会用法
   ▼
windchill-cli（Rust，单二进制 wc）
   ├── 管理通道: SSH(russh + russh-sftp) → windchill shell、xconfmanager、日志、文件
   ├── 数据通道: oracle(crate, thick) / tiberius → 只读查询
   └── 功能通道: SSH → windchill shell 启动 wc-helper → (RMI) → MethodServer 执行 API/main
```

服务端不需要人工部署：`wc-helper` 的部署由 CLI 自动完成（见下节）。

## 四、极简部署设计：用户只提供地址和账号

设计目标：**安装一条命令，初始化一条命令，其余全部自动发现**。最终用户不需要手编辑任何配置文件，不需要知道 WT_HOME、数据库连接、JDK 路径等任何服务端细节。

### 1. 安装

```bash
cargo build --release --locked    # 需要直连 DB 时加 --features oracle / mssql
```

helper 以 **Java 源码形式内嵌在 wc 二进制里**（`src/java_assets.rs`，`include_dir` 加载，不打预编译 jar），避免本地 JDK 版本与服务器不一致的问题。

### 2. 初始化：`wc init` 一条命令完成全部探测与部署

```bash
wc init <host> --user <name> [--password | --key <path>]
```

`wc init` 自动完成（每一步失败都有明确报错和手动兜底参数）：

1. **连通性检测**：SSH 连接测试，自动识别服务器 OS（Windows / Linux），后续命令按 OS 适配
2. **定位 WT_HOME**：依次尝试 `which/where windchill` → 环境变量 `WT_HOME` → 常见安装路径（`/opt/ptc/Windchill_*`、`D:\ptc\Windchill*` 等）→ 找到 windchill shell 即定位成功
3. **采集版本**：执行 `windchill version`，记录 Windchill 版本到 profile
4. **数据库零配置**：通过 SSH 直接读取服务端的 `db.properties`（Windchill 安装时已在 `<WT_HOME>/db/` 下配好 JDBC URL/账号/密码），提取 DB 类型和连接信息写入本地 profile —— **用户完全不需要配置数据库**
5. **自动部署 helper**：SFTP 上传内置 Java 源码到 `<WT_HOME>/src/ext/wccli/` → 用服务器自带 JDK 编译到 `<WT_HOME>/codebase/ext/wccli/`（包名 `ext.wccli`）→ ping 自测
6. **生成本地 profile**：写入 `~/.windchill-skill/config.yaml`（可用 `WC_CONFIG` 覆盖），全程无需用户打开该文件

结束时输出一份 JSON 摘要（OS、WT_HOME、Windchill 版本、DB 类型、helper 状态），agent 可直接消费。

### 3. 运行时自愈

- 每次 `wc api` / `wc test` 前检查服务端 helper 是否存在、版本是否匹配 CLI 内置源码，缺失或过旧则**自动重新编译部署**，无需用户介入
- 若 MethodServer 已加载旧版 helper class，重新编译后仍需重启 MethodServer 才能加载新字节码
- profile 中常用字段可用命令行参数临时覆盖（如 `-p/--profile` 指定环境），但正常情况永远不需要

### 4. 凭据策略

- 优先 SSH 密钥；SSH 密码不落盘，由用户提供后用全局 `wc --ssh-password <明文> ...` 当次传入
- 数据库 / REST 密码从服务端 `db.properties`（或手动填写）保存在本地 `~/.windchill-skill/config.yaml` 的 `profile.db` / `profile.rest` 段（该文件不提交，POSIX 上写入权限 600）
- 用户不需要把 SSH 密码手填到配置文件；API 业务用户密码用 `--as <用户> --password <明文>` 当次传入

## 五、技术选型

| 组件 | 选型 | 理由 |
|---|---|---|
| CLI 框架 | Rust（edition 2024，Rust 1.89+） / **clap derive** | 单二进制分发，SQLite/无运行时依赖；help/子命令自动生成 |
| 分发 | `cargo build --release --locked` 产出单个 `wc` | 拷贝到 PATH 即可，无解释器依赖 |
| SSH | russh + russh-sftp（ring 后端） | 纯 Rust，无 libssh2 C 依赖 |
| WinRM（未实现备选） | — | 仅在未来确有无 SSH 环境需求时考虑 |
| Oracle | `oracle` crate（ODPI-C，**仅 thick**） | 需本机 Instant Client（`db.oracle_lib_dir` / `WC_ORACLE_LIB_DIR`），覆盖包括 11g 在内的全版本 |
| SQL Server | `tiberius` | 纯 Rust，无外部依赖 |
| DB 驱动开关 | 编译期 Cargo feature：`oracle` / `mssql` | 默认构建不带驱动，`wc db` 给出编译提示 |
| 配置 | YAML（默认 `~/.windchill-skill/config.yaml`），由 `wc init` 自动生成，可用 `WC_CONFIG` 覆盖 | 多 profile 管理多环境 |
| 凭据存储 | SSH 密码当次命令行传入（不落盘）；DB / REST 密码可留在本地 profile | 避免凭据进入源码和版本库 |
| 输出 | 默认 JSON 到 stdout（`--pretty` 换人读/着色）；错误 JSON 到 stderr + 非零退出码（护栏类为 2） | agent 可解析 |
| helper | Java 源码在 `src/java/helper/`（编译期内嵌进 wc 二进制），`wc init` 时上传服务器、用其自带 JDK + Windchill codebase 编译；实现 `RemoteAccess` 并通过 `RemoteMethodServer.invoke` 进入 MethodServer；源码兼容 JDK 7 语法 | 无本地 JDK 依赖，天然匹配服务器版本 |
| Skill | `skills/` 下两个独立 SKILL.md（windchill-cli / windchill-ext） | 教 agent 命令用法、安全规则、常见任务流程 |

依赖与版本策略：helper **可以、且应当直接依赖** Windchill 产品自带 API（`wt.*` / `com.ptc.*`），以正常 Java 调用为主，便于阅读与维护。**不引入第三方库**（运行时仅使用 Windchill classpath 已有内容）。仅当不同 Windchill 版本上 API 签名/行为不兼容时，才用薄反射做兼容，或将差异实现按版本拆分维护。通用探测入口 `wc api call` / `invoke` 仍走反射（任意目标）。DB 驱动按实际数据库在 profile 里配置。

## 六、CLI 命令设计（草案）

```
wc init <host> --user <name>            # 一键初始化：自动探测环境 + 自动部署 helper（见第四节）
wc profile add/list/use                 # 多环境管理（add 内部即调用 init 流程）
wc server status|start|stop|restart     # MethodServer/Tomcat 等状态与启停
wc config get <key>                     # 封装 xconfmanager -p 查询
wc config set <key> <value>             # 封装 xconfmanager -s + -p（写操作需 --yes）
wc config read-file <path>              # 读服务器上配置文件
wc logs tail <component> [--grep ...]   # MethodServer 等日志
wc deploy <local-file> [--target codebase/...]  # 上传 jar/class/resourcebundle
wc shell "<cmd>"                        # 透传执行 windchill 命令（带护栏）
wc db query "<sql>" [--limit N]         # 只读查询，强制 LIMIT 护栏
wc api call <类名>.<静态方法> [--args JSON] [--local]  # 经 helper 反射调用（需 --yes）
wc test run <com.xxx.TestMain> [-- args...]            # 经 helper 跑 main 方法（需 --yes）
wc helper status|redeploy               # redeploy 属于写操作，需 --yes；protected 再加 --force
```

安全护栏（写进 CLI 也写进 SKILL）：

- 默认只读；`config set`、`deploy`、`shell` 中匹配到 stop/rm 等危险词需 `--yes` 显式确认
- `wc db` 物理上只允许 SELECT（连接用只读账号 + SQL 语句白名单校验双保险）
- prod profile 可标记 `protected: true`，所有写操作二次确认

## 七、实施阶段

1. **P1 骨架**：项目结构（Cargo 工程 + clap 子命令）、SSH 通道、**`wc init` 自动探测流程**（OS 识别、WT_HOME 定位、版本采集、db.properties 读取、profile 生成）、`wc server status`、`wc shell` 透传 —— 先打通远程执行这条命脉，同时验证"一条命令完成初始化"的体验
2. **P2 管理**：server start/stop/restart、config get/set（xconfmanager 封装）、logs tail、deploy 上传
3. **P3 数据**：DB 连接（复用 init 时从 db.properties 提取的信息）、`wc db query`（只读 + LIMIT 护栏）
4. **P4 功能**：编写 helper Java 源码（reflect-call + RemoteMethodServer 转发）、init 中的远程编译部署流程、运行时自愈重部署、`wc api call`、`wc test run`
5. **P5 Skill**：编写 SKILL.md（命令参考、安全规则、典型任务流程如"改配置→重启→验证"）、完善 README

每阶段结束都用真实服务器验证（status 返回、查询出数、helper 调通一个简单 API 如 `wt.session.SessionHelper.getPrincipal`）。

## 八、主要风险与对策

- **SSH 访问权未确认** → P1 第一件事就是验证连通性，不行则此方案整体不成立，需先解决访问
- **MethodServer 上下文依赖** → helper 内 RemoteMethodServer 转发；个别只能在 MethodServer 进程内跑的，改为"上传类 → windchill shell 执行"兜底
- **自动探测失败**（WT_HOME 找不到、db.properties 路径变化等）→ `wc init` 的每一步都支持手动参数兜底（如 `--wt-home`、`--port`），报错信息中直接给出对应的兜底用法
- **远程编译失败**（服务器 JDK 异常等）→ 报错并给出手动编译命令；同时保留"上传 class 文件直接运行"的降级路径
- **版本差异** → 业务 helper 默认直调当前验证过的 Windchill API；差异点薄反射或按版本拆实现；`wc init` 已采集实际版本便于后续分支
- **Windows 服务器** → 优先在 Windows Server 上开 OpenSSH（Win10/Server2019+ 自带），统一走 russh；WinRM 仅作备选
- **中文 Windows 服务器输出编码** → SSH 输出先按 UTF-8 解码，出现替换字符时回退 GBK；仍需在真实服务器验证特殊代码页

## 九、架构对比：本地 CLI + SSH 直通（现方案）vs 服务端 agent

用户曾设想"在服务器装一个 CLI，通过 SSH 把命令提供给本地 agent"。两种架构对比：

### 方案 A（现方案）：逻辑全在本地，服务器只跑原生命令

本地 `wc` 负责命令构造、多步编排、输出解析；服务器只执行 `windchill` shell、xconfmanager、javac 等系统/产品自带命令，外加一个自动部署的 WcHelper（仅用于 JVM classpath 内调用）。

**已知限制**（诚实清单，按影响排序）：

1. **DB 通道要求本地直连数据库端口**。Windchill 服务器必然能连自己的库，但你本地未必能。对策：SSH 隧道转发（当前未实现，列为后续增强）；或暂用 `wc shell` 在服务器上跑 sqlplus/sqlcmd 替代
2. **功能通道每次调用都是冷启动**：每次 `wc api call` / `wc test run` 都要经 windchill shell 重新拉起 JVM + 初始化 RemoteMethodServer，单次调用预计秒级到几十秒（未实测）。批量/高频调用会慢。对策：见下方演进路径
3. **多步操作多次 SSH 往返**（如 config set = get→set→get 三次 exec），局域网/内网虚拟机场景可忽略，高延迟链路会有感。对策：把多步合成一个临时脚本上传一次执行
4. **解析远端人读输出**：windchill status、xconfmanager 的输出格式各版本有差异，解析在本地，适配成本在本地（这其实也是优点——升级解析逻辑不用动服务器）
5. **中文 Windows 服务器输出编码**：当前已实现 UTF-8 → GBK 回退；非 936 代码页仍可能需要 profile 级编码配置
6. **每次 exec 都是无状态新 shell**：环境变量、工作目录不保留，每次都重新建立上下文（已用 WT_HOME 包装解决，属可接受代价）

**核心优势**：服务器零安装、零外网、零常驻进程；卸载干净；所有逻辑迭代只发本地版本。

### 方案 B：服务端安装 agent/CLI，本地通过 SSH（或 HTTPS）调用

服务器上装一个工具封装 Windchill 细节，本地只做透传。

**优势**：

- 接口稳定：解析在输出产生的地方做，本地拿到的是结构化结果，不受版本输出格式差异影响
- DB 查询天然走服务器本地连接，无网络可达性问题
- 若做成**常驻进程**（HTTP 服务），可保持 JVM 常热，消除限制 #2 的冷启动，高频 API 调用快几个数量级

**代价**：

- 服务器要装东西：自带依赖的运行时或自包含二进制（离线服务器装依赖很痛苦）；与"服务器零安装"的约束直接冲突
- 常驻服务引入生命周期管理：谁启动、Windchill 重启后如何拉起、端口/防火墙/鉴权——每个都是新的故障面
- 双端版本同步：本地 CLI 和服务端 agent 要版本兼容（虽然现有的 hash 自愈机制可以复用）
- 攻击面并未实质缩小：同样是 SSH 账号能干的那些事，只是换了层皮

### 结论

**维持方案 A**。你的场景（个人 agent 工具链、离线 Windows 服务器、虚拟机内网）恰好是 A 的甜区，而 B 的两大优势（接口稳定、性能）在你的调用频率下不值它带来的安装和运维成本。

**渐进演进路径**（按需再做，不提前做）：

1. 若出现非 UTF-8/GBK 代码页或数据库不可直连，再分别增加 profile 编码配置和 SSH 隧道
2. 若 API 调用变高频：给 WcHelper 加"常驻模式"——SSH 保持长连接、helper 以交互循环跑在服务器上接收多轮调用，JVM 只启动一次。这是 A→B 的中间态，仍无端口、无服务管理
3. 只有当变成多人共用、需要集中管控时，才值得做完整的方案 B 服务端 agent


## 十、Windchill 目录结构速查

> 以下为远端 WT_HOME 下的标准目录布局，用于确保 CLI 命令的路径理解一致。

远端 `WT_HOME`（如 `C:/ptc/Windchill_10.2/Windchill`）：

| 目录 | 相对路径 | 用途 |
|------|----------|------|
| WT_HOME | (根) | Windchill 安装家目录，config.yaml `wt_home` 定义 |
| codebase | `codebase/` | 编译后的 class 文件，包路径与 src 一致 |
| src | `src/` | Java 源码存放目录，编译到对应 codebase |
| deploy | `deploy/` | 构建和部署目录，由 config.yaml `deploy_dir` 定义 |
| bin | `bin/` | 核心命令程序（windchill、xconfmanager 等） |
| db | `db/` | 数据库相关配置（db.properties 等） |
| sql3 | `sql3/` | 拉模的 SQL 语句 |

### 本地 vs 远端：关键概念区分

| 概念 | 侧 | 说明 |
|------|-----|------|
| `deploy_dir` | **远端** | `WT_HOME` 下的子目录，`wc deploy` 上传目标为 `WT_HOME/<deploy_dir>/<相对路径>`，**不是本地路径** |
| `project.root` | **本地** | `wc build` 工作目录 + `wc deploy` 相对路径基准 |
| `--target`（deploy 命令） | **远端** | `WT_HOME` 下的相对路径，覆盖默认 `deploy_dir` |
| `commands.build` | **本地** | 在 `project.root`（或 `commands.build.cwd`、`--cwd`）执行的构建命令 |
| `commands.build.cwd` / `--cwd` | **本地** | 覆盖 `project.root` 的构建工作目录 |

**原则**：`wc deploy` 的路径计算只涉及远端概念（`WT_HOME` + `deploy_dir` + 相对路径）；
`wc build` 的路径计算只涉及本地概念（`project.root` + `build.cwd` + `--cwd`）。
两者不交叉使用。
