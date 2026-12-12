---
name: windchill-cli
description: >-
  Windchill 运维、命令调用、实际上机测试/核对：先加载本 skill（经 wc / windchill-cli）。
  含服务器启停/状态、xconf、日志、部署、远端文件、SQL、调 API、跑测试类、
  远程建模、拉 WHC 文档；或仓库已有实现但运行失败、需核对服务器是否已部署/已注册。
  纯开发/扩展/平台机制问答用 windchill-ext，不要用本 skill 顶替。
complements: [windchill-ext]
---

# windchill-cli（wc）使用指南

`wc` 是面向 AI agent 的 Windchill 远程操作 CLI：统一 JSON 输出、结构化错误、
内置安全护栏。所有操作都通过它完成——**不要自己拼 SSH/sqlplus 命令**，wc 已经
封装好连接、凭据、护栏和输出解析。

## 仓库里有、运行仍失败

用户已经加上代码或任务文件，但调用、模拟或运行时仍然失败，并怀疑还要配置、部署或注册时：

1. 用一条 `wc shell`（或 `wc download`）核对问题里点名的那个路径或文件是否在服务器上。
2. 不要对 codebase 做全盘 `findstr` / `dir /s`。
3. 服务器上已有文件仍失败时，再查注册或配置，仍然一次一条。`wc` 失败就把 JSON 错误报给用户后停。

## Skill 维护约定

- **源仓库**：`<本仓根>`；源 Skill：`skills/windchill-cli/SKILL.md`；
  已安装副本：`C:\Users\<用户名>\.cursor\skills\windchill-cli\SKILL.md`（Cursor）与
  `C:\Users\<用户名>\.claude\skills\windchill-cli\SKILL.md`（Claude）。
- 遇到本 Skill 的内容错误/命令过时/护栏不清/流程设计不合理等问题：**优先直接改
  源仓库的 Skill/代码/文档**（问题根源在代码实现时也回源仓库修），不要只在对话里
  临时解释而不落地。
- 修改后**必须同步已安装副本**，源与各副本保持一致（副本目录不存在则先创建再拷贝）。

## 类型 / IBA 建模：缺信息先问用户

给现网加软类型、IBA、枚举、布局时：

- **不确定就问，不要自己翻半天。** 类型内部名、父类型、属性该挂哪个类型（含 UsageLink 用哪条 Link 类）、数据类型（字符串/日期/长文本/富文本）、是否复用已有全局 IBA、枚举取值、布局是否隐藏等，对话里或详设对不上、或 `wc` 一眼看不出时，**立刻问用户**，不要用一连串 `wc db` / 代码搜索 / 类型管理器表去猜。
- 用户能直接给的信息（内部名、显示名、挂载对象）优先用用户给的；详设试用表只作对照，冲突时问用户以哪边为准。
- 允许做的短核对：用户已给出明确内部名时，用**一条** `wc type attr-add-api` 或**一条**针对性查询确认「有没有/挂没挂上」。失败就把报错原文给用户，不要改去扫全库。
- 不要为了「找齐现网同义属性」遍历 `StringDefinition` / `LWCTypeDefinition` / 源码常量。找不到就问。

- **`wc` 失败默认是 CLI 的问题。** 把 JSON `error`（及必要的 `trace` 摘要）报给用户后停。不要换参数重试、不要当作用户给错内部名去猜变体、不要自己去修 helper/命令，**除非用户明确说要解决这个报错**。

### 加属性要高效（避免弯路）

- **`attr-add-api` 单次约 6–10s 是正常的**（SSH + MethodServer 更新类型定义）。同一类型必须串行（`updateCount` 乐观锁）；**不同类型可以并行**。
- **一次失败就停并上报**，不要再试 `父|子`、`com.ACME.` / `ACME.` 前缀、MPM 全限定名。
- **日志已写 `attribute already on type`：当成已配置，跳过。** 不要为改显示名再调一次（现网这条更新路径会失败再走 Loader，白耗一轮）。同类「现网可能已有」的属性也不要再试。
- 失败原因已经在 JSON `error` 里时，不要再 `logs tail`。
- 不要为核对 profile 反复 `profile show`；current 已是目标环境就直接加。

## 前置条件

1. `wc` 已安装（`wc --help` 可用）。
2. 目标环境已初始化过：`wc init <host> --user <name> [--key <path> | --password]`。
   init 会自动探测 OS / WT_HOME / Windchill 版本 / 数据库连接并部署服务端 helper，
   用户只需提供地址和账号。未初始化时任何命令都会提示先执行 `wc init`。
   **唯一默认配置**：`~/.windchill-skill/config.yaml`（`wc profile path` 可查）；
   `WC_CONFIG` 仅测试/逃生口。Desk 等宿主只编辑这一份，不另存。
3. **凭据（不托管、不落盘）**：账号密码由用户写在项目 `AGENTS.md`（或当次口述）；
   agent 读取后用命令行**当次传入**。无 keyring、无环境变量、**不写入**
   `~/.windchill-skill/config.yaml`。
   - SSH：`wc --ssh-password <明文> <子命令>...`
   - API 身份：`wc api call ... --as <用户> --password <明文> --yes`
4. `wc db` 按数据库类型在**编译期**启用 feature：`cargo build --release --features oracle`
   （或 `oracle,mssql`）；未启用时 `wc db` 返回明确提示。Oracle 11g / 缺驱动等
   特殊配置见「常见错误处理」。

## 连通失败即停（虚拟机常未开机）

Windchill 现网多数跑在**虚拟机**上：关机 / 休眠 / 未连 VPN 时，SSH、DB、REST
都会超时。Agent **不得把「连不上」当成可多通道撞墙的技术排查**。

命中任一类错误后，**立刻停，只报一次**，向用户确认「虚拟机 / 网络是否已开」：

| 错误信号（JSON `error` / 文案含） | 含义 |
|----------------------------------|------|
| `SSH 连接失败` / `connection timed out` / `Connection refused` | SSH 不可达（VM 关、端口不通、主机名错） |
| `TCP 连接失败` / `timed out`（含 db / REST） | 网络层不通 |
| `No route to host` / `Name or service not known` / DNS 失败 | 主机名或路由问题 |

**禁止**（一次失败后）：

- 再跑第二条 `wc type` / `wc db` / `wc info-report` / `wc api` / `wc server`「换通道碰运气」
- 用 `Test-NetConnection` / `ping` / 多端口扫（22/1521/81…）做「连通性诊断」——易长时间挂起
- 改 host/port/profile 自行重试；同一命令连撞超过 **1 次**

**允许**：把完整 `error` 原文给用户 → 请用户确认 VM 已开机、VPN/网络可达 →
用户明确说可以再试后，**只再执行原目标命令一次**。

凭据类（缺 `--ssh-password`、认证失败）与「主机不可达」不同：缺密则向用户要密后
重试原命令；认证被拒也停下来问，不要换账号扫。

## 通用约定

- **输出**：成功结果默认 JSON 到 stdout（agent 直接解析）；`--pretty` 可换成人读
  格式（stderr 约定不变）。错误输出 JSON 到 stderr 并给非零退出码。
  真实 SSH 每次 exec/upload/download 前会在 stderr 打印 `[wc ssh] ...`（便于核对
  远端命令）；密码片段已脱敏。不需要时可设 `WC_SSH_TRACE=0` 关闭。
- **退出码**：`0` 成功；`2` 护栏拦截/用法错误（如缺 `--yes`、SQL 非只读）；
  `1` 执行失败（远端命令出错、连接失败等）；`wc shell` 透传远端退出码。
- **profile 选择**：多数命令支持 `--profile/-p <name>`，缺省用 current profile
  （`wc profile list` 查看）。`-p` / `--profile` 挂在**子命令**上（如
  `wc type show -p 161 <类名>`），不要写在全局 `wc --profile`。
- **超时**：远端命令普遍有默认超时；`api call` / `api invoke` / `test run` 可用 `--timeout`
  调整（默认 300s），`db query` 默认 60s。连通超时见上节——**勿靠加长 timeout 硬等 VM**。

## 命令参考

### 初始化与 profile

```bash
wc init <host> --user <name> --password <SSH明文> \
      [--name <profile名>] [--port 22] [--wt-home <path>] [--protected]
# 或：wc init <host> --user <name> --key <私钥路径> ...
# init 的 --password 只用于本次探测连通，**不会**写入 config.yaml。
# 之后每次：wc --ssh-password <明文> server status / deploy / ...

wc profile path                 # → {config_path} 本机唯一配置文件
wc profile list                 # 全部 profile + current + config_path
wc profile use <name>           # 切换 current
wc profile show [name]          # 详情（不含密码）
wc profile set [name] --wt-home <path> [--rest-base-url ...]
                                # 局部改字段，不重跑 SSH 探测；不写任何密码
wc profile add <host> --user <name> --name <n> --password <明文>
```

### 服务器管理

```bash
wc server status                # → {components, overall}；Windows 上常只反映 ServerManager，不能当 MethodServer 就绪
wc server wait-ready            # 等日志出现 MethodServer ready（真正可服务）；冷启动默认最多 900s
wc server start                 # 启动后默认 wait-ready；Windows 默认弹控制台（--interactive）；`--no-wait` 退回短轮询 status
wc server stop --yes            # 危险操作需 --yes
wc server restart --yes         # 同 start；Windows 默认弹控制台；protected 另需 --force
```

**就绪判定**：进程拉起 ≠ 可服务。以 MethodServer 日志 `MethodServer ready (in N secs)` 为准；
`windchill status` 在 Windows 上可能卡住或只报 ServerManager 统计。单独确认当前是否已就绪可用
`wc server wait-ready --accept-existing`。

### 配置（xconfmanager 封装）

```bash
wc config get wt.http.verbose                       # → {key, value, target_file}
wc config set wt.http.verbose true --yes            # 单值覆盖：-s KEY=VALUE -p
# 多值属性追加/删除一项（必须 -t 目标文件）：
wc config add com.ptc.netmarkets.util.misc.customActionModels \
    config/actions/ext/cirpoint/mpm/Asyn-actionModels.xml \
    -t codebase/wt.properties --yes
wc config remove com.ptc.windchill.enterprise.folder.allFolderBrowser.additionalClasses \
    ext.acme.processautoconfig.model.PacStandardStep \
    -t codebase/wt.properties --yes
wc config read-file codebase/wt.properties          # 绝对路径或相对 WT_HOME，限 1MB
```

### 诊断：类路径 / 模型列映射 / DataUtility 定位

```bash
# 查找 Windchill 实际加载的 class 来源（分析重复/冲突）
wc which ext/app/process/common/IBAUtils.class
wc which org.apache.poi.ss.usermodel.Cell          # FQCN 自动转成 .../Cell.class
# → {resource, locations: [...]}

# 按 DataUtility 名称（selector）定位注册类（解析 codebase/service.properties 服务注册行）
wc datautility mpmlName                # 缺省忽略大小写子串匹配 selector 或实现类名
wc du custphaseid --exact              # selector 精确匹配（区分大小写；别名 du）
wc du BaseLine --which                 # 顺带查实现类加载位置（jar/codebase；每类起一次 JVM，慢）
wc du SPStaffResources --source        # 顺带在 codebase 顶层/config/ext 的 xconf 找候选注册来源
                                       # （count=0 时按原始查询词搜，可揪出改后未 -p 合并的声明）
wc du xxx --service com.ptc.core.ui.validation.SimpleValidationFilter
                                       # 同机制改查其它服务注册（如 Filter）
# → {service, query, match_mode, registered_total, count,
#    matches: [{selector, context, arg_types, index, service_class, instantiation}]}
# 只读、单文件 grep，无需 --yes；命中后看实现类用 wc which / wc jar

# 模型属性 ↔ 数据库列（报告在远端 WT_HOME/temp）
wc info-report wt.epm.EPMDocument
wc info-report wt.epm.EPMDocument --read          # 顺带读匹配报告内容（≤1MB）
# → {temp_dir, matched_files: [...]}
```

### 模型查询 `wc type`（查询建模对象信息）

当 AI agent 不确定某个 Windchill 对象的结构、字段、数据库表时，
先通过此命令获取信息，再决定下一步处理（写 SQL、调 API、构造参数等）。

```bash
# 发现模型：列出所有注册的建模对象（className + tableName）
wc type list
wc type list --limit 50

# 查看模型详情：字段名、数据库列名、Java/SQL 类型、是否必填/索引/唯一、父类
wc type show wt.part.WTPart
wc type show ext.acme.process.model.BOPStructPicture

# 查询模型数据：自动定位数据库表，执行 SELECT * 返回样例
wc type data wt.part.WTPart -n 10
wc type data wt.part.WTPart -w "STATESTATE = 'RELEASED'" -n 20

# 给已有类型增量添加属性（通过 LoadFileSet 导入，不影响已有属性）
wc type attr-add wt.part.WTPart myAttr -t string -d "我的属性" --yes
wc type attr-add ext.app.Foo bar -t integer -d "计数" --hard --yes
# 软类型用类型管理器里的「内部名称」（可能是 ACME.Procedure，不一定是 父|子）：
wc type attr-add-api "ACME.Procedure" myAttr -t string -d "我的属性" --yes --admin-user wcadmin
# 若内部名含 |（如 Parent|Child），务必加引号；CLI 会经 --args-b64 传递，避免 Windows CMD 把 | 当管道
# 管理员密码：向用户索要后带 --password <明文>（及 --admin-user）
# profile 可设 admin_user 字段作为默认管理员

# attr-add-api：纯 Java API 路径（与 attr-add 独立；失败时由调用方自行决定是否改用 attr-add）
# 默认单值属性；需要多值（一个属性可存多个值）时加 --multi-value
wc type attr-add-api wt.part.WTPart myAttr -t string -d "我的属性" --yes --admin-user wcadmin
wc type attr-add-api wt.part.WTPart myTags -t string -d "标签" --multi-value --yes --admin-user wcadmin
```

**attr-add 安全性：** Windchill TypeDefinitionLoader 按名称增量 merge——
XML 中只列出新属性的定义，已有属性完全不受影响。执行前会先要求 `--yes` 确认。

（`wc type` 的典型使用场景见「典型任务流程 → 探索未知对象结构」。）

### 远程建模 `wc model`（可选依赖 wind-modeling）

```bash
wc model show                              # 查看 modeling 环境（密码打码）；先确认 host / local_*
# 收回当前项目仓：必须显式 --local-base（不要改公共 modeling 段默认值）
wc model run -c ext.acme.process.model.ProcessReuseRecord \
  --local-root <建模上传暂存，平铺 类名.java> \
  --local-base <当前项目 Windchill 根，如 .../ACME> \
  --yes
wc model collect -c ext.app.Foo --local-base <项目根> --yes   # 仅收回时同理
wc model prepare -c ext.app.Foo --yes      # 也可分步：upload / generate / collect
```

- 建模机是**公共**资源：`config.yaml` 顶层 `modeling` 段（明文密码；与日常 profile 分开）
  只描述「连哪台建模机 / 默认暂存目录」，**不要**把 `local_base` 永久改成某一个项目根。
  当前项目碰巧与建模机是同一套 Windchill 时也一样——其它项目仍共用这台机。
- **Agent 约定（Skill 构造参数，不改 CLI 默认）**：要把产物覆盖进当前项目仓时，
  **必须**在 `run` / `collect` 上带 `--local-base <当前项目根>`（含 `src` / `src_gen` /
  `codebase` / `db` 的那一层，如 `D:\path\to\customer-project-a`）。
  未传则落到 `modeling.local_base`（常见 `.local/modeling/dist`），**不算**已入仓。
- `local_root`：上传用平铺 `类名.java` 暂存目录，**不是**项目 `src/...` 包路径；可用
  `--local-root` 覆盖，或先把注解类拷进暂存再 upload。
- collect 相对 `local_base` 落盘：`codebase/.../*.ClassInfo.ser`、`src_gen/...`、`db/sql3/...`。
- **后续**：建议改用 wind-modeling 的 `modeling.servers.yaml`（多机；外部工作台已用）。
- `-c` 写完整类名（FQCN）；写操作需 `--yes`。
- 支持 Linux / Windows 建模机（Windows 需已装 OpenSSH Server）；平台默认自动探测，可在 modeling 段写 `os: windows` 显式指定。
- 完整说明（安装 / config.yaml 示例 / 本地目录约定）见 `docs/wc-model.md`。

### 日志

```bash
wc logs tail methodserver --lines 100 --grep "ERROR"
# 组件：methodserver / background / servermanager / tomcat
# → {component, file, lines: [...]}

# 下载最近日志到本地（排障后可直接在 IDE 打开清单里的本地路径）
wc logs download methodserver --outdir D:/logs          # 指定组件
wc logs download --tail 500                             # 缺省全部组件；--tail 只取末尾 500 行
wc logs download --previous                             # 取上一次进程日志（重启前后对比）
# → {outdir, files: [{component, remote, local, size_bytes, modified}], skipped, warnings}
wc logs download methodserver --tail 2000 --outdir D:/logs  # 大日志用 --tail 防全量传输
```

跨组件搜索 + 时间窗（"重启之后又报错了没"——tail 看不出时间范围，用 search）：

```bash
wc logs search "ERROR|Exception"                            # 扫全部预设组件
wc logs search "ERROR" methodserver background              # 只搜指定组件
wc logs search "NullPointerException" --since now-30m       # 只看最近 30 分钟
wc logs search "ERROR" --since "2026-10-17 10:00"          # 绝对时间点
wc logs search "at com\.foo" methodserver -C 5              # 带回堆栈续行（无时间戳，默认保留）
wc logs search "error" -i --window-bytes 5000000            # 忽略大小写 + 回溯 5MB
wc logs search "ERROR" --fail-on-empty                     # 无命中时退出码 1（脚本判断用）
# → {pattern, components, since, since_ts, total, matches:{<组件>:{file,count,lines}}, skipped, hint}
```

要点：
- `--since` 按**服务器本地时间**解析行首时间戳，支持 `now` / `now-30m` / `now-2h` /
  `1d` / `2026-10-17` / `2026-10-17 10:00`；格式识别不了就报退出码 2。
- 无命中时看 `hint`：先放宽 `--since` 或增大 `--window-bytes`（默认只回读末尾 1MB）。
- 堆栈续行（`at com.foo.Bar.baz(...)`）没有时间戳，**默认保留**；要严格时间窗就加
  `--drop-untimestamped`，但那样会丢掉堆栈。

### 部署与命令透传

```bash
wc deploy ./custom.jar --yes              # 项目上传，默认落在 deploy/codebase/ 下
wc deploy ./readme.txt --target custom/docs --yes   # --target 相对 profile.deploy_dir
wc shell "windchill version"              # 在 WT_HOME 上下文透传任意命令
wc shell "windchill stop" --yes           # 命中危险词（stop/rm/del/kill 等）需 --yes

# 从服务器打包 codebase 下全部 .class 并下载为本地 jar（IDE 依赖常用）
wc jar                                    # 默认 → {project.root}/dist/codebase.jar
wc jar -o D:/libs/codebase.jar            # 指定本地路径
# 路径优先级：-o > project.codebase_jar > {project.root}/dist/codebase.jar
# 远端经 windchill shell 跑临时 ant（仅 **/*.class）；下载后默认清理临时文件
# → {ok, local_jar, remote_jar, size_bytes, duration_ms}

# 从服务器下载单个文件到本地（SFTP 只读操作，无需 --yes）
wc download C:\ptc\Windchill_10.2\Windchill\lib\servlet.jar   # 缺省 → 当前目录 + 远端文件名
wc download lib/servlet.jar D:/libs/servlet.jar               # 相对路径按 WT_HOME 解析
# 远端路径：绝对路径原样使用，相对路径相对 WT_HOME
# 本地路径：缺省为当前目录；若为已存在目录或以 / \\ 结尾则作为目录
# → {ok, profile, host, remote, local, size_bytes, duration_ms}
```

### 远端文件系统 `wc fs`（服务器文件浏览 / 下载 / 替换）

面向 **OS 文件系统**（`WT_HOME` / `codebase` / `logs` 等），不是 PLM 柜文件夹。
外部程序集成：直接调 `wc fs ls` / `fs stat` / `fs download` / `fs upload`，解析 JSON stdout。

```bash
wc fs ls                              # 缺省列 WT_HOME；→ {path, entries:[{name,path,kind,size,mtime}], truncated}
wc fs ls codebase --limit 500         # 相对 WT_HOME；目录在前
wc fs ls C:\ptc\Windchill\logs        # 绝对路径
wc fs stat codebase/wt.properties     # → {kind, size, mtime, path}
wc fs download lib/servlet.jar D:/libs/servlet.jar   # 只读，无需 --yes（同 wc download）
wc fs upload ./patch.class codebase/ext/app/Foo.class --yes   # 覆盖上传；protected 另加 --force
# 路径禁止含 '..'；upload 远端若为目录则保留本地文件名
# 部署编译约定（deploy/ + ant）仍用 wc deploy，不要用 fs upload 代替
```

部署前先看清"到底要传什么"（只读，无需 `--yes`）：

```bash
wc fs diff ./src/ext/foo                  # 远端路径按 wc deploy 的映射规则推导
wc fs diff ./custom.jar --mode hash       # 内容级比对（忽略时间戳）
wc fs diff ./src/ext/foo --mode mtime     # "改了但大小没变"用这个
wc fs diff ./a.jar --remote deploy/x.jar  # 显式指定远端对照路径
# → {ok, local, remote, remote_source, mode, counts:{only_local,only_remote,differ,same,unhashed},
#    only_local:[], only_remote:[], differ:[...]}
```

要点：
- 远端路径缺省走 `wc deploy` 同一套映射规则，所以 diff 结论和实际上传位置一致。
- `only_local` + `differ` = 需要重新上传的；`only_remote` = 只存在于远端的。
- `--mode hash` 在 size 一致后还要算 sha256（远端 `sha256sum` / `certutil`），
  超过 `--hash-limit`（默认 20MB）退化成按 size 判定并标 `hash_skipped`。

### 数据库（只读）

```bash
wc db query "select idA2A2, name from WTDocument where name like '%规范%'"
# → {columns, rows, row_count, truncated}；--limit 默认 100、上限 10000
wc db query "select * from wtpart" --limit 500 --format csv   # CSV 纯数据流
wc db tables "WTDoc*"                     # 按 LIKE 模式探索表名
```

只允许单条 SELECT/WITH（注释/字符串感知，拒绝多语句、DML/DDL、`FOR UPDATE`、
`SELECT INTO`，违规退出码 2）；Oracle 还会话级 `SET TRANSACTION READ ONLY`。

### 对象关系词典 `wc relation pull`（只读 DB → markdown）

从数据字典拉取**持久化对象关系 + 属性↔列**，生成可检索的 markdown 词典
（设计依据本仓 `docs/windchill-object-relation-db.md`：物理层词典，与 wctype 逻辑层互补）：

```bash
wc relation pull --tables "ext*"          # 只拉客制化表（快）
wc relation pull                          # 全库（1000+ 表，边解析有全扫成本）
wc relation pull --skip-edges             # 只要列清单+引用位配对，不做 DISTINCT 边解析
wc relation pull --owner WINDCHILL        # wc 账号不是 schema owner 时指定
wc relation pull -o docs/relation    # 直接产出到本仓知识库
```

产物（缺省 `./wc-relation/<profile>/`）：`README.md`（索引+局限性声明）、
`relations.md`（边清单，可 grep）、每表一个 `<TABLE>.md`（列清单 / 引用位 /
被引用反向边 / flex 属性↔物理列）。引用对按列名约定 `CLASSNAMEKEYXn ↔ IDA3Xn`
配对；边目标用 `DISTINCT classnamekey` 聚合（非采样）；hard 属性↔列是已知缺口
（.cdi 未导出），untyped 引用位降级标注「引用#后缀」；flex 取 `LWCCOLUMNALLOCATION`。
stdout 只出 JSON 摘要（tables/edges_resolved/...），进度行在 stderr。只读、不写库。

**外部程序集成**：直接调 `wc profile list` / `wc db query`，解析 JSON
stdout；失败看退出码（0 成功 / 1 执行失败 / 2 护栏拦截）与 JSON `error`，不要解析人读
格式。CLI `wc db` 内部复用同一实现。

### REST 接口（HTTP，`wc rest`）

SSH + helper 之外的第三条业务通道：不用在服务器上编译 Java，也不依赖 MethodServer
重启。配置在 profile 的 `rest` 段（可全省略，缺省 `base_url` = `http://<host>:8080/Windchill`）：

```yaml
rest:
  base_url: http://pdm.example.com:8080/Windchill
  auth: basic          # none | basic | oauth2
  user: wcadmin
  client_id: ""        # oauth2 可信应用 client id
  client_secret: ""    # oauth2；留空则复用 REST 密码
  scope: ""            # oauth2 scope，留空 = 可信应用默认
  verify_ssl: false
  timeout: 30
  use_proxy: false     # 默认绕过系统代理
```

```bash
wc rest ping                                        # 端点可达性 + 认证状态（先跑这个）
wc rest token                                       # 仅 oauth2：换 token 验凭据（输出脱敏摘要）
# 需要认证时，从 profile 的 rest.password 读取密码

wc rest request GET /wm/parts                       # 路径相对 base_url
wc rest request GET "/wm/parts?limit=10" -q state=RELEASED   # -q k=v 可重复
wc rest request GET /wm/parts -H "Accept: text/plain"        # -H K=v 可重复
wc rest request POST /wm/parts --data '{"name":"x"}' --yes   # 写方法需 --yes
wc rest request POST /wm/parts --form name=x --yes           # 表单
wc rest request POST /wm/parts --in-file body.json --yes    # 文件或 -（stdin）
wc rest request GET /wm/export -o out.json          # 保存完整响应体；stdout 出现 truncated 时可用 -o 获取完整数据（上限 64 MiB）
# → {method, url, status, reason, body_kind, body, ok, auth, token?}
```

要点：
- 需要认证时，在 `wc profile path` 指向的文件里设置目标 profile 的 `rest.password`。
- 安全方法（`GET`/`HEAD`/`OPTIONS`/`TRACE`）免确认，其余一律需 `--yes`
  （protected profile 另需 `--force`）。
- 路径已含 `/Windchill` 前缀时不会重复拼接；完整 URL 必须与 base_url 同源。遇到重定向先核对站点配置，不要将凭据转发到其他站点。
- 非 2xx 不抛错：返回 `status` + 错误体并以退出码 1 结束，`body` 按 Content-Type
  自动解析成 JSON / form / text。
- `token` 字段只有 `token_preview`（首 6 + 尾 4），完整 token 绝不进日志。
- oauth2 的 `client_id` 需在 Windchill 管理端注册「可信应用」拿到；先用
  `rest.auth: basic` 验证连通性，再切 oauth2 排查更省事。

**排障（都是实测踩过的坑）：**

| 现象 | 原因 / 处理 |
|------|------------|
| `password_source` 是 `missing` | 核对目标 profile 的 `rest.password` 是否已填写 |
| 端口连不上，报 502 Bad Gateway | **本机代理截胡了**（Clash / `HTTP_PROXY`）。现在默认绕过代理，报的会是真实的 connection refused。确认 `use_proxy: false` |
| 连接被拒绝 + hint 说端口不对 | Windchill 默认 8080，但这台在 IIS/Apache 后面听 80。`base_url` 写成 `http://<host>/Windchill`（不写端口） |
| 401/403 | 凭据问题：核对 `rest.user` 与密码；oauth2 再核对 `client_id` 与可信应用授权的 scope |
| 404 且是 Tomcat 的默认错误页 | **REST 服务没开**。Windchill 的 `/Windchill/REST/*` 与 `/Windchill/oauth2/token` 默认不发布，需在管理端启用后才能调 |


### 功能通道（经服务端 helper）

```bash
wc api describe wt.part.WTPartHelper
# 只读探测 public 方法/字段签名 → {methods, fields}；写调用前先 describe
wc api call wt.session.SessionHelper.getPrincipal --yes
# 反射调用 public static 方法 → {ok, result}
wc api invoke wt.part.WTPartHelper.service.getPart --args '["P1"]' --yes
# 经 public 字段链调用实例方法（Helper.service.xxx）
wc api call com.example.WindchillActions.createPart --args '[...]' --as wcadmin --password <明文> --yes
# --as 以业务用户身份调用；密码向用户索要后明文传入（不存盘）
wc test run com.xxx.TestMain --yes -- arg1 "arg 2"
# 执行类的 main(String[])，-- 之后的参数透传 → {ok, output}
wc test run com.xxx.TestMain --as designer --password <明文> --yes
wc api call ... --local                   # 跳过 RMS 转发；不可与 --as 同用

wc helper status                          # 版本一致性 + ping 自检结果
wc helper redeploy --yes                  # 强制重新部署；protected 环境另需 --force
```

`helper` 另提供 `type-list`/`type-show`/`type-data`（由 `wc type` 包装）。

`api call` / `api invoke` / `test run` 调用前自动比对并自愈远端 helper 版本，一般无需手工管。
默认经 RemoteMethodServer 在 MethodServer 上下文执行；显式 `--local` 才在本机 JVM 执行。
`--as` 走 RMS 认证会话（不可与 `--local` 同用）——MethodServer 侧直接执行业务逻辑，与项目里
`EnumUtil` / `TestUtil` 的 `ServerFlag` 双进模式一致，不再额外 bindPrincipal。helper redeploy
后 MethodServer 需重启才加载新字节码——Windows 上 restart 默认自动 `--interactive` 弹控制台
（Windchill 不支持仅重启 MethodServer，不要按组件粒度重启）。

## 安全规则（必须遵守）

1. **不要绕过护栏**。`--yes` 是"我确认此操作安全"的显式声明；`--force` 是
   protected（生产）profile 的二次确认。缺参被拦截（退出码 2）时，先向用户说明
   操作内容和风险，得到确认后再带 `--yes`/`--force` 重试——不要试图用 `wc shell`
   拼接等价命令绕过。
2. **危险操作前先告知**：`server stop/restart`、`config set`、`deploy`、`shell`
   含危险词、`api call`/`api invoke`/`test run`（可执行任意 Java 代码，风险未知）之前，
   一句话向用户说明将做什么、影响什么。
3. **DB 通道物理只读**，不要尝试写入；任何数据修改走 `wc api call` / `wc api invoke`
   （Java API 通道，有缓存/事件/审计）。
4. **生产环境**：init 时加 `--protected` 标记的 profile，所有危险操作都要
   `--yes --force` 双确认。操作生产前再次与用户确认环境没选错（`wc profile list`）。
5. **凭据**：SSH 凭据按需通过 `--ssh-password` 传入，Java API 密码通过 `--password` 传入。
   REST 认证读取目标 profile 下的 `rest.password`。

## 典型任务流程

### 改配置并验证生效

```bash
wc config get wt.http.verbose                      # 1. 记录原值
wc config set wt.http.verbose true --yes           # 2. 修改（输出 before/after）
wc server restart --yes                            # 3. 重启并默认等到 MethodServer ready
wc logs tail methodserver --lines 50 --grep ERROR  # 4. 检查启动日志
wc config get wt.http.verbose                      # 5. 确认新值
```

### 查日志定位问题

```bash
wc server wait-ready --accept-existing             # 1. MethodServer 是否已真正就绪
wc server status                                   # 2. 组件粗状态（Windows 上信息有限）
wc logs tail methodserver --lines 300 --grep "ERROR|Exception"   # 3. 捞错误
wc logs tail background --lines 200 --grep "<关键词>"            # 4. 关联组件
wc db query "select ... from <相关表>" --limit 20                # 5. 只读查库佐证
```

### 探索未知对象结构（AI agent 必读）

```bash
# 当不确定某个 Windchill 对象的结构时：
wc type list                        # 1. 发现所有可用类型（可 grep 过滤）
wc type show <类名>                 # 2. 查看完整字段定义和数据库映射
# → 从 attributes 中找外键：name 含 ".key.id" → 查对应 classname 列确定目标模型
wc type data <类名> -n 5            # 3. 查看实际数据样例
wc db query "SELECT * FROM <表名>"  # 4. 知道表名和列映射后精确查库
wc api describe <类名>              # 5. 知道类名后探测可调用的 API 方法
```

### 跑一个测试类 / 调一个 API

```bash
wc fs upload ./build/MyTest.jar codebase/WEB-INF/lib/MyTest.jar --yes  # 1. 上传到正式目录
wc server restart --yes                            # 2. 需要时重启加载
wc api describe com.xxx.MyHelper                   # 3. 先探签名（只读）
# 4. 若需业务身份：向用户索要密码后带 --as/--password
wc test run com.xxx.MyTest --as wcadmin --password <明文> --yes -- --mode dry
wc api invoke wt.part.WTPartHelper.service.getPart --args '["P1"]' --as wcadmin --password <明文> --yes
wc api call wt.session.SessionHelper.getPrincipal --yes   # 验证 API 通道
wc helper status                                   # 异常时先看 helper 是否健康
```

### 拉取离线 Help Center（WHC）文档

在线帮助形如 `http://<host>:<port>/Windchill-WHC/index.jspx?id=<TopicId>&action=show`。
正文**不在** `codebase/`，而在独立 WHC WebApp 的 `WEB-INF/volume/*.zip` 里；
`index.jspx` 只是壳，目录树在 `WEB-INF/toc/<locale>.xml`。

**不要假设固定路径**——不同 Windchill 版本 / OS / 安装布局下 WHC 落点会变。先定位再下载。

```bash
# 0. 确认 profile（多环境时）
wc profile show

# 1. 定位 WHC docBase（优先读 Tomcat Context，别盲扫全盘）
# Windows 示例：
wc shell "type tomcat\conf\Catalina\localhost\Windchill-WHC.xml"
# 也可能在实例目录：
#   tomcat\instances\instance-*\conf\Catalina\localhost\Windchill-WHC.xml
# Linux 示例：
#   wc shell "cat tomcat/conf/Catalina/localhost/Windchill-WHC.xml"

# Context 里的 docBase 即 WHC 根目录（10.2 常见 <WT_HOME>/WHC）。
# 若 Context 不存在，再按版本兜底搜索（见下表），用第一条命中的目录。

# 2. 列出正文包与目录索引
wc shell "dir <WHC_ROOT>\WEB-INF\volume & dir <WHC_ROOT>\WEB-INF\toc"
# Linux: ls <WHC_ROOT>/WEB-INF/volume <WHC_ROOT>/WEB-INF/toc

# 3. 下载到本机（路径按上一步实际文件名；体积常 70–150MB+/语种）
wc download "<WHC_ROOT>\WEB-INF\volume\wc_zh_CN.zip" D:/docs/windchill-help/wc_zh_CN.zip
wc download "<WHC_ROOT>\WEB-INF\volume\wc_en.zip"    D:/docs/windchill-help/wc_en.zip
# 需要主题映射时可顺带拉 toc：
wc download "<WHC_ROOT>\WEB-INF\toc\zh_CN.xml" D:/docs/windchill-help/zh_CN.xml

# 4. 本机解压后直接用浏览器打开 .html（如 HCHOverview.html）
# 完整站点导航/搜索仍依赖 WHC WebApp；离线阅读正文用 zip 内 HTML 即可。
# 注意：部分 volume zip 含异常路径条目，PowerShell Expand-Archive / jar xf 可能报错；
#       zip 本身即为可靠离线交付物；若解压报错但目标 .html 已存在，可忽略残余报错。
```

**版本 / 布局差异（定位时注意）**

| 场景 | 常见差异 |
|------|----------|
| WC 10.x / 11.x（经典 WHC） | docBase 多为 `<WT_HOME>/WHC`；volume 名 `wc_zh_CN.zip`、`wc_en.zip` |
| 较新版本 / 定制安装 | Context 文件名仍常为 `Windchill-WHC.xml`，但 docBase 可能不在 WT_HOME 下；以 Context 为准 |
| Tomcat 多实例 | Context 可能只在 `tomcat/instances/<instance-*>/conf/...`，模板在 `tomcat/conf/...` |
| HTTP/Apache 反代 | `HTTPServer/conf/extra/app-Windchill-WHC*.conf` 只说明 URL 映射，**正文仍在 docBase** |
| 语种包命名 | 可能是 `wc_zh_CN` / `wc_en` / `wc_en_US` / 其他 locale；以 `WEB-INF/volume` 实际文件为准，勿写死 |
| 未装 Help Center | 无 `Windchill-WHC` Context、无 WHC 目录——向用户说明环境未安装 WHC，不要猜路径乱下 |
| Linux vs Windows | 路径分隔符与 `type`/`cat`、`dir`/`ls` 不同；`wc download` 远端路径按服务器 OS 写 |

主题 ID（URL 的 `id=`）与文件对应关系：在 toc XML 中查 `Topic id="<id>"` 的 `path=`（例如 `HCHOverview` → `HCHOverview.html`），该文件在对应 `volRef` 的 zip 内。

## 常见错误处理

- **SSH / 网络连不上**（`SSH 连接失败`、`connection timed out`、`Connection refused`、
  DB/REST 的 TCP 超时）：**按上文「连通失败即停」处理**——报错给用户、请确认虚拟机
  已开，**禁止**多端口探测、换 `wc` 子命令连撞、加长 timeout 死等。用户确认可达后
  再执行原命令一次。若用户已确认 VM 开着仍失败，再核对 host/port/用户与
  `--ssh-password` / `--key`（仍只试一次，失败继续停）。
- **`wc init` 报「未提供 SSH 认证方式」**：必须带 `--password <明文>` 或 `--key <路径>`
  （向用户索要后再传；无环境变量兜底）。
- **`wc db` 连不上且像超时/拒连**：与 SSH 同属连通问题，**同样即停确认 VM**；不要在
  SSH 已超时后再用 `wc db` / `Test-NetConnection` 去「验证数据库是否活着」。
- **`helper: deploy_failed`（init 警告）或 helper 调用报错**：多为服务器 PATH 无
  javac 或启动模板不适配该版本。先 `wc helper status` 看细节；然后
  `wc helper redeploy --yes` 重试；仍失败按错误提示在 profile 的
  `commands["helper.compile"]` 指定完整 javac 路径（Windchill 自带 JDK 通常在
  `<WT_HOME>/../Java`），或用 `commands["helper.launch"]` 覆盖启动命令
  （支持 `{args}` 占位）。
- **`wc db` 报未启用 DB feature**：Rust 版按编译期 feature 决定 DB 支持，重新构建：
  `cargo build --release --features oracle`（或 `oracle,mssql`）。
- **`wc db` 连不上 Oracle**：Rust 版走 Instant Client（thick 模式，支持全部版本含 11g）。
  确认 `PATH`、`config.yaml` 的 `db.oracle_lib_dir` 或环境变量 `WC_ORACLE_LIB_DIR`
  指向与数据库版本匹配的 Instant Client 后重试。
- **profile 缺 db 段**（`缺少数据库连接信息`）：重新 `wc init` 让它重读
  db.properties，或手工补 profile 的 db 段。
- **SQL 被只读校验拦截**（退出码 2）：改写为单条 SELECT/WITH；确实要改数据时
  停下来告诉用户——DB 通道设计上就不能写，改用 `wc api call` 走 Java API。
- **文件读不到/超 1MB**：`wc config read-file` 限 1MB，大文件用
  `wc shell "tail -n 200 <path>"` 分段。
- **不确定命令怎么用时**：先跑 `wc <命令> --help`，以 help 输出为准。

## 开发流程：改代码 → 发布上线

标准三步：**deploy → build → restart**。`wc build` 在**服务器端**执行
项目配置的构建命令，例如 `ant jc`。正式文件的产出和同步由项目构建脚本负责。

### 项目约定（可选，先看有没有）

```bash
wc project show                        # 显示当前 profile 的项目约定（构建/部署/验证命令）
wc project init --root <路径>          # 探测构建文件生成 project 段（build.xml/pom.xml/build.gradle）
```

### 流程概览

```bash
# 1. 部署明确的源码 / 产物到服务器 deploy/ 目录（可多个路径；禁止省略成全量）
wc deploy <本地路径...> [--target <部署目录内的相对路径>] --yes

# 2. 在服务器端执行项目构建命令
wc build                        # 执行 commands.build（默认 ant jc）

# 3. 重启生效（Windows 默认弹控制台；处理弹框）
wc server restart --yes

# 3.5 部署后验证（可选；执行 project.verify 配置的步骤，如 status/日志 grep）
wc verify

# 或一条命令编排（必须带部署路径）：
wc publish <路径...> --yes
```

### 关键约定

- **`wc build` 在服务器端执行**——不需要本地有 build.xml 或 JDK。
- **`wc deploy` / `wc publish` 必须显式指定路径**（可多个文件或目录），禁止默认上传整个
  `project.root`。
- **项目上传用 `wc deploy`**，目标在 `<WT_HOME>/<deploy_dir>/` 下。是否写入正式目录取决于项目构建脚本。
- **定点覆盖用 `wc fs upload`**，显式指定相对于 `WT_HOME` 的正式文件路径。
- **JVM 内存热替换用 `wc debug hot-deploy`**，适合兼容的 Java 方法体修改。
- **重启方式**：`wc server restart --yes`；Windows 上默认自动 `--interactive` 弹控制台（可
  用 `--no-interactive` 强制 headless）。Windchill 不支持仅重启 MethodServer，不要按组件粒度重启。
- **`wc publish`**：编排 `deploy → build → server restart`（Windows 默认
  `--interactive`）。源码在服务器编译的场景用 `deploy`，不要假设本地先编译再上传产物。

### 部署文件类型速查

| 文件类型 | 需要编译 | 部署目录内的目标 | 重启后生效 |
|---------|---------|----------------|-----------|
| `.jsp` / `.html` | 不需要 | `codebase/netmarkets/jsp/...` | 是 |
| `.java` | 需要（`wc build`） | `src/...`（源码路径） | 是 |
| `.jar` | 不需要 | 在部署目录内自动补 `codebase/` 前缀 | 是 |
| `.class` | 不需要 | 在部署目录内自动补 `codebase/` 前缀 | 是 |
| `wt.properties` / `.xconf` | 不需要 | `codebase/` | 是（需全量重启） |
| `.rbInfo` | 不需要 | `codebase/` | 是（需全量重启） |

### 调试与热部署

**用户说「热部署」时优先走 JDWP 热替换。** 禁止用「8787 没监听」自行断定未开启，再默默全量
`wc server restart`。8787 **不是** Windchill 默认 JDWP 端口，只是旧示例占位。

**真实端口来源**（现场常为 9000/9001 等，以属性为准）：

1. `wt.manager.cmd.MethodServer.debug.args`（常为 `{15}` 这类引用）
2. 再读对应 `wt.manager.cmd.MethodServer.param.N`，从
   `-agentlib:jdwp=...,address=HOST:PORT`（或 `address=PORT`）取出 PORT
3. 用该 PORT 核对监听；再写入 profile `debug.servers[].port` 后才 `hot-deploy`

```bash
wc debug probe                       # 读服务器 JDWP 属性 + 探测是否在听（首选；勿盲扫 8787）
wc debug list                        # 仅列本地 profile debug.servers（不探测远端）
wc debug compile <Foo.java>          # 远端编译（不需要 JDWP）；.class 拉回本地
wc debug hot-deploy <Foo.java> --yes # 远端编译后经 JDWP 热替换（无需重启）
```

**流程（agent 必遵）**

1. `wc debug probe` → 看 `hot_deploy_ready` 与解析出的 `port`
2. ready：保证 `debug.servers` 的 host/port 与 probe 一致，再 `wc debug hot-deploy … --yes`
3. 未开 JDWP / probe 无端口：向用户说明；**回退 deploy+restart 须用户明确同意**，不要擅自重启
4. `debug.servers` 为空时：用 probe 结果补配置，不要猜 8787

Windows 下，`debug compile` 和 `debug hot-deploy` 直接用服务器的 `javac` 单文件编译。
默认 classpath 包含 `${WT_HOME}` 下的 `codebase`、`codebase/lib/*`、
`codebase/WEB-INF/lib/*`、`srclib/servlet.jar`、`srclib/tool/Annotations.jar` 和 `lib/wnc.jar`。
`-d` 指向远端临时目录。热替换只更新运行中的 JVM，重启后会加载磁盘上的正式类文件。

编译报 `程序包不存在` 或 `找不到符号` 时：

1. 先看第一处缺失的包或类。用 `wc fs download deploy/build.xml <本地临时文件>` 读取远端构建文件，
   顺着 `jc` 等目标的 `depends` 找到 `<javac>`，查看 `<classpath>`、`classpathref`、`<path>`、
   `<fileset>` 和 `<pathelement>`。遇到属性或导入文件时，解析对应的路径定义。
2. 用 `wc fs stat` 或 `wc fs ls` 核对相关依赖路径。把缺少的绝对 JAR 路径、类目录或 `目录\*`
   通过 `--classpath` 临时追加，确认后可写入目标 profile 的 `debug.classpath`。Windows 用 `;`
   分隔，Linux 用 `:`。使用自定义 `commands.debug.compile` 时，在该命令中配置依赖。
   如果报源码编码错误，按 `<javac encoding="...">` 核对 profile 的 `java_encoding`。
3. 先用 `wc debug compile` 验证编译，再执行热部署。避免直接运行项目的 `ant jc`，
   该目标可能编译整个源码目录，并把产物写进正式 `codebase`。

例如，在 PowerShell 中追加项目依赖并先验证编译：

```powershell
$projectClasspath = 'D:\libs\project.jar;D:\libs\extra\*'
wc debug compile .\src\Foo.java -o "$env:TEMP\Foo.class" --classpath $projectClasspath
wc debug hot-deploy .\src\Foo.java --server methodserver --classpath $projectClasspath --yes
```

JDWP 报目标类未加载时，先在目标 JVM 调一次会使用该类的方法，再重试热部署。
热替换成功后重跑同一个业务调用，检查业务返回值和新版代码产生的日志或可观察行为。

热替换限制：不能随意增方法/改签名。配置样例与多 MS 注意点见
`docs/knowledge/windchill-knowledge.md`「远程调试（JDWP）」。

## 相关参考文档

功能机制 / CLI 文档在 `docs/` 顶层；**Windchill 平台知识速查**（写 SQL、写 Java、
排障时按需查阅）在 `docs/knowledge/`：

- `docs/knowledge/windchill-data-tables.md` — 数据表/列名速查：版本对象通用列、软属性定义/值表、枚举表、`LWCIBAAttDefinition`/`LWCDatatypeDefinition`、`_ObjectLink`
- `docs/knowledge/windchill-iba-query.md` — QsHelper 高级查询 API、IBA 查询 SQL 形态、函数索引/UNION ALL 优化经验
- `docs/knowledge/windchill-knowledge.md` — WorkItem/Activity、参考/说明关系、流程变量代码、枚举获取/组合索引代码片段、原生部署命令、排障速查、远程调试配置
- `docs/knowledge/windchill-dev-standards.md` — Windchill Java 开发约束（异常 / javadoc / 提前返回 / 简洁 / 事务 try-finally / 命名 / StringUtils / getNumber·getName·getLifeCycleState 非 null / Link 关联端 / ConfigSpec 视图回退 / 集合优先泛型 / 遍历优先 foreach），写业务代码前必须遵守
- `docs/wc-model.md` — `wc model` 远程建模完整说明（安装 / config.yaml / 本地目录约定）

`wc type show <类名>` 可查建模对象字段↔列映射；软属性（IBA）不在建模对象内，
直接查 `StringDefinition` / `StringValue` 等表（见 `docs/knowledge/windchill-data-tables.md`）。

Windchill **二开扩展点选型**（菜单/Action、Info页、Wizard、持久化建模、流程等平台知识）
不在本 skill，由 **windchill-ext** skill 承担（源：`skills/windchill-ext/`；两个 skill
通过 frontmatter `complements` 互相指向，按需一起加载）。
